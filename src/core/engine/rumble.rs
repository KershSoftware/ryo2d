//! The engine's side of rumble: each pad's motors, made once and reused.
//!
//! gilrs never frees an effect's id (its ids only count up, and its force
//! feedback thread keeps a slot per id it has seen), so a new effect per
//! request would grow that thread's table for the whole session. Each pad
//! instead gets one pair of effects the first time it rumbles, a strong and
//! a weak motor each at full magnitude, and a request sets their gains and
//! length and plays them again.

use std::time::Duration;
use web_time::Instant;

use crate::core::input::{PadId, Rumble, RumbleRequest};

/// What plays a pad's motors: gilrs, or a recording stand-in in tests
pub(crate) trait RumbleBackend {
  type Motors;
  /// The motors of gilrs pad `gilrs`; `None` if it refuses
  fn create(&mut self, gilrs: usize) -> Option<Self::Motors>;
  fn play(&mut self, motors: &Self::Motors, rumble: Rumble);
  fn stop(&mut self, motors: &Self::Motors);
}

/// One pad's motors and when its rumble ends (`None`: still)
struct PadMotors<M> {
  pad: PadId,
  gilrs: usize,
  motors: M,
  until: Option<Instant>,
}

/// Every pad's motors that has rumbled, one entry a pad
pub(crate) struct RumblePlayer<M> {
  pads: Vec<PadMotors<M>>,
}

impl<M> Default for RumblePlayer<M> {
  fn default() -> Self {
    RumblePlayer { pads: Vec::new() }
  }
}

impl<M> RumblePlayer<M> {
  /// Play and stop one frame's requests (`Input` keeps each pad's last),
  /// then stop the rumbles that have run their seconds. With `may_play`
  /// false (the game paused or the window unfocused) a request plays
  /// nothing and stops the pad's rumble.
  pub(crate) fn apply<B: RumbleBackend<Motors = M>>(
    &mut self,
    backend: &mut B,
    requests: &[RumbleRequest],
    may_play: bool,
    now: Instant,
  ) {
    for &request in requests {
      match request {
        RumbleRequest::Play {
          pad,
          gilrs: Some(gilrs),
          rumble,
        } if may_play && audible(rumble) => self.play(backend, pad, gilrs, rumble, now),
        RumbleRequest::Gone(pad) => {
          self.stop(backend, pad);
          // Dropping the motors frees their effects in gilrs
          self.pads.retain(|motors| motors.pad != pad);
        }
        request => self.stop(backend, request.pad()),
      }
    }
    // gilrs' own length runs up to a tick (50 ms) long: this ends it
    for pad in &mut self.pads {
      if pad.until.is_some_and(|until| until <= now) {
        pad.until = None;
        backend.stop(&pad.motors);
      }
    }
  }

  fn play<B: RumbleBackend<Motors = M>>(
    &mut self,
    backend: &mut B,
    pad: PadId,
    gilrs: usize,
    rumble: Rumble,
    now: Instant,
  ) {
    let found = self.pads.iter().position(|motors| motors.pad == pad);
    let index = match found {
      Some(index) if self.pads[index].gilrs == gilrs => index,
      // A pad new to rumble, or back with another gilrs id: new motors
      // (the old ones dropped, which frees their effects)
      found => {
        let Some(motors) = backend.create(gilrs) else {
          self.stop(backend, pad);
          return;
        };
        let entry = PadMotors {
          pad,
          gilrs,
          motors,
          until: None,
        };
        match found {
          Some(index) => {
            self.pads[index] = entry;
            index
          }
          None => {
            self.pads.push(entry);
            self.pads.len() - 1
          }
        }
      }
    };
    let entry = &mut self.pads[index];
    backend.play(&entry.motors, rumble);
    entry.until = Some(now + Duration::from_secs_f32(rumble.seconds));
  }

  fn stop<B: RumbleBackend<Motors = M>>(&mut self, backend: &mut B, pad: PadId) {
    if let Some(entry) = self.pads.iter_mut().find(|motors| motors.pad == pad)
      && entry.until.take().is_some()
    {
      backend.stop(&entry.motors);
    }
  }

  /// Stop every pad's running motors, with no request from `Input` (a run
  /// that ended for a missing resource may have no `Input` to ask)
  pub(crate) fn stop_all<B: RumbleBackend<Motors = M>>(&mut self, backend: &mut B) {
    for pad in &mut self.pads {
      if pad.until.take().is_some() {
        backend.stop(&pad.motors);
      }
    }
  }

