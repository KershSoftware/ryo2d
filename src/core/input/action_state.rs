//! What each action keeps from frame to frame, per player: its last press
//! (`action_pressed_within`), its consumption (`consume_action`), whether it
//! was held when the frame began (so switching its group off or rebinding
//! it releases it once), and the warning for a name that was never bound.

use super::oneshot::OneShots;
use super::pads::Group;
use super::*;

/// A flag read through the one-shot rule, seen once by per-frame code and
/// once by fixed-step code. Raised outside the fixed steps: the frame view
/// until the next frame, and the first fixed step that runs. Raised inside a
/// step (after that step's readers may have run): the next step, in this
/// frame or the next, and the next frame's frame view.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct OneShotFlag {
  frame: bool,
  fixed: bool,
  /// Raised in a step: the frame view's next frame
  late_frame: bool,
  /// Raised in a step: waiting for the next step to start
  late_armed: bool,
  /// Raised in an earlier step: seen by this step
  late_visible: bool,
}

impl OneShotFlag {
  fn set(&mut self, in_step: bool) {
    if in_step {
      self.late_frame = true;
      self.late_armed = true;
    } else {
      self.frame = true;
      self.fixed = true;
    }
  }

  fn visible(self, view: OneShots) -> bool {
    match view {
      OneShots::Frame => self.frame,
      OneShots::Fixed => self.fixed || self.late_visible,
      OneShots::Suppressed => self.late_visible,
    }
  }

  /// A new frame: the frame view's flag is the one raised in last frame's
  /// steps
  fn next_frame(&mut self) {
    self.frame = std::mem::take(&mut self.late_frame);
  }

  /// A step starts: the previous step saw what it could; one raised since
  /// is this step's. Whether it is still waiting on a step
  fn step_starts(&mut self) -> bool {
    self.late_visible = std::mem::take(&mut self.late_armed);
    self.late_visible
  }

  /// The steps of a frame ran: they saw the fixed view
  fn seen_by_the_steps(&mut self) {
    self.fixed = false;
    self.late_visible = false;
  }
}

/// One action's state for each player
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct ActionState {
  /// When each player last pressed it, by the game clock, in an earlier
  /// frame; `NEG_INFINITY` when never, or since it was consumed
  last_press: [f64; PLAYERS as usize],
  /// Consumed this frame: its presses read as nothing (its hold stays)
  press_taken: [bool; PLAYERS as usize],
  /// A scene change this frame: this frame's press is not buffered
  unbuffered: [bool; PLAYERS as usize],
  /// Consumed before a fixed step saw its press: the fixed view's press
  /// stays hidden until a step runs or a new press comes
  taken_fixed: [bool; PLAYERS as usize],
  /// Held when the frame began
  held: [bool; PLAYERS as usize],
  /// Released once by its group switching off or its bindings changing,
  /// read while it is not held
  released: [OneShotFlag; PLAYERS as usize],
}

impl Default for ActionState {
  fn default() -> Self {
    ActionState {
      last_press: [f64::NEG_INFINITY; PLAYERS as usize],
      press_taken: [false; PLAYERS as usize],
      unbuffered: [false; PLAYERS as usize],
      taken_fixed: [false; PLAYERS as usize],
      held: [false; PLAYERS as usize],
      released: [OneShotFlag::default(); PLAYERS as usize],
    }
  }
}

impl ActionState {
  /// Release it once for every player holding it (`in_step`: raised while
  /// a fixed step runs); whether a release was raised in a step
  pub(super) fn release_if_held(&mut self, in_step: bool) -> bool {
    let mut late = false;
    for (held, released) in self.held.iter().zip(&mut self.released) {
      if *held {
        released.set(in_step);
        late |= in_step;
      }
    }
    late
  }

  /// Take this frame's press from every player, as consuming it would: it
  /// reads not pressed for the rest of the frame and in the fixed step that
  /// would carry it; the hold stays
  pub(super) fn take_press(&mut self) {
    self.press_taken = [true; PLAYERS as usize];
    self.taken_fixed = [true; PLAYERS as usize];
    self.forget_presses();
  }

  /// Forget every player's buffered press
  pub(super) fn forget_presses(&mut self) {
    self.last_press = [f64::NEG_INFINITY; PLAYERS as usize];
  }
}

/// The closest of `names` to `name` by edit distance (the first bound of
/// those as close)
pub(super) fn closest<'a>(name: &str, names: impl Iterator<Item = &'a str>) -> Option<&'a str> {
  names
    .map(|candidate| (edit_distance(name, candidate), candidate))
    .min_by_key(|&(distance, _)| distance)
    .map(|(_, candidate)| candidate)
}

