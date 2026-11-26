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

/// Deadzone for analog sticks (radial deadzone).
const STICK_DEADZONE: f32 = 0.15;
/// A stick direction goes down past this deflection and up below the release one
pub(super) const STICK_DIGITAL_PRESS: f32 = 0.5;
pub(super) const STICK_DIGITAL_RELEASE: f32 = 0.4;
/// A stick or trigger past this is a use: it picks the pad the reads follow
pub(super) const IN_USE: f32 = 0.5;

/// Apply radial deadzone to stick input and rescale to use full range.
pub(super) fn apply_deadzone(x: f32, y: f32) -> (f32, f32) {
  let magnitude = (x * x + y * y).sqrt();
  if magnitude < STICK_DEADZONE {
    (0.0, 0.0)
  } else {
    // Rescale to use full range after deadzone
    let scale = (magnitude - STICK_DEADZONE) / (1.0 - STICK_DEADZONE) / magnitude;
    (x * scale, y * scale)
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
pub enum Trigger {
  Left,
  Right,
}

impl Trigger {
  pub(super) fn index(self) -> usize {
    match self {
      Trigger::Left => 0,
      Trigger::Right => 1,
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
    if self.keys_blocked() || self.consumed_gamepad.contains(&button) {
      return false;
    }
    let buttons = &self.pads.combined(group).buttons;
    self.one_shot(&buttons.pressed, &buttons.pressed_fixed, &button)
  }

  pub(super) fn pad_button_released_in(&self, group: Group, button: GamepadButton) -> bool {
    let buttons = &self.pads.combined(group).buttons;
    self.one_shot(&buttons.released, &buttons.released_fixed, &button)
  }

  pub(super) fn stick_direction_down_in(&self, group: Group, direction: StickDirection) -> bool {
    !self.keys_blocked()
      && !self.consumed_stick_dirs.contains(&direction)
      && self.pads.combined(group).dirs.down.contains(&direction)
  }

  pub(super) fn stick_direction_pressed_in(&self, group: Group, direction: StickDirection) -> bool {
    if self.keys_blocked() || self.consumed_stick_dirs.contains(&direction) {
      return false;
    }
    let dirs = &self.pads.combined(group).dirs;
    self.one_shot(&dirs.pressed, &dirs.pressed_fixed, &direction)
  }

  pub(super) fn stick_direction_released_in(
    &self,
    group: Group,
    direction: StickDirection,
  ) -> bool {
    let dirs = &self.pads.combined(group).dirs;
    self.one_shot(&dirs.released, &dirs.released_fixed, &direction)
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
  pub(super) fn trigger_in(&self, group: Group, trigger: Trigger) -> f32 {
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

  fn trigger_of(&self, trigger: Trigger) -> f32 {
    self.trigger_in(PLAYER_ZERO, trigger)
  }

  /// The left stick as (x, y) with the deadzone applied, from player 0's
  /// pad whose stick was last pushed past half (else its primary pad).
  pub fn left_stick(&self) -> (f32, f32) {
    self.stick_of(Stick::Left, false)
  }

  pub fn left_stick_x(&self) -> f32 {
    self.left_stick().0
  }

  pub fn left_stick_y(&self) -> f32 {
    self.left_stick().1
  }

  /// The right stick as (x, y) with the deadzone applied, from the same pad
  /// as `left_stick`.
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
    self.trigger_of(Trigger::Left)
  }

  /// The right trigger (0.0 to 1.0), from the same pad as `left_trigger`.
  pub fn right_trigger(&self) -> f32 {
    self.trigger_of(Trigger::Right)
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
  fn deadzone_filters_small_values() {
    let (x, y) = apply_deadzone(0.1, 0.05);
    assert_eq!((x, y), (0.0, 0.0));
  }

  #[test]
  fn deadzone_passes_large_values() {
    let (x, y) = apply_deadzone(1.0, 0.0);
    // Should be close to 1.0 after rescaling
    assert!((x - 1.0).abs() < 0.01);
    assert_eq!(y, 0.0);
  }

  #[test]
  fn deadzone_rescales_values() {
    // Value just above deadzone should be close to 0
    let (x, _) = apply_deadzone(STICK_DEADZONE + 0.01, 0.0);
    assert!(x > 0.0);
    assert!(x < 0.02); // Small value just above deadzone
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
    frame(&mut input, vec![push(0.45)]);
    assert!(!input.stick_direction_down(up));
    frame(&mut input, vec![push(0.7)]);
    assert!(input.stick_direction_pressed(up) && input.stick_direction_down(up));
    frame(&mut input, vec![push(0.45)]);
    assert!(
      input.stick_direction_down(up),
      "hysteresis: still down above 0.4"
    );
    assert!(!input.stick_direction_pressed(up));
    frame(&mut input, vec![push(0.3)]);
    assert!(!input.stick_direction_down(up));
    assert!(!input.action_held("ui.up"));
  }
}
