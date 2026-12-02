use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use winit::event::{ElementState, MouseButton, MouseScrollDelta};
use winit::keyboard::KeyCode;

use crate::core::ecs::Vec2;
use crate::core::ecs::kernel::Resource;

mod action_state;
pub(crate) mod actions;
mod analogue;
mod consume;
mod devices;
mod keyboard;
mod labels;
mod mouse;
mod oneshot;
mod pads;
mod players;
mod rumble;
mod scroll;
mod text;

use devices::DeadzoneLayers;
pub(crate) use devices::sanitise_deadzone;
pub use devices::{
  DEFAULT_STICK_DEADZONE, DEFAULT_TRIGGER_DEADZONE, GamepadButton, MAX_DEADZONE, PadTrigger, Stick,
};
use oneshot::{InputBlock, OneShots, one_shot_in};
use pads::Group;
use pads::Pads;
pub use pads::{PadId, PadView, VIRTUAL_PADS};
pub(crate) use players::PlayerEvent;
pub use players::{PLAYERS, PlayerId, PlayerInput, PlayerInputMut, PlayerJoined, PlayerPadLost};
pub(crate) use rumble::RumbleRequest;
pub use rumble::{MAX_RUMBLE_SECONDS, Rumble};

pub use actions::{
  Actions, AxisBinding, AxisSign, Binding, Direction, PadAxis, Rebound, StickDirection,
  VectorBinding,
};
pub use labels::PadFamily;

/// The kind of device the player used last: prompts and the focus ring follow it
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum InputDevice {
  #[default]
  Mouse,
  Keyboard,
  Gamepad,
}

/// A window or gamepad event, applied at the next `begin_frame`.
#[derive(Debug, Clone)]
pub enum InputEvent {
  Key {
    key: KeyCode,
    pressed: bool,
  },
  Text(String),
  MouseButton {
    button: MouseButton,
    pressed: bool,
  },
  MouseMove {
    x: f64,
    y: f64,
  },
  RawMouseMotion {
    dx: f64,
    dy: f64,
  },
  /// A wheel step in lines, or a trackpad movement in winit's physical
  /// pixels (the window forwards its `MouseWheel` delta as it is; `Input`
  /// divides pixels by the window's scale factor)
  Scroll(MouseScrollDelta),
  /// A trackpad movement already in logical pixels, +y up (what scripts and
  /// the test helpers queue)
  ScrollPixels {
    x: f32,
    y: f32,
  },
  ImeEnabled,
  ImeDisabled,
  ImePreedit {
    text: String,
    cursor: Option<(usize, usize)>,
  },
  ImeCommit(String),
  /// A gilrs pad connected; its UUID finds its old `PadId` when gilrs gives
  /// a reconnect a new id. `force_feedback` is gilrs' `is_ff_supported`
  GamepadConnected {
    id: gilrs::GamepadId,
    name: String,
    uuid: [u8; 16],
    force_feedback: bool,
  },
  GamepadDisconnected(gilrs::GamepadId),
  GamepadButton {
    id: gilrs::GamepadId,
    button: gilrs::Button,
    pressed: bool,
  },
  GamepadTrigger {
    id: gilrs::GamepadId,
    button: gilrs::Button,
    value: f32,
  },
  GamepadAxis {
    id: gilrs::GamepadId,
    axis: gilrs::Axis,
    value: f32,
  },
  /// A button on virtual pad 0 (scripted and headless input, with no gilrs
  /// id): `VirtualPadButton` with pad 0
  PadButton {
    button: GamepadButton,
    pressed: bool,
  },
  /// A stick position (-1..1 each axis, +y up) on virtual pad 0
  PadStick {
    stick: Stick,
    x: f32,
    y: f32,
  },
  /// A button on virtual pad `pad` (0 to 3), which connects on first use
  VirtualPadButton {
    pad: u8,
    button: GamepadButton,
    pressed: bool,
  },
  /// A stick position (-1..1 each axis, +y up) on virtual pad `pad`
  VirtualPadStick {
    pad: u8,
    stick: Stick,
    x: f32,
    y: f32,
  },
  /// A trigger's value (0..1) on virtual pad `pad`
  VirtualPadTrigger {
    pad: u8,
    trigger: PadTrigger,
    value: f32,
  },
  /// Connect virtual pad `pad` (it keeps its `PadId` across a disconnect)
  VirtualPadConnected(u8),
  /// Disconnect virtual pad `pad`: what it held is released
  VirtualPadDisconnected(u8),
}