/// Levenshtein distance over characters
fn edit_distance(a: &str, b: &str) -> usize {
  let b: Vec<char> = b.chars().collect();
  let mut row: Vec<usize> = (0..=b.len()).collect();
  for (i, ca) in a.chars().enumerate() {
    let mut diagonal = row[0];
    row[0] = i + 1;
    for (j, &cb) in b.iter().enumerate() {
      let above = row[j + 1];
      row[j + 1] = (above + 1)
        .min(row[j] + 1)
        .min(diagonal + usize::from(ca != cb));
      diagonal = above;
    }
  }
  row[b.len()]
}

/// The player a group's reads are, if it is one player's
fn player_of(group: Group) -> Option<usize> {
  match group {
    Group::Player(player) => Some(usize::from(player)),
    Group::Every => None,
  }
}

impl Input {
  /// Whether `name` was pressed in the last `seconds` of the game clock on
  /// player 0's devices, and not consumed since (`player` reads the
  /// others). A press this frame counts in every fixed step, not only the
  /// first; a paused game clock does not age a press, and a press made
  /// while it is paused is not kept. It reads false while `block_all` is
  /// on, and the press is still there once unblocked.
  pub fn action_pressed_within(&self, name: &str, seconds: f32) -> bool {
    self.action_pressed_within_in(name, Group::Player(0), seconds)
  }

  /// Take the action's press from player 0 (`player_mut` takes another
  /// player's): it reads as not pressed for the rest of the frame (nor in
  /// the fixed step that would carry it), and its buffered press is gone.
  /// Its hold stays: `action_held` reads the binding while it is down, so a
  /// buffered jump consumed in one fixed step is still held in the next. A vector or 1D action's parts are consumed
  /// with it. Other players, other actions sharing its bindings, its
  /// analogue reads and the raw key and button reads are left alone. Like
  /// the other consuming calls it does nothing while `block_all` is on.
  pub fn consume_action(&mut self, name: &str) {
    self.consume_action_of(name, 0);
  }

  /// The game clock the buffered presses are timed by, in seconds
  pub(crate) fn clock(&self) -> f64 {
    self.clock
  }

  /// The game clock, set by the engine each frame after `begin_frame`
  pub(crate) fn set_clock(&mut self, seconds: f64, paused: bool) {
    self.clock = seconds;
    self.clock_paused = paused;
  }

  /// The entry of the action `name`; none (warned once per name, naming
  /// the closest bound action) for a name never bound. A name already
  /// warned about costs a look through the warned names, no allocation.
  pub(super) fn entry(&self, name: &str) -> Option<usize> {
    let index = self.actions.index(name);
    if index.is_none() {
      self.warn_unbound(name);
    }
    index
  }

  /// Warn once that `name` was never bound. A name already warned is
  /// found among the hashes without the lock (past the first
  /// `UNBOUND_HASHES` names, through the lock)
  fn warn_unbound(&self, name: &str) {
    use std::hash::{Hash, Hasher};
    use std::sync::atomic::Ordering::{AcqRel, Acquire, Relaxed};
    let mut hasher = std::hash::DefaultHasher::new();
    name.hash(&mut hasher);
    // 0 marks a free slot
    let hash = hasher.finish().max(1);
    if self
      .unbound_hashes
      .iter()
      .any(|slot| slot.load(Acquire) == hash)
    {
      return;
    }
    let mut warned = self
      .unbound_warned
      .lock()
      .unwrap_or_else(std::sync::PoisonError::into_inner);
    if !warned.iter().any(|known| known == name) {
      warned.push(name.to_string());
      log::warn!("{}", self.actions.unbound_message(name));
      for slot in &self.unbound_hashes {
        if slot.compare_exchange(0, hash, AcqRel, Relaxed).is_ok() {
          break;
        }
      }
    }
  }

  /// A scene change: forget every buffered press, and keep this frame's
  /// presses out of the buffer, so a press on one scene never acts as a
  /// buffered press on the next
  pub(crate) fn forget_buffered_presses(&mut self) {
    for index in 0..self.actions.len() {
      if let Some(state) = self.actions.state_mut(index) {
        state.forget_presses();
        state.unbuffered = [true; PLAYERS as usize];
      }
    }
  }

  /// Whether entry `index` was just pressed on the group's devices, in the
  /// one-shot view `view`: never while its group is off or after its player
  /// consumed it
  pub(super) fn action_pressed_at(&self, index: usize, group: Group, view: OneShots) -> bool {
    if !self.actions.enabled_at(index) {
      return false;
    }
    if let (Some(player), Some(state)) = (player_of(group), self.actions.state(index))
      && (state.press_taken[player] || (view == OneShots::Fixed && state.taken_fixed[player]))
    {
      return false;
    }
    self.actions.any_binding_at(index, |binding| {
      self.binding_pressed_in(binding, group, view)
    })
  }

