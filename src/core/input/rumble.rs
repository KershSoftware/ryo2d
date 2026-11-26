use super::pads::PadSource;
use super::*;

/// The longest one rumble request plays, in seconds: a longer one is cut
/// to this (ask again to keep a pad rumbling)
pub const MAX_RUMBLE_SECONDS: f32 = 10.0;

/// A pad's two motors and how long they run: `strong` the low-frequency
/// (heavy) motor, `weak` the high-frequency (light) one, each 0 to 1.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Rumble {
  pub strong: f32,
  pub weak: f32,
  pub seconds: f32,
}

impl Rumble {
  /// Nothing: what the rumble log records for a stop
  pub const STOP: Rumble = Rumble {
    strong: 0.0,
    weak: 0.0,
    seconds: 0.0,
  };

  pub fn new(strong: f32, weak: f32, seconds: f32) -> Self {
    Rumble {
      strong,
      weak,
      seconds,
    }
  }

  /// Strengths clamped to 0..=1 and seconds to 0..=`MAX_RUMBLE_SECONDS`;
  /// `None` if any value is not finite
  fn clamped(self) -> Option<Rumble> {
    let finite = self.strong.is_finite() && self.weak.is_finite() && self.seconds.is_finite();
    finite.then(|| Rumble {
      strong: self.strong.clamp(0.0, 1.0),
      weak: self.weak.clamp(0.0, 1.0),
      seconds: self.seconds.clamp(0.0, MAX_RUMBLE_SECONDS),
    })
  }
}

/// Whether gilrs has force feedback on this platform: its macOS backend
/// has none, and the web's gamepad API none that gilrs drives
const PLATFORM_RUMBLES: bool = cfg!(not(any(target_os = "macos", target_arch = "wasm32")));

/// What the engine does with a pad's motors, queued on `Input`
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum RumbleRequest {
  /// Play on gilrs pad `gilrs` (`None` when it cannot rumble: only the
  /// one playing on the pad stops)
  Play {
    pad: PadId,
    gilrs: Option<usize>,
    rumble: Rumble,
  },
  Stop(PadId),
  /// The pad disconnected: its rumble stops and its motors are dropped,
  /// freeing their effects (a pad coming back makes new ones)
  Gone(PadId),
}

/// How many of the newest requests the rumble log keeps (at least)
pub(crate) const RUMBLE_LOG_LIMIT: usize = 4096;

/// The requests waiting for the engine, the pads rumbling since their last
/// stop, and the log of requests that headless engines keep
#[derive(Debug, Default)]
pub(super) struct Rumbles {
  requests: Vec<RumbleRequest>,
  active: Vec<PadId>,
  log: Option<Vec<(PadId, Rumble)>>,
}

impl RumbleRequest {
  pub(crate) fn pad(self) -> PadId {
    match self {
      RumbleRequest::Play { pad, .. } | RumbleRequest::Stop(pad) | RumbleRequest::Gone(pad) => pad,
    }
  }
}

impl Rumbles {
  /// Keep the newest `RUMBLE_LOG_LIMIT` entries: held up to twice that and
  /// halved at once, so a push stays cheap
  fn record(&mut self, pad: PadId, rumble: Rumble) {
    if let Some(log) = self.log.as_mut() {
      if log.len() >= 2 * RUMBLE_LOG_LIMIT {
        log.drain(..RUMBLE_LOG_LIMIT);
      }
      log.push((pad, rumble));
    }
  }

  /// Queue a request in place of any the pad already has this frame: only
  /// its last reaches the engine, so the queue holds one a pad at most
  fn queue(&mut self, request: RumbleRequest) {
    let pad = request.pad();
    self.requests.retain(|queued| queued.pad() != pad);
    self.requests.push(request);
  }

  /// A pad went: the engine drops its motors (after its stop, if it was
  /// rumbling: the request replaces the stop and stops it too)
  pub(super) fn gone(&mut self, pad: PadId) {
    self.stop(pad);
    self.queue(RumbleRequest::Gone(pad));
  }

