//! Players: up to four, each reading the one binding map from its own
//! devices. Player 0 has the keyboard, the mouse and every pad not assigned
//! to another player.

use super::pads::Group;
use super::*;
use crate::core::ecs::kernel::Message;

/// How many players `Input` keeps apart
pub const PLAYERS: u8 = 4;

/// A local player, 0 to 3. Player 0 (`PlayerId(0)`) has the keyboard and
/// mouse, and every pad not assigned to another player.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Default)]
pub struct PlayerId(pub u8);

impl PlayerId {
  /// The player's number: 0 for the first
  pub fn index(self) -> usize {
    usize::from(self.0)
  }
}

/// A pad pressed while `Input::join_on_press` was on and was given to the
/// next free player
#[derive(Message, Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlayerJoined {
  pub player: PlayerId,
  pub pad: PadId,
}

/// A pad disconnected: what it held is released for its player, and the
/// same pad reconnecting goes back to that player
#[derive(Message, Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlayerPadLost {
  pub player: PlayerId,
  pub pad: PadId,
}

/// `join_on_press` while it is on
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Joining {
  /// The first player a pad can join
  first: u8,
  /// Pads join players `first..players`
  players: u8,
  /// A key or mouse button was pressed while joining: player 0 is the
  /// keyboard's
  keyboard: bool,
}

/// A player change for the engine to send as a message
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PlayerEvent {
  Joined(PlayerJoined),
  PadLost(PlayerPadLost),
}

/// One player's input: the actions read from that player's devices,
/// through the same one-shot, consume and block rules as `Input`'s reads
/// (`Input::player`)
#[derive(Debug, Clone, Copy)]
pub struct PlayerInput<'a> {
  input: &'a Input,
  id: PlayerId,
}

impl<'a> PlayerInput<'a> {
  pub fn id(&self) -> PlayerId {
    self.id
  }

  /// What this player's reads cover; none for a number past the last
  fn group(&self) -> Option<Group> {
    (self.id.0 < PLAYERS).then_some(Group::Player(self.id.0))
  }

  /// Whether any binding of the action was just pressed on this player's
  /// devices (a one-shot)
  pub fn action_pressed(&self, name: &str) -> bool {
    self
      .group()
      .is_some_and(|group| self.input.action_pressed_in(name, group))
  }

  /// Whether any binding of the action is held on this player's devices
  pub fn action_held(&self, name: &str) -> bool {
    self
      .group()
      .is_some_and(|group| self.input.action_held_in(name, group))
  }

  /// Whether any binding of the action was just released on this player's
  /// devices (a one-shot)
  pub fn action_released(&self, name: &str) -> bool {
    self
      .group()
      .is_some_and(|group| self.input.action_released_in(name, group))
  }

  /// A 1D action's value on this player's devices, -1 to 1, as
  /// `Input::action_value` reads player 0's
  pub fn action_value(&self, name: &str) -> f32 {
    self
      .group()
      .map_or(0.0, |group| self.input.action_value_in(name, group))
  }

  /// A 2D action's value on this player's devices, clamped to length 1, as
  /// `Input::action_vector` reads player 0's
  pub fn action_vector(&self, name: &str) -> Vec2 {
    self
      .group()
      .map_or(Vec2::ZERO, |group| self.input.action_vector_in(name, group))
  }

  /// A 2D action on this player's devices one axis at a time, each -1 to
  /// 1 (two keys make (1, 1)), for side-view movement (`MoveBindings`)
  pub(crate) fn action_axes(&self, name: &str) -> Vec2 {
    self
      .group()
      .map_or(Vec2::ZERO, |group| self.input.action_axes_in(name, group))
  }

  /// Whether the action was pressed on this player's devices in the last
  /// `seconds` of the game clock and not consumed since, as
  /// `Input::action_pressed_within` reads player 0's
  pub fn action_pressed_within(&self, name: &str, seconds: f32) -> bool {
    self
      .group()
      .is_some_and(|group| self.input.action_pressed_within_in(name, group, seconds))
  }

