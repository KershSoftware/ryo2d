use super::pads::Group;
use super::*;

/// Player 0's pads: `Input`'s own reads
const PLAYER_ZERO: Group = Group::Player(0);

/// Standard gamepad buttons (mapped from gilrs).
///
/// Uses positional names (South, East, West, North) that work across controllers.
/// South = Cross (PS) / A (Xbox), etc.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum GamepadButton {
  /// Face button - bottom (Cross on PS, A on Xbox)
  South,
  /// Face button - right (Circle on PS, B on Xbox)
  East,
  /// Face button - left (Square on PS, X on Xbox)
  West,
  /// Face button - top (Triangle on PS, Y on Xbox)
  North,

  /// Left shoulder button (L1 / LB)
  LeftBumper,
  /// Right shoulder button (R1 / RB)
  RightBumper,

  /// Left trigger as button (L2 / LT when fully pressed)
  LeftTrigger,
  /// Right trigger as button (R2 / RT when fully pressed)
  RightTrigger,

  /// Left stick click (L3)
  LeftStick,
  /// Right stick click (R3)
  RightStick,

  /// Select/Share/Back button
  Select,
  /// Start/Options/Menu button
  Start,
  /// Guide/PS/Xbox button (may not be available on all controllers)
  Guide,

  /// D-pad up
  DPadUp,
  /// D-pad down
  DPadDown,
  /// D-pad left
  DPadLeft,
  /// D-pad right
  DPadRight,
}

impl GamepadButton {
  /// Convert from gilrs Button to our GamepadButton.
  pub(crate) fn from_gilrs(button: gilrs::Button) -> Option<Self> {
    use gilrs::Button as B;
    match button {
      B::South => Some(GamepadButton::South),
      B::East => Some(GamepadButton::East),
      B::West => Some(GamepadButton::West),
      B::North => Some(GamepadButton::North),
      B::LeftTrigger => Some(GamepadButton::LeftBumper),
      B::RightTrigger => Some(GamepadButton::RightBumper),
      B::LeftTrigger2 => Some(GamepadButton::LeftTrigger),
      B::RightTrigger2 => Some(GamepadButton::RightTrigger),
      B::LeftThumb => Some(GamepadButton::LeftStick),
      B::RightThumb => Some(GamepadButton::RightStick),
      B::Select => Some(GamepadButton::Select),
      B::Start => Some(GamepadButton::Start),
      B::Mode => Some(GamepadButton::Guide),
      B::DPadUp => Some(GamepadButton::DPadUp),
      B::DPadDown => Some(GamepadButton::DPadDown),
      B::DPadLeft => Some(GamepadButton::DPadLeft),
      B::DPadRight => Some(GamepadButton::DPadRight),
      _ => None,
    }
  }
}

/// The engine's stick deadzone: radial, rescaled from its edge
pub const DEFAULT_STICK_DEADZONE: f32 = 0.15;
/// The engine's trigger deadzone: linear, rescaled from its edge
pub const DEFAULT_TRIGGER_DEADZONE: f32 = 0.05;
/// The largest deadzone a game or player can set (a whole stick's would
/// leave nothing to rescale)
pub const MAX_DEADZONE: f32 = 0.9;
/// A stick direction or a trigger goes down past this value, measured after
/// the deadzone, and up below the release one
pub(super) const DIGITAL_PRESS: f32 = 0.5;
pub(super) const DIGITAL_RELEASE: f32 = 0.4;
/// A stick or trigger past this is a use: it picks the pad the reads follow
pub(super) const IN_USE: f32 = 0.5;

/// A radial deadzone with rescaling: inside `deadzone` the stick reads 0;
/// outside, its length is rescaled so the zone's edge is 0 and full tilt 1
/// (capped at 1, as a square stick's corners go past it), keeping its
/// direction
pub(super) fn apply_deadzone(x: f32, y: f32, deadzone: f32) -> (f32, f32) {
  let magnitude = x.hypot(y);
  if magnitude <= deadzone || magnitude == 0.0 {
    return (0.0, 0.0);
  }
  let length = ((magnitude - deadzone) / (1.0 - deadzone)).min(1.0);
  let scale = length / magnitude;
  (x * scale, y * scale)
}