/// How many warned unbound names `Input` can recognise without a lock
const UNBOUND_HASHES: usize = 16;

/// Input state for the frame, a resource and `SceneContext::input`.
///
/// Events are queued as they arrive and applied at `begin_frame`. One-shot
/// queries (`just pressed`, `just released`) have two views: the frame view,
/// true for exactly one frame, and the fixed view, true in the first fixed
/// step after the event even when that step runs in a later frame. Consuming
/// an input hides it from both for the rest of the frame.
#[derive(Debug, Default, Resource)]
pub struct Input {
  pending: Vec<InputEvent>,

  // Keyboard state
  keys_down: HashSet<KeyCode>,
  /// The keys physically held: set on a press, removed on a release, and
  /// left alone by `clear_keyboard_state`, so the developer console still
  /// sees a modifier pressed on an earlier frame
  keys_held: HashSet<KeyCode>,
  keys_pressed: HashSet<KeyCode>,
  keys_released: HashSet<KeyCode>,
  keys_pressed_fixed: HashSet<KeyCode>,
  keys_released_fixed: HashSet<KeyCode>,
  /// Keys that fired this frame (includes initial press AND repeats)
  keys_repeated: HashSet<KeyCode>,
  consumed_keys: HashSet<KeyCode>,

  // Mouse button state
  mouse_buttons_down: HashSet<MouseButton>,
  mouse_buttons_pressed: HashSet<MouseButton>,
  mouse_buttons_released: HashSet<MouseButton>,
  mouse_buttons_pressed_fixed: HashSet<MouseButton>,
  mouse_buttons_released_fixed: HashSet<MouseButton>,
  consumed_mouse: HashSet<MouseButton>,

  // Mouse position (in pixels, relative to window)
  mouse_x: f32,
  mouse_y: f32,
  mouse_delta_x: f32,
  mouse_delta_y: f32,

  // Mouse scroll
  /// The window's physical pixels per logical pixel (0 until set: 1)
  scale_factor: f64,
  /// Wheel lines this frame (`LineDelta` only)
  scroll_lines: (f32, f32),
  /// Trackpad movement this frame, in logical pixels (pixel scrolls only)
  scroll_px: (f32, f32),
  /// Both for the fixed steps: kept until a step has seen them
  scroll_lines_fixed: (f32, f32),
  scroll_px_fixed: (f32, f32),

  /// The device behind the newest input
  last_device: InputDevice,

  // Text input (from IME or keyboard)
  /// Text committed this frame (ready to insert)
  text_input: String,
  /// IME preedit/composition text (in-progress input, display but don't commit)
  ime_preedit: String,
  /// IME preedit cursor position (start, end) in bytes
  ime_preedit_cursor: Option<(usize, usize)>,
  /// Whether IME is currently enabled
  ime_enabled: bool,
  /// Whether IME committed text this frame (used to prevent duplicate input from keyboard events)
  ime_committed_this_frame: bool,
  /// Bytes of text_input that came from handle_text_input (keyboard) this frame
  keyboard_text_len: usize,
  /// Whether text_input has been consumed this frame (first reader wins)
  text_input_consumed: AtomicBool,

  /// Every gamepad, and what every pad and each player's pads read together
  pads: Pads,
  /// `Some(players)` while pads join the first `players` players on their
  /// first press (`join_on_press`)
  joining: Option<players::Joining>,
  /// Joins and lost pads, for the engine to send as messages
  player_events: Vec<PlayerEvent>,
  /// Rumble requests for the engine, and the log headless engines keep
  rumbles: rumble::Rumbles,
  /// Pad buttons and stick directions consumed this frame, on every pad
  consumed_gamepad: HashSet<GamepadButton>,
  consumed_stick_dirs: HashSet<StickDirection>,
  consumed_pulls: HashSet<PadTrigger>,
  /// The game's and the player's deadzones (the pads keep the ones in use)
  deadzones: DeadzoneLayers,