  pub(super) fn action_held_at(&self, index: usize, group: Group) -> bool {
    if !self.actions.enabled_at(index) {
      return false;
    }
    self
      .actions
      .any_binding_at(index, |binding| self.binding_held_in(binding, group))
  }

  /// Just released: by its bindings while its group is on, or once by its
  /// group going off or its bindings changing while it was held
  pub(super) fn action_released_at(&self, index: usize, group: Group) -> bool {
    let released = self.actions.enabled_at(index)
      && self
        .actions
        .any_binding_at(index, |binding| self.binding_released_in(binding, group));
    released
      || player_of(group)
        .zip(self.actions.state(index))
        .is_some_and(|(player, state)| state.released[player].visible(self.oneshots()))
        && !self.action_held_at(index, group)
  }

  pub(super) fn action_pressed_within_in(&self, name: &str, group: Group, seconds: f32) -> bool {
    let Some(index) = self.entry(name) else {
      return false;
    };
    let (Some(player), Some(state)) = (player_of(group), self.actions.state(index)) else {
      return false;
    };
    // A buffered press is input like the rest: hidden while blocked (the
    // console or a modal opened just after it), and kept for after
    if !self.actions.enabled_at(index) || state.press_taken[player] || self.keys_blocked() {
      return false;
    }
    (!state.unbuffered[player] && self.action_pressed_at(index, group, OneShots::Frame))
      || self.clock - state.last_press[player] <= f64::from(seconds)
  }

  /// `consume_action` for `player`
  pub(super) fn consume_action_of(&mut self, name: &str, player: usize) {
    if player >= usize::from(PLAYERS) || self.keys_blocked() {
      return;
    }
    let Some(index) = self.entry(name) else {
      return;
    };
    let parts = self.actions.part_indices(index);
    for index in std::iter::once(index).chain(parts.into_iter().flatten()) {
      if let Some(state) = self.actions.state_mut(index) {
        state.press_taken[player] = true;
        state.taken_fixed[player] = true;
        state.last_press[player] = f64::NEG_INFINITY;
      }
    }
  }

  /// Whether a player has any device: player 0 always, the others while a
  /// pad is assigned to them
  fn player_active(&self, player: usize) -> bool {
    player == 0 || self.pads.has_owner(player as u8)
  }

  /// The frame is over (called by `begin_frame` before it forgets it): the
  /// presses gameplay saw are buffered at the frame's clock, unless the
  /// clock was paused, and this frame's consumptions and releases end
  pub(super) fn end_actions_frame(&mut self) {
    let every = &self.pads.every;
    let any_press = !self.keys_pressed.is_empty()
      || !self.mouse_buttons_pressed.is_empty()
      || !every.buttons.pressed.is_empty()
      || !every.dirs.pressed.is_empty()
      || !every.pulls.pressed.is_empty();
    let clock = self.clock;
    for index in 0..self.actions.len() {
      let mut pressed = [false; PLAYERS as usize];
      if any_press && !self.clock_paused {
        for (player, pressed) in pressed.iter_mut().enumerate() {
          *pressed = self.player_active(player)
            && self
              .actions
              .state(index)
              .is_some_and(|state| !state.unbuffered[player])
            && self.action_pressed_at(index, Group::Player(player as u8), OneShots::Frame);
        }
      }
      if let Some(state) = self.actions.state_mut(index) {
        for (player, pressed) in pressed.into_iter().enumerate() {
          if pressed {
            state.last_press[player] = clock;
          }
          state.press_taken[player] = false;
          state.unbuffered[player] = false;
          state.released[player].next_frame();
        }
      }
    }
  }

  /// The frame's events are in: note what each player holds (what a group
  /// switching off or a rebind releases), and let a new press through to the
  /// fixed view where a consumed one was taken from it
  pub(super) fn begin_actions_frame(&mut self) {
    let every = &self.pads.every;
    let anything_down = !self.keys_down.is_empty()
      || !self.mouse_buttons_down.is_empty()
      || !every.buttons.down.is_empty()
      || !every.dirs.down.is_empty()
      || !every.pulls.down.is_empty();
    for index in 0..self.actions.len() {
      let mut held = [false; PLAYERS as usize];
      let mut pressed = [false; PLAYERS as usize];
      if anything_down {
        for player in 0..usize::from(PLAYERS) {
          if !self.player_active(player) {
            continue;
          }
          let group = Group::Player(player as u8);
          held[player] = self.action_held_at(index, group);
          pressed[player] = self.actions.any_binding_at(index, |binding| {
            self.binding_pressed_in(binding, group, OneShots::Frame)
          });
        }
      }
      if let Some(state) = self.actions.state_mut(index) {
        state.held = held;
        for (taken, pressed) in state.taken_fixed.iter_mut().zip(pressed) {
          *taken &= !pressed;
        }
      }
    }
  }

