---
name: ryo-procgen
description: The optional ryo2d-procgen crate - dungeons (BSP), caves (cellular), noise terrain, random walks, Poisson sampling, WFC and MST corridors.
metadata:
  version: 2.5.0
---

# Ryo2D Procedural Generation Specialist

You help users generate procedural content with the `ryo2d-procgen` crate: dungeons, caves, terrain, point distributions, and constraint-based patterns.

The crate's types are not in `ryo2d::prelude` (so not in `ryo-api`); its own rustdoc (`crates/ryo2d-procgen/src`) has the full signatures.

## Core Concept

The procgen framework provides multiple algorithms that can be used standalone or chained together:

- **BSP** - Binary Space Partitioning for structured dungeons with rooms
- **Cellular** - Cellular automata for organic caves
- **Noise** - Perlin/Simplex noise for terrain and heightmaps
- **RandomWalk** - Drunkard's walk for organic paths
- **Poisson** - Even point distribution for object placement
- **WFC** - Wave Function Collapse for constraint-based generation
- **MST** - Minimum spanning tree for connecting regions

## Setup

Procedural generation is the optional `ryo2d-procgen` crate; the engine never depends on it. Add it beside `ryo2d` in the game's `Cargo.toml` and import both preludes:

```toml
[dependencies]
ryo2d = { path = "<ryo2d checkout>" }
ryo2d-procgen = { path = "<ryo2d checkout>/crates/ryo2d-procgen" }
```

```rust
use ryo2d::prelude::*;
use ryo2d_procgen::prelude::*;
```

A demo inside the repository uses `{ path = "../../../crates/ryo2d-procgen" }`. The prelude holds the builder, configs, grid and result types, `SeededRng`, `TileType`, `generate_heightmap` and `poisson_points`; `apply_island_gradient`, `poisson_circle` and `poisson_masked` are imported from the crate root.

Generation is a plain function call that returns its result; the crate writes no messages. A game that wants to announce a finished level defines its own `#[derive(Message, Clone)]` type and calls `ctx.write_message(..)`.

## Quick Start with ProcgenBuilder

```rust
use ryo2d::prelude::*;
use ryo2d_procgen::prelude::*;

// Generate a dungeon
let result = ProcgenBuilder::new(64, 64)
    .with_seed(12345)
    .bsp(BspConfig::dungeon_preset())
    .build();

let grid = result.grid();

// Convert to navigation grid for pathfinding
let nav_grid = grid.to_navigation_grid(16.0);
```

## Algorithms

### BSP Dungeons

Binary Space Partitioning creates structured dungeons with rooms and corridors:

<!-- with: use ryo2d_procgen::prelude::*; -->
```rust
let result = ProcgenBuilder::new(64, 64)
    .with_seed(12345)
    .bsp(BspConfig::default()
        .with_room_size(5, 12)
        .with_split_depth(4)
        .with_corridor_width(2)
        .with_extra_connectivity(0.1))
    .build();
```

**Presets:**
- `BspConfig::dungeon_preset()` - Classic dungeon with doors
- `BspConfig::maze_preset()` - Tight maze-like passages
- `BspConfig::halls_preset()` - Open halls with wide corridors

### Cellular Automata Caves

Creates organic cave systems using neighbor-counting rules:

<!-- with: use ryo2d_procgen::prelude::*; -->
```rust
let result = ProcgenBuilder::new(64, 64)
    .with_seed(12345)
    .cellular(CellularConfig::default()
        .with_fill_probability(0.45)
        .with_iterations(5)
        .with_birth_threshold(5)
        .with_survival_threshold(4))
    .build();
```

**Presets:**
- `CellularConfig::cave_preset()` - Open caves with pillars
- `CellularConfig::maze_preset()` - Tighter passages
- `CellularConfig::smooth_cave_preset()` - Fewer isolated walls

### Noise-Based Terrain

Perlin/Simplex noise for terrain and heightmaps:

<!-- with: use ryo2d_procgen::prelude::*; -->
```rust
let result = ProcgenBuilder::new(128, 128)
    .with_seed(12345)
    .noise(NoiseConfig::default()
        .with_noise_type(NoiseType::Simplex)
        .with_scale(0.02)
        .with_octaves(6)
        .with_thresholds(vec![
            NoiseThreshold::new(-0.3, TileType::Water),
            NoiseThreshold::new(0.3, TileType::Floor),
            NoiseThreshold::new(f64::MAX, TileType::Wall),
        ]))
    .build();
```

