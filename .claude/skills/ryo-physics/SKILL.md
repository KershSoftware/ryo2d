---
name: ryo-physics
description: Rapier2D physics integration - bodies, colliders, one-way colliders, layers, masks and floors (storeys), triggers, joints, queries, contact state and collision messages.
metadata:
  version: 3.10.0
---

# Ryo2D Physics Specialist

You help users add Rapier2D physics to their games: rigid bodies, colliders, joints, spatial queries and collision messages.

**For complete API signatures, see the `ryo-api` skill.** Players, enemies and anything that walks (the character controller, movement presets, pickups, kill zones, checkpoints and tile levels): the `ryo-character` skill. Levels from Tiled and LDtk, whose tiles collide by themselves: the `ryo-tilemap` skill.

## How it runs

An entity enters the simulation when it has a `Collider`, with or without a `RigidBody` (a collider with no body above it is a fixed collider). The engine does the rest in `FixedSet::Physics`, once per fixed step, after the scene's `update`, the scene's fixed systems and `FixedSet::Movement` (the gameplay systems: movement presets, knockback, trigger behaviours, tile maps' collision kept in step with their tiles, tile collider rebuilds):

1. Forget what went away (despawned or removed bodies, colliders, joints) and what was disabled.
2. Register new bodies, bring colliders and the game's `Transform` / `Velocity` edits in line, sweep every character (`CharacterController`) by its `Velocity`, make new joints.
3. Step by the fixed timestep (`[system] fixed_hz` in Ryo.toml or `EngineBuilder::fixed_hz`, default 60 Hz). Slow motion runs fewer steps; pause and hitstop run none.
4. Write simulated bodies back into `Transform`, `Velocity` and `AngularVelocity` (ordinary component changes, so propagation and rendering see them move).
5. Send `CollisionStarted` / `CollisionStopped` / `TriggerEntered` / `TriggerExited` / `ContactForce` / `JointBroken` messages, and update every trigger's `TriggerContents`.

Disabled bodies, colliders and joints (`Disabled`, used by `Pool`) leave the simulation; on re-enable they return with the `Transform`, `Velocity`, `RigidBody`, `Collider` and `Joint` edits made meanwhile.

Physics pauses while the top scene's `is_physics_paused()` returns `true`, and while a pushed scene on top of another does not return `true` from `updates_below()`. Forces and impulses queued meanwhile accumulate and apply together at the next step.

One frame adds at most `max_delta` (250 ms) of game time after speed scaling, so a 250 ms stall at 60 Hz runs 14 fixed steps (at most 15), never a pile-up.

Units are pixels (`PhysicsConfig::pixels_per_meter` pixels = 1 Rapier metre, default 100, converted internally). +Y is down.

## Which body kind

`RigidBody::dynamic()` (the default), `RigidBody::fixed()`, `RigidBody::kinematic()`:

| Kind | Use it for | How it moves |
|---|---|---|
| Fixed | Walls, floors, level geometry | Never; writing its `Transform` teleports it but carries nothing. A bare `Collider` is fixed too |
| Kinematic | Moving platforms, doors, lifts; characters (`CharacterController` makes one) | Only by the game, never pushed by contacts |
| Dynamic | Crates, balls, debris, anything physics should push | Gravity, contacts, forces, impulses and joints |

```rust
// Dynamic prop
ctx.world.spawn((
  Transform::from_xy(200.0, 100.0),
  RigidBody::dynamic(),
  Collider::rect(32.0, 32.0).with_restitution(0.2),
));

// Fixed floor: no body needed
ctx.world.spawn((
  Transform::from_xy(400.0, 575.0),
  Collider::rect(800.0, 50.0),
));

// Platform that travels to its Transform over the step, carrying what rides it
let platform = ctx.world.spawn((
  Transform::from_xy(200.0, 400.0),
  RigidBody::kinematic(),
  Collider::rect(100.0, 20.0),
)).id();

// A player: the character controller adds a kinematic body and sweeps it by
// its Velocity (see ryo-character)
ctx.world.spawn((
  Transform::from_xy(100.0, 100.0),
  CharacterController::platformer(),
  Collider::rect(14.0, 26.0),
));

// A rolling, tumbling body that physics pushes around: dynamic
ctx.world.spawn((
  Transform::from_xy(100.0, 100.0),
  RigidBody::dynamic().with_ccd(),
  Collider::circle(12.0).with_friction(0.8),
));
```

`RigidBody` fields and builders: `gravity_scale` (`with_gravity_scale`), `linear_damping`, `angular_damping`, `lock_rotation()`, `ccd` (`with_ccd`), `can_sleep` (`never_sleep()`), `dominance` (`with_dominance`: a higher one pushes lower ones and is never pushed back). Settings that do not apply to a kind are ignored. Mass comes from the colliders. Edit a `RigidBody` freely: it applies in place on the next step, keeping contacts and sleep. A `RigidBody` brings `Transform`, `Velocity` and `AngularVelocity` with it.

Moving bodies:

- **Dynamic**: set `Velocity` / `AngularVelocity` (the body's own for a jump or a launch), or use forces and impulses. Writing `Transform` teleports it. Physics writes pose and velocities back every step the body is awake; asleep bodies write zero velocities on the step they fall asleep.
- **Kinematic**: write `Transform` (it travels there over the step) or `Velocity` / `AngularVelocity` (input only, never read back). When both are written in one step the `Transform` wins, but a `Transform` write that leaves the pose unchanged does not count. Moving its parent counts as a `Transform` write: under a parent the game moves, its velocity is not applied that step. So a game that keeps its own movement velocity must not store it in the engine's `Velocity` on a kinematic body; keep it in a game component and write `Transform` from it. Characters are the exception: the controller sweeps their `Velocity` and writes the real velocity back, and a `Transform` write teleports a character rather than moving it there over the step (its `CharacterState` resets and it moves on by its `Velocity` from the new pose that step; `ryo-character`).
- Making a dynamic body kinematic or fixed drops the velocity physics wrote back; a velocity the game set in the same tick is kept.

## Colliders and shapes

<!-- given: a: Vec2, b: Vec2, c: Vec2, d: Vec2 -->
```rust
Collider::rect(32.0, 64.0);                       // width, height
Collider::circle(16.0);                           // radius
Collider::capsule(40.0, 10.0);                    // total height (ends included), radius; upright
Collider::polygon([Vec2::new(0.0, -20.0), Vec2::new(20.0, 20.0), Vec2::new(-20.0, 20.0)]); // convex hull
Collider::segment(Vec2::ZERO, Vec2::new(100.0, 0.0));
Collider::polyline([a, b, c, d]);                 // open chain: terrain, outlines
Collider::segments([a, b, c, d], [[0, 1], [2, 3]]); // edges by point index, joined or not
Collider::circle(32.0).as_trigger();              // detects overlaps, never pushes
Collider::rect(96.0, 8.0).one_way();              // solid only from above (its own up); bodies pass up through it
Collider::rect(8.0, 96.0).one_way_towards(Vec2::NEG_X); // solid only from the left; the direction turns with the collider
Collider::rect(20.0, 8.0).with_offset(12.0, 0.0); // hitbox to the right of the origin
Collider::rect(40.0, 8.0).with_rotation(0.3)     // turned relative to the entity
```

- A collider is centred on its entity's origin plus `offset`, turned by `rotation`. With the default `Anchor::Center` that is the sprite's centre, so a 32x32 sprite takes `Collider::rect(32.0, 32.0)` with no offset; a top-left-anchored sprite needs the offset of half its size.
- `ColliderShape` is the data (`Rect { size }`, `Circle { radius }`, `Capsule { height, radius }`, `Polygon { points }`, `Segment { a, b }`, `Polyline { points }`, `Segments { points, segments }`); `Collider::shape` holds it and queries take it.
- Concave shapes are several colliders. **Compound shapes**: give a body child entities that each carry a `Collider`; every collider attaches to the nearest body at or above it, and the body's mass is their sum. (Walls of a room: a fixed body with a collider child per wall.)
- A degenerate shape (zero or negative size, a polygon with fewer than three points, a zero-length segment) or a zero scale takes the collider out of the simulation (logged once); it comes back when fixed or when the scale grows.
- `Collider::world_bounds(&GlobalTransform) -> (min, max)` gives the box where physics simulates it.

### One-way colliders

`one_way()` is solid only against things arriving from above, `one_way_towards(direction)` from that side (a direction in the collider's own space, so it turns with the collider; zero is solid from every side, logged once). Dynamic bodies meet it through the solver's contacts: they pass up through it and rest on top. A character is held only when it starts its move entirely on the solid side, so it jumps up through and lands once clear, and `CharacterController::drop_through` drops it through the one underfoot. Tilt a one-way platform by turning the collider, not by sloping a polygon's top. Details: `ryo-character`.

### Composite tiles

`CompositeTileBuilder::build_with_collider(images)` returns the tile and a rect `Collider` already offset to cover all the parts. It reads the parts' sizes from the image store (a part not loaded counts as zero), so load its images with `load_now` first:

<!-- given: cap_sprite: Handle<Image>, body_sprite: Handle<Image> -->
```rust
let (composite, collider) = CompositeTileBuilder::new()
  .cap(cap_sprite, 0.0, 0.0)
  .body_tiled(body_sprite, 0.0, 32.0, TileDirection::Down, 128.0)
  .build_with_collider(ctx.world.resource::<Assets<Image>>());

ctx.world.spawn((Transform::from_xy(100.0, 50.0), RigidBody::fixed(), composite, collider));
```

### Tile maps

A `TileColliders` grid (`ryo-character`, Tile colliders), which a tile map keeps for its colliding layers (`ryo-tilemap`, Collision), builds its own colliders as child entities:

- **Outlines, not cells:** solid, slope and shape cells merge into seamless outlines, so a long floor is one edge and nothing catches where two tiles meet. An authored shape (`CellShape`, from a tile's collision shapes in Tiled) joins the trace as solid cells do: where it meets a neighbour's edges along their shared side they cancel, so a row of half blocks or a ramp of shapes over solid ground is one outline. One-way cells and the top edges of one-way shapes make one-way segments, merged with those they line up with. Outlines are hollow: a body inside one is not pushed out.
- **Packed by area:** the outlines starting in each 32 x 32-cell chunk are one collider (a `ColliderShape::Segments`, or a closed `Polyline` when the chunk starts one outline), and so are a chunk's flat one-way runs along one row, so a map's collider count follows its area, not its islands. Each collider's entity sits at its chunk's top-left, its points relative to it, so read its world geometry through its `GlobalTransform` (`Collider::world_bounds(global)`), never its points alone.
- **Any size, signed cells:** cells are `IVec2`s stored by chunk, so a 10,000 x 64 level built with `TileColliders::new` collides, and `TileColliders::unbounded(tile_size)` holds negative cells too. A cell collides within 186,411 cells of (0, 0) on either axis (about 3 million px of 16 px tiles); `set` refuses one past that, logging it once. That reach is where the outline lattice's 32-bit points run out, not where f32 positions stay precise: a `Transform`'s f32 pixels are an eighth of a pixel apart a million px out (2^20), a quarter of a pixel at the reach (Rapier's f32 metres about 0.2 px), and a whole pixel past 8.4 million px (2^23), so slow movement steps visibly well before the reach; keep precise play within about a million px of the origin.
- **Cells of other shapes:** `with_lattice(to_pixel)` places the cells through an `Affine2` from lattice units (cell (x, y) is the unit square at (x, y), y down) to the grid's space, instead of `tile_size` rectangles from the origin: a tile map's isometric, staggered and oblique layers do this with their grid's `Lattice::to_pixel` (`ryo-tilemap`, Collision), so diamonds and skewed cells merge into outlines along their own sides. The outlines are traced on the lattice's squares as always and their points mapped through it before the colliders are built, so the parts stay unturned and unscaled at their chunks' corners (physics builds their shapes ahead, which a sheared parent would stop, and one-way directions stay true). `lattice()` reads it back; `tile_size` is then only what the grid reports. A lattice that is not finite, or folds its cells flat, builds nothing (logged once). `NavigationGrid::block_tiles(&tiles, to_world)` reads such cells, as it does a hexagonal map's, by their outlines in the world: each blocking cell blocks every navigation cell whose outline shares area with it, or, on a grid over the layer's own cells (`NavigationGrid::for_layer`), just its own cell.

```rust
// A wall of isometric diamonds, 64 x 32, built by hand: lattice row 0, cells 0 to 9
let diamonds = MapGrid::new(GridShape::Isometric, UVec2::new(64, 32));
if let Some(lattice) = diamonds.lattice() {
  let mut wall = TileColliders::unbounded(Vec2::new(64.0, 32.0)).with_lattice(lattice.to_pixel);
  for x in 0..10 {
    wall.set(IVec2::new(x, 0), TileCell::Solid);
  }
  ctx.world.spawn((Transform::IDENTITY, wall));
}
```

- **Edits reshape in place:** a changed cell retraces only the outlines through it, and only the colliders of the chunks whose outlines changed take their new shape, keeping their entity and their Rapier collider. Contacts carry through: a body resting anywhere on the map keeps resting, a character keeps its `CharacterState::floor`, and no `CollisionStopped` / `CollisionStarted` is sent for anything still touching. A collider is spawned only when its chunk gains its first outline, and despawned only when it loses its last.
- **Which entity:** with no body on the map each part is its own fixed body, so collision messages, `CharacterHit` and `CharacterState::floor` name the part; its parent holds the `TileColliders` (a map's root, or a layer that collides on its own). With a kinematic `RigidBody` on that entity (or above it) they name the body, and the whole map moves.
- **Ties with moving floors:** a character level with both fixed ground (a map's) and a kinematic or dynamic body (a moving platform) stands on the moving one and rides it, whichever collider was made first.

## Materials

`with_friction` (default 0.5; 0 is ice), `with_restitution` (default 0; 1 bounces back fully), `with_density` (mass per square metre, default 1), `with_mass` (overrides density for this collider). Two surfaces combine as: friction the geometric mean, restitution the larger. A 100x100 px box at density 1 weighs 1; read a body's mass with `physics.mass(entity)`.

## Layers and masks

`layer` is the bits a collider is on (default `1`), `mask` the bits it interacts with (default all). **Two colliders interact only if each one's layer is in the other's mask** (the AND rule). A one-sided mask is not enough.

| Collider | layer | mask | Meant to meet |
|---|---|---|---|
| player | `0b0001` | `0b0110` | enemies and walls |
| enemy | `0b0010` | `0b1101` (with the bullet bit) | player, walls and player bullets |
| wall | `0b0100` | `0b0011` | player and enemies |
| player bullet | `0b1000` | `0b0010` | enemies only (needs the enemy mask `0b1101`, see below) |

Check each pair both ways:

- Player and enemy meet: the enemy's layer `0b0010` is in the player's mask `0b0110`, and the player's layer `0b0001` is in the enemy's mask `0b1101`.
- Player bullet and enemy meet because the enemy's mask is `0b1101`: the enemy's layer `0b0010` is in the bullet's mask and the bullet's layer `0b1000` is in the enemy's mask. With the enemy mask `0b0101` they would not, since both sides must agree.
- Player bullet and wall never meet as listed: the wall's mask `0b0011` lacks `0b1000`, and the bullet's mask lacks the wall's `0b0100`. Both sides must agree.

Use constants:

```rust
const PLAYER: u32 = 1 << 0;
const ENEMY: u32 = 1 << 1;
const WALL: u32 = 1 << 2;
Collider::circle(8.0).with_layer(PLAYER).with_mask(ENEMY | WALL)
```

Queries use `QueryFilter::with_mask`, which is matched against the collider's layer only.

### Floors (storeys)

Storeys (raised ground, an upper floor, a bridge) have a filter of their own, independent of the 32 layer and mask bits, which stay yours. `Floor::On(n)` puts an entity on storey `n`; `Floor::GROUND` (`On(0)`) is where everything without a `Floor` is, and `Floor::Every` puts an entity on every storey at once. **Colliders on floors that do not meet never interact**: no contacts, no collision or trigger messages, and a character's sweep passes through. A floor meets its own number, and `Every` meets all of them (`a.meets(b)`). The layer and mask test still applies to the pairs that do meet. (`Floor` is a storey; `CharacterState::floor` and `on_floor` are the ground underfoot.)

- A collider is on its own entity's `Floor`, else its body's (so a body's `Floor` covers the colliders on its children), else the ground floor. A tile grid's parts are on `TileColliders::floor` (`with_floor`; the ground floor by default), never on the map entity's `Floor` or its body's: a `Floor` on the map entity unlike its `floor` is warned of once in the log.
- Insert, change or remove `Floor` at any time: the next step filters again, pairs at rest included, so a crate sleeping on a ledge falls when either moves to another storey.
- Only colliders on a storey above the ground (not on `Every`) are checked, which turns off Rapier's reuse of their pairs' contacts from step to step; pairs on the ground floor cost what they always did.
- On a tile map's stairs a `Climber` changes its own `Floor` halfway along the run, before that step's physics (`ryo-tilemap`, Stairs; `ryo-character`, Climbing between storeys).

<!-- given: x: f32, y: f32 -->
```rust
// A crate on the first storey up, and a pressure plate that every storey sets off
ctx.world.spawn((
  Transform::from_xy(x, y),
  RigidBody::dynamic(),
  Collider::rect(16.0, 16.0),
  Floor::On(1),
));
ctx.world.spawn((
  Transform::from_xy(x, y + 40.0),
  Collider::rect(32.0, 8.0).as_trigger(),
  Floor::Every,
));
```

## Triggers

`as_trigger()` colliders detect but never push. A trigger overlap is not a collision: it sends `TriggerEntered` / `TriggerExited` (once per body, however many colliders it has, with its trigger colliders counted apart from its solid ones; `actor()` is the body that entered or left) and shows in `physics.overlaps(zone)`; the engine also keeps a `TriggerContents` component on every trigger (added after its first step), listing the bodies inside in entry order (`entities()`, `contains(e)`, `len()`, `is_empty()`). Pickups, zones, pressure plates and sensors are triggers on a fixed body (or no body). Two overlapping triggers each get a message. What can set a trigger off is the layer and mask test and the floor, as for any pair: a trigger on one storey sees nothing on another, and one on `Floor::Every` sees every storey.

Ready-made behaviours go on trigger colliders: `Pickup`, `KillZone` and `Checkpoint` with `Respawn` (`ryo-character`).

## Messages

Read with `ctx.messages::<T>()` in a scene (`MessageReader<T>` in systems); a contact from step N reaches step N+1's `update`.

- `CollisionStarted { a, b, body_a, body_b, contact: Option<Contact> }` and `CollisionStopped { a, b, body_a, body_b }`: solid contact only. `a`/`b` are the colliders, `body_a`/`body_b` their bodies (a collider with no body is its own). `contact` is `Contact { point, normal }`, the first contact, the normal pointing from `a` to `b`. The order of `a` and `b` is unspecified: use `involves(entity)` (collider or body), `other(entity) -> Option<Entity>` (the other side's body) and `other_collider(entity)`.
- `TriggerEntered { trigger, other, other_body }` and `TriggerExited { .. }`: `trigger` is the trigger collider's entity, `other` the collider that entered or left and `other_body` its body (the collider itself when it has none). `actor()` is `other_body`. A body with several colliders enters on its first and exits when its last leaves. On `TriggerExited` either entity may already be despawned.
- A tile map's colliders are child entities packed by chunk (Tile maps, above): with no body on the map, a message names such a part (follow `ChildOf` to the entity holding the `TileColliders`). An edit reshapes parts in place, so nothing is sent for what keeps touching the map; a part spawned or despawned (a chunk's first outline, or its last going), and a whole rebuild, send them as for any collider.
- `ContactForce { a, b, body_a, body_b, force, direction, started }`: sent every step a contact pushes above its collider's `with_force_events(threshold)`. Breakables, impact sounds.
- `JointBroken { joint, a, b }`: a joint exceeded its break force and was removed (its `Joint` component too).

<!-- with: #[derive(Component)] struct Hazard { damage: f32 } -->
<!-- self: player: Entity, health: f32 -->
```rust
for hit in ctx.messages::<CollisionStarted>() {
  if let Some(other) = hit.other(self.player)
    && let Some(hazard) = ctx.world.get::<Hazard>(other)
  {
    self.health -= hazard.damage;
  }
}
for force in ctx.messages::<ContactForce>() {
  if force.force > 500.0 { /* crack the vase */ }
}
```

On `CollisionStopped` either entity may already be despawned: check before you query it.

## Knockback

`Knockback::apply(ctx.world, entity, direction, force)` (see `ryo-animation`) acts by the target's kind: a character is swept by the push (walls stop the part running into them; it is never added to `Velocity`), a dynamic body gets each hit as one change in velocity (`direction * force`, whatever its mass) and physics slows it, a kinematic body without a controller or a fixed body ignores it (logged once), and an entity with no body moves through its `Transform`. It runs in `FixedSet::Movement`, before the step.

## Forces and impulses

Methods on `Physics` (`ctx.physics()`), for dynamic bodies only (others ignore them):

<!-- given: body: Entity, impulse: Vec2, force: Vec2, world_point: Vec2 -->
```rust
ctx.physics().apply_impulse(body, Vec2::new(0.0, -300.0));        // instant, mass * px/s
ctx.physics().apply_impulse_at(body, impulse, world_point);        // off-centre also spins
ctx.physics().apply_angular_impulse(body, 5.0);
ctx.physics().apply_force(body, Vec2::new(500.0, 0.0));            // mass * px/s^2, next step only
ctx.physics().apply_force_at(body, force, world_point);
ctx.physics().apply_torque(body, 20.0);
```

Forces last one step: call them every step for a steady push (a thruster in `update`). Impulses are instant. Both queue until the next step, accumulate while physics is paused and apply together when it resumes.

## Queries

All on `Physics` (`ctx.physics()`, a `Mut` that borrows the context: bind it for several calls), in pixels, and they see the world as the last step left it (a body spawned this tick is not in them yet, and nor is a tile map that landed this frame until its first fixed step has run: place a character on a new map at a point its designer marked, not by casting a ray down to its ground).

```rust,ignore
// Signatures
let filter = QueryFilter::new().excluding(looker); // skips a body (all its colliders) or one collider
let filter = QueryFilter::new().with_mask(WALL | ENEMY).with_triggers();
let filter = QueryFilter::new().on_floor(Floor::On(1)); // storey 1 and colliders on every storey

physics.raycast(origin, direction, max_distance, &filter) -> Option<Hit>
physics.raycast_all(origin, direction, max_distance, &filter) -> Vec<Hit>           // nearest first
physics.shape_cast(&shape, origin, rotation, direction, max_distance, &filter) -> Option<Hit>
physics.overlap_point(point, &filter) -> Vec<Overlap>
physics.overlap_shape(&shape, position, rotation, &filter) -> Vec<Overlap>
physics.nearest(point, max_distance, &filter) -> Option<PointHit>
```

- `QueryFilter` defaults to every layer on every storey and **skips triggers** (a trigger zone does not block a line of sight); `with_triggers()` includes them; `with_mask(bits)` matches colliders whose layer meets the bits; `on_floor(floor)` matches colliders on a floor that meets it (that storey's, and those on `Floor::Every`); `excluding(entity)` can be called repeatedly.
- `Hit { collider, body, point, normal, distance }`. A ray starting inside a collider hits it at distance 0 with a zero normal; a shape that starts overlapping hits at distance 0.
- `Overlap { collider, body }`. `PointHit { collider, body, point, inside }`: `nearest` reports the closest surface point, and `inside` is true when the query point is inside the collider.
- The direction need not be normalised; a zero or non-finite one, or a negative range, returns nothing.

## Contact state

For "am I on the ground", "is anything in this zone":

<!-- given: player: Entity, zone: Entity, platform: Entity, crate_entity: Entity -->
```rust
let physics = ctx.physics();
// Solid contacts after the last step; the entity is a body (all its colliders) or one collider
let on_ground = physics
  .contacts(player)
  .iter()
  .any(|touch| touch.normal.y > 0.7);          // normal points from the entity toward the other side: ground below is (0, +1)
let inside = physics.overlaps(zone);            // Vec<Overlap>: colliders overlapping a trigger, or triggers the entity is inside
                                                // (per collider: one overlapping two of a body's colliders is listed twice)
let touching = physics.in_contact(player, platform); // any collider of `a` touches or overlaps any of `b`
let asleep = physics.is_sleeping(crate_entity);
```

`Touch { collider, body, point, normal, impulse }` (the deepest point, and the step's normal impulse).

## Joints

A `Joint` is its own component on any entity (usually a fresh one); it names two body entities `a` and `b`. Both must be simulated; until then the joint waits (logged once). Despawning a body leaves its joints inert; despawning the joint entity removes the joint.

<!-- given: post: Entity, door: Entity, car: Entity, wheel: Entity, rail: Entity, cart: Entity, hull: Entity, turret: Entity, anchor: Entity, weight: Entity, a: Entity, b: Entity -->
```rust
// Hinge at a world point (b's origin by default)
ctx.world.spawn(Joint::revolute(post, door).at(Vec2::new(300.0, 200.0)).with_limits(-1.2, 1.2));

// Motor-driven wheel
ctx.world.spawn(Joint::revolute(car, wheel).with_motor_velocity(8.0, 5000.0));

// Slider along an axis (in a's frame)
ctx.world.spawn(Joint::prismatic(rail, cart, Vec2::X).with_limits(-100.0, 100.0));

// Weld
ctx.world.spawn(Joint::fixed(hull, turret));

// Rope: at most 120 px between the anchors, slack below
ctx.world.spawn(Joint::rope(anchor, weight, 120.0));

// Spring: rest length, stiffness, damping
ctx.world.spawn(Joint::spring(a, b, 80.0, 40.0, 2.0));
```

Builders: `at(point)`, `with_anchors(a_local, b_local)`, `with_limits(min, max)`, `with_motor_velocity(target, max_force)`, `with_motor_position(target, stiffness, damping)`, `with_collisions()` (the two bodies collide with each other; off by default), `with_break_force(force)`.

- Anchors (`JointAnchor`): `Origins` (default), `World(point)` (from `at`), `Local { a, b }` (from `with_anchors`). Revolute and prismatic pivot at b's origin unless placed; a **fixed joint ignores `with_anchors`** and keeps the relative pose it was made at. Anchors are resolved when the joint is made.
- **Revolute limits and position-motor targets are relative to the bodies' relative angle when the joint was made**: a hinge made at any angle starts at 0, inside its limits. A prismatic's position is the distance between its anchors along the axis.
- Motors: `JointMotor::Velocity { target, max_force }`, `JointMotor::Position { target, stiffness, damping }`. Limits and motors only drive revolute and prismatic joints.
- **Break force measures a sustained pull**, a load held over a step. A sudden jerk may break a joint early or not at all depending on timing and the solver iterations. Breaking removes the joint, sends `JointBroken` and drops its `Joint` component.
- Edit a `Joint` in place (limits, motor, collisions, break force, lengths); changing the bodies, kind or anchors remakes it. Non-finite values are ignored (logged once).

## Units and `PhysicsConfig`

A resource: `ctx.world.get_resource_mut::<PhysicsConfig>()` edits it live, effective next step. `gravity` (default `(0, 980)` px/s², +Y down), `pixels_per_meter` (default 100, see below), `solver_iterations` (default 4; more is stiffer stacks and joints, at a cost). Builders: `with_gravity`, `zero_gravity()` (top-down and space games), `with_pixels_per_meter`, `with_solver_iterations`. Insert it before `run()` with `EngineBuilder::insert_resource`.

Choose `pixels_per_meter` so the game's typical moving bodies are roughly 0.5 to 2 m: Rapier's tolerances, contact padding and sleep thresholds are tuned for that. The default 100 suits sprites of roughly 50 to 200 px; a pixel-art game with 16 to 32 px characters should consider 32 (`PhysicsConfig::default().with_pixels_per_meter(32.0)`). Changing it changes masses (density is per square metre) and those tolerances, not gravity (px/s²).

Density is per square metre: at 100 px/m a 32x32 px box at density 1 weighs about 0.1.

## The F2 overlay

F2 draws Rapier's geometry: green dynamic, orange kinematic, blue fixed (and bare colliders), yellow triggers, magenta joints, red contact points. Sleeping bodies and disabled colliders are dimmed. F3 draws velocity vectors. Both are off when `disable_debug_keys` is set in `Ryo.toml`; `EngineBuilder::show_colliders(true)` turns outlines on at start.

## Hierarchy and scale

- Bodies may sit anywhere in the hierarchy. A collider attaches to the nearest body at or above its entity; a body under a parent writes its local `Transform` through the parent. Rotation is written back continuously.
- Colliders follow the entity's **world** scale, mirroring and rotation. A zero scale takes a collider out until it grows.
- **Squash and stretch belongs on a child sprite**, not on a body with a collider: scaling the body scales the hitbox.
- Put hitboxes, sprites and effects as children of the body entity; give the body the `RigidBody` and the colliders.

## Common patterns

### Collectibles

`Pickup` on a trigger does this for you (`ryo-character`). By hand:

<!-- given: x: f32, y: f32, coin_sprite: Handle<Image> -->
<!-- with: #[derive(Component)] struct Coin { value: u32 } -->
<!-- self: player: Entity, score: u32 -->
```rust
ctx.world.spawn((
  Transform::from_xy(x, y),
  Renderable::image(coin_sprite),
  Collider::circle(12.0).as_trigger(),
  Coin { value: 10 },
));

// in update
for entered in ctx.messages::<TriggerEntered>() {
  if entered.actor() != self.player {
    continue;
  }
  if let Some(coin) = ctx.world.get::<Coin>(entered.trigger) {
    self.score += coin.value;
    ctx.world.despawn(entered.trigger);
  }
}
```

### Jumping

A player is best a character (`PlatformerMovement`, `ryo-character`). A dynamic body jumps by its velocity:

<!-- self: player: Entity -->
```rust
let grounded = ctx.physics().contacts(self.player).iter().any(|t| t.normal.y > 0.7);
if grounded
  && ctx.input.key_pressed(KeyCode::Space)
  && let Some(mut velocity) = ctx.world.get_mut::<Velocity>(self.player)
{
  velocity.dy = -420.0;
}
```

### Teleporting

Write the `Transform`; the body teleports on the next physics step. Call `ctx.world.skip_interpolation(entity)` if the entity is `Interpolated`, so it does not slide there.

## Pitfalls

- Writes in `update` (`Transform`, `Velocity`, edits to components) reach Rapier in the same step's physics set, but what you read in `update` (positions, contacts, queries) is from the previous step: queries and contact state see the world as the last step left it.
- Set `lock_rotation()` on dynamic-body characters, or they tip over on the first slope. A `CharacterController` needs no body at all (it adds a kinematic one) and is not moved on a dynamic one.
- Despawned entities can still appear in `CollisionStopped`; check the entity still exists before using it.
- Do not put a game's movement velocity in `Velocity` on a kinematic body (see above).
- Do not scale a body with a collider for a visual effect; scale a child sprite.
- A `Collider` without a `RigidBody` is fixed: it does not move when its `Transform` changes except by teleport.
- Forces last one step; call them every step.
- Queries see every storey unless you say `on_floor`: a line of sight on the ground floor is blocked by a wall upstairs, or by the rim of a tile map's raised storey (its edge, `ryo-tilemap`), until it does.
- A `Floor` on a parent that is neither a body nor a collider reaches nothing: put it on the body (or the collider). A tile map's parts take `TileColliders::floor`, not a `Floor` on the map.