  fn stop(&mut self, pad: PadId) {
    if let Some(at) = self.active.iter().position(|&active| active == pad) {
      self.active.swap_remove(at);
      self.queue(RumbleRequest::Stop(pad));
      self.record(pad, Rumble::STOP);
    }
  }
}

impl Input {
  /// Rumble a pad. Strengths are clamped to 0..=1 and seconds to
  /// 0..=`MAX_RUMBLE_SECONDS`; a value that is not finite makes the request
  /// do nothing. A new request replaces the one playing on the pad. Where
  /// the pad cannot rumble (`can_rumble`) nothing is felt. A pause, a focus
  /// loss, a scene change and exit stop every pad's rumble, as does the
  /// pad disconnecting.
  pub fn rumble(&mut self, pad: PadId, rumble: Rumble) {
    if !self.pads.is_connected(pad) {
      return;
    }
    let Some(rumble) = rumble.clamped() else {
      crate::warn_once!("rumble: a strength or the seconds is not finite: nothing played");
      return;
    };
    let gilrs = self.can_rumble(pad).then(|| self.gilrs_id(pad)).flatten();
    log::debug!(
      "Rumble pad {}: strong {:.2}, weak {:.2}, {:.2} s",
      pad.index(),
      rumble.strong,
      rumble.weak,
      rumble.seconds
    );
    let rumbles = &mut self.rumbles;
    if !rumbles.active.contains(&pad) {
      rumbles.active.push(pad);
    }
    rumbles.queue(RumbleRequest::Play { pad, gilrs, rumble });
    rumbles.record(pad, rumble);
  }

  /// Stop a pad's rumble
  pub fn stop_rumble(&mut self, pad: PadId) {
    self.rumbles.stop(pad);
  }

  /// Whether a rumble on this pad is felt: a connected pad whose driver
  /// has force feedback, on Windows or Linux. False on macOS (gilrs has no
  /// force feedback there), on the web, and for a virtual pad (it has no
  /// motors; its requests are still logged by headless engines).
  pub fn can_rumble(&self, pad: PadId) -> bool {
    PLATFORM_RUMBLES
      && self.pads.is_connected(pad)
      && self
        .pads
        .list
        .get(pad.index())
        .is_some_and(|pad| pad.force_feedback)
  }

  /// gilrs' id for a pad, if it is one of gilrs'
  fn gilrs_id(&self, pad: PadId) -> Option<usize> {
    match self.pads.list.get(pad.index())?.source {
      PadSource::Gilrs { id, .. } => Some(id),
      PadSource::Virtual(_) => None,
    }
  }

  /// Rumble a player's pads: every connected pad assigned to it; player 0
  /// with no pad assigned (connected or gone), its last used pad (else its
  /// first), not every unassigned pad, so a pad lying on the desk stays
  /// still
  pub(super) fn rumble_group(&mut self, group: Group, rumble: Rumble) {
    let Group::Player(player) = group else {
      return;
    };
    for index in 0..self.pads.list.len() {
      let pad = PadId(index);
      if self.pads.is_connected(pad) && self.pads.owner(pad) == Some(player) {
        self.rumble(pad, rumble);
      }
    }
    if player == 0
      && !self.pads.has_owner(0)
      && let Some(pad) = self.pads.primary(group)
    {
      self.rumble(pad, rumble);
    }
  }

  /// Stop every pad's rumble (a pause, a focus loss, a scene change, exit)
  pub(crate) fn stop_all_rumble(&mut self) {
    while let Some(&pad) = self.rumbles.active.last() {
      self.rumbles.stop(pad);
    }
  }

  /// Each pad's last request since the engine last took them (one a pad)
  pub(crate) fn rumble_requests(&self) -> &[RumbleRequest] {
    &self.rumbles.requests
  }

  pub(crate) fn clear_rumble_requests(&mut self) {
    self.rumbles.requests.clear();
  }

  /// Keep a log of rumble requests (headless engines do)
  pub(crate) fn record_rumble(&mut self, on: bool) {
    match (on, self.rumbles.log.is_some()) {
      (true, false) => self.rumbles.log = Some(Vec::new()),
      (false, _) => self.rumbles.log = None,
      _ => {}
    }
  }