**Presets:**
- `NoiseConfig::terrain_preset()` - Multi-biome terrain: `Water` (deep), `Custom(1)` (shallow), `Custom(2)` (sand), `Floor` (grass), `Custom(3)` (forest), `Wall` (mountain), `Custom(4)` (snow)
- `NoiseConfig::island_preset()` - Island with water edges
- `NoiseConfig::cave_preset()` - Binary floor/wall noise

**Heightmap generation:**
<!-- with: use ryo2d_procgen::prelude::*; -->
```rust
let mut rng = SeededRng::new(12345);
let heightmap = generate_heightmap(128, 128, &NoiseConfig::default(), &mut rng);
// heightmap is Vec<f32> with values 0.0-1.0
```

**An endless world, a chunk at a time:** `with_offset(x, y)` sets where the heightmap's first cell samples the noise, so a streamed map's generator (`MapStream`, `ryo-tilemap`) samples it at the chunk's own cells by offsetting to the chunk's `first_cell`. A call's values are not normalized to that call (each is the noise at its cell, taken from -1..1 to 0..1), so chunks side by side meet without a seam, and a chunk asked for again comes out the same. Keep the seed the same for every chunk:

<!-- with: use ryo2d_procgen::prelude::*; -->
```rust
let hills = NoiseConfig::new().with_scale(0.045).with_octaves(3);
let stream = MapStream::new(move |request: ChunkRequest| {
  let first = request.first_cell;
  // The chunk's 32 columns, read along one row of the noise
  let at_columns = hills.clone().with_offset(f64::from(first.x), 0.0);
  let heights = generate_heightmap(32, 1, &at_columns, &mut SeededRng::new(2026));
  let mut tiles = ChunkTiles::default();
  for (x, height) in heights.iter().enumerate() {
    // The grass row: from row 20 to row 32
    let top = 20 + (height * 12.0) as i32;
    for y in 0..32 {
      if first.y + y >= top {
        tiles.set("ground", UVec2::new(x as u32, y as u32), Some(Tile::new(0, 0)));
      }
    }
  }
  tiles
});
```

### Random Walk (Drunkard's Walk)

Creates organic paths and caves:

<!-- with: use ryo2d_procgen::prelude::*; -->
```rust
let result = ProcgenBuilder::new(64, 64)
    .with_seed(12345)
    .random_walk(RandomWalkConfig::default()
        .with_steps(2000)
        .with_brush_size(2)
        .with_walker_count(3)
        .with_momentum(0.3)
        .with_diagonal(false))
    .build();
```

### Poisson Disk Sampling

Even point distribution for spawning objects:

<!-- with: use ryo2d_procgen::prelude::*; -->
```rust
// Standalone function (not in builder)
let points = poisson_points(
    800.0, 600.0,
    &PoissonConfig::default().with_min_distance(50.0),
    12345
);

for (x, y) in points.iter() {
    // Spawn tree/enemy/item at (x, y)
}
```

`poisson_points` returns a `PoissonResult`: `.points` (`Vec<(f32, f32)>`), `.iter()`, `.len()`, `.to_grid_coords(cell_size)`.

**Variants** (`poisson_circle` and `poisson_masked` are not in the prelude; import them from `ryo2d_procgen`):
<!-- with: use ryo2d_procgen::prelude::*; -->
<!-- given: center_x: f32, center_y: f32, radius: f32, width: f32, height: f32, config: ryo2d_procgen::PoissonConfig -->
```rust
use ryo2d_procgen::{poisson_circle, poisson_masked};

let mut rng = SeededRng::new(12345);

// Points within a circle
let points = poisson_circle(center_x, center_y, radius, &config, &mut rng);

// Points with custom mask
let points = poisson_masked(width, height, &config, &mut rng, |x, y| {
    // Return true if point is valid at (x, y)
    x > 100.0 && y > 100.0
});
```

### Wave Function Collapse

Constraint-based tile pattern generation:

<!-- with: use ryo2d_procgen::prelude::*; -->
```rust
let result = ProcgenBuilder::new(32, 32)
    .with_seed(12345)
    .wfc(WfcConfig::simple_preset())
    .build();
```

**Custom tile rules:**
<!-- with: use ryo2d_procgen::prelude::*; -->
```rust
const FLOOR: u32 = 0;
const WALL: u32 = 1;

let config = WfcConfig::new()
    .with_tile(
        WfcTile::new(FLOOR, TileType::Floor)
            .with_weight(2.0)
            .allow_self_adjacent()
            .allow_all_directions(WALL)
    )
    .with_tile(
        WfcTile::new(WALL, TileType::Wall)
            .with_weight(1.0)
            .allow_self_adjacent()
            .allow_all_directions(FLOOR)
    )
    .with_backtracking(true);
```

