# AGENTS.md - ryo2d-procgen

Procedural generation for Ryo2D (BSP dungeons, cellular caves, noise terrain, random walks, Poisson sampling, WFC, MST corridors), as an optional crate on top of `ryo2d`. The core never depends on it. API, algorithms and presets are covered by the `ryo-procgen` skill.

## Using It

```toml
[dependencies]
ryo2d = { path = "<ryo2d checkout>" }
ryo2d-procgen = { path = "<ryo2d checkout>/crates/ryo2d-procgen" }
```

```rust
use ryo2d::prelude::*;
use ryo2d_procgen::prelude::*;
```

Inside this repository a demo uses `{ path = "../../../crates/ryo2d-procgen" }`. The crate's prelude exports only its own types; `GenerationGrid::to_navigation_grid(cell_size)` converts a result into the core's `NavigationGrid`, and `to_tile_map` / `to_terrain_map` (in `src/tilemap.rs`) into a `TileMap` of a `GridShape` (the latter picks Wang edge tiles, a corner or edge taking the highest-precedence colour of the cells that share it). The generators are square, so the grid is the map's square lattice (`MapGrid::lattice`): orthogonal, isometric and oblique maps take cell `(x, y)` as it is, a staggered map takes each cell at `Lattice::grid_cell` of it (`Placement`: the lattice shifted so the lines start at 0, the cells moved along their lines to start at 0, the map as big as holds them), so cells side by side stay neighbours, and a hexagonal map gives `None` (`procgen_builds_isometric_and_staggered_maps_from_its_square_grid`). Wang positions are worked out in the grid, the lattice.

## Gotchas

- **Random seed by default** - without `with_seed()`, `ProcgenBuilder::build()` picks a random seed. Read it back from `GenerationResult.seed` to reproduce a run.
- **Check WFC results** - `GenerationResult::wfc_result()` reports the last WFC step's `WfcResult` (`None` without a WFC step). On `Contradiction`/`IterationLimit` the grid is only partly collapsed, so regenerate with another seed. The WFC step also replaces the grid from earlier steps.
- **No notifications** - generation is a plain function call that returns its result; the never-written event types were deleted. A game that wants a message defines its own `#[derive(Message)]` type and writes it.

## A Game's Values

No public function panics or loops for ever on a value a game passes; a value with a nearest meaning takes it, one with none makes nothing, and either warns once naming the function and the value. Generation for valid values is unchanged by these guards (same seed, same output).

- **Poisson** - a width, height, radius or `min_distance` that is not finite or is zero or less, or an area needing more than `MAX_POISSON_CELLS` (2^28, set high enough that every size which ran before still runs) lookup cells, gives no points (`no_room_gives_no_points`).
- **BSP** - a largest room size below the smallest is raised to the smallest (`a_largest_room_below_the_smallest_is_raised_to_it`); `room_padding * 2` saturates (`a_padding_too_large_to_double_gives_no_rooms`); a `min_partition_size` of 0 is 1 (`a_smallest_partition_of_zero_is_one`): with 0 a 1x1 partition keeps splitting into 1x0 and 1x1 until `split_depth`, so a deep `split_depth` overflows the stack, while from 1 up splitting stops once a partition is under twice the smallest size.
- **WFC** - candidates whose weights total zero or a total that is not finite are chosen with equal chance (`tiles_that_all_weigh_nothing_are_still_chosen`).
- **Random walk** - a grid with no cell inside its `border_padding` is not walked (`a_grid_too_small_for_its_padding_carves_nothing`).
- **Cell counts** - every grid buffer is sized by `grid::cell_count`, in `usize`, never a `u32` product, and cells are indexed in `usize` (`a_grid_s_cell_count_does_not_wrap`). `fill_rect`, the lines, BSP corridors and walk brushes visit only the cells inside the grid, however large the shape (`a_shape_far_larger_than_the_grid_sets_only_the_cells_inside_it`).
- **Cellular** - steps end early once one changes nothing (the rest would change nothing either) or gives back the grid of two steps before (two grids alternate from then on, and the parity of the steps left picks the one the full count ends on), so a huge `iterations` costs no more than reaching a still or alternating grid (`steps_end_once_the_grid_is_still`, `steps_end_once_two_grids_alternate`; the tests count steps and fail past a bound rather than run on). The result is the grid running every step gives (`steps_give_the_grid_running_every_step_gives`).
