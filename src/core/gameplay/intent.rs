//! Movement input: `MoveIntent`, which every preset reads, and
//! `MoveBindings`, which fills it from a player's named actions.

use std::borrow::Cow;

use winit::keyboard::KeyCode;

use crate::core::ecs::{Component, DetectChangesMut, Query, ResMut, Vec2};
use crate::core::input::{Actions, Binding, GamepadButton, Input, PlayerId, Stick, VectorBinding};

/// The action names `MoveBindings` reads by default, which the engine binds
/// when the game has not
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
/// The engine binds `move`, `jump` and `dash` in the game group the first
/// time a character reads one the game has not bound (see
/// [`bind_default_actions`](Self::bind_default_actions)); a game binding
/// them, before or after, replaces those defaults, and a player's saved
/// override of one applies either way. A press is seen in the first fixed
/// step after it, once, even in a frame that runs no fixed step (`Input`'s
/// fixed view); the hold is read in every step.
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
    MoveBindings::for_player(PlayerId::ONE)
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
  /// plain ones. The game binds them (the engine binds only the default
  /// names).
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

  /// Bind the engine's defaults for `move`, `jump` and `dash`, each only if
  /// it is not bound yet: `move` to WASD, the arrows, the D-pad and the
  /// left stick, `jump` to Space and the pad's South, `dash` to left Shift
  /// and West. The engine calls it when a character first reads them; a
  /// game calls it to list them on a settings screen before any character
  /// exists.
  pub fn bind_default_actions(actions: &mut Actions) {
    if actions.index(MOVE).is_none() {
      actions.bind_vector(
        MOVE,
        VectorBinding::wasd()
          .and(VectorBinding::arrows())
          .and(VectorBinding::dpad())
          .with_stick(Stick::Left),
      );
    }
    if actions.index(JUMP).is_none() {
      actions.bind(
        JUMP,
        [
          Binding::Key(KeyCode::Space),
          Binding::Pad(GamepadButton::South),
        ],
      );
    }
    if actions.index(DASH).is_none() {
      actions.bind(
        DASH,
        [
          Binding::Key(KeyCode::ShiftLeft),
          Binding::Pad(GamepadButton::West),
        ],
      );
    }
  }

  /// Whether it reads one of the default names in `missing`
  fn reads_any(&self, missing: &[Option<&str>]) -> bool {
    [&self.move_action, &self.jump, &self.dash]
      .into_iter()
      .any(|name| missing.contains(&Some(name.as_ref())))
  }
}

/// `FixedSet::Movement`: fill every bound `MoveIntent` from this step's
/// input, first binding the engine's defaults where a character reads one
/// the game has not bound.
pub fn read_move_bindings(
  mut input: ResMut<Input>,
  mut bound: Query<(&MoveBindings, &mut MoveIntent)>,
) {
  // Only a missing default changes the actions (and marks `Input` changed)
  let missing =
    [MOVE, JUMP, DASH].map(|name| input.actions().index(name).is_none().then_some(name));
  let missing = missing.as_slice();
  if missing.iter().any(Option::is_some)
    && bound
      .iter()
      .any(|(bindings, _)| bindings.reads_any(missing))
  {
    MoveBindings::bind_default_actions(input.actions_mut());
  }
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
    let two = play.character(60.0, MoveBindings::for_player(PlayerId::TWO));
    play.frame([
      InputEvent::VirtualPadConnected(0),
      InputEvent::VirtualPadConnected(1),
    ]);
    let second = play.input().pads().nth(1).expect("two pads");
    play.input().assign_pad(second, PlayerId::TWO);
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