Collapse grows outward from one cell, which suits connected structures. `.with_seed_spacing(10)` starts from about one random cell per 10x10 area instead, so several regions grow and meet (`simple_preset` does this).

## Chaining Algorithms

Combine multiple algorithms in a pipeline:

<!-- with: use ryo2d_procgen::prelude::*; -->
```rust
let result = ProcgenBuilder::new(64, 64)
    .with_seed(12345)
    .bsp(BspConfig::default())
    .cellular_smooth(CellularConfig::default().with_iterations(2))
    .border(TileType::Wall, 2)
    .build();
```

**Available pipeline steps:**
- `.bsp(config)` - Generate BSP dungeon
- `.cellular(config)` - Generate cellular cave
- `.cellular_smooth(config)` - Smooth existing grid with cellular rules
- `.noise(config)` - Generate noise terrain
- `.random_walk(config)` - Generate/apply random walk
- `.wfc(config)` - Generate WFC pattern
- `.connect_mst(config)` - Connect regions with MST
- `.fill(tile)` - Fill entire grid with tile
- `.border(tile, thickness)` - Add border around grid
- `.transform(fn)` - Custom transformation

## Core Types

### TileType

<!-- with: use ryo2d_procgen::prelude::*; -->
```rust
pub enum TileType {
    Empty,
    Floor,
    Wall,
    Door,
    Water,
    Custom(u32),  // For game-specific tiles
}
```

### GenerationGrid

<!-- with: use ryo2d_procgen::prelude::*; -->
<!-- given: result: ryo2d_procgen::GenerationResult, x: i32, y: i32, cell_size: f32 -->
```rust
let mut grid = result.into_grid();

// Access tiles
let tile = grid.get(x, y);
grid.set(x, y, TileType::Floor);

// Iterate
for (x, y, tile) in grid.iter() {
    // ...
}

// Count tiles
let floor_count = grid.count_type(TileType::Floor);

// Get regions (rooms, caves)
for region in grid.regions() {
    let (cx, cy) = region.center;
    let bounds = region.bounds;
}

// Convert to navigation grid
let nav_grid = grid.to_navigation_grid(cell_size);
```

### SeededRng

Deterministic random number generator:

<!-- with: use ryo2d_procgen::prelude::*; -->
```rust
let mut rng = SeededRng::new(12345);

// Random values
let f: f32 = rng.random();
let i = rng.gen_range(0..100);
let b = rng.gen_bool(0.5);

// Derive child RNG (for parallel generation)
let mut child_rng = rng.derive();

// Get/reset seed
let seed = rng.seed();
rng.reset();  // Return to initial state

// Random seed from system entropy
let mut rng = SeededRng::from_entropy();
```

## Seed Reproducibility

All algorithms are deterministic - same seed produces same output. Without `with_seed()`, `build()` picks a random seed; read it back from `result.seed` to reproduce a run.

<!-- with: use ryo2d_procgen::prelude::*; -->
```rust
// These produce identical results
let grid1 = ProcgenBuilder::new(64, 64)
    .with_seed(12345)
    .bsp(BspConfig::default())
    .build();

let grid2 = ProcgenBuilder::new(64, 64)
    .with_seed(12345)
    .bsp(BspConfig::default())
    .build();
```

## Integration with Navigation

`GenerationGrid::to_navigation_grid(cell_size)` builds the core's `NavigationGrid`: `Floor`, `Door` and `Custom` cells are walkable, `Water` is difficult (cost 2), `Wall` and `Empty` are blocked.

<!-- with: use ryo2d_procgen::prelude::*; -->
<!-- given: start_x: f32, start_y: f32, goal_x: f32, goal_y: f32 -->
```rust
let result = ProcgenBuilder::new(64, 64)
    .with_seed(12345)
    .bsp(BspConfig::default())
    .build();

// Each procgen cell becomes a 16x16 pixel navigation cell
let nav_grid = result.grid().to_navigation_grid(16.0);

// World-space start and goal
let path = Pathfinder::new().find_path(&nav_grid, start_x, start_y, goal_x, goal_y);
```

## Tile Maps

`GenerationGrid::to_tile_map` turns a result into a `TileMap` of one tile layer, `"tiles"`, on the grid shape it is given. Spawn it with `MapRoot` and it draws, collides and edits like a map a designer made. `tile_of` gives each `TileType` a tile id in the tileset (`None` leaves the cell empty); on an orthogonal map row 0 of the grid is the map's top row:

<!-- with: use ryo2d_procgen::prelude::*; -->
<!-- given: result: ryo2d_procgen::GenerationResult, tileset: Handle<Tileset> -->
```rust
let Some(map) = result.grid().to_tile_map(
  GridShape::Orthogonal,
  UVec2::splat(16),
  TilesetSource::Asset(tileset.clone()),
  |tile| match tile {
    TileType::Wall => Some(0),
    TileType::Floor => Some(1),
    _ => None,
  },
) else {
  return;
};
let map = ctx.assets().add(map);
ctx.world.spawn(MapRoot::new(map));
```

The generators are square, and the grid is the map's square lattice (`MapGrid::lattice`, `ryo-tilemap`), so it converts to orthogonal, isometric, staggered and oblique maps, and cells side by side in the grid are neighbours on every one of them:

- **Orthogonal, isometric and oblique:** the map is as big as the grid and cell `(x, y)` is the map's `(x, y)`. On an isometric map the grid's rows run down to the right as diamonds, so the whole grid stands as one big diamond.
- **Staggered:** its lattice is indexed otherwise, so each cell goes to its lattice cell's map cell (`Lattice::grid_cell`). The grid's rectangle stands as a diamond on a staggered map just big enough to hold it: a `w` x `h` grid takes `w + h - 1` lines (rows on a map staggered along y, columns along x) of about `(w + h) / 2` cells, and the cells outside the diamond stay empty.
- **Hexagonal:** `None`. A hexagon has six neighbours, so a square grid has no place on one.

<!-- with: use ryo2d_procgen::prelude::*; -->
<!-- given: result: ryo2d_procgen::GenerationResult, tileset: Handle<Tileset> -->
```rust
let diamonds = GridShape::Staggered { axis: StaggerAxis::Y, index: StaggerIndex::Odd };
let Some(map) = result.grid().to_tile_map(
  diamonds,
  UVec2::new(64, 32),
  TilesetSource::Asset(tileset.clone()),
  |tile| (tile == TileType::Floor).then_some(1),
) else {
  return;
};
let map = ctx.assets().add(map);
ctx.world.spawn(MapRoot::new(map));
```

`to_terrain_map` picks edge and corner tiles from a Wang set the designer made in Tiled, so a cave's rim or a coast joins up. The caller passes the set (`Tileset::wang_set(name)` on the loaded tileset), so generating stays a plain function of the grid. `color_of` names the set's colour each type is drawn as; `None`, or a name the set lacks, is empty:

<!-- with: use ryo2d_procgen::prelude::*; -->
<!-- given: result: ryo2d_procgen::GenerationResult, tileset: Handle<Tileset>, loaded: Tileset -->
```rust
let Some(ground) = loaded.wang_set("ground") else { return };
let Some(map) = result.grid().to_terrain_map(
  GridShape::Orthogonal,
  UVec2::splat(16),
  TilesetSource::Asset(tileset.clone()),
  ground,
  |tile| match tile {
    TileType::Floor => Some("floor"),
    TileType::Water => Some("water"),
    _ => None,
  },
) else {
  return;
};
let map = ctx.assets().add(map);
ctx.world.spawn(MapRoot::new(map));
```

A Wang position sits between cells, so it must pick one of their colours: a corner takes the highest-precedence colour of the up to four cells that meet there, an edge the higher of its two. Precedence is the set's colour order in Tiled (a higher colour covers a lower one, and every colour covers empty); outside the grid is empty. Adjacent cells then agree on what they share, so the tiling has no seams wherever the set has tiles. The visible effect: the higher colour grows half a cell into the lower one, and a one-cell strip of a lower colour between two higher ones is covered. Order the colours in Tiled to choose. A cell the set has no exact tile for (an incomplete set) takes the closest tile that fits, as Tiled's terrain brush picks it (`WangSet::best_tile`); only a cell no tile fits, or that the empty cell fits best, is left empty. A corner set is asked only for corners, an edge set only for edges. The corners and edges are worked out in the grid, the square lattice, so on an isometric or staggered map a cell's top edge is the side it shares with the cell above it in the grid, its diamond's top-right side. It takes the same grid shapes as `to_tile_map`, and returns `None` for a hexagonal one.

## Spawning Sprites

To place sprites instead of a map: grid cells are integer coordinates; multiply by your tile size for world positions. Sprites are centred on their `Transform` by default, so a tile drawn by its centre sits half a tile in:

<!-- with: use ryo2d_procgen::prelude::*; -->
<!-- given: result: ryo2d_procgen::GenerationResult, wall: Handle<Image> -->
```rust
const TILE: f32 = 16.0;

for (x, y) in result.grid().iter_type(TileType::Wall) {
  let position = Transform::from_xy(x as f32 * TILE + TILE / 2.0, y as f32 * TILE + TILE / 2.0);
  ctx.world.spawn((position, Renderable::image(wall.clone()))); // wall: a Handle<Image>
}
```

Use `.with_anchor(Anchor::TopLeft)` on the `Renderable` to place tiles by their corner instead.

## Common Patterns

### Dungeon with Connected Rooms

<!-- with: use ryo2d_procgen::prelude::*; -->
```rust
let result = ProcgenBuilder::new(64, 64)
    .with_seed(12345)
    .bsp(BspConfig::dungeon_preset())
    .connect_mst(MstConfig::default().with_extra_connectivity(0.15))
    .build();
```

### Cave System

<!-- with: use ryo2d_procgen::prelude::*; -->
```rust
let result = ProcgenBuilder::new(64, 64)
    .with_seed(12345)
    .cellular(CellularConfig::cave_preset())
    .build();

// Single connected cave (keep_largest_only is true by default)
```

### Island Terrain

<!-- with: use ryo2d_procgen::prelude::*; -->
```rust
use ryo2d_procgen::apply_island_gradient;

let result = ProcgenBuilder::new(64, 64)
    .with_seed(12345)
    .noise(NoiseConfig::island_preset())
    .build();
let mut grid = result.into_grid();
apply_island_gradient(&mut grid, 0.3);  // Water at edges
```

### Spawn Points with Minimum Distance

<!-- with: use ryo2d_procgen::prelude::*; #[derive(Component, Default)] struct Enemy; -->
<!-- given: level_width: f32, level_height: f32, seed: u64 -->
```rust
let spawn_points = poisson_points(
    level_width, level_height,
    &PoissonConfig::default().with_min_distance(100.0),
    seed
);

for &(x, y) in spawn_points.iter() {
    ctx.world.spawn((Transform::from_xy(x, y), Enemy::default()));
}
```

### Custom Tile Transformation

<!-- with: use ryo2d_procgen::prelude::*; -->
```rust
let result = ProcgenBuilder::new(64, 64)
    .with_seed(12345)
    .noise(NoiseConfig::terrain_preset())
    .transform(|x, y, tile| {
        // Add rivers at certain positions
        if x % 20 == 0 && tile == TileType::Floor {
            TileType::Water
        } else {
            tile
        }
    })
    .build();
```

## GenerationResult

<!-- with: use ryo2d_procgen::prelude::*; -->
```rust
let result = ProcgenBuilder::new(64, 64)
    .with_seed(12345)
    .bsp(BspConfig::default())
    .build();

// Access result data
let grid = result.grid();           // &GenerationGrid
let seed = result.seed;             // u64
let algorithm = &result.algorithm;  // String
let duration = result.duration_ms;  // u64
let grid = result.into_grid();      // GenerationGrid (consumes result)
```

## Values With No Room

No generator panics on a value a game passes; one with no meaning makes nothing, and each warns once in the log naming the function and the value:

- **Poisson** (`poisson_points`, `poisson_circle`, `poisson_masked`): a width, height, radius or `min_distance` that is not finite or is zero or less gives no points, as does an area needing more than 2^28 lookup cells (one per `min_distance / √2` square, so a tiny distance over a huge area; a 4000x3000 area at distance 1 needs about 24 million).
- **BSP**: a largest room size below the smallest is raised to the smallest; a padding too wide for a partition leaves it without a room; a `min_partition_size` of 0 is 1 (with 0, a deep `split_depth` would split forever-thin partitions until the stack overflowed), so a seed's dungeon at 0 differs from what it was.
- **Random walk**: a grid with no cell inside its `border_padding` is left uncarved.
- **WFC**: tiles whose weights total zero (or not a finite number) are chosen with equal chance.
- **Sizes**: a grid of width or height 0 is empty; huge sizes never wrap a count, though a grid still needs the memory for its cells.

## Performance Tips

1. **Use appropriate grid sizes** - 64x64 to 256x256 is typical
2. **Limit WFC iterations** - Set `max_iterations` to prevent long runs, and check `result.wfc_result()`: `Some(WfcResult::IterationLimit)` or `Some(WfcResult::Contradiction)` means the grid is only partly collapsed (regenerate with another seed)
3. **Cellular iterations** - 4-7 iterations usually sufficient
4. **Poisson min_distance** - Larger distance = fewer points = faster
5. **BSP split_depth** - Higher depth = more rooms = slower
