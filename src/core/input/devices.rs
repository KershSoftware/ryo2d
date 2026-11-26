use super::*;

/// Standard gamepad buttons (mapped from gilrs).
///
/// Uses positional names (South, East, West, North) that work across controllers.
/// South = Cross (PS) / A (Xbox), etc.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum GamepadButton {
  /// Face button - bottom (Cross on PS, A on Xbox)
  South,
  /// Face button - right (Circle on PS, B on Xbox)
  East,
  /// Face button - left (Square on PS, X on Xbox)
  West,
  /// Face button - top (Triangle on PS, Y on Xbox)
  North,

  /// Left shoulder button (L1 / LB)
  LeftBumper,
  /// Right shoulder button (R1 / RB)
  RightBumper,

  /// Left trigger as button (L2 / LT when fully pressed)
  LeftTrigger,
  /// Right trigger as button (R2 / RT when fully pressed)
  RightTrigger,

  /// Left stick click (L3)
  LeftStick,
  /// Right stick click (R3)
  RightStick,

  /// Select/Share/Back button
  Select,
  /// Start/Options/Menu button
  Start,
  /// Guide/PS/Xbox button (may not be available on all controllers)
  Guide,

  /// D-pad up
  DPadUp,
  /// D-pad down
  DPadDown,
  /// D-pad left
  DPadLeft,
  /// D-pad right
  DPadRight,
}

impl GamepadButton {
  /// Convert from gilrs Button to our GamepadButton.
  pub(crate) fn from_gilrs(button: gilrs::Button) -> Option<Self> {
    use gilrs::Button as B;
    match button {
      B::South => Some(GamepadButton::South),
      B::East => Some(GamepadButton::East),
      B::West => Some(GamepadButton::West),
      B::North => Some(GamepadButton::North),
      B::LeftTrigger => Some(GamepadButton::LeftBumper),
      B::RightTrigger => Some(GamepadButton::RightBumper),
      B::LeftTrigger2 => Some(GamepadButton::LeftTrigger),
      B::RightTrigger2 => Some(GamepadButton::RightTrigger),
      B::LeftThumb => Some(GamepadButton::LeftStick),
      B::RightThumb => Some(GamepadButton::RightStick),
      B::Select => Some(GamepadButton::Select),
      B::Start => Some(GamepadButton::Start),
      B::Mode => Some(GamepadButton::Guide),
      B::DPadUp => Some(GamepadButton::DPadUp),
      B::DPadDown => Some(GamepadButton::DPadDown),
      B::DPadLeft => Some(GamepadButton::DPadLeft),
      B::DPadRight => Some(GamepadButton::DPadRight),
      _ => None,
    }
  }
}

/// Deadzone for analog sticks (radial deadzone).
const STICK_DEADZONE: f32 = 0.15;
/// A stick direction goes down past this deflection and up below the release one
const STICK_DIGITAL_PRESS: f32 = 0.5;
const STICK_DIGITAL_RELEASE: f32 = 0.4;
/// A stick or trigger past this is a use: it picks the pad the reads follow
const IN_USE: f32 = 0.5;

/// How many numbered virtual pads scripted and headless input can drive
pub const VIRTUAL_PADS: u8 = 4;

/// Apply radial deadzone to stick input and rescale to use full range.
fn apply_deadzone(x: f32, y: f32) -> (f32, f32) {
  let magnitude = (x * x + y * y).sqrt();
  if magnitude < STICK_DEADZONE {
    (0.0, 0.0)
  } else {
    // Rescale to use full range after deadzone
    let scale = (magnitude - STICK_DEADZONE) / (1.0 - STICK_DEADZONE) / magnitude;
    (x * scale, y * scale)
  }
}

/// A gamepad stick
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Stick {
  Left,
  Right,
}

impl Stick {
  fn index(self) -> usize {
    match self {
      Stick::Left => 0,
      Stick::Right => 1,
    }
  }
}

/// A gamepad's analogue trigger
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Trigger {
  Left,
  Right,
}

impl Trigger {
  fn index(self) -> usize {
    match self {
      Trigger::Left => 0,
      Trigger::Right => 1,
    }
  }
}

/// A gamepad, numbered from 0 in the order pads connect. The same pad
/// coming back after a disconnect gets its old id again.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PadId(usize);

impl PadId {
  /// The pad's number: 0 for the first pad that connected
  pub fn index(self) -> usize {
    self.0
  }
}

/// What is held, what went down and what came up, with the fixed steps'
/// copies of the one-shots (the one-shot rule's two views)
#[derive(Debug)]
pub(super) struct Edges<T> {
  pub(super) down: HashSet<T>,
  pub(super) pressed: HashSet<T>,
  pub(super) released: HashSet<T>,
  pub(super) pressed_fixed: HashSet<T>,
  pub(super) released_fixed: HashSet<T>,
}

impl<T> Default for Edges<T> {
  fn default() -> Self {
    Edges {
      down: HashSet::new(),
      pressed: HashSet::new(),
      released: HashSet::new(),
      pressed_fixed: HashSet::new(),
      released_fixed: HashSet::new(),
    }
  }
}

impl<T: Copy + Eq + std::hash::Hash> Edges<T> {
  /// Hold `value`: a press if it was up
  fn press(&mut self, value: T) {
    if self.down.insert(value) {
      self.pressed.insert(value);
      self.pressed_fixed.insert(value);
    }
  }

  fn release(&mut self, value: T) {
    self.down.remove(&value);
    self.released.insert(value);
    self.released_fixed.insert(value);
  }

  fn end_frame(&mut self) {
    self.pressed.clear();
    self.released.clear();
  }

  fn end_fixed(&mut self) {
    self.pressed_fixed.clear();
    self.released_fixed.clear();
  }