  /// `Some(i)` while fixed step `i` of the frame runs; one-shots then read
  /// the fixed view (step 0) or nothing (later steps)
  fixed_step: Option<u32>,

  /// Input hidden from queries until `unblock` or the next frame
  block: InputBlock,

  /// The game clock in seconds, and whether it is paused, as the engine
  /// set it this frame (`action_pressed_within` measures by it)
  clock: f64,
  clock_paused: bool,
  /// The names read but never bound that were warned about (once each)
  unbound_warned: std::sync::Mutex<Vec<String>>,
  /// Hashes of the first warned names (0 for a free slot), checked without
  /// the lock, so a misspelt name read every frame takes no lock after its
  /// warning
  unbound_hashes: [std::sync::atomic::AtomicU64; UNBOUND_HASHES],

  actions: Actions,
}

impl Input {
  pub fn new() -> Self {
    Input {
      actions: Actions::with_engine_defaults(),
      ..Input::default()
    }
  }

  /// Queue an event; it takes effect at the next `begin_frame`.
  pub fn queue(&mut self, event: InputEvent) {
    self.pending.push(event);
  }

  /// Start a frame: forget last frame's one-shots and consumptions, then
  /// apply everything queued since the previous frame.
  pub fn begin_frame(&mut self) {
    // Last frame's presses, as gameplay saw them, are buffered first
    self.fixed_step = None;
    self.actions.set_in_step(false);
    self.pads.in_step = false;
    self.end_actions_frame();
    self.keys_pressed.clear();
    self.keys_released.clear();
    self.keys_repeated.clear();
    self.consumed_keys.clear();
    self.mouse_buttons_pressed.clear();
    self.mouse_buttons_released.clear();
    self.consumed_mouse.clear();
    self.mouse_delta_x = 0.0;
    self.mouse_delta_y = 0.0;
    self.scroll_lines = (0.0, 0.0);
    self.scroll_px = (0.0, 0.0);
    // Clear committed text, but keep preedit (it persists until cleared by IME)
    self.text_input.clear();
    self.ime_committed_this_frame = false;
    self.keyboard_text_len = 0;
    self.text_input_consumed.store(false, Ordering::Relaxed);
    self.pads.end_frame();
    self.consumed_gamepad.clear();
    self.consumed_stick_dirs.clear();
    self.consumed_pulls.clear();
    self.fixed_step = None;
    self.block = InputBlock::None;
    self.pads.refresh_digital_if_stale();
    // The queue keeps its capacity: a steady stream of events allocates nothing
    let mut pending = std::mem::take(&mut self.pending);
    // While joining, a key or mouse press anywhere in the frame's events
    // keeps player 0 for the keyboard before any pad press is applied, so
    // the order the events came in does not matter
    if self.joining.is_some() && pending.iter().any(|event| self.claims_keyboard(event)) {
      self.keyboard_used();
    }
    for event in pending.drain(..) {
      self.apply(event);
    }
    self.pending = pending;
    self.begin_actions_frame();
  }

  fn apply(&mut self, event: InputEvent) {
    if self.joining.is_some() && self.claims_keyboard(&event) {
      self.keyboard_used();
    }
    self.apply_now(event);
  }

  /// A fresh key or mouse press (not a held key's auto-repeat), which
  /// keeps player 0 for the keyboard while joining
  fn claims_keyboard(&self, event: &InputEvent) -> bool {
    match *event {
      InputEvent::Key { key, pressed: true } => !self.keys_down.contains(&key),
      InputEvent::MouseButton { pressed: true, .. } => true,
      _ => false,
    }
  }