  /// The connected pads this player reads, in id order (player 0's include
  /// every unassigned pad)
  pub fn pads(&self) -> impl Iterator<Item = PadId> + 'a {
    let group = self.group();
    let pads = &self.input.pads;
    pads
      .connected_ids()
      .filter(move |&pad| group.is_some_and(|group| pads.in_group(pad, group)))
  }

  /// Whether the button is held on any of this player's pads
  pub fn button_down(&self, button: GamepadButton) -> bool {
    self
      .group()
      .is_some_and(|group| self.input.pad_button_down_in(group, button))
  }

  /// Whether the button just went down on this player's pads (held on none
  /// of them before)
  pub fn button_pressed(&self, button: GamepadButton) -> bool {
    self
      .group()
      .is_some_and(|group| self.input.pad_button_pressed_in(group, button))
  }

  /// Whether the button just came up on this player's pads (held on none
  /// of them now)
  pub fn button_released(&self, button: GamepadButton) -> bool {
    self
      .group()
      .is_some_and(|group| self.input.pad_button_released_in(group, button))
  }

  /// A stick of this player's pads, deadzoned (-1..1 each axis, +y up):
  /// the pad whose stick was last used, as `Input::left_stick` chooses
  pub fn stick(&self, stick: Stick) -> Vec2 {
    self.group().map_or(Vec2::ZERO, |group| {
      Vec2::from(self.input.stick_in(group, stick, false))
    })
  }

  /// A trigger of this player's pads, 0 to 1
  pub fn trigger(&self, trigger: PadTrigger) -> f32 {
    self
      .group()
      .map_or(0.0, |group| self.input.trigger_in(group, trigger))
  }

  /// Whether a stick of this player's pads is held past the digital
  /// threshold in a direction
  pub fn stick_direction_down(&self, direction: StickDirection) -> bool {
    self
      .group()
      .is_some_and(|group| self.input.stick_direction_down_in(group, direction))
  }

  /// Whether a stick direction just went down on this player's pads (a
  /// one-shot)
  pub fn stick_direction_pressed(&self, direction: StickDirection) -> bool {
    self
      .group()
      .is_some_and(|group| self.input.stick_direction_pressed_in(group, direction))
  }

  /// Whether a stick direction just came up on this player's pads (a
  /// one-shot)
  pub fn stick_direction_released(&self, direction: StickDirection) -> bool {
    self
      .group()
      .is_some_and(|group| self.input.stick_direction_released_in(group, direction))
  }
}

/// One player's input, to consume what it read (`Input::player_mut`)
#[derive(Debug)]
pub struct PlayerInputMut<'a> {
  input: &'a mut Input,
  id: PlayerId,
}

impl PlayerInputMut<'_> {
  pub fn id(&self) -> PlayerId {
    self.id
  }

  /// This player's reads (each read below is one of them, so code that
  /// reads and then consumes needs only this view)
  pub fn reads(&self) -> PlayerInput<'_> {
    self.input.player(self.id)
  }

  /// `PlayerInput::action_pressed`
  pub fn action_pressed(&self, name: &str) -> bool {
    self.reads().action_pressed(name)
  }

  /// `PlayerInput::action_held`
  pub fn action_held(&self, name: &str) -> bool {
    self.reads().action_held(name)
  }

  /// `PlayerInput::action_released`
  pub fn action_released(&self, name: &str) -> bool {
    self.reads().action_released(name)
  }

  /// `PlayerInput::action_pressed_within`
  pub fn action_pressed_within(&self, name: &str, seconds: f32) -> bool {
    self.reads().action_pressed_within(name, seconds)
  }

  /// `PlayerInput::action_value`
  pub fn action_value(&self, name: &str) -> f32 {
    self.reads().action_value(name)
  }

  /// `PlayerInput::action_vector`
  pub fn action_vector(&self, name: &str) -> Vec2 {
    self.reads().action_vector(name)
  }

  /// Take the action's press from this player, as `Input::consume_action`
  /// takes player 0's: other players keep theirs
  pub fn consume_action(&mut self, name: &str) {
    self.input.consume_action_of(name, self.id.index());
  }

  /// Rumble every connected pad assigned to this player, as
  /// `Input::rumble` rumbles one. Player 0 with no pad assigned rumbles its
  /// last used pad (else its first), not every unassigned pad, so a second
  /// pad lying on the desk in a one-player game stays still
  pub fn rumble(&mut self, rumble: Rumble) {
    if self.id.0 < PLAYERS {
      self.input.rumble_group(Group::Player(self.id.0), rumble);
    }
  }
}