  /// The rumble requests made while recording, in order, each as clamped
  /// (the newest `RUMBLE_LOG_LIMIT` at least); a stop is `Rumble::STOP`
  #[cfg(any(test, not(target_arch = "wasm32")))]
  pub(crate) fn rumble_log(&self) -> &[(PadId, Rumble)] {
    self.rumbles.log.as_deref().unwrap_or(&[])
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  use crate::core::input::tests::frame;

  #[test]
  fn requests_keep_each_pad_s_last_until_the_engine_takes_them() {
    let (mut input, pads) = with_pads(2);
    for strong in [0.1, 0.2, 0.3] {
      input.rumble(pads[0], Rumble::new(strong, 0.0, 1.0));
    }
    input.rumble(pads[1], Rumble::new(1.0, 0.0, 1.0));
    input.stop_rumble(pads[1]);
    assert_eq!(
      input.rumble_requests(),
      &[
        RumbleRequest::Play {
          pad: pads[0],
          gilrs: None,
          rumble: Rumble::new(0.3, 0.0, 1.0),
        },
        RumbleRequest::Stop(pads[1]),
      ]
    );
    assert_eq!(input.rumble_log().len(), 5, "the log keeps every request");
    input.clear_rumble_requests();
    assert!(input.rumble_requests().is_empty());
  }

  #[test]
  fn the_rumble_log_keeps_the_newest_entries() {
    let (mut input, pads) = with_pads(1);
    let total = RUMBLE_LOG_LIMIT * 3 + 7;
    for n in 0..total {
      input.rumble(pads[0], Rumble::new(0.0, 0.0, n as f32 / total as f32));
    }
    let log = input.rumble_log();
    assert!(log.len() >= RUMBLE_LOG_LIMIT && log.len() < 2 * RUMBLE_LOG_LIMIT);
    let newest = log.last().map(|(_, rumble)| rumble.seconds);
    assert_eq!(newest, Some((total - 1) as f32 / total as f32));
  }

  fn with_pads(count: u8) -> (Input, Vec<PadId>) {
    let mut input = Input::new();
    input.record_rumble(true);
    let events = (0..count).map(InputEvent::VirtualPadConnected).collect();
    frame(&mut input, events);
    let pads = input.pads().collect();
    (input, pads)
  }

  #[test]
  fn a_rumble_request_reaches_the_pad() {
    let (mut input, pads) = with_pads(1);
    let rumble = Rumble::new(0.8, 0.3, 0.25);
    input.rumble(pads[0], rumble);
    assert_eq!(input.rumble_log(), &[(pads[0], rumble)]);
    assert!(input.rumbles.requests.contains(&RumbleRequest::Play {
      pad: pads[0],
      gilrs: None,
      rumble,
    }));
    input.stop_rumble(pads[0]);
    assert_eq!(input.rumble_log()[1], (pads[0], Rumble::STOP));
    // A pad not rumbling has nothing to stop
    input.stop_rumble(pads[0]);
    assert_eq!(input.rumble_log().len(), 2);
  }

  #[test]
  fn a_rumble_is_clamped_and_one_not_finite_does_nothing() {
    let (mut input, pads) = with_pads(1);
    input.rumble(pads[0], Rumble::new(2.0, -1.0, 60.0));
    assert_eq!(
      input.rumble_log(),
      &[(pads[0], Rumble::new(1.0, 0.0, MAX_RUMBLE_SECONDS))]
    );
    for bad in [
      Rumble::new(f32::NAN, 0.5, 1.0),
      Rumble::new(0.5, f32::INFINITY, 1.0),
      Rumble::new(0.5, 0.5, f32::NAN),
    ] {
      input.rumble(pads[0], bad);
    }
    assert_eq!(input.rumble_log().len(), 1, "not finite: nothing");
  }

  #[test]
  fn a_player_s_rumble_reaches_every_pad_it_owns() {
    let (mut input, pads) = with_pads(3);
    input.assign_pad(pads[1], PlayerId(1));
    input.assign_pad(pads[2], PlayerId(1));
    let rumble = Rumble::new(1.0, 1.0, 0.5);
    input.player_mut(PlayerId(1)).rumble(rumble);
    assert_eq!(input.rumble_log(), &[(pads[1], rumble), (pads[2], rumble)]);
    // Player 0 owns the unassigned pad
    input.player_mut(PlayerId(0)).rumble(rumble);
    assert_eq!(input.rumble_log()[2..], [(pads[0], rumble)]);
    // A player with no pad, or past the last, rumbles nothing
    input.player_mut(PlayerId(2)).rumble(rumble);
    input.player_mut(PlayerId(7)).rumble(rumble);
    assert_eq!(input.rumble_log().len(), 3);
  }

  #[test]
  fn player_zero_rumbles_its_last_used_pad_not_every_unassigned_one() {
    // A one-player game with a second pad lying on the desk
    let (mut input, pads) = with_pads(2);
    frame(
      &mut input,
      vec![InputEvent::VirtualPadButton {
        pad: 1,
        button: GamepadButton::South,
        pressed: true,
      }],
    );
    let rumble = Rumble::new(1.0, 1.0, 0.5);
    input.player_mut(PlayerId(0)).rumble(rumble);
    assert_eq!(input.rumble_log(), &[(pads[1], rumble)]);
    // A pad assigned to player 0 (it joined) is player 0's, and the
    // unassigned ones are not
    input.assign_pad(pads[0], PlayerId(0));
    input.player_mut(PlayerId(0)).rumble(rumble);
    assert_eq!(input.rumble_log()[1..], [(pads[0], rumble)]);
  }

  #[test]
  fn stopping_every_rumble_stops_the_pads_rumbling() {
    let (mut input, pads) = with_pads(2);
    input.rumble(pads[1], Rumble::new(0.5, 0.5, 1.0));
    input.stop_all_rumble();
    assert_eq!(input.rumble_log()[1..], [(pads[1], Rumble::STOP)]);
    assert!(
      input
        .rumbles
        .requests
        .ends_with(&[RumbleRequest::Stop(pads[1])])
    );
    // A pad that goes stops its rumble, and its motors go with it
    input.rumble(pads[0], Rumble::new(0.5, 0.5, 1.0));
    frame(&mut input, vec![InputEvent::VirtualPadDisconnected(0)]);
    assert_eq!(input.rumble_log()[3..], [(pads[0], Rumble::STOP)]);
    assert!(
      input
        .rumbles
        .requests
        .ends_with(&[RumbleRequest::Gone(pads[0])])
    );
  }

  #[test]
  fn can_rumble_is_false_where_the_platform_has_none() {
    let mut input = Input::new();
    input.gilrs_connected(3, [1; 16], "Pad A".into(), true);
    input.gilrs_connected(4, [2; 16], "Pad B".into(), false);
    frame(&mut input, vec![InputEvent::VirtualPadConnected(0)]);
    let pads: Vec<PadId> = input.pads().collect();
    // Windows and Linux have force feedback; macOS and the web none
    let platform = cfg!(not(any(target_os = "macos", target_arch = "wasm32")));
    assert_eq!(input.can_rumble(pads[0]), platform);
    assert!(!input.can_rumble(pads[1]), "the driver has none");
    assert!(!input.can_rumble(pads[2]), "a virtual pad has no motors");
    input.gilrs_disconnected(3);
    assert!(!input.can_rumble(pads[0]), "gone");
    // Only a pad that can rumble is played on gilrs
    input.record_rumble(true);
    input.gilrs_connected(3, [1; 16], "Pad A".into(), true);
    input.rumble(pads[0], Rumble::new(1.0, 0.0, 0.1));
    let gilrs = platform.then_some(3);
    assert_eq!(
      input.rumbles.requests.last(),
      Some(&RumbleRequest::Play {
        pad: pads[0],
        gilrs,
        rumble: Rumble::new(1.0, 0.0, 0.1),
      })
    );
  }
}