  fn apply_now(&mut self, event: InputEvent) {
    match event {
      InputEvent::Key { key, pressed } => self.handle_keyboard(
        key,
        if pressed {
          ElementState::Pressed
        } else {
          ElementState::Released
        },
      ),
      InputEvent::Text(text) => self.handle_text_input(&text),
      InputEvent::MouseButton { button, pressed } => self.handle_mouse_button(
        button,
        if pressed {
          ElementState::Pressed
        } else {
          ElementState::Released
        },
      ),
      InputEvent::MouseMove { x, y } => self.handle_mouse_move(x, y),
      InputEvent::RawMouseMotion { dx, dy } => self.handle_raw_mouse_motion(dx, dy),
      InputEvent::Scroll(delta) => self.handle_scroll(delta),
      InputEvent::ScrollPixels { x, y } => self.handle_scroll_pixels(x, y),
      InputEvent::ImeEnabled => self.handle_ime_enabled(),
      InputEvent::ImeDisabled => self.handle_ime_disabled(),
      InputEvent::ImePreedit { text, cursor } => self.handle_ime_preedit(text, cursor),
      InputEvent::ImeCommit(text) => self.handle_ime_commit(text),
      InputEvent::GamepadConnected {
        id,
        name,
        uuid,
        force_feedback,
      } => self.handle_gamepad_connected(id, name, uuid, force_feedback),
      InputEvent::GamepadDisconnected(id) => self.handle_gamepad_disconnected(id),
      InputEvent::GamepadButton {
        id,
        button,
        pressed,
      } => self.handle_gamepad_button(id, button, pressed),
      InputEvent::GamepadTrigger { id, button, value } => {
        self.handle_gamepad_trigger(id, button, value)
      }
      InputEvent::GamepadAxis { id, axis, value } => self.handle_gamepad_axis(id, axis, value),
      InputEvent::PadButton { button, pressed } => self.virtual_pad_button(0, button, pressed),
      InputEvent::PadStick { stick, x, y } => self.virtual_pad_stick(0, stick, x, y),
      InputEvent::VirtualPadButton {
        pad,
        button,
        pressed,
      } => self.virtual_pad_button(pad, button, pressed),
      InputEvent::VirtualPadStick { pad, stick, x, y } => self.virtual_pad_stick(pad, stick, x, y),
      InputEvent::VirtualPadTrigger {
        pad,
        trigger,
        value,
      } => self.virtual_pad_trigger(pad, trigger, value),
      InputEvent::VirtualPadConnected(pad) => {
        self.connect_virtual_pad(pad);
      }
      InputEvent::VirtualPadDisconnected(pad) => self.virtual_pad_disconnected(pad),
    }
  }

  /// The player's last-used device (keyboard, mouse or gamepad); for a
  /// gamepad, `primary_pad()` names which
  pub fn last_device(&self) -> InputDevice {
    self.last_device
  }

  /// The named actions and their bindings
  pub fn actions(&self) -> &Actions {
    &self.actions
  }

  /// Bind, rebind and reset actions
  pub fn actions_mut(&mut self) -> &mut Actions {
    &mut self.actions
  }

  /// Whether any binding of the action was just pressed (a one-shot), on
  /// player 0's devices (`player` reads the others). Every action read is
  /// false or zero while the action's group is off, and for a name never
  /// bound, which warns once naming the closest bound action.
  pub fn action_pressed(&self, name: &str) -> bool {
    self.action_pressed_in(name, Group::Player(0))
  }

  /// Whether any binding of the action is held on player 0's devices
  pub fn action_held(&self, name: &str) -> bool {
    self.action_held_in(name, Group::Player(0))
  }

  /// Whether any binding of the action was just released (a one-shot), on
  /// player 0's devices
  pub fn action_released(&self, name: &str) -> bool {
    self.action_released_in(name, Group::Player(0))
  }

  /// The UI's reads of its actions: on every device, whichever player has it
  pub(crate) fn ui_action_pressed(&self, name: &str) -> bool {
    self.action_pressed_in(name, Group::Every)
  }

  pub(crate) fn ui_action_held(&self, name: &str) -> bool {
    self.action_held_in(name, Group::Every)
  }

  /// The right stick as the UI reads it: every pad's last used
  pub(crate) fn ui_right_stick(&self) -> (f32, f32) {
    self.stick_in(Group::Every, Stick::Right, false)
  }

  pub(super) fn action_pressed_in(&self, name: &str, group: Group) -> bool {
    self
      .entry(name)
      .is_some_and(|index| self.action_pressed_at(index, group, self.oneshots()))
  }

  pub(super) fn action_held_in(&self, name: &str, group: Group) -> bool {
    self
      .entry(name)
      .is_some_and(|index| self.action_held_at(index, group))
  }

  pub(super) fn action_released_in(&self, name: &str, group: Group) -> bool {
    self
      .entry(name)
      .is_some_and(|index| self.action_released_at(index, group))
  }

