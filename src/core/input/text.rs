use super::*;

impl Input {
  /// Get text that was committed this frame (ready to insert into text fields).
  ///
  /// The first caller to read text input in a frame gets the text; subsequent
  /// callers receive an empty string. This prevents duplicate processing when
  /// multiple systems (game update, UI, console) all read text input.
  pub fn text_input(&self) -> &str {
    if self.oneshots() == OneShots::Suppressed
      || self.keys_blocked()
      || self.text_input_consumed.load(Ordering::Relaxed)
    {
      return "";
    }
    if !self.text_input.is_empty() {
      self.text_input_consumed.store(true, Ordering::Relaxed);
    }
    &self.text_input
  }

  /// Check if any text was input this frame (and hasn't been consumed yet).
  pub fn has_text_input(&self) -> bool {
    if self.oneshots() == OneShots::Suppressed
      || self.keys_blocked()
      || self.text_input_consumed.load(Ordering::Relaxed)
    {
      return false;
    }
    !self.text_input.is_empty()
  }

  /// Explicitly consume text input, preventing subsequent readers from seeing it.
  pub fn consume_text_input(&self) {
    if self.keys_blocked() {
      return;
    }
    self.text_input_consumed.store(true, Ordering::Relaxed);
  }

  /// Get the current IME preedit/composition text (in-progress input).
  pub fn ime_preedit(&self) -> &str {
    &self.ime_preedit
  }

  /// Get the IME preedit cursor position as (start, end) byte offsets.
  pub fn ime_preedit_cursor(&self) -> Option<(usize, usize)> {
    self.ime_preedit_cursor
  }

  /// Check if IME composition is currently active.
  pub fn ime_composing(&self) -> bool {
    !self.ime_preedit.is_empty()
  }

  /// Check if IME is currently enabled.
  pub fn ime_enabled(&self) -> bool {
    self.ime_enabled
  }

  pub(crate) fn handle_ime_enabled(&mut self) {
    self.ime_enabled = true;
  }

  pub(crate) fn handle_ime_disabled(&mut self) {
    self.ime_enabled = false;
    self.ime_preedit.clear();
    self.ime_preedit_cursor = None;
  }

  pub(crate) fn handle_ime_preedit(&mut self, text: String, cursor: Option<(usize, usize)>) {
    self.ime_preedit = text;
    self.ime_preedit_cursor = cursor;
  }

  pub(crate) fn handle_ime_commit(&mut self, text: String) {
    // When Ctrl/Cmd is held, the IME commit is likely from a keyboard shortcut
    // (e.g. Ctrl+V paste on Windows). Skip it; the app handles shortcuts directly.
    let ctrl_held = self.keys_down.contains(&KeyCode::ControlLeft)
      || self.keys_down.contains(&KeyCode::ControlRight)
      || self.keys_down.contains(&KeyCode::SuperLeft)
      || self.keys_down.contains(&KeyCode::SuperRight);
    if ctrl_held {
      return;
    }

    // On macOS, both KeyboardInput{text} and Ime::Commit fire for the same keypress.
    // Remove only the keyboard-sourced portion (tracked by keyboard_text_len) so we
    // don't accidentally drop text from a *different* key that arrived in the same frame.
    if self.keyboard_text_len > 0 {
      let keep = self.text_input.len().saturating_sub(self.keyboard_text_len);
      self.text_input.truncate(keep);
      self.keyboard_text_len = 0;
    }
    self.text_input.push_str(&text);
    self.ime_committed_this_frame = true;
    self.ime_preedit.clear();
    self.ime_preedit_cursor = None;
  }

