---
name: ryo-character
description: Characters - the character controller, platformer and top-down movement presets, MoveIntent and the movement actions, one-way platforms, triggers with pickups, kill zones, checkpoints and respawns, tile colliders and knockback.
metadata:
  version: 1.9.0
---

# Ryo2D Characters

You help users make things that walk, run, jump and dash: players, enemies and NPCs, the levels they move through and the zones they collect, die and respawn in.

**For complete API signatures, see the `ryo-api` skill.** Bodies, colliders, queries and messages in general: `ryo-physics`.

## Which to use

| You want | Use |
|---|---|
| A side-view player with the usual feel (acceleration, coyote time, jump buffer, variable jump, optional air jumps, wall slide and jump, dash) | `PlatformerMovement` + `MoveBindings` |
| A top-down player (eight directions, diagonals no faster, optional dash) | `TopDownMovement` + `MoveBindings` |
| An enemy or NPC that moves like a player | the same preset, with your system writing its `MoveIntent` (no bindings) |
| Movement no preset covers (a charge jump, a grapple, a vehicle, a rolling ball) | the bare `CharacterController`, with your code writing `Velocity` |
| A preset plus a rule of your own (a spring pad, a launch, a bounce off an enemy) | the preset, and write `Velocity` in `update`: the preset starts each step from it |

Every preset brings the controller (`CharacterController::platformer()` or `top_down()`), its state and a `MoveIntent`, so a player is a `Collider`, a preset and bindings:

```rust
ctx.world.spawn((
  Transform::from_xy(100.0, 200.0),
  Collider::rect(14.0, 26.0),
  PlatformerMovement::default(),
  MoveBindings::default(),
));
```

## The character controller

`CharacterController` makes its entity a character: a kinematic body (added when there is none, rotation locked) that the engine sweeps by its `Velocity` once per fixed step, sliding along what it hits. The `Collider` on the same entity is the swept shape. It collides with what that collider's layer and mask allow, on floors that meet its own (its `Floor`, a storey: `ryo-physics`, Floors); triggers never block it. A character on `Floor::On(1)` walks through the ground floor's walls and stands only on storey 1's ground. Characters block each other (each is a body the others' sweeps meet); give them layers and masks that skip each other to let them pass.

