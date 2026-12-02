use super::devices::{
  DIGITAL_PRESS, DIGITAL_RELEASE, Deadzones, IN_USE, apply_deadzone, apply_trigger_deadzone,
};
use super::players::PLAYERS;
use super::*;

/// How many numbered virtual pads scripted and headless input can drive
pub const VIRTUAL_PADS: u8 = 4;

/// A gamepad, numbered from 0 in the order pads connect. The same pad
/// coming back after a disconnect gets its old id again.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PadId(pub(super) usize);

impl PadId {
  /// The pad's number: 0 for the first pad that connected
  pub fn index(self) -> usize {
    self.0
  }
}

/// What is held, what went down and what came up, with the fixed steps'
/// copies of the one-shots (the one-shot rule's two views)
#[derive(Debug)]
pub(super) struct Edges<T> {
  pub(super) down: HashSet<T>,
  pub(super) pressed: HashSet<T>,
  pub(super) released: HashSet<T>,
  pub(super) pressed_fixed: HashSet<T>,
  pub(super) released_fixed: HashSet<T>,
  /// Released while a fixed step ran (`assign_pad` in a step): for the
  /// next frame's frame view, and for the next step once it starts
  released_late: HashSet<T>,
  released_late_armed: HashSet<T>,
  /// Released in an earlier step: seen by this step
  released_late_visible: HashSet<T>,
}

impl<T> Default for Edges<T> {
  fn default() -> Self {
    Edges {
      down: HashSet::new(),
      pressed: HashSet::new(),
      released: HashSet::new(),
      pressed_fixed: HashSet::new(),
      released_fixed: HashSet::new(),
      released_late: HashSet::new(),
      released_late_armed: HashSet::new(),
      released_late_visible: HashSet::new(),
    }
  }
}

impl<T: Copy + Eq + std::hash::Hash> Edges<T> {
  /// Hold `value`: a press if it was up
  fn press(&mut self, value: T) {
    if self.down.insert(value) {
      self.pressed.insert(value);
      self.pressed_fixed.insert(value);
    }
  }

  fn release(&mut self, value: T) {
    self.down.remove(&value);
    self.released.insert(value);
    self.released_fixed.insert(value);
  }

  /// Release `value` while a fixed step runs: the steps' readers may have
  /// run, so the release waits for the next step and the next frame
  fn release_late(&mut self, value: T) {
    self.down.remove(&value);
    self.released_late.insert(value);
    self.released_late_armed.insert(value);
  }

  /// Whether `value` was just released, in the one-shot view `view`
  pub(super) fn released_in(&self, view: OneShots, value: &T) -> bool {
    match view {
      OneShots::Frame => self.released.contains(value),
      OneShots::Fixed => {
        self.released_fixed.contains(value) || self.released_late_visible.contains(value)
      }
      OneShots::Suppressed => self.released_late_visible.contains(value),
    }
  }

  fn end_frame(&mut self) {
    self.pressed.clear();
    self.released.clear();
    self.released.extend(self.released_late.drain());
  }

  fn end_fixed(&mut self) {
    self.pressed_fixed.clear();
    self.released_fixed.clear();
    self.released_late_visible.clear();
  }

  fn step_starts(&mut self) {
    self.released_late_visible.clear();
    self
      .released_late_visible
      .extend(self.released_late_armed.drain());
  }

  /// Take back a press from both views (consuming it)
  fn hide_press(&mut self, value: &T) {
    self.pressed.remove(value);
    self.pressed_fixed.remove(value);
  }
}

/// Where a pad's events come from: gilrs' id for it and its UUID, or a
/// virtual pad's number
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum PadSource {
  Gilrs { id: usize, uuid: [u8; 16] },
  Virtual(u8),
}

/// One pad's state
#[derive(Debug)]
pub(super) struct Pad {
  pub(super) source: PadSource,
  connected: bool,
  /// The player it is assigned to; unassigned pads are player 0's
  owner: Option<u8>,
  pub(super) name: String,
  buttons: Edges<GamepadButton>,
  dirs: Edges<StickDirection>,
  /// The triggers read as buttons: down past 0.5 after the deadzone, up
  /// again below 0.4
  pulls: Edges<PadTrigger>,
  /// Left then right: as the pad reports them, and deadzoned
  pub(super) raw: [(f32, f32); 2],
  pub(super) sticks: [(f32, f32); 2],
  pub(super) raw_triggers: [f32; 2],
  pub(super) triggers: [f32; 2],
  /// gilrs says it has force feedback (never a virtual pad)
  pub(super) force_feedback: bool,
}

impl Pad {
  /// The player its input reaches
  fn player(&self) -> u8 {
    self.owner.unwrap_or(0)
  }
}

/// Which pads a combined view covers: every pad (the UI's), or one
/// player's (player 0's are its own and every unassigned pad)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Group {
  Every,
  Player(u8),
}

impl Group {
  /// Whether the keyboard and mouse are in it (player 0's devices)
  pub(super) fn has_keyboard(self) -> bool {
    matches!(self, Group::Every | Group::Player(0))
  }
}

/// A group's pads together: buttons and stick directions down while any of
/// them holds one, the last used, and the pads its sticks and triggers read
#[derive(Debug, Default)]
pub(super) struct Combined {
  pub(super) buttons: Edges<GamepadButton>,
  pub(super) dirs: Edges<StickDirection>,
  pub(super) pulls: Edges<PadTrigger>,
  last_used: Option<PadId>,
  stick_pad: Option<PadId>,
  trigger_pad: Option<PadId>,
}

impl Combined {
  fn end_frame(&mut self) {
    self.buttons.end_frame();
    self.dirs.end_frame();
    self.pulls.end_frame();
  }

  fn end_fixed(&mut self) {
    self.buttons.end_fixed();
    self.dirs.end_fixed();
    self.pulls.end_fixed();
  }

  fn step_starts(&mut self) {
    self.buttons.step_starts();
    self.dirs.step_starts();
    self.pulls.step_starts();
  }

  /// Stop following a pad that left the group
  fn forget(&mut self, id: PadId) {
    for chosen in [
      &mut self.last_used,
      &mut self.stick_pad,
      &mut self.trigger_pad,
    ] {
      if *chosen == Some(id) {
        *chosen = None;
      }
    }
  }
}

/// Every pad seen, by `PadId`, and the combined views over them: every
/// connected pad's (the UI's and the raw capture's), and each player's
/// (`Input`'s own `gamepad_*` reads are player 0's)
#[derive(Debug, Default)]
pub(super) struct Pads {
  /// Indexed by `PadId`; a pad that disconnects keeps its place
  pub(super) list: Vec<Pad>,
  pub(super) every: Combined,
  pub(super) players: [Combined; PLAYERS as usize],
  /// The deadzones every pad's sticks and triggers are read with
  pub(super) deadzones: Deadzones,
  /// A fixed step is running: releases `assign` makes wait for the next
  pub(super) in_step: bool,
  /// The deadzones changed in a fixed step: the digital directions and
  /// pulls follow at the next frame's start
  digital_stale: bool,
}

