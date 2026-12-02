use super::*;

/// What `Input::block_pointer` / `block_all` hide
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum InputBlock {
  #[default]
  None,
  Pointer,
  All,
}

/// Which one-shot view a query reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum OneShots {
  Frame,
  Fixed,
  Suppressed,
}

/// Whether `value` is in the one-shot set `view` reads
pub(super) fn one_shot_in<T: std::hash::Hash + Eq>(
  view: OneShots,
  frame: &HashSet<T>,
  fixed: &HashSet<T>,
  value: &T,
) -> bool {
  match view {
    OneShots::Frame => frame.contains(value),
    OneShots::Fixed => fixed.contains(value),
    OneShots::Suppressed => false,
  }
}

impl Input {
  /// Which fixed step of the frame is running: one-shots show in step 0
  /// (from the fixed view) and are suppressed in later steps.
  pub fn set_fixed_step(&mut self, index: u32) {
    self.fixed_step = Some(index);
    self.actions.set_in_step(true);
    self.actions_step_starts();
    self.pads.step_starts();
  }

  /// The fixed loop is over. If a step ran, the fixed view's one-shots were
  /// seen and are cleared; otherwise they wait for the next frame's first step.
  pub fn end_fixed_steps(&mut self, ran_any: bool) {
    self.fixed_step = None;
    self.actions.set_in_step(false);
    self.pads.in_step = false;
    if ran_any {
      self.actions_seen_by_a_step();
      self.keys_pressed_fixed.clear();
      self.keys_released_fixed.clear();
      self.mouse_buttons_pressed_fixed.clear();
      self.mouse_buttons_released_fixed.clear();
      self.pads.end_fixed();
      self.scroll_lines_fixed = (0.0, 0.0);
      self.scroll_px_fixed = (0.0, 0.0);
    }
  }

  /// The fixed step index while one runs, else 0.
  pub fn fixed_step(&self) -> u32 {
    self.fixed_step.unwrap_or(0)
  }

  #[cfg(test)]
  /// Old name for entering a later fixed step (one-shots suppressed).
  pub(crate) fn suppress_oneshots(&mut self) {
    self.fixed_step = Some(1);
  }

  #[cfg(test)]
  /// Old name for leaving the fixed loop without clearing the fixed view.
  pub(crate) fn unsuppress_oneshots(&mut self) {
    self.fixed_step = None;
  }

  pub(super) fn oneshots(&self) -> OneShots {
    match self.fixed_step {
      None => OneShots::Frame,
      Some(0) => OneShots::Fixed,
      Some(_) => OneShots::Suppressed,
    }
  }

  pub(super) fn one_shot<T: std::hash::Hash + Eq>(
    &self,
    frame: &HashSet<T>,
    fixed: &HashSet<T>,
    value: &T,
  ) -> bool {
    one_shot_in(self.oneshots(), frame, fixed, value)
  }

  /// Hide mouse presses, held buttons, mouse motion and scrolling from every
  /// query until [`unblock`](Self::unblock) or the next frame. The cursor
  /// position still reads, so hover keeps working, and releases still report,
  /// so a drag begun before the block can end.
  pub fn block_pointer(&mut self) {
    self.block = InputBlock::Pointer;
  }

  /// Hide keyboard, text, mouse and gamepad input from every query until
  /// [`unblock`](Self::unblock) or the next frame. As with
  /// [`block_pointer`](Self::block_pointer), the cursor position and releases
  /// still report. Consuming calls do nothing while blocked, so the input is
  /// still there once unblocked.
  pub fn block_all(&mut self) {
    self.block = InputBlock::All;
  }

  /// Undo [`block_pointer`](Self::block_pointer) or [`block_all`](Self::block_all)
  pub fn unblock(&mut self) {
    self.block = InputBlock::None;
  }

  pub(super) fn keys_blocked(&self) -> bool {
    self.block == InputBlock::All
  }

  pub(super) fn pointer_blocked(&self) -> bool {
    self.block != InputBlock::None
  }