| Field | Builder | Default | Meaning |
|---|---|---|---|
| `mode: CharacterMode` | `CharacterController::platformer()`, `top_down()` | `Platformer` | `Platformer`: up is -Y, floors, walls and ceilings, snapping and steps. `TopDown`: every surface is a wall it slides along; no floor, ceiling, snapping or steps |
| `max_slope: f32` (radians) | `with_max_slope(degrees)` | 45° | the steepest floor; steeper surfaces are walls and it slides down them |
| `step_height: Option<f32>` | `with_step_height(px)` | off | walk up ledges this high (platformer) |
| `snap_to_ground: Option<f32>` | `with_snap_to_ground(px)` | a fifth of the collider's height; 0 turns it off | keep to the ground down slopes and over bumps (platformer; never on the way up) |
| `skin: Option<f32>` | `with_skin(px)` | 1% of the collider's height | the gap kept from surfaces |
| `push: bool` | `with_push(bool)` | on | push dynamic bodies it walks into (its mass from its collider's density); off, they stop it like walls |
| `drop_through: bool` | | off | drop through the one-way platform underfoot (see below) |

A preset inserts its controller only when the entity has none, so put your own in the bundle to change its settings: `(CharacterController::platformer().with_step_height(6.0), PlatformerMovement::default(), ..)`.

### The `Velocity` contract

- **In:** `Velocity` is what the game wants this step, in px/s: its gravity, run and jump (or a preset's). Characters are kinematic, so `PhysicsConfig::gravity` never reaches them: add gravity yourself or use a preset.
- **When:** write it in the fixed step, in `update` or a `Phase::FixedUpdate` system. Those run before the physics step (`FixedSet::Movement` sits between the game's systems and physics, and the presets run there).
- **Out:** after the step it is the real velocity: landing zeroes the fall, a head bump stops the rise, a wall takes out what ran into it, and a slope too steep to climb stops the run rather than turning it into a climb. Standing on a gentle slope does not creep. Leaving a moving floor adds its velocity (momentum). So next step starts from what happened.
- A non-finite `Velocity` is not applied: the character stays, its velocity becomes zero (logged once).
- Knockback is swept with it but never added to it (see Knockback).

### `CharacterState`

Written by the engine every step; reading it in `update` shows the last step's move. Normals point out of the surface toward the character: flat ground is `(0, -1)`, a wall on the right `(-1, 0)`.

| Field | |
|---|---|
| `on_floor`, `on_wall`, `on_ceiling` | what the move touched. A wall is reported only on a step the character moves into it. A ledge or another character under no more than the skin of its bottom (an edge it is level with) is no floor: it slips off and lands beside it. That holds for `Collider::rect` (cuboid) characters; a box made with `Collider::polygon` can still perch on such an edge |
| `floor_normal`, `wall_normal` | zero when not touching one |
| `floor: Option<Entity>` | the body (or bare collider) underfoot |
| `floor_one_way` | the floor is a one-way platform |
| `platform_velocity` | how fast the floor moves where it stands, px/s (zero off the floor) |
| `landed`, `left_floor` | true for the one step it lands / leaves the floor |
| `sliding_down_slope` | on a slope steeper than `max_slope`, sliding down |
| `velocity_before` | the `Velocity` the step asked for, before anything clipped it (bounces) |
| `hits: Vec<CharacterHit>` | everything the move touched: `CharacterHit { entity, body, point, normal }` (the collider, its body, the world point, the normal); a collider can be listed more than once |

Top-down characters report only walls. For contacts as messages (`CollisionStarted` between a character and what it touches) see `ryo-physics`; `hits` is usually simpler.

### Teleporting

Writing a character's `Transform` teleports it: it is put there without a sweep, its `CharacterState` resets (in the air, touching nothing, any drop-through over), and it still moves by its `Velocity` from the new pose in that step, pushing out of whatever it was put into first. A rotation written with it is kept. So a respawn onto a floor reports `landed` on that step (unless its `Velocity` rises that step: a floor the character rises off, by more than its skin, is not its floor), and a correction mid-flight costs no step of motion. A write that leaves the pose where it was does not count. Zero `Velocity` too if it should arrive standing still, and call `ctx.world.skip_interpolation(entity)` if it is `Interpolated`.

### Riding and pushing

- What it stands on carries it: a kinematic platform moved by `Transform` or by `Velocity` (turning ones too) or a dynamic body; fixed bodies do not move. Walls and ceilings still stop the ride. A lift carries its rider up through a one-way platform above it.
- Leaving the floor (a jump, walking off, the platform despawned or disabled) adds `platform_velocity` to `Velocity`. A jump off a rising platform goes higher, and landing back on it takes the rise off again (a lift rising faster than the jump catches the character up and it lands on it). The platformer preset keeps the horizontal part until it lands (see `PlatformerMovement`); a game's own movement code that steers toward a target speed in the air should aim past it the same way, or it slows the momentum away.
- A floor that is despawned or disabled is gone at once: the character falls on the next step.
- With `push`, dynamic bodies it walks into are pushed, and one it stands on is weighed down.

### Limits and warnings

- Logged once per entity and skipped: a controller on a dynamic (or fixed) body, a controller without a `Collider` on its own entity, a non-finite `Velocity`.
- Spawned overlapping something solid, a character is pushed out within a few steps. So are two characters spawned or respawned on one point: they are split by entity order and pushed apart. Tile outlines are hollow, though: one that ends up wholly inside a solid region is not pushed out (see Tile colliders).
- The sweep is continuous: a fast character does not tunnel through a thin wall, and a fast fall lands on a one-way segment.
- While physics is paused (`is_physics_paused`, or a pushed scene that does not `updates_below`) characters do not move.

## One-way platforms

```rust
Collider::rect(96.0, 8.0).one_way();                     // solid only from above
Collider::segment(Vec2::ZERO, Vec2::new(96.0, 0.0)).one_way();
Collider::rect(8.0, 96.0).one_way_towards(Vec2::NEG_X);  // stops what comes from the left
```

- The direction is in the collider's own space, so it turns with the collider. A zero direction is solid from every side (logged once).
- A character is held only when it starts a move entirely on the solid side (within 1 px): it jumps up through, walks in from the sides, and lands once clear. Keep the solid side flat across the direction: tilt a platform by turning the collider (`with_rotation` or the entity's rotation), not by sloping a polygon's top.
- Dynamic bodies meet one-way colliders through the solver's contacts: they pass from below and rest on top.
- **Drop-through:** set `controller.drop_through = true` while standing on a one-way floor (`state.floor_one_way`). Every one-way collider is then ignored until the character is fully below the one it dropped from, lands on something solid, is teleported, or that platform goes (despawned, or no longer one-way); the engine clears the flag then. Set anywhere else (solid ground, the air), the flag clears at once and nothing is ignored. Platforms stacked closer than the character's height are dropped through together. The platformer preset drops on down + jump.

## Movement input: `MoveIntent` and `MoveBindings`

`MoveIntent` is what every preset reads:

| Field | |
|---|---|
| `direction: Vec2` | where to move, -1 to 1 per axis, +Y down, analog from sticks |
| `jump_held: bool` | jump is held (releasing it early cuts a jump short) |
| `jump_pressed: bool`, `dash_pressed: bool` | one-shots: the presets act on them and clear them |

- `direction` is not clamped when written; the presets clamp it as they read it. `clamped_direction()` limits its length to 1 (the top-down preset: a diagonal is no faster, half a stick is half speed). `clamped_axes()` limits each axis to -1..1 on its own (the platformer: holding up or down while running keeps full speed). Both read a non-finite value as zero.
- **Writing it yourself** (AI, networking, replays, cutscenes): set `direction` every step, and set a one-shot on the step it happens; the preset clears it once acted on. Write it in `update` or a `FixedUpdate` system; the preset reads it the same step.

`MoveBindings` (brings a `MoveIntent`) fills the intent from one player's named actions every fixed step, before the presets: a vector action moves, two plain actions jump and dash. Because it reads actions, the character follows the game's bindings, the player's rebinds and their saved overrides (`ryo-controller`). A press is seen once, in the first fixed step after it; the hold is read every step.

| Field | Default | Set with |
|---|---|---|
| `player: PlayerId` | `PlayerId(0)` (player 0: the keyboard, the mouse and every unassigned pad) | `MoveBindings::for_player(PlayerId(1))` |
| `move_action` | `"move"` (a vector action: each axis read on its own, so two keys make a full diagonal and the presets clamp it) | `with_actions(move, jump, dash)` |
| `jump` | `"jump"` | `with_actions` |
| `dash` | `"dash"` | `with_actions` |

**The default actions:** the engine binds `move`, `jump` and `dash` in the game group from the start, beside the UI's actions: `move` to WASD, the arrows, the D-pad and the left stick; `jump` to Space and the pad's South; `dash` to either Shift and West. A title screen's settings lists and rebinds them before any character exists. Bind one yourself and yours replaces the engine's; a player's saved override of one (`move/up`, `jump`) stays either way. Names other than these three are the game's to bind (an unbound name reads nothing and warns once).

```rust
// WASD only (the arrows drive a menu), with a pad's D-pad and left stick
ctx.input.actions_mut().bind_vector(
  "move",
  VectorBinding::wasd().and(VectorBinding::dpad()).with_stick(Stick::Left),
);
// W jumps as well as Space and South
ctx.input.actions_mut().bind(
  "jump",
  [Binding::Key(KeyCode::Space), Binding::Key(KeyCode::KeyW), Binding::Pad(GamepadButton::South)],
);
ctx.world.spawn((
  Transform::from_xy(100.0, 200.0),
  Collider::rect(14.0, 26.0),
  PlatformerMovement::default(),
  MoveBindings::default(),
));
```

**Local players:** each character reads its own player's devices: `MoveBindings::for_player(PlayerId(1))` reads the pad assigned to player 1 (`ctx.input.assign_pad`, or `join_on_press`; `ryo-controller`), with the same action names. Player 0 keeps the keyboard. Two players on one keyboard are both player 0, so each gets actions of its own, named with a suffix and no `.` (`move_p1`, `jump_p1`; `move_p2`, `jump_p2`), and its character `with_actions`. A `.` would make a group (`p1.move` is in group `p1`): a rebind swaps only inside a group, so player 1 rebinding jump onto player 2's key would leave both on it, and switching the game group off would leave both players moving. With the suffix all of them sit in the game group with the rest.

```rust
ctx.input.actions_mut()
  .bind_vector("move_p1", VectorBinding::wasd())
  .bind("jump_p1", [Binding::Key(KeyCode::Space)])
  .bind("dash_p1", [Binding::Key(KeyCode::ShiftLeft)])
  .bind_vector("move_p2", VectorBinding::arrows())
  .bind("jump_p2", [Binding::Key(KeyCode::Enter)])
  .bind("dash_p2", [Binding::Key(KeyCode::ShiftRight)]);
for (x, (move_action, jump, dash)) in [
  (100.0, ("move_p1", "jump_p1", "dash_p1")),
  (200.0, ("move_p2", "jump_p2", "dash_p2")),
] {
  ctx.world.spawn((
    Transform::from_xy(x, 200.0),
    Collider::rect(14.0, 26.0),
    PlatformerMovement::default(),
    MoveBindings::default().with_actions(move_action, jump, dash),
  ));
}
```

**The platformer's jump buffer** for a bound character is the player's action: it jumps on `action_pressed_within(jump, jump_buffer)` and consumes the action when it jumps or drops (`consume_action`), so game code reading the press after the jump sees it taken. Its hold stays (`jump_held` reads `action_held` every step), so a buffered jump is never cut by the consumption. Two characters on one player both jump on one press (the press is consumed after both read it), and a kill zone's respawn makes the character ignore a press made before it, so a press made falling into a pit does not jump on arrival (the press stays the player's, for its other characters). A character whose intent is written directly buffers `jump_pressed` itself.

Bindings overwrite the whole intent every step, so a game that drives an entity's intent itself (a cutscene taking over the player) removes `MoveBindings` first.

## `PlatformerMovement`

Brings `MoveIntent`, `PlatformerState` and `CharacterController::platformer()` (a top-down controller already there is warned about once and the preset skips it). It writes `Velocity` every step, its own gravity included, starting from the real velocity the last move left.

| Field | Default | Builder |
|---|---|---|
| `run_speed`, `accel_time`, `decel_time` | 180 px/s, 0.08 s, 0.06 s (0 is instant) | `with_run(speed, accel_time, decel_time)` |
| `air_control` | 0.65 (share of the ground acceleration in the air; 0 keeps the speed) | `with_air_control(fraction)` |
| `jump_height`, `time_to_apex` | 64 px, 0.38 s | `with_jump(height, time_to_apex)` |
| `fall_multiplier`, `max_fall_speed` | 1.5, 600 px/s | `with_fall(multiplier, max_speed)` |
| `coyote_time` | 0.1 s (a jump still works this long after leaving a floor, or a wall) | `with_coyote_time(seconds)` |
| `jump_buffer` | 0.1 s (a jump pressed this long before landing is kept) | `with_jump_buffer(seconds)` |
| `jump_cut` | 0.5 (the rise kept when jump is released early; 1 always jumps full height) | `with_jump_cut(factor)` |
| `knockback_control` | 0 (no steering while knocked back) | `with_knockback_control(fraction)` |
| `air_jumps` | 0 | `with_air_jumps(count)` |
| `wall_slide: Option<f32>` | off (fastest fall while pressing into a wall in the air) | `with_wall_slide(max_speed)` |
| `wall_jump: Option<WallJump>` | off (`WallJump { launch: Vec2, lock_time }`: speed away from the wall and up, both positive, and how long the run input is ignored after) | `with_wall_jump(launch, lock_time)` |
| `dash: Option<Dash>` | off (`Dash { speed, duration, cooldown }`) | `with_dash(speed, duration, cooldown)` |

- **The jump** is set by its height and the time to its top: gravity and launch speed come from them, exact at the fixed step (the defaults give about 927 px/s² and 352 px/s at 60 Hz). That gravity is the preset's only gravity, so `jump_height` 0 means no gravity at all.
- **Each step:** a landing writes `Landed` and refills the air jumps and the air dash. A dash (`dash_pressed`, cooldown over, the air dash unused in the air) goes along the input, or the facing when there is none, with no gravity or steering while it lasts, and leaves no faster than `run_speed`. Otherwise the run moves toward `direction.x * run_speed`; then, the first that applies: down + jump on a one-way floor drops through it; a buffered jump with coyote time left jumps; in the air, a buffered jump within `coyote_time` of touching a wall wall-jumps (away from it, the run held off for `lock_time`, the air jumps refilled); a press in the air with an air jump left air-jumps. Releasing jump while rising cuts the rise by `jump_cut`, once. Gravity is added (times `fall_multiplier` falling, capped at `max_fall_speed`), and a wall slide caps the fall while pressing into a wall in the air.
- **Momentum:** a jump off a moving platform (or a step off its edge) keeps the platform's speed: in the air the run aims at `direction.x * run_speed` plus that speed, so with no input the character moves on with the platform and lands back where it took off, and steering is relative to it. It ends on landing (the ground run then slows any difference away), on running into a wall that way, and with a wall jump or a dash, whose launch replaces it.
- The controller reports a wall only when the move runs into it, so a wall jump needs the input or the momentum pressing into the wall, and a wall slide needs the input itself pressing into it (momentum alone does not slide).
- **Change settings at runtime** by writing the component (`ctx.world.get_mut::<PlatformerMovement>(player)`): a power-up's extra air jump, slower running in water.
- **A launch of your own** (spring pad, explosion, bounce off an enemy): write `Velocity` in `update`; the preset carries on from it, adding gravity and steering toward the input. Such a launch is not cut short by releasing jump (only the preset's own jumps are).

`PlatformerState` (engine-written): `facing` (-1 or 1), `jumping` (rising from a jump), `air_jumps_left`, `wall_sliding`, `dashing`, `dash_ready` (the air dash is unused). `reset()` forgets jumps, timers, dashes and a platform's momentum, keeping the facing (a kill zone's respawn calls it).

## `TopDownMovement`

Brings `MoveIntent`, `TopDownState` and `CharacterController::top_down()`. It writes `Velocity` every step: toward `clamped_direction() * max_speed` in a straight line, so diagonals are no faster and half a stick is half speed.

| Field | Default | Builder |
|---|---|---|
| `max_speed`, `accel_time`, `decel_time` | 160 px/s, 0.08 s, 0.1 s (0 is instant) | `with_speed(max_speed, accel_time, decel_time)` |
| `dash: Option<Dash>` | off; dashes along the facing, ignoring the input while it lasts | `with_dash(speed, duration, cooldown)` |
| `knockback_control` | 0 | `with_knockback_control(fraction)` |

`TopDownState`: `facing` (unit length, the last direction steered; `(0, 1)` until steered), `dashing`; `reset()`. Characters get no gravity, but dynamic props do: a top-down game sets `PhysicsConfig::default().zero_gravity()` (or gives props `with_gravity_scale(0.0)` and some `with_linear_damping`).

## `MovementEvent`

`MovementEvent { entity, kind }`, `kind` one of `MovementEventKind::{Jumped, AirJumped, WallJumped, Dashed, Landed}` (non-exhaustive: match with a `_` arm). The presets write it in `FixedSet::Movement`, after `update`, so `update` reads it on the next step. Use it for sounds, dust and squash.

<!-- given: player: Entity, sprite: Entity -->
```rust
for event in ctx.messages::<MovementEvent>() {
  if event.entity == player && event.kind == MovementEventKind::Landed {
    SquashStretch::apply(ctx.world, sprite, 0.3); // the sprite is a child of the player
  }
}
```

## Triggers

A trigger collider (any shape with `.as_trigger()`) detects overlaps without pushing; characters and other moving bodies set triggers off (two fixed colliders never meet). The engine sends:

- `TriggerEntered { trigger, other, other_body }` and `TriggerExited { .. }`: `trigger` is the trigger collider's entity, `other` the collider that entered or left, `other_body` its body (the collider itself when it has none). `actor()` returns `other_body`: use it for "who". One message per body: a body with several colliders enters on its first and exits when its last leaves. Its trigger colliders (an enemy's aggro radius) count apart from its solid ones, so such a body enters twice, once with each kind (`other` says which: `Collider::is_trigger`), and a sensor arriving first does not hide the body's own arrival. On `TriggerExited` either entity may be gone.
- `TriggerContents` on every trigger (added after its first step, disabled triggers included): the bodies inside now, in the order they entered, each once: `entities()`, `contains(e)`, `len()`, `is_empty()`. A disabled trigger holds nothing.
- What can set a trigger off is the usual layer and mask test, both ways, between colliders on floors that meet: a trigger on one storey sees nothing on another, and one on `Floor::Every` sees every storey.
- Messages are written after the physics step, so `update` reads them on the next step.

<!-- given: plate: Entity -->
```rust
// A pressure plate: open the door while anything stands on it
let pressed = ctx.world.get::<TriggerContents>(plate).is_some_and(|inside| !inside.is_empty());
```

## Behaviours: `Pickup`, `KillZone`, `Checkpoint`, `Respawn`

Put `Pickup`, `KillZone` or `Checkpoint` on an entity with a trigger collider (a non-trigger is warned about once and never fires); limit what sets it off with the trigger's layer and mask. They act on the previous step's `TriggerEntered` messages in `FixedSet::Movement`, one step after the overlap, and keep running while physics is paused, so an entry just before a pause is not lost. Only solid colliders set them off: an entry by a trigger (an enemy's aggro radius, a bullet that is a trigger) is ignored, and the body's solid collider entering later still counts.

- **`Pickup::new()`**: collected by the first thing that enters (two collectors in one step collect it once): `PickedUp { pickup, by }` is written and the pickup despawned. `.respawn_after(seconds)` disables it instead (`Disabled`, with its children: neither it nor its sprite or light child is drawn or simulated; children the game disabled itself stay so) and brings it back after that many seconds of fixed steps (the time waits while physics is paused); something still standing on it then collects it again at once.
- **`KillZone::new()`**: writes `Killed { entity, zone }` for each entrant, once a step however many zones it fell into (the seam of two). An entrant with `Respawn` is put back at its point and on its storey: `Transform.translation` set (a teleport), its `Floor` set (see Respawns across storeys, below), `Velocity` and `AngularVelocity` zeroed, `Knockback::stop()`, `PlatformerState` / `TopDownState` reset. Others only get the message, unless the zone is `.despawning()` (bullets, enemies falling out of the level).
- **`Checkpoint::new()`**: moves the entrant's `Respawn::point` to the checkpoint's position plus `.with_offset(v)`, on the checkpoint's storey, and writes `CheckpointReached { checkpoint, entity }` when the point moved (more than half a pixel) or its storey changed.
- **`Respawn::here()`** takes the entity's `Transform` (and `Floor`) the first time the engine sees it; **`Respawn::at(point)`** a given world point; both keep the storey the entity is on when the engine first sees them. `point` is a public field: set it yourself for a respawn of your own (`transform.translation = respawn.point`). Put it on root entities: it is written to `Transform.translation`.

**Respawns across storeys:** a respawn takes the entity back to the storey of the checkpoint it last reached: the storey of the checkpoint's trigger (its `Floor`, else its body's, else the ground floor), or, for a checkpoint on `Floor::Every`, the storey the entity reached it on. Before any checkpoint, it is the storey the entity was on when the engine first saw its `Respawn`. The kill zone writes that into the entity's `Floor`; an entity without one gains one only when that storey is not the ground floor. A pit that should catch a character on any storey goes on `Floor::Every`, since a kill zone, like any trigger, sees only its own storey.

Checkpoints have no order: entering a lower one moves `Respawn::point` back to it. When checkpoints should only go up, keep your own record and put the point back. Read it first in `update`, before anything of yours respawns from `Respawn::point`:

```rust
/// A checkpoint's place in the level: higher is further on.
#[derive(Component)]
struct CheckpointOrder(u32);

#[derive(Default)]
struct Progress {
  best: Option<(u32, Vec2)>,
}

impl Progress {
  /// Keep the furthest checkpoint: a lower one gets the furthest's point back.
  fn read_checkpoints(&mut self, ctx: &mut SceneContext) {
    for reached in ctx.messages::<CheckpointReached>() {
      let Some(order) = ctx.world.get::<CheckpointOrder>(reached.checkpoint).map(|o| o.0) else {
        continue;
      };
      let Some(mut respawn) = ctx.world.get_mut::<Respawn>(reached.entity) else {
        continue;
      };
      match self.best {
        Some((best, point)) if order <= best => respawn.point = point,
        _ => self.best = Some((order, respawn.point)),
      }
    }
  }
}
```

A kill-zone respawn does not skip interpolation: an `Interpolated` character can be drawn partway for one frame.

## Tile colliders

A level made in Tiled or LDtk collides by itself: spawn it with a `MapRoot` and its tiles' collision shapes, or its IntGrid's `solid`, `one_way` and `slope_*` values, become colliders, kept in step with every edit (`ryo-tilemap`, Collision; Map collision, below). Underneath, and for a level written in code, is `TileColliders`, which turns a grid of cells into colliders: seamless outlines around solid, slope and shape cells (a long floor is one edge, so nothing snags on seams) and a one-way segment along the top of each run of one-way cells.

```rust
let mut tiles = TileColliders::new(40, 12, Vec2::splat(16.0)); // width, height in cells, cell size
tiles.set(IVec2::new(3, 11), TileCell::Solid);
let level = ctx.world.spawn((Transform::from_xy(0.0, 0.0), tiles)).id();
```

- `TileCell::{Empty, Solid, OneWay, Slope(SlopeCorner), Shape(u16)}`; `SlopeCorner::{BottomLeft, BottomRight, TopLeft, TopRight}` is the filled corner of a 45° half-cell (`BottomRight` rises to the right). `SlopeCorner::from_name("bottom-left")` reads Tiled's spelling.
- **Shapes:** `tiles.add_shape(CellShape { polygons, one_way })` returns the index a `TileCell::Shape(index)` cell names: polygons in tile units, (0, 0) the cell's top-left and (1, 1) its bottom-right. A solid shape joins the outlines as solid and slope cells do, so a row of half blocks, or a ramp of shapes over solid ground, is one seamless outline; a one-way shape's top edges join the one-way runs. Shapes cannot be changed once added.
- `TileColliders::new(width, height, tile_size)` and `from_cells(width, height, tile_size, cells)` (row by row from the top; missing cells are empty) hold the cells from (0, 0) up to that size; `unbounded(tile_size)` holds any cell, negative ones included. `get(cell: IVec2)` (`Empty` outside), `set(cell, value) -> bool` (false, and nothing changes, outside the grid or when the cell already is that), `bounds()` (`Some` rectangle for a sized grid, `None` for an unbounded one) and `extent()` (the cells it holds: its bounds, or an unbounded grid's chunks), both a `CellRect` (`min` included, `max` not). Cells are stored by 32-cell chunk, so a long level costs what its cells do: a 10,000 x 64 runner level is fine. A cell collides within 186,411 cells of (0, 0) on either axis (about 3 million px of 16 px tiles); `set` refuses one past that, logging it once. Fields and builders: `tile_size`, `layer` / `with_layer` (default 1), `mask` / `with_mask` (default all bits), `floor` / `with_floor` (the storey its colliders are on, each carrying it as its `Floor` off the ground floor; default `Floor::GROUND`), `friction` / `with_friction` (default 0.5), `restitution` / `with_restitution` (default 0), `solid_rects` / `solid_rects()` (default off: outlines).
- Its `Transform` places cell (0, 0)'s top-left; +Y is down. With no body the colliders are fixed; with a kinematic `RigidBody` on the map entity the whole map moves.
- **Outlines are hollow**: a body that ends up inside a solid region is not pushed out. `solid_rects()` builds merged rectangles instead (solid interiors, but seams between rectangles).
- **Editing**: `ctx.world.get_mut::<TileColliders>(level)` and `set`. Only a real change rebuilds, before that step's physics, and only the colliders of the 32-cell chunks it changed, each taking its new shape in place; the new shapes are there for that step's characters, so one standing on the map keeps standing and one running at its wall still stops. Disabling the map entity removes its colliders and enabling it rebuilds them from the cells as they are then; removing the component removes them. A non-positive tile size builds nothing (logged).
- **Which entity:** the colliders are child entities of the map, one for the outlines starting in each 32-cell chunk (and one for each row of one-way runs in a chunk), each placed at its chunk's top-left with its points relative to it (so read a part's world geometry through its `GlobalTransform`, as `Collider::world_bounds` does). With no body on the map, collision messages and `CharacterState::floor` name such a part: follow `ChildOf` to the map (`ctx.world.get::<ChildOf>(part).map(|c| c.parent())`). With outlines (the default) an edit keeps every part's entity, so a character standing on the map keeps its `floor` and no collision message is re-sent for it; only a chunk's first outline spawns a part and its last one's going despawns it. Every part is rebuilt (new entities, `CollisionStopped` / `CollisionStarted` re-sent for what touched the map) by any edit of a `solid_rects` map, by changing the grid's layer, mask, floor, friction, restitution, tile size or `solid_rects`, and by over 65,536 cell changes in one step.
- Navigation: `NavigationGrid::rebuild_from_world` blocks a map's solid and slope cells exactly, and its shape cells whose shape covers the cell's centre (one-way cells stay walkable) and skips its outline colliders, and a raised storey's edge (`MapFloor`), which marks where that storey is walked; by hand, `grid.block_tiles(&tiles, global.affine())`, the map entity's whole world transform, so a moved, turned or scaled map blocks where it is. Any grid works: `NavigationGrid::for_layer(layer, window)` paths over a tile layer's own cells (six neighbours on hex, screen distances on isometric maps), and tiles on other cells block every cell whose outline shares area with theirs (`ryo-api`, Navigation).

### Map collision

A spawned tile map keeps a `TileColliders` for its colliding layers: on the map entity for the ground floor's layers of its own cell size, no offset and one material, and on a layer's entity for a layer with any of those of its own or on a storey above the ground, each grid on its layers' storey (`TileColliders::floor`, so a character on one storey passes another's walls, `ryo-physics`, Floors). Each storey above the ground also has an edge, its footprint traced as a grid of its own on a `MapFloor` child of the map, on that storey: its hollow outline keeps a character on the storey from walking off into the air (`ryo-tilemap`, Collision). Everything above holds for them, and:

- **Place characters when the map lands**, at a point the designer marked (a `player_start` object), on `MapEvent::Spawned` or once `ctx.maps().is_ready(map)`. The colliders come with the map, so a character placed then stands on its ground from its first move. Physics queries see the world as the last step left it, so a ray cast in the `update` that reads `Spawned` misses the map: do not snap a spawn point to the ground that way.
- **What `floor` names:** with no body on the map, `CharacterState::floor` (like `CharacterHit` and the collision messages) names one of the map's collider parts: a child of the entity holding the `TileColliders`, which is the `MapRoot` entity, a layer entity with its `MapLayerRef`, or a storey's edge with its `MapFloor`, whose own parent is the map (a character on a storey meets the edge at its rim, in `CharacterHit` and the collision messages). The character demo's readout says "ground" (or "one-way shelf", when `floor_one_way`) for such a floor:

<!-- self: player: Entity -->
```rust
if let Some(state) = ctx.world.get::<CharacterState>(self.player)
  && let Some(floor) = state.floor
{
  let holder = ctx.world.get::<ChildOf>(floor).map(ChildOf::parent);
  let on_a_map = holder.is_some_and(|holder| ctx.world.get::<TileColliders>(holder).is_some());
  let map = holder.and_then(|holder| {
    let world = &*ctx.world;
    match (world.get::<MapLayerRef>(holder), world.get::<MapFloor>(holder)) {
      (Some(layer), _) => Some(layer.map), // a layer colliding on its own
      (None, Some(_)) => world.get::<ChildOf>(holder).map(ChildOf::parent), // a storey's edge
      (None, None) => world.get::<MapRoot>(holder).map(|_| holder), // the map's own grid
    }
  });
  if on_a_map {
    info!("on map {map:?}, one-way: {}", state.floor_one_way);
  }
}
```

- **Edits keep the ground:** a tile edit (`ctx.maps().set_tile`, Wang painting, a reload of the map's file) reshapes only the parts whose outlines changed, in place, so a character standing anywhere on the map keeps its `floor`, and no `CollisionStopped` / `CollisionStarted` is sent for it. A tileset save that changes collision shapes rebuilds the map's parts whole (new entities, `floor` names the new one), though nothing falls through; on a map with storeys, so does one that changes stairs.
- **A moving platform flush with the ground:** a character level with both the map's ground and a moving platform (a kinematic or dynamic body) rides the platform, so a lift sitting in the floor carries a character who walks onto it.

## Climbing between storeys

On a tile map with storeys (`ryo-tilemap`, Floors), a character climbs from one to another on stairs: tiles whose `stairs` property names the storey they lead up to, painted on the lower storey's layer as a run sticking out from the upper storey (`ryo-tilemap`, Stairs). Give the character `Climber`:

- **It changes storey halfway along a run**, in the fixed step before physics: onto the upper storey once it is halfway up or more, back onto the lower one below that, so that step's sweep already meets the new storey's walls and edge and no longer the old one's. Halfway, because the upper storey's edge encloses its stairs and the lower storey may have walls where the stairs arrive: the character steps off the run at either end without either being opened. A character on the upper storey stays inside its edge, stairs included. One on the lower storey that steps onto the run's upper half from its side goes onto the upper storey there, by the same rule, and then walks inside the upper storey's edge; one that steps off the lower half sideways stays on the ground. Make a run at least as long as the character is wide, or at the switch it overlaps the ground's walls at the top or the upper storey's rim at the foot.
- **`FloorChanged { entity, from, to }`** names each change (`ryo-messages`), for footsteps on a new surface, music or a camera zone. `update` reads it one step after it is written, like the movement messages.
- **It draws eased** between the two storeys' heights by how far up the run it is, with its children, worked out from where it draws each frame; its `Transform` stays on the ground, as on any storey.
- **Where it is read:** where the last step left it, so the change lands one step after it crosses the middle (a character at 160 px/s moves under 3 px a step at 60 Hz).
- **Teleports and respawns:** a teleport across storeys sets the climber's `Floor` in the same step as its `Transform` (both in `update`, say). A step in which something else wrote its `Floor` leaves that floor to the write, and the stairs look again the next step, from where the teleport put it; so a climber teleported off a staircase is never put back on the storey it left. A kill zone's respawn does the same, after the stairs in the step. A teleport that leaves `Floor` alone keeps the storey, unless it lands on a run of that storey, whose halfway rule then applies.
- **Without `Climber`** a character keeps its storey on stairs: an enemy that should stay on the ground floor walks over the stairs' cells as plain ground.

<!-- given: at: Vec2 -->
```rust
// A player who walks the town's storeys: it climbs the stairs it reaches
ctx.world.spawn((
  Transform::from_translation(at),
  Collider::circle(6.0),
  TopDownMovement::default(),
  MoveBindings::default(),
  Climber,
));
```

## Knockback

`Knockback::apply(ctx.world, entity, direction, force)` pushes in a direction with a force (px/s) that decays (see `ryo-animation`). What the push does depends on the target:

| Target | Effect |
|---|---|
| A character | swept with its move as extra velocity, never added to `Velocity`: walls, floors and ceilings take out the part running into them, and a push straight into a wall stops. The presets steer at `knockback_control` (0: none) while it lasts |
| A dynamic body | each hit is one change in velocity of its own, `direction * force`, whatever the mass; physics slows it from there |
| A kinematic body without a controller, a fixed body | ignored, logged once |
| No body | `Transform` moves by the current knockback velocity |

The knockback system runs in `FixedSet::Movement`, after `update`: a hit applied in `update` acts in that step's physics, and `KnockbackStarted` / `KnockbackFinished` reach `update` the next step. `Knockback::stop()` ends it and drops a hit not yet given to a dynamic body; a kill zone's respawn calls it. `KnockbackFinished` is written once however a knockback ends: decayed, `stop()` (yours or a kill zone's), or a push straight into a surface.

## One fixed step

```
Scene::update, then the scene's FixedUpdate systems     your Velocity / MoveIntent / Transform writes
FixedSet::Movement                                       climbers change storey on stairs, then kill zones'
                                                         respawns (zone behaviours: last step's triggers);
                                                         tile rebuilds, bindings -> MoveIntent, knockback,
                                                         presets -> Velocity
FixedSet::Physics                                        characters swept, bodies stepped, messages written
```

`CharacterState`, `PlatformerState`, trigger and collision messages, `MovementEvent`, `PickedUp`, `Killed` and `CheckpointReached` all describe the step before the `update` that reads them. Under a pause (`PhysicsPaused`) the bindings, presets, knockback and pickup respawn timers wait too; the zone behaviours keep draining the messages that arrived before it.

## Recipes

Each recipe is complete: it compiles as it stands against the prelude (a game adds its `main`, as the top-down one shows).

### A platformer player with bindings

```rust
use ryo2d::prelude::*;

#[derive(Default)]
struct Level {
  player: Option<Entity>,
  sprite: Option<Entity>,
}

impl Scene for Level {
  fn on_enter(&mut self, ctx: &mut SceneContext) {
    // Ground (a bare collider is fixed) and a shelf to jump up through
    ctx.world.spawn((Transform::from_xy(400.0, 580.0), Collider::rect(800.0, 40.0)));
    ctx.world.spawn((Transform::from_xy(520.0, 500.0), Collider::rect(160.0, 12.0).one_way()));

    let look = ctx.assets().add(Image::solid_rect(14, 26, 240, 240, 255, 255));
    let player = ctx
      .world
      .spawn((
        Transform::from_xy(200.0, 540.0),
        Interpolated,
        Collider::rect(14.0, 26.0),
        // Brings CharacterController::platformer(), MoveIntent and PlatformerState
        PlatformerMovement::default()
          .with_run(200.0, 0.08, 0.06)
          .with_jump(72.0, 0.36)
          .with_air_jumps(1),
        // WASD and the arrows move, Space jumps, Shift dashes, plus the first gamepad
        MoveBindings::default(),
      ))
      .id();
    // The sprite is a child, so squash and stretch leave the hitbox alone
    self.sprite = Some(ctx.world.spawn_child(player, (Transform::IDENTITY, Renderable::image(look))));
    self.player = Some(player);
  }

  fn update(&mut self, ctx: &mut SceneContext, _dt: f32) -> SceneAction {
    let (Some(player), Some(sprite)) = (self.player, self.sprite) else {
      return SceneAction::Continue;
    };
    for event in ctx.messages::<MovementEvent>() {
      if event.entity != player {
        continue;
      }
      match event.kind {
        MovementEventKind::Landed => SquashStretch::apply(ctx.world, sprite, 0.3),
        MovementEventKind::Jumped | MovementEventKind::AirJumped => {
          SquashStretch::apply_x(ctx.world, sprite, 0.2)
        }
        _ => {}
      }
    }
    if let Some(at) = ctx.world.get::<Transform>(player).map(|t| t.translation) {
      ctx.camera().follow(at, 0.15);
    }
    SceneAction::Continue
  }
}
```

### A top-down player

```rust
use ryo2d::prelude::*;

#[derive(Default)]
struct Dungeon {
  coins: u32,
}

impl Scene for Dungeon {
  fn on_enter(&mut self, ctx: &mut SceneContext) {
    // A walled room of 16 px tiles
    let mut room = TileColliders::new(40, 30, Vec2::splat(16.0));
    for x in 0..40 {
      room.set(IVec2::new(x, 0), TileCell::Solid);
      room.set(IVec2::new(x, 29), TileCell::Solid);
    }
    for y in 0..30 {
      room.set(IVec2::new(0, y), TileCell::Solid);
      room.set(IVec2::new(39, y), TileCell::Solid);
    }
    ctx.world.spawn((Transform::IDENTITY, room));
    // A crate to push, and coins
    ctx.world.spawn((
      Transform::from_xy(320.0, 240.0),
      RigidBody::dynamic().with_linear_damping(8.0).lock_rotation(),
      Collider::rect(20.0, 20.0),
    ));
    for x in [120.0, 400.0, 560.0] {
      ctx.world.spawn((
        Transform::from_xy(x, 120.0),
        Collider::circle(6.0).as_trigger(),
        Pickup::new(),
      ));
    }
    ctx.world.spawn((
      Transform::from_xy(200.0, 240.0),
      Collider::circle(9.0),
      TopDownMovement::default()
        .with_speed(180.0, 0.06, 0.08)
        .with_dash(420.0, 0.15, 0.6),
      MoveBindings::default(),
    ));
  }

  fn update(&mut self, ctx: &mut SceneContext, _dt: f32) -> SceneAction {
    self.coins += ctx.messages::<PickedUp>().len() as u32;
    SceneAction::Continue
  }
}

fn main() -> EngineResult<()> {
  EngineBuilder::new()
    .title("Dungeon")
    // Characters never get gravity; this keeps the crate on the floor plan too
    .insert_resource(PhysicsConfig::default().zero_gravity())
    .start_scene(Dungeon::default())
    .build()
    .run()
}
```

### An enemy that patrols by writing `MoveIntent`

```rust
use ryo2d::prelude::*;

/// Walks one way until it meets a wall or a ledge, then turns round.
#[derive(Component)]
struct Patrol {
  facing: f32,
}

/// Runs in the fixed step before the presets, so they read this step's intent.
fn patrol(
  physics: Res<Physics>,
  mut enemies: Query<(Entity, &mut Patrol, &mut MoveIntent, &CharacterState, &GlobalTransform)>,
) {
  for (entity, mut patrol, mut intent, state, global) in &mut enemies {
    // A wall ahead: its normal points back at the enemy
    if state.on_wall && state.wall_normal.x * patrol.facing < 0.0 {
      patrol.facing = -patrol.facing;
    }
    // A ledge ahead: no ground below a point just past its front edge
    if state.on_floor {
      let ahead = global.translation() + Vec2::new(patrol.facing * 12.0, 0.0);
      let filter = QueryFilter::new().excluding(entity);
      if physics.raycast(ahead, Vec2::Y, 24.0, &filter).is_none() {
        patrol.facing = -patrol.facing;
      }
    }
    intent.direction = Vec2::new(patrol.facing, 0.0);
  }
}

struct Arena;

impl Scene for Arena {
  fn on_enter(&mut self, ctx: &mut SceneContext) {
    ctx.world.spawn((Transform::from_xy(400.0, 580.0), Collider::rect(800.0, 40.0)));
    ctx.world.spawn((Transform::from_xy(300.0, 420.0), Collider::rect(200.0, 16.0)));
    for x in [150.0, 300.0, 600.0] {
      ctx.world.spawn((
        Transform::from_xy(x, 400.0),
        Collider::rect(16.0, 20.0),
        // The preset reads MoveIntent; no MoveBindings, so only `patrol` writes it
        PlatformerMovement::default().with_run(60.0, 0.1, 0.1),
        Patrol { facing: 1.0 },
      ));
    }
    ctx
      .add_systems(Phase::FixedUpdate, patrol)
      .expect("scenes may add FixedUpdate systems");
  }
}
```

To make it jump, set `intent.jump_pressed = true` on the step it should (the preset clears it).

### Custom movement on the bare controller: a charge jump with a wall bounce

```rust
use ryo2d::prelude::*;

const GRAVITY: f32 = 1400.0;
const MAX_CHARGE: f32 = 0.8;
const LEAP: f32 = 720.0;
const BOUNCE: f32 = 0.7;

/// Hold Space on the ground to charge, release to leap the way A or D
/// points; walls bounce the leap back.
#[derive(Default)]
struct Leaper {
  player: Option<Entity>,
  charge: f32,
}

impl Scene for Leaper {
  fn on_enter(&mut self, ctx: &mut SceneContext) {
    ctx.world.spawn((Transform::from_xy(400.0, 580.0), Collider::rect(800.0, 40.0)));
    for x in [10.0, 790.0] {
      ctx.world.spawn((Transform::from_xy(x, 300.0), Collider::rect(20.0, 600.0)));
    }
    let player = ctx
      .world
      .spawn((
        Transform::from_xy(400.0, 540.0),
        CharacterController::platformer(),
        Collider::rect(14.0, 26.0),
      ))
      .id();
    self.player = Some(player);
  }

  fn update(&mut self, ctx: &mut SceneContext, dt: f32) -> SceneAction {
    let Some(player) = self.player else {
      return SceneAction::Continue;
    };
    // What the last step's move found, and the real velocity it left
    let Some(state) = ctx.world.get::<CharacterState>(player).cloned() else {
      return SceneAction::Continue;
    };
    let Some(mut velocity) = ctx.world.get::<Velocity>(player).map(Velocity::as_vec2) else {
      return SceneAction::Continue;
    };
    // The engine's move and jump actions: A/D (the arrows, the D-pad, the
    // stick) aim, and Space (A) charges
    let aim = f32::from(u8::from(ctx.input.action_held("move/right")))
      - f32::from(u8::from(ctx.input.action_held("move/left")));
    let mut leapt = false;
    if state.on_floor {
      velocity.x = 0.0;
      if ctx.input.action_held("jump") {
        self.charge = (self.charge + dt).min(MAX_CHARGE);
      } else if self.charge > 0.0 {
        let power = LEAP * (0.4 + 0.6 * self.charge / MAX_CHARGE);
        velocity = Vec2::new(aim * power * 0.55, -power);
        self.charge = 0.0;
        leapt = true;
      }
    } else if state.on_wall {
      // The wall took the run out of Velocity; bounce back what the step asked for
      velocity.x = -state.velocity_before.x * BOUNCE;
    }
    // Characters get no gravity from physics: add it
    if !leapt {
      velocity.y = (velocity.y + GRAVITY * dt).min(900.0);
    }
    if let Some(mut current) = ctx.world.get_mut::<Velocity>(player) {
      *current = Velocity::from_vec2(velocity);
    }
    SceneAction::Continue
  }
}
```

### A level from a string grid, with coins, spikes and checkpoints

```rust
use ryo2d::prelude::*;

const TILE: f32 = 16.0;
/// `#` solid, `=` one-way, `/` `\` slopes, `o` coin, `^` spikes, `F` checkpoint, `P` the start.
const LEVEL: &[&str] = &[
  "########################################",
  "#......................................#",
  "#......................................#",
  "#...................o.o.o..............#",
  "#..................=======.......o.....#",
  "#..........o..................######...#",
  "#........=====.........................#",
  "#..P...................................#",
  "#............./\\...................o...#",
  "#....F......./##\\..^^^....F.^^^........#",
  "########################################",
];

/// The world point at the bottom middle of a cell (the map sits at the origin).
fn feet(column: usize, row: usize) -> Vec2 {
  Vec2::new((column as f32 + 0.5) * TILE, (row + 1) as f32 * TILE)
}

#[derive(Default)]
struct Level {
  player: Option<Entity>,
  coins: u32,
  deaths: u32,
}

impl Scene for Level {
  fn on_enter(&mut self, ctx: &mut SceneContext) {
    let coin = ctx.assets().add(Image::solid_rect(8, 8, 255, 220, 60, 255));
    let width = LEVEL.iter().map(|row| row.len()).max().unwrap_or(0);
    let mut cells = Vec::with_capacity(width * LEVEL.len());
    for (row, line) in LEVEL.iter().enumerate() {
      for column in 0..width {
        let c = line.as_bytes().get(column).copied().unwrap_or(b'.');
        cells.push(match c {
          b'#' => TileCell::Solid,
          b'=' => TileCell::OneWay,
          b'/' => TileCell::Slope(SlopeCorner::BottomRight),
          b'\\' => TileCell::Slope(SlopeCorner::BottomLeft),
          _ => TileCell::Empty,
        });
        let at = feet(column, row);
        match c {
          b'o' => {
            ctx.world.spawn((
              Transform::from_translation(at - Vec2::new(0.0, TILE / 2.0)),
              Renderable::image(coin.clone()),
              Collider::circle(5.0).as_trigger(),
              Pickup::new(),
            ));
          }
          b'^' => {
            ctx.world.spawn((
              Transform::from_translation(at - Vec2::new(0.0, 4.0)),
              Collider::rect(TILE, 8.0).as_trigger(),
              KillZone::new(),
            ));
          }
          b'F' => {
            // A respawn stands the player on this cell's floor
            ctx.world.spawn((
              Transform::from_translation(at - Vec2::new(0.0, TILE)),
              Collider::rect(TILE, 2.0 * TILE).as_trigger(),
              Checkpoint::new().with_offset(Vec2::new(0.0, TILE - 12.0)),
            ));
          }
          b'P' => {
            let player = ctx
              .world
              .spawn((
                Transform::from_translation(at - Vec2::new(0.0, 12.0)),
                Collider::rect(12.0, 22.0),
                PlatformerMovement::default().with_jump(72.0, 0.38),
                MoveBindings::default(),
                Respawn::here(),
              ))
              .id();
            self.player = Some(player);
          }
          _ => {}
        }
      }
    }
    ctx.world.spawn((
      Transform::IDENTITY,
      TileColliders::from_cells(width as u32, LEVEL.len() as u32, Vec2::splat(TILE), cells),
    ));
  }

  fn update(&mut self, ctx: &mut SceneContext, _dt: f32) -> SceneAction {
    self.coins += ctx.messages::<PickedUp>().len() as u32;
    for killed in ctx.messages::<Killed>() {
      if Some(killed.entity) == self.player {
        self.deaths += 1;
      }
    }
    for reached in ctx.messages::<CheckpointReached>() {
      info!("checkpoint {} reached", reached.checkpoint);
    }
    if let Some(at) = self
      .player
      .and_then(|player| ctx.world.get::<Transform>(player))
      .map(|t| t.translation)
    {
      ctx.camera().follow(at, 0.15);
    }
    SceneAction::Continue
  }
}
```

The coins are drawn by their sprite, since `TileColliders` only collides. A level with art is a Tiled or LDtk map spawned with `MapRoot`, which draws its tiles and collides by itself; the character demo's platformer level is one, an LDtk level whose IntGrid collides (`ryo-tilemap`).

## Pitfalls

- A `RigidBody::dynamic()` on a character: it is not moved (logged). Leave the body out; the controller adds a kinematic one.
- The `Collider` must be on the controller's own entity, not a child.
- Characters get no gravity from `PhysicsConfig`; a bare controller falls only if your code adds gravity.
- Write `Velocity` and `MoveIntent` in the fixed step (`update`, `FixedUpdate` systems), not in per-frame code.
- `MoveBindings` rewrites the whole intent every step: remove it before driving the intent yourself.
- A `Pickup`, `KillZone` or `Checkpoint` on a collider that is not a trigger never fires.
- `Respawn` on a child entity puts it at the point relative to its parent.
- A kill zone or checkpoint on the ground floor never sees a character upstairs: put a pit meant for every storey on `Floor::Every`.
- Messages from the movement presets, the behaviours and physics arrive in the next step's `update`.
- Scale a child sprite for squash and stretch, never the character: its scale is its hitbox's.
