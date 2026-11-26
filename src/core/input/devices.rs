use super::*;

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
const STICK_DIGITAL_PRESS: f32 = 0.5;
const STICK_DIGITAL_RELEASE: f32 = 0.4;

/// Apply radial deadzone to stick input and rescale to use full range.
fn apply_deadzone(x: f32, y: f32) -> (f32, f32) {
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

impl Input {
  /// A pad press waiting for the next fixed step (scripted input)
  pub(crate) fn gamepad_press_pending(&self, button: GamepadButton) -> bool {
    self.gamepad_buttons_pressed_fixed.contains(&button)
  }

  /// Returns true if a gamepad is currently connected.
  pub fn gamepad_connected(&self) -> bool {
    self.gamepad_connected
  }

  /// Returns the name of the connected gamepad, or empty string if none.
  pub fn gamepad_name(&self) -> &str {
    &self.gamepad_name
  }

  /// The connected pad's family (from its name), which prompts label its
  /// buttons for: Xbox when none is connected or the name says nothing
  pub fn pad_family(&self) -> PadFamily {
    PadFamily::from_name(&self.gamepad_name)
  }

  /// Returns true if the gamepad button is currently held down.
  pub fn gamepad_button_down(&self, button: GamepadButton) -> bool {
    !self.keys_blocked()
      && !self.consumed_gamepad.contains(&button)
      && self.gamepad_buttons_down.contains(&button)
  }

  /// Returns true if the gamepad button was just pressed.
  pub fn gamepad_button_pressed(&self, button: GamepadButton) -> bool {
    if self.keys_blocked() || self.consumed_gamepad.contains(&button) {
      return false;
    }
    self.one_shot(
      &self.gamepad_buttons_pressed,
      &self.gamepad_buttons_pressed_fixed,
      &button,
    )
  }

  /// Returns true if the gamepad button was just released.
  pub fn gamepad_button_released(&self, button: GamepadButton) -> bool {
    self.one_shot(
      &self.gamepad_buttons_released,
      &self.gamepad_buttons_released_fixed,
      &button,
    )
  }

  /// Whether a stick is held past the digital threshold in a direction
  /// (down past 0.5 deflection, up again below 0.4)
  pub fn stick_direction_down(&self, direction: StickDirection) -> bool {
    !self.keys_blocked()
      && !self.consumed_stick_dirs.contains(&direction)
      && self.stick_dirs_down.contains(&direction)
  }

  /// Whether a stick direction just went down (a one-shot like a button press)
  pub fn stick_direction_pressed(&self, direction: StickDirection) -> bool {
    if self.keys_blocked() || self.consumed_stick_dirs.contains(&direction) {
      return false;
    }
    self.one_shot(
      &self.stick_dirs_pressed,
      &self.stick_dirs_pressed_fixed,
      &direction,
    )
  }

  /// Whether a stick direction just came up
  pub fn stick_direction_released(&self, direction: StickDirection) -> bool {
    self.one_shot(
      &self.stick_dirs_released,
      &self.stick_dirs_released_fixed,
      &direction,
    )
  }

  /// Get the left stick position as (x, y) with deadzone applied.
  pub fn left_stick(&self) -> (f32, f32) {
    if self.keys_blocked() {
      return (0.0, 0.0);
    }
    (self.left_stick_x, self.left_stick_y)
  }

  pub fn left_stick_x(&self) -> f32 {
    self.left_stick().0
  }

  pub fn left_stick_y(&self) -> f32 {
    self.left_stick().1
  }

  /// Get the right stick position as (x, y) with deadzone applied.
  pub fn right_stick(&self) -> (f32, f32) {
    if self.keys_blocked() {
      return (0.0, 0.0);
    }
    (self.right_stick_x, self.right_stick_y)
  }

  pub fn right_stick_x(&self) -> f32 {
    self.right_stick().0
  }

  pub fn right_stick_y(&self) -> f32 {
    self.right_stick().1
  }

  /// Get raw left stick position without deadzone (for debug visualization).
  pub fn left_stick_raw(&self) -> (f32, f32) {
    if self.keys_blocked() {
      return (0.0, 0.0);
    }
    (self.left_stick_x_raw, self.left_stick_y_raw)
  }

  /// Get raw right stick position without deadzone (for debug visualization).
  pub fn right_stick_raw(&self) -> (f32, f32) {
    if self.keys_blocked() {
      return (0.0, 0.0);
    }
    (self.right_stick_x_raw, self.right_stick_y_raw)
  }

  /// Get the left trigger value (0.0 to 1.0).
  pub fn left_trigger(&self) -> f32 {
    if self.keys_blocked() {
      return 0.0;
    }
    self.left_trigger
  }

  /// Get the right trigger value (0.0 to 1.0).
  pub fn right_trigger(&self) -> f32 {
    if self.keys_blocked() {
      return 0.0;
    }
    self.right_trigger
  }

  pub(crate) fn handle_gamepad_connected(&mut self, id: gilrs::GamepadId, name: String) {
    // Only track first gamepad if none connected
    if !self.gamepad_connected {
      self.gamepad_connected = true;
      self.gamepad_id = Some(id);
      self.gamepad_name = name;
      log::info!("Connected: {}", self.gamepad_name);
    }
  }

  pub(crate) fn handle_gamepad_disconnected(&mut self, id: gilrs::GamepadId) {
    if self.gamepad_id == Some(id) {
      log::info!("Disconnected: {}", self.gamepad_name);
      self.gamepad_connected = false;
      self.gamepad_id = None;
      self.gamepad_name.clear();
      self.gamepad_buttons_down.clear();
      self.gamepad_buttons_pressed.clear();
      self.gamepad_buttons_released.clear();
      self.gamepad_buttons_pressed_fixed.clear();
      self.gamepad_buttons_released_fixed.clear();
      self.stick_dirs_down.clear();
      self.stick_dirs_pressed.clear();
      self.stick_dirs_released.clear();
      self.stick_dirs_pressed_fixed.clear();
      self.stick_dirs_released_fixed.clear();
      self.left_stick_x = 0.0;
      self.left_stick_y = 0.0;
      self.right_stick_x = 0.0;
      self.right_stick_y = 0.0;
      self.left_stick_x_raw = 0.0;
      self.left_stick_y_raw = 0.0;
      self.right_stick_x_raw = 0.0;
      self.right_stick_y_raw = 0.0;
      self.left_trigger = 0.0;
      self.right_trigger = 0.0;
    }
  }

  pub(crate) fn handle_gamepad_button(
    &mut self,
    id: gilrs::GamepadId,
    button: gilrs::Button,
    pressed: bool,
  ) {
    if self.gamepad_id != Some(id) {
      return;
    }
    let Some(btn) = GamepadButton::from_gilrs(button) else {
      return;
    };
    self.set_gamepad_button(btn, pressed);
  }

  /// Apply a button change to the tracked pad's state (press sets, release clears)
  pub(super) fn set_gamepad_button(&mut self, btn: GamepadButton, pressed: bool) {
    if pressed {
      if !self.gamepad_buttons_down.contains(&btn) {
        self.gamepad_buttons_pressed.insert(btn);
        self.gamepad_buttons_pressed_fixed.insert(btn);
      }
      self.gamepad_buttons_down.insert(btn);
      self.last_device = InputDevice::Gamepad;
    } else {
      self.gamepad_buttons_down.remove(&btn);
      self.gamepad_buttons_released.insert(btn);
      self.gamepad_buttons_released_fixed.insert(btn);
    }
  }

  /// Track a pad when a virtual event arrives and none is connected
  pub(super) fn connect_virtual_pad(&mut self) {
    if !self.gamepad_connected {
      self.gamepad_connected = true;
      self.gamepad_name = "Virtual pad".to_string();
      self.gamepad_id = None;
    }
  }

  /// Store one stick's raw position and recompute its deadzoned value
  pub(super) fn set_stick_raw(&mut self, stick: Stick, x: f32, y: f32) {
    let (dx, dy) = apply_deadzone(x, y);
    match stick {
      Stick::Left => {
        (self.left_stick_x_raw, self.left_stick_y_raw) = (x, y);
        (self.left_stick_x, self.left_stick_y) = (dx, dy);
      }
      Stick::Right => {
        (self.right_stick_x_raw, self.right_stick_y_raw) = (x, y);
        (self.right_stick_x, self.right_stick_y) = (dx, dy);
      }
    }
    if dx.hypot(dy) > 0.5 {
      self.last_device = InputDevice::Gamepad;
    }
    // Digital directions read the raw position, gated by the deadzone, so the
    // 0.5 and 0.4 thresholds are the stick's real deflection
    let (rx, ry) = if dx == 0.0 && dy == 0.0 {
      (0.0, 0.0)
    } else {
      (x, y)
    };
    for (direction, value) in [
      (Direction::Up, ry),
      (Direction::Down, -ry),
      (Direction::Right, rx),
      (Direction::Left, -rx),
    ] {
      self.set_stick_direction(StickDirection { stick, direction }, value);
    }
  }

  /// Update one stick direction's digital state: down past 0.5, up below 0.4
  fn set_stick_direction(&mut self, dir: StickDirection, value: f32) {
    let down = self.stick_dirs_down.contains(&dir);
    if !down && value > STICK_DIGITAL_PRESS {
      self.stick_dirs_down.insert(dir);
      self.stick_dirs_pressed.insert(dir);
      self.stick_dirs_pressed_fixed.insert(dir);
    } else if down && value < STICK_DIGITAL_RELEASE {
      self.stick_dirs_down.remove(&dir);
      self.stick_dirs_released.insert(dir);
      self.stick_dirs_released_fixed.insert(dir);
    }
  }

  pub(crate) fn handle_gamepad_axis(
    &mut self,
    id: gilrs::GamepadId,
    axis: gilrs::Axis,
    value: f32,
  ) {
    if self.gamepad_id != Some(id) {
      return;
    }
    use gilrs::Axis;
    match axis {
      Axis::LeftStickX => self.set_stick_raw(Stick::Left, value, self.left_stick_y_raw),
      Axis::LeftStickY => self.set_stick_raw(Stick::Left, self.left_stick_x_raw, value),
      Axis::RightStickX => self.set_stick_raw(Stick::Right, value, self.right_stick_y_raw),
      Axis::RightStickY => self.set_stick_raw(Stick::Right, self.right_stick_x_raw, value),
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
    if self.gamepad_id != Some(id) {
      return;
    }
    use gilrs::Button;
    match button {
      Button::LeftTrigger2 => self.left_trigger = value,
      Button::RightTrigger2 => self.right_trigger = value,
      _ => {}
    }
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