/// A linear deadzone with rescaling, for a trigger (0 to 1)
pub(super) fn apply_trigger_deadzone(value: f32, deadzone: f32) -> f32 {
  if value <= deadzone {
    0.0
  } else {
    ((value - deadzone) / (1.0 - deadzone)).min(1.0)
  }
}

/// A deadzone as the game or the player sets it: 0 to [`MAX_DEADZONE`];
/// NaN is none (the next layer's)
pub(crate) fn sanitise_deadzone(deadzone: f32) -> Option<f32> {
  (!deadzone.is_nan()).then(|| deadzone.clamp(0.0, MAX_DEADZONE))
}

/// The deadzones the reads use
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Deadzones {
  pub(super) stick: f32,
  pub(super) trigger: f32,
}

impl Default for Deadzones {
  fn default() -> Self {
    Deadzones {
      stick: DEFAULT_STICK_DEADZONE,
      trigger: DEFAULT_TRIGGER_DEADZONE,
    }
  }
}

/// Who set each deadzone: the player's (from the settings) wins over the
/// game's, which wins over the engine's
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(super) struct DeadzoneLayers {
  pub(super) game_stick: Option<f32>,
  pub(super) game_trigger: Option<f32>,
  pub(super) player_stick: Option<f32>,
  pub(super) player_trigger: Option<f32>,
}

impl DeadzoneLayers {
  pub(super) fn resolve(&self) -> Deadzones {
    Deadzones {
      stick: self
        .player_stick
        .or(self.game_stick)
        .unwrap_or(DEFAULT_STICK_DEADZONE),
      trigger: self
        .player_trigger
        .or(self.game_trigger)
        .unwrap_or(DEFAULT_TRIGGER_DEADZONE),
    }
  }
}

/// A gamepad stick
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Stick {
  Left,
  Right,
}

impl Stick {
  pub(super) fn index(self) -> usize {
    match self {
      Stick::Left => 0,
      Stick::Right => 1,
    }
  }
}

/// A gamepad's analogue trigger
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PadTrigger {
  Left,
  Right,
}

impl PadTrigger {
  pub(super) fn index(self) -> usize {
    match self {
      PadTrigger::Left => 0,
      PadTrigger::Right => 1,
    }
  }
}

impl Input {
  /// Returns true if a gamepad is currently connected.
  pub fn gamepad_connected(&self) -> bool {
    self.pads.primary(Group::Every).is_some()
  }

  /// The primary pad's name, or an empty string with none connected.
  pub fn gamepad_name(&self) -> &str {
    self
      .pads
      .primary(Group::Every)
      .and_then(|id| self.pads.list.get(id.index()))
      .map_or("", |pad| &pad.name)
  }

  /// The primary pad's family (from its name), which prompts label its
  /// buttons for: Xbox when none is connected or the name says nothing
  pub fn pad_family(&self) -> PadFamily {
    PadFamily::from_name(self.gamepad_name())
  }

  /// Whether the button is held on any of player 0's pads (every pad not
  /// assigned to another player).
  pub fn gamepad_button_down(&self, button: GamepadButton) -> bool {
    self.pad_button_down_in(PLAYER_ZERO, button)
  }

  /// Whether the button just went down (held on none of player 0's pads
  /// before).
  pub fn gamepad_button_pressed(&self, button: GamepadButton) -> bool {
    self.pad_button_pressed_in(PLAYER_ZERO, button)
  }

  /// Whether the button just came up (held on none of player 0's pads now).
  pub fn gamepad_button_released(&self, button: GamepadButton) -> bool {
    self.pad_button_released_in(PLAYER_ZERO, button)
  }