  /// Whether any pad's motors are running
  pub(crate) fn playing(&self) -> bool {
    self.pads.iter().any(|pad| pad.until.is_some())
  }
}

/// Whether a rumble has anything to feel: some strength for some time
fn audible(rumble: Rumble) -> bool {
  rumble.seconds > 0.0 && (rumble.strong > 0.0 || rumble.weak > 0.0)
}

/// A gilrs pad's motors: one effect each at full magnitude, its gain the
/// strength asked for. Dropping them frees their effects.
pub(crate) struct GilrsMotors {
  strong: gilrs::ff::Effect,
  weak: gilrs::ff::Effect,
}

/// gilrs as the backend
pub(crate) struct GilrsBackend<'a>(pub(crate) &'a mut gilrs::Gilrs);

impl RumbleBackend for GilrsBackend<'_> {
  type Motors = GilrsMotors;

  fn create(&mut self, id: usize) -> Option<GilrsMotors> {
    use gilrs::ff::{BaseEffect, BaseEffectType, EffectBuilder};
    let (gamepad, _) = self
      .0
      .gamepads()
      .find(|(gamepad, _)| usize::from(*gamepad) == id)?;
    let mut motor = |kind| {
      EffectBuilder::new()
        .add_effect(BaseEffect {
          kind,
          // The default replay plays every tick; `Repeat::For` sets the length
          ..Default::default()
        })
        .gamepads(&[gamepad])
        .finish(self.0)
    };
    let motors = motor(BaseEffectType::Strong {
      magnitude: u16::MAX,
    })
    .and_then(|strong| {
      motor(BaseEffectType::Weak {
        magnitude: u16::MAX,
      })
      .map(|weak| GilrsMotors { strong, weak })
    });
    match motors {
      Ok(motors) => Some(motors),
      Err(error) => {
        crate::warn_once!("Rumble on pad {id} failed: {error}");
        None
      }
    }
  }

  fn play(&mut self, motors: &GilrsMotors, rumble: Rumble) {
    use gilrs::ff::{Repeat, Ticks};
    // gilrs counts in 50 ms ticks, rounding up; a gain under 0.05 is silent
    let ticks = Ticks::from_ms((rumble.seconds * 1000.0).round() as u32);
    for (effect, strength) in [(&motors.strong, rumble.strong), (&motors.weak, rumble.weak)] {
      let played = effect
        .set_gain(strength)
        .and_then(|()| effect.set_repeat(Repeat::For(ticks)))
        .and_then(|()| effect.play());
      if let Err(error) = played {
        crate::warn_once!("Rumble failed: {error}");
      }
    }
  }

  fn stop(&mut self, motors: &GilrsMotors) {
    for effect in [&motors.strong, &motors.weak] {
      if let Err(error) = effect.stop() {
        crate::warn_once!("Stopping rumble failed: {error}");
      }
    }
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  use crate::core::input::{Input, InputEvent};

  /// Records what it was asked: motors are numbered as they are made
  #[derive(Default)]
  struct Recording {
    created: Vec<usize>,
    played: Vec<(usize, Rumble)>,
    stopped: Vec<usize>,
  }

  impl RumbleBackend for Recording {
    type Motors = usize;
    fn create(&mut self, gilrs: usize) -> Option<usize> {
      self.created.push(gilrs);
      Some(self.created.len() - 1)
    }
    fn play(&mut self, motors: &usize, rumble: Rumble) {
      self.played.push((*motors, rumble));
    }
    fn stop(&mut self, motors: &usize) {
      self.stopped.push(*motors);
    }
  }

  fn pads(count: u8) -> Vec<PadId> {
    let mut input = Input::new();
    for n in 0..count {
      input.queue(InputEvent::VirtualPadConnected(n));
    }
    input.begin_frame();
    input.pads().collect()
  }

  fn play(pad: PadId, gilrs: usize, seconds: f32) -> RumbleRequest {
    RumbleRequest::Play {
      pad,
      gilrs: Some(gilrs),
      rumble: Rumble::new(0.5, 0.5, seconds),
    }
  }

  #[test]
  fn a_thousand_requests_to_one_pad_make_its_motors_once() {
    let pad = pads(1)[0];
    let mut player = RumblePlayer::default();
    let mut backend = Recording::default();
    let start = Instant::now();
    for frame in 0..1000u64 {
      let now = start + Duration::from_millis(frame * 16);
      player.apply(&mut backend, &[play(pad, 3, 0.1)], true, now);
    }
    assert_eq!(backend.created, [3], "one pair of effects for the pad");
    assert_eq!(backend.played.len(), 1000);
    assert!(player.playing());
  }

  #[test]
  fn a_request_replaces_the_pad_s_rumble_and_it_ends_after_its_seconds() {
    let ids = pads(2);
    let mut player = RumblePlayer::default();
    let mut backend = Recording::default();
    let start = Instant::now();
    player.apply(&mut backend, &[play(ids[0], 3, 1.0)], true, start);
    let later = start + Duration::from_millis(500);
    player.apply(&mut backend, &[play(ids[0], 3, 0.2)], true, later);
    assert_eq!(backend.played.len(), 2, "played again on the same motors");
    assert!(backend.stopped.is_empty());
    // The second request's 0.2 s, not the first's 1 s
    player.apply(&mut backend, &[], true, later + Duration::from_millis(250));
    assert_eq!(backend.stopped, [0]);
    assert!(!player.playing());
    // Another pad has motors of its own; a stop stops only its pad
    player.apply(&mut backend, &[play(ids[1], 4, 1.0)], true, later);
    player.apply(&mut backend, &[RumbleRequest::Stop(ids[1])], true, later);
    assert_eq!(backend.created, [3, 4]);
    assert_eq!(backend.stopped, [0, 1]);
    // A stop of a still pad sends nothing
    player.apply(&mut backend, &[RumbleRequest::Stop(ids[1])], true, later);
    assert_eq!(backend.stopped, [0, 1]);
  }

  #[test]
  fn nothing_new_plays_while_paused_or_unfocused() {
    let pad = pads(1)[0];
    let mut player = RumblePlayer::default();
    let mut backend = Recording::default();
    let now = Instant::now();
    player.apply(&mut backend, &[play(pad, 3, 1.0)], false, now);
    assert!(backend.played.is_empty() && !player.playing());
    player.apply(&mut backend, &[play(pad, 3, 1.0)], true, now);
    // A request that may not play stops the one playing
    player.apply(&mut backend, &[play(pad, 3, 1.0)], false, now);
    assert_eq!(backend.played.len(), 1);
    assert_eq!(backend.stopped, [0]);
    assert!(!player.playing());
  }

  #[test]
  fn stopping_every_rumble_stops_each_running_pad_without_a_request() {
    let ids = pads(3);
    let mut player = RumblePlayer::default();
    let mut backend = Recording::default();
    let now = Instant::now();
    let requests = [play(ids[0], 3, 1.0), play(ids[1], 4, 1.0)];
    player.apply(&mut backend, &requests, true, now);
    // The third pad's rumble has ended: its motors are not told again
    player.apply(&mut backend, &[play(ids[2], 5, 0.1)], true, now);
    let later = now + Duration::from_millis(200);
    player.apply(&mut backend, &[], true, later);
    assert_eq!(backend.stopped, [2]);
    player.stop_all(&mut backend);
    assert_eq!(backend.stopped, [2, 0, 1]);
    assert!(!player.playing());
  }

  #[test]
  fn a_pad_that_goes_drops_its_motors() {
    let pad = pads(1)[0];
    let mut player = RumblePlayer::default();
    let mut backend = Recording::default();
    let now = Instant::now();
    player.apply(&mut backend, &[play(pad, 3, 1.0)], true, now);
    player.apply(&mut backend, &[RumbleRequest::Gone(pad)], true, now);
    assert_eq!(backend.stopped, [0], "stopped as it goes");
    assert!(player.pads.is_empty(), "its effects freed");
    // Back with the same gilrs id, it gets motors again
    player.apply(&mut backend, &[play(pad, 3, 1.0)], true, now);
    assert_eq!(backend.created, [3, 3]);
  }

  #[test]
  fn a_pad_with_a_new_gilrs_id_gets_new_motors() {
    let pad = pads(1)[0];
    let mut player = RumblePlayer::default();
    let mut backend = Recording::default();
    let now = Instant::now();
    player.apply(&mut backend, &[play(pad, 3, 1.0)], true, now);
    player.apply(&mut backend, &[play(pad, 9, 1.0)], true, now);
    assert_eq!(backend.created, [3, 9]);
    assert_eq!(backend.played.last().map(|(motors, _)| *motors), Some(1));
  }
}
