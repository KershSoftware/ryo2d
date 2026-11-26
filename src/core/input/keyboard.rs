use super::*;

impl Input {
  /// Returns true if the key is currently held down
  pub fn key_down(&self, key: KeyCode) -> bool {
    !self.keys_blocked() && !self.consumed_keys.contains(&key) && self.keys_down.contains(&key)
  }

  /// Returns true if the key was just pressed (once per frame, and once in
  /// the first fixed step after the press)
  pub fn key_pressed(&self, key: KeyCode) -> bool {
    self.key_pressed_in(self.oneshots(), key)
  }

  /// `key_pressed` in the one-shot view `view`
  pub(super) fn key_pressed_in(&self, view: OneShots, key: KeyCode) -> bool {
    if self.keys_blocked() || self.consumed_keys.contains(&key) {
      return false;
    }
    one_shot_in(view, &self.keys_pressed, &self.keys_pressed_fixed, &key)
  }

  /// Whether a press of `key` is still waiting for a fixed step to see it
  pub(crate) fn key_press_pending(&self, key: KeyCode) -> bool {
    self.keys_pressed_fixed.contains(&key)
  }

  /// Returns true if the key was just released
  pub fn key_released(&self, key: KeyCode) -> bool {
    self.one_shot(&self.keys_released, &self.keys_released_fixed, &key)
  }

  /// Returns true if the key fired this frame (initial press OR repeat).
  ///
  /// Use this for text editing keys like arrows, backspace, delete that
  /// should repeat when held down.
  pub fn key_repeat(&self, key: KeyCode) -> bool {
    if self.keys_blocked()
      || self.consumed_keys.contains(&key)
      || self.oneshots() == OneShots::Suppressed
    {
      return false;
    }
    self.keys_repeated.contains(&key)
  }

  /// Whether `key` is physically held: pressed and not yet released, even
  /// when the keyboard's state was cleared since (`clear_keyboard_state`)
  pub(crate) fn key_physically_held(&self, key: KeyCode) -> bool {
    self.keys_held.contains(&key)
  }

  /// Forget the keys physically held: the window lost focus, and their
  /// releases may go to another application. A release that comes later
  /// for a key no longer held changes nothing.
  pub(crate) fn forget_held_keys(&mut self) {
    self.keys_held.clear();
  }

  /// Handle a keyboard event (applied at once)
  pub(crate) fn handle_keyboard(&mut self, key: KeyCode, state: ElementState) {
    match state {
      ElementState::Pressed => {
        // Only register as "pressed" if it wasn't already down (prevents key repeat)
        if !self.keys_down.contains(&key) {
          self.keys_pressed.insert(key);
          self.keys_pressed_fixed.insert(key);
          self.last_device = InputDevice::Keyboard;
        }
        self.keys_down.insert(key);
        self.keys_held.insert(key);
        // Always register in keys_repeated (includes initial press and repeats)
        self.keys_repeated.insert(key);
      }
      ElementState::Released => {
        self.keys_down.remove(&key);
        self.keys_held.remove(&key);
        self.keys_released.insert(key);
        self.keys_released_fixed.insert(key);
      }
    }
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn forgetting_held_keys_leaves_what_a_game_reads_and_tolerates_late_releases() {
    let mut input = Input::new();
    input.handle_keyboard(KeyCode::SuperLeft, ElementState::Pressed);
    assert!(input.key_physically_held(KeyCode::SuperLeft));
    input.forget_held_keys();
    assert!(!input.key_physically_held(KeyCode::SuperLeft));
    assert!(
      input.key_down(KeyCode::SuperLeft),
      "a game's keys are as they were"
    );
    input.handle_keyboard(KeyCode::SuperLeft, ElementState::Released);
    assert!(!input.key_physically_held(KeyCode::SuperLeft));
    input.handle_keyboard(KeyCode::KeyA, ElementState::Pressed);
    assert!(
      input.key_physically_held(KeyCode::KeyA),
      "later presses count"
    );
  }

  #[test]
  fn key_down_tracks_held_keys() {
    let mut input = Input::new();

    input.handle_keyboard(KeyCode::KeyW, ElementState::Pressed);
    assert!(input.key_down(KeyCode::KeyW));
    assert!(!input.key_down(KeyCode::KeyA));

    input.handle_keyboard(KeyCode::KeyW, ElementState::Released);
    assert!(!input.key_down(KeyCode::KeyW));
  }

  #[test]
  fn key_pressed_only_fires_once() {
    let mut input = Input::new();

    input.handle_keyboard(KeyCode::KeyW, ElementState::Pressed);
    assert!(input.key_pressed(KeyCode::KeyW));

    // Simulate holding the key (repeated press events)
    input.handle_keyboard(KeyCode::KeyW, ElementState::Pressed);
    assert!(input.key_pressed(KeyCode::KeyW)); // Still true this frame

    // Next frame - pressed should clear
    input.begin_frame();
    assert!(!input.key_pressed(KeyCode::KeyW));
    assert!(input.key_down(KeyCode::KeyW)); // But still held
  }

  #[test]
  fn key_released_fires_on_release() {
    let mut input = Input::new();

    input.handle_keyboard(KeyCode::KeyW, ElementState::Pressed);
    input.handle_keyboard(KeyCode::KeyW, ElementState::Released);
    assert!(input.key_released(KeyCode::KeyW));

    input.begin_frame();
    assert!(!input.key_released(KeyCode::KeyW));
  }

  #[test]
  fn key_repeat_fires_on_initial_and_repeat() {
    let mut input = Input::new();

    // Initial press - both key_pressed and key_repeat fire
    input.handle_keyboard(KeyCode::ArrowLeft, ElementState::Pressed);
    assert!(input.key_pressed(KeyCode::ArrowLeft));
    assert!(input.key_repeat(KeyCode::ArrowLeft));

    // Simulate next frame with key still held
    input.begin_frame();

    // Key repeat event (OS sends another Pressed event)
    input.handle_keyboard(KeyCode::ArrowLeft, ElementState::Pressed);

    // key_pressed should NOT fire (already held)
    assert!(!input.key_pressed(KeyCode::ArrowLeft));
    // key_repeat SHOULD fire (for continuous action)
    assert!(input.key_repeat(KeyCode::ArrowLeft));
    // key_down should still be true
    assert!(input.key_down(KeyCode::ArrowLeft));
  }

  #[test]
  fn key_repeat_clears_each_frame() {
    let mut input = Input::new();

    input.handle_keyboard(KeyCode::Backspace, ElementState::Pressed);
    assert!(input.key_repeat(KeyCode::Backspace));

    input.begin_frame();

    // No new press event this frame
    assert!(!input.key_repeat(KeyCode::Backspace));
    // But key is still held
    assert!(input.key_down(KeyCode::Backspace));
  }
}