  /// Whether a stick is held past the digital threshold in a direction on
  /// any of player 0's pads (down past 0.5 deflection, up again below 0.4)
  pub fn stick_direction_down(&self, direction: StickDirection) -> bool {
    self.stick_direction_down_in(PLAYER_ZERO, direction)
  }

  /// Whether a stick direction just went down (a one-shot like a button press)
  pub fn stick_direction_pressed(&self, direction: StickDirection) -> bool {
    self.stick_direction_pressed_in(PLAYER_ZERO, direction)
  }

  /// Whether a stick direction just came up
  pub fn stick_direction_released(&self, direction: StickDirection) -> bool {
    self.stick_direction_released_in(PLAYER_ZERO, direction)
  }

  pub(super) fn pad_button_down_in(&self, group: Group, button: GamepadButton) -> bool {
    !self.keys_blocked()
      && !self.consumed_gamepad.contains(&button)
      && self.pads.combined(group).buttons.down.contains(&button)
  }

  pub(super) fn pad_button_pressed_in(&self, group: Group, button: GamepadButton) -> bool {
    self.pad_button_pressed_view(self.oneshots(), group, button)
  }

  pub(super) fn pad_button_pressed_view(
    &self,
    view: OneShots,
    group: Group,
    button: GamepadButton,
  ) -> bool {
    if self.keys_blocked() || self.consumed_gamepad.contains(&button) {
      return false;
    }
    let buttons = &self.pads.combined(group).buttons;
    one_shot_in(view, &buttons.pressed, &buttons.pressed_fixed, &button)
  }

  pub(super) fn pad_button_released_in(&self, group: Group, button: GamepadButton) -> bool {
    let buttons = &self.pads.combined(group).buttons;
    buttons.released_in(self.oneshots(), &button)
  }

  pub(super) fn stick_direction_down_in(&self, group: Group, direction: StickDirection) -> bool {
    !self.keys_blocked()
      && !self.consumed_stick_dirs.contains(&direction)
      && self.pads.combined(group).dirs.down.contains(&direction)
  }

  pub(super) fn stick_direction_pressed_in(&self, group: Group, direction: StickDirection) -> bool {
    self.stick_direction_pressed_view(self.oneshots(), group, direction)
  }

  pub(super) fn stick_direction_pressed_view(
    &self,
    view: OneShots,
    group: Group,
    direction: StickDirection,
  ) -> bool {
    if self.keys_blocked() || self.consumed_stick_dirs.contains(&direction) {
      return false;
    }
    let dirs = &self.pads.combined(group).dirs;
    one_shot_in(view, &dirs.pressed, &dirs.pressed_fixed, &direction)
  }

  pub(super) fn stick_direction_released_in(
    &self,
    group: Group,
    direction: StickDirection,
  ) -> bool {
    let dirs = &self.pads.combined(group).dirs;
    dirs.released_in(self.oneshots(), &direction)
  }

  /// A stick of the group's pad whose stick was last used (else its primary
  /// pad): `raw` as reported, else deadzoned
  pub(super) fn stick_in(&self, group: Group, stick: Stick, raw: bool) -> (f32, f32) {
    if self.keys_blocked() {
      return (0.0, 0.0);
    }
    self.pads.stick_pad(group).map_or((0.0, 0.0), |pad| {
      if raw {
        pad.raw[stick.index()]
      } else {
        pad.sticks[stick.index()]
      }
    })
  }

  /// A trigger of the group's pad whose trigger was last pulled past half
  /// (else its primary pad)
  pub(super) fn trigger_in(&self, group: Group, trigger: PadTrigger) -> f32 {
    if self.keys_blocked() {
      return 0.0;
    }
    self
      .pads
      .trigger_pad(group)
      .map_or(0.0, |pad| pad.triggers[trigger.index()])
  }

  fn stick_of(&self, stick: Stick, raw: bool) -> (f32, f32) {
    self.stick_in(PLAYER_ZERO, stick, raw)
  }