  /// Take back a press from both views (consuming it)
  fn hide_press(&mut self, value: &T) {
    self.pressed.remove(value);
    self.pressed_fixed.remove(value);
  }
}

/// Where a pad's events come from: gilrs' id for it and its UUID, or a
/// virtual pad's number
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PadSource {
  Gilrs { id: usize, uuid: [u8; 16] },
  Virtual(u8),
}

/// One pad's state
#[derive(Debug)]
pub(super) struct Pad {
  source: PadSource,
  connected: bool,
  name: String,
  buttons: Edges<GamepadButton>,
  dirs: Edges<StickDirection>,
  /// Left then right: as the pad reports them, and deadzoned
  raw: [(f32, f32); 2],
  sticks: [(f32, f32); 2],
  triggers: [f32; 2],
}

/// Every pad seen, by `PadId`, and the state the `gamepad_*` reads see: every
/// connected pad's buttons and stick directions together, the sticks of the
/// pad whose stick was last pushed past half, the triggers of the pad whose
/// trigger was
#[derive(Debug, Default)]
pub(super) struct Pads {
  /// Indexed by `PadId`; a pad that disconnects keeps its place
  list: Vec<Pad>,
  pub(super) buttons: Edges<GamepadButton>,
  pub(super) dirs: Edges<StickDirection>,
  last_used: Option<PadId>,
  stick_pad: Option<PadId>,
  trigger_pad: Option<PadId>,
}

impl Pads {
  fn connected(&self) -> impl Iterator<Item = (PadId, &Pad)> {
    self
      .list
      .iter()
      .enumerate()
      .filter(|(_, pad)| pad.connected)
      .map(|(index, pad)| (PadId(index), pad))
  }

  fn is_connected(&self, id: PadId) -> bool {
    self.list.get(id.0).is_some_and(|pad| pad.connected)
  }

  /// The last used pad, else the first connected
  fn primary(&self) -> Option<PadId> {
    self
      .last_used
      .filter(|&id| self.is_connected(id))
      .or_else(|| self.connected().next().map(|(id, _)| id))
  }

  /// The pad an analogue read follows: `chosen` while it is connected, else
  /// the primary pad
  fn analogue(&self, chosen: Option<PadId>) -> Option<&Pad> {
    let id = chosen
      .filter(|&id| self.is_connected(id))
      .or_else(|| self.primary())?;
    self.list.get(id.0)
  }

  /// The connected pad with this source
  fn find(&self, source: PadSource) -> Option<PadId> {
    self
      .connected()
      .find(|(_, pad)| pad.source == source)
      .map(|(id, _)| id)
  }

  fn find_gilrs(&self, gilrs_id: usize) -> Option<PadId> {
    self
      .connected()
      .find(|(_, pad)| matches!(pad.source, PadSource::Gilrs { id, .. } if id == gilrs_id))
      .map(|(id, _)| id)
  }

  /// Connect a pad, giving it back the id it had if it was here before: a
  /// gone pad with the same gilrs id (Windows and Linux keep a pad's id),
  /// else one with the same UUID (macOS numbers a reconnect anew), else the
  /// same virtual number. A pad already connected keeps its id.
  fn connect(&mut self, source: PadSource, name: impl FnOnce() -> String) -> (PadId, bool) {
    if let Some(id) = self.find(source) {
      return (id, false);
    }
    let gone = |pad: &&Pad| !pad.connected;
    let back = match source {
      PadSource::Gilrs { id, uuid } => self
        .list
        .iter()
        .position(|pad| {
          gone(&pad) && matches!(pad.source, PadSource::Gilrs { id: old, .. } if old == id)
        })
        .or_else(|| {
          (uuid != [0; 16])
            .then(|| {
              self.list.iter().position(|pad| {
                gone(&pad)
                  && matches!(pad.source, PadSource::Gilrs { uuid: old, .. } if old == uuid)
              })
            })
            .flatten()
        }),
      PadSource::Virtual(_) => self
        .list
        .iter()
        .position(|pad| gone(&pad) && pad.source == source),
    };
    match back {
      Some(index) => {
        // Its sets keep their capacity, emptied when it went
        let pad = &mut self.list[index];
        pad.source = source;
        pad.connected = true;
        pad.name = name();
        (PadId(index), true)
      }
      None => {
        self.list.push(Pad {
          source,
          connected: true,
          name: name(),
          buttons: Edges::default(),
          dirs: Edges::default(),
          raw: [(0.0, 0.0); 2],
          sticks: [(0.0, 0.0); 2],
          triggers: [0.0; 2],
        });
        (PadId(self.list.len() - 1), true)
      }
    }
  }

  /// A pad went: what it held is released once, its sticks and triggers
  /// read zero, and it is no longer the pad any read follows
  fn disconnect(&mut self, id: PadId) {
    let Some(pad) = self.list.get_mut(id.0).filter(|pad| pad.connected) else {
      return;
    };
    pad.connected = false;
    pad.raw = [(0.0, 0.0); 2];
    pad.sticks = [(0.0, 0.0); 2];
    pad.triggers = [0.0; 2];
    let buttons = std::mem::take(&mut pad.buttons.down);
    let dirs = std::mem::take(&mut pad.dirs.down);
    for &button in &buttons {
      pad.buttons.release(button);
    }
    for &dir in &dirs {
      pad.dirs.release(dir);
    }
    for &button in &buttons {
      if !self.button_held(button) {
        self.buttons.release(button);
      }
    }
    for &dir in &dirs {
      if !self.dir_held(dir) {
        self.dirs.release(dir);
      }
    }
    // Hand the emptied sets back so a reconnect does not allocate them again
    let pad = &mut self.list[id.0];
    pad.buttons.down = buttons;
    pad.buttons.down.clear();
    pad.dirs.down = dirs;
    pad.dirs.down.clear();
    for chosen in [
      &mut self.last_used,
      &mut self.stick_pad,
      &mut self.trigger_pad,
    ] {
      if *chosen == Some(id) {
        *chosen = None;
      }
    }
  }

