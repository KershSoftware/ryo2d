use super::*;

/// Trackpad pixels that make one line of [`Input::scroll_delta`]
const PIXELS_PER_LINE: f32 = 120.0;

impl Input {
  /// Get the scroll delta (x, y) in lines: a mouse wheel's lines plus a
  /// trackpad's logical pixels at 120 to the line (the same on every
  /// display; a high-DPI trackpad used to count physical pixels).
  /// Positive y = scroll up, negative y = scroll down
  ///
  /// Outside the fixed steps this is the frame's scroll. Inside them the
  /// first step sees the frame's scroll and later steps see none, so a step
  /// never counts it twice; a frame with no step carries its scroll to the
  /// next first step, and a pause drops it.
  pub fn scroll_delta(&self) -> (f32, f32) {
    let (lines, px) = self.scroll_parts();
    (
      lines.0 + px.0 / PIXELS_PER_LINE,
      lines.1 + px.1 / PIXELS_PER_LINE,
    )
  }

  /// A trackpad's movement (x, y) in logical pixels this frame, 0 for a
  /// mouse wheel; follow the fingers with this. On the web, browsers report
  /// mouse wheels as pixel deltas too (about 100 px a notch), so there a
  /// wheel arrives here and is non-zero. Same sign as
  /// [`Input::scroll_delta`] (positive y = scroll up) and the same
  /// fixed-step, consume and block rules.
  pub fn scroll_pixels(&self) -> (f32, f32) {
    self.scroll_parts().1
  }

  /// A mouse wheel's lines alone, trackpad pixels left out (what the UI
  /// eases; it follows the pixels at once).
  pub(crate) fn scroll_wheel_lines(&self) -> (f32, f32) {
    self.scroll_parts().0
  }

  /// This frame's scroll as (wheel lines, trackpad pixels), after the
  /// blocks and the fixed-step view
  fn scroll_parts(&self) -> ((f32, f32), (f32, f32)) {
    if self.pointer_blocked() {
      return ((0.0, 0.0), (0.0, 0.0));
    }
    match self.oneshots() {
      OneShots::Frame => (self.scroll_lines, self.scroll_px),
      OneShots::Fixed => (self.scroll_lines_fixed, self.scroll_px_fixed),
      OneShots::Suppressed => ((0.0, 0.0), (0.0, 0.0)),
    }
  }

  /// The window's physical pixels per logical pixel, which turns winit's
  /// trackpad pixels into logical ones (the engine sets it at start and when
  /// the window's changes)
  pub(crate) fn set_scale_factor(&mut self, scale_factor: f64) {
    self.scale_factor = scale_factor;
  }

  /// The scale factor `set_scale_factor` last set
  #[cfg(test)]
  pub(crate) fn scale_factor(&self) -> f64 {
    self.scale_factor
  }

  /// Handle mouse scroll (applied at once)
  pub(crate) fn handle_scroll(&mut self, delta: MouseScrollDelta) {
    match delta {
      MouseScrollDelta::LineDelta(x, y) => {
        self.scroll_lines.0 += x;
        self.scroll_lines.1 += y;
        self.scroll_lines_fixed.0 += x;
        self.scroll_lines_fixed.1 += y;
        self.last_device = InputDevice::Mouse;
      }
      // winit reports a trackpad in physical pixels
      MouseScrollDelta::PixelDelta(pos) => {
        let scale = if self.scale_factor.is_finite() && self.scale_factor > 0.0 {
          self.scale_factor
        } else {
          1.0
        };
        self.handle_scroll_pixels((pos.x / scale) as f32, (pos.y / scale) as f32);
      }
    }
  }

