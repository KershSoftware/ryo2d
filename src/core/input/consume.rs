use super::oneshot::OneShots;
use super::pads::Group;
use super::*;

impl Input {
  /// Hide a key from every query for the rest of the frame, including the
  /// fixed view, so gameplay never sees a press the UI took.
  pub fn consume_key(&mut self, key: KeyCode) {
    if self.keys_blocked() {
      return;
    }
    self.keys_pressed.remove(&key);
    self.keys_pressed_fixed.remove(&key);
    self.keys_released_fixed.remove(&key);
    self.consumed_keys.insert(key);
  }

  /// Hide a mouse button for the rest of the frame, including the fixed view.
  pub fn consume_mouse(&mut self, button: MouseButton) {
    if self.pointer_blocked() {
      return;
    }
    self.mouse_buttons_pressed.remove(&button);
    self.mouse_buttons_pressed_fixed.remove(&button);
    self.mouse_buttons_released_fixed.remove(&button);
    self.consumed_mouse.insert(button);
  }

  /// Hide a gamepad button for the rest of the frame, including the fixed view.
  pub fn consume_gamepad_button(&mut self, button: GamepadButton) {
    if self.keys_blocked() {
      return;
    }
    self.pads.hide_button_press(button);
    self.consumed_gamepad.insert(button);
  }

  /// Hide whatever a binding reads for the rest of the frame (the UI's
  /// navigation consumes the bindings it uses).
  pub(crate) fn consume_binding(&mut self, binding: &Binding) {
    match *binding {
      Binding::Key(key) => self.consume_key(key),
      Binding::Mouse(button) => self.consume_mouse(button),
      Binding::Pad(button) => self.consume_gamepad_button(button),
      Binding::Stick(dir) => {
        if self.keys_blocked() {
          return;
        }
        self.pads.hide_dir_press(dir);
        self.consumed_stick_dirs.insert(dir);
      }
      Binding::Axis { axis, sign } => {
        if self.keys_blocked() {
          return;
        }
        if let Some((stick, positive, negative)) = axis.stick_halves() {
          let halves = match sign {
            AxisSign::Full => [Some(positive), Some(negative)],
            AxisSign::Positive => [Some(positive), None],
            AxisSign::Negative => [Some(negative), None],
          };
          for direction in halves.into_iter().flatten() {
            let dir = StickDirection { stick, direction };
            self.pads.hide_dir_press(dir);
            self.consumed_stick_dirs.insert(dir);
          }
        } else if let Some(trigger) = axis.trigger()
          && sign != AxisSign::Negative
        {
          self.pads.hide_pull_press(trigger);
          self.consumed_pulls.insert(trigger);
        }
      }
    }
  }

  /// Take the action's press from player 0, as `consume_action` does, and
  /// hide each of its bindings pressed this frame from every query for the
  /// rest of the frame (as `consume_key` and the others do), so no other
  /// action sharing the key or button sees the press: a pause key pushing a
  /// menu whose `ui.back` is the same key. Bindings not pressed (a key held
  /// from earlier) are left alone. Nothing while `block_all` is on.
  pub fn consume_action_and_bindings(&mut self, name: &str) {
    if self.keys_blocked() {
      return;
    }
    let Some(index) = self.entry(name) else {
      return;
    };
    let mut pressed = Vec::new();
    self.actions.any_binding_at(index, |binding| {
      let group = Group::Player(0);
      if self.binding_pressed_in(binding, group, OneShots::Frame)
        || self.binding_pressed_in(binding, group, OneShots::Fixed)
      {
        pressed.push(*binding);
      }
      false
    });
    self.consume_action(name);
    for binding in &pressed {
      self.consume_binding(binding);
    }
  }

  /// Hide this frame's mouse wheel for the rest of the frame.
  pub fn consume_scroll(&mut self) {
    if self.pointer_blocked() {
      return;
    }
    self.scroll_lines = (0.0, 0.0);
    self.scroll_px = (0.0, 0.0);
    self.scroll_lines_fixed = (0.0, 0.0);
    self.scroll_px_fixed = (0.0, 0.0);
  }

  /// Hide this frame's text from later readers.
  pub fn consume_text(&mut self) {
    self.consume_text_input();
  }

  /// Check if a key was pressed this frame AND consume it, preventing other systems from seeing it.
  pub fn key_pressed_and_consume(&mut self, key: KeyCode) -> bool {
    if self.key_pressed(key) {
      self.consume_key(key);
      true
    } else {
      false
    }
  }

  /// Consume a key press without checking if it was pressed.
  pub fn consume_key_press(&mut self, key: KeyCode) {
    self.consume_key(key);
  }

  /// Check if a mouse button was pressed this frame AND consume it.
  pub fn mouse_pressed_and_consume(&mut self, button: MouseButton) -> bool {
    if self.mouse_pressed(button) {
      self.consume_mouse(button);
      true
    } else {
      false
    }
  }

  /// Consume a mouse button press without checking if it was pressed.
  pub fn consume_mouse_press(&mut self, button: MouseButton) {
    self.consume_mouse(button);
  }

  /// Check if a gamepad button was pressed this frame AND consume it.
  pub fn gamepad_button_pressed_and_consume(&mut self, button: GamepadButton) -> bool {
    if self.gamepad_button_pressed(button) {
      self.consume_gamepad_button(button);
      true
    } else {
      false
    }
  }

  /// Consume a gamepad button press without checking if it was pressed.
  pub fn consume_gamepad_button_press(&mut self, button: GamepadButton) {
    self.consume_gamepad_button(button);
  }

  /// Clear all keyboard state for this frame.
  ///
  /// Used by the developer console to block game input while typing.
  pub fn clear_keyboard_state(&mut self) {
    self.keys_pressed.clear();
    self.keys_released.clear();
    self.keys_repeated.clear();
    self.keys_pressed_fixed.clear();
    self.keys_released_fixed.clear();
    self.keys_down.clear();
    self.text_input.clear();
  }
}