  fn trigger_of(&self, trigger: PadTrigger) -> f32 {
    self.trigger_in(PLAYER_ZERO, trigger)
  }

  /// The left stick as (x, y) with the deadzone applied, from player 0's
  /// pad whose stick was last pushed past half (else its primary pad). Its
  /// length is capped at 1, so a square stick's corner reads (0.71, 0.71).
  pub fn left_stick(&self) -> (f32, f32) {
    self.stick_of(Stick::Left, false)
  }

  pub fn left_stick_x(&self) -> f32 {
    self.left_stick().0
  }

  pub fn left_stick_y(&self) -> f32 {
    self.left_stick().1
  }

  /// The right stick as (x, y) with the deadzone applied (length capped at
  /// 1), from the same pad as `left_stick`.
  pub fn right_stick(&self) -> (f32, f32) {
    self.stick_of(Stick::Right, false)
  }

  pub fn right_stick_x(&self) -> f32 {
    self.right_stick().0
  }

  pub fn right_stick_y(&self) -> f32 {
    self.right_stick().1
  }

  /// Get raw left stick position without deadzone (for debug visualization).
  pub fn left_stick_raw(&self) -> (f32, f32) {
    self.stick_of(Stick::Left, true)
  }

  /// Get raw right stick position without deadzone (for debug visualization).
  pub fn right_stick_raw(&self) -> (f32, f32) {
    self.stick_of(Stick::Right, true)
  }

  /// The left trigger (0.0 to 1.0), from player 0's pad whose trigger was
  /// last pulled past half (else its primary pad).
  pub fn left_trigger(&self) -> f32 {
    self.trigger_of(PadTrigger::Left)
  }

  /// The right trigger (0.0 to 1.0), from the same pad as `left_trigger`.
  pub fn right_trigger(&self) -> f32 {
    self.trigger_of(PadTrigger::Right)
  }

  /// Sets the game's stick deadzone (radial, rescaled from its edge; 0 to
  /// 0.9, NaN clears it): the engine's 0.15 until set. The player's own
  /// value, saved in the settings (`Settings::set_stick_deadzone`), wins
  /// over it.
  pub fn set_stick_deadzone(&mut self, deadzone: f32) {
    self.deadzones.game_stick = sanitise_deadzone(deadzone);
    self.pads.set_deadzones(self.deadzones.resolve());
  }

  /// Sets the game's trigger deadzone (linear, rescaled from its edge; 0 to
  /// 0.9, NaN clears it): the engine's 0.05 until set. The player's own
  /// value wins over it.
  pub fn set_trigger_deadzone(&mut self, deadzone: f32) {
    self.deadzones.game_trigger = sanitise_deadzone(deadzone);
    self.pads.set_deadzones(self.deadzones.resolve());
  }

  /// The stick deadzone the reads use: the player's, else the game's, else
  /// the engine's 0.15
  pub fn stick_deadzone(&self) -> f32 {
    self.pads.deadzones.stick
  }

  /// The trigger deadzone the reads use: the player's, else the game's,
  /// else the engine's 0.05
  pub fn trigger_deadzone(&self) -> f32 {
    self.pads.deadzones.trigger
  }

  /// The player's deadzones from the settings (`None`: the game's)
  pub(crate) fn set_player_deadzones(&mut self, stick: Option<f32>, trigger: Option<f32>) {
    self.deadzones.player_stick = stick.and_then(sanitise_deadzone);
    self.deadzones.player_trigger = trigger.and_then(sanitise_deadzone);
    self.pads.set_deadzones(self.deadzones.resolve());
  }

  pub(super) fn trigger_pull_down_in(&self, group: Group, trigger: PadTrigger) -> bool {
    !self.keys_blocked()
      && !self.consumed_pulls.contains(&trigger)
      && self.pads.combined(group).pulls.down.contains(&trigger)
  }

