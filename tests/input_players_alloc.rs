//! Allocations of input frames that read the actions for four players, each
//! on its own pad (digital, 1D and 2D reads), counted by a global allocator
//! in this test binary
// This test binary must hold exactly one test: the allocator is global,
// and a second test on another thread would count into it

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};

use ryo2d::prelude::*;

struct Counting;
static ALLOCATIONS: AtomicUsize = AtomicUsize::new(0);

unsafe impl GlobalAlloc for Counting {
  unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
    ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
    unsafe { System.alloc(layout) }
  }
  unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
    unsafe { System.dealloc(ptr, layout) }
  }
  unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
    ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
    unsafe { System.realloc(ptr, layout, size) }
  }
}

#[global_allocator]
static GLOBAL: Counting = Counting;

const ACTIONS: [&str; 7] = [
  "jump",
  "fire",
  "left",
  "right",
  "ui.confirm",
  "move",
  "throttle",
];
/// Read as values and vectors too
const ANALOGUE: [&str; 3] = ["move", "throttle", "turn"];

/// One frame: every pad presses or releases South and pushes its stick one
/// way or the other, then each player's actions are read in the frame view
/// and the first fixed step's; returns how many reads were true
fn frame(input: &mut Input, n: u32) -> usize {
  let down = n.is_multiple_of(2);
  for pad in 0..4 {
    input.queue(InputEvent::VirtualPadButton {
      pad,
      button: GamepadButton::South,
      pressed: down,
    });
    input.queue(InputEvent::VirtualPadStick {
      pad,
      stick: Stick::Left,
      x: if down { -0.9 } else { 0.9 },
      y: 0.0,
    });
    input.queue(InputEvent::VirtualPadTrigger {
      pad,
      trigger: Trigger::Right,
      value: if down { 0.8 } else { 0.1 },
    });
  }
  input.begin_frame();
  let mut seen = 0;
  for step in [None, Some(0)] {
    if let Some(step) = step {
      input.set_fixed_step(step);
    }
    for player in [
      PlayerId::ONE,
      PlayerId::TWO,
      PlayerId::THREE,
      PlayerId::FOUR,
    ] {
      let player = input.player(player);
      for action in ACTIONS {
        seen += usize::from(player.action_pressed(action));
        seen += usize::from(player.action_held(action));
        seen += usize::from(player.action_released(action));
      }
      for action in ANALOGUE {
        seen += usize::from(player.action_value(action) != 0.0);
        seen += usize::from(player.action_vector(action) != Vec2::ZERO);
      }
      // A misspelt name, warned on its first read, costs nothing after
      seen += usize::from(player.action_held("jmup"));
      seen += usize::from(player.button_down(GamepadButton::South));
      seen += usize::from(player.stick(Stick::Left).x != 0.0);
    }
  }
  input.end_fixed_steps(true);
  seen
}

#[test]
fn reading_actions_for_four_players_allocates_nothing() {
  let mut input = Input::new();
  input
    .actions_mut()
    .bind("jump", [Binding::Pad(GamepadButton::South)])
    .bind("fire", [Binding::Key(KeyCode::KeyF)])
    .bind(
      "left",
      [Binding::Stick(StickDirection {
        stick: Stick::Left,
        direction: Direction::Left,
      })],
    )
    .bind(
      "right",
      [Binding::Stick(StickDirection {
        stick: Stick::Left,
        direction: Direction::Right,
      })],
    )
    .bind_vector(
      "move",
      VectorBinding::wasd()
        .and(VectorBinding::dpad())
        .with_stick(Stick::Left),
    )
    .bind("throttle", [Binding::axis(PadAxis::RightTrigger)])
    .bind_axis(
      "turn",
      AxisBinding::keys(KeyCode::KeyA, KeyCode::KeyD)
        .and(AxisBinding::axis(PadAxis::LeftX))
        .with_deadzone(0.2),
    );
  for pad in 0..4 {
    input.queue(InputEvent::VirtualPadConnected(pad));
  }
  input.begin_frame();
  let pads: Vec<PadId> = input.pads().collect();
  for (pad, player) in pads.iter().zip([
    PlayerId::ONE,
    PlayerId::TWO,
    PlayerId::THREE,
    PlayerId::FOUR,
  ]) {
    input.assign_pad(*pad, player);
  }
  // Warm up: the sets and the queue grow to what a frame needs
  for n in 0..8 {
    frame(&mut input, n);
  }
  let mut made = Vec::with_capacity(32);
  let mut seen = 0;
  for n in 8..40 {
    let before = ALLOCATIONS.load(Ordering::Relaxed);
    seen += frame(&mut input, n);
    made.push(ALLOCATIONS.load(Ordering::Relaxed) - before);
  }
  assert!(seen > 0, "the players read their pads");
  assert!(
    made.iter().all(|&made| made == 0),
    "allocations of each steady frame: {made:?}"
  );
}