  fn button_held(&self, button: GamepadButton) -> bool {
    self
      .list
      .iter()
      .any(|pad| pad.connected && pad.buttons.down.contains(&button))
  }

  fn dir_held(&self, dir: StickDirection) -> bool {
    self
      .list
      .iter()
      .any(|pad| pad.connected && pad.dirs.down.contains(&dir))
  }

  /// Apply a button change (press sets, release clears); a press makes the
  /// pad the last used and returns true
  fn set_button(&mut self, id: PadId, button: GamepadButton, pressed: bool) -> bool {
    let Some(pad) = self.list.get_mut(id.0).filter(|pad| pad.connected) else {
      return false;
    };
    if pressed {
      pad.buttons.press(button);
      self.buttons.press(button);
      self.last_used = Some(id);
    } else {
      pad.buttons.release(button);
      if !self.button_held(button) {
        self.buttons.release(button);
      }
    }
    pressed
  }

  /// Store one stick's raw position and its deadzoned value; a push past
  /// half makes the pad the last used and the one the sticks read, and
  /// returns true
  fn set_stick(&mut self, id: PadId, stick: Stick, x: f32, y: f32) -> bool {
    let Some(pad) = self.list.get_mut(id.0).filter(|pad| pad.connected) else {
      return false;
    };
    let (dx, dy) = apply_deadzone(x, y);
    pad.raw[stick.index()] = (x, y);
    pad.sticks[stick.index()] = (dx, dy);
    // Digital directions read the raw position, gated by the deadzone, so the
    // 0.5 and 0.4 thresholds are the stick's real deflection
    let (rx, ry) = if dx == 0.0 && dy == 0.0 {
      (0.0, 0.0)
    } else {
      (x, y)
    };
    for (direction, value) in [
      (Direction::Up, ry),
      (Direction::Down, -ry),
      (Direction::Right, rx),
      (Direction::Left, -rx),
    ] {
      self.set_stick_direction(id, StickDirection { stick, direction }, value);
    }
    let in_use = dx.hypot(dy) > IN_USE;
    if in_use {
      self.last_used = Some(id);
      self.stick_pad = Some(id);
    }
    in_use
  }

  /// Update one stick direction's digital state: down past 0.5, up below 0.4
  fn set_stick_direction(&mut self, id: PadId, dir: StickDirection, value: f32) {
    let pad = &mut self.list[id.0];
    let down = pad.dirs.down.contains(&dir);
    if !down && value > STICK_DIGITAL_PRESS {
      pad.dirs.press(dir);
      self.dirs.press(dir);
    } else if down && value < STICK_DIGITAL_RELEASE {
      pad.dirs.release(dir);
      if !self.dir_held(dir) {
        self.dirs.release(dir);
      }
    }
  }

  fn set_trigger(&mut self, id: PadId, trigger: Trigger, value: f32) {
    let Some(pad) = self.list.get_mut(id.0).filter(|pad| pad.connected) else {
      return;
    };
    pad.triggers[trigger.index()] = value;
    if value > IN_USE {
      self.trigger_pad = Some(id);
    }
  }

  /// Forget the frame view's one-shots
  pub(super) fn end_frame(&mut self) {
    self.buttons.end_frame();
    self.dirs.end_frame();
    for pad in &mut self.list {
      pad.buttons.end_frame();
      pad.dirs.end_frame();
    }
  }

  /// Forget the fixed view's one-shots (a fixed step has seen them)
  pub(super) fn end_fixed(&mut self) {
    self.buttons.end_fixed();
    self.dirs.end_fixed();
    for pad in &mut self.list {
      pad.buttons.end_fixed();
      pad.dirs.end_fixed();
    }
  }

  /// Take a button's press back from every pad and both views
  pub(super) fn hide_button_press(&mut self, button: GamepadButton) {
    self.buttons.hide_press(&button);
    for pad in &mut self.list {
      pad.buttons.hide_press(&button);
    }
  }

  /// Take a stick direction's press back from every pad and both views
  pub(super) fn hide_dir_press(&mut self, dir: StickDirection) {
    self.dirs.hide_press(&dir);
    for pad in &mut self.list {
      pad.dirs.hide_press(&dir);
    }
  }
}

/// One pad's input, read through the same one-shot, consume and block rules
/// as the `gamepad_*` reads (`Input::pad`)
#[derive(Debug, Clone, Copy)]
pub struct PadView<'a> {
  input: &'a Input,
  id: PadId,
  pad: &'a Pad,
}

