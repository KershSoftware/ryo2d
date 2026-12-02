//! Named, rebindable actions: a game binds "jump" to keys, mouse buttons,
//! pad buttons, stick directions and pad axes, and reads
//! `input.action_pressed("jump")`. A 2D action (`bind_vector`) and a 1D one
//! (`bind_axis`) keep each direction or side as an action of its own
//! (`move/up`, `throttle/positive`), which rebinds and saves as any other.
//! The UI's own actions (`ui.*`) are bound here too.

use std::collections::BTreeMap;

use winit::event::MouseButton;
use winit::keyboard::KeyCode;

use super::action_state::{ActionState, closest};
use super::{GamepadButton, PadTrigger, Stick};

macro_rules! key_table {
  ($($key:ident),* $(,)?) => {
    &[$((stringify!($key), KeyCode::$key)),*]
  };
}

/// The keys that bindings and `RYO_INPUT` can name, by winit `KeyCode` name
pub(crate) const KEY_NAMES: &[(&str, KeyCode)] = key_table![
  Backquote,
  Backslash,
  BracketLeft,
  BracketRight,
  Comma,
  Digit0,
  Digit1,
  Digit2,
  Digit3,
  Digit4,
  Digit5,
  Digit6,
  Digit7,
  Digit8,
  Digit9,
  Equal,
  IntlBackslash,
  IntlRo,
  IntlYen,
  KeyA,
  KeyB,
  KeyC,
  KeyD,
  KeyE,
  KeyF,
  KeyG,
  KeyH,
  KeyI,
  KeyJ,
  KeyK,
  KeyL,
  KeyM,
  KeyN,
  KeyO,
  KeyP,
  KeyQ,
  KeyR,
  KeyS,
  KeyT,
  KeyU,
  KeyV,
  KeyW,
  KeyX,
  KeyY,
  KeyZ,
  Minus,
  Period,
  Quote,
  Semicolon,
  Slash,
  AltLeft,
  AltRight,
  Backspace,
  CapsLock,
  ContextMenu,
  ControlLeft,
  ControlRight,
  Enter,
  SuperLeft,
  SuperRight,
  ShiftLeft,
  ShiftRight,
  Space,
  Tab,
  Convert,
  KanaMode,
  Lang1,
  Lang2,
  Lang3,
  Lang4,
  Lang5,
  NonConvert,
  Delete,
  End,
  Help,
  Home,
  Insert,
  PageDown,
  PageUp,
  ArrowDown,
  ArrowLeft,
  ArrowRight,
  ArrowUp,
  NumLock,
  Numpad0,
  Numpad1,
  Numpad2,
  Numpad3,
  Numpad4,
  Numpad5,
  Numpad6,
  Numpad7,
  Numpad8,
  Numpad9,
  NumpadAdd,
  NumpadBackspace,
  NumpadClear,
  NumpadClearEntry,
  NumpadComma,
  NumpadDecimal,
  NumpadDivide,
  NumpadEnter,
  NumpadEqual,
  NumpadHash,
  NumpadMemoryAdd,
  NumpadMemoryClear,
  NumpadMemoryRecall,
  NumpadMemoryStore,
  NumpadMemorySubtract,
  NumpadMultiply,
  NumpadParenLeft,
  NumpadParenRight,
  NumpadStar,
  NumpadSubtract,
  Escape,
  Fn,
  FnLock,
  PrintScreen,
  ScrollLock,
  Pause,
  BrowserBack,
  BrowserFavorites,
  BrowserForward,
  BrowserHome,
  BrowserRefresh,
  BrowserSearch,
  BrowserStop,
  Eject,
  LaunchApp1,
  LaunchApp2,
  LaunchMail,
  MediaPlayPause,
  MediaSelect,
  MediaStop,
  MediaTrackNext,
  MediaTrackPrevious,
  Power,
  Sleep,
  AudioVolumeDown,
  AudioVolumeMute,
  AudioVolumeUp,
  WakeUp,
  Meta,
  Hyper,
  Turbo,
  Abort,
  Resume,
  Suspend,
  Again,
  Copy,
  Cut,
  Find,
  Open,
  Paste,
  Props,
  Select,
  Undo,
  Hiragana,
  Katakana,
  F1,
  F2,
  F3,
  F4,
  F5,
  F6,
  F7,
  F8,
  F9,
  F10,
  F11,
  F12,
  F13,
  F14,
  F15,
  F16,
  F17,
  F18,
  F19,
  F20,
  F21,
  F22,
  F23,
  F24,
  F25,
  F26,
  F27,
  F28,
  F29,
  F30,
  F31,
  F32,
  F33,
  F34,
  F35,
];

/// Gamepad buttons by `GamepadButton` variant name
pub(crate) const PAD_NAMES: &[(&str, GamepadButton)] = &[
  ("South", GamepadButton::South),
  ("East", GamepadButton::East),
  ("West", GamepadButton::West),
  ("North", GamepadButton::North),
  ("LeftBumper", GamepadButton::LeftBumper),
  ("RightBumper", GamepadButton::RightBumper),
  ("LeftTrigger", GamepadButton::LeftTrigger),
  ("RightTrigger", GamepadButton::RightTrigger),
  ("LeftStick", GamepadButton::LeftStick),
  ("RightStick", GamepadButton::RightStick),
  ("Select", GamepadButton::Select),
  ("Start", GamepadButton::Start),
  ("Guide", GamepadButton::Guide),
  ("DPadUp", GamepadButton::DPadUp),
  ("DPadDown", GamepadButton::DPadDown),
  ("DPadLeft", GamepadButton::DPadLeft),
  ("DPadRight", GamepadButton::DPadRight),
];

/// The key named `name` (a winit `KeyCode` name, any case)
pub(crate) fn key_from_name(name: &str) -> Option<KeyCode> {
  KEY_NAMES
    .iter()
    .find(|(known, _)| known.eq_ignore_ascii_case(name))
    .map(|&(_, key)| key)
}

/// The name of `key` in [`KEY_NAMES`], if it has one
pub(crate) fn key_name(key: KeyCode) -> Option<&'static str> {
  KEY_NAMES
    .iter()
    .find(|&&(_, known)| known == key)
    .map(|&(name, _)| name)
}

/// The pad button named `name` (a `GamepadButton` variant name, any case)
pub(crate) fn pad_button_from_name(name: &str) -> Option<GamepadButton> {
  PAD_NAMES
    .iter()
    .find(|(known, _)| known.eq_ignore_ascii_case(name))
    .map(|&(_, button)| button)
}

fn pad_button_name(button: GamepadButton) -> Option<&'static str> {
  PAD_NAMES
    .iter()
    .find(|&&(_, known)| known == button)
    .map(|&(name, _)| name)
}

const MOUSE_NAMES: &[(&str, MouseButton)] = &[
  ("Left", MouseButton::Left),
  ("Right", MouseButton::Right),
  ("Middle", MouseButton::Middle),
  ("Back", MouseButton::Back),
  ("Forward", MouseButton::Forward),
];

const STICK_NAMES: &[(&str, Stick)] = &[("Left", Stick::Left), ("Right", Stick::Right)];

const DIRECTION_NAMES: &[(&str, Direction)] = &[
  ("Up", Direction::Up),
  ("Down", Direction::Down),
  ("Left", Direction::Left),
  ("Right", Direction::Right),
];

/// A direction on the screen or a stick
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Direction {
  Up,
  Down,
  Left,
  Right,
}

/// One stick pushed one way, read as a button past half deflection
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct StickDirection {
  pub stick: Stick,
  pub direction: Direction,
}

/// A pad's analogue axis: a stick's x (+ right) or y (+ up), or a trigger
/// (0 to 1)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PadAxis {
  LeftX,
  LeftY,
  RightX,
  RightY,
  LeftTrigger,
  RightTrigger,
}

impl PadAxis {
  /// The stick, and the directions of its positive and negative halves; none
  /// for a trigger
  pub(crate) fn stick_halves(self) -> Option<(Stick, Direction, Direction)> {
    match self {
      PadAxis::LeftX => Some((Stick::Left, Direction::Right, Direction::Left)),
      PadAxis::LeftY => Some((Stick::Left, Direction::Up, Direction::Down)),
      PadAxis::RightX => Some((Stick::Right, Direction::Right, Direction::Left)),
      PadAxis::RightY => Some((Stick::Right, Direction::Up, Direction::Down)),
      PadAxis::LeftTrigger | PadAxis::RightTrigger => None,
    }
  }

  /// The trigger it is; none for a stick axis
  pub(crate) fn trigger(self) -> Option<PadTrigger> {
    match self {
      PadAxis::LeftTrigger => Some(PadTrigger::Left),
      PadAxis::RightTrigger => Some(PadTrigger::Right),
      _ => None,
    }
  }
}

/// Which part of an axis a binding reads
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AxisSign {
  /// The whole axis, -1 to 1 (a trigger 0 to 1)
  Full,
  /// Its positive half, 0 to 1
  Positive,
  /// Its negative half, read as 0 to 1
  Negative,
}

/// What can trigger an action
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Binding {
  Key(KeyCode),
  Mouse(MouseButton),
  Pad(GamepadButton),
  Stick(StickDirection),
  /// A pad axis, read as a value by `action_value` and `action_vector`, and
  /// as a button by the digital reads (down past 0.5 after the deadzone, up
  /// below 0.4; a whole stick axis is down either way)
  Axis {
    axis: PadAxis,
    sign: AxisSign,
  },
}

impl Binding {
  /// A whole pad axis
  pub fn axis(axis: PadAxis) -> Binding {
    Binding::Axis {
      axis,
      sign: AxisSign::Full,
    }
  }
}

const AXIS_NAMES: &[(&str, PadAxis)] = &[
  ("LeftX", PadAxis::LeftX),
  ("LeftY", PadAxis::LeftY),
  ("RightX", PadAxis::RightX),
  ("RightY", PadAxis::RightY),
  ("LeftTrigger", PadAxis::LeftTrigger),
  ("RightTrigger", PadAxis::RightTrigger),
];