impl Pads {
  fn connected(&self) -> impl Iterator<Item = (PadId, &Pad)> {
    self
      .list
      .iter()
      .enumerate()
      .filter(|(_, pad)| pad.connected)
      .map(|(index, pad)| (PadId(index), pad))
  }

  pub(super) fn connected_ids(&self) -> impl Iterator<Item = PadId> + '_ {
    self.connected().map(|(id, _)| id)
  }

  pub(super) fn is_connected(&self, id: PadId) -> bool {
    self.list.get(id.0).is_some_and(|pad| pad.connected)
  }

  /// Whether a pad (connected or not) belongs to the group
  pub(super) fn in_group(&self, id: PadId, group: Group) -> bool {
    self.list.get(id.0).is_some_and(|pad| match group {
      Group::Every => true,
      Group::Player(player) => pad.player() == player,
    })
  }

  /// A group's view. A player past the last is a caller's mistake (the
  /// public reads and `assign_pad` refuse one): it reads player 3's
  pub(super) fn combined(&self, group: Group) -> &Combined {
    debug_assert!(matches!(group, Group::Every | Group::Player(0..PLAYERS)));
    match group {
      Group::Every => &self.every,
      Group::Player(player) => &self.players[usize::from(player).min(self.players.len() - 1)],
    }
  }

  fn combined_mut(&mut self, group: Group) -> &mut Combined {
    debug_assert!(matches!(group, Group::Every | Group::Player(0..PLAYERS)));
    match group {
      Group::Every => &mut self.every,
      Group::Player(player) => {
        let last = self.players.len() - 1;
        &mut self.players[usize::from(player).min(last)]
      }
    }
  }

  /// The groups a pad's input reaches: every pad's, and its player's
  fn groups_of(&self, id: PadId) -> [Group; 2] {
    let player = self.list.get(id.0).map_or(0, Pad::player);
    [Group::Every, Group::Player(player)]
  }

  pub(super) fn owner(&self, id: PadId) -> Option<u8> {
    self.list.get(id.0).and_then(|pad| pad.owner)
  }

  pub(super) fn player_of(&self, id: PadId) -> u8 {
    self.list.get(id.0).map_or(0, Pad::player)
  }

  /// Whether any pad, connected or gone, is assigned to the player
  pub(super) fn has_owner(&self, player: u8) -> bool {
    self.list.iter().any(|pad| pad.owner == Some(player))
  }

  /// The group's last used pad, else its first connected
  pub(super) fn primary(&self, group: Group) -> Option<PadId> {
    self
      .combined(group)
      .last_used
      .filter(|&id| self.is_connected(id) && self.in_group(id, group))
      .or_else(|| self.connected_ids().find(|&id| self.in_group(id, group)))
  }

  /// The pad the group's stick reads follow: the one whose stick was last
  /// used while it is connected, else the group's primary pad
  pub(super) fn stick_pad(&self, group: Group) -> Option<&Pad> {
    self.analogue(group, self.combined(group).stick_pad)
  }

  /// The pad the group's trigger reads follow
  pub(super) fn trigger_pad(&self, group: Group) -> Option<&Pad> {
    self.analogue(group, self.combined(group).trigger_pad)
  }

  fn analogue(&self, group: Group, chosen: Option<PadId>) -> Option<&Pad> {
    let id = chosen
      .filter(|&id| self.is_connected(id) && self.in_group(id, group))
      .or_else(|| self.primary(group))?;
    self.list.get(id.0)
  }

  /// The connected pad with this source
  fn find(&self, source: PadSource) -> Option<PadId> {
    self
      .connected()
      .find(|(_, pad)| pad.source == source)
      .map(|(id, _)| id)
  }

  fn find_gilrs(&self, gilrs_id: usize) -> Option<PadId> {
    self
      .connected()
      .find(|(_, pad)| matches!(pad.source, PadSource::Gilrs { id, .. } if id == gilrs_id))
      .map(|(id, _)| id)
  }

  /// Connect a pad, giving it back the id it had if it was here before: a
  /// gone pad with the same gilrs id (Windows and Linux keep a pad's id),
  /// else one with the same UUID (macOS numbers a reconnect anew), else the
  /// same virtual number. A pad already connected keeps its id; a pad back
  /// keeps its player.
  fn connect(&mut self, source: PadSource, name: impl FnOnce() -> String) -> (PadId, bool) {
    if let Some(id) = self.find(source) {
      return (id, false);
    }
    let gone = |pad: &&Pad| !pad.connected;
    let back = match source {
      PadSource::Gilrs { id, uuid } => self
        .list
        .iter()
        .position(|pad| {
          gone(&pad) && matches!(pad.source, PadSource::Gilrs { id: old, .. } if old == id)
        })
        .or_else(|| {
          (uuid != [0; 16])
            .then(|| {
              self.list.iter().position(|pad| {
                gone(&pad)
                  && matches!(pad.source, PadSource::Gilrs { uuid: old, .. } if old == uuid)
              })
            })
            .flatten()
        }),
      PadSource::Virtual(_) => self
        .list
        .iter()
        .position(|pad| gone(&pad) && pad.source == source),
    };
    match back {
      Some(index) => {
        // Its sets keep their capacity, emptied when it went
        let pad = &mut self.list[index];
        pad.source = source;
        pad.connected = true;
        pad.name = name();
        (PadId(index), true)
      }
      None => {
        self.list.push(Pad {
          source,
          connected: true,
          owner: None,
          name: name(),
          buttons: Edges::default(),
          dirs: Edges::default(),
          pulls: Edges::default(),
          raw: [(0.0, 0.0); 2],
          sticks: [(0.0, 0.0); 2],
          raw_triggers: [0.0; 2],
          triggers: [0.0; 2],
          force_feedback: false,
        });
        (PadId(self.list.len() - 1), true)
      }
    }
  }

  /// A pad went: what it held is released once, in its view and for every
  /// group it was in where no other pad holds it; its sticks and triggers
  /// read zero, and it is no longer the pad any read follows
  fn disconnect(&mut self, id: PadId) {
    let Some(pad) = self.list.get_mut(id.0).filter(|pad| pad.connected) else {
      return;
    };
    pad.connected = false;
    pad.raw = [(0.0, 0.0); 2];
    pad.sticks = [(0.0, 0.0); 2];
    pad.raw_triggers = [0.0; 2];
    pad.triggers = [0.0; 2];
    let held = Held::take(pad);
    for &button in &held.buttons {
      pad.buttons.release(button);
    }
    for &dir in &held.dirs {
      pad.dirs.release(dir);
    }
    for &pull in &held.pulls {
      pad.pulls.release(pull);
    }
    for group in self.groups_of(id) {
      self.release_in(group, &held);
      self.combined_mut(group).forget(id);
      self.follow_another_stick(group, id);
    }
    // Hand the emptied sets back so a reconnect does not allocate them again
    let mut held = held;
    held.clear();
    held.put_back(&mut self.list[id.0]);
  }

  /// Release in a group what a pad no longer holds there, unless another of
  /// its pads holds it
  fn release_in(&mut self, group: Group, held: &Held) {
    let late = self.in_step;
    for &button in &held.buttons {
      if !self.button_held(group, button) {
        let buttons = &mut self.combined_mut(group).buttons;
        if late {
          buttons.release_late(button);
        } else {
          buttons.release(button);
        }
      }
    }
    for &dir in &held.dirs {
      if !self.dir_held(group, dir) {
        let dirs = &mut self.combined_mut(group).dirs;
        if late {
          dirs.release_late(dir);
        } else {
          dirs.release(dir);
        }
      }
    }
    for &pull in &held.pulls {
      if !self.pull_held(group, pull) {
        let pulls = &mut self.combined_mut(group).pulls;
        if late {
          pulls.release_late(pull);
        } else {
          pulls.release(pull);
        }
      }
    }
  }

  /// Give a pad to a player (`None`: unassigned, so player 0's). What it
  /// holds is released once for its old player, unless another of that
  /// player's pads holds it, and is held, without a press, for the new one.
  pub(super) fn assign(&mut self, id: PadId, owner: Option<u8>) {
    let Some(pad) = self.list.get_mut(id.0) else {
      return;
    };
    let from = pad.player();
    pad.owner = owner;
    let to = pad.player();
    if from == to || !pad.connected {
      return;
    }
    let held = Held::take(pad);
    let old = Group::Player(from);
    self.release_in(old, &held);
    self.combined_mut(old).forget(id);
    self.follow_another_stick(old, id);
    let new = self.combined_mut(Group::Player(to));
    new.buttons.down.extend(held.buttons.iter().copied());
    new.dirs.down.extend(held.dirs.iter().copied());
    new.pulls.down.extend(held.pulls.iter().copied());
    if self.off_centre(id) {
      let new = self.combined_mut(Group::Player(to));
      if new.stick_pad.is_none() {
        new.stick_pad = Some(id);
      }
    }
    held.put_back(&mut self.list[id.0]);
  }

  fn button_held(&self, group: Group, button: GamepadButton) -> bool {
    self.list.iter().enumerate().any(|(index, pad)| {
      pad.connected && pad.buttons.down.contains(&button) && self.in_group(PadId(index), group)
    })
  }

  fn dir_held(&self, group: Group, dir: StickDirection) -> bool {
    self.list.iter().enumerate().any(|(index, pad)| {
      pad.connected && pad.dirs.down.contains(&dir) && self.in_group(PadId(index), group)
    })
  }

  fn pull_held(&self, group: Group, pull: PadTrigger) -> bool {
    self.list.iter().enumerate().any(|(index, pad)| {
      pad.connected && pad.pulls.down.contains(&pull) && self.in_group(PadId(index), group)
    })
  }

  /// Apply a button change (press sets, release clears); a press makes the
  /// pad its groups' last used and returns true
  fn set_button(&mut self, id: PadId, button: GamepadButton, pressed: bool) -> bool {
    let Some(pad) = self.list.get_mut(id.0).filter(|pad| pad.connected) else {
      return false;
    };
    if pressed {
      pad.buttons.press(button);
      for group in self.groups_of(id) {
        let combined = self.combined_mut(group);
        combined.buttons.press(button);
        combined.last_used = Some(id);
      }
    } else {
      pad.buttons.release(button);
      for group in self.groups_of(id) {
        if !self.button_held(group, button) {
          self.combined_mut(group).buttons.release(button);
        }
      }
    }
    pressed
  }

  /// Hold a button without a press, in the pad's view and its groups' (the
  /// press that joined a player); the pad becomes their last used
  fn hold_button(&mut self, id: PadId, button: GamepadButton) {
    let Some(pad) = self.list.get_mut(id.0).filter(|pad| pad.connected) else {
      return;
    };
    pad.buttons.down.insert(button);
    for group in self.groups_of(id) {
      let combined = self.combined_mut(group);
      combined.buttons.down.insert(button);
      combined.last_used = Some(id);
    }
  }

  /// Store one stick's raw position and its deadzoned value; a push past
  /// half makes the pad its groups' last used and the one their sticks
  /// read, and returns true
  fn set_stick(&mut self, id: PadId, stick: Stick, x: f32, y: f32) -> bool {
    let Some(pad) = self.list.get_mut(id.0).filter(|pad| pad.connected) else {
      return false;
    };
    let (dx, dy) = apply_deadzone(x, y, self.deadzones.stick);
    pad.raw[stick.index()] = (x, y);
    pad.sticks[stick.index()] = (dx, dy);
    // Digital directions read the deadzoned position: the 0.5 and 0.4
    // thresholds are measured after the deadzone
    for (direction, value) in [
      (Direction::Up, dy),
      (Direction::Down, -dy),
      (Direction::Right, dx),
      (Direction::Left, -dx),
    ] {
      self.set_stick_direction(id, StickDirection { stick, direction }, value);
    }
    let in_use = dx.hypot(dy) > IN_USE;
    let off_centre = self.off_centre(id);
    for group in self.groups_of(id) {
      let followed = self.combined(group).stick_pad;
      if in_use {
        let combined = self.combined_mut(group);
        combined.last_used = Some(id);
        combined.stick_pad = Some(id);
      } else if off_centre {
        // A gentle stick is followed while the followed pad's sticks rest
        if !followed.is_some_and(|followed| followed != id && self.off_centre(followed)) {
          self.combined_mut(group).stick_pad = Some(id);
        }
      } else if followed == Some(id) {
        self.follow_another_stick(group, id);
      }
    }
    in_use
  }

  /// Whether a connected pad has a stick out of its deadzone
  fn off_centre(&self, id: PadId) -> bool {
    self
      .list
      .get(id.0)
      .is_some_and(|pad| pad.connected && pad.sticks.iter().any(|&(x, y)| x != 0.0 || y != 0.0))
  }

  /// The group's followed pad's sticks came to rest (or it went): follow
  /// another of its pads' sticks that is off centre, if one is
  fn follow_another_stick(&mut self, group: Group, from: PadId) {
    if let Some(other) = (0..self.list.len())
      .map(PadId)
      .find(|&other| other != from && self.in_group(other, group) && self.off_centre(other))
    {
      self.combined_mut(group).stick_pad = Some(other);
    }
  }

  /// Update one stick direction's digital state: down past 0.5, up below 0.4
  fn set_stick_direction(&mut self, id: PadId, dir: StickDirection, value: f32) {
    let pad = &mut self.list[id.0];
    let down = pad.dirs.down.contains(&dir);
    if !down && value > DIGITAL_PRESS {
      pad.dirs.press(dir);
      for group in self.groups_of(id) {
        self.combined_mut(group).dirs.press(dir);
      }
    } else if down && value < DIGITAL_RELEASE {
      pad.dirs.release(dir);
      for group in self.groups_of(id) {
        if !self.dir_held(group, dir) {
          self.combined_mut(group).dirs.release(dir);
        }
      }
    }
  }

  /// Store a trigger's raw value and its deadzoned one, and update its
  /// pull (down past 0.5 after the deadzone, up below 0.4); a pull past half
  /// makes the pad the one its groups' triggers read
  fn set_trigger(&mut self, id: PadId, trigger: PadTrigger, value: f32) {
    let deadzone = self.deadzones.trigger;
    let Some(pad) = self.list.get_mut(id.0).filter(|pad| pad.connected) else {
      return;
    };
    let pulled = apply_trigger_deadzone(value, deadzone);
    pad.raw_triggers[trigger.index()] = value;
    pad.triggers[trigger.index()] = pulled;
    self.set_pull(id, trigger, pulled);
    if pulled > IN_USE {
      for group in self.groups_of(id) {
        self.combined_mut(group).trigger_pad = Some(id);
      }
    }
  }

  /// Update one trigger's pull from its deadzoned value: down past 0.5, up
  /// below 0.4
  fn set_pull(&mut self, id: PadId, trigger: PadTrigger, pulled: f32) {
    let pad = &mut self.list[id.0];
    let down = pad.pulls.down.contains(&trigger);
    if !down && pulled > DIGITAL_PRESS {
      pad.pulls.press(trigger);
      for group in self.groups_of(id) {
        self.combined_mut(group).pulls.press(trigger);
      }
    } else if down && pulled < DIGITAL_RELEASE {
      pad.pulls.release(trigger);
      for group in self.groups_of(id) {
        if !self.pull_held(group, trigger) {
          self.combined_mut(group).pulls.release(trigger);
        }
      }
    }
  }

  /// Read every pad's sticks and triggers again with new deadzones, and
  /// their digital directions and pulls with them (a held stick that the
  /// new deadzone takes below 0.4 is released, one it takes past 0.5
  /// pressed). In a fixed step, whose readers may have run, the digital
  /// side waits for the next frame's start, so each view sees the press or
  /// release once, as an event arriving then
  pub(super) fn set_deadzones(&mut self, deadzones: Deadzones) {
    self.deadzones = deadzones;
    for pad in &mut self.list {
      for (stick, &(x, y)) in pad.sticks.iter_mut().zip(&pad.raw) {
        *stick = apply_deadzone(x, y, deadzones.stick);
      }
      for (trigger, &raw) in pad.triggers.iter_mut().zip(&pad.raw_triggers) {
        *trigger = apply_trigger_deadzone(raw, deadzones.trigger);
      }
    }
    if self.in_step {
      self.digital_stale = true;
    } else {
      self.refresh_digital();
    }
  }

  /// Bring the digital directions and pulls in line with the deadzoned
  /// values (after a deadzone change in a fixed step, at the frame's start)
  pub(super) fn refresh_digital_if_stale(&mut self) {
    if std::mem::take(&mut self.digital_stale) {
      self.refresh_digital();
    }
  }

  fn refresh_digital(&mut self) {
    for index in 0..self.list.len() {
      let pad = &self.list[index];
      if !pad.connected {
        continue;
      }
      let (sticks, triggers) = (pad.sticks, pad.triggers);
      let id = PadId(index);
      for (stick, (dx, dy)) in [Stick::Left, Stick::Right].into_iter().zip(sticks) {
        for (direction, value) in [
          (Direction::Up, dy),
          (Direction::Down, -dy),
          (Direction::Right, dx),
          (Direction::Left, -dx),
        ] {
          self.set_stick_direction(id, StickDirection { stick, direction }, value);
        }
      }
      for (trigger, pulled) in [PadTrigger::Left, PadTrigger::Right]
        .into_iter()
        .zip(triggers)
      {
        self.set_pull(id, trigger, pulled);
      }
    }
  }

  fn all_combined_mut(&mut self) -> impl Iterator<Item = &mut Combined> {
    std::iter::once(&mut self.every).chain(self.players.iter_mut())
  }

  /// Forget the frame view's one-shots
  pub(super) fn end_frame(&mut self) {
    for combined in self.all_combined_mut() {
      combined.end_frame();
    }
    for pad in &mut self.list {
      pad.buttons.end_frame();
      pad.dirs.end_frame();
      pad.pulls.end_frame();
    }
  }

  /// A fixed step starts: releases made in the step before are this step's
  pub(super) fn step_starts(&mut self) {
    self.in_step = true;
    for combined in self.all_combined_mut() {
      combined.step_starts();
    }
  }

  /// Forget the fixed view's one-shots (a fixed step has seen them)
  pub(super) fn end_fixed(&mut self) {
    for combined in self.all_combined_mut() {
      combined.end_fixed();
    }
    for pad in &mut self.list {
      pad.buttons.end_fixed();
      pad.dirs.end_fixed();
      pad.pulls.end_fixed();
    }
  }

  /// Take a button's press back from every pad, every group and both views
  pub(super) fn hide_button_press(&mut self, button: GamepadButton) {
    for combined in self.all_combined_mut() {
      combined.buttons.hide_press(&button);
    }
    for pad in &mut self.list {
      pad.buttons.hide_press(&button);
    }
  }

  /// Take a stick direction's press back from every pad, every group and
  /// both views
  pub(super) fn hide_dir_press(&mut self, dir: StickDirection) {
    for combined in self.all_combined_mut() {
      combined.dirs.hide_press(&dir);
    }
    for pad in &mut self.list {
      pad.dirs.hide_press(&dir);
    }
  }

  /// Take a trigger pull's press back from every pad, every group and both
  /// views
  pub(super) fn hide_pull_press(&mut self, pull: PadTrigger) {
    for combined in self.all_combined_mut() {
      combined.pulls.hide_press(&pull);
    }
    for pad in &mut self.list {
      pad.pulls.hide_press(&pull);
    }
  }
}