impl Input {
  /// One player's input, to consume what it read. A number past the last
  /// player consumes nothing.
  pub fn player_mut(&mut self, id: PlayerId) -> PlayerInputMut<'_> {
    PlayerInputMut { input: self, id }
  }

  /// One player's input. A number past the last player reads nothing.
  pub fn player(&self, id: PlayerId) -> PlayerInput<'_> {
    PlayerInput { input: self, id }
  }

  /// Give a pad to a player: its input reaches that player only, and it
  /// comes back to that player when it reconnects. What the pad holds is
  /// released once for its old player and held, without a press, for the
  /// new one. A player past the last, or a pad never seen, is ignored.
  pub fn assign_pad(&mut self, pad: PadId, player: PlayerId) {
    if player.0 >= PLAYERS {
      crate::warn_once!(
        "assign_pad: player {} ignored: there are players 0 to {}",
        player.0,
        PLAYERS - 1
      );
      return;
    }
    self.pads.assign(pad, Some(player.0));
  }

  /// Take a pad back from its player: it is player 0's again, as every
  /// unassigned pad is
  pub fn unassign_pad(&mut self, pad: PadId) {
    self.pads.assign(pad, None);
  }

  /// The player a pad's input reaches: the one it is assigned to, else
  /// player 0
  pub fn player_of(&self, pad: PadId) -> PlayerId {
    PlayerId(self.pads.player_of(pad))
  }

  /// Let players join: from now on the first button press on an
  /// unassigned pad assigns it to the next free player of the first
  /// `players` and sends `PlayerJoined`. A free player is one with no pad
  /// assigned; player 0 is free too until a key or mouse button is pressed
  /// while joining, which keeps player 0 for the keyboard and mouse. So with
  /// pads alone the first pad pressed is player 0's, and after a key press
  /// pads join from player 1. The joining press presses nothing: it reads as
  /// held, without a press, for the new player and for the UI. Once every
  /// player is taken (a full lobby), another pad's press joins no one and the
  /// pad stays unassigned, so player 0's, with no message. Sticks and
  /// triggers never join. `players` is clamped to 1..=4.
  pub fn join_on_press(&mut self, players: u8) {
    self.join_on_press_from(PlayerId(0), players);
  }

  /// `join_on_press` with joining starting at `first` (a game that keeps
  /// player 0 for the keyboard joins pads from `PlayerId(1)`): pads join
  /// players `first` up to `players - 1`. Calling it again while joining
  /// keeps whether the keyboard has claimed player 0.
  pub fn join_on_press_from(&mut self, first: PlayerId, players: u8) {
    let keyboard = self.joining.is_some_and(|joining| joining.keyboard);
    self.joining = Some(Joining {
      first: first.0,
      players: players.clamp(1, PLAYERS),
      keyboard,
    });
  }

  /// Stop assigning pads on their first press
  pub fn stop_joining(&mut self) {
    self.joining = None;
  }

  /// Whether `join_on_press` is on
  pub fn is_joining(&self) -> bool {
    self.joining.is_some()
  }

  /// A key or mouse press while joining keeps player 0 for the keyboard
  pub(super) fn keyboard_used(&mut self) {
    if let Some(joining) = &mut self.joining {
      joining.keyboard = true;
    }
  }

  /// A press on `pad`: while joining, an unassigned pad joins the next free
  /// player; true when it joined (the press is then held, not pressed)
  pub(super) fn join_with(&mut self, pad: PadId) -> bool {
    let Some(joining) = self.joining else {
      return false;
    };
    if self.pads.owner(pad).is_some() || !self.pads.is_connected(pad) {
      return false;
    }
    let free = |player: u8| !self.pads.has_owner(player) && !(player == 0 && joining.keyboard);
    let Some(player) = (joining.first..joining.players).find(|&player| free(player)) else {
      return false;
    };
    self.pads.assign(pad, Some(player));
    self.player_events.push(PlayerEvent::Joined(PlayerJoined {
      player: PlayerId(player),
      pad,
    }));
    true
  }

  /// A pad went: its player hears of it
  pub(super) fn pad_lost(&mut self, pad: PadId) {
    self.player_events.push(PlayerEvent::PadLost(PlayerPadLost {
      player: self.player_of(pad),
      pad,
    }));
  }

  /// The player changes since the last call, for the engine to send
  pub(crate) fn drain_player_events(&mut self) -> impl Iterator<Item = PlayerEvent> + '_ {
    self.player_events.drain(..)
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  use crate::core::ecs::kernel::{Messages, Schedule, ScheduleLabel, World};
  use crate::core::input::tests::frame;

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

  fn key(key: KeyCode, pressed: bool) -> InputEvent {
    InputEvent::Key { key, pressed }
  }

  fn bound() -> Input {
    let mut input = Input::new();
    input
      .actions_mut()
      .bind(
        "jump",
        [
          Binding::Key(KeyCode::Space),
          Binding::Pad(GamepadButton::South),
        ],
      )
      .bind("fire", [Binding::Mouse(MouseButton::Left)])
      .bind(
        "left",
        [Binding::Stick(StickDirection {
          stick: Stick::Left,
          direction: Direction::Left,
        })],
      );
    input
  }

  #[test]
  fn player_zero_owns_keyboard_mouse_and_unassigned_pads() {
    let mut input = bound();
    frame(
      &mut input,
      vec![
        InputEvent::VirtualPadConnected(0),
        InputEvent::VirtualPadConnected(1),
        key(KeyCode::Space, true),
        InputEvent::MouseButton {
          button: MouseButton::Left,
          pressed: true,
        },
      ],
    );
    let pads: Vec<PadId> = input.pads().collect();
    assert!(input.player(PlayerId(0)).action_pressed("jump"));
    assert!(input.player(PlayerId(0)).action_pressed("fire"));
    for other in [PlayerId(1), PlayerId(2), PlayerId(3)] {
      let player = input.player(other);
      assert!(!player.action_pressed("jump") && !player.action_held("jump"));
      assert!(!player.action_pressed("fire"));
    }
    frame(
      &mut input,
      vec![
        key(KeyCode::Space, false),
        button(1, GamepadButton::South, true),
      ],
    );
    assert_eq!(input.player_of(pads[1]), PlayerId(0));
    assert!(input.player(PlayerId(0)).action_pressed("jump"));
    assert!(input.action_pressed("jump"), "player 0's reads are Input's");
    assert!(!input.player(PlayerId(1)).action_pressed("jump"));
    assert_eq!(
      input.player(PlayerId(0)).pads().collect::<Vec<_>>(),
      pads,
      "every unassigned pad"
    );
    assert_eq!(input.player(PlayerId(1)).pads().count(), 0);
    assert!(
      !input.player(PlayerId(7)).action_held("jump"),
      "a player past the last reads nothing"
    );
  }

  #[test]
  fn a_player_reads_its_stick_directions_and_its_mutable_view_reads_too() {
    let mut input = bound();
    frame(
      &mut input,
      vec![
        InputEvent::VirtualPadConnected(0),
        InputEvent::VirtualPadConnected(1),
      ],
    );
    let pads: Vec<PadId> = input.pads().collect();
    input.assign_pad(pads[1], PlayerId(1));
    frame(
      &mut input,
      vec![button(1, GamepadButton::South, true), stick(1, -1.0, 0.0)],
    );
    let left = StickDirection {
      stick: Stick::Left,
      direction: Direction::Left,
    };
    let two = input.player(PlayerId(1));
    assert!(two.stick_direction_down(left) && two.stick_direction_pressed(left));
    assert!(!input.player(PlayerId(0)).stick_direction_down(left));
    // Read and consume through one borrow
    let mut two = input.player_mut(PlayerId(1));
    assert!(two.action_pressed("jump") && two.action_pressed_within("jump", 1.0));
    two.consume_action("jump");
    assert!(!two.action_pressed("jump") && two.action_held("jump"));
    assert!(two.action_value("left").abs() > 0.99);
    assert!(two.action_vector("left").length() > 0.99);
    frame(&mut input, vec![stick(1, 0.0, 0.0)]);
    assert!(input.player(PlayerId(1)).stick_direction_released(left));
    assert!(input.player_mut(PlayerId(1)).action_released("left"));
  }

  #[test]
  fn an_assigned_pad_drives_only_its_player() {
    let mut input = bound();
    frame(
      &mut input,
      vec![
        InputEvent::VirtualPadConnected(0),
        InputEvent::VirtualPadConnected(1),
      ],
    );
    let pads: Vec<PadId> = input.pads().collect();
    input.assign_pad(pads[1], PlayerId(1));
    assert_eq!(input.player_of(pads[1]), PlayerId(1));
    frame(
      &mut input,
      vec![button(1, GamepadButton::South, true), stick(1, -1.0, 0.0)],
    );
    let two = input.player(PlayerId(1));
    assert!(two.action_pressed("jump") && two.action_held("jump"));
    assert!(two.action_held("left"));
    assert!(two.button_pressed(GamepadButton::South));
    assert!(two.stick(Stick::Left).x < -0.99);
    assert_eq!(two.pads().collect::<Vec<_>>(), [pads[1]]);
    assert!(!input.action_pressed("jump") && !input.action_held("jump"));
    assert!(!input.action_held("left"));
    assert!(!input.gamepad_button_down(GamepadButton::South));
    assert_eq!(input.left_stick(), (0.0, 0.0), "player 0's pad rests");
    assert_eq!(
      input.player(PlayerId(0)).pads().collect::<Vec<_>>(),
      [pads[0]]
    );

    // The one-shot rule holds per player
    input.set_fixed_step(0);
    assert!(input.player(PlayerId(1)).action_pressed("jump"));
    input.set_fixed_step(1);
    assert!(!input.player(PlayerId(1)).action_pressed("jump"));
    assert!(input.player(PlayerId(1)).action_held("jump"));
    input.end_fixed_steps(true);

    // Player 0's pad presses for player 0 alone
    frame(&mut input, vec![button(0, GamepadButton::South, true)]);
    assert!(input.action_pressed("jump"));
    assert!(
      !input.player(PlayerId(1)).action_pressed("jump"),
      "player 1 still holds it: no second press"
    );

    // Unassigned mid-press: released once for player 1, held for player 0
    input.unassign_pad(pads[1]);
    assert!(input.player(PlayerId(1)).action_released("jump"));
    assert!(!input.player(PlayerId(1)).action_held("jump"));
    frame(&mut input, vec![]);
    assert!(!input.player(PlayerId(1)).action_released("jump"));
    assert!(input.action_held("left") && !input.action_pressed("left"));
    frame(&mut input, vec![button(0, GamepadButton::South, false)]);
    assert!(input.action_held("jump"), "pad 1 still holds South");
    frame(&mut input, vec![button(1, GamepadButton::South, false)]);
    assert!(input.action_released("jump"));
  }

  #[test]
  fn a_pad_assigned_in_a_fixed_step_releases_for_the_next_step_once() {
    let mut input = bound();
    frame(
      &mut input,
      vec![
        InputEvent::VirtualPadConnected(0),
        InputEvent::VirtualPadConnected(1),
      ],
    );
    let pads: Vec<PadId> = input.pads().collect();
    frame(&mut input, vec![button(1, GamepadButton::South, true)]);
    frame(&mut input, vec![]);
    let mut seen = Vec::new();
    for step in 0..3 {
      input.set_fixed_step(step);
      if step == 1 {
        input.assign_pad(pads[1], PlayerId(1));
      }
      seen.push((
        input.action_released("jump"),
        input.gamepad_button_released(GamepadButton::South),
      ));
    }
    input.end_fixed_steps(true);
    assert_eq!(seen, [(false, false), (false, false), (true, true)]);
    assert!(!input.action_released("jump"), "the frame view: next frame");
    frame(&mut input, vec![]);
    assert!(input.action_released("jump"));
    assert!(input.gamepad_button_released(GamepadButton::South));
    input.set_fixed_step(0);
    assert!(!input.action_released("jump"), "step 2 saw it");
    input.end_fixed_steps(true);
    frame(&mut input, vec![]);
    assert!(!input.action_released("jump"), "once");
    assert!(input.player(PlayerId(1)).action_held("jump"));
  }

  #[derive(ScheduleLabel, Debug, Clone, Copy, PartialEq, Eq, Hash)]
  struct First;

  /// A world with `input` and the engine's player messages, and its
  /// `First` running the engine's input publishing
  fn world(input: Input) -> (World, Schedule) {
    let mut world = World::new();
    crate::core::messages::register_engine_messages(&mut world);
    world.insert_resource(input);
    let mut first = Schedule::new(First);
    first.add_systems(crate::core::engine::publish_input_system);
    (world, first)
  }

  fn step(world: &mut World, first: &mut Schedule, events: Vec<InputEvent>) {
    for event in events {
      world.resource_mut::<Input>().queue(event);
    }
    first.run(world);
  }

  fn joined(world: &mut World) -> Vec<PlayerJoined> {
    world
      .resource_mut::<Messages<PlayerJoined>>()
      .drain()
      .collect()
  }

  #[test]
  fn join_on_press_assigns_the_next_free_player_and_says_so() {
    let mut input = bound();
    input.join_on_press(3);
    let (mut world, mut first) = world(input);
    step(
      &mut world,
      &mut first,
      (0..4).map(InputEvent::VirtualPadConnected).collect(),
    );
    let pads: Vec<PadId> = world.resource::<Input>().pads().collect();
    assert!(joined(&mut world).is_empty(), "connecting joins no one");

    step(&mut world, &mut first, vec![stick(2, 1.0, 0.0)]);
    assert!(joined(&mut world).is_empty(), "a stick joins no one");

    step(
      &mut world,
      &mut first,
      vec![button(2, GamepadButton::South, true)],
    );
    assert_eq!(
      joined(&mut world),
      [PlayerJoined {
        player: PlayerId(0),
        pad: pads[2],
      }]
    );
    let input = world.resource::<Input>();
    assert_eq!(
      input.player_of(pads[2]),
      PlayerId(0),
      "pads alone: the first pad is player 0's"
    );
    assert!(
      !input.action_pressed("jump") && input.action_held("jump"),
      "the joining press is held, not pressed"
    );

    step(
      &mut world,
      &mut first,
      vec![button(2, GamepadButton::South, false)],
    );
    step(
      &mut world,
      &mut first,
      vec![button(2, GamepadButton::South, true)],
    );
    assert!(joined(&mut world).is_empty(), "a pad joins once");

    step(
      &mut world,
      &mut first,
      vec![button(0, GamepadButton::East, true)],
    );
    step(
      &mut world,
      &mut first,
      vec![button(3, GamepadButton::South, true)],
    );
    assert_eq!(
      joined(&mut world),
      [
        PlayerJoined {
          player: PlayerId(1),
          pad: pads[0],
        },
        PlayerJoined {
          player: PlayerId(2),
          pad: pads[3],
        },
      ]
    );
    let input = world.resource::<Input>();
    assert!(input.player(PlayerId(2)).action_held("jump"));
    assert!(!input.player(PlayerId(2)).action_pressed("jump"));
    assert!(!input.action_pressed("jump"), "player 0 did not press");

    // A full lobby: the fourth pad joins no one and stays player 0's
    step(
      &mut world,
      &mut first,
      vec![button(1, GamepadButton::North, true)],
    );
    assert!(joined(&mut world).is_empty());
    let input = world.resource::<Input>();
    assert_eq!(input.player_of(pads[1]), PlayerId(0));
    assert!(input.gamepad_button_pressed(GamepadButton::North));
    assert!(input.player(PlayerId(3)).pads().next().is_none());

    // Not joining: a new pad's press joins no one
    world.resource_mut::<Input>().stop_joining();
    world.resource_mut::<Input>().unassign_pad(pads[3]);
    step(
      &mut world,
      &mut first,
      vec![button(3, GamepadButton::North, true)],
    );
    assert!(joined(&mut world).is_empty());
    assert_eq!(world.resource::<Input>().player_of(pads[3]), PlayerId(0));
  }

  #[test]
  fn while_joining_a_key_press_keeps_player_zero_for_the_keyboard() {
    let mut input = bound();
    input.join_on_press(2);
    frame(
      &mut input,
      vec![
        InputEvent::VirtualPadConnected(0),
        key(KeyCode::Space, true),
      ],
    );
    assert!(input.action_pressed("jump"), "the keyboard player jumps");
    frame(&mut input, vec![key(KeyCode::Space, false)]);
    let pads: Vec<PadId> = input.pads().collect();
    frame(&mut input, vec![button(0, GamepadButton::South, true)]);
    assert_eq!(input.player_of(pads[0]), PlayerId(1));
    assert!(
      !input.action_pressed("jump") && !input.action_held("jump"),
      "the keyboard player never sees the pad's press"
    );
    assert!(input.player(PlayerId(1)).action_held("jump"));
    assert_eq!(
      input.drain_player_events().collect::<Vec<_>>(),
      [PlayerEvent::Joined(PlayerJoined {
        player: PlayerId(1),
        pad: pads[0],
      })]
    );
  }

  #[test]
  fn the_keyboard_s_claim_does_not_hang_on_event_order_or_a_held_key() {
    // A pad press before a key press in one frame's events: the keyboard
    // still keeps player 0
    let mut input = bound();
    frame(&mut input, vec![InputEvent::VirtualPadConnected(0)]);
    input.join_on_press(2);
    frame(
      &mut input,
      vec![
        button(0, GamepadButton::South, true),
        key(KeyCode::Space, true),
      ],
    );
    let pads: Vec<PadId> = input.pads().collect();
    assert_eq!(input.player_of(pads[0]), PlayerId(1));

    // A key held from before joining began repeats: no claim, so the
    // first pad is player 0's
    let mut input = bound();
    frame(&mut input, vec![key(KeyCode::KeyW, true)]);
    input.join_on_press(2);
    frame(&mut input, vec![key(KeyCode::KeyW, true)]);
    frame(&mut input, vec![button(0, GamepadButton::South, true)]);
    let pads: Vec<PadId> = input.pads().collect();
    assert_eq!(input.player_of(pads[0]), PlayerId(0));
  }

  #[test]
  fn stop_joining_forgets_the_keyboard_s_claim_and_joining_again_keeps_it() {
    let mut input = bound();
    input.join_on_press(3);
    frame(&mut input, vec![key(KeyCode::Space, true)]);
    // A game calling join_on_press every frame keeps the claim
    input.join_on_press(3);
    frame(&mut input, vec![button(0, GamepadButton::South, true)]);
    let pads: Vec<PadId> = input.pads().collect();
    assert_eq!(input.player_of(pads[0]), PlayerId(1));
    // Stopped and started again: the claim is gone, and player 0 is free
    input.stop_joining();
    input.join_on_press(3);
    frame(&mut input, vec![button(1, GamepadButton::South, true)]);
    let pads: Vec<PadId> = input.pads().collect();
    assert_eq!(input.player_of(pads[1]), PlayerId(0));
  }

  #[test]
  fn join_on_press_from_starts_at_its_first_player() {
    let mut input = bound();
    input.join_on_press_from(PlayerId(1), 3);
    frame(&mut input, vec![button(0, GamepadButton::South, true)]);
    frame(&mut input, vec![button(1, GamepadButton::South, true)]);
    frame(&mut input, vec![button(2, GamepadButton::South, true)]);
    let pads: Vec<PadId> = input.pads().collect();
    assert_eq!(
      pads
        .iter()
        .map(|&pad| input.player_of(pad))
        .collect::<Vec<_>>(),
      [PlayerId(1), PlayerId(2), PlayerId(0)],
      "players 1 and 2 join; the lobby is full, so the third pad stays player 0's"
    );
    assert_eq!(
      input.player(PlayerId(0)).pads().collect::<Vec<_>>(),
      [pads[2]]
    );
  }

  #[test]
  fn a_joining_press_neither_acts_nor_confirms() {
    let mut input = bound();
    input.join_on_press(2);
    frame(&mut input, vec![button(0, GamepadButton::South, true)]);
    let pads: Vec<PadId> = input.pads().collect();
    assert_eq!(input.player_of(pads[0]), PlayerId(0));
    let one = input.player(PlayerId(0));
    assert!(!one.action_pressed("jump") && one.action_held("jump"));
    assert!(!one.button_pressed(GamepadButton::South));
    assert!(
      !input.ui_action_pressed("ui.confirm"),
      "the UI sees no press"
    );
    assert!(input.pad(pads[0]).is_some_and(
      |pad| !pad.button_pressed(GamepadButton::South) && pad.button_down(GamepadButton::South)
    ));
    input.set_fixed_step(0);
    assert!(!input.action_pressed("jump"), "nor the fixed view");
    input.end_fixed_steps(true);
    frame(&mut input, vec![button(0, GamepadButton::South, false)]);
    assert!(
      input.action_released("jump"),
      "its release is a plain release"
    );
    frame(&mut input, vec![button(0, GamepadButton::South, true)]);
    assert!(input.action_pressed("jump") && input.ui_action_pressed("ui.confirm"));
  }

  #[test]
  fn an_unplugged_pad_releases_what_it_held_and_comes_back_to_its_player() {
    let (mut world, mut first) = world(bound());
    let lost = |world: &mut World| -> Vec<PlayerPadLost> {
      world
        .resource_mut::<Messages<PlayerPadLost>>()
        .drain()
        .collect()
    };
    step(
      &mut world,
      &mut first,
      vec![
        InputEvent::VirtualPadConnected(0),
        InputEvent::VirtualPadConnected(1),
      ],
    );
    let pads: Vec<PadId> = world.resource::<Input>().pads().collect();
    world
      .resource_mut::<Input>()
      .assign_pad(pads[1], PlayerId(1));
    step(
      &mut world,
      &mut first,
      vec![
        button(1, GamepadButton::South, true),
        button(0, GamepadButton::South, true),
        stick(1, -1.0, 0.0),
      ],
    );
    let two = world.resource::<Input>().player(PlayerId(1));
    assert!(two.action_held("jump") && two.action_held("left"));

    step(
      &mut world,
      &mut first,
      vec![InputEvent::VirtualPadDisconnected(1)],
    );
    assert_eq!(
      lost(&mut world),
      [PlayerPadLost {
        player: PlayerId(1),
        pad: pads[1],
      }]
    );
    let input = world.resource::<Input>();
    let two = input.player(PlayerId(1));
    assert!(two.action_released("jump") && !two.action_held("jump"));
    assert!(two.action_released("left") && !two.action_held("left"));
    assert_eq!(two.stick(Stick::Left), Vec2::ZERO);
    assert_eq!(two.pads().count(), 0);
    assert!(
      input.action_held("jump") && !input.action_released("jump"),
      "player 0's pad still holds South"
    );
    assert!(!input.action_released("left"), "player 0 never held left");
    step(&mut world, &mut first, vec![]);
    assert!(
      !world
        .resource::<Input>()
        .player(PlayerId(1))
        .action_released("jump"),
      "released once"
    );

    // The same pad back: player 1's again
    step(
      &mut world,
      &mut first,
      vec![
        InputEvent::VirtualPadConnected(1),
        button(1, GamepadButton::North, true),
      ],
    );
    let input = world.resource::<Input>();
    assert_eq!(input.pads().collect::<Vec<_>>(), pads);
    assert_eq!(input.player_of(pads[1]), PlayerId(1));
    assert!(
      input
        .player(PlayerId(1))
        .button_pressed(GamepadButton::North)
    );
    assert!(!input.gamepad_button_pressed(GamepadButton::North));
    assert!(lost(&mut world).is_empty());
  }
}