  /// A binding's press on the group's devices in the one-shot view `view`:
  /// the keyboard and mouse are player 0's (and every device's)
  fn binding_pressed_in(&self, binding: &Binding, group: Group, view: OneShots) -> bool {
    match *binding {
      Binding::Key(key) => group.has_keyboard() && self.key_pressed_in(view, key),
      Binding::Mouse(button) => group.has_keyboard() && self.mouse_pressed_in(view, button),
      Binding::Pad(button) => self.pad_button_pressed_view(view, group, button),
      Binding::Stick(dir) => self.stick_direction_pressed_view(view, group, dir),
      Binding::Axis { axis, sign } => self.axis_digital(axis, sign, |half| match half {
        AxisHalf::Stick(dir) => self.stick_direction_pressed_view(view, group, dir),
        AxisHalf::Trigger(trigger) => self.trigger_pull_pressed_view(view, group, trigger),
      }),
    }
  }

  fn binding_held_in(&self, binding: &Binding, group: Group) -> bool {
    match *binding {
      Binding::Key(key) => group.has_keyboard() && self.key_down(key),
      Binding::Mouse(button) => group.has_keyboard() && self.mouse_down(button),
      Binding::Pad(button) => self.pad_button_down_in(group, button),
      Binding::Stick(dir) => self.stick_direction_down_in(group, dir),
      Binding::Axis { axis, sign } => self.axis_digital(axis, sign, |half| match half {
        AxisHalf::Stick(dir) => self.stick_direction_down_in(group, dir),
        AxisHalf::Trigger(trigger) => self.trigger_pull_down_in(group, trigger),
      }),
    }
  }

  fn binding_released_in(&self, binding: &Binding, group: Group) -> bool {
    match *binding {
      Binding::Key(key) => group.has_keyboard() && self.key_released(key),
      Binding::Mouse(button) => group.has_keyboard() && self.mouse_released(button),
      Binding::Pad(button) => self.pad_button_released_in(group, button),
      Binding::Stick(dir) => self.stick_direction_released_in(group, dir),
      Binding::Axis { axis, sign } => self.axis_digital(axis, sign, |half| match half {
        AxisHalf::Stick(dir) => self.stick_direction_released_in(group, dir),
        AxisHalf::Trigger(trigger) => self.trigger_pull_released_in(group, trigger),
      }),
    }
  }

  /// Whether a binding's key, button or stick direction is physically
  /// down on any device, consumed or not (the UI's capture holds a binding
  /// until no player holds it)
  pub(crate) fn binding_down_raw(&self, binding: &Binding) -> bool {
    match *binding {
      Binding::Key(key) => self.keys_down.contains(&key),
      Binding::Mouse(button) => self.mouse_buttons_down.contains(&button),
      Binding::Pad(button) => self.pads.every.buttons.down.contains(&button),
      Binding::Stick(dir) => self.pads.every.dirs.down.contains(&dir),
      Binding::Axis { axis, sign } => self.axis_digital(axis, sign, |half| match half {
        AxisHalf::Stick(dir) => self.pads.every.dirs.down.contains(&dir),
        AxisHalf::Trigger(trigger) => self.pads.every.pulls.down.contains(&trigger),
      }),
    }
  }

  /// An axis binding read as a button: a stick axis as its halves' stick
  /// directions (a whole axis either), a trigger as its pull (its negative
  /// half never)
  fn axis_digital(&self, axis: PadAxis, sign: AxisSign, read: impl Fn(AxisHalf) -> bool) -> bool {
    if let Some((stick, positive, negative)) = axis.stick_halves() {
      let half = |direction| read(AxisHalf::Stick(StickDirection { stick, direction }));
      return match sign {
        AxisSign::Full => half(positive) || half(negative),
        AxisSign::Positive => half(positive),
        AxisSign::Negative => half(negative),
      };
    }
    match (axis.trigger(), sign) {
      (Some(trigger), AxisSign::Full | AxisSign::Positive) => read(AxisHalf::Trigger(trigger)),
      _ => false,
    }
  }
}

/// What an axis binding's digital read reads
#[derive(Debug, Clone, Copy)]
enum AxisHalf {
  Stick(StickDirection),
  Trigger(PadTrigger),
}