impl PadView<'_> {
  pub fn id(&self) -> PadId {
    self.id
  }

  /// The pad's name, as the system reports it ("Virtual pad" for scripted input)
  pub fn name(&self) -> &str {
    &self.pad.name
  }

  /// The family its prompts are labelled for (from its name)
  pub fn family(&self) -> PadFamily {
    PadFamily::from_name(&self.pad.name)
  }

  /// False once the pad has gone: its view reads the releases of what it
  /// held for that frame, then nothing
  pub fn connected(&self) -> bool {
    self.pad.connected
  }

  pub fn button_down(&self, button: GamepadButton) -> bool {
    !self.input.keys_blocked()
      && !self.input.consumed_gamepad.contains(&button)
      && self.pad.buttons.down.contains(&button)
  }

  /// A one-shot, read as `Input::gamepad_button_pressed` reads it
  pub fn button_pressed(&self, button: GamepadButton) -> bool {
    !self.input.keys_blocked()
      && !self.input.consumed_gamepad.contains(&button)
      && self.input.one_shot(
        &self.pad.buttons.pressed,
        &self.pad.buttons.pressed_fixed,
        &button,
      )
  }

  pub fn button_released(&self, button: GamepadButton) -> bool {
    self.input.one_shot(
      &self.pad.buttons.released,
      &self.pad.buttons.released_fixed,
      &button,
    )
  }

  /// Whether a stick is held past the digital threshold in a direction
  pub fn stick_direction_down(&self, direction: StickDirection) -> bool {
    !self.input.keys_blocked()
      && !self.input.consumed_stick_dirs.contains(&direction)
      && self.pad.dirs.down.contains(&direction)
  }

  pub fn stick_direction_pressed(&self, direction: StickDirection) -> bool {
    !self.input.keys_blocked()
      && !self.input.consumed_stick_dirs.contains(&direction)
      && self.input.one_shot(
        &self.pad.dirs.pressed,
        &self.pad.dirs.pressed_fixed,
        &direction,
      )
  }

  pub fn stick_direction_released(&self, direction: StickDirection) -> bool {
    self.input.one_shot(
      &self.pad.dirs.released,
      &self.pad.dirs.released_fixed,
      &direction,
    )
  }

  /// A stick's position with the deadzone applied (-1..1 each axis, +y up)
  pub fn stick(&self, stick: Stick) -> Vec2 {
    if self.input.keys_blocked() {
      return Vec2::ZERO;
    }
    Vec2::from(self.pad.sticks[stick.index()])
  }

  /// A stick's position as the pad reports it
  pub fn stick_raw(&self, stick: Stick) -> Vec2 {
    if self.input.keys_blocked() {
      return Vec2::ZERO;
    }
    Vec2::from(self.pad.raw[stick.index()])
  }

  /// A trigger's value, 0 to 1
  pub fn trigger(&self, trigger: Trigger) -> f32 {
    if self.input.keys_blocked() {
      return 0.0;
    }
    self.pad.triggers[trigger.index()]
  }
}