impl Binding {
  /// Read a binding from its config text: "Key:Space", "Mouse:Left",
  /// "Pad:South", "Stick:LeftUp", "Axis:LeftX" (a whole axis), "Axis:LeftX+"
  /// and "Axis:LeftX-" (its halves)
  pub fn parse(text: &str) -> Option<Binding> {
    let (kind, name) = text.split_once(':')?;
    match kind {
      "Key" => key_from_name(name).map(Binding::Key),
      "Mouse" => {
        if let Some(&(_, button)) = MOUSE_NAMES.iter().find(|(known, _)| *known == name) {
          return Some(Binding::Mouse(button));
        }
        let index = name.strip_prefix("Other")?.parse().ok()?;
        Some(Binding::Mouse(MouseButton::Other(index)))
      }
      "Pad" => pad_button_from_name(name).map(Binding::Pad),
      "Stick" => STICK_NAMES.iter().find_map(|&(stick_name, stick)| {
        let direction = name.strip_prefix(stick_name)?;
        let &(_, direction) = DIRECTION_NAMES
          .iter()
          .find(|(known, _)| *known == direction)?;
        Some(Binding::Stick(StickDirection { stick, direction }))
      }),
      "Axis" => {
        let (name, sign) = if let Some(name) = name.strip_suffix('+') {
          (name, AxisSign::Positive)
        } else if let Some(name) = name.strip_suffix('-') {
          (name, AxisSign::Negative)
        } else {
          (name, AxisSign::Full)
        };
        let &(_, axis) = AXIS_NAMES.iter().find(|(known, _)| *known == name)?;
        Some(Binding::Axis { axis, sign })
      }
      _ => None,
    }
  }

  /// Whether the binding survives being saved and loaded again
  pub fn is_saveable(&self) -> bool {
    Binding::parse(&self.to_config()) == Some(*self)
  }

  /// The binding as config text, the form [`parse`](Self::parse) reads
  pub fn to_config(&self) -> String {
    match self {
      Binding::Key(key) => match key_name(*key) {
        Some(name) => format!("Key:{name}"),
        None => format!("Key:{key:?}"),
      },
      Binding::Mouse(MouseButton::Other(index)) => format!("Mouse:Other{index}"),
      Binding::Mouse(button) => {
        let name = MOUSE_NAMES
          .iter()
          .find(|&&(_, known)| known == *button)
          .map_or("Left", |&(name, _)| name);
        format!("Mouse:{name}")
      }
      Binding::Pad(button) => format!("Pad:{}", pad_button_name(*button).unwrap_or("South")),
      Binding::Stick(StickDirection { stick, direction }) => {
        let stick = STICK_NAMES
          .iter()
          .find(|&&(_, known)| known == *stick)
          .map_or("Left", |&(name, _)| name);
        let direction = DIRECTION_NAMES
          .iter()
          .find(|&&(_, known)| known == *direction)
          .map_or("Up", |&(name, _)| name);
        format!("Stick:{stick}{direction}")
      }
      Binding::Axis { axis, sign } => {
        let axis = AXIS_NAMES
          .iter()
          .find(|&&(_, known)| known == *axis)
          .map_or("LeftX", |&(name, _)| name);
        let sign = match sign {
          AxisSign::Full => "",
          AxisSign::Positive => "+",
          AxisSign::Negative => "-",
        };
        format!("Axis:{axis}{sign}")
      }
    }
  }
}

/// A 2D action's bindings (`Actions::bind_vector`): four lists of digital
/// bindings (or axis halves), one per direction, and a stick. The action
/// reads the stronger of the directions (diagonals normalised) and the
/// stick, clamped to length 1.
///
/// Each direction is an action of its own, `"{name}/up"`, `"/down"`,
/// `"/left"` and `"/right"`, which the player rebinds and saves like any
/// other (`ui.rebind("move/up")`); the stick and the deadzone are the
/// game's. A whole stick axis in a direction is kept as that direction's
/// half (`left: vec![Binding::axis(PadAxis::LeftX)]` reads the stick's left
/// half).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct VectorBinding {
  pub up: Vec<Binding>,
  pub down: Vec<Binding>,
  pub left: Vec<Binding>,
  pub right: Vec<Binding>,
  pub stick: Option<Stick>,
  /// This action's stick deadzone, over the game's; never below the
  /// player's saved one
  pub deadzone: Option<f32>,
}

impl VectorBinding {
  /// No bindings
  pub fn new() -> VectorBinding {
    VectorBinding::default()
  }

  /// One key each way
  pub fn keys(up: KeyCode, down: KeyCode, left: KeyCode, right: KeyCode) -> VectorBinding {
    VectorBinding {
      up: vec![Binding::Key(up)],
      down: vec![Binding::Key(down)],
      left: vec![Binding::Key(left)],
      right: vec![Binding::Key(right)],
      ..VectorBinding::default()
    }
  }

  /// W, S, A and D
  pub fn wasd() -> VectorBinding {
    VectorBinding::keys(KeyCode::KeyW, KeyCode::KeyS, KeyCode::KeyA, KeyCode::KeyD)
  }

  /// The arrow keys
  pub fn arrows() -> VectorBinding {
    VectorBinding::keys(
      KeyCode::ArrowUp,
      KeyCode::ArrowDown,
      KeyCode::ArrowLeft,
      KeyCode::ArrowRight,
    )
  }

  /// The pad's D-pad
  pub fn dpad() -> VectorBinding {
    VectorBinding {
      up: vec![Binding::Pad(GamepadButton::DPadUp)],
      down: vec![Binding::Pad(GamepadButton::DPadDown)],
      left: vec![Binding::Pad(GamepadButton::DPadLeft)],
      right: vec![Binding::Pad(GamepadButton::DPadRight)],
      ..VectorBinding::default()
    }
  }

  /// Read a stick too
  pub fn with_stick(mut self, stick: Stick) -> VectorBinding {
    self.stick = Some(stick);
    self
  }

  /// This action's own stick deadzone (0 to 0.9)
  pub fn with_deadzone(mut self, deadzone: f32) -> VectorBinding {
    self.deadzone = Some(deadzone);
    self
  }

  /// `other`'s directions after these (`wasd().and(VectorBinding::arrows())`),
  /// and its stick and deadzone where these have none
  pub fn and(mut self, other: VectorBinding) -> VectorBinding {
    self.up.extend(other.up);
    self.down.extend(other.down);
    self.left.extend(other.left);
    self.right.extend(other.right);
    self.stick = self.stick.or(other.stick);
    self.deadzone = self.deadzone.or(other.deadzone);
    self
  }
}

/// A 1D action's bindings (`Actions::bind_axis`): what pushes it positive
/// and what pushes it negative. Its value is the strongest positive minus
/// the strongest negative, from -1 to 1: two keys read -1, 0 or 1, a
/// whole axis its own value.
///
/// Each side is an action of its own, `"{name}/positive"` and
/// `"{name}/negative"`, which the player rebinds and saves like any other.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct AxisBinding {
  pub positive: Vec<Binding>,
  pub negative: Vec<Binding>,
  /// This action's deadzone for its axes (a stick's radial, a trigger's
  /// linear), over the game's; never below the player's saved one
  pub deadzone: Option<f32>,
}

impl AxisBinding {
  /// No bindings
  pub fn new() -> AxisBinding {
    AxisBinding::default()
  }

  /// A key for each side
  pub fn keys(negative: KeyCode, positive: KeyCode) -> AxisBinding {
    AxisBinding {
      positive: vec![Binding::Key(positive)],
      negative: vec![Binding::Key(negative)],
      deadzone: None,
    }
  }

  /// A whole pad axis (a stick's -1 to 1, a trigger's 0 to 1)
  pub fn axis(axis: PadAxis) -> AxisBinding {
    AxisBinding {
      positive: vec![Binding::axis(axis)],
      ..AxisBinding::default()
    }
  }

  /// This action's own deadzone (0 to 0.9)
  pub fn with_deadzone(mut self, deadzone: f32) -> AxisBinding {
    self.deadzone = Some(deadzone);
    self
  }

  /// `other`'s sides after these, and its deadzone where these have none
  pub fn and(mut self, other: AxisBinding) -> AxisBinding {
    self.positive.extend(other.positive);
    self.negative.extend(other.negative);
    self.deadzone = self.deadzone.or(other.deadzone);
    self
  }
}

/// The parts' names after a vector action's own
const VECTOR_PARTS: [&str; 4] = ["up", "down", "left", "right"];
/// The half of a stick axis each of a vector's parts reads
const VECTOR_SENSES: [AxisSign; 4] = [
  AxisSign::Positive,
  AxisSign::Negative,
  AxisSign::Negative,
  AxisSign::Positive,
];
/// The parts' names after a 1D action's own
const AXIS_PARTS: [&str; 2] = ["positive", "negative"];

/// What an action is made of: its own bindings, or parts that are actions
/// of their own (by entry index)
#[derive(Debug, Clone, Copy, PartialEq)]
enum Shape {
  Plain,
  Vector {
    /// Up, down, left, right
    parts: [usize; 4],
    stick: Option<Stick>,
    deadzone: Option<f32>,
  },
  Axis {
    /// Positive, negative
    parts: [usize; 2],
    deadzone: Option<f32>,
  },
}

/// An action's bindings as the analogue reads take them
#[derive(Debug, Clone, Copy)]
pub(crate) enum Analogue<'a> {
  Plain(&'a [Binding]),
  Vector {
    up: &'a [Binding],
    down: &'a [Binding],
    left: &'a [Binding],
    right: &'a [Binding],
    stick: Option<Stick>,
    deadzone: Option<f32>,
  },
  Axis {
    positive: &'a [Binding],
    negative: &'a [Binding],
    deadzone: Option<f32>,
  },
}