/// This frame's input as the UI pass sees it: every set filtered through the
/// same blocks, suppression and consumption the read methods apply.
#[derive(Debug, Clone, Default)]
pub(crate) struct InputView {
  pub(crate) mouse: (f32, f32),
  pub(crate) scroll: (f32, f32),
  /// A wheel's lines alone, and a trackpad's logical pixels
  pub(crate) wheel: (f32, f32),
  pub(crate) pixels: (f32, f32),
  pub(crate) keys_down: HashSet<KeyCode>,
  pub(crate) keys_pressed: HashSet<KeyCode>,
  pub(crate) keys_released: HashSet<KeyCode>,
  pub(crate) keys_repeated: HashSet<KeyCode>,
  pub(crate) mouse_down: HashSet<MouseButton>,
  pub(crate) mouse_pressed: HashSet<MouseButton>,
  pub(crate) mouse_released: HashSet<MouseButton>,
  pub(crate) text: String,
  pub(crate) ime_preedit: String,
  pub(crate) ime_preedit_cursor: Option<(usize, usize)>,
  pub(crate) ime_composing: bool,
  pub(crate) ime_enabled: bool,
  pub(crate) gamepad_pressed: HashSet<GamepadButton>,
  pub(crate) left_stick: (f32, f32),
}

impl Input {
  /// What the UI pass reads; nothing here is consumed by taking it.
  pub(crate) fn ui_view(&self) -> InputView {
    fn keep<T: Copy + Eq + std::hash::Hash>(
      set: &HashSet<T>,
      read: impl Fn(T) -> bool,
    ) -> HashSet<T> {
      set.iter().copied().filter(|item| read(*item)).collect()
    }
    InputView {
      mouse: self.mouse_position(),
      scroll: self.scroll_delta(),
      wheel: self.scroll_wheel_lines(),
      pixels: self.scroll_pixels(),
      keys_down: keep(&self.keys_down, |key| self.key_down(key)),
      keys_pressed: keep(&self.keys_pressed, |key| self.key_pressed(key)),
      keys_released: keep(&self.keys_released, |key| self.key_released(key)),
      keys_repeated: keep(&self.keys_repeated, |key| self.key_repeat(key)),
      mouse_down: keep(&self.mouse_buttons_down, |button| self.mouse_down(button)),
      mouse_pressed: keep(&self.mouse_buttons_pressed, |button| {
        self.mouse_pressed(button)
      }),
      mouse_released: keep(&self.mouse_buttons_released, |button| {
        self.mouse_released(button)
      }),
      text: self.peek_text_input().to_string(),
      ime_preedit: self.ime_preedit().to_string(),
      ime_preedit_cursor: self.ime_preedit_cursor(),
      ime_composing: self.ime_composing(),
      ime_enabled: self.ime_enabled(),
      gamepad_pressed: keep(&self.pads.every.buttons.pressed, |button| {
        self.pad_button_pressed_in(Group::Every, button)
      }),
      left_stick: self.stick_in(Group::Every, Stick::Left, false),
    }
  }

  /// The frame's typed text, as `text_input` would return it, without
  /// consuming it.
  fn peek_text_input(&self) -> &str {
    if self.oneshots() == OneShots::Suppressed
      || self.keys_blocked()
      || self.text_input_consumed.load(Ordering::Relaxed)
    {
      return "";
    }
    &self.text_input
  }
}