  #[cfg(test)]
  /// Old name: clears key repeats between frames (begin_frame does this now).
  pub(crate) fn post_render_cleanup(&mut self) {
    self.keys_repeated.clear();
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  // ─────────────────────────────────────────────────────────────────────────────
  // Fixed Timestep Integration Tests
  // These tests simulate the engine's fixed timestep loop where multiple
  // updates can run in a single frame. Input should be consumed after
  // each update to prevent double-processing of one-shot events.
  // ─────────────────────────────────────────────────────────────────────────────

  #[test]
  fn key_pressed_only_fires_once_across_multiple_updates() {
    let mut input = Input::new();

    // Simulate: key pressed before frame starts
    input.handle_keyboard(KeyCode::Escape, ElementState::Pressed);

    // First update sees the press
    assert!(
      input.key_pressed(KeyCode::Escape),
      "First update should see key_pressed"
    );
    assert!(input.key_down(KeyCode::Escape), "Key should be held");

    // After first update, clear per-frame input (as engine does)
    input.begin_frame();

    // Second update in same frame should NOT see the press again
    assert!(
      !input.key_pressed(KeyCode::Escape),
      "Second update should NOT see key_pressed"
    );
    assert!(input.key_down(KeyCode::Escape), "Key should still be held");

    // Third update - still no press event
    input.begin_frame();
    assert!(
      !input.key_pressed(KeyCode::Escape),
      "Third update should NOT see key_pressed"
    );
    assert!(input.key_down(KeyCode::Escape), "Key should still be held");
  }

  #[test]
  fn key_down_persists_across_multiple_updates() {
    let mut input = Input::new();

    // Simulate: key pressed and held
    input.handle_keyboard(KeyCode::KeyW, ElementState::Pressed);

    // Simulate multiple fixed timestep updates (like movement input)
    for i in 0..5 {
      assert!(
        input.key_down(KeyCode::KeyW),
        "Update {} should see key_down for held key",
        i + 1
      );
      input.begin_frame();
    }

    // Key still held after all updates
    assert!(
      input.key_down(KeyCode::KeyW),
      "Key should remain held after all updates"
    );

    // Only when released does it stop
    input.handle_keyboard(KeyCode::KeyW, ElementState::Released);
    assert!(
      !input.key_down(KeyCode::KeyW),
      "Key should no longer be held after release"
    );
  }

  #[test]
  fn mouse_pressed_persists_for_ui_rendering() {
    let mut input = Input::new();

    // Simulate: mouse button pressed
    input.handle_mouse_button(MouseButton::Left, ElementState::Pressed);

    // First update sees the press
    assert!(
      input.mouse_pressed(MouseButton::Left),
      "First update should see mouse_pressed"
    );
    assert!(input.mouse_down(MouseButton::Left), "Button should be held");

    // Mouse pressed should persist until begin_frame
    assert!(
      input.mouse_pressed(MouseButton::Left),
      "Mouse pressed should persist for later readers in the frame"
    );
    assert!(
      input.mouse_down(MouseButton::Left),
      "Button should still be held"
    );

    // Only begin_frame clears mouse state (at end of frame)
    input.begin_frame();
    assert!(
      !input.mouse_pressed(MouseButton::Left),
      "Mouse pressed should be cleared after begin_frame"
    );
  }

  #[test]
  fn toggle_action_only_toggles_once_per_keypress() {
    let mut input = Input::new();
    let mut is_paused = false;

    // Simulate: user presses Escape to toggle pause
    input.handle_keyboard(KeyCode::Escape, ElementState::Pressed);

    // Simulate 3 fixed timestep updates in one frame (e.g., frame stutter)
    for _ in 0..3 {
      // Game logic: toggle pause on key_pressed
      if input.key_pressed(KeyCode::Escape) {
        is_paused = !is_paused;
      }
      input.begin_frame();
    }

    // Should only have toggled ONCE
    assert!(
      is_paused,
      "Pause should be toggled exactly once, not back to false"
    );
  }

  #[test]
  fn continuous_action_works_across_multiple_updates() {
    let mut input = Input::new();
    let mut move_count = 0;

    // Simulate: user holds W key for movement
    input.handle_keyboard(KeyCode::KeyW, ElementState::Pressed);

    // Simulate 3 fixed timestep updates
    for _ in 0..3 {
      // Game logic: move while key is held
      if input.key_down(KeyCode::KeyW) {
        move_count += 1;
      }
      input.begin_frame();
    }

    // Should have moved in ALL 3 updates
    assert_eq!(
      move_count, 3,
      "Movement should occur in all updates while key is held"
    );
  }

  #[test]
  fn key_released_only_fires_once_across_multiple_updates() {
    let mut input = Input::new();

    // Press and release key
    input.handle_keyboard(KeyCode::Space, ElementState::Pressed);
    input.handle_keyboard(KeyCode::Space, ElementState::Released);

    // First update sees the release
    assert!(
      input.key_released(KeyCode::Space),
      "First update should see key_released"
    );

    input.begin_frame();

    // Second update should NOT see the release again
    assert!(
      !input.key_released(KeyCode::Space),
      "Second update should NOT see key_released"
    );
  }

  #[test]
  fn consume_key_removes_specific_key_only() {
    let mut input = Input::new();

    // Press multiple keys
    input.handle_keyboard(KeyCode::F1, ElementState::Pressed);
    input.handle_keyboard(KeyCode::F2, ElementState::Pressed);
    input.handle_keyboard(KeyCode::Space, ElementState::Pressed);

    // Verify all are pressed
    assert!(input.key_pressed(KeyCode::F1));
    assert!(input.key_pressed(KeyCode::F2));
    assert!(input.key_pressed(KeyCode::Space));

    // Consume only F1
    input.consume_key(KeyCode::F1);

    // F1 should be consumed, others should remain
    assert!(!input.key_pressed(KeyCode::F1), "F1 should be consumed");
    assert!(input.key_pressed(KeyCode::F2), "F2 should remain");
    assert!(input.key_pressed(KeyCode::Space), "Space should remain");
  }

  // ─────────────────────────────────────────────────────────────────────────────
  // Input Consumption Utility Tests
  // ─────────────────────────────────────────────────────────────────────────────

  #[test]
  fn key_pressed_and_consume_returns_true_and_consumes() {
    let mut input = Input::new();
    input.handle_keyboard(KeyCode::Escape, ElementState::Pressed);

    // First call returns true and consumes
    assert!(input.key_pressed_and_consume(KeyCode::Escape));

    // Second call returns false (already consumed)
    assert!(!input.key_pressed_and_consume(KeyCode::Escape));

    // Regular key_pressed also returns false
    assert!(!input.key_pressed(KeyCode::Escape));

    // Consumed for the rest of the frame, held state included
    assert!(!input.key_down(KeyCode::Escape));
  }

  #[test]
  fn key_pressed_and_consume_returns_false_if_not_pressed() {
    let mut input = Input::new();
    assert!(!input.key_pressed_and_consume(KeyCode::Escape));
  }

  #[test]
  fn consume_key_press_removes_without_return() {
    let mut input = Input::new();
    input.handle_keyboard(KeyCode::Space, ElementState::Pressed);

    assert!(input.key_pressed(KeyCode::Space));
    input.consume_key_press(KeyCode::Space);
    assert!(!input.key_pressed(KeyCode::Space));
  }

  #[test]
  fn mouse_pressed_and_consume_returns_true_and_consumes() {
    let mut input = Input::new();
    input.handle_mouse_button(MouseButton::Left, ElementState::Pressed);

    // First call returns true and consumes
    assert!(input.mouse_pressed_and_consume(MouseButton::Left));

    // Second call returns false (already consumed)
    assert!(!input.mouse_pressed_and_consume(MouseButton::Left));

    // Regular mouse_pressed also returns false
    assert!(!input.mouse_pressed(MouseButton::Left));

    // Consumed for the rest of the frame, held state included
    assert!(!input.mouse_down(MouseButton::Left));
  }

  #[test]
  fn mouse_pressed_and_consume_returns_false_if_not_pressed() {
    let mut input = Input::new();
    assert!(!input.mouse_pressed_and_consume(MouseButton::Right));
  }

  #[test]
  fn consume_mouse_press_removes_without_return() {
    let mut input = Input::new();
    input.handle_mouse_button(MouseButton::Left, ElementState::Pressed);

    assert!(input.mouse_pressed(MouseButton::Left));
    input.consume_mouse_press(MouseButton::Left);
    assert!(!input.mouse_pressed(MouseButton::Left));
  }

  #[test]
  fn gamepad_button_pressed_and_consume_returns_true_and_consumes() {
    let mut input = Input::new();
    // Manually insert a gamepad button press (since we can't easily simulate gilrs)
    input.pads.players[0]
      .buttons
      .pressed
      .insert(GamepadButton::South);
    input.pads.players[0]
      .buttons
      .down
      .insert(GamepadButton::South);

    // First call returns true and consumes
    assert!(input.gamepad_button_pressed_and_consume(GamepadButton::South));

    // Second call returns false (already consumed)
    assert!(!input.gamepad_button_pressed_and_consume(GamepadButton::South));

    // Regular gamepad_button_pressed also returns false
    assert!(!input.gamepad_button_pressed(GamepadButton::South));

    // Consumed for the rest of the frame, held state included
    assert!(!input.gamepad_button_down(GamepadButton::South));
  }

  #[test]
  fn consume_gamepad_button_press_removes_without_return() {
    let mut input = Input::new();
    input.pads.players[0]
      .buttons
      .pressed
      .insert(GamepadButton::East);

    assert!(input.gamepad_button_pressed(GamepadButton::East));
    input.consume_gamepad_button_press(GamepadButton::East);
    assert!(!input.gamepad_button_pressed(GamepadButton::East));
  }

  #[test]
  fn consume_prevents_double_handling_pattern() {
    let mut input = Input::new();
    input.handle_keyboard(KeyCode::Escape, ElementState::Pressed);

    let mut menu_handled = false;
    let mut game_handled = false;

    // Menu system checks first and consumes
    if input.key_pressed_and_consume(KeyCode::Escape) {
      menu_handled = true;
    }

    // Game system checks after - should not see the press
    if input.key_pressed(KeyCode::Escape) {
      game_handled = true;
    }

    assert!(menu_handled, "Menu should have handled Escape");
    assert!(!game_handled, "Game should NOT have handled Escape");
  }

  /// Regression test: keyboard events must persist for the entire frame.
  ///
  /// Keyboard events persist until begin_frame() is called, so that every
  /// reader in the frame sees them: the UI pass (`Scene::ui`, text inputs,
  /// dropdowns), the fixed steps and per-frame code.
  ///
  /// Frame flow should be:
  /// 1. Events received -> key_pressed() returns true
  /// 2. Several readers in the frame -> key_pressed() MUST still return true
  /// 3. begin_frame() clears events -> key_pressed() returns false
  #[test]
  fn keyboard_events_persist_until_begin_frame() {
    let mut input = Input::new();

    // Simulate key press event at start of frame
    input.handle_keyboard(KeyCode::KeyA, ElementState::Pressed);
    input.handle_keyboard(KeyCode::ControlLeft, ElementState::Pressed);

    // Verify events are present (simulating update phase)
    assert!(
      input.key_pressed(KeyCode::KeyA),
      "key_pressed should be true during update"
    );
    assert!(
      input.key_down(KeyCode::ControlLeft),
      "modifier should be held during update"
    );

    // Read again (simulating multiple fixed timestep updates)
    // Events should STILL be present
    assert!(
      input.key_pressed(KeyCode::KeyA),
      "key_pressed should persist across multiple update reads"
    );

    // Read again (simulating a UI read - the critical regression case)
    // This is where the bug manifested: UI couldn't see keyboard events
    assert!(
      input.key_pressed(KeyCode::KeyA),
      "key_pressed MUST be available to the UI (regression test)"
    );
    assert!(
      input.key_down(KeyCode::ControlLeft),
      "modifier MUST be available for Ctrl+A detection in UI"
    );

    // Now simulate frame end
    input.begin_frame();

    // After begin_frame, one-shot events should be cleared
    assert!(
      !input.key_pressed(KeyCode::KeyA),
      "key_pressed should be cleared after begin_frame"
    );

    // But held state persists (key wasn't released)
    assert!(
      input.key_down(KeyCode::KeyA),
      "key_down should persist (key still held)"
    );
    assert!(
      input.key_down(KeyCode::ControlLeft),
      "modifier should persist (key still held)"
    );
  }

  // ─────────────────────────────────────────────────────────────────────────────
  // Oneshot Suppression Tests
  // ─────────────────────────────────────────────────────────────────────────────

  #[test]
  fn oneshot_suppression_blocks_pressed_events() {
    let mut input = Input::new();
    input.handle_keyboard(KeyCode::Escape, ElementState::Pressed);
    input.handle_mouse_button(MouseButton::Left, ElementState::Pressed);
    input.pads.players[0]
      .buttons
      .pressed
      .insert(GamepadButton::South);

    input.suppress_oneshots();

    assert!(!input.key_pressed(KeyCode::Escape));
    assert!(!input.mouse_pressed(MouseButton::Left));
    assert!(!input.gamepad_button_pressed(GamepadButton::South));
  }

  #[test]
  fn oneshot_suppression_blocks_released_events() {
    let mut input = Input::new();
    input.handle_keyboard(KeyCode::Escape, ElementState::Pressed);
    input.handle_keyboard(KeyCode::Escape, ElementState::Released);
    input.handle_mouse_button(MouseButton::Left, ElementState::Pressed);
    input.handle_mouse_button(MouseButton::Left, ElementState::Released);
    input.pads.players[0]
      .buttons
      .released
      .insert(GamepadButton::South);

    input.suppress_oneshots();

    assert!(!input.key_released(KeyCode::Escape));
    assert!(!input.mouse_released(MouseButton::Left));
    assert!(!input.gamepad_button_released(GamepadButton::South));
  }

  #[test]
  fn oneshot_suppression_blocks_key_repeat() {
    let mut input = Input::new();
    input.handle_keyboard(KeyCode::ArrowLeft, ElementState::Pressed);

    assert!(input.key_repeat(KeyCode::ArrowLeft));

    input.suppress_oneshots();

    assert!(!input.key_repeat(KeyCode::ArrowLeft));

    input.unsuppress_oneshots();
    assert!(input.key_repeat(KeyCode::ArrowLeft));
  }

  #[test]
  fn oneshot_suppression_blocks_text_input() {
    let mut input = Input::new();
    input.handle_text_input("hello");

    assert!(input.has_text_input());
    assert_eq!(input.text_input(), "hello");

    input.suppress_oneshots();

    assert!(!input.has_text_input());
    assert_eq!(input.text_input(), "");
  }

  #[test]
  fn oneshot_suppression_does_not_affect_down_state() {
    let mut input = Input::new();
    input.handle_keyboard(KeyCode::KeyW, ElementState::Pressed);
    input.handle_mouse_button(MouseButton::Left, ElementState::Pressed);
    input.pads.players[0]
      .buttons
      .down
      .insert(GamepadButton::South);

    input.suppress_oneshots();

    assert!(input.key_down(KeyCode::KeyW));
    assert!(input.mouse_down(MouseButton::Left));
    assert!(input.gamepad_button_down(GamepadButton::South));
  }

  #[test]
  fn suppressed_and_consume_does_not_remove_event() {
    let mut input = Input::new();
    input.handle_keyboard(KeyCode::Escape, ElementState::Pressed);
    input.handle_mouse_button(MouseButton::Left, ElementState::Pressed);
    input.pads.players[0]
      .buttons
      .pressed
      .insert(GamepadButton::South);

    input.suppress_oneshots();

    // _and_consume should return false WITHOUT removing events
    assert!(!input.key_pressed_and_consume(KeyCode::Escape));
    assert!(!input.mouse_pressed_and_consume(MouseButton::Left));
    assert!(!input.gamepad_button_pressed_and_consume(GamepadButton::South));

    // After unsuppressing, the events should still be there
    input.unsuppress_oneshots();
    assert!(input.key_pressed(KeyCode::Escape));
    assert!(input.mouse_pressed(MouseButton::Left));
    assert!(input.gamepad_button_pressed(GamepadButton::South));
  }

  #[test]
  fn unsuppress_restores_oneshot_visibility() {
    let mut input = Input::new();
    input.handle_keyboard(KeyCode::Space, ElementState::Pressed);

    input.suppress_oneshots();
    assert!(!input.key_pressed(KeyCode::Space));

    input.unsuppress_oneshots();
    assert!(input.key_pressed(KeyCode::Space));
  }

  #[test]
  fn begin_frame_resets_suppression() {
    let mut input = Input::new();
    input.suppress_oneshots();

    input.begin_frame();
    input.handle_keyboard(KeyCode::Space, ElementState::Pressed);

    // After begin_frame, suppression should be cleared
    assert!(input.key_pressed(KeyCode::Space));
  }

  #[test]
  fn fixed_timestep_simulation() {
    let mut input = Input::new();

    // Simulate: key pressed before frame starts
    input.handle_keyboard(KeyCode::Escape, ElementState::Pressed);
    input.handle_mouse_button(MouseButton::Left, ElementState::Pressed);

    // First update sees the events
    assert!(input.key_pressed(KeyCode::Escape));
    assert!(input.mouse_pressed(MouseButton::Left));

    // Engine suppresses after first update
    input.suppress_oneshots();

    // Second update does NOT see them
    assert!(!input.key_pressed(KeyCode::Escape));
    assert!(!input.mouse_pressed(MouseButton::Left));

    // Third update does NOT see them
    assert!(!input.key_pressed(KeyCode::Escape));
    assert!(!input.mouse_pressed(MouseButton::Left));

    // The fixed loop ends
    input.unsuppress_oneshots();

    // Per-frame code CAN see them
    assert!(input.key_pressed(KeyCode::Escape));
    assert!(input.mouse_pressed(MouseButton::Left));

    // Continuous state works throughout
    assert!(input.key_down(KeyCode::Escape));
    assert!(input.mouse_down(MouseButton::Left));
  }

  // ─────────────────────────────────────────────────────────────────────────────
  // Post-Render Cleanup Tests
  // Regression tests from the old frame loop, where key_repeat fired 2-3x per
  // keypress when the UI drew on consecutive frames without an update
  // (begin_frame not called). `post_render_cleanup` is a test-only shim for
  // that loop; begin_frame now runs every frame.
  // ─────────────────────────────────────────────────────────────────────────────

  #[test]
  fn post_render_cleanup_clears_key_repeat() {
    let mut input = Input::new();
    input.handle_keyboard(KeyCode::Backspace, ElementState::Pressed);

    assert!(input.key_repeat(KeyCode::Backspace));

    input.post_render_cleanup();

    // key_repeat should be cleared
    assert!(!input.key_repeat(KeyCode::Backspace));
    // But key_down should persist (key is still held)
    assert!(input.key_down(KeyCode::Backspace));
    // And key_pressed should persist (for game logic on next update)
    assert!(input.key_pressed(KeyCode::Backspace));
  }

  /// Regression test: without post_render_cleanup, a single Backspace press
  /// would fire key_repeat on 2-3 consecutive render frames when begin_frame
  /// is not called (no-update frames at high fps).
  #[test]
  fn key_repeat_fires_once_across_no_update_frames() {
    let mut input = Input::new();

    // Key pressed during event processing
    input.handle_keyboard(KeyCode::Backspace, ElementState::Pressed);

    // Frame 1 (no update): the UI checks key_repeat
    assert!(
      input.key_repeat(KeyCode::Backspace),
      "First render frame should see key_repeat"
    );
    // Engine calls post_render_cleanup (no begin_frame because no update)
    input.post_render_cleanup();

    // Frame 2 (no update): the UI checks key_repeat again
    assert!(
      !input.key_repeat(KeyCode::Backspace),
      "Second render frame must NOT see key_repeat (already processed)"
    );
    input.post_render_cleanup();

    // Frame 3 (update): begin_frame clears everything
    input.begin_frame();

    // No key event this frame, so key_repeat should be false
    assert!(!input.key_repeat(KeyCode::Backspace));
  }

  /// Same test for arrow keys — they use key_repeat for cursor movement.
  #[test]
  fn arrow_key_repeat_fires_once_across_no_update_frames() {
    let mut input = Input::new();
    input.handle_keyboard(KeyCode::ArrowLeft, ElementState::Pressed);

    // First render sees it
    assert!(input.key_repeat(KeyCode::ArrowLeft));
    input.post_render_cleanup();

    // Second render does NOT see it
    assert!(!input.key_repeat(KeyCode::ArrowLeft));

    // key_down still works (for continuous movement in game logic)
    assert!(input.key_down(KeyCode::ArrowLeft));
  }

  /// When the OS sends a real key repeat (held key), it should fire again.
  #[test]
  fn held_key_repeat_fires_on_each_os_repeat_event() {
    let mut input = Input::new();
    input.handle_keyboard(KeyCode::Backspace, ElementState::Pressed);

    // First render sees initial press
    assert!(input.key_repeat(KeyCode::Backspace));
    input.post_render_cleanup();

    // OS sends repeat event (key still held)
    input.handle_keyboard(KeyCode::Backspace, ElementState::Pressed);

    // Next render sees the OS repeat
    assert!(
      input.key_repeat(KeyCode::Backspace),
      "OS key repeat event should fire key_repeat"
    );
    input.post_render_cleanup();

    // No more OS events — key_repeat should be false
    assert!(!input.key_repeat(KeyCode::Backspace));
  }

  /// Full frame simulation: event → update → suppress → unsuppress →
  /// render → post_render_cleanup → conditional begin_frame.
  /// Verifies key_repeat fires exactly once for the text input widget
  /// and doesn't duplicate across the update/render boundary.
  #[test]
  fn full_frame_key_repeat_no_duplication() {
    let mut input = Input::new();

    // Events arrive
    input.handle_keyboard(KeyCode::Backspace, ElementState::Pressed);
    input.handle_text_input("x");

    // --- Update phase ---
    // Game update (key_repeat visible)
    assert!(input.key_repeat(KeyCode::Backspace));

    // Suppress after first update
    input.suppress_oneshots();
    assert!(!input.key_repeat(KeyCode::Backspace)); // suppressed

    // Unsuppress before render
    input.unsuppress_oneshots();

    // --- Render phase ---
    // UI: widget sees key_repeat and text_input
    assert!(input.key_repeat(KeyCode::Backspace));
    let text = input.text_input();
    assert_eq!(text, "x");

    // Widget reads text again — should be consumed
    assert_eq!(input.text_input(), "");

    // Post-render cleanup
    input.post_render_cleanup();

    // key_repeat cleared by cleanup
    assert!(!input.key_repeat(KeyCode::Backspace));

    // begin_frame (update ran)
    input.begin_frame();

    // Clean slate for next frame
    assert!(!input.key_repeat(KeyCode::Backspace));
    assert_eq!(input.text_input(), "");
  }

  #[test]
  fn block_pointer_hides_mouse_buttons_motion_and_scroll() {
    let mut input = Input::new();
    input.handle_mouse_move(40.0, 30.0);
    input.handle_mouse_button(MouseButton::Left, ElementState::Pressed);
    input.handle_mouse_button(MouseButton::Right, ElementState::Pressed);
    input.handle_mouse_button(MouseButton::Right, ElementState::Released);
    input.handle_scroll(MouseScrollDelta::LineDelta(0.0, 1.0));
    input.handle_keyboard(KeyCode::KeyW, ElementState::Pressed);

    input.block_pointer();

    assert!(!input.mouse_pressed(MouseButton::Left));
    assert!(!input.mouse_down(MouseButton::Left));
    // Releases still report, so a drag begun before the block can end
    assert!(input.mouse_released(MouseButton::Right));
    assert!(!input.mouse_pressed_and_consume(MouseButton::Left));
    assert_eq!(input.mouse_delta(), (0.0, 0.0));
    assert_eq!(input.scroll_delta(), (0.0, 0.0));
    // The cursor position still reads, for hover
    assert_eq!(input.mouse_position(), (40.0, 30.0));
    // Keys are not the pointer
    assert!(input.key_pressed(KeyCode::KeyW));
    assert!(input.key_down(KeyCode::KeyW));
  }

  #[test]
  fn block_all_hides_keys_text_and_gamepad() {
    let mut input = Input::new();
    input.handle_keyboard(KeyCode::KeyW, ElementState::Pressed);
    input.handle_keyboard(KeyCode::KeyS, ElementState::Pressed);
    input.handle_keyboard(KeyCode::KeyS, ElementState::Released);
    input.handle_text_input("w");
    input.handle_mouse_button(MouseButton::Left, ElementState::Pressed);
    input.pads.players[0]
      .buttons
      .pressed
      .insert(GamepadButton::South);
    input.pads.players[0]
      .buttons
      .down
      .insert(GamepadButton::South);
    input.pads.players[0]
      .buttons
      .released
      .insert(GamepadButton::East);
    input.apply(InputEvent::PadStick {
      stick: Stick::Left,
      x: 0.9,
      y: 0.0,
    });
    input.apply(InputEvent::PadStick {
      stick: Stick::Right,
      x: 0.0,
      y: -0.9,
    });
    input.apply(InputEvent::VirtualPadTrigger {
      pad: 0,
      trigger: PadTrigger::Left,
      value: 1.0,
    });

    input.block_all();

    assert!(!input.key_pressed(KeyCode::KeyW));
    assert!(!input.key_down(KeyCode::KeyW));
    assert!(!input.key_repeat(KeyCode::KeyW));
    assert!(input.key_released(KeyCode::KeyS));
    assert!(!input.key_pressed_and_consume(KeyCode::KeyW));
    assert!(!input.has_text_input());
    assert_eq!(input.text_input(), "");
    assert!(!input.mouse_pressed(MouseButton::Left));
    assert!(!input.gamepad_button_pressed(GamepadButton::South));
    assert!(!input.gamepad_button_down(GamepadButton::South));
    assert!(input.gamepad_button_released(GamepadButton::East));
    assert!(!input.gamepad_button_pressed_and_consume(GamepadButton::South));
    assert_eq!(input.left_stick(), (0.0, 0.0));
    assert_eq!(input.left_stick_x(), 0.0);
    assert_eq!(input.right_stick(), (0.0, 0.0));
    assert_eq!(input.right_stick_x(), 0.0);
    assert_eq!(input.right_stick_y(), 0.0);
    assert_eq!(input.left_trigger(), 0.0);
  }

  #[test]
  fn unblock_restores_input_that_blocked_consumes_left_alone() {
    let mut input = Input::new();
    input.handle_keyboard(KeyCode::Space, ElementState::Pressed);
    input.handle_mouse_button(MouseButton::Left, ElementState::Pressed);
    input.handle_text_input("a");

    input.block_all();
    assert!(!input.key_pressed_and_consume(KeyCode::Space));
    assert!(!input.mouse_pressed_and_consume(MouseButton::Left));
    assert_eq!(input.text_input(), "");

    input.unblock();
    assert!(input.key_pressed(KeyCode::Space));
    assert!(input.mouse_pressed(MouseButton::Left));
    assert_eq!(input.text_input(), "a");
  }

  #[test]
  fn begin_frame_clears_an_input_block() {
    let mut input = Input::new();
    input.block_all();

    input.begin_frame();
    input.handle_keyboard(KeyCode::Space, ElementState::Pressed);

    assert!(input.key_pressed(KeyCode::Space));
  }
}