  /// The frame's fixed steps saw the fixed view: its releases and taken
  /// presses end
  pub(super) fn actions_seen_by_a_step(&mut self) {
    for index in 0..self.actions.len() {
      if let Some(state) = self.actions.state_mut(index) {
        state.taken_fixed = [false; PLAYERS as usize];
        for released in &mut state.released {
          released.seen_by_the_steps();
        }
      }
    }
  }

  /// A fixed step starts: a release raised in the step before is this
  /// step's
  /// Nothing to do, and no walk over the actions, unless a release was
  /// raised in an earlier step
  pub(super) fn actions_step_starts(&mut self) {
    if !self.actions.late_releases {
      return;
    }
    let mut waiting = false;
    for index in 0..self.actions.len() {
      if let Some(state) = self.actions.state_mut(index) {
        for released in &mut state.released {
          waiting |= released.step_starts();
        }
      }
    }
    self.actions.late_releases = waiting;
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  use crate::core::input::tests::frame;
  use crate::core::testing::capture_log;

  fn key(key: KeyCode, pressed: bool) -> InputEvent {
    InputEvent::Key { key, pressed }
  }

  fn button(pad: u8, button: GamepadButton, pressed: bool) -> InputEvent {
    InputEvent::VirtualPadButton {
      pad,
      button,
      pressed,
    }
  }

  /// A frame at `clock` seconds of game time, as the engine runs one
  fn frame_at(input: &mut Input, clock: f64, events: Vec<InputEvent>) {
    frame(input, events);
    input.set_clock(clock, false);
  }

  /// Two pads, the second player 1's; jump on Space and South
  fn two_players() -> Input {
    let mut input = Input::new();
    input.actions_mut().bind(
      "jump",
      [
        Binding::Key(KeyCode::Space),
        Binding::Pad(GamepadButton::South),
      ],
    );
    frame(
      &mut input,
      vec![
        InputEvent::VirtualPadConnected(0),
        InputEvent::VirtualPadConnected(1),
      ],
    );
    let pads: Vec<PadId> = input.pads().collect();
    input.assign_pad(pads[1], PlayerId(1));
    input
  }

  #[test]
  fn a_disabled_group_reads_nothing() {
    let log = capture_log();
    let mut input = Input::new();
    input
      .actions_mut()
      .bind("jump", [Binding::Key(KeyCode::Space)])
      .bind_vector("move", VectorBinding::wasd().with_stick(Stick::Left))
      .bind(
        "driving.throttle",
        [
          Binding::Key(KeyCode::KeyT),
          Binding::axis(PadAxis::RightTrigger),
        ],
      )
      .bind_vector(
        "driving.steer",
        VectorBinding::keys(KeyCode::KeyI, KeyCode::KeyK, KeyCode::KeyJ, KeyCode::KeyL),
      );
    assert_eq!(Actions::group("driving.throttle"), "driving");
    assert_eq!(Actions::group("move/up"), "game", "a part is its parent's");
    assert_eq!(Actions::group("driving.steer/left"), "driving");

    input.actions_mut().set_group_enabled("game", false);
    assert!(!input.actions().group_enabled("game"));
    assert!(input.actions().group_enabled("driving"));
    frame(
      &mut input,
      vec![
        key(KeyCode::Space, true),
        key(KeyCode::KeyD, true),
        key(KeyCode::KeyT, true),
        key(KeyCode::KeyL, true),
        InputEvent::PadStick {
          stick: Stick::Left,
          x: 1.0,
          y: 0.0,
        },
      ],
    );
    assert!(!input.action_pressed("jump") && !input.action_held("jump"));
    assert!(!input.action_pressed_within("jump", 1.0));
    assert!(!input.action_held("move") && !input.action_pressed("move/right"));
    assert_eq!(input.action_vector("move"), Vec2::ZERO);
    assert_eq!(input.action_value("move"), 0.0);
    assert!(!input.player(PlayerId(0)).action_held("jump"));
    assert!(
      input.action_pressed("driving.throttle"),
      "another group reads"
    );
    assert_eq!(input.action_value("driving.throttle"), 1.0);
    assert_eq!(input.action_vector("driving.steer"), Vec2::new(1.0, 0.0));

    // Back on, what is held reads held without a press
    frame(&mut input, vec![]);
    input.actions_mut().set_group_enabled("game", true);
    assert!(input.action_held("jump") && !input.action_pressed("jump"));
    assert_eq!(input.action_vector("move"), Vec2::new(1.0, 0.0));

    // The UI's group stays on
    input.actions_mut().set_group_enabled("ui", false);
    assert!(input.actions().group_enabled("ui"));
    frame(&mut input, vec![key(KeyCode::Enter, true)]);
    assert!(input.ui_action_pressed("ui.confirm"));
    assert_eq!(log.containing("\"ui\" group"), 1, "{:?}", log.warnings());
  }

  #[test]
  fn switching_a_group_on_never_fires_its_actions_with_the_same_press() {
    // On foot E is interact; in the car E is driving.exit
    let mut input = two_players();
    input
      .actions_mut()
      .bind(
        "interact",
        [
          Binding::Key(KeyCode::KeyE),
          Binding::Pad(GamepadButton::North),
        ],
      )
      .bind(
        "driving.exit",
        [
          Binding::Key(KeyCode::KeyE),
          Binding::Pad(GamepadButton::North),
        ],
      );
    input.actions_mut().set_group_enabled("driving", false);
    frame(&mut input, vec![]);

    // Player 0 enters the car with E, in the frame view
    frame(&mut input, vec![key(KeyCode::KeyE, true)]);
    assert!(input.action_pressed("interact"));
    input.actions_mut().set_group_enabled("driving", true);
    input.actions_mut().set_group_enabled("game", false);
    assert!(!input.action_pressed("driving.exit"), "the frame view");
    assert!(!input.action_pressed_within("driving.exit", 1.0));
    assert!(input.action_held("driving.exit"), "held without a press");
    input.set_fixed_step(0);
    assert!(!input.action_pressed("driving.exit"), "the fixed step");
    input.end_fixed_steps(true);
    frame(&mut input, vec![]);
    assert!(
      !input.action_pressed_within("driving.exit", 1.0),
      "never buffered"
    );
    frame(&mut input, vec![key(KeyCode::KeyE, false)]);
    frame(&mut input, vec![key(KeyCode::KeyE, true)]);
    assert!(input.action_pressed("driving.exit"), "the next press exits");

    // Player 1 switches inside a fixed step, after reading the press there
    input.actions_mut().set_group_enabled("game", true);
    input.actions_mut().set_group_enabled("driving", false);
    frame(&mut input, vec![button(1, GamepadButton::North, true)]);
    input.set_fixed_step(0);
    assert!(input.player(PlayerId(1)).action_pressed("interact"));
    input.actions_mut().set_group_enabled("driving", true);
    assert!(!input.player(PlayerId(1)).action_pressed("driving.exit"));
    input.set_fixed_step(1);
    assert!(!input.player(PlayerId(1)).action_pressed("driving.exit"));
    input.end_fixed_steps(true);
    assert!(
      !input.player(PlayerId(1)).action_pressed("driving.exit"),
      "nor the frame view after the steps"
    );
  }

  #[test]
  fn disabling_a_group_or_rebinding_mid_press_releases_once() {
    let mut input = two_players();
    frame(&mut input, vec![key(KeyCode::Space, true)]);
    frame(&mut input, vec![]);
    assert!(input.action_held("jump"));
    input.actions_mut().set_group_enabled("game", false);
    assert!(input.action_released("jump"), "released once");
    assert!(!input.action_held("jump"));
    assert!(
      !input.player(PlayerId(1)).action_released("jump"),
      "player 1 held nothing"
    );
    input.set_fixed_step(0);
    assert!(input.action_released("jump"), "and in the first fixed step");
    input.set_fixed_step(1);
    assert!(!input.action_released("jump"));
    input.end_fixed_steps(true);
    frame(&mut input, vec![]);
    assert!(!input.action_released("jump"), "once");
    frame(&mut input, vec![key(KeyCode::Space, false)]);
    assert!(
      !input.action_released("jump"),
      "the real release is not a second"
    );

    // A rebind while Space holds it: released once, and Space's release is
    // no longer jump's
    input.actions_mut().set_group_enabled("game", true);
    frame(&mut input, vec![key(KeyCode::Space, true)]);
    frame(&mut input, vec![]);
    input
      .actions_mut()
      .rebind("jump", 0, Binding::Key(KeyCode::KeyJ));
    assert!(input.action_released("jump") && !input.action_held("jump"));
    frame(&mut input, vec![]);
    assert!(!input.action_released("jump"));
    frame(&mut input, vec![key(KeyCode::Space, false)]);
    assert!(!input.action_released("jump"));

    // A rebind of another slot while J holds it releases nothing
    frame(&mut input, vec![key(KeyCode::KeyJ, true)]);
    frame(&mut input, vec![]);
    input
      .actions_mut()
      .rebind("jump", 2, Binding::Key(KeyCode::KeyK));
    assert!(input.action_held("jump") && !input.action_released("jump"));

    // Player 1's held pad, released for player 1 alone
    frame(
      &mut input,
      vec![
        key(KeyCode::KeyJ, false),
        button(1, GamepadButton::South, true),
      ],
    );
    frame(&mut input, vec![]);
    input.actions_mut().set_group_enabled("game", false);
    assert!(input.player(PlayerId(1)).action_released("jump"));
    assert!(!input.action_released("jump"));
  }

  #[test]
  fn consuming_an_action_and_its_bindings_hides_the_press_from_every_action() {
    let mut input = two_players();
    input
      .actions_mut()
      .bind(
        "pause",
        [
          Binding::Key(KeyCode::Escape),
          Binding::Pad(GamepadButton::Start),
        ],
      )
      .bind("menu", [Binding::Key(KeyCode::Escape)]);
    frame(&mut input, vec![key(KeyCode::Escape, true)]);
    assert!(input.action_pressed("pause") && input.ui_action_pressed("ui.back"));
    input.consume_action_and_bindings("pause");
    assert!(!input.action_pressed("pause"));
    assert!(!input.ui_action_pressed("ui.back"), "the pause menu's back");
    assert!(!input.action_pressed("menu"), "another game action");
    assert!(!input.action_pressed_within("menu", 1.0));
    input.set_fixed_step(0);
    assert!(!input.action_pressed("menu"), "nor in the fixed step");
    input.end_fixed_steps(true);
    // A binding not pressed is left alone: jump's Space stays held
    frame(
      &mut input,
      vec![key(KeyCode::Escape, false), key(KeyCode::Space, true)],
    );
    frame(&mut input, vec![key(KeyCode::Escape, true)]);
    input.consume_action_and_bindings("pause");
    assert!(input.action_held("jump"));
  }

  #[test]
  fn a_buffered_press_reads_nothing_while_input_is_blocked() {
    let mut input = two_players();
    frame_at(&mut input, 10.0, vec![key(KeyCode::Space, true)]);
    frame_at(&mut input, 10.02, vec![key(KeyCode::Space, false)]);
    // The console opens just after the press
    input.block_all();
    assert!(!input.action_pressed_within("jump", 0.1));
    input.unblock();
    assert!(input.action_pressed_within("jump", 0.1), "kept for after");
  }

  #[test]
  fn a_press_is_buffered_for_its_window_until_consumed() {
    let mut input = two_players();
    frame_at(&mut input, 10.0, vec![key(KeyCode::Space, true)]);
    assert!(input.action_pressed_within("jump", 0.1), "its own frame");
    input.set_fixed_step(1);
    assert!(
      input.action_pressed_within("jump", 0.1),
      "in every fixed step, unlike the one-shot"
    );
    input.end_fixed_steps(true);
    frame_at(&mut input, 10.05, vec![key(KeyCode::Space, false)]);
    assert!(input.action_pressed_within("jump", 0.1));
    assert!(!input.action_pressed_within("jump", 0.04));
    frame_at(&mut input, 10.2, vec![]);
    assert!(
      !input.action_pressed_within("jump", 0.1),
      "after the window"
    );

    // Consumed: gone at once, and not buffered when consumed in its frame
    frame_at(&mut input, 11.0, vec![key(KeyCode::Space, true)]);
    frame_at(&mut input, 11.02, vec![key(KeyCode::Space, false)]);
    assert!(input.action_pressed_within("jump", 0.1));
    input.consume_action("jump");
    assert!(!input.action_pressed_within("jump", 0.1));
    frame_at(&mut input, 11.03, vec![]);
    assert!(!input.action_pressed_within("jump", 0.1));
    frame_at(&mut input, 12.0, vec![key(KeyCode::Space, true)]);
    input.consume_action("jump");
    assert!(!input.action_pressed("jump") && input.action_held("jump"));
    assert!(!input.action_pressed_within("jump", 0.1));
    assert!(input.key_pressed(KeyCode::Space), "the raw read stays");
    input.end_fixed_steps(false);
    frame_at(&mut input, 12.01, vec![]);
    assert!(!input.action_pressed_within("jump", 0.1));
    assert!(input.action_held("jump"), "still held the next frame");
    input.set_fixed_step(0);
    assert!(
      !input.action_pressed("jump"),
      "the fixed step that carries a consumed press does not see it"
    );
    input.end_fixed_steps(true);

    // A paused game clock does not age it; a press while paused is not kept
    frame_at(&mut input, 13.0, vec![key(KeyCode::Space, false)]);
    frame_at(&mut input, 13.5, vec![key(KeyCode::Space, true)]);
    for _ in 0..30 {
      frame(&mut input, vec![]);
      input.set_clock(13.5, true);
    }
    frame_at(&mut input, 13.55, vec![key(KeyCode::Space, false)]);
    assert!(input.action_pressed_within("jump", 0.1), "paused frames");
    frame(&mut input, vec![key(KeyCode::Space, true)]);
    input.set_clock(14.0, true);
    frame(&mut input, vec![key(KeyCode::Space, false)]);
    input.set_clock(14.0, true);
    frame_at(&mut input, 14.0, vec![]);
    assert!(
      !input.action_pressed_within("jump", 0.1),
      "pressed while paused"
    );

    // Per player: player 0's consume leaves player 1's press
    frame_at(
      &mut input,
      15.0,
      vec![
        key(KeyCode::Space, true),
        button(1, GamepadButton::South, true),
      ],
    );
    input.consume_action("jump");
    assert!(!input.action_pressed("jump") && !input.action_pressed_within("jump", 0.1));
    let two = input.player(PlayerId(1));
    assert!(two.action_pressed("jump") && two.action_pressed_within("jump", 0.1));
    input.player_mut(PlayerId(1)).consume_action("jump");
    let two = input.player(PlayerId(1));
    assert!(!two.action_pressed("jump") && !two.action_pressed_within("jump", 0.1));
  }

  #[test]
  fn reading_an_unbound_action_warns_once_with_the_closest_name() {
    let log = capture_log();
    let mut input = Input::new();
    input
      .actions_mut()
      .bind("jump", [Binding::Key(KeyCode::Space)])
      .bind_vector("move", VectorBinding::wasd());
    for _ in 0..3 {
      assert!(!input.action_pressed("jmup"));
      assert!(!input.action_held("jmup"));
      assert_eq!(input.player(PlayerId(1)).action_value("jmup"), 0.0);
      frame(&mut input, vec![]);
    }
    assert_eq!(log.warnings().len(), 1, "{:?}", log.warnings());
    assert_eq!(log.containing_all(&["\"jmup\"", "\"jump\""]), 1);
    let _ = input.action_vector("move");
    let _ = input.action_held("move/up");
    let _ = input.action_pressed_within("jump", 0.1);
    input.consume_action("move");
    assert_eq!(
      log.warnings().len(),
      1,
      "a vector action and its parts are bound"
    );
    let _ = input.action_vector("mvoe");
    assert_eq!(log.containing_all(&["\"mvoe\"", "\"move\""]), 1);
  }

  #[test]
  fn a_warned_unbound_name_is_read_without_taking_the_lock() {
    let _log = capture_log();
    let input = Input::new();
    assert!(!input.action_pressed("jmup"), "warned, once");
    let guard = input
      .unbound_warned
      .lock()
      .unwrap_or_else(std::sync::PoisonError::into_inner);
    let finished = std::thread::scope(|scope| {
      let reader = scope.spawn(|| input.action_pressed("jmup"));
      let start = std::time::Instant::now();
      while !reader.is_finished() && start.elapsed() < std::time::Duration::from_secs(2) {
        std::thread::sleep(std::time::Duration::from_millis(1));
      }
      let finished = reader.is_finished();
      drop(guard);
      finished
    });
    assert!(finished, "the read waited for the lock");
  }

  #[test]
  fn consuming_keeps_the_hold_in_later_fixed_steps() {
    let mut input = two_players();
    frame_at(&mut input, 1.0, vec![key(KeyCode::Space, true)]);
    input.set_fixed_step(0);
    assert!(input.action_pressed_within("jump", 0.1));
    input.consume_action("jump");
    assert!(!input.action_pressed("jump") && !input.action_pressed_within("jump", 0.1));
    assert!(input.action_held("jump"), "the hold stays in the step");
    for step in 1..3 {
      input.set_fixed_step(step);
      assert!(input.action_held("jump"), "step {step}");
      assert!(!input.action_pressed_within("jump", 0.1), "step {step}");
    }
    input.end_fixed_steps(true);
    assert!(input.action_held("jump"), "and in the frame view");
  }

  /// `action_released("jump")` in steps 0 to 3 of a frame, then in the
  /// frame view after them
  fn released_in_steps(
    input: &mut Input,
    toggle_at: Option<u32>,
    toggle: impl Fn(&mut Input),
  ) -> Vec<bool> {
    let mut seen = Vec::new();
    for step in 0..4 {
      input.set_fixed_step(step);
      if toggle_at == Some(step) {
        toggle(input);
      }
      seen.push(input.action_released("jump"));
    }
    input.end_fixed_steps(true);
    seen.push(input.action_released("jump"));
    seen
  }

  #[test]
  fn a_release_raised_in_a_fixed_step_reaches_a_fixed_step_reader_once() {
    let off = |input: &mut Input| input.actions_mut().set_group_enabled("game", false);
    let mut input = two_players();
    frame(&mut input, vec![key(KeyCode::Space, true)]);
    frame(&mut input, vec![]);
    // Off in step 1: step 2 sees it, once; the frame view next frame, once
    let seen = released_in_steps(&mut input, Some(1), off);
    assert_eq!(seen, [false, false, true, false, false]);
    frame(&mut input, vec![]);
    assert!(input.action_released("jump"), "the frame view, a frame on");
    assert_eq!(
      released_in_steps(&mut input, None, off),
      [false, false, false, false, true],
      "the steps saw it; the frame view all this frame"
    );
    frame(&mut input, vec![]);
    assert!(!input.action_released("jump"), "once");

    // Off in the last step: the next frame's first step sees it
    input.actions_mut().set_group_enabled("game", true);
    frame(&mut input, vec![]);
    let seen = released_in_steps(&mut input, Some(3), off);
    assert_eq!(seen, [false; 5]);
    frame(&mut input, vec![]);
    assert!(input.action_released("jump"));
    assert_eq!(
      released_in_steps(&mut input, None, off),
      [true, false, false, false, true],
      "step 0 once; the frame view all frame"
    );

    // A rebind in step 0 after a reader there: step 1 sees it
    input.actions_mut().set_group_enabled("game", true);
    frame(&mut input, vec![]);
    frame(&mut input, vec![]);
    let rebind = |input: &mut Input| {
      input
        .actions_mut()
        .rebind("jump", 0, Binding::Key(KeyCode::KeyJ));
    };
    input.set_fixed_step(0);
    assert!(!input.action_released("jump"));
    rebind(&mut input);
    input.set_fixed_step(1);
    assert!(input.action_released("jump"), "the next step");
    input.set_fixed_step(2);
    assert!(!input.action_released("jump"));
    input.end_fixed_steps(true);
  }

  #[test]
  fn a_vector_s_parts_are_consumed_with_it_and_a_new_press_reaches_the_fixed_step() {
    let mut input = Input::new();
    input
      .actions_mut()
      .bind_vector("move", VectorBinding::wasd());
    frame_at(&mut input, 1.0, vec![key(KeyCode::KeyW, true)]);
    input.consume_action("move");
    assert!(!input.action_pressed("move/up") && !input.action_pressed("move"));
    assert!(!input.action_pressed_within("move/up", 0.1));
    assert_eq!(
      input.action_vector("move"),
      Vec2::new(0.0, 1.0),
      "its analogue reads are not consumed"
    );
    // Taken from the fixed view, but a new press there comes through
    input.end_fixed_steps(false);
    frame_at(&mut input, 1.01, vec![key(KeyCode::KeyW, false)]);
    frame_at(&mut input, 1.02, vec![key(KeyCode::KeyW, true)]);
    input.set_fixed_step(0);
    assert!(input.action_pressed("move/up"), "a new press");
    input.end_fixed_steps(true);
  }

  #[test]
  fn every_change_to_bindings_releases_a_held_action_once() {
    type Change = (&'static str, fn(&mut Actions));
    let changes: [Change; 5] = [
      ("set_bindings", |a| {
        a.set_bindings("jump", vec![Binding::Key(KeyCode::KeyJ)])
      }),
      ("reset_defaults", |a| {
        a.rebind("jump", 0, Binding::Key(KeyCode::KeyJ));
        a.reset_defaults();
      }),
      ("load_saved", |a| {
        let saved = [("jump".to_string(), vec!["Key:KeyJ".to_string()])];
        a.load_saved(&saved.into_iter().collect());
      }),
      ("a swap", |a| {
        a.rebind("dash", 0, Binding::Key(KeyCode::Space));
      }),
      ("bind", |a| {
        a.bind("jump", [Binding::Key(KeyCode::KeyJ)]);
      }),
    ];
    for (what, change) in changes {
      let mut input = Input::new();
      input
        .actions_mut()
        .bind("jump", [Binding::Key(KeyCode::Space)])
        .bind("dash", [Binding::Key(KeyCode::ShiftLeft)]);
      let held = if what == "reset_defaults" {
        KeyCode::KeyJ
      } else {
        KeyCode::Space
      };
      if what == "reset_defaults" {
        input
          .actions_mut()
          .rebind("jump", 0, Binding::Key(KeyCode::KeyJ));
      }
      frame(&mut input, vec![key(held, true)]);
      frame(&mut input, vec![]);
      change(input.actions_mut());
      assert!(
        input.action_released("jump") && !input.action_held("jump"),
        "{what}"
      );
      if what == "a swap" {
        assert!(input.action_held("dash") && !input.action_released("dash"));
      }
    }
  }
}