/// Register this module's messages in `world`, for the engine's one list
/// (`engine::register_engine_messages`), which fixes their order.
pub(crate) fn register_messages(world: &mut crate::core::ecs::World) {
  use crate::core::messages::register_message;
  register_message::<PlayerJoined>(world);
  register_message::<PlayerPadLost>(world);
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn begin_frame_clears_one_frame_events() {
    let mut input = Input::new();
    input.handle_keyboard(KeyCode::KeyW, ElementState::Pressed);
    input.handle_keyboard(KeyCode::KeyA, ElementState::Released);
    input.handle_mouse_button(MouseButton::Left, ElementState::Pressed);
    input.handle_mouse_move(100.0, 200.0);
    input.handle_scroll(MouseScrollDelta::LineDelta(1.0, 2.0));

    assert!(input.key_pressed(KeyCode::KeyW));
    assert!(input.key_released(KeyCode::KeyA));
    assert!(input.mouse_pressed(MouseButton::Left));
    assert_eq!(input.mouse_delta(), (100.0, 200.0));
    assert_eq!(input.scroll_delta(), (1.0, 2.0));

    input.begin_frame();

    // One-frame events cleared
    assert!(!input.key_pressed(KeyCode::KeyW));
    assert!(!input.key_released(KeyCode::KeyA));
    assert!(!input.mouse_pressed(MouseButton::Left));
    assert_eq!(input.mouse_delta(), (0.0, 0.0));
    assert_eq!(input.scroll_delta(), (0.0, 0.0));

    // Held states persist
    assert!(input.key_down(KeyCode::KeyW));
    assert!(!input.key_down(KeyCode::KeyA));
    assert!(input.mouse_down(MouseButton::Left));
  }

  // ── Frame-scoped queue, fixed view and consumption ──────────────────────

  #[test]
  fn queued_events_become_visible_at_begin_frame() {
    let mut input = Input::new();
    input.queue(InputEvent::Key {
      key: KeyCode::Space,
      pressed: true,
    });
    assert!(
      !input.key_pressed(KeyCode::Space),
      "not until the frame begins"
    );
    input.begin_frame();
    assert!(input.key_pressed(KeyCode::Space));
    assert!(input.key_down(KeyCode::Space));
    input.begin_frame();
    assert!(
      !input.key_pressed(KeyCode::Space),
      "one-shots last one frame"
    );
    assert!(input.key_down(KeyCode::Space), "held state persists");
  }

  #[test]
  fn just_pressed_is_visible_in_the_first_fixed_step_only() {
    let mut input = Input::new();
    input.queue(InputEvent::Key {
      key: KeyCode::KeyA,
      pressed: true,
    });
    input.begin_frame();
    input.set_fixed_step(0);
    assert!(input.key_pressed(KeyCode::KeyA));
    input.set_fixed_step(1);
    assert!(!input.key_pressed(KeyCode::KeyA));
    assert!(input.key_down(KeyCode::KeyA));
    input.end_fixed_steps(true);
    input.begin_frame();
    assert!(!input.key_pressed(KeyCode::KeyA));
    input.set_fixed_step(0);
    assert!(
      !input.key_pressed(KeyCode::KeyA),
      "the fixed view was cleared once a step ran"
    );
  }

  #[test]
  fn a_press_in_a_frame_without_a_fixed_step_reaches_the_next_fixed_step() {
    let mut input = Input::new();
    input.queue(InputEvent::Key {
      key: KeyCode::Space,
      pressed: true,
    });
    input.begin_frame();
    assert!(input.key_pressed(KeyCode::Space), "frame view, frame 1");
    input.end_fixed_steps(false); // no fixed step ran this frame
    input.begin_frame();
    assert!(
      !input.key_pressed(KeyCode::Space),
      "the frame view lasts one frame"
    );
    input.set_fixed_step(0);
    assert!(
      input.key_pressed(KeyCode::Space),
      "the first fixed step after the press still sees it"
    );
    input.end_fixed_steps(true);
    input.begin_frame();
    input.set_fixed_step(0);
    assert!(!input.key_pressed(KeyCode::Space));
  }

  #[test]
  fn consumed_input_is_hidden_for_the_rest_of_the_frame() {
    let mut input = Input::new();
    input.queue(InputEvent::Key {
      key: KeyCode::Escape,
      pressed: true,
    });
    input.queue(InputEvent::MouseButton {
      button: MouseButton::Left,
      pressed: true,
    });
    input.begin_frame();
    assert!(input.key_pressed(KeyCode::Escape));
    input.consume_key(KeyCode::Escape);
    assert!(!input.key_pressed(KeyCode::Escape));
    assert!(
      !input.key_down(KeyCode::Escape),
      "consumed means not pressed at all this frame"
    );
    input.set_fixed_step(0);
    assert!(
      !input.key_pressed(KeyCode::Escape),
      "the fixed view is hidden too"
    );
    input.end_fixed_steps(true);
    input.consume_mouse(MouseButton::Left);
    assert!(!input.mouse_pressed(MouseButton::Left));
    input.begin_frame();
    assert!(
      input.key_down(KeyCode::Escape),
      "the key is still physically held next frame"
    );
  }

  #[test]
  fn text_and_release_events_round_trip() {
    let mut input = Input::new();
    input.queue(InputEvent::Text("hi".into()));
    input.queue(InputEvent::Key {
      key: KeyCode::KeyH,
      pressed: true,
    });
    input.queue(InputEvent::Key {
      key: KeyCode::KeyH,
      pressed: false,
    });
    input.begin_frame();
    assert_eq!(input.text_input(), "hi");
    assert!(input.key_pressed(KeyCode::KeyH));
    assert!(input.key_released(KeyCode::KeyH));
    assert!(!input.key_down(KeyCode::KeyH));
  }

  pub(super) fn frame(input: &mut Input, events: Vec<InputEvent>) {
    for event in events {
      input.queue(event);
    }
    input.begin_frame();
  }

  #[test]
  fn the_last_device_follows_the_newest_input() {
    let mut input = Input::new();
    assert_eq!(input.last_device(), InputDevice::Mouse);
    frame(
      &mut input,
      vec![InputEvent::Key {
        key: KeyCode::KeyA,
        pressed: true,
      }],
    );
    assert_eq!(input.last_device(), InputDevice::Keyboard);
    frame(
      &mut input,
      vec![InputEvent::PadButton {
        button: GamepadButton::South,
        pressed: true,
      }],
    );
    assert_eq!(input.last_device(), InputDevice::Gamepad);
    // A one-unit nudge is jitter, not the mouse
    frame(&mut input, vec![InputEvent::MouseMove { x: 1.0, y: 0.0 }]);
    assert_eq!(input.last_device(), InputDevice::Gamepad);
    frame(&mut input, vec![InputEvent::MouseMove { x: 40.0, y: 30.0 }]);
    assert_eq!(input.last_device(), InputDevice::Mouse);
    frame(
      &mut input,
      vec![InputEvent::PadStick {
        stick: Stick::Left,
        x: 0.9,
        y: 0.0,
      }],
    );
    assert_eq!(input.last_device(), InputDevice::Gamepad);
    frame(
      &mut input,
      vec![InputEvent::Scroll(MouseScrollDelta::LineDelta(0.0, 1.0))],
    );
    assert_eq!(input.last_device(), InputDevice::Mouse);
  }

  #[test]
  fn actions_read_through_their_bindings() {
    let mut input = Input::new();
    input.actions_mut().bind(
      "jump",
      [
        Binding::Key(KeyCode::Space),
        Binding::Pad(GamepadButton::South),
      ],
    );
    frame(
      &mut input,
      vec![InputEvent::PadButton {
        button: GamepadButton::South,
        pressed: true,
      }],
    );
    assert!(input.action_pressed("jump"));
    assert!(input.action_held("jump"));
    input.set_fixed_step(0);
    assert!(input.action_pressed("jump"), "the first fixed step sees it");
    input.set_fixed_step(1);
    assert!(!input.action_pressed("jump"));
    assert!(input.action_held("jump"), "held is not a one-shot");
    input.end_fixed_steps(true);
    frame(
      &mut input,
      vec![InputEvent::PadButton {
        button: GamepadButton::South,
        pressed: false,
      }],
    );
    assert!(input.action_released("jump"));
    assert!(!input.action_pressed("nothing bound"));
  }

  #[test]
  fn the_ui_actions_are_bound_from_the_start() {
    let mut input = Input::new();
    frame(
      &mut input,
      vec![InputEvent::Key {
        key: KeyCode::Enter,
        pressed: true,
      }],
    );
    assert!(input.action_pressed("ui.confirm"));
    frame(
      &mut input,
      vec![InputEvent::PadButton {
        button: GamepadButton::East,
        pressed: true,
      }],
    );
    assert!(input.action_pressed("ui.back"));
  }

  #[test]
  fn consuming_a_binding_hides_it() {
    let mut input = Input::new();
    frame(
      &mut input,
      vec![InputEvent::Key {
        key: KeyCode::ArrowDown,
        pressed: true,
      }],
    );
    input.consume_binding(&Binding::Key(KeyCode::ArrowDown));
    assert!(!input.action_pressed("ui.down"));
    assert!(!input.key_pressed(KeyCode::ArrowDown));
  }
}
