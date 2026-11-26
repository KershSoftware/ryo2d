use super::*;

impl Input {
  /// Returns true if the mouse button is currently held down
  pub fn mouse_down(&self, button: MouseButton) -> bool {
    !self.pointer_blocked()
      && !self.consumed_mouse.contains(&button)
      && self.mouse_buttons_down.contains(&button)
  }

  /// Whether a press of `button` is still waiting for a fixed step to see it
  pub(crate) fn mouse_press_pending(&self, button: MouseButton) -> bool {
    self.mouse_buttons_pressed_fixed.contains(&button)
  }

  /// Returns true if the mouse button was just pressed
  pub fn mouse_pressed(&self, button: MouseButton) -> bool {
    self.mouse_pressed_in(self.oneshots(), button)
  }

  /// `mouse_pressed` in the one-shot view `view`
  pub(super) fn mouse_pressed_in(&self, view: OneShots, button: MouseButton) -> bool {
    if self.pointer_blocked() || self.consumed_mouse.contains(&button) {
      return false;
    }
    one_shot_in(
      view,
      &self.mouse_buttons_pressed,
      &self.mouse_buttons_pressed_fixed,
      &button,
    )
  }

  /// Returns true if the mouse button was just released
  pub fn mouse_released(&self, button: MouseButton) -> bool {
    self.one_shot(
      &self.mouse_buttons_released,
      &self.mouse_buttons_released_fixed,
      &button,
    )
  }

  /// Handle a mouse button event (applied at once)
  pub(crate) fn handle_mouse_button(&mut self, button: MouseButton, state: ElementState) {
    match state {
      ElementState::Pressed => {
        if !self.mouse_buttons_down.contains(&button) {
          self.mouse_buttons_pressed.insert(button);
          self.mouse_buttons_pressed_fixed.insert(button);
        }
        self.last_device = InputDevice::Mouse;
        self.mouse_buttons_down.insert(button);
      }
      ElementState::Released => {
        self.mouse_buttons_down.remove(&button);
        self.mouse_buttons_released.insert(button);
        self.mouse_buttons_released_fixed.insert(button);
      }
    }
  }

  /// The mouse X position in screen space (logical pixels, or the pixel-art
  /// target; window scaling and bars removed): over the bars it lies outside
  /// `0..screen_width`. `ctx.camera().screen_to_world` gives world space.
  /// Not updated while the cursor is locked.
  pub fn mouse_x(&self) -> f32 {
    self.mouse_x
  }

  /// The mouse Y position in screen space (see [`Input::mouse_x`]).
  pub fn mouse_y(&self) -> f32 {
    self.mouse_y
  }

  /// The mouse position `(x, y)` in screen space (see [`Input::mouse_x`]).
  pub fn mouse_position(&self) -> (f32, f32) {
    (self.mouse_x, self.mouse_y)
  }

  /// Get how much the mouse moved this frame (x, y)
  pub fn mouse_delta(&self) -> (f32, f32) {
    if self.pointer_blocked() {
      return (0.0, 0.0);
    }
    (self.mouse_delta_x, self.mouse_delta_y)
  }

  /// Handle mouse movement (applied at once)
  pub(crate) fn handle_mouse_move(&mut self, x: f64, y: f64) {
    let new_x = x as f32;
    let new_y = y as f32;
    if (new_x - self.mouse_x).hypot(new_y - self.mouse_y) >= 2.0 {
      self.last_device = InputDevice::Mouse;
    }
    self.mouse_delta_x += new_x - self.mouse_x;
    self.mouse_delta_y += new_y - self.mouse_y;
    self.mouse_x = new_x;
    self.mouse_y = new_y;
  }

  /// Handle raw mouse motion (from DeviceEvent when cursor is locked).
  pub(crate) fn handle_raw_mouse_motion(&mut self, dx: f64, dy: f64) {
    self.mouse_delta_x += dx as f32;
    self.mouse_delta_y += dy as f32;
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn mouse_position_tracking() {
    let mut input = Input::new();

    input.handle_mouse_move(100.0, 200.0);
    assert_eq!(input.mouse_position(), (100.0, 200.0));
    assert_eq!(input.mouse_delta(), (100.0, 200.0)); // Delta from (0,0)

    input.begin_frame();
    input.handle_mouse_move(150.0, 250.0);
    assert_eq!(input.mouse_delta(), (50.0, 50.0)); // Delta from previous position
  }

  #[test]
  fn mouse_button_tracking() {
    let mut input = Input::new();

    input.handle_mouse_button(MouseButton::Left, ElementState::Pressed);
    assert!(input.mouse_down(MouseButton::Left));
    assert!(input.mouse_pressed(MouseButton::Left));

    input.begin_frame();
    assert!(input.mouse_down(MouseButton::Left));
    assert!(!input.mouse_pressed(MouseButton::Left));

    input.handle_mouse_button(MouseButton::Left, ElementState::Released);
    assert!(!input.mouse_down(MouseButton::Left));
    assert!(input.mouse_released(MouseButton::Left));
  }

  #[test]
  fn mouse_x_y_getters() {
    let mut input = Input::new();
    input.handle_mouse_move(150.0, 250.0);
    assert_eq!(input.mouse_x(), 150.0);
    assert_eq!(input.mouse_y(), 250.0);
  }

  #[test]
  fn mouse_delta_accumulates() {
    let mut input = Input::new();
    input.handle_mouse_move(10.0, 20.0);
    input.handle_mouse_move(15.0, 25.0);
    assert_eq!(input.mouse_delta(), (15.0, 25.0)); // Total delta from origin
  }

  #[test]
  fn raw_mouse_motion_adds_to_delta() {
    let mut input = Input::new();
    input.handle_raw_mouse_motion(5.0, -3.0);
    assert_eq!(input.mouse_delta(), (5.0, -3.0));

    // Accumulates with additional raw motion
    input.handle_raw_mouse_motion(2.0, 1.0);
    assert_eq!(input.mouse_delta(), (7.0, -2.0));
  }

  #[test]
  fn raw_mouse_motion_cleared_by_begin_frame() {
    let mut input = Input::new();
    input.handle_raw_mouse_motion(10.0, 20.0);
    assert_eq!(input.mouse_delta(), (10.0, 20.0));

    input.begin_frame();
    assert_eq!(input.mouse_delta(), (0.0, 0.0));
  }

  #[test]
  fn raw_mouse_motion_does_not_affect_position() {
    let mut input = Input::new();
    input.handle_mouse_move(100.0, 200.0); // set position
    input.begin_frame();

    // Raw motion adds to delta but does NOT change mouse position
    input.handle_raw_mouse_motion(50.0, 50.0);
    assert_eq!(input.mouse_delta(), (50.0, 50.0));
    assert_eq!(input.mouse_position(), (100.0, 200.0));
  }

  #[test]
  fn mouse_button_no_repeat_registration() {
    let mut input = Input::new();
    input.handle_mouse_button(MouseButton::Left, ElementState::Pressed);
    assert!(input.mouse_pressed(MouseButton::Left));

    // Repeated press (OS key repeat)
    input.handle_mouse_button(MouseButton::Left, ElementState::Pressed);
    // Should still be registered as pressed this frame
    assert!(input.mouse_pressed(MouseButton::Left));
  }
}
