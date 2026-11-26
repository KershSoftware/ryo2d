//! Movement input: `MoveIntent`, which every preset reads, and
//! `MoveBindings`, which fills it from a player's named actions.

use std::borrow::Cow;

use crate::core::ecs::{Component, DetectChangesMut, Query, Res, Vec2};
use crate::core::input::{Input, PlayerId};

/// The action names `MoveBindings` reads by default, bound by the engine
/// (`Input::new`)
const MOVE: &str = "move";
const JUMP: &str = "jump";
const DASH: &str = "dash";

/// What a character wants to do this step. The movement presets read it;
/// `MoveBindings` fills it from input, an AI or networking can write it
/// instead.
#[derive(Component, Debug, Clone, Copy, Default, PartialEq)]
pub struct MoveIntent {
  /// Where to move, -1 to 1 per axis (+Y down), analog from sticks. The
  /// top-down preset clamps it to length 1 (`clamped_direction`), the
  /// platformer each axis to -1..1 (`clamped_axes`), and a non-finite value
  /// reads as zero.
  pub direction: Vec2,
  /// Jump is held (a jump released early is cut short)
  pub jump_held: bool,
  /// Jump was pressed; the presets act on it and clear it
  pub jump_pressed: bool,
  /// Dash was pressed; the presets act on it and clear it
  pub dash_pressed: bool,
}

impl MoveIntent {
  /// The direction clamped to length 1; zero when it is not finite. For
  /// movement in any direction, where a diagonal must be no faster.
  pub fn clamped_direction(&self) -> Vec2 {
    if self.direction.is_finite() {
      self.direction.clamp_length_max(1.0)
    } else {
      Vec2::ZERO
    }
  }

  /// Each axis of the direction clamped to -1..1 on its own; an axis that is
  /// not finite is zero. For side-view movement, where up or down held while
  /// running must not slow the run.
  pub fn clamped_axes(&self) -> Vec2 {
    let axis = |value: f32| {
      if value.is_finite() {
        value.clamp(-1.0, 1.0)
      } else {
        0.0
      }
    };
    Vec2::new(axis(self.direction.x), axis(self.direction.y))
  }
}

/// Fill the entity's `MoveIntent` from one player's actions every fixed
/// step: a 2D action moves (`move`), and two plain actions jump (`jump`)
/// and dash (`dash`). Reading actions, the character follows the game's
/// bindings, the player's rebinds and their saved overrides.
///
/// The engine binds `move` (WASD, the arrows, the D-pad and the left
/// stick), `jump` (Space, South) and `dash` (either Shift, West) in the game
/// group from the start, beside the UI's actions, so a settings screen lists
/// and rebinds them before any character exists. A game binding them
/// replaces those defaults, and a player's saved override of one applies
/// either way. A press is seen in the first fixed step after it, once, even
/// in a frame that runs no fixed step (`Input`'s fixed view); the hold is
/// read in every step.
#[derive(Component, Debug, Clone, PartialEq)]
#[non_exhaustive]
#[require(MoveIntent)]
pub struct MoveBindings {
  /// Whose devices it reads (player 0: the keyboard, the mouse and every
  /// unassigned pad)
  pub player: PlayerId,
  /// A 2D action (`Actions::bind_vector`); each axis is read on its own,
  /// so two keys held make a full diagonal (the presets clamp it)
  pub move_action: Cow<'static, str>,
  pub jump: Cow<'static, str>,
  pub dash: Cow<'static, str>,
}

impl Default for MoveBindings {
  /// Player 0's `move`, `jump` and `dash`
  fn default() -> Self {
    MoveBindings::for_player(PlayerId(0))
  }
}

impl MoveBindings {
  /// `move`, `jump` and `dash` read from `player`'s devices
  pub fn for_player(player: PlayerId) -> Self {
    MoveBindings {
      player,
      move_action: Cow::Borrowed(MOVE),
      jump: Cow::Borrowed(JUMP),
      dash: Cow::Borrowed(DASH),
    }
  }

  /// Read other actions: `move_action` a 2D action, `jump` and `dash`
  /// plain ones, which the game binds (the engine binds only `move`,
  /// `jump` and `dash`).
  pub fn with_actions(
    mut self,
    move_action: impl Into<Cow<'static, str>>,
    jump: impl Into<Cow<'static, str>>,
    dash: impl Into<Cow<'static, str>>,
  ) -> Self {
    self.move_action = move_action.into();
    self.jump = jump.into();
    self.dash = dash.into();
    self
  }
}