  pub(super) fn trigger_pull_pressed_view(
    &self,
    view: OneShots,
    group: Group,
    trigger: PadTrigger,
  ) -> bool {
    if self.keys_blocked() || self.consumed_pulls.contains(&trigger) {
      return false;
    }
    let pulls = &self.pads.combined(group).pulls;
    one_shot_in(view, &pulls.pressed, &pulls.pressed_fixed, &trigger)
  }

  pub(super) fn trigger_pull_released_in(&self, group: Group, trigger: PadTrigger) -> bool {
    let pulls = &self.pads.combined(group).pulls;
    pulls.released_in(self.oneshots(), &trigger)
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  use crate::core::input::tests::frame;

  // ─────────────────────────────────────────────────────────────────────────────
  // Gamepad Tests
  // ─────────────────────────────────────────────────────────────────────────────

  #[test]
  fn a_radial_deadzone_rescales_from_its_edge() {
    let dz = DEFAULT_STICK_DEADZONE;
    let close = |(x, y): (f32, f32), (ex, ey): (f32, f32)| {
      assert!(
        (x - ex).abs() < 1e-5 && (y - ey).abs() < 1e-5,
        "({x}, {y}) is not ({ex}, {ey})"
      );
    };
    // Along any direction: the length is rescaled, the direction kept
    for angle in [0.0_f32, 0.7, 1.9, 3.3, 5.0] {
      let (c, s) = (angle.cos(), angle.sin());
      let at = |length: f32| apply_deadzone(c * length, s * length, dz);
      close(at(0.1), (0.0, 0.0));
      close(at(0.15), (0.0, 0.0));
      close(at(1.0), (c, s));
      close(at(0.575), (c * 0.5, s * 0.5));
    }
    // A square stick's corner goes past full tilt: capped at 1
    let (x, y) = apply_deadzone(1.0, 1.0, dz);
    assert!((x.hypot(y) - 1.0).abs() < 1e-5);
    close(apply_deadzone(0.5, 0.0, 0.0), (0.5, 0.0));
  }

  #[test]
  fn a_trigger_deadzone_is_linear() {
    let dz = DEFAULT_TRIGGER_DEADZONE;
    let close = |value: f32, expected: f32| {
      assert!((value - expected).abs() < 1e-5, "{value} is not {expected}");
    };
    close(apply_trigger_deadzone(0.03, dz), 0.0);
    close(apply_trigger_deadzone(0.05, dz), 0.0);
    close(apply_trigger_deadzone(0.525, dz), 0.5);
    close(apply_trigger_deadzone(1.0, dz), 1.0);
    // Linear: equal steps outside the zone are equal steps out
    let step = apply_trigger_deadzone(0.6, dz) - apply_trigger_deadzone(0.4, dz);
    close(
      apply_trigger_deadzone(0.9, dz) - apply_trigger_deadzone(0.7, dz),
      step,
    );
  }

  #[test]
  fn the_player_s_deadzone_wins_over_the_game_s_over_the_engine_s() {
    let mut input = Input::new();
    assert_eq!(input.stick_deadzone(), DEFAULT_STICK_DEADZONE);
    assert_eq!(input.trigger_deadzone(), DEFAULT_TRIGGER_DEADZONE);
    frame(
      &mut input,
      vec![InputEvent::PadStick {
        stick: Stick::Left,
        x: 0.2,
        y: 0.0,
      }],
    );
    assert!(input.left_stick_x() > 0.0, "outside the engine's 0.15");
    input.set_stick_deadzone(0.25);
    input.set_trigger_deadzone(0.1);
    assert_eq!(input.stick_deadzone(), 0.25);
    assert_eq!(input.trigger_deadzone(), 0.1);
    assert_eq!(
      input.left_stick(),
      (0.0, 0.0),
      "a held stick is read again with the game's deadzone"
    );
    input.set_player_deadzones(Some(0.1), None);
    assert_eq!(input.stick_deadzone(), 0.1, "the player's wins");
    assert_eq!(
      input.trigger_deadzone(),
      0.1,
      "the game's where it has none"
    );
    input.set_stick_deadzone(0.3);
    assert_eq!(
      input.stick_deadzone(),
      0.1,
      "the game changing it later too"
    );
    input.set_player_deadzones(None, None);
    assert_eq!(input.stick_deadzone(), 0.3);
    input.set_stick_deadzone(f32::NAN);
    assert_eq!(input.stick_deadzone(), DEFAULT_STICK_DEADZONE, "NaN clears");
    input.set_stick_deadzone(2.0);
    assert_eq!(input.stick_deadzone(), MAX_DEADZONE);
  }

  #[test]
  fn gamepad_not_connected_by_default() {
    let input = Input::new();
    assert!(!input.gamepad_connected());
    assert!(input.gamepad_name().is_empty());
  }

  #[test]
  fn gamepad_stick_values_default_to_zero() {
    let input = Input::new();
    assert_eq!(input.left_stick(), (0.0, 0.0));
    assert_eq!(input.right_stick(), (0.0, 0.0));
    assert_eq!(input.left_trigger(), 0.0);
    assert_eq!(input.right_trigger(), 0.0);
  }

  #[test]
  fn gamepad_button_enum_conversion() {
    // Test a few button conversions
    assert_eq!(
      GamepadButton::from_gilrs(gilrs::Button::South),
      Some(GamepadButton::South)
    );
    assert_eq!(
      GamepadButton::from_gilrs(gilrs::Button::East),
      Some(GamepadButton::East)
    );
    assert_eq!(
      GamepadButton::from_gilrs(gilrs::Button::West),
      Some(GamepadButton::West)
    );
    assert_eq!(
      GamepadButton::from_gilrs(gilrs::Button::North),
      Some(GamepadButton::North)
    );
    assert_eq!(
      GamepadButton::from_gilrs(gilrs::Button::DPadUp),
      Some(GamepadButton::DPadUp)
    );
    assert_eq!(
      GamepadButton::from_gilrs(gilrs::Button::Start),
      Some(GamepadButton::Start)
    );
  }

  #[test]
  fn a_virtual_pad_button_reads_like_a_real_one() {
    let mut input = Input::new();
    frame(
      &mut input,
      vec![InputEvent::PadButton {
        button: GamepadButton::South,
        pressed: true,
      }],
    );
    assert!(input.gamepad_connected());
    assert_eq!(input.gamepad_name(), "Virtual pad");
    assert!(input.gamepad_button_pressed(GamepadButton::South));
    assert!(input.gamepad_button_down(GamepadButton::South));
    input.set_fixed_step(0);
    assert!(
      input.gamepad_button_pressed(GamepadButton::South),
      "the fixed view sees the press too"
    );
    input.end_fixed_steps(true);
    frame(
      &mut input,
      vec![InputEvent::PadButton {
        button: GamepadButton::South,
        pressed: false,
      }],
    );
    assert!(input.gamepad_button_released(GamepadButton::South));
    assert!(!input.gamepad_button_down(GamepadButton::South));
  }

  #[test]
  fn a_virtual_stick_is_deadzoned() {
    let mut input = Input::new();
    frame(
      &mut input,
      vec![InputEvent::PadStick {
        stick: Stick::Right,
        x: 0.1,
        y: 0.05,
      }],
    );
    assert_eq!(input.right_stick(), (0.0, 0.0));
    frame(
      &mut input,
      vec![InputEvent::PadStick {
        stick: Stick::Right,
        x: 1.0,
        y: 0.0,
      }],
    );
    let (x, y) = input.right_stick();
    assert!((x - 1.0).abs() < 1e-5 && y.abs() < 1e-5);
    assert_eq!(input.right_stick_raw(), (1.0, 0.0));
  }

  #[test]
  fn stick_directions_press_past_half_and_release_below_forty_percent() {
    let mut input = Input::new();
    let up = StickDirection {
      stick: Stick::Left,
      direction: Direction::Up,
    };
    let push = |y| InputEvent::PadStick {
      stick: Stick::Left,
      x: 0.0,
      y,
    };
    // Measured after the deadzone: 0.55 reads 0.47, 0.7 reads 0.65
    frame(&mut input, vec![push(0.55)]);
    assert!(!input.stick_direction_down(up));
    frame(&mut input, vec![push(0.7)]);
    assert!(input.stick_direction_pressed(up) && input.stick_direction_down(up));
    frame(&mut input, vec![push(0.55)]);
    assert!(
      input.stick_direction_down(up),
      "hysteresis: still down above 0.4"
    );
    assert!(!input.stick_direction_pressed(up));
    frame(&mut input, vec![push(0.3)]);
    assert!(!input.stick_direction_down(up));
    assert!(!input.action_held("ui.up"));
  }

  #[test]
  fn a_new_deadzone_moves_the_digital_directions_and_pulls_at_once() {
    let mut input = Input::new();
    input
      .actions_mut()
      .bind("throttle", [Binding::axis(PadAxis::RightTrigger)]);
    let right = StickDirection {
      stick: Stick::Left,
      direction: Direction::Right,
    };
    let stick = |x| InputEvent::PadStick {
      stick: Stick::Left,
      x,
      y: 0.0,
    };
    let trigger = |value| InputEvent::VirtualPadTrigger {
      pad: 0,
      trigger: PadTrigger::Right,
      value,
    };
    // A held stick at 0.6 reads 0.53: down. A deadzone of 0.5 reads it 0.2
    frame(&mut input, vec![stick(0.6), trigger(0.52)]);
    assert!(input.stick_direction_down(right));
    assert!(!input.action_held("throttle"));
    input.set_stick_deadzone(0.5);
    assert!(!input.stick_direction_down(right), "up at once");
    assert!(input.stick_direction_released(right), "released once");
    // 0.52 reads 0.49 after the 0.05 trigger deadzone; with none it is 0.52
    input.set_trigger_deadzone(0.0);
    assert!(input.action_pressed("throttle") && input.action_held("throttle"));
    // Back to no stick deadzone: 0.6 is down again, a press
    frame(&mut input, vec![]);
    input.set_stick_deadzone(0.0);
    assert!(input.stick_direction_pressed(right) && input.stick_direction_down(right));
  }

  #[test]
  fn a_deadzone_changed_in_a_fixed_step_moves_the_digital_reads_once_for_each_view() {
    let mut input = Input::new();
    input.actions_mut().bind(
      "right",
      [Binding::Stick(StickDirection {
        stick: Stick::Left,
        direction: Direction::Right,
      })],
    );
    let stick = |x| InputEvent::PadStick {
      stick: Stick::Left,
      x,
      y: 0.0,
    };
    frame(&mut input, vec![stick(0.6)]);
    input.set_fixed_step(0);
    input.end_fixed_steps(true);
    frame(&mut input, vec![]);
    // The game changes the deadzone in a step, after the step's readers ran
    input.set_fixed_step(0);
    assert!(input.action_held("right"));
    input.set_stick_deadzone(0.5);
    assert!(
      input.left_stick().0 < 0.25,
      "the analogue read moves at once"
    );
    input.set_fixed_step(1);
    input.end_fixed_steps(true);
    frame(&mut input, vec![]);
    assert!(input.action_released("right"), "the frame view sees it");
    input.set_fixed_step(0);
    assert!(
      input.action_released("right"),
      "and so does the next frame's first step"
    );
    input.end_fixed_steps(true);
    frame(&mut input, vec![]);
    assert!(!input.action_released("right"), "once");
    // And a press the same way
    input.set_fixed_step(0);
    input.set_stick_deadzone(0.0);
    input.end_fixed_steps(true);
    frame(&mut input, vec![]);
    assert!(input.action_pressed("right"));
    input.set_fixed_step(0);
    assert!(input.action_pressed("right"));
  }
}