  /// Handle a trackpad movement in logical pixels (applied at once)
  pub(crate) fn handle_scroll_pixels(&mut self, x: f32, y: f32) {
    self.scroll_px.0 += x;
    self.scroll_px.1 += y;
    self.scroll_px_fixed.0 += x;
    self.scroll_px_fixed.1 += y;
    self.last_device = InputDevice::Mouse;
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  use crate::core::input::tests::frame;

  #[test]
  fn scroll_accumulates_within_frame() {
    let mut input = Input::new();

    input.handle_scroll(MouseScrollDelta::LineDelta(1.0, 2.0));
    input.handle_scroll(MouseScrollDelta::LineDelta(0.5, 1.0));
    assert_eq!(input.scroll_delta(), (1.5, 3.0));

    input.begin_frame();
    assert_eq!(input.scroll_delta(), (0.0, 0.0));
  }

  fn physical(x: f64, y: f64) -> MouseScrollDelta {
    MouseScrollDelta::PixelDelta(winit::dpi::PhysicalPosition::new(x, y))
  }

  fn trackpad(x: f32, y: f32) -> InputEvent {
    InputEvent::ScrollPixels { x, y }
  }

  #[test]
  fn small_trackpad_events_add_up_to_exact_logical_pixels() {
    let mut input = Input::new();
    input.set_scale_factor(2.0);
    // 20 events of 0.75 physical pixels on a 2x display
    for _ in 0..20 {
      input.queue(InputEvent::Scroll(physical(0.75, -1.5)));
    }
    input.begin_frame();
    assert_eq!(input.scroll_pixels(), (7.5, -15.0));
    assert_eq!(input.scroll_delta(), (7.5 / 120.0, -15.0 / 120.0));
    assert_eq!(input.scroll_wheel_lines(), (0.0, 0.0));
    input.begin_frame();
    assert_eq!(input.scroll_pixels(), (0.0, 0.0));
  }

  #[test]
  fn a_wheel_adds_no_pixels_and_a_trackpad_no_lines() {
    let mut input = Input::new();
    input.handle_scroll(MouseScrollDelta::LineDelta(1.0, -2.0));
    assert_eq!(input.scroll_pixels(), (0.0, 0.0));
    assert_eq!(input.scroll_wheel_lines(), (1.0, -2.0));
    input.handle_scroll_pixels(60.0, 120.0);
    assert_eq!(input.scroll_pixels(), (60.0, 120.0));
    assert_eq!(input.scroll_wheel_lines(), (1.0, -2.0));
    assert_eq!(input.scroll_delta(), (1.5, -1.0));
  }

  #[test]
  fn a_physical_pixel_delta_counts_half_as_many_logical_pixels_at_2x() {
    let mut input = Input::new();
    input.set_scale_factor(2.0);
    input.handle_scroll(physical(4.0, 6.0));
    assert_eq!(input.scroll_pixels(), (2.0, 3.0));
    // Lines and logical pixels are not scaled
    input.handle_scroll(MouseScrollDelta::LineDelta(1.0, 2.0));
    input.handle_scroll_pixels(1.0, 1.0);
    assert_eq!(input.scroll_pixels(), (3.0, 4.0));
    assert_eq!(input.scroll_wheel_lines(), (1.0, 2.0));
    // A bad factor leaves the pixels as they are
    for bad in [0.0, -1.0, f64::NAN] {
      let mut input = Input::new();
      input.set_scale_factor(bad);
      input.handle_scroll(physical(4.0, 6.0));
      assert_eq!(input.scroll_pixels(), (4.0, 6.0));
    }
  }

  #[test]
  fn trackpad_pixels_follow_the_blocked_consumed_and_fixed_rules() {
    let mut input = Input::new();
    frame(&mut input, vec![trackpad(0.0, 30.0)]);
    assert_eq!(input.scroll_pixels(), (0.0, 30.0));
    input.set_fixed_step(0);
    assert_eq!(input.scroll_pixels(), (0.0, 30.0));
    input.set_fixed_step(1);
    assert_eq!(input.scroll_pixels(), (0.0, 0.0), "once per frame");
    input.end_fixed_steps(true);
    input.begin_frame();
    input.set_fixed_step(0);
    assert_eq!(input.scroll_pixels(), (0.0, 0.0), "seen once, gone");

    // A frame with no step carries its pixels to the next first step
    let mut input = Input::new();
    frame(&mut input, vec![trackpad(0.0, 5.0)]);
    input.end_fixed_steps(false);
    frame(&mut input, vec![trackpad(0.0, 7.0)]);
    input.set_fixed_step(0);
    assert_eq!(input.scroll_pixels(), (0.0, 12.0));

    let mut input = Input::new();
    frame(&mut input, vec![trackpad(0.0, 5.0)]);
    input.consume_scroll();
    assert_eq!(input.scroll_pixels(), (0.0, 0.0));
    input.set_fixed_step(0);
    assert_eq!(input.scroll_pixels(), (0.0, 0.0));

    let mut input = Input::new();
    input.handle_scroll_pixels(0.0, 5.0);
    input.block_pointer();
    assert_eq!(input.scroll_pixels(), (0.0, 0.0));
    assert_eq!(input.scroll_wheel_lines(), (0.0, 0.0));
  }

  #[test]
  fn scroll_pixel_delta_conversion() {
    let mut input = Input::new();
    input.set_scale_factor(2.0);
    // 240 x 480 physical pixels are 120 x 240 logical: 1 x 2 lines
    input.handle_scroll(physical(240.0, 480.0));
    assert_eq!(input.scroll_delta(), (1.0, 2.0)); // Divided by 120.0
  }

  #[test]
  fn the_wheel_shows_in_the_first_fixed_step_only() {
    let mut input = Input::new();
    frame(
      &mut input,
      vec![InputEvent::Scroll(MouseScrollDelta::LineDelta(0.0, 2.0))],
    );
    assert_eq!(
      input.scroll_delta(),
      (0.0, 2.0),
      "the frame view, as the UI pass reads it"
    );
    input.set_fixed_step(0);
    assert_eq!(input.scroll_delta(), (0.0, 2.0));
    input.set_fixed_step(1);
    assert_eq!(
      input.scroll_delta(),
      (0.0, 0.0),
      "a second step must not count it again"
    );
    input.end_fixed_steps(true);
    input.begin_frame();
    input.set_fixed_step(0);
    assert_eq!(input.scroll_delta(), (0.0, 0.0), "seen once, gone");
  }

  #[test]
  fn a_wheel_with_no_fixed_step_waits_for_the_next_frame() {
    let mut input = Input::new();
    frame(
      &mut input,
      vec![InputEvent::Scroll(MouseScrollDelta::LineDelta(0.0, -1.0))],
    );
    input.end_fixed_steps(false);
    frame(
      &mut input,
      vec![InputEvent::Scroll(MouseScrollDelta::LineDelta(0.0, -1.0))],
    );
    input.set_fixed_step(0);
    assert_eq!(
      input.scroll_delta(),
      (0.0, -2.0),
      "both frames' steps reach the first step that runs"
    );
  }

  #[test]
  fn a_paused_frame_drops_the_wheel() {
    let mut input = Input::new();
    frame(
      &mut input,
      vec![InputEvent::Scroll(MouseScrollDelta::LineDelta(0.0, 3.0))],
    );
    // The engine passes `step > 0 || paused`: a pause clears what no step saw
    input.end_fixed_steps(true);
    input.begin_frame();
    input.set_fixed_step(0);
    assert_eq!(input.scroll_delta(), (0.0, 0.0));
  }

  #[test]
  fn consuming_the_wheel_hides_it_from_the_fixed_steps() {
    let mut input = Input::new();
    frame(
      &mut input,
      vec![InputEvent::Scroll(MouseScrollDelta::LineDelta(0.0, 1.0))],
    );
    input.consume_scroll();
    input.set_fixed_step(0);
    assert_eq!(input.scroll_delta(), (0.0, 0.0));
  }
}