/// What a pad holds, taken out of it while its groups are updated
struct Held {
  buttons: HashSet<GamepadButton>,
  dirs: HashSet<StickDirection>,
  pulls: HashSet<PadTrigger>,
}

impl Held {
  fn take(pad: &mut Pad) -> Held {
    Held {
      buttons: std::mem::take(&mut pad.buttons.down),
      dirs: std::mem::take(&mut pad.dirs.down),
      pulls: std::mem::take(&mut pad.pulls.down),
    }
  }

  fn clear(&mut self) {
    self.buttons.clear();
    self.dirs.clear();
    self.pulls.clear();
  }

  fn put_back(self, pad: &mut Pad) {
    pad.buttons.down = self.buttons;
    pad.dirs.down = self.dirs;
    pad.pulls.down = self.pulls;
  }
}

/// One pad's input, read through the same one-shot, consume and block rules
/// as the `gamepad_*` reads (`Input::pad`)
#[derive(Debug, Clone, Copy)]
pub struct PadView<'a> {
  input: &'a Input,
  id: PadId,
  pad: &'a Pad,
}

impl PadView<'_> {
  pub fn id(&self) -> PadId {
    self.id
  }

  /// The pad's name, as the system reports it ("Virtual pad" for scripted input)
  pub fn name(&self) -> &str {
    &self.pad.name
  }

  /// The family its prompts are labelled for (from its name)
  pub fn family(&self) -> PadFamily {
    PadFamily::from_name(&self.pad.name)
  }

  /// False once the pad has gone: its view reads the releases of what it
  /// held for that frame, then nothing
  pub fn connected(&self) -> bool {
    self.pad.connected
  }

  pub fn button_down(&self, button: GamepadButton) -> bool {
    !self.input.keys_blocked()
      && !self.input.consumed_gamepad.contains(&button)
      && self.pad.buttons.down.contains(&button)
  }

  /// A one-shot, read as `Input::gamepad_button_pressed` reads it
  pub fn button_pressed(&self, button: GamepadButton) -> bool {
    !self.input.keys_blocked()
      && !self.input.consumed_gamepad.contains(&button)
      && self.input.one_shot(
        &self.pad.buttons.pressed,
        &self.pad.buttons.pressed_fixed,
        &button,
      )
  }

  pub fn button_released(&self, button: GamepadButton) -> bool {
    self.input.one_shot(
      &self.pad.buttons.released,
      &self.pad.buttons.released_fixed,
      &button,
    )
  }

  /// Whether a stick is held past the digital threshold in a direction
  pub fn stick_direction_down(&self, direction: StickDirection) -> bool {
    !self.input.keys_blocked()
      && !self.input.consumed_stick_dirs.contains(&direction)
      && self.pad.dirs.down.contains(&direction)
  }

  pub fn stick_direction_pressed(&self, direction: StickDirection) -> bool {
    !self.input.keys_blocked()
      && !self.input.consumed_stick_dirs.contains(&direction)
      && self.input.one_shot(
        &self.pad.dirs.pressed,
        &self.pad.dirs.pressed_fixed,
        &direction,
      )
  }

  pub fn stick_direction_released(&self, direction: StickDirection) -> bool {
    self.input.one_shot(
      &self.pad.dirs.released,
      &self.pad.dirs.released_fixed,
      &direction,
    )
  }

  /// A stick's position with the deadzone applied (-1..1 each axis, +y up)
  pub fn stick(&self, stick: Stick) -> Vec2 {
    if self.input.keys_blocked() {
      return Vec2::ZERO;
    }
    Vec2::from(self.pad.sticks[stick.index()])
  }

  /// A stick's position as the pad reports it
  pub fn stick_raw(&self, stick: Stick) -> Vec2 {
    if self.input.keys_blocked() {
      return Vec2::ZERO;
    }
    Vec2::from(self.pad.raw[stick.index()])
  }

  /// A trigger's value with the deadzone applied, 0 to 1
  pub fn trigger(&self, trigger: PadTrigger) -> f32 {
    if self.input.keys_blocked() {
      return 0.0;
    }
    self.pad.triggers[trigger.index()]
  }

  /// A trigger's value as the pad reports it
  pub fn trigger_raw(&self, trigger: PadTrigger) -> f32 {
    if self.input.keys_blocked() {
      return 0.0;
    }
    self.pad.raw_triggers[trigger.index()]
  }
}