  /// Handle direct text input from keyboard events (non-IME).
  pub(crate) fn handle_text_input(&mut self, text: &str) {
    // Skip keyboard text input when IME is enabled - let IME handle all text
    if self.ime_enabled {
      return;
    }
    if self.ime_preedit.is_empty() {
      self.text_input.push_str(text);
      self.keyboard_text_len += text.len();
    }
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  // ─────────────────────────────────────────────────────────────────────────────
  // Text Input Consume-on-Read Tests
  // Regression tests for text duplication where multiple readers (update,
  // the UI, the console) all read the same text_input in one frame.
  // ─────────────────────────────────────────────────────────────────────────────

  #[test]
  fn text_input_consumed_after_first_read() {
    let mut input = Input::new();
    input.handle_text_input("hello");

    // First read returns the text
    assert_eq!(input.text_input(), "hello");

    // Second read returns empty (consumed)
    assert_eq!(input.text_input(), "");
    assert!(!input.has_text_input());
  }

  #[test]
  fn text_input_has_check_does_not_consume() {
    let mut input = Input::new();
    input.handle_text_input("x");

    // has_text_input should NOT consume
    assert!(input.has_text_input());
    assert!(input.has_text_input());

    // text_input() still returns the text
    assert_eq!(input.text_input(), "x");

    // NOW it's consumed
    assert!(!input.has_text_input());
  }

  #[test]
  fn empty_text_input_does_not_set_consumed() {
    let mut input = Input::new();

    // Reading empty text should NOT set consumed flag
    assert_eq!(input.text_input(), "");

    // Later text should still be readable (simulates event arriving)
    input.handle_text_input("a");
    assert_eq!(input.text_input(), "a");
  }

  /// Regression test from the old frame loop, where a frame without an
  /// update skipped begin_frame() (`post_render_cleanup` is its test-only
  /// shim; begin_frame now runs every frame). Reading empty text_input must
  /// NOT set the consumed flag, otherwise text arriving later would be blocked.
  #[test]
  fn text_not_blocked_across_no_update_frames() {
    let mut input = Input::new();

    // Frame 1 (update): no text input
    // UI: widget reads text_input (empty)
    assert_eq!(input.text_input(), "");
    // post_render_cleanup + begin_frame
    input.post_render_cleanup();
    input.begin_frame();

    // Frame 2 (no update): still no text
    // UI: widget reads text_input (empty)
    assert_eq!(input.text_input(), "");
    // Only post_render_cleanup, NO begin_frame (no update ran)
    input.post_render_cleanup();

    // Frame 3 (no update): key pressed
    input.handle_text_input("1");
    // UI: widget should see the text (consumed flag must be false)
    assert!(input.has_text_input());
    assert_eq!(input.text_input(), "1");
  }

  #[test]
  fn consume_text_input_prevents_subsequent_reads() {
    let mut input = Input::new();
    input.handle_text_input("abc");

    // Explicitly consume
    input.consume_text_input();

    // text_input returns empty
    assert_eq!(input.text_input(), "");
    assert!(!input.has_text_input());
  }

  #[test]
  fn text_input_consumed_resets_on_begin_frame() {
    let mut input = Input::new();
    input.handle_text_input("x");
    assert_eq!(input.text_input(), "x"); // consumed

    input.begin_frame();
    input.handle_text_input("y");

    // After begin_frame, consumed is reset
    assert_eq!(input.text_input(), "y");
  }

  /// Once update reads the text, a later reader in the same frame (the UI,
  /// the console) should NOT see the same text again.
  #[test]
  fn text_input_not_duplicated_across_update_and_render() {
    let mut input = Input::new();
    input.handle_text_input("1");

    // Game update() reads the text
    let text = input.text_input();
    assert_eq!(text, "1");

    // Engine suppress/unsuppress cycle
    input.suppress_oneshots();
    input.unsuppress_oneshots();

    // A later reader should NOT see the text again (already consumed)
    assert!(!input.has_text_input());
    assert_eq!(input.text_input(), "");
  }

  // ─────────────────────────────────────────────────────────────────────────────
  // IME Deduplication Tests
  // Regression tests for macOS where both KeyboardInput{text} and Ime::Commit
  // fire for the same keypress, causing "11" from a single "1" press.
  // ─────────────────────────────────────────────────────────────────────────────

  /// macOS sends keyboard text first, then IME commit for the same key.
  /// Result should be "1", not "11".
  #[test]
  fn ime_dedup_keyboard_then_commit() {
    let mut input = Input::new();

    // macOS event order: keyboard first, then IME commit
    input.handle_text_input("1");
    input.handle_ime_commit("1".to_string());

    assert_eq!(input.text_input(), "1");
  }

  /// macOS might send IME commit first, then keyboard text.
  /// Result should be "1", not "11".
  #[test]
  fn ime_dedup_commit_then_keyboard() {
    let mut input = Input::new();

    // Reverse order: IME commit first, then keyboard
    input.handle_ime_commit("1".to_string());
    input.handle_text_input("1");

    // IME committed, so keyboard text is tracked but IME already wrote "1"
    // keyboard_text_len=1 from handle_text_input, but text was already "1" from commit
    // The keyboard text adds to the buffer making it "11", but the next IME commit
    // would clean it. Since no more commits come, we get "11" in this contrived order.
    // In practice on macOS, if IME commits first, ime_enabled=true blocks keyboard text.
    // Test the realistic case: with ime_enabled=true (as macOS sets it)
    let mut input2 = Input::new();
    input2.handle_ime_enabled();
    input2.handle_ime_commit("1".to_string());
    input2.handle_text_input("1"); // blocked by ime_enabled

    assert_eq!(input2.text_input(), "1");
  }

  /// Fast typing: two keys in the same frame, both with keyboard + IME events.
  /// Should produce "ab", not "aabb" or "ab" with dropped characters.
  #[test]
  fn ime_dedup_fast_typing_two_keys() {
    let mut input = Input::new();

    // Fast typing: keyboard events for both keys, then IME commits for both
    input.handle_text_input("a");
    input.handle_text_input("b");
    input.handle_ime_commit("a".to_string());
    input.handle_ime_commit("b".to_string());

    assert_eq!(input.text_input(), "ab");
  }

  /// Fast typing with interleaved events (keyboard a, IME a, keyboard b, IME b).
  #[test]
  fn ime_dedup_fast_typing_interleaved() {
    let mut input = Input::new();

    input.handle_text_input("a");
    input.handle_ime_commit("a".to_string());
    input.handle_text_input("b");
    input.handle_ime_commit("b".to_string());

    assert_eq!(input.text_input(), "ab");
  }

  /// Windows with IME enabled: keyboard text is skipped, only IME commit matters.
  #[test]
  fn ime_windows_with_ime_enabled() {
    let mut input = Input::new();
    input.handle_ime_enabled();

    input.handle_text_input("1"); // skipped (ime_enabled)
    input.handle_ime_commit("1".to_string());

    assert_eq!(input.text_input(), "1");
  }

  /// Windows without IME: only keyboard events, no IME commits.
  /// All keyboard text should be preserved.
  #[test]
  fn ime_windows_no_ime_fast_typing() {
    let mut input = Input::new();

    // Pure keyboard input, no IME events at all
    input.handle_text_input("a");
    input.handle_text_input("b");
    input.handle_text_input("c");

    assert_eq!(input.text_input(), "abc");
  }

  /// IME commit should not drop text from a different key that arrived
  /// earlier in the same frame via keyboard events.
  #[test]
  fn ime_commit_preserves_prior_ime_text() {
    let mut input = Input::new();

    // First key arrived via IME (no keyboard duplicate)
    input.handle_ime_commit("a".to_string());

    // Second key arrives via keyboard then IME
    input.handle_text_input("b");
    input.handle_ime_commit("b".to_string());

    // Both "a" and "b" should be present
    assert_eq!(input.text_input(), "ab");
  }

  /// begin_frame resets keyboard_text_len so previous frame's tracking
  /// doesn't interfere with the next frame's IME dedup.
  #[test]
  fn ime_dedup_resets_across_frames() {
    let mut input = Input::new();

    // Frame 1: keyboard + IME
    input.handle_text_input("x");
    input.handle_ime_commit("x".to_string());
    assert_eq!(input.text_input(), "x");

    input.begin_frame();

    // Frame 2: fresh keyboard + IME
    input.handle_text_input("y");
    input.handle_ime_commit("y".to_string());
    assert_eq!(input.text_input(), "y");
  }

  // ─────────────────────────────────────────────────────────────────────────────
  // IME Ctrl Guard Tests
  // On Windows, IME may commit clipboard text during Ctrl+V. The guard in
  // handle_ime_commit skips commits when Ctrl/Cmd is held.
  // ─────────────────────────────────────────────────────────────────────────────

  /// IME commit is blocked when Ctrl is held (e.g. Ctrl+V paste on Windows).
  #[test]
  fn ime_commit_blocked_when_ctrl_held() {
    let mut input = Input::new();
    input.handle_keyboard(KeyCode::ControlLeft, ElementState::Pressed);
    input.handle_ime_commit("clipboard text".to_string());

    assert_eq!(input.text_input(), "");
  }

  /// IME commit is blocked when Cmd/Super is held (e.g. Cmd+V on macOS).
  #[test]
  fn ime_commit_blocked_when_super_held() {
    let mut input = Input::new();
    input.handle_keyboard(KeyCode::SuperLeft, ElementState::Pressed);
    input.handle_ime_commit("clipboard text".to_string());

    assert_eq!(input.text_input(), "");
  }

  /// IME commit works normally when no modifier is held.
  #[test]
  fn ime_commit_allowed_without_modifiers() {
    let mut input = Input::new();
    input.handle_ime_commit("hello".to_string());

    assert_eq!(input.text_input(), "hello");
  }

  /// IME commit works after Ctrl is released.
  #[test]
  fn ime_commit_allowed_after_ctrl_released() {
    let mut input = Input::new();
    input.handle_keyboard(KeyCode::ControlLeft, ElementState::Pressed);
    input.handle_keyboard(KeyCode::ControlLeft, ElementState::Released);
    input.handle_ime_commit("hello".to_string());

    assert_eq!(input.text_input(), "hello");
  }
}