/// `FixedSet::Movement`: fill every bound `MoveIntent` from this step's
/// input.
pub fn read_move_bindings(input: Res<Input>, mut bound: Query<(&MoveBindings, &mut MoveIntent)>) {
  for (bindings, mut intent) in &mut bound {
    let player = input.player(bindings.player);
    // Actions report +Y up; the world is +Y down
    let axes = player.action_axes(&bindings.move_action);
    intent.set_if_neq(MoveIntent {
      direction: Vec2::new(axes.x, -axes.y),
      jump_held: player.action_held(&bindings.jump),
      jump_pressed: player.action_pressed(&bindings.jump),
      dash_pressed: player.action_pressed(&bindings.dash),
    });
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  use crate::core::ecs::World;
  use crate::core::input::{Binding, InputEvent};
  use crate::core::systems::test_util::run;
  use winit::keyboard::KeyCode;

  fn bound(world: &mut World) -> crate::core::ecs::Entity {
    world.spawn(MoveBindings::default()).id()
  }

  fn press(world: &mut World, key: KeyCode) {
    world
      .resource_mut::<Input>()
      .queue(InputEvent::Key { key, pressed: true });
  }

  fn intent(world: &World, e: crate::core::ecs::Entity) -> MoveIntent {
    *world.get::<MoveIntent>(e).unwrap()
  }

  fn world() -> World {
    let mut world = World::new();
    world.insert_resource(Input::new());
    world
  }

  #[test]
  fn wasd_and_arrows_move() {
    let mut world = world();
    let e = bound(&mut world);
    press(&mut world, KeyCode::KeyD);
    press(&mut world, KeyCode::ArrowUp);
    world.resource_mut::<Input>().begin_frame();
    world.resource_mut::<Input>().set_fixed_step(0);
    run(&mut world, read_move_bindings);
    assert_eq!(intent(&world, e).direction, Vec2::new(1.0, -1.0));
  }

  #[test]
  fn a_press_shows_in_one_fixed_step_and_the_hold_in_every_one() {
    let mut world = world();
    let e = bound(&mut world);
    press(&mut world, KeyCode::Space);
    world.resource_mut::<Input>().begin_frame();
    world.resource_mut::<Input>().set_fixed_step(0);
    run(&mut world, read_move_bindings);
    assert!(intent(&world, e).jump_pressed && intent(&world, e).jump_held);
    world.resource_mut::<Input>().set_fixed_step(1);
    run(&mut world, read_move_bindings);
    assert!(!intent(&world, e).jump_pressed && intent(&world, e).jump_held);
  }

  #[test]
  fn a_press_in_a_frame_without_a_fixed_step_reaches_the_next_one() {
    let mut world = world();
    let e = bound(&mut world);
    press(&mut world, KeyCode::ShiftLeft);
    world.resource_mut::<Input>().begin_frame();
    world.resource_mut::<Input>().end_fixed_steps(false);
    world.resource_mut::<Input>().begin_frame();
    world.resource_mut::<Input>().set_fixed_step(0);
    run(&mut world, read_move_bindings);
    assert!(intent(&world, e).dash_pressed);
  }

  #[test]
  fn rebound_keys_replace_the_defaults() {
    let mut world = world();
    world
      .resource_mut::<Input>()
      .actions_mut()
      .bind("jump", [Binding::Key(KeyCode::KeyK)]);
    let e = world.spawn(MoveBindings::default()).id();
    press(&mut world, KeyCode::Space);
    world.resource_mut::<Input>().begin_frame();
    world.resource_mut::<Input>().set_fixed_step(0);
    run(&mut world, read_move_bindings);
    assert!(!intent(&world, e).jump_pressed, "Space no longer jumps");
    world.resource_mut::<Input>().end_fixed_steps(true);
    press(&mut world, KeyCode::KeyK);
    world.resource_mut::<Input>().begin_frame();
    world.resource_mut::<Input>().set_fixed_step(0);
    run(&mut world, read_move_bindings);
    assert!(intent(&world, e).jump_pressed, "K does");
  }

  /// Platformer characters on a floor, played a frame (one fixed step at
  /// 60 Hz, the game clock with it) at a time
  struct Play {
    world: World,
    schedules: crate::core::schedule::EngineSchedules,
    frames: u32,
  }

  impl Play {
    fn new() -> Play {
      let (mut world, schedules) = crate::core::gameplay::test_util::world(60);
      crate::core::gameplay::test_util::floor(&mut world, 100.0);
      Play {
        world,
        schedules,
        frames: 0,
      }
    }

    fn character(&mut self, x: f32, bindings: MoveBindings) -> crate::core::ecs::Entity {
      let e = crate::core::gameplay::test_util::player(&mut self.world, x, 79.0);
      self.world.entity_mut(e).insert((
        crate::core::gameplay::PlatformerMovement::default(),
        bindings,
      ));
      e
    }

    fn input(&mut self) -> crate::core::ecs::Mut<'_, Input> {
      self.world.resource_mut::<Input>()
    }

    fn frame(&mut self, events: impl IntoIterator<Item = InputEvent>) {
      let clock = f64::from(self.frames) / 60.0;
      self.frames += 1;
      let mut input = self.input();
      for event in events {
        input.queue(event);
      }
      input.begin_frame();
      input.set_clock(clock, false);
      input.set_fixed_step(0);
      crate::core::gameplay::test_util::run(&mut self.world, &mut self.schedules, 1);
      self.input().end_fixed_steps(true);
    }

    fn frames(&mut self, n: usize) {
      for _ in 0..n {
        self.frame([]);
      }
    }

    fn velocity(&self, e: crate::core::ecs::Entity) -> Vec2 {
      self
        .world
        .get::<crate::core::ecs::Velocity>(e)
        .map_or(Vec2::ZERO, |v| v.as_vec2())
    }

    fn rising(&self, e: crate::core::ecs::Entity) -> bool {
      self.velocity(e).y < -1.0
    }
  }

  fn key(key: KeyCode, pressed: bool) -> InputEvent {
    InputEvent::Key { key, pressed }
  }

  /// The game's `move`: I, K, J and L
  fn ijkl() -> crate::core::input::VectorBinding {
    crate::core::input::VectorBinding::keys(
      KeyCode::KeyI,
      KeyCode::KeyK,
      KeyCode::KeyJ,
      KeyCode::KeyL,
    )
  }

  /// Whether holding `held` runs the character right (and letting go stops it)
  fn runs_right(play: &mut Play, e: crate::core::ecs::Entity, held: KeyCode) -> bool {
    play.frame([key(held, true)]);
    play.frames(10);
    let speed = play.velocity(e).x;
    play.frame([key(held, false)]);
    play.frames(20);
    speed > 100.0
  }

  #[test]
  fn a_rebound_jump_moves_the_character() {
    let mut play = Play::new();
    let e = play.character(0.0, MoveBindings::default());
    play.frames(30);
    play
      .input()
      .actions_mut()
      .rebind("jump", 0, Binding::Key(KeyCode::KeyK));
    play.frame([key(KeyCode::Space, true)]);
    play.frame([]);
    assert!(!play.rising(e), "Space no longer jumps");
    play.frame([key(KeyCode::Space, false)]);
    play.frames(30);
    play.frame([key(KeyCode::KeyK, true)]);
    play.frame([]);
    assert!(play.rising(e), "K does");
  }

  #[test]
  fn a_game_s_own_move_binding_replaces_the_default() {
    // Bound before any character reads it: the engine's default never is
    let mut play = Play::new();
    play.input().actions_mut().bind_vector("move", ijkl());
    let e = play.character(0.0, MoveBindings::default());
    play.frames(30);
    assert!(
      !runs_right(&mut play, e, KeyCode::KeyD),
      "D is not the game's"
    );
    assert!(runs_right(&mut play, e, KeyCode::KeyL));

    // Bound after the engine's default: it replaces it
    let mut play = Play::new();
    let e = play.character(0.0, MoveBindings::default());
    play.frames(30);
    assert!(
      runs_right(&mut play, e, KeyCode::KeyD),
      "the engine's default"
    );
    play.input().actions_mut().bind_vector("move", ijkl());
    assert!(!runs_right(&mut play, e, KeyCode::KeyD), "replaced");
    assert!(runs_right(&mut play, e, KeyCode::KeyL));
  }

  #[test]
  fn a_title_screen_can_rebind_jump_before_any_character_exists() {
    let mut play = Play::new();
    let names: Vec<String> = play.input().actions().names().map(str::to_string).collect();
    for name in [
      "move",
      "move/up",
      "move/down",
      "move/left",
      "move/right",
      "jump",
      "dash",
    ] {
      assert!(names.iter().any(|n| n == name), "{name} in {names:?}");
    }
    play
      .input()
      .actions_mut()
      .rebind("jump", 0, Binding::Key(KeyCode::KeyK));
    let e = play.character(0.0, MoveBindings::default());
    play.frames(30);
    play.frame([key(KeyCode::Space, true)]);
    play.frame([]);
    assert!(!play.rising(e), "Space no longer jumps");
    play.frame([key(KeyCode::Space, false)]);
    play.frames(30);
    play.frame([key(KeyCode::KeyK, true)]);
    play.frame([]);
    assert!(play.rising(e), "the title screen's rebind does");
  }

  #[test]
  fn two_characters_on_one_player_both_jump_on_one_press() {
    let mut play = Play::new();
    let one = play.character(-60.0, MoveBindings::default());
    let two = play.character(60.0, MoveBindings::default());
    play.frames(30);
    play.frame([key(KeyCode::Space, true)]);
    play.frame([key(KeyCode::Space, false)]);
    assert!(play.rising(one) && play.rising(two));
    assert!(
      !play.input().action_pressed_within("jump", 10.0),
      "the jump took the press, once"
    );
  }

  #[test]
  fn a_respawn_forgets_a_buffered_jump() {
    use crate::core::ecs::Transform;
    use crate::core::gameplay::{KillZone, Respawn};
    use crate::core::physics::Collider;
    let mut play = Play::new();
    // A pit right of the floor; falling into it puts the character back
    // on the floor
    play.world.spawn((
      Transform::from_xy(300.0, 200.0),
      Collider::rect(100.0, 20.0).as_trigger(),
      KillZone::new(),
    ));
    let e = play.character(300.0, MoveBindings::default());
    play
      .world
      .entity_mut(e)
      .insert(Respawn::at(Vec2::new(0.0, 79.0)));
    let y = |play: &Play| {
      crate::core::gameplay::test_util::at(&play.world, e)
        .translation
        .y
    };
    // Jump pressed in the air just before the pit: buffered, never used
    while y(&play) < 150.0 {
      play.frame([]);
    }
    play.frame([key(KeyCode::Space, true)]);
    play.frame([key(KeyCode::Space, false)]);
    let respawned = (0..10).any(|_| {
      play.frame([]);
      y(&play) < 100.0
    });
    assert!(respawned, "the pit put it back on the floor");
    for _ in 0..10 {
      play.frame([]);
      assert!(!play.rising(e), "the press before the pit does not jump");
    }
    assert!(
      play.input().action_pressed_within("jump", 10.0),
      "the player's press stays for its other characters"
    );
    // A press after the respawn jumps
    play.frame([key(KeyCode::Space, true)]);
    play.frame([key(KeyCode::Space, false)]);
    assert!(play.rising(e));
  }

  #[test]
  fn a_step_with_no_jump_leaves_input_unchanged() {
    let mut play = Play::new();
    play.character(0.0, MoveBindings::default());
    play.frames(30);
    use crate::core::ecs::DetectChanges;
    let input = play.world.resource_ref::<Input>().last_changed();
    crate::core::gameplay::test_util::run(&mut play.world, &mut play.schedules, 1);
    assert_eq!(
      play.world.resource_ref::<Input>().last_changed(),
      input,
      "nothing to consume: the movement systems only read Input"
    );
  }

  #[test]
  fn a_bound_character_buffers_its_jump_in_the_action_and_consumes_it() {
    let mut play = Play::new();
    let e = play.character(0.0, MoveBindings::default());
    play.frames(30);
    let ground = crate::core::gameplay::test_util::at(&play.world, e)
      .translation
      .y;
    let tap = |play: &mut Play| {
      play.frame([key(KeyCode::Space, true)]);
      play.frame([key(KeyCode::Space, false)]);
    };
    tap(&mut play);
    assert!(play.rising(e));
    assert!(
      !play.input().action_pressed_within("jump", 10.0),
      "the jump took the press"
    );
    // Falling, about four frames above the floor: pressed before landing
    let landing_in = |play: &Play| {
      let y = crate::core::gameplay::test_util::at(&play.world, e)
        .translation
        .y;
      (ground - y) / play.velocity(e).y * 60.0
    };
    while !(play.velocity(e).y > 0.0 && landing_in(&play) < 4.0) {
      play.frame([]);
    }
    tap(&mut play);
    assert!(!play.rising(e), "still in the air");
    let jumped = (0..10).any(|_| {
      play.frame([]);
      play.rising(e)
    });
    assert!(jumped, "the buffered press jumps on landing");
    assert!(!play.input().action_pressed_within("jump", 10.0));
  }

  #[test]
  fn each_player_s_character_reads_its_own_pad() {
    use crate::core::input::{GamepadButton, PlayerId, Stick};
    let button = |pad, button, pressed| InputEvent::VirtualPadButton {
      pad,
      button,
      pressed,
    };
    let mut play = Play::new();
    let one = play.character(-60.0, MoveBindings::default());
    let two = play.character(60.0, MoveBindings::for_player(PlayerId(1)));
    play.frame([
      InputEvent::VirtualPadConnected(0),
      InputEvent::VirtualPadConnected(1),
    ]);
    let second = play.input().pads().nth(1).expect("two pads");
    play.input().assign_pad(second, PlayerId(1));
    play.frames(30);

    play.frame([button(1, GamepadButton::South, true)]);
    play.frame([]);
    assert!(
      play.rising(two),
      "player 1's pad jumps player 1's character"
    );
    assert!(!play.rising(one));
    play.frame([button(1, GamepadButton::South, false)]);
    play.frames(60);

    play.frame([InputEvent::VirtualPadStick {
      pad: 0,
      stick: Stick::Left,
      x: 1.0,
      y: 0.0,
    }]);
    play.frames(10);
    assert!(
      play.velocity(one).x > 100.0,
      "player 0's pad runs player 0's"
    );
    assert!(play.velocity(two).x.abs() < 1.0);
    play.frame([button(0, GamepadButton::South, true)]);
    play.frame([]);
    assert!(play.rising(one) && !play.rising(two));
  }

  #[test]
  fn a_saved_override_applies_whoever_binds_the_action() {
    let saved = [("move/right".to_string(), vec!["Key:KeyP".to_string()])]
      .into_iter()
      .collect();
    let mut play = Play::new();
    play.input().actions_mut().load_saved(&saved);
    let e = play.character(0.0, MoveBindings::default());
    play.frames(30);
    assert!(
      runs_right(&mut play, e, KeyCode::KeyP),
      "over the engine's default"
    );
    assert!(!runs_right(&mut play, e, KeyCode::KeyD));
    // The game binding `move` later keeps the player's override
    play.input().actions_mut().bind_vector("move", ijkl());
    assert!(runs_right(&mut play, e, KeyCode::KeyP), "over the game's");
    assert!(!runs_right(&mut play, e, KeyCode::KeyL));
  }

  #[test]
  fn each_axis_is_clamped_on_its_own_and_a_non_finite_axis_is_zero() {
    let at = |direction| {
      MoveIntent {
        direction,
        ..MoveIntent::default()
      }
      .clamped_axes()
    };
    assert_eq!(at(Vec2::new(1.0, -1.0)), Vec2::new(1.0, -1.0));
    assert_eq!(at(Vec2::new(5.0, -3.0)), Vec2::new(1.0, -1.0));
    assert_eq!(at(Vec2::new(0.5, 0.5)), Vec2::new(0.5, 0.5));
    assert_eq!(at(Vec2::new(f32::NAN, 1.0)), Vec2::new(0.0, 1.0));
    assert_eq!(at(Vec2::new(-0.25, f32::INFINITY)), Vec2::new(-0.25, 0.0));
  }

  #[test]
  fn the_direction_is_clamped_to_length_one_and_nan_is_zero() {
    let at = |direction| {
      MoveIntent {
        direction,
        ..MoveIntent::default()
      }
      .clamped_direction()
    };
    assert_eq!(at(Vec2::new(5.0, 0.0)), Vec2::X);
    assert!((at(Vec2::ONE).length() - 1.0).abs() < 1e-6);
    assert_eq!(at(Vec2::new(0.5, 0.0)), Vec2::new(0.5, 0.0));
    assert_eq!(at(Vec2::new(f32::NAN, 1.0)), Vec2::ZERO);
  }
}