impl Input {
  /// The connected pads, in id order
  pub fn pads(&self) -> impl Iterator<Item = PadId> + '_ {
    self.pads.connected().map(|(id, _)| id)
  }

  /// One pad's input. A pad that has gone still has a view (reading the
  /// releases of what it held, then nothing); an id never seen has none.
  pub fn pad(&self, id: PadId) -> Option<PadView<'_>> {
    let pad = self.pads.list.get(id.0)?;
    Some(PadView {
      input: self,
      id,
      pad,
    })
  }

  /// The pad the `gamepad_*` reads name: the last used (a press, or a stick
  /// past half), else the first connected
  pub fn primary_pad(&self) -> Option<PadId> {
    self.pads.primary()
  }

  /// The pad virtual pad `number` is, once scripted input has connected it
  pub(crate) fn virtual_pad(&self, number: u8) -> Option<PadId> {
    self.pads.find(PadSource::Virtual(number))
  }

  /// A pad press waiting for the next fixed step (scripted input)
  pub(crate) fn virtual_pad_press_pending(&self, number: u8, button: GamepadButton) -> bool {
    self
      .virtual_pad(number)
      .and_then(|id| self.pads.list.get(id.0))
      .is_some_and(|pad| pad.buttons.pressed_fixed.contains(&button))
  }

  /// Returns true if a gamepad is currently connected.
  pub fn gamepad_connected(&self) -> bool {
    self.pads.primary().is_some()
  }

  /// The primary pad's name, or an empty string with none connected.
  pub fn gamepad_name(&self) -> &str {
    self
      .pads
      .primary()
      .and_then(|id| self.pads.list.get(id.0))
      .map_or("", |pad| &pad.name)
  }

  /// The primary pad's family (from its name), which prompts label its
  /// buttons for: Xbox when none is connected or the name says nothing
  pub fn pad_family(&self) -> PadFamily {
    PadFamily::from_name(self.gamepad_name())
  }

  /// Whether the button is held on any pad.
  pub fn gamepad_button_down(&self, button: GamepadButton) -> bool {
    !self.keys_blocked()
      && !self.consumed_gamepad.contains(&button)
      && self.pads.buttons.down.contains(&button)
  }

  /// Whether the button just went down (held on no pad before).
  pub fn gamepad_button_pressed(&self, button: GamepadButton) -> bool {
    if self.keys_blocked() || self.consumed_gamepad.contains(&button) {
      return false;
    }
    self.one_shot(
      &self.pads.buttons.pressed,
      &self.pads.buttons.pressed_fixed,
      &button,
    )
  }

  /// Whether the button just came up (held on no pad now).
  pub fn gamepad_button_released(&self, button: GamepadButton) -> bool {
    self.one_shot(
      &self.pads.buttons.released,
      &self.pads.buttons.released_fixed,
      &button,
    )
  }

  /// Whether a stick is held past the digital threshold in a direction on
  /// any pad (down past 0.5 deflection, up again below 0.4)
  pub fn stick_direction_down(&self, direction: StickDirection) -> bool {
    !self.keys_blocked()
      && !self.consumed_stick_dirs.contains(&direction)
      && self.pads.dirs.down.contains(&direction)
  }

  /// Whether a stick direction just went down (a one-shot like a button press)
  pub fn stick_direction_pressed(&self, direction: StickDirection) -> bool {
    if self.keys_blocked() || self.consumed_stick_dirs.contains(&direction) {
      return false;
    }
    self.one_shot(
      &self.pads.dirs.pressed,
      &self.pads.dirs.pressed_fixed,
      &direction,
    )
  }

  /// Whether a stick direction just came up
  pub fn stick_direction_released(&self, direction: StickDirection) -> bool {
    self.one_shot(
      &self.pads.dirs.released,
      &self.pads.dirs.released_fixed,
      &direction,
    )
  }

  /// A stick of the pad whose stick was last pushed past half (else the
  /// primary pad): `raw` as reported, else deadzoned
  fn stick_of(&self, stick: Stick, raw: bool) -> (f32, f32) {
    if self.keys_blocked() {
      return (0.0, 0.0);
    }
    self
      .pads
      .analogue(self.pads.stick_pad)
      .map_or((0.0, 0.0), |pad| {
        if raw {
          pad.raw[stick.index()]
        } else {
          pad.sticks[stick.index()]
        }
      })
  }

  /// A trigger of the pad whose trigger was last pulled past half (else the
  /// primary pad)
  fn trigger_of(&self, trigger: Trigger) -> f32 {
    if self.keys_blocked() {
      return 0.0;
    }
    self
      .pads
      .analogue(self.pads.trigger_pad)
      .map_or(0.0, |pad| pad.triggers[trigger.index()])
  }

  /// The left stick as (x, y) with the deadzone applied, from the pad whose
  /// stick was last pushed past half (else the primary pad).
  pub fn left_stick(&self) -> (f32, f32) {
    self.stick_of(Stick::Left, false)
  }

  pub fn left_stick_x(&self) -> f32 {
    self.left_stick().0
  }

  pub fn left_stick_y(&self) -> f32 {
    self.left_stick().1
  }

  /// The right stick as (x, y) with the deadzone applied, from the same pad
  /// as `left_stick`.
  pub fn right_stick(&self) -> (f32, f32) {
    self.stick_of(Stick::Right, false)
  }

  pub fn right_stick_x(&self) -> f32 {
    self.right_stick().0
  }

  pub fn right_stick_y(&self) -> f32 {
    self.right_stick().1
  }

  /// Get raw left stick position without deadzone (for debug visualization).
  pub fn left_stick_raw(&self) -> (f32, f32) {
    self.stick_of(Stick::Left, true)
  }

  /// Get raw right stick position without deadzone (for debug visualization).
  pub fn right_stick_raw(&self) -> (f32, f32) {
    self.stick_of(Stick::Right, true)
  }

  /// The left trigger (0.0 to 1.0), from the pad whose trigger was last
  /// pulled past half (else the primary pad).
  pub fn left_trigger(&self) -> f32 {
    self.trigger_of(Trigger::Left)
  }

  /// The right trigger (0.0 to 1.0), from the same pad as `left_trigger`.
  pub fn right_trigger(&self) -> f32 {
    self.trigger_of(Trigger::Right)
  }

  pub(crate) fn handle_gamepad_connected(
    &mut self,
    id: gilrs::GamepadId,
    name: String,
    uuid: [u8; 16],
  ) {
    self.gilrs_connected(usize::from(id), uuid, name);
  }

  pub(super) fn gilrs_connected(&mut self, id: usize, uuid: [u8; 16], name: String) {
    let (pad, new) = self.pads.connect(PadSource::Gilrs { id, uuid }, || name);
    if new {
      log::info!("Connected: {} (pad {})", self.pads.list[pad.0].name, pad.0);
    }
  }

  /// Whether a gilrs pad is connected here (the engine connects the pads
  /// gilrs found at start)
  pub(crate) fn tracks_gilrs_pad(&self, id: gilrs::GamepadId) -> bool {
    self.pads.find_gilrs(usize::from(id)).is_some()
  }

  pub(crate) fn handle_gamepad_disconnected(&mut self, id: gilrs::GamepadId) {
    self.gilrs_disconnected(usize::from(id));
  }

  pub(super) fn gilrs_disconnected(&mut self, id: usize) {
    if let Some(pad) = self.pads.find_gilrs(id) {
      log::info!(
        "Disconnected: {} (pad {})",
        self.pads.list[pad.0].name,
        pad.0
      );
      self.pads.disconnect(pad);
    }
  }

  pub(crate) fn handle_gamepad_button(
    &mut self,
    id: gilrs::GamepadId,
    button: gilrs::Button,
    pressed: bool,
  ) {
    self.gilrs_button(usize::from(id), button, pressed);
  }

  pub(super) fn gilrs_button(&mut self, id: usize, button: gilrs::Button, pressed: bool) {
    let (Some(pad), Some(button)) = (self.pads.find_gilrs(id), GamepadButton::from_gilrs(button))
    else {
      return;
    };
    self.set_pad_button(pad, button, pressed);
  }

  /// Apply a button change to a pad (press sets, release clears)
  fn set_pad_button(&mut self, pad: PadId, button: GamepadButton, pressed: bool) {
    if self.pads.set_button(pad, button, pressed) {
      self.last_device = InputDevice::Gamepad;
    }
  }

  fn set_pad_stick(&mut self, pad: PadId, stick: Stick, x: f32, y: f32) {
    if self.pads.set_stick(pad, stick, x, y) {
      self.last_device = InputDevice::Gamepad;
    }
  }

  pub(crate) fn handle_gamepad_axis(
    &mut self,
    id: gilrs::GamepadId,
    axis: gilrs::Axis,
    value: f32,
  ) {
    let Some(pad) = self.pads.find_gilrs(usize::from(id)) else {
      return;
    };
    let [(lx, ly), (rx, ry)] = self.pads.list[pad.0].raw;
    use gilrs::Axis;
    match axis {
      Axis::LeftStickX => self.set_pad_stick(pad, Stick::Left, value, ly),
      Axis::LeftStickY => self.set_pad_stick(pad, Stick::Left, lx, value),
      Axis::RightStickX => self.set_pad_stick(pad, Stick::Right, value, ry),
      Axis::RightStickY => self.set_pad_stick(pad, Stick::Right, rx, value),
      // Triggers arrive as LeftTrigger2/RightTrigger2 button-changed events
      _ => {}
    }
  }

  pub(crate) fn handle_gamepad_trigger(
    &mut self,
    id: gilrs::GamepadId,
    button: gilrs::Button,
    value: f32,
  ) {
    let Some(pad) = self.pads.find_gilrs(usize::from(id)) else {
      return;
    };
    use gilrs::Button;
    match button {
      Button::LeftTrigger2 => self.pads.set_trigger(pad, Trigger::Left, value),
      Button::RightTrigger2 => self.pads.set_trigger(pad, Trigger::Right, value),
      _ => {}
    }
  }

  /// Virtual pad `number`, connected if it is not (scripted and headless
  /// input); none past the last of `VIRTUAL_PADS`
  pub(super) fn connect_virtual_pad(&mut self, number: u8) -> Option<PadId> {
    if number >= VIRTUAL_PADS {
      log::warn!(
        "virtual pad {number} ignored: scripted input drives pads 0 to {}",
        VIRTUAL_PADS - 1
      );
      return None;
    }
    let (pad, _) = self.pads.connect(PadSource::Virtual(number), || {
      if number == 0 {
        "Virtual pad".to_string()
      } else {
        format!("Virtual pad {number}")
      }
    });
    Some(pad)
  }

  pub(super) fn virtual_pad_button(&mut self, number: u8, button: GamepadButton, pressed: bool) {
    if let Some(pad) = self.connect_virtual_pad(number) {
      self.set_pad_button(pad, button, pressed);
    }
  }

  pub(super) fn virtual_pad_stick(&mut self, number: u8, stick: Stick, x: f32, y: f32) {
    if let Some(pad) = self.connect_virtual_pad(number) {
      self.set_pad_stick(pad, stick, x, y);
    }
  }

  pub(super) fn virtual_pad_trigger(&mut self, number: u8, trigger: Trigger, value: f32) {
    if let Some(pad) = self.connect_virtual_pad(number) {
      self.pads.set_trigger(pad, trigger, value);
    }
  }

  pub(super) fn virtual_pad_disconnected(&mut self, number: u8) {
    if let Some(pad) = self.virtual_pad(number) {
      self.pads.disconnect(pad);
    }
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  use crate::core::input::tests::frame;

  // ─────────────────────────────────────────────────────────────────────────────
  // Gamepad Tests
  // ─────────────────────────────────────────────────────────────────────────────

  #[test]
  fn deadzone_filters_small_values() {
    let (x, y) = apply_deadzone(0.1, 0.05);
    assert_eq!((x, y), (0.0, 0.0));
  }

  #[test]
  fn deadzone_passes_large_values() {
    let (x, y) = apply_deadzone(1.0, 0.0);
    // Should be close to 1.0 after rescaling
    assert!((x - 1.0).abs() < 0.01);
    assert_eq!(y, 0.0);
  }

  #[test]
  fn deadzone_rescales_values() {
    // Value just above deadzone should be close to 0
    let (x, _) = apply_deadzone(STICK_DEADZONE + 0.01, 0.0);
    assert!(x > 0.0);
    assert!(x < 0.02); // Small value just above deadzone
  }

  #[test]
  fn gamepad_not_connected_by_default() {
    let input = Input::new();
    assert!(!input.gamepad_connected());
    assert!(input.gamepad_name().is_empty());
  }

  #[test]
  fn gamepad_stick_values_default_to_zero() {
    let input = Input::new();
    assert_eq!(input.left_stick(), (0.0, 0.0));
    assert_eq!(input.right_stick(), (0.0, 0.0));
    assert_eq!(input.left_trigger(), 0.0);
    assert_eq!(input.right_trigger(), 0.0);
  }

  #[test]
  fn gamepad_button_enum_conversion() {
    // Test a few button conversions
    assert_eq!(
      GamepadButton::from_gilrs(gilrs::Button::South),
      Some(GamepadButton::South)
    );
    assert_eq!(
      GamepadButton::from_gilrs(gilrs::Button::East),
      Some(GamepadButton::East)
    );
    assert_eq!(
      GamepadButton::from_gilrs(gilrs::Button::West),
      Some(GamepadButton::West)
    );
    assert_eq!(
      GamepadButton::from_gilrs(gilrs::Button::North),
      Some(GamepadButton::North)
    );
    assert_eq!(
      GamepadButton::from_gilrs(gilrs::Button::DPadUp),
      Some(GamepadButton::DPadUp)
    );
    assert_eq!(
      GamepadButton::from_gilrs(gilrs::Button::Start),
      Some(GamepadButton::Start)
    );
  }

  #[test]
  fn a_virtual_pad_button_reads_like_a_real_one() {
    let mut input = Input::new();
    frame(
      &mut input,
      vec![InputEvent::PadButton {
        button: GamepadButton::South,
        pressed: true,
      }],
    );
    assert!(input.gamepad_connected());
    assert_eq!(input.gamepad_name(), "Virtual pad");
    assert!(input.gamepad_button_pressed(GamepadButton::South));
    assert!(input.gamepad_button_down(GamepadButton::South));
    input.set_fixed_step(0);
    assert!(
      input.gamepad_button_pressed(GamepadButton::South),
      "the fixed view sees the press too"
    );
    input.end_fixed_steps(true);
    frame(
      &mut input,
      vec![InputEvent::PadButton {
        button: GamepadButton::South,
        pressed: false,
      }],
    );
    assert!(input.gamepad_button_released(GamepadButton::South));
    assert!(!input.gamepad_button_down(GamepadButton::South));
  }

  #[test]
  fn a_virtual_stick_is_deadzoned() {
    let mut input = Input::new();
    frame(
      &mut input,
      vec![InputEvent::PadStick {
        stick: Stick::Right,
        x: 0.1,
        y: 0.05,
      }],
    );
    assert_eq!(input.right_stick(), (0.0, 0.0));
    frame(
      &mut input,
      vec![InputEvent::PadStick {
        stick: Stick::Right,
        x: 1.0,
        y: 0.0,
      }],
    );
    let (x, y) = input.right_stick();
    assert!((x - 1.0).abs() < 1e-5 && y.abs() < 1e-5);
    assert_eq!(input.right_stick_raw(), (1.0, 0.0));
  }

  fn button(pad: u8, button: GamepadButton, pressed: bool) -> InputEvent {
    InputEvent::VirtualPadButton {
      pad,
      button,
      pressed,
    }
  }

  fn stick(pad: u8, x: f32, y: f32) -> InputEvent {
    InputEvent::VirtualPadStick {
      pad,
      stick: Stick::Left,
      x,
      y,
    }
  }

  #[test]
  fn every_connected_pad_is_tracked() {
    let mut input = Input::new();
    frame(
      &mut input,
      vec![
        InputEvent::VirtualPadConnected(0),
        InputEvent::VirtualPadConnected(1),
        InputEvent::VirtualPadConnected(2),
      ],
    );
    let pads: Vec<PadId> = input.pads().collect();
    assert_eq!(
      pads.iter().map(|p| p.index()).collect::<Vec<_>>(),
      [0, 1, 2]
    );
    frame(
      &mut input,
      vec![
        button(1, GamepadButton::South, true),
        stick(2, 0.0, 1.0),
        InputEvent::VirtualPadTrigger {
          pad: 2,
          trigger: Trigger::Right,
          value: 0.75,
        },
      ],
    );
    let Some(one) = input.pad(pads[1]) else {
      panic!("pad 1 is connected");
    };
    assert_eq!(one.name(), "Virtual pad 1");
    assert!(one.button_pressed(GamepadButton::South) && one.button_down(GamepadButton::South));
    assert_eq!(one.stick(Stick::Left), Vec2::ZERO);
    let Some(zero) = input.pad(pads[0]) else {
      panic!("pad 0 is connected");
    };
    assert!(
      !zero.button_down(GamepadButton::South),
      "each pad has its own buttons"
    );
    let Some(two) = input.pad(pads[2]) else {
      panic!("pad 2 is connected");
    };
    assert!((two.stick(Stick::Left).y - 1.0).abs() < 1e-5);
    assert_eq!(two.trigger(Trigger::Right), 0.75);

    // The one-shot rule holds per pad
    input.set_fixed_step(0);
    assert!(
      input
        .pad(pads[1])
        .is_some_and(|p| p.button_pressed(GamepadButton::South))
    );
    input.set_fixed_step(1);
    assert!(
      input
        .pad(pads[1])
        .is_some_and(|p| !p.button_pressed(GamepadButton::South))
    );
    assert!(
      input
        .pad(pads[1])
        .is_some_and(|p| p.button_down(GamepadButton::South))
    );
    input.end_fixed_steps(true);

    // So do consuming and blocking
    frame(&mut input, vec![button(2, GamepadButton::East, true)]);
    input.consume_gamepad_button(GamepadButton::East);
    assert!(
      input
        .pad(pads[2])
        .is_some_and(|p| !p.button_pressed(GamepadButton::East))
    );
    input.set_fixed_step(0);
    assert!(
      input
        .pad(pads[2])
        .is_some_and(|p| !p.button_pressed(GamepadButton::East)),
      "consumed from the fixed view too"
    );
    input.end_fixed_steps(true);
    input.block_all();
    assert!(
      input
        .pad(pads[1])
        .is_some_and(|p| !p.button_down(GamepadButton::South))
    );
    assert!(
      input
        .pad(pads[2])
        .is_some_and(|p| p.stick(Stick::Left) == Vec2::ZERO)
    );
    input.unblock();

    // A pad that goes releases what it held once, then reads nothing
    frame(
      &mut input,
      vec![
        InputEvent::VirtualPadDisconnected(1),
        InputEvent::VirtualPadDisconnected(2),
      ],
    );
    assert_eq!(input.pads().map(PadId::index).collect::<Vec<_>>(), [0]);
    let Some(one) = input.pad(pads[1]) else {
      panic!("a pad that went keeps its view");
    };
    assert!(!one.connected());
    assert!(one.button_released(GamepadButton::South) && !one.button_down(GamepadButton::South));
    assert!(input.gamepad_button_released(GamepadButton::South));
    assert!(!input.gamepad_button_down(GamepadButton::South));
    assert!(
      input
        .pad(pads[2])
        .is_some_and(|p| p.stick(Stick::Left) == Vec2::ZERO && p.trigger(Trigger::Right) == 0.0)
    );
    frame(&mut input, vec![]);
    assert!(
      input
        .pad(pads[1])
        .is_some_and(|p| !p.button_released(GamepadButton::South))
    );
    assert!(!input.gamepad_button_released(GamepadButton::South));
  }

  #[test]
  fn the_primary_pad_is_the_last_used() {
    let mut input = Input::new();
    assert_eq!(input.primary_pad(), None);
    frame(
      &mut input,
      vec![
        InputEvent::VirtualPadConnected(0),
        InputEvent::VirtualPadConnected(1),
      ],
    );
    let pads: Vec<PadId> = input.pads().collect();
    assert_eq!(
      input.primary_pad(),
      Some(pads[0]),
      "the first connected, until one is used"
    );
    assert_eq!(input.gamepad_name(), "Virtual pad");
    frame(&mut input, vec![button(1, GamepadButton::South, true)]);
    assert_eq!(input.primary_pad(), Some(pads[1]));
    assert_eq!(input.gamepad_name(), "Virtual pad 1");
    assert_eq!(input.last_device(), InputDevice::Gamepad);
    frame(&mut input, vec![stick(0, 0.3, 0.0)]);
    assert_eq!(
      input.primary_pad(),
      Some(pads[1]),
      "a stick under half is not a use"
    );
    frame(&mut input, vec![stick(0, 0.9, 0.0)]);
    assert_eq!(input.primary_pad(), Some(pads[0]));
    frame(&mut input, vec![InputEvent::VirtualPadDisconnected(0)]);
    assert_eq!(
      input.primary_pad(),
      Some(pads[1]),
      "the last used went: the first connected"
    );
  }

  #[test]
  fn a_second_pad_changes_nothing_for_a_one_player_game() {
    let mut input = Input::new();
    input
      .actions_mut()
      .bind("jump", [Binding::Pad(GamepadButton::South)]);
    let left = StickDirection {
      stick: Stick::Left,
      direction: Direction::Left,
    };
    frame(
      &mut input,
      vec![stick(0, -1.0, 0.0), button(0, GamepadButton::West, true)],
    );
    assert!(input.left_stick().0 < -0.99);

    frame(
      &mut input,
      vec![
        InputEvent::VirtualPadConnected(1),
        button(1, GamepadButton::South, true),
      ],
    );
    assert!(input.gamepad_button_pressed(GamepadButton::South));
    assert!(input.action_pressed("jump"));
    assert!(input.left_stick().0 < -0.99, "the stick still reads pad 0");
    assert!(input.stick_direction_down(left));
    assert!(
      input.gamepad_button_down(GamepadButton::West),
      "pad 0's held button stays held"
    );

    // Pad 1 pressing and releasing what pad 0 holds releases nothing
    frame(&mut input, vec![button(1, GamepadButton::West, true)]);
    assert!(
      !input.gamepad_button_pressed(GamepadButton::West),
      "already held"
    );
    frame(&mut input, vec![button(1, GamepadButton::West, false)]);
    assert!(input.gamepad_button_down(GamepadButton::West));
    assert!(!input.gamepad_button_released(GamepadButton::West));

    frame(&mut input, vec![stick(1, 0.3, 0.0)]);
    assert!(input.left_stick().0 < -0.99, "under half: still pad 0");
    frame(&mut input, vec![stick(1, 0.8, 0.0)]);
    assert!(input.left_stick().0 > 0.5, "past half: pad 1's stick");
  }

  #[test]
  fn a_pad_that_reconnects_keeps_its_id() {
    let mut input = Input::new();
    let (first, second, third) = ([1; 16], [2; 16], [3; 16]);
    input.gilrs_connected(3, first, "Pad A".into());
    input.gilrs_connected(4, second, "Pad B".into());
    let pads: Vec<PadId> = input.pads().collect();
    assert_eq!(pads.iter().map(|p| p.index()).collect::<Vec<_>>(), [0, 1]);
    input.gilrs_button(3, gilrs::Button::South, true);
    input.gilrs_disconnected(3);
    assert_eq!(input.pads().collect::<Vec<_>>(), [pads[1]]);

    // The same gilrs id back (Windows and Linux keep it)
    input.gilrs_connected(3, first, "Pad A".into());
    assert_eq!(input.pads().collect::<Vec<_>>(), pads);
    assert!(
      input
        .pad(pads[0])
        .is_some_and(|p| !p.button_down(GamepadButton::South))
    );

    // A new gilrs id with the same UUID (macOS numbers a reconnect anew)
    input.gilrs_disconnected(3);
    input.gilrs_connected(7, first, "Pad A".into());
    assert_eq!(input.pads().collect::<Vec<_>>(), pads);
    input.gilrs_button(7, gilrs::Button::East, true);
    assert!(
      input
        .pad(pads[0])
        .is_some_and(|p| p.button_down(GamepadButton::East))
    );

    // Another pad gets the next id
    input.gilrs_connected(8, third, "Pad C".into());
    assert_eq!(
      input.pads().map(PadId::index).collect::<Vec<_>>(),
      [0, 1, 2]
    );

    // A virtual pad comes back to its id too
    frame(&mut input, vec![InputEvent::VirtualPadConnected(2)]);
    let virtual_two = input.virtual_pad(2);
    frame(&mut input, vec![InputEvent::VirtualPadDisconnected(2)]);
    assert_eq!(input.virtual_pad(2), None);
    frame(&mut input, vec![InputEvent::VirtualPadConnected(2)]);
    assert!(virtual_two.is_some());
    assert_eq!(input.virtual_pad(2), virtual_two);
  }

  #[test]
  fn stick_directions_press_past_half_and_release_below_forty_percent() {
    let mut input = Input::new();
    let up = StickDirection {
      stick: Stick::Left,
      direction: Direction::Up,
    };
    let push = |y| InputEvent::PadStick {
      stick: Stick::Left,
      x: 0.0,
      y,
    };
    frame(&mut input, vec![push(0.45)]);
    assert!(!input.stick_direction_down(up));
    frame(&mut input, vec![push(0.7)]);
    assert!(input.stick_direction_pressed(up) && input.stick_direction_down(up));
    frame(&mut input, vec![push(0.45)]);
    assert!(
      input.stick_direction_down(up),
      "hysteresis: still down above 0.4"
    );
    assert!(!input.stick_direction_pressed(up));
    frame(&mut input, vec![push(0.3)]);
    assert!(!input.stick_direction_down(up));
    assert!(!input.action_held("ui.up"));
  }
}