#[derive(Debug, Clone)]
struct Entry {
  name: String,
  defaults: Vec<Binding>,
  current: Vec<Binding>,
  shape: Shape,
  /// A vector direction's half (up and right positive, down and left
  /// negative): a whole stick axis bound to it reads as that half
  sense: Option<AxisSign>,
  /// Bound by the engine's defaults and never by the game: a rebind's
  /// swap prefers the game's own actions over it
  engine: bool,
  /// What `Input` keeps for it from frame to frame, per player
  state: ActionState,
}

impl Entry {
  /// `binding` as this action keeps it: a whole stick axis bound to a
  /// vector's direction becomes that direction's half, so pushing the
  /// other way neither moves nor presses it
  fn fit(&self, binding: Binding) -> Binding {
    match (binding, self.sense) {
      (
        Binding::Axis {
          axis,
          sign: AxisSign::Full,
        },
        Some(sense),
      ) if axis.stick_halves().is_some() => Binding::Axis { axis, sign: sense },
      _ => binding,
    }
  }

  fn fit_all(&self, bindings: &mut [Binding]) {
    for binding in bindings {
      *binding = self.fit(*binding);
    }
  }
}

/// What a rebind moved ([`Actions::rebind`]), for the player to be told
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Rebound {
  /// The action that lost the new binding and took the one the slot held
  pub swapped_with: Option<String>,
  /// The other actions that lost the new binding, the game's own first
  pub taken_from: Vec<String>,
  /// Actions of the game's left with no binding of the new binding's kind
  /// (no key or mouse button, or no pad input)
  pub left_without: Vec<String>,
  /// The new binding is a key or a mouse button
  keyboard: bool,
}

impl Rebound {
  /// The sentence a rebind row shows, `None` when nothing moved:
  /// "Swapped with launch", "Swapped with launch; also taken from
  /// continue, jump", "Taken from move/right", and after either "; launch
  /// has no key now" ("no button" for a pad's binding; "have" for more
  /// than one)
  pub fn note(&self) -> Option<String> {
    let mut note = match (&self.swapped_with, self.taken_from.is_empty()) {
      (None, true) => return None,
      (Some(taker), true) => format!("Swapped with {taker}"),
      (Some(taker), false) => format!(
        "Swapped with {taker}; also taken from {}",
        self.taken_from.join(", ")
      ),
      (None, false) => format!("Taken from {}", self.taken_from.join(", ")),
    };
    if !self.left_without.is_empty() {
      let verb = if self.left_without.len() == 1 {
        "has"
      } else {
        "have"
      };
      let kind = if self.keyboard { "key" } else { "button" };
      note.push_str(&format!(
        "; {} {verb} no {kind} now",
        self.left_without.join(", ")
      ));
    }
    Some(note)
  }
}

/// Whether a binding is the keyboard's or mouse's (else a pad's)
fn is_keyboard(binding: &Binding) -> bool {
  matches!(binding, Binding::Key(_) | Binding::Mouse(_))
}

/// The game's actions and their bindings. Lives in `Input`; reach it with
/// `ctx.input.actions_mut()`
#[derive(Debug, Clone, Default)]
pub struct Actions {
  entries: Vec<Entry>,
  /// The player's overrides: every action whose bindings differ from its
  /// defaults, including saved ones for actions the game has not bound yet
  saved: BTreeMap<String, Vec<Binding>>,
  dirty: bool,
  /// The groups switched off
  disabled: Vec<String>,
  /// A fixed step is running: a release raised now is for the next step
  in_step: bool,
  /// A release was raised in a fixed step and a later step has yet to see
  /// it: `set_fixed_step` walks the actions only then
  pub(super) late_releases: bool,
  /// Switching the `ui` group off was warned about
  warned_ui_off: bool,
  /// Names `rebind` was given that were never bound, warned once each
  warned_rebind: Vec<String>,
  /// The engine's defaults are being bound (`with_engine_defaults`)
  binding_engine: bool,
  /// Moves with every change to the actions or their bindings (unique
  /// across every `Actions`; 0 for one never changed)
  revision: u64,
}

/// The next `Actions::revision`
static REVISIONS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

impl Actions {
  /// Bind `name` to `bindings` as its defaults, replacing earlier defaults.
  /// Bindings the player changed this session stay, and a saved override (the
  /// player's settings) takes precedence over the new defaults
  pub fn bind(&mut self, name: &str, bindings: impl IntoIterator<Item = Binding>) -> &mut Self {
    self.bind_index(name, bindings.into_iter().collect());
    self
  }

  /// `bind`, returning the action's entry index
  fn bind_index(&mut self, name: &str, defaults: Vec<Binding>) -> usize {
    self.changed();
    self.drop_parts(name);
    let index = match self.entries.iter().position(|entry| entry.name == name) {
      Some(index) => {
        let entry = &mut self.entries[index];
        entry.shape = Shape::Plain;
        entry.engine = self.binding_engine;
        let mut defaults = defaults;
        entry.fit_all(&mut defaults);
        // Bindings changed this session (rebound, set or loaded) stay
        if entry.current == entry.defaults {
          let current = self
            .saved
            .get(name)
            .cloned()
            .unwrap_or_else(|| defaults.clone());
          let mut current = current;
          entry.fit_all(&mut current);
          if current != entry.current {
            entry.current = current;
            self.release_held();
          }
        }
        self.entries[index].defaults = defaults;
        index
      }
      None => {
        let current = self
          .saved
          .get(name)
          .cloned()
          .unwrap_or_else(|| defaults.clone());
        self.entries.push(Entry {
          name: name.to_string(),
          defaults,
          current,
          shape: Shape::Plain,
          sense: None,
          engine: self.binding_engine,
          state: ActionState::default(),
        });
        self.entries.len() - 1
      }
    };
    self.fit_entry(index);
    self.sync_saved(index);
    index
  }

  /// A vector or 1D action about to be bound plainly: its parts go, so no
  /// `move/*` rows are left over and nothing collides with them. Their
  /// saved overrides stay, for the vector bound again.
  fn drop_parts(&mut self, name: &str) {
    let Some(index) = self.index(name) else {
      return;
    };
    let mut parts = self.part_indices(index);
    parts.sort_unstable_by(|a, b| b.cmp(a));
    for part in parts.into_iter().flatten() {
      if part >= self.entries.len() {
        continue;
      }
      self.entries.remove(part);
      let shift = |at: &mut usize| {
        if *at > part {
          *at -= 1;
        }
      };
      for entry in &mut self.entries {
        match &mut entry.shape {
          Shape::Plain => {}
          Shape::Vector { parts, .. } => parts.iter_mut().for_each(shift),
          Shape::Axis { parts, .. } => parts.iter_mut().for_each(shift),
        }
      }
    }
    if let Some(index) = self.index(name) {
      self.entries[index].shape = Shape::Plain;
    }
  }

  /// Fit entry `index`'s defaults and current bindings to its sense
  fn fit_entry(&mut self, index: usize) {
    let Some(entry) = self.entries.get_mut(index) else {
      return;
    };
    let (mut defaults, mut current) = (
      std::mem::take(&mut entry.defaults),
      std::mem::take(&mut entry.current),
    );
    entry.fit_all(&mut defaults);
    entry.fit_all(&mut current);
    (entry.defaults, entry.current) = (defaults, current);
  }

  /// Bind `name` as a 2D action read by `action_vector`: its directions
  /// become the actions `"{name}/up"`, `"/down"`, `"/left"` and `"/right"`
  /// (bound as [`bind`](Self::bind) binds, so a saved override of one
  /// applies), and the stick and deadzone are kept with `name`. The digital
  /// reads of `name` are any of its directions' and its stick's directions.
  pub fn bind_vector(&mut self, name: &str, binding: VectorBinding) -> &mut Self {
    let VectorBinding {
      up,
      down,
      left,
      right,
      stick,
      deadzone,
    } = binding;
    let mut parts = [0; 4];
    for (((part, sense), bindings), index) in VECTOR_PARTS
      .iter()
      .zip(VECTOR_SENSES)
      .zip([up, down, left, right])
      .zip(&mut parts)
    {
      *index = self.bind_part(name, part, bindings);
      self.entries[*index].sense = Some(sense);
      self.fit_entry(*index);
      self.sync_saved(*index);
    }
    let index = self.composite(name);
    self.entries[index].shape = Shape::Vector {
      parts,
      stick,
      deadzone,
    };
    self
  }

  /// Bind `name` as a 1D action read by `action_value`: its sides become
  /// the actions `"{name}/positive"` and `"{name}/negative"`, and the
  /// deadzone is kept with `name`. The digital reads of `name` are any of
  /// its sides'.
  pub fn bind_axis(&mut self, name: &str, binding: AxisBinding) -> &mut Self {
    let AxisBinding {
      positive,
      negative,
      deadzone,
    } = binding;
    let mut parts = [0; 2];
    for ((part, bindings), index) in AXIS_PARTS.iter().zip([positive, negative]).zip(&mut parts) {
      *index = self.bind_part(name, part, bindings);
    }
    let index = self.composite(name);
    self.entries[index].shape = Shape::Axis { parts, deadzone };
    self
  }

  /// Bind the part `"{name}/{part}"`; its entry's index
  fn bind_part(&mut self, name: &str, part: &str, bindings: Vec<Binding>) -> usize {
    self.bind_index(&format!("{name}/{part}"), bindings)
  }

  /// The entry of a composite action (its own bindings none); its index
  fn composite(&mut self, name: &str) -> usize {
    self.changed();
    match self.entries.iter().position(|entry| entry.name == name) {
      Some(index) => {
        let entry = &mut self.entries[index];
        entry.engine = self.binding_engine;
        entry.defaults.clear();
        if !entry.current.is_empty() {
          entry.current.clear();
          self.release_held();
        }
        self.saved.remove(name);
        index
      }
      None => {
        self.entries.push(Entry {
          name: name.to_string(),
          defaults: Vec::new(),
          current: Vec::new(),
          shape: Shape::Plain,
          sense: None,
          engine: self.binding_engine,
          state: ActionState::default(),
        });
        self.entries.len() - 1
      }
    }
  }

