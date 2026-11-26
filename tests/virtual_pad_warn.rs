//! A virtual pad past the last is warned about once. A process of its own:
//! `warn_once!` warns once per process, so nothing else may reach it first.

use ryo2d::prelude::*;
use ryo2d::testing::capture_log;

#[test]
fn a_virtual_pad_past_the_last_is_warned_once() {
  let log = capture_log();
  let mut input = Input::new();
  for _ in 0..5 {
    input.queue(InputEvent::VirtualPadButton {
      pad: VIRTUAL_PADS,
      button: GamepadButton::South,
      pressed: true,
    });
    input.begin_frame();
  }
  assert_eq!(input.pads().count(), 0, "ignored");
  assert_eq!(log.containing("virtual pad 4 ignored"), 1);
}