impl Input {
  /// The connected pads, in id order
  pub fn pads(&self) -> impl Iterator<Item = PadId> + '_ {
    self.pads.connected().map(|(id, _)| id)
  }

  /// One pad's input. A pad that has gone still has a view (reading the
  /// releases of what it held, then nothing); an id never seen has none.
  pub fn pad(&self, id: PadId) -> Option<PadView<'_>> {
    let pad = self.pads.list.get(id.0)?;
    Some(PadView {
      input: self,
      id,
      pad,
    })
  }

  /// The last used pad of every pad, whichever player has it (a press, or
  /// a stick past half), else the first connected: the pad prompts and the
  /// UI follow (`gamepad_name`, `pad_family`)
  pub fn primary_pad(&self) -> Option<PadId> {
    self.pads.primary(Group::Every)
  }

  /// The pad virtual pad `number` is, once scripted input has connected it
  pub(crate) fn virtual_pad(&self, number: u8) -> Option<PadId> {
    self.pads.find(PadSource::Virtual(number))
  }

  /// A pad press waiting for the next fixed step (scripted input)
  pub(crate) fn virtual_pad_press_pending(&self, number: u8, button: GamepadButton) -> bool {
    self
      .virtual_pad(number)
      .and_then(|id| self.pads.list.get(id.0))
      .is_some_and(|pad| pad.buttons.pressed_fixed.contains(&button))
  }

  pub(crate) fn handle_gamepad_connected(
    &mut self,
    id: gilrs::GamepadId,
    name: String,
    uuid: [u8; 16],
    force_feedback: bool,
  ) {
    self.gilrs_connected(usize::from(id), uuid, name, force_feedback);
  }

  pub(super) fn gilrs_connected(
    &mut self,
    id: usize,
    uuid: [u8; 16],
    name: String,
    force_feedback: bool,
  ) {
    let (pad, new) = self.pads.connect(PadSource::Gilrs { id, uuid }, || name);
    self.pads.list[pad.0].force_feedback = force_feedback;
    if new {
      log::info!("Connected: {} (pad {})", self.pads.list[pad.0].name, pad.0);
    }
  }

  /// Whether a gilrs pad is connected here (the engine connects the pads
  /// gilrs found at start)
  pub(crate) fn tracks_gilrs_pad(&self, id: gilrs::GamepadId) -> bool {
    self.pads.find_gilrs(usize::from(id)).is_some()
  }

  pub(crate) fn handle_gamepad_disconnected(&mut self, id: gilrs::GamepadId) {
    self.gilrs_disconnected(usize::from(id));
  }

  pub(super) fn gilrs_disconnected(&mut self, id: usize) {
    if let Some(pad) = self.pads.find_gilrs(id) {
      log::info!(
        "Disconnected: {} (pad {})",
        self.pads.list[pad.0].name,
        pad.0
      );
      self.disconnect_pad(pad);
    }
  }

  /// A connected pad went: its rumble stops, its player hears of it, and
  /// what it held is released
  fn disconnect_pad(&mut self, pad: PadId) {
    self.rumbles.gone(pad);
    self.pad_lost(pad);
    self.pads.disconnect(pad);
  }

  pub(crate) fn handle_gamepad_button(
    &mut self,
    id: gilrs::GamepadId,
    button: gilrs::Button,
    pressed: bool,
  ) {
    self.gilrs_button(usize::from(id), button, pressed);
  }

  pub(super) fn gilrs_button(&mut self, id: usize, button: gilrs::Button, pressed: bool) {
    let (Some(pad), Some(button)) = (self.pads.find_gilrs(id), GamepadButton::from_gilrs(button))
    else {
      return;
    };
    self.set_pad_button(pad, button, pressed);
  }

  /// Apply a button change to a pad (press sets, release clears); while
  /// players join, a press on an unassigned pad joins first
  fn set_pad_button(&mut self, pad: PadId, button: GamepadButton, pressed: bool) {
    if pressed && self.join_with(pad) {
      // The joining press presses nothing, for its player or the UI
      self.pads.hold_button(pad, button);
      self.last_device = InputDevice::Gamepad;
      return;
    }
    if self.pads.set_button(pad, button, pressed) {
      self.last_device = InputDevice::Gamepad;
    }
  }

  fn set_pad_stick(&mut self, pad: PadId, stick: Stick, x: f32, y: f32) {
    if self.pads.set_stick(pad, stick, x, y) {
      self.last_device = InputDevice::Gamepad;
    }
  }

  pub(crate) fn handle_gamepad_axis(
    &mut self,
    id: gilrs::GamepadId,
    axis: gilrs::Axis,
    value: f32,
  ) {
    let Some(pad) = self.pads.find_gilrs(usize::from(id)) else {
      return;
    };
    let [(lx, ly), (rx, ry)] = self.pads.list[pad.0].raw;
    use gilrs::Axis;
    match axis {
      Axis::LeftStickX => self.set_pad_stick(pad, Stick::Left, value, ly),
      Axis::LeftStickY => self.set_pad_stick(pad, Stick::Left, lx, value),
      Axis::RightStickX => self.set_pad_stick(pad, Stick::Right, value, ry),
      Axis::RightStickY => self.set_pad_stick(pad, Stick::Right, rx, value),
      // Triggers arrive as LeftTrigger2/RightTrigger2 button-changed events
      _ => {}
    }
  }

  pub(crate) fn handle_gamepad_trigger(
    &mut self,
    id: gilrs::GamepadId,
    button: gilrs::Button,
    value: f32,
  ) {
    let Some(pad) = self.pads.find_gilrs(usize::from(id)) else {
      return;
    };
    use gilrs::Button;
    match button {
      Button::LeftTrigger2 => self.pads.set_trigger(pad, PadTrigger::Left, value),
      Button::RightTrigger2 => self.pads.set_trigger(pad, PadTrigger::Right, value),
      _ => {}
    }
  }

  /// Virtual pad `number`, connected if it is not (scripted and headless
  /// input); none past the last of `VIRTUAL_PADS`
  pub(super) fn connect_virtual_pad(&mut self, number: u8) -> Option<PadId> {
    if number >= VIRTUAL_PADS {
      crate::warn_once!(
        "virtual pad {number} ignored: scripted input drives pads 0 to {}",
        VIRTUAL_PADS - 1
      );
      return None;
    }
    let (pad, _) = self.pads.connect(PadSource::Virtual(number), || {
      if number == 0 {
        "Virtual pad".to_string()
      } else {
        format!("Virtual pad {number}")
      }
    });
    Some(pad)
  }

  pub(super) fn virtual_pad_button(&mut self, number: u8, button: GamepadButton, pressed: bool) {
    if let Some(pad) = self.connect_virtual_pad(number) {
      self.set_pad_button(pad, button, pressed);
    }
  }

  pub(super) fn virtual_pad_stick(&mut self, number: u8, stick: Stick, x: f32, y: f32) {
    if let Some(pad) = self.connect_virtual_pad(number) {
      self.set_pad_stick(pad, stick, x, y);
    }
  }

  pub(super) fn virtual_pad_trigger(&mut self, number: u8, trigger: PadTrigger, value: f32) {
    if let Some(pad) = self.connect_virtual_pad(number) {
      self.pads.set_trigger(pad, trigger, value);
    }
  }

  pub(super) fn virtual_pad_disconnected(&mut self, number: u8) {
    if let Some(pad) = self.virtual_pad(number) {
      self.disconnect_pad(pad);
    }
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  use crate::core::input::tests::frame;

  fn button(pad: u8, button: GamepadButton, pressed: bool) -> InputEvent {
    InputEvent::VirtualPadButton {
      pad,
      button,
      pressed,
    }
  }

  fn stick(pad: u8, x: f32, y: f32) -> InputEvent {
    InputEvent::VirtualPadStick {
      pad,
      stick: Stick::Left,
      x,
      y,
    }
  }

  #[test]
  fn every_connected_pad_is_tracked() {
    let mut input = Input::new();
    frame(
      &mut input,
      vec![
        InputEvent::VirtualPadConnected(0),
        InputEvent::VirtualPadConnected(1),
        InputEvent::VirtualPadConnected(2),
      ],
    );
    let pads: Vec<PadId> = input.pads().collect();
    assert_eq!(
      pads.iter().map(|p| p.index()).collect::<Vec<_>>(),
      [0, 1, 2]
    );
    frame(
      &mut input,
      vec![
        button(1, GamepadButton::South, true),
        stick(2, 0.0, 1.0),
        InputEvent::VirtualPadTrigger {
          pad: 2,
          trigger: PadTrigger::Right,
          value: 0.75,
        },
      ],
    );
    let Some(one) = input.pad(pads[1]) else {
      panic!("pad 1 is connected");
    };
    assert_eq!(one.name(), "Virtual pad 1");
    assert!(one.button_pressed(GamepadButton::South) && one.button_down(GamepadButton::South));
    assert_eq!(one.stick(Stick::Left), Vec2::ZERO);
    let Some(zero) = input.pad(pads[0]) else {
      panic!("pad 0 is connected");
    };
    assert!(
      !zero.button_down(GamepadButton::South),
      "each pad has its own buttons"
    );
    let Some(two) = input.pad(pads[2]) else {
      panic!("pad 2 is connected");
    };
    assert!((two.stick(Stick::Left).y - 1.0).abs() < 1e-5);
    // After the trigger's 0.05 deadzone
    assert!((two.trigger(PadTrigger::Right) - 0.7 / 0.95).abs() < 1e-6);
    assert_eq!(two.trigger_raw(PadTrigger::Right), 0.75);

    // The one-shot rule holds per pad
    input.set_fixed_step(0);
    assert!(
      input
        .pad(pads[1])
        .is_some_and(|p| p.button_pressed(GamepadButton::South))
    );
    input.set_fixed_step(1);
    assert!(
      input
        .pad(pads[1])
        .is_some_and(|p| !p.button_pressed(GamepadButton::South))
    );
    assert!(
      input
        .pad(pads[1])
        .is_some_and(|p| p.button_down(GamepadButton::South))
    );
    input.end_fixed_steps(true);

    // So do consuming and blocking
    frame(&mut input, vec![button(2, GamepadButton::East, true)]);
    input.consume_gamepad_button(GamepadButton::East);
    assert!(
      input
        .pad(pads[2])
        .is_some_and(|p| !p.button_pressed(GamepadButton::East))
    );
    input.set_fixed_step(0);
    assert!(
      input
        .pad(pads[2])
        .is_some_and(|p| !p.button_pressed(GamepadButton::East)),
      "consumed from the fixed view too"
    );
    input.end_fixed_steps(true);
    input.block_all();
    assert!(
      input
        .pad(pads[1])
        .is_some_and(|p| !p.button_down(GamepadButton::South))
    );
    assert!(
      input
        .pad(pads[2])
        .is_some_and(|p| p.stick(Stick::Left) == Vec2::ZERO)
    );
    input.unblock();

    // A pad that goes releases what it held once, then reads nothing
    frame(
      &mut input,
      vec![
        InputEvent::VirtualPadDisconnected(1),
        InputEvent::VirtualPadDisconnected(2),
      ],
    );
    assert_eq!(input.pads().map(PadId::index).collect::<Vec<_>>(), [0]);
    let Some(one) = input.pad(pads[1]) else {
      panic!("a pad that went keeps its view");
    };
    assert!(!one.connected());
    assert!(one.button_released(GamepadButton::South) && !one.button_down(GamepadButton::South));
    assert!(input.gamepad_button_released(GamepadButton::South));
    assert!(!input.gamepad_button_down(GamepadButton::South));
    assert!(
      input
        .pad(pads[2])
        .is_some_and(|p| p.stick(Stick::Left) == Vec2::ZERO && p.trigger(PadTrigger::Right) == 0.0)
    );
    frame(&mut input, vec![]);
    assert!(
      input
        .pad(pads[1])
        .is_some_and(|p| !p.button_released(GamepadButton::South))
    );
    assert!(!input.gamepad_button_released(GamepadButton::South));
  }

  #[test]
  fn the_primary_pad_is_the_last_used() {
    let mut input = Input::new();
    assert_eq!(input.primary_pad(), None);
    frame(
      &mut input,
      vec![
        InputEvent::VirtualPadConnected(0),
        InputEvent::VirtualPadConnected(1),
      ],
    );
    let pads: Vec<PadId> = input.pads().collect();
    assert_eq!(
      input.primary_pad(),
      Some(pads[0]),
      "the first connected, until one is used"
    );
    assert_eq!(input.gamepad_name(), "Virtual pad");
    frame(&mut input, vec![button(1, GamepadButton::South, true)]);
    assert_eq!(input.primary_pad(), Some(pads[1]));
    assert_eq!(input.gamepad_name(), "Virtual pad 1");
    assert_eq!(input.last_device(), InputDevice::Gamepad);
    frame(&mut input, vec![stick(0, 0.3, 0.0)]);
    assert_eq!(
      input.primary_pad(),
      Some(pads[1]),
      "a stick under half is not a use"
    );
    frame(&mut input, vec![stick(0, 0.9, 0.0)]);
    assert_eq!(input.primary_pad(), Some(pads[0]));
    frame(&mut input, vec![InputEvent::VirtualPadDisconnected(0)]);
    assert_eq!(
      input.primary_pad(),
      Some(pads[1]),
      "the last used went: the first connected"
    );
  }

  #[test]
  fn a_second_pad_changes_nothing_for_a_one_player_game() {
    let mut input = Input::new();
    input
      .actions_mut()
      .bind("jump", [Binding::Pad(GamepadButton::South)]);
    let left = StickDirection {
      stick: Stick::Left,
      direction: Direction::Left,
    };
    frame(
      &mut input,
      vec![stick(0, -1.0, 0.0), button(0, GamepadButton::West, true)],
    );
    assert!(input.left_stick().0 < -0.99);

    frame(
      &mut input,
      vec![
        InputEvent::VirtualPadConnected(1),
        button(1, GamepadButton::South, true),
      ],
    );
    assert!(input.gamepad_button_pressed(GamepadButton::South));
    assert!(input.action_pressed("jump"));
    assert!(input.left_stick().0 < -0.99, "the stick still reads pad 0");
    assert!(input.stick_direction_down(left));
    assert!(
      input.gamepad_button_down(GamepadButton::West),
      "pad 0's held button stays held"
    );

    // Pad 1 pressing and releasing what pad 0 holds releases nothing
    frame(&mut input, vec![button(1, GamepadButton::West, true)]);
    assert!(
      !input.gamepad_button_pressed(GamepadButton::West),
      "already held"
    );
    frame(&mut input, vec![button(1, GamepadButton::West, false)]);
    assert!(input.gamepad_button_down(GamepadButton::West));
    assert!(!input.gamepad_button_released(GamepadButton::West));

    frame(&mut input, vec![stick(1, 0.3, 0.0)]);
    assert!(input.left_stick().0 < -0.99, "under half: still pad 0");
    frame(&mut input, vec![stick(1, 0.8, 0.0)]);
    assert!(input.left_stick().0 > 0.5, "past half: pad 1's stick");
  }

  #[test]
  fn two_pads_pressing_one_button_in_a_frame_press_it_once() {
    let mut input = Input::new();
    input
      .actions_mut()
      .bind("jump", [Binding::Pad(GamepadButton::South)]);
    frame(
      &mut input,
      vec![
        button(0, GamepadButton::South, true),
        button(1, GamepadButton::South, true),
      ],
    );
    assert!(input.gamepad_button_pressed(GamepadButton::South) && input.action_pressed("jump"));
    let pads: Vec<PadId> = input.pads().collect();
    assert!(pads.iter().all(|&id| {
      input
        .pad(id)
        .is_some_and(|p| p.button_pressed(GamepadButton::South))
    }));
    input.set_fixed_step(0);
    assert!(input.action_pressed("jump"));
    input.set_fixed_step(1);
    assert!(!input.action_pressed("jump"), "one press, seen once");
    input.end_fixed_steps(true);
    frame(&mut input, vec![button(0, GamepadButton::South, false)]);
    assert!(input.gamepad_button_down(GamepadButton::South));
    assert!(!input.gamepad_button_released(GamepadButton::South));
    frame(&mut input, vec![button(1, GamepadButton::South, false)]);
    assert!(input.gamepad_button_released(GamepadButton::South));
  }

  #[test]
  fn a_pulled_trigger_moves_with_its_pad_and_is_released_when_it_goes() {
    let mut input = Input::new();
    input.actions_mut().bind(
      "fire",
      [Binding::Axis {
        axis: PadAxis::RightTrigger,
        sign: AxisSign::Positive,
      }],
    );
    let pull = |value| InputEvent::VirtualPadTrigger {
      pad: 1,
      trigger: PadTrigger::Right,
      value,
    };
    frame(
      &mut input,
      vec![InputEvent::VirtualPadConnected(0), pull(0.9)],
    );
    assert!(input.action_held("fire"), "player 0 has the unassigned pad");
    let pads: Vec<PadId> = input.pads().collect();
    input.assign_pad(pads[1], PlayerId(1));
    assert!(input.action_released("fire") && !input.action_held("fire"));
    let two = input.player(PlayerId(1));
    assert!(two.action_held("fire") && !two.action_pressed("fire"));
    frame(&mut input, vec![InputEvent::VirtualPadDisconnected(1)]);
    let two = input.player(PlayerId(1));
    assert!(two.action_released("fire") && !two.action_held("fire"));
  }

  #[test]
  fn a_pad_going_while_another_holds_its_button_releases_nothing() {
    let mut input = Input::new();
    frame(&mut input, vec![button(0, GamepadButton::South, true)]);
    frame(&mut input, vec![button(1, GamepadButton::South, true)]);
    let pads: Vec<PadId> = input.pads().collect();
    frame(&mut input, vec![InputEvent::VirtualPadDisconnected(0)]);
    assert!(
      input
        .pad(pads[0])
        .is_some_and(|p| p.button_released(GamepadButton::South)),
      "the pad that went releases it in its own view"
    );
    assert!(input.gamepad_button_down(GamepadButton::South));
    assert!(!input.gamepad_button_released(GamepadButton::South));
    input.set_fixed_step(0);
    assert!(!input.gamepad_button_released(GamepadButton::South));
    input.end_fixed_steps(true);
    frame(&mut input, vec![button(1, GamepadButton::South, false)]);
    assert!(input.gamepad_button_released(GamepadButton::South));
  }

  #[test]
  fn a_gentle_stick_is_not_lost_to_another_pad() {
    let mut input = Input::new();
    frame(
      &mut input,
      vec![
        InputEvent::VirtualPadConnected(0),
        InputEvent::VirtualPadConnected(1),
      ],
    );
    frame(&mut input, vec![stick(0, -0.3, 0.0)]);
    assert!(input.left_stick().0 < -0.1, "a slow walk on pad 0");
    frame(&mut input, vec![button(1, GamepadButton::South, true)]);
    assert!(
      input.left_stick().0 < -0.1,
      "pad 1's button leaves pad 0's stick read"
    );
    frame(&mut input, vec![stick(1, 0.3, 0.0)]);
    assert!(
      input.left_stick().0 < -0.1,
      "pad 1's gentle stick waits while pad 0's is off centre"
    );
    frame(&mut input, vec![stick(0, 0.0, 0.0)]);
    assert!(
      input.left_stick().0 > 0.1,
      "pad 0 centred: the reads follow pad 1's stick, still held"
    );
  }

  #[test]
  fn a_virtual_pad_past_the_last_is_ignored() {
    let mut input = Input::new();
    for _ in 0..5 {
      frame(
        &mut input,
        vec![button(VIRTUAL_PADS, GamepadButton::South, true)],
      );
    }
    assert_eq!(input.pads().count(), 0);
    assert!(!input.gamepad_button_down(GamepadButton::South));
  }

  #[test]
  fn a_pad_that_reconnects_keeps_its_id() {
    let mut input = Input::new();
    let (first, second, third) = ([1; 16], [2; 16], [3; 16]);
    input.gilrs_connected(3, first, "Pad A".into(), false);
    input.gilrs_connected(4, second, "Pad B".into(), false);
    let pads: Vec<PadId> = input.pads().collect();
    assert_eq!(pads.iter().map(|p| p.index()).collect::<Vec<_>>(), [0, 1]);
    input.gilrs_button(3, gilrs::Button::South, true);
    input.gilrs_disconnected(3);
    assert_eq!(input.pads().collect::<Vec<_>>(), [pads[1]]);

    // The same gilrs id back (Windows and Linux keep it)
    input.gilrs_connected(3, first, "Pad A".into(), false);
    assert_eq!(input.pads().collect::<Vec<_>>(), pads);
    assert!(
      input
        .pad(pads[0])
        .is_some_and(|p| !p.button_down(GamepadButton::South))
    );

    // A new gilrs id with the same UUID (macOS numbers a reconnect anew)
    input.gilrs_disconnected(3);
    input.gilrs_connected(7, first, "Pad A".into(), false);
    assert_eq!(input.pads().collect::<Vec<_>>(), pads);
    input.gilrs_button(7, gilrs::Button::East, true);
    assert!(
      input
        .pad(pads[0])
        .is_some_and(|p| p.button_down(GamepadButton::East))
    );

    // Another pad gets the next id
    input.gilrs_connected(8, third, "Pad C".into(), false);
    assert_eq!(
      input.pads().map(PadId::index).collect::<Vec<_>>(),
      [0, 1, 2]
    );

    // A virtual pad comes back to its id too
    frame(&mut input, vec![InputEvent::VirtualPadConnected(2)]);
    let virtual_two = input.virtual_pad(2);
    frame(&mut input, vec![InputEvent::VirtualPadDisconnected(2)]);
    assert_eq!(input.virtual_pad(2), None);
    frame(&mut input, vec![InputEvent::VirtualPadConnected(2)]);
    assert!(virtual_two.is_some());
    assert_eq!(input.virtual_pad(2), virtual_two);
  }
}