  /// Whether any binding of entry `index`, or of its parts (a vector
  /// action's stick as its four directions), passes `test`
  pub(crate) fn any_binding_at(
    &self,
    index: usize,
    mut test: impl FnMut(&Binding) -> bool,
  ) -> bool {
    let Some(entry) = self.entries.get(index) else {
      return false;
    };
    let part = |index: usize| self.entries.get(index).map_or(&[][..], |e| &e.current);
    if entry.current.iter().any(&mut test) {
      return true;
    }
    match entry.shape {
      Shape::Plain => false,
      Shape::Vector { parts, stick, .. } => {
        parts.iter().any(|&index| part(index).iter().any(&mut test))
          || stick.is_some_and(|stick| {
            [
              Direction::Up,
              Direction::Down,
              Direction::Left,
              Direction::Right,
            ]
            .into_iter()
            .any(|direction| test(&Binding::Stick(StickDirection { stick, direction })))
          })
      }
      Shape::Axis { parts, .. } => parts.iter().any(|&index| part(index).iter().any(&mut test)),
    }
  }

  /// Entry `index`'s bindings as the analogue reads take them
  pub(crate) fn analogue_at(&self, index: usize) -> Option<Analogue<'_>> {
    let entry = self.entries.get(index)?;
    let part = |index: usize| self.entries.get(index).map_or(&[][..], |e| &e.current[..]);
    Some(match entry.shape {
      Shape::Plain => Analogue::Plain(&entry.current),
      Shape::Vector {
        parts: [up, down, left, right],
        stick,
        deadzone,
      } => Analogue::Vector {
        up: part(up),
        down: part(down),
        left: part(left),
        right: part(right),
        stick,
        deadzone,
      },
      Shape::Axis {
        parts: [positive, negative],
        deadzone,
      } => Analogue::Axis {
        positive: part(positive),
        negative: part(negative),
        deadzone,
      },
    })
  }

  /// Keep the overrides in step with entry `index`: its bindings while they
  /// differ from its defaults, nothing once they are the defaults again
  fn sync_saved(&mut self, index: usize) {
    let Some(entry) = self.entries.get(index) else {
      return;
    };
    if entry.current == entry.defaults {
      self.saved.remove(&entry.name);
    } else {
      self.saved.insert(entry.name.clone(), entry.current.clone());
    }
  }

  /// What triggers `name`; empty for an unknown action
  pub fn bindings(&self, name: &str) -> &[Binding] {
    self
      .entries
      .iter()
      .find(|entry| entry.name == name)
      .map_or(&[], |entry| &entry.current)
  }

  /// Replace all of `name`'s current bindings (saved if they differ from the
  /// defaults)
  pub fn set_bindings(&mut self, name: &str, bindings: Vec<Binding>) {
    if let Some(index) = self.entries.iter().position(|entry| entry.name == name)
      && self.entries[index].shape == Shape::Plain
    {
      let mut bindings = bindings;
      self.entries[index].fit_all(&mut bindings);
      self.entries[index].current = bindings;
      self.sync_saved(index);
      self.dirty = true;
      self.release_held();
    }
  }

  /// Bind `binding` in `slot` (appending past the end), and say what moved.
  ///
  /// - A binding the action already has in another slot swaps slots with
  ///   `slot`'s, and nothing is taken from other actions (a reorder).
  /// - Otherwise every other action of the same group that has it loses it
  ///   ([`Rebound::taken_from`]). One of them takes the binding `slot` held
  ///   ([`Rebound::swapped_with`]): the first the game bound itself, else an
  ///   engine default (`move/*`, `jump`, `dash`) the game never bound, but
  ///   only one the old binding would not double up on: none takes it while
  ///   another action of the game's (or another direction of the same
  ///   vector) still has it. An engine default the game never bound is not
  ///   counted, as the engine's `move` shares the game's own keys from the
  ///   start (A on a game's `left` and on `move/left`). Past the end there is
  ///   no old binding, and nothing is swapped.
  /// - An action of the game's left with no binding of the new binding's
  ///   kind (a key or mouse button, or a pad's) is named in
  ///   [`Rebound::left_without`] and warned. [`Rebound::note`] is the
  ///   sentence a rebind row shows.
  ///
  /// A vector or 1D action rebinds by its parts (`rebind("move/up", ..)`):
  /// the action itself has no slots, and rebinding it does nothing. A name
  /// never bound does nothing and warns once, naming the closest bound
  /// action.
  pub fn rebind(&mut self, name: &str, slot: usize, binding: Binding) -> Rebound {
    let Some(index) = self.index(name) else {
      // A rebind row for an action not bound yet would lose the player's key
      if !self.warned_rebind.iter().any(|warned| warned == name) {
        self.warned_rebind.push(name.to_string());
        let names = self.entries.iter().map(|entry| entry.name.as_str());
        match closest(name, names) {
          Some(closest) => log::warn!(
            "rebind: the action {name:?} was never bound, so its new binding is dropped; the closest bound action is {closest:?}"
          ),
          None => {
            log::warn!("rebind: the action {name:?} was never bound, so its new binding is dropped")
          }
        }
      }
      return Rebound::default();
    };
    if self.entries[index].shape != Shape::Plain {
      return Rebound::default();
    }
    let binding = self.entries[index].fit(binding);
    let group = Self::group(name);
    let old = self.entries[index].current.get(slot).copied();
    let mut rebound = Rebound::default();
    let twin = self.entries[index]
      .current
      .iter()
      .enumerate()
      .position(|(at, b)| at != slot && *b == binding);
    if old != Some(binding) && twin.is_none() {
      let in_group =
        |other: usize, entry: &Entry| other != index && Self::group(&entry.name) == group;
      // Every other action of the group holding the binding, the game's
      // own first
      let mut losers: Vec<usize> = (0..self.entries.len())
        .filter(|&other| {
          let entry = &self.entries[other];
          in_group(other, entry) && entry.current.contains(&binding)
        })
        .collect();
      losers.sort_by_key(|&other| (self.entries[other].engine, other));
      // The old binding goes to the first loser it would not double up on
      let taker = old.and_then(|old| {
        losers
          .iter()
          .copied()
          .find(|&candidate| !self.old_held_elsewhere(index, slot, candidate, old))
      });
      for &other in &losers {
        let entry = &mut self.entries[other];
        let at = entry.current.iter().position(|b| *b == binding);
        match (taker == Some(other), old.map(|old| entry.fit(old)), at) {
          (true, Some(old), Some(at)) if !entry.current.contains(&old) => {
            entry.current[at] = old;
          }
          _ => {}
        }
        entry.current.retain(|b| *b != binding);
      }
      rebound.swapped_with = taker.map(|taker| self.entries[taker].name.clone());
      rebound.taken_from = losers
        .iter()
        .filter(|&&other| Some(other) != taker)
        .map(|&other| self.entries[other].name.clone())
        .collect();
      let keyboard = is_keyboard(&binding);
      rebound.left_without = losers
        .iter()
        .map(|&other| &self.entries[other])
        .filter(|entry| !entry.engine && !entry.current.iter().any(|b| is_keyboard(b) == keyboard))
        .map(|entry| entry.name.clone())
        .collect();
      // Only a rebind that took something says what kind it took
      rebound.keyboard = keyboard && !losers.is_empty();
      for left in &rebound.left_without {
        let kind = if keyboard { "key" } else { "button" };
        log::warn!(
          "rebind: {name:?} took {} from {left:?}, which now has no {kind}",
          binding.to_config()
        );
      }
      for other in losers {
        self.sync_saved(other);
      }
    }
    let entry = &mut self.entries[index];
    let fitted_old = old.map(|old| entry.fit(old));
    let current = &mut entry.current;
    match (twin, fitted_old) {
      (Some(twin), Some(old)) => {
        current[twin] = old;
        current[slot] = binding;
      }
      (Some(_), None) => {}
      (None, _) if slot < current.len() => current[slot] = binding,
      (None, _) => current.push(binding),
    }
    self.sync_saved(index);
    self.dirty = true;
    self.release_held();
    rebound
  }

  /// Whether `old`, given to `candidate`, would double up: another action
  /// of the game's in the group still has it, or another direction of the
  /// candidate's vector, or the rebound action in another slot. An engine
  /// default the game never bound is not counted.
  fn old_held_elsewhere(&self, index: usize, slot: usize, candidate: usize, old: Binding) -> bool {
    let group = Self::group(&self.entries[index].name);
    let parent = |name: &str| name.split_once('/').map(|(parent, _)| parent.to_string());
    let candidate_parent = parent(&self.entries[candidate].name);
    self.entries.iter().enumerate().any(|(other, entry)| {
      if other == candidate || Self::group(&entry.name) != group {
        return false;
      }
      let holds = |at_ok: &dyn Fn(usize) -> bool| {
        entry
          .current
          .iter()
          .enumerate()
          .any(|(at, b)| at_ok(at) && (*b == old || *b == entry.fit(old)))
      };
      if other == index {
        return holds(&|at| at != slot);
      }
      let sibling = candidate_parent.is_some() && parent(&entry.name) == candidate_parent;
      (!entry.engine || sibling) && holds(&|_| true)
    })
  }

  /// Put every action back to its defaults and forget the saved overrides
  pub fn reset_defaults(&mut self) {
    for entry in &mut self.entries {
      entry.current = entry.defaults.clone();
    }
    self.saved.clear();
    self.dirty = true;
    self.release_held();
  }

  /// The action names, in the order they were first bound: a vector or 1D
  /// action and each of its parts (`move`, `move/up`, ...). A settings
  /// screen making one rebind row per action skips the composites
  /// ([`is_composite`](Self::is_composite)), which have no bindings of
  /// their own.
  pub fn names(&self) -> impl Iterator<Item = &str> {
    self.entries.iter().map(|entry| entry.name.as_str())
  }

  /// Whether `name` is a vector or 1D action, whose parts hold its
  /// bindings
  pub fn is_composite(&self, name: &str) -> bool {
    self
      .entries
      .iter()
      .any(|entry| entry.name == name && entry.shape != Shape::Plain)
  }

  /// A vector or 1D action's parts, in the order a prompt shows them (up,
  /// left, down, right; negative, positive); none for any other action
  pub fn parts(&self, name: &str) -> impl Iterator<Item = &str> + '_ {
    let order = match self.entries.iter().find(|entry| entry.name == name) {
      Some(Entry {
        shape: Shape::Vector {
          parts: [up, down, left, right],
          ..
        },
        ..
      }) => [Some(*up), Some(*left), Some(*down), Some(*right)],
      Some(Entry {
        shape: Shape::Axis {
          parts: [positive, negative],
          ..
        },
        ..
      }) => [Some(*negative), Some(*positive), None, None],
      _ => [None; 4],
    };
    order
      .into_iter()
      .flatten()
      .filter_map(|index| self.entries.get(index).map(|entry| entry.name.as_str()))
  }

  /// Switch a group's actions on or off ([`group`](Self::group) names an
  /// action's group). Off, its actions read as never pressed, held or
  /// released, and zero, and their buffered presses are forgotten; an
  /// action held as it goes off reads released once, so nothing sticks on.
  /// Back on, a binding still held reads held without a press, even in the
  /// frame its press switched the group on (in the frame view and the
  /// fixed steps, for every player), so a key shared by two schemes
  /// never switches and fires at once. The `ui`
  /// group stays on (the menus need it): switching it off is warned and
  /// ignored. A group with no actions yet can be switched, and actions bound
  /// in it later follow.
  pub fn set_group_enabled(&mut self, group: &str, enabled: bool) {
    if group == "ui" {
      if !enabled && !std::mem::replace(&mut self.warned_ui_off, true) {
        log::warn!(
          "the \"ui\" group stays on: the menus read it; Input::block_all hides input from them instead"
        );
      }
      return;
    }
    if enabled {
      if !self.group_enabled(group) {
        self.disabled.retain(|disabled| disabled != group);
        // A key that switches schemes never also fires the new scheme's
        // action: this frame's press is taken for every player
        for entry in &mut self.entries {
          if Self::group(&entry.name) == group {
            entry.state.take_press();
          }
        }
      }
      return;
    }
    if self.group_enabled(group) {
      self.disabled.push(group.to_string());
      for entry in &mut self.entries {
        if Self::group(&entry.name) == group {
          self.late_releases |= entry.state.release_if_held(self.in_step);
          entry.state.forget_presses();
        }
      }
    }
  }

  /// Whether a group's actions are on (every group is, until switched off)
  pub fn group_enabled(&self, group: &str) -> bool {
    !self.disabled.iter().any(|disabled| disabled == group)
  }

  /// An action's group: its name before the first `.` (`"driving"` for
  /// `driving.throttle`, `"ui"` for `ui.confirm`), else `"game"`. A vector
  /// or 1D action's parts are in their parent's (`move/up` is `"game"`).
  pub fn group(name: &str) -> &str {
    let parent = name.split_once('/').map_or(name, |(parent, _)| parent);
    parent.split_once('.').map_or("game", |(group, _)| group)
  }

  /// The entry of the action `name`
  pub(crate) fn index(&self, name: &str) -> Option<usize> {
    self.entries.iter().position(|entry| entry.name == name)
  }

  /// How many actions there are, parts included
  pub(crate) fn len(&self) -> usize {
    self.entries.len()
  }

  /// Whether entry `index`'s group is on
  pub(crate) fn enabled_at(&self, index: usize) -> bool {
    self.disabled.is_empty()
      || self
        .entries
        .get(index)
        .is_some_and(|entry| self.group_enabled(Self::group(&entry.name)))
  }

  /// Entry `index`'s state from frame to frame
  pub(crate) fn state(&self, index: usize) -> Option<&ActionState> {
    self.entries.get(index).map(|entry| &entry.state)
  }

  pub(crate) fn state_mut(&mut self, index: usize) -> Option<&mut ActionState> {
    self.entries.get_mut(index).map(|entry| &mut entry.state)
  }

  /// The entries of a vector or 1D action's parts
  pub(crate) fn part_indices(&self, index: usize) -> [Option<usize>; 4] {
    match self.entries.get(index).map(|entry| entry.shape) {
      Some(Shape::Vector { parts, .. }) => parts.map(Some),
      Some(Shape::Axis {
        parts: [positive, negative],
        ..
      }) => [Some(positive), Some(negative), None, None],
      _ => [None; 4],
    }
  }

  /// Bindings changed: every action held when the frame began reads
  /// released once while it is no longer held
  fn release_held(&mut self) {
    self.changed();
    for entry in &mut self.entries {
      self.late_releases |= entry.state.release_if_held(self.in_step);
    }
  }

  /// The actions or their bindings changed
  fn changed(&mut self) {
    self.revision = REVISIONS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
  }

  /// A number that moves with every change to the actions or their
  /// bindings, so a reader can tell it has seen them all
  pub(crate) fn revision(&self) -> u64 {
    self.revision
  }

  /// Whether a fixed step runs (`Input` keeps it), for the releases raised
  pub(crate) fn set_in_step(&mut self, in_step: bool) {
    self.in_step = in_step;
  }

  /// The warning for a read of `name`, never bound, naming the closest
  /// bound action
  pub(crate) fn unbound_message(&self, name: &str) -> String {
    let names = self.entries.iter().map(|entry| entry.name.as_str());
    match closest(name, names) {
      Some(closest) => format!(
        "the action {name:?} was never bound, so it reads as nothing; the closest bound action is {closest:?}"
      ),
      None => format!("the action {name:?} was never bound, so it reads as nothing"),
    }
  }

  /// The engine's defaults, which `Input::new` starts with: the UI's
  /// navigation actions and the movement presets' `move` (WASD, the
  /// arrows, the D-pad and the left stick), `jump` (Space, South) and
  /// `dash` (either Shift, West). A game binding one of these names
  /// replaces its defaults (`bind`'s rule: a player's change or saved
  /// override stays)
  pub(crate) fn with_engine_defaults() -> Actions {
    let mut actions = Actions::with_ui_defaults();
    actions.binding_engine = true;
    actions
      .bind_vector(
        "move",
        VectorBinding::wasd()
          .and(VectorBinding::arrows())
          .and(VectorBinding::dpad())
          .with_stick(Stick::Left),
      )
      .bind(
        "jump",
        [
          Binding::Key(KeyCode::Space),
          Binding::Pad(GamepadButton::South),
        ],
      )
      .bind(
        "dash",
        [
          Binding::Key(KeyCode::ShiftLeft),
          Binding::Key(KeyCode::ShiftRight),
          Binding::Pad(GamepadButton::West),
        ],
      );
    actions.binding_engine = false;
    actions
  }

  /// An `Actions` with the UI's navigation actions bound
  pub(crate) fn with_ui_defaults() -> Actions {
    use Direction::{Down, Left, Right, Up};
    let stick = |direction| {
      Binding::Stick(StickDirection {
        stick: Stick::Left,
        direction,
      })
    };
    let key = Binding::Key;
    let pad = Binding::Pad;
    let mut actions = Actions {
      binding_engine: true,
      ..Actions::default()
    };
    actions
      .bind(
        "ui.up",
        [key(KeyCode::ArrowUp), pad(GamepadButton::DPadUp), stick(Up)],
      )
      .bind(
        "ui.down",
        [
          key(KeyCode::ArrowDown),
          pad(GamepadButton::DPadDown),
          stick(Down),
        ],
      )
      .bind(
        "ui.left",
        [
          key(KeyCode::ArrowLeft),
          pad(GamepadButton::DPadLeft),
          stick(Left),
        ],
      )
      .bind(
        "ui.right",
        [
          key(KeyCode::ArrowRight),
          pad(GamepadButton::DPadRight),
          stick(Right),
        ],
      )
      .bind(
        "ui.confirm",
        [
          key(KeyCode::Enter),
          key(KeyCode::NumpadEnter),
          key(KeyCode::Space),
          pad(GamepadButton::South),
        ],
      )
      .bind("ui.back", [key(KeyCode::Escape), pad(GamepadButton::East)])
      .bind("ui.next", [key(KeyCode::Tab)])
      .bind(
        "ui.tab_next",
        [key(KeyCode::KeyE), pad(GamepadButton::RightBumper)],
      )
      .bind(
        "ui.tab_prev",
        [key(KeyCode::KeyQ), pad(GamepadButton::LeftBumper)],
      );
    actions.binding_engine = false;
    actions
  }

  /// Take saved bindings (action name to binding texts) as overrides. Actions
  /// already bound switch to them at once; the rest when the game binds them.
  /// A text that does not parse is skipped, and an override none of whose
  /// texts parse is ignored, so the action keeps its defaults.
  pub(crate) fn load_saved(&mut self, saved: &BTreeMap<String, Vec<String>>) {
    for (name, texts) in saved {
      let mut bindings = Vec::with_capacity(texts.len());
      for text in texts {
        match Binding::parse(text) {
          Some(binding) => bindings.push(binding),
          None => log::warn!("saved binding {text:?} for {name:?} is not a binding; skipped"),
        }
      }
      if bindings.is_empty() && !texts.is_empty() {
        continue;
      }
      // A vector or 1D action has no bindings of its own: its parts do
      if self
        .entries
        .iter()
        .any(|entry| entry.name == *name && entry.shape != Shape::Plain)
      {
        continue;
      }
      self.saved.insert(name.clone(), bindings.clone());
      if let Some(index) = self.entries.iter().position(|entry| entry.name == *name) {
        let mut bindings = bindings;
        self.entries[index].fit_all(&mut bindings);
        self.entries[index].current = bindings;
        self.sync_saved(index);
        self.release_held();
      }
    }
  }

  /// What to save, as binding texts: the overrides of actions not bound yet,
  /// kept as they were loaded, and every bound action whose bindings differ
  /// from its defaults
  pub(crate) fn saved_map(&self) -> BTreeMap<String, Vec<String>> {
    let texts = |bindings: &[Binding]| bindings.iter().map(Binding::to_config).collect();
    let unbound = self
      .saved
      .iter()
      .filter(|(name, _)| !self.entries.iter().any(|entry| entry.name == **name))
      .map(|(name, bindings)| (name.clone(), texts(bindings)));
    let changed = self
      .entries
      .iter()
      .filter(|entry| entry.current != entry.defaults)
      .map(|entry| (entry.name.clone(), texts(&entry.current)));
    unbound.chain(changed).collect()
  }

  /// Whether bindings changed since the last call
  pub(crate) fn take_dirty(&mut self) -> bool {
    std::mem::take(&mut self.dirty)
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  use winit::keyboard::KeyCode;

  #[test]
  fn bindings_print_and_parse_back() {
    for binding in [
      Binding::Key(KeyCode::Space),
      Binding::Mouse(MouseButton::Right),
      Binding::Pad(GamepadButton::DPadUp),
      Binding::Stick(StickDirection {
        stick: Stick::Right,
        direction: Direction::Left,
      }),
    ] {
      assert_eq!(Binding::parse(&binding.to_config()), Some(binding));
    }
    assert_eq!(Binding::Key(KeyCode::Space).to_config(), "Key:Space");
    assert_eq!(
      Binding::parse("Stick:LeftUp"),
      Some(Binding::Stick(StickDirection {
        stick: Stick::Left,
        direction: Direction::Up
      }))
    );
    for bad in [
      "",
      "Key:",
      "Key:Nope",
      "Pad:Nope",
      "Joystick:Up",
      "Stick:Middle",
    ] {
      assert_eq!(Binding::parse(bad), None, "{bad}");
    }
  }

  #[test]
  fn rebinding_to_a_key_another_action_has_swaps_them() {
    let mut actions = Actions::default();
    actions.bind("jump", [Binding::Key(KeyCode::Space)]);
    actions.bind("dash", [Binding::Key(KeyCode::ShiftLeft)]);
    let swapped = actions.rebind("jump", 0, Binding::Key(KeyCode::ShiftLeft));
    assert_eq!(swapped.swapped_with.as_deref(), Some("dash"));
    assert_eq!(
      actions.bindings("jump"),
      &[Binding::Key(KeyCode::ShiftLeft)]
    );
    assert_eq!(actions.bindings("dash"), &[Binding::Key(KeyCode::Space)]);
    assert!(actions.take_dirty());
    assert!(!actions.take_dirty());
  }

  #[test]
  fn a_rebind_swaps_with_the_game_s_own_action_not_an_engine_default() {
    // The game reads its own left and right; the engine's move/* also hold
    // A and D in the game group
    let mut actions = Actions::with_engine_defaults();
    actions.bind("left", [Binding::Key(KeyCode::KeyA)]);
    actions.bind("right", [Binding::Key(KeyCode::KeyD)]);
    let swapped = actions.rebind("left", 0, Binding::Key(KeyCode::KeyD));
    assert_eq!(swapped.swapped_with.as_deref(), Some("right"));
    assert_eq!(actions.bindings("left"), &[Binding::Key(KeyCode::KeyD)]);
    assert_eq!(actions.bindings("right"), &[Binding::Key(KeyCode::KeyA)]);
    // No other action in the group keeps D
    let holders: Vec<&str> = actions
      .names()
      .filter(|name| Actions::group(name) == "game")
      .filter(|name| {
        actions
          .bindings(name)
          .contains(&Binding::Key(KeyCode::KeyD))
      })
      .collect();
    assert_eq!(holders, ["left"]);
  }

  #[test]
  fn a_rebind_takes_the_binding_from_every_action_that_had_it() {
    let mut actions = Actions::with_engine_defaults();
    actions.bind("launch", [Binding::Key(KeyCode::Space)]);
    actions.bind("continue", [Binding::Key(KeyCode::Space)]);
    actions.bind("pause", [Binding::Key(KeyCode::KeyP)]);
    let swapped = actions.rebind("pause", 0, Binding::Key(KeyCode::Space));
    // The first of the game's own actions takes P
    assert_eq!(swapped.swapped_with.as_deref(), Some("launch"));
    assert_eq!(actions.bindings("launch"), &[Binding::Key(KeyCode::KeyP)]);
    assert!(actions.bindings("continue").is_empty());
    assert_eq!(
      actions.bindings("jump"),
      &[Binding::Pad(GamepadButton::South)]
    );
    assert_eq!(actions.bindings("pause"), &[Binding::Key(KeyCode::Space)]);
  }

  #[test]
  fn a_rebind_swaps_with_an_engine_default_when_only_it_collides() {
    // A game on the presets with its own fire: jump is the engine's
    let mut actions = Actions::with_engine_defaults();
    actions.bind("fire", [Binding::Key(KeyCode::KeyF)]);
    let swapped = actions.rebind("fire", 0, Binding::Key(KeyCode::Space));
    assert_eq!(swapped.swapped_with.as_deref(), Some("jump"));
    assert_eq!(
      actions.bindings("jump"),
      &[
        Binding::Key(KeyCode::KeyF),
        Binding::Pad(GamepadButton::South)
      ]
    );
    assert_eq!(actions.bindings("fire"), &[Binding::Key(KeyCode::Space)]);
  }

  #[test]
  fn an_engine_default_the_game_binds_is_the_game_s_own() {
    // K on move/up (bound first, by the engine, only set by the player)
    // and on jump, which the game binds itself
    let mut actions = Actions::with_engine_defaults();
    actions.set_bindings("move/up", vec![Binding::Key(KeyCode::KeyK)]);
    actions.bind("jump", [Binding::Key(KeyCode::KeyK)]);
    actions.bind("roll", [Binding::Key(KeyCode::KeyR)]);
    let swapped = actions.rebind("roll", 0, Binding::Key(KeyCode::KeyK));
    assert_eq!(swapped.swapped_with.as_deref(), Some("jump"));
    assert_eq!(actions.bindings("jump"), &[Binding::Key(KeyCode::KeyR)]);
    assert!(actions.bindings("move/up").is_empty());
  }

  #[test]
  fn a_rebind_never_puts_one_binding_in_two_slots_of_an_action() {
    let mut actions = Actions::default();
    actions.bind(
      "jump",
      [
        Binding::Pad(GamepadButton::South),
        Binding::Key(KeyCode::Space),
      ],
    );
    // Slot 1 takes South, which slot 0 has: the two slots swap
    assert_eq!(
      actions.rebind("jump", 1, Binding::Pad(GamepadButton::South)),
      Rebound::default()
    );
    assert_eq!(
      actions.bindings("jump"),
      &[
        Binding::Key(KeyCode::Space),
        Binding::Pad(GamepadButton::South)
      ]
    );
    // Past the end, a binding the action has adds nothing
    actions.rebind("jump", 5, Binding::Key(KeyCode::Space));
    assert_eq!(
      actions.bindings("jump"),
      &[
        Binding::Key(KeyCode::Space),
        Binding::Pad(GamepadButton::South)
      ]
    );
  }

  #[test]
  fn an_action_a_rebind_leaves_with_no_binding_is_warned() {
    let log = crate::core::testing::capture_log();
    let mut actions = Actions::default();
    actions.bind("launch", [Binding::Key(KeyCode::Space)]);
    actions.bind("continue", [Binding::Key(KeyCode::Space)]);
    actions.bind("pause", [Binding::Key(KeyCode::KeyP)]);
    assert_eq!(
      actions
        .rebind("pause", 0, Binding::Key(KeyCode::Space))
        .swapped_with
        .as_deref(),
      Some("launch")
    );
    // P, the rebound slot's old key, is not lost: launch has it
    assert_eq!(actions.bindings("launch"), &[Binding::Key(KeyCode::KeyP)]);
    assert!(actions.bindings("continue").is_empty());
    assert_eq!(
      log.containing_all(&["\"continue\"", "no key"]),
      1,
      "{:?}",
      log.warnings()
    );
  }

  /// Breakout's actions, beside the engine's defaults
  fn breakout() -> Actions {
    use Binding::{Key, Mouse, Pad};
    let mut actions = Actions::with_engine_defaults();
    actions
      .bind(
        "launch",
        [
          Key(KeyCode::Space),
          Key(KeyCode::Enter),
          Mouse(MouseButton::Left),
          Key(KeyCode::KeyW),
          Key(KeyCode::ArrowUp),
          Pad(GamepadButton::South),
        ],
      )
      .bind(
        "continue",
        [
          Key(KeyCode::Space),
          Key(KeyCode::Enter),
          Mouse(MouseButton::Left),
          Pad(GamepadButton::South),
          Pad(GamepadButton::East),
        ],
      )
      .bind("pause", [Key(KeyCode::Escape), Pad(GamepadButton::Start)])
      .bind("resume", [Pad(GamepadButton::Start)])
      .bind("quit_to_menu", [Key(KeyCode::KeyQ)]);
    actions
  }

  #[test]
  fn a_displaced_key_is_never_doubled_onto_another_action() {
    // launch's W (slot 3) to D: move/right loses D, but taking W would put
    // W on two of move's directions, as move/up keeps it
    let mut actions = breakout();
    let rebound = actions.rebind("launch", 3, Binding::Key(KeyCode::KeyD));
    assert_eq!(rebound.swapped_with, None);
    assert_eq!(rebound.taken_from, ["move/right"]);
    assert_eq!(
      actions.bindings("move/right"),
      &[
        Binding::Key(KeyCode::ArrowRight),
        Binding::Pad(GamepadButton::DPadRight)
      ]
    );
    assert!(
      actions
        .bindings("move/up")
        .contains(&Binding::Key(KeyCode::KeyW))
    );
    assert_eq!(actions.bindings("launch")[3], Binding::Key(KeyCode::KeyD));
    assert_eq!(rebound.note().as_deref(), Some("Taken from move/right"));
  }

  #[test]
  fn a_reorder_inside_an_action_takes_nothing_from_the_others() {
    // launch's slot 0 to Enter, which its slot 1 has: the slots swap, and
    // continue keeps Enter
    let mut actions = breakout();
    let rebound = actions.rebind("launch", 0, Binding::Key(KeyCode::Enter));
    assert_eq!(rebound, Rebound::default());
    assert_eq!(rebound.note(), None);
    assert_eq!(
      actions.bindings("launch")[..2],
      [Binding::Key(KeyCode::Enter), Binding::Key(KeyCode::Space)]
    );
    assert!(
      actions
        .bindings("continue")
        .contains(&Binding::Key(KeyCode::Enter))
    );
    // The binding a slot already has changes nothing
    assert_eq!(
      actions.rebind("launch", 0, Binding::Key(KeyCode::Enter)),
      Rebound::default()
    );
  }

  #[test]
  fn the_row_s_note_names_every_action_that_lost_the_key() {
    let mut actions = breakout();
    let rebound = actions.rebind("pause", 0, Binding::Key(KeyCode::Space));
    assert_eq!(rebound.swapped_with.as_deref(), Some("launch"));
    assert_eq!(
      rebound.note().as_deref(),
      Some("Swapped with launch; also taken from continue, jump")
    );
    // Start is resume's too, so no loser takes it; launch is left with no
    // pad button, which the note says (jump, the engine's, is not named)
    let rebound = actions.rebind("pause", 1, Binding::Pad(GamepadButton::South));
    assert_eq!(rebound.swapped_with, None);
    assert_eq!(
      rebound.note().as_deref(),
      Some("Taken from launch, continue, jump; launch has no button now")
    );
    assert!(
      actions
        .bindings("resume")
        .contains(&Binding::Pad(GamepadButton::Start))
    );
    // Past the end there is no old binding to give: nothing is swapped
    let mut actions = Actions::default();
    actions.bind("jump", [Binding::Key(KeyCode::Space)]);
    actions.bind("fire", [Binding::Key(KeyCode::KeyF)]);
    let rebound = actions.rebind("jump", 3, Binding::Key(KeyCode::KeyF));
    assert_eq!(
      rebound.note().as_deref(),
      Some("Taken from fire; fire has no key now")
    );
  }

  #[test]
  fn groups_keep_ui_and_game_bindings_apart() {
    let mut actions = Actions::with_ui_defaults();
    actions.bind("jump", [Binding::Key(KeyCode::KeyZ)]);
    // Space is ui.confirm's, but the UI and the game are separate groups
    assert_eq!(
      actions.rebind("jump", 0, Binding::Key(KeyCode::Space)),
      Rebound::default()
    );
    assert!(
      actions
        .bindings("ui.confirm")
        .contains(&Binding::Key(KeyCode::Space))
    );
    assert_eq!(Actions::group("ui.confirm"), "ui");
    assert_eq!(Actions::group("jump"), "game");
  }

  #[test]
  fn saved_bindings_override_what_the_game_binds() {
    let mut actions = Actions::default();
    let mut saved = BTreeMap::new();
    saved.insert(
      "jump".to_string(),
      vec!["Key:KeyJ".to_string(), "Nope".to_string()],
    );
    actions.load_saved(&saved);
    actions.bind("jump", [Binding::Key(KeyCode::Space)]);
    assert_eq!(
      actions.bindings("jump"),
      &[Binding::Key(KeyCode::KeyJ)],
      "unparsable entries are skipped"
    );
    assert_eq!(
      actions.saved_map().get("jump"),
      Some(&vec!["Key:KeyJ".to_string()])
    );
    actions.reset_defaults();
    assert_eq!(actions.bindings("jump"), &[Binding::Key(KeyCode::Space)]);
    assert!(actions.saved_map().is_empty(), "defaults are not saved");
  }

  #[test]
  fn rebinding_an_unbound_action_warns_once() {
    let log = crate::core::testing::capture_log();
    let mut actions = Actions::with_ui_defaults();
    actions.bind("fire", [Binding::Key(KeyCode::KeyF)]);
    for _ in 0..2 {
      assert_eq!(
        actions.rebind("fier", 0, Binding::Key(KeyCode::KeyG)),
        Rebound::default()
      );
    }
    let warned: Vec<_> = log
      .records()
      .into_iter()
      .filter(|r| r.message.contains("fier"))
      .collect();
    assert_eq!(warned.len(), 1, "{warned:?}");
    assert!(
      warned[0].message.contains("\"fire\""),
      "{}",
      warned[0].message
    );
    assert_eq!(actions.bindings("fire"), [Binding::Key(KeyCode::KeyF)]);
  }

  #[test]
  fn rebinding_past_the_end_adds_a_binding() {
    let mut actions = Actions::default();
    actions.bind("jump", [Binding::Key(KeyCode::Space)]);
    actions.rebind("jump", 5, Binding::Pad(GamepadButton::South));
    assert_eq!(
      actions.bindings("jump"),
      &[
        Binding::Key(KeyCode::Space),
        Binding::Pad(GamepadButton::South)
      ]
    );
  }

  #[test]
  fn every_ui_default_survives_a_save_round_trip() {
    let actions = Actions::with_ui_defaults();
    for name in actions.names() {
      for binding in actions.bindings(name) {
        assert_eq!(
          Binding::parse(&binding.to_config()),
          Some(*binding),
          "{name}"
        );
      }
    }
  }

  #[test]
  fn binding_again_keeps_a_rebind() {
    let mut actions = Actions::default();
    actions.bind("jump", [Binding::Key(KeyCode::Space)]);
    actions.rebind("jump", 0, Binding::Key(KeyCode::KeyJ));
    actions.bind("jump", [Binding::Key(KeyCode::Space)]);
    assert_eq!(actions.bindings("jump"), &[Binding::Key(KeyCode::KeyJ)]);
    assert_eq!(
      actions.saved_map().get("jump"),
      Some(&vec!["Key:KeyJ".to_string()])
    );
  }

  #[test]
  fn binding_new_defaults_applies_when_the_player_never_rebound() {
    let mut actions = Actions::default();
    actions.bind("jump", [Binding::Key(KeyCode::Space)]);
    actions.bind("jump", [Binding::Key(KeyCode::KeyZ)]);
    assert_eq!(actions.bindings("jump"), &[Binding::Key(KeyCode::KeyZ)]);
  }

  #[test]
  fn every_named_key_round_trips() {
    for &(_, key) in KEY_NAMES {
      let binding = Binding::Key(key);
      assert_eq!(Binding::parse(&binding.to_config()), Some(binding));
    }
  }

  #[test]
  fn previously_unnamed_keys_round_trip() {
    for key in [
      KeyCode::CapsLock,
      KeyCode::IntlBackslash,
      KeyCode::F13,
      KeyCode::F24,
      KeyCode::ContextMenu,
      KeyCode::NumpadEnter,
      KeyCode::MediaPlayPause,
    ] {
      let binding = Binding::Key(key);
      assert!(binding.is_saveable(), "{key:?}");
      assert_eq!(Binding::parse(&binding.to_config()), Some(binding));
    }
  }

  #[test]
  fn a_save_keeps_the_saved_bindings_of_actions_not_bound_yet() {
    // Last session the player rebound "jump"; this session the game has
    // not bound it yet (its level binds it) when the player rebinds a UI
    // action from the title screen, which saves
    let mut saved = BTreeMap::new();
    saved.insert("jump".to_string(), vec!["Key:KeyJ".to_string()]);
    let mut actions = Actions::with_ui_defaults();
    actions.load_saved(&saved);
    actions.rebind("ui.confirm", 0, Binding::Key(KeyCode::KeyK));
    let written = actions.saved_map();
    assert_eq!(
      written.get("jump"),
      Some(&vec!["Key:KeyJ".to_string()]),
      "the player's jump binding survives the save: {written:?}"
    );
    assert!(written.contains_key("ui.confirm"), "{written:?}");
  }

  #[test]
  fn rebinding_back_to_the_defaults_drops_the_saved_override() {
    let mut saved = BTreeMap::new();
    saved.insert("jump".to_string(), vec!["Key:KeyJ".to_string()]);
    let mut actions = Actions::default();
    actions.load_saved(&saved);
    actions.bind("jump", [Binding::Key(KeyCode::Space)]);
    assert_eq!(actions.bindings("jump"), &[Binding::Key(KeyCode::KeyJ)]);
    // The player puts Space back, then the game binds jump again (a level
    // entered once more)
    actions.rebind("jump", 0, Binding::Key(KeyCode::Space));
    actions.bind("jump", [Binding::Key(KeyCode::Space)]);
    assert_eq!(
      actions.bindings("jump"),
      &[Binding::Key(KeyCode::Space)],
      "the startup override is not applied again"
    );
    assert!(
      !actions.saved_map().contains_key("jump"),
      "defaults are not saved"
    );
  }

  #[test]
  fn an_override_that_does_not_parse_keeps_the_defaults() {
    let mut saved = BTreeMap::new();
    saved.insert("jump".to_string(), vec!["Nope".to_string()]);
    saved.insert("fire".to_string(), vec!["Key:Nope".to_string()]);
    let mut actions = Actions::default();
    actions.bind("fire", [Binding::Key(KeyCode::KeyF)]);
    actions.load_saved(&saved);
    actions.bind("jump", [Binding::Key(KeyCode::Space)]);
    assert_eq!(
      actions.bindings("jump"),
      &[Binding::Key(KeyCode::Space)],
      "bound after the load"
    );
    assert_eq!(
      actions.bindings("fire"),
      &[Binding::Key(KeyCode::KeyF)],
      "bound before it"
    );
    assert!(actions.saved_map().is_empty());
  }

  #[test]
  fn axis_bindings_print_and_parse_back() {
    for &(_, axis) in AXIS_NAMES {
      for sign in [AxisSign::Full, AxisSign::Positive, AxisSign::Negative] {
        let binding = Binding::Axis { axis, sign };
        assert!(binding.is_saveable(), "{binding:?}");
      }
    }
    assert_eq!(Binding::axis(PadAxis::LeftX).to_config(), "Axis:LeftX");
    assert_eq!(
      Binding::parse("Axis:RightTrigger+"),
      Some(Binding::Axis {
        axis: PadAxis::RightTrigger,
        sign: AxisSign::Positive
      })
    );
    assert_eq!(
      Binding::parse("Axis:LeftY-"),
      Some(Binding::Axis {
        axis: PadAxis::LeftY,
        sign: AxisSign::Negative
      })
    );
    for bad in [
      "Axis:",
      "Axis:Middle",
      "Axis:LeftX*",
      "Axis:+",
      "Axis:leftx",
    ] {
      assert_eq!(Binding::parse(bad), None, "{bad}");
    }
  }

  /// The settings file `actions` would write, rendered and read back as the
  /// engine does
  fn through_system_json(actions: &Actions) -> BTreeMap<String, Vec<String>> {
    use crate::core::settings::file::{self, Parsed, SettingsFile};
    let written = file::render(&SettingsFile {
      bindings: Some(actions.saved_map()),
      ..SettingsFile::default()
    });
    match file::parse(&written, &serde_json::Map::new()) {
      Parsed::Read { file, warnings } => {
        assert!(warnings.is_empty(), "{warnings:?}");
        file.bindings.unwrap_or_default()
      }
      other => panic!("not read back: {other:?}"),
    }
  }

  /// The game's bindings of the round trip below
  fn bind_driving(actions: &mut Actions) {
    actions
      .bind_vector("move", VectorBinding::wasd().with_stick(Stick::Left))
      .bind("throttle", [Binding::axis(PadAxis::RightTrigger)])
      .bind_axis("turn", AxisBinding::keys(KeyCode::KeyQ, KeyCode::KeyE));
  }

  #[test]
  fn axis_and_vector_bindings_round_trip_through_system_json() {
    let mut actions = Actions::default();
    bind_driving(&mut actions);
    let stick_left = Binding::Axis {
      axis: PadAxis::LeftX,
      sign: AxisSign::Negative,
    };
    let left_trigger = Binding::Axis {
      axis: PadAxis::LeftTrigger,
      sign: AxisSign::Positive,
    };
    actions.rebind("move/up", 0, Binding::Key(KeyCode::KeyI));
    actions.rebind("move/left", 1, stick_left);
    actions.rebind("throttle", 0, left_trigger);
    actions.rebind("turn/positive", 1, Binding::axis(PadAxis::RightX));
    let saved = through_system_json(&actions);
    assert_eq!(
      saved.get("move/left"),
      Some(&vec!["Key:KeyA".to_string(), "Axis:LeftX-".to_string()])
    );
    assert!(
      !saved.contains_key("move"),
      "the vector has no bindings of its own"
    );
    assert!(
      !saved.contains_key("move/down"),
      "a direction at its defaults"
    );

    // Next run: the file loads before the game binds, and after
    for load_first in [true, false] {
      let mut again = Actions::default();
      if load_first {
        again.load_saved(&saved);
        bind_driving(&mut again);
      } else {
        bind_driving(&mut again);
        again.load_saved(&saved);
      }
      for name in [
        "move/up",
        "move/down",
        "move/left",
        "move/right",
        "throttle",
        "turn/positive",
        "turn/negative",
      ] {
        assert_eq!(
          again.bindings(name),
          actions.bindings(name),
          "{name}, loaded first: {load_first}"
        );
      }
      assert_eq!(again.saved_map(), actions.saved_map());
    }
  }

  #[test]
  fn bindings_saved_before_this_change_still_load() {
    use crate::core::settings::file::{self, Parsed, fixtures};
    let Parsed::Read { file, warnings } =
      file::parse(fixtures::FORMAT_3_BINDINGS, &serde_json::Map::new())
    else {
      panic!("the fixture reads");
    };
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(
      file::render(&file),
      fixtures::FORMAT_3_BINDINGS,
      "the fixture is in the form the settings file is written"
    );
    let saved = file.bindings.clone().unwrap_or_default();
    let mut actions = Actions::with_ui_defaults();
    actions
      .bind("jump", [Binding::Key(KeyCode::Space)])
      .bind("fire", [Binding::Key(KeyCode::KeyF)]);
    actions.load_saved(&saved);
    actions.bind_vector("move", VectorBinding::wasd());
    assert_eq!(
      actions.bindings("jump"),
      &[
        Binding::Key(KeyCode::KeyJ),
        Binding::Pad(GamepadButton::North)
      ]
    );
    assert_eq!(
      actions.bindings("fire"),
      &[
        Binding::Mouse(MouseButton::Left),
        Binding::Mouse(MouseButton::Other(7))
      ]
    );
    assert_eq!(
      actions.bindings("ui.confirm"),
      &[Binding::Key(KeyCode::KeyK)]
    );
    // "left" is bound later in the run (its level), with the saved override
    actions.bind("left", [Binding::Key(KeyCode::ArrowLeft)]);
    assert_eq!(
      actions.bindings("left"),
      &[
        Binding::Stick(StickDirection {
          stick: Stick::Left,
          direction: Direction::Left
        }),
        Binding::Key(KeyCode::KeyA)
      ]
    );
    assert_eq!(actions.saved_map(), saved, "written back as it was");
  }

  #[test]
  fn a_vector_action_rebinds_one_direction_at_a_time() {
    let mut actions = Actions::default();
    actions
      .bind("jump", [Binding::Key(KeyCode::Space)])
      .bind_vector("move", VectorBinding::wasd().with_stick(Stick::Left));
    let names: Vec<&str> = actions.names().collect();
    assert_eq!(
      names,
      [
        "jump",
        "move/up",
        "move/down",
        "move/left",
        "move/right",
        "move"
      ]
    );
    // A direction swaps with another action of its group, as any action does
    assert_eq!(
      actions
        .rebind("move/up", 0, Binding::Key(KeyCode::Space))
        .swapped_with,
      Some("jump".to_string())
    );
    assert_eq!(actions.bindings("move/up"), &[Binding::Key(KeyCode::Space)]);
    assert_eq!(actions.bindings("jump"), &[Binding::Key(KeyCode::KeyW)]);
    // The vector itself has no slots
    assert_eq!(
      actions.rebind("move", 0, Binding::Key(KeyCode::KeyK)),
      Rebound::default()
    );
    actions.set_bindings("move", vec![Binding::Key(KeyCode::KeyK)]);
    assert!(actions.bindings("move").is_empty());
    // Binding it again keeps the player's direction
    actions.bind_vector("move", VectorBinding::wasd().with_stick(Stick::Left));
    assert_eq!(actions.bindings("move/up"), &[Binding::Key(KeyCode::Space)]);
    actions.reset_defaults();
    assert_eq!(actions.bindings("move/up"), &[Binding::Key(KeyCode::KeyW)]);
  }

  #[test]
  fn extra_mouse_buttons_are_saveable() {
    // winit's KeyCode has no Unidentified variant (that lives on PhysicalKey), so
    // every key is nameable; other buttons keep their number
    let binding = Binding::Mouse(MouseButton::Other(7));
    assert!(binding.is_saveable());
    assert_eq!(binding.to_config(), "Mouse:Other7");
  }

  #[test]
  fn a_whole_axis_swapped_into_a_direction_takes_its_half() {
    let mut actions = Actions::default();
    actions
      .bind("aim_x", [Binding::axis(PadAxis::LeftX)])
      .bind_vector("move", VectorBinding::wasd());
    actions.rebind("aim_x", 0, Binding::Key(KeyCode::KeyA));
    assert_eq!(
      actions.bindings("move/left"),
      &[Binding::Axis {
        axis: PadAxis::LeftX,
        sign: AxisSign::Negative,
      }]
    );
  }

  #[test]
  fn binding_a_vector_action_plainly_drops_its_parts() {
    let mut actions = Actions::with_engine_defaults();
    actions.bind_vector("aim", VectorBinding::arrows());
    actions.bind("move", [Binding::Key(KeyCode::KeyM)]);
    assert!(
      !actions.names().any(|name| name.starts_with("move/")),
      "no move/* rows are left for a settings screen"
    );
    assert!(!actions.is_composite("move"));
    assert_eq!(actions.bindings("move"), &[Binding::Key(KeyCode::KeyM)]);
    // Another vector bound before keeps its parts, by name and in its reads
    assert_eq!(
      actions.parts("aim").collect::<Vec<_>>(),
      ["aim/up", "aim/left", "aim/down", "aim/right"]
    );
    let Some(Analogue::Vector { up, .. }) =
      actions.index("aim").and_then(|i| actions.analogue_at(i))
    else {
      panic!("aim is a vector");
    };
    assert_eq!(up, &[Binding::Key(KeyCode::ArrowUp)]);
    // A 1D action bound plainly drops its sides too
    actions.bind_axis("zoom", AxisBinding::keys(KeyCode::Minus, KeyCode::Equal));
    actions.bind("zoom", [Binding::Key(KeyCode::KeyZ)]);
    assert!(!actions.names().any(|name| name.starts_with("zoom/")));
    // A vector again makes them again
    actions.bind_vector("move", VectorBinding::wasd());
    assert_eq!(actions.bindings("move/up"), &[Binding::Key(KeyCode::KeyW)]);
  }

  #[test]
  fn a_part_left_by_its_vector_keeps_a_whole_axis() {
    let mut actions = Actions::default();
    actions.bind_vector("move", VectorBinding::wasd());
    actions.bind("move", [Binding::Key(KeyCode::KeyM)]);
    actions.bind("move/left", [Binding::axis(PadAxis::LeftX)]);
    assert_eq!(
      actions.bindings("move/left"),
      &[Binding::axis(PadAxis::LeftX)]
    );
  }
}
