//! Cellular automata procedural generation
//!
//! Creates organic cave-like structures using neighbor-counting rules.
//! Similar to Conway's Game of Life but tuned for cave generation.

use super::config::{GridRect, SeededRng, TileType};
use super::grid::{GenerationGrid, RegionType, cell_count};
use std::collections::{HashSet, VecDeque};

/// Configuration for cellular automata generation
#[derive(Debug, Clone)]
pub struct CellularConfig {
  /// Initial probability of a cell being a wall (0.0 to 1.0)
  pub fill_probability: f32,
  /// Number of simulation iterations
  pub iterations: u32,
  /// Number of wall neighbors required for a cell to become a wall
  pub birth_threshold: u32,
  /// Number of wall neighbors required for a wall to stay a wall
  pub survival_threshold: u32,
  /// Keep only the largest connected region
  pub keep_largest_only: bool,
  /// Border padding (cells that are always walls)
  pub border_padding: u32,
  /// The tile type for floors
  pub floor_tile: TileType,
  /// The tile type for walls
  pub wall_tile: TileType,
}

impl Default for CellularConfig {
  fn default() -> Self {
    CellularConfig {
      fill_probability: 0.45,
      iterations: 5,
      birth_threshold: 5,
      survival_threshold: 4,
      keep_largest_only: true,
      border_padding: 1,
      floor_tile: TileType::Floor,
      wall_tile: TileType::Wall,
    }
  }
}

impl CellularConfig {
  pub fn new() -> Self {
    Self::default()
  }

  /// Set the initial fill probability
  pub fn with_fill_probability(mut self, probability: f32) -> Self {
    self.fill_probability = probability.clamp(0.0, 1.0);
    self
  }

  /// Set the number of iterations
  pub fn with_iterations(mut self, iterations: u32) -> Self {
    self.iterations = iterations;
    self
  }

  /// Set the birth threshold
  pub fn with_birth_threshold(mut self, threshold: u32) -> Self {
    self.birth_threshold = threshold.min(8);
    self
  }

  /// Set the survival threshold
  pub fn with_survival_threshold(mut self, threshold: u32) -> Self {
    self.survival_threshold = threshold.min(8);
    self
  }

  /// Set whether to keep only the largest connected region
  pub fn with_keep_largest_only(mut self, keep: bool) -> Self {
    self.keep_largest_only = keep;
    self
  }

  /// Set the border padding
  pub fn with_border_padding(mut self, padding: u32) -> Self {
    self.border_padding = padding;
    self
  }

  /// Use a cave-like preset (open caves with some pillars)
  pub fn cave_preset() -> Self {
    CellularConfig {
      fill_probability: 0.40,
      iterations: 4,
      birth_threshold: 5,
      survival_threshold: 4,
      keep_largest_only: true,
      border_padding: 1,
      floor_tile: TileType::Floor,
      wall_tile: TileType::Wall,
    }
  }

  /// Use a maze-like preset (more walls, tighter passages)
  pub fn maze_preset() -> Self {
    CellularConfig {
      fill_probability: 0.50,
      iterations: 3,
      birth_threshold: 4,
      survival_threshold: 3,
      keep_largest_only: true,
      border_padding: 1,
      floor_tile: TileType::Floor,
      wall_tile: TileType::Wall,
    }
  }

  /// Use a smooth cave preset (fewer isolated walls)
  pub fn smooth_cave_preset() -> Self {
    CellularConfig {
      fill_probability: 0.45,
      iterations: 7,
      birth_threshold: 5,
      survival_threshold: 4,
      keep_largest_only: true,
      border_padding: 1,
      floor_tile: TileType::Floor,
      wall_tile: TileType::Wall,
    }
  }
}

/// Generate a cave using cellular automata
pub fn generate(
  width: u32,
  height: u32,
  config: &CellularConfig,
  rng: &mut SeededRng,
) -> GenerationGrid {
  let mut grid = GenerationGrid::new(width, height);

  // Initialize with random walls
  initialize_random(&mut grid, config, rng);

  // Apply cellular automata rules
  run_steps(&mut grid, config);

  // Keep only the largest connected region
  if config.keep_largest_only {
    keep_largest_region(&mut grid, config);
  }

  // Add regions from connected floor areas
  add_regions(&mut grid, config);

  grid
}

/// Initialize the grid with random walls
fn initialize_random(grid: &mut GenerationGrid, config: &CellularConfig, rng: &mut SeededRng) {
  let (width, height) = grid.dimensions();
  let padding = padding(config);

  for y in 0..height as i32 {
    for x in 0..width as i32 {
      // Border is always wall, interior tiles randomly filled
      let is_border = x < padding
        || y < padding
        || x >= (width as i32).saturating_sub(padding)
        || y >= (height as i32).saturating_sub(padding);

      if is_border || rng.random::<f32>() < config.fill_probability {
        grid.set(x, y, config.wall_tile);
      } else {
        grid.set(x, y, config.floor_tile);
      }
    }
  }
}

/// The border padding as an `i32` (a padding past `i32::MAX` covers any grid)
fn padding(config: &CellularConfig) -> i32 {
  i32::try_from(config.border_padding).unwrap_or(i32::MAX)
}

/// Run `config.iterations` steps, ending early once a step changes nothing
/// (every later step would change nothing too) or gives back the grid of two
/// steps before (the two grids alternate from then on, so the steps left
/// decide which one the full count ends on). The result is always the grid
/// running every step gives.
fn run_steps(grid: &mut GenerationGrid, config: &CellularConfig) {
  run_steps_seen(grid, config, |_| {});
}

/// [`run_steps`], calling `on_step` with the count of steps run after each
fn run_steps_seen(
  grid: &mut GenerationGrid,
  config: &CellularConfig,
  mut on_step: impl FnMut(u32),
) {
  let mut two_before: Option<GenerationGrid> = None;
  for done in 1..=config.iterations {
    let before = grid.clone();
    let changed = step(grid, &before, config);
    on_step(done);
    if !changed {
      break;
    }
    if two_before
      .as_ref()
      .is_some_and(|two_before| two_before.same_tiles(grid))
    {
      if (config.iterations - done) % 2 == 1 {
        *grid = before;
      }
      break;
    }
    two_before = Some(before);
  }
}

/// Perform one step of the cellular automata simulation, reading from
/// `old_grid` (the grid as it was before the step) and writing to `grid`,
/// returning whether any tile changed
fn step(grid: &mut GenerationGrid, old_grid: &GenerationGrid, config: &CellularConfig) -> bool {
  let (width, height) = grid.dimensions();
  let padding = padding(config);
  let mut changed = false;

  for y in padding..(height as i32).saturating_sub(padding) {
    for x in padding..(width as i32).saturating_sub(padding) {
      let wall_count = count_wall_neighbors(old_grid, x, y, config.wall_tile);
      let is_wall = old_grid.get(x, y) == config.wall_tile;

      let new_tile = if is_wall {
        // Wall survives if enough neighbors
        if wall_count >= config.survival_threshold {
          config.wall_tile
        } else {
          config.floor_tile
        }
      } else {
        // Floor becomes wall if enough neighbors (birth)
        if wall_count >= config.birth_threshold {
          config.wall_tile
        } else {
          config.floor_tile
        }
      };

      changed |= new_tile != old_grid.get(x, y);
      grid.set(x, y, new_tile);
    }
  }
  changed
}

/// Count wall neighbors (8-directional)
fn count_wall_neighbors(grid: &GenerationGrid, x: i32, y: i32, wall_tile: TileType) -> u32 {
  grid
    .neighbors_8(x, y)
    .filter(|(_, _, t)| *t == wall_tile)
    .count() as u32
}

/// Keep only the largest connected floor region
fn keep_largest_region(grid: &mut GenerationGrid, config: &CellularConfig) {
  let (width, height) = grid.dimensions();
  let mut visited = vec![false; cell_count(width, height)];
  let mut regions: Vec<Vec<(i32, i32)>> = Vec::new();

  // Find all connected floor regions using flood fill
  for y in 0..height as i32 {
    for x in 0..width as i32 {
      let idx = y as usize * width as usize + x as usize;
      if !visited[idx] && grid.get(x, y) == config.floor_tile {
        let region = flood_fill(grid, x, y, config.floor_tile, &mut visited, width);
        regions.push(region);
      }
    }
  }

  // Find the largest region
  let Some(largest_idx) = regions
    .iter()
    .enumerate()
    .max_by_key(|(_, r)| r.len())
    .map(|(i, _)| i)
  else {
    return;
  };

  // Convert all non-largest regions to walls
  for (i, region) in regions.iter().enumerate() {
    if i != largest_idx {
      for &(x, y) in region {
        grid.set(x, y, config.wall_tile);
      }
    }
  }
}

/// Flood fill to find a connected region
fn flood_fill(
  grid: &GenerationGrid,
  start_x: i32,
  start_y: i32,
  target_tile: TileType,
  visited: &mut [bool],
  width: u32,
) -> Vec<(i32, i32)> {
  let mut region = Vec::new();
  let mut queue = VecDeque::new();
  queue.push_back((start_x, start_y));

  while let Some((x, y)) = queue.pop_front() {
    let idx = y as usize * width as usize + x as usize;

    if visited[idx] {
      continue;
    }

    if grid.get(x, y) != target_tile {
      continue;
    }

    visited[idx] = true;
    region.push((x, y));

    // Add 4-directional neighbors
    for (nx, ny, _) in grid.neighbors_4(x, y) {
      let nidx = ny as usize * width as usize + nx as usize;
      if !visited[nidx] && grid.get(nx, ny) == target_tile {
        queue.push_back((nx, ny));
      }
    }
  }

  region
}

/// Add regions to the grid based on connected floor areas
fn add_regions(grid: &mut GenerationGrid, config: &CellularConfig) {
  let (width, height) = grid.dimensions();
  let mut visited = HashSet::new();

  for y in 0..height as i32 {
    for x in 0..width as i32 {
      if !visited.contains(&(x, y)) && grid.get(x, y) == config.floor_tile {
        // Flood fill to find region
        let mut region_tiles = Vec::new();
        let mut queue = VecDeque::new();
        queue.push_back((x, y));

        while let Some((cx, cy)) = queue.pop_front() {
          if visited.contains(&(cx, cy)) {
            continue;
          }
          if grid.get(cx, cy) != config.floor_tile {
            continue;
          }

          visited.insert((cx, cy));
          region_tiles.push((cx, cy));

          for (nx, ny, _) in grid.neighbors_4(cx, cy) {
            if !visited.contains(&(nx, ny)) {
              queue.push_back((nx, ny));
            }
          }
        }

        // Calculate bounds and centre of mass
        if let Some(&(first_x, first_y)) = region_tiles.first() {
          let (mut min_x, mut max_x, mut min_y, mut max_y) = (first_x, first_x, first_y, first_y);
          let (mut sum_x, mut sum_y) = (0i64, 0i64);
          for &(x, y) in &region_tiles {
            (min_x, max_x) = (min_x.min(x), max_x.max(x));
            (min_y, max_y) = (min_y.min(y), max_y.max(y));
            (sum_x, sum_y) = (sum_x + i64::from(x), sum_y + i64::from(y));
          }

          let bounds = GridRect::new(
            min_x,
            min_y,
            (max_x - min_x + 1) as u32,
            (max_y - min_y + 1) as u32,
          );

          // The mean of i32 values is an i32
          let count = region_tiles.len() as i64;
          let (cx, cy) = ((sum_x / count) as i32, (sum_y / count) as i32);

          grid.add_region_with_center(bounds, (cx, cy), RegionType::Room);
        }
      }
    }
  }
}

/// Apply cellular automata rules to an existing grid
pub fn apply_to_grid(grid: &mut GenerationGrid, config: &CellularConfig, _rng: &mut SeededRng) {
  run_steps(grid, config);

  if config.keep_largest_only {
    keep_largest_region(grid, config);
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn basic_generation() {
    let mut rng = SeededRng::new(12345);
    let config = CellularConfig::default();
    let grid = generate(32, 32, &config, &mut rng);

    // Should have both floor and wall tiles
    let floor_count = grid.count_type(TileType::Floor);
    let wall_count = grid.count_type(TileType::Wall);

    assert!(floor_count > 0);
    assert!(wall_count > 0);
  }

  #[test]
  fn reproducibility() {
    let config = CellularConfig::default();

    let mut rng1 = SeededRng::new(12345);
    let grid1 = generate(32, 32, &config, &mut rng1);

    let mut rng2 = SeededRng::new(12345);
    let grid2 = generate(32, 32, &config, &mut rng2);

    for y in 0..32 {
      for x in 0..32 {
        assert_eq!(grid1.get(x, y), grid2.get(x, y));
      }
    }
  }

  #[test]
  fn border_is_wall() {
    let mut rng = SeededRng::new(12345);
    let config = CellularConfig::default().with_border_padding(2);
    let grid = generate(32, 32, &config, &mut rng);

    // Check borders
    for x in 0..32 {
      assert_eq!(grid.get(x, 0), TileType::Wall);
      assert_eq!(grid.get(x, 1), TileType::Wall);
    }
    for y in 0..32 {
      assert_eq!(grid.get(0, y), TileType::Wall);
      assert_eq!(grid.get(1, y), TileType::Wall);
    }
  }

  #[test]
  fn keep_largest_region_works() {
    let mut rng = SeededRng::new(42);
    let config = CellularConfig::default().with_keep_largest_only(true);
    let grid = generate(32, 32, &config, &mut rng);

    // Should have only one region
    assert_eq!(grid.regions().len(), 1);
  }

  #[test]
  fn presets_work() {
    let mut rng = SeededRng::new(12345);

    let cave = generate(32, 32, &CellularConfig::cave_preset(), &mut rng);
    assert!(cave.count_type(TileType::Floor) > 0);

    rng.reset();
    let maze = generate(32, 32, &CellularConfig::maze_preset(), &mut rng);
    assert!(maze.count_type(TileType::Floor) > 0);

    rng.reset();
    let smooth = generate(32, 32, &CellularConfig::smooth_cave_preset(), &mut rng);
    assert!(smooth.count_type(TileType::Floor) > 0);
  }

  #[test]
  fn fill_probability_affects_density() {
    let mut rng1 = SeededRng::new(12345);
    let sparse_config = CellularConfig::default()
      .with_fill_probability(0.3)
      .with_iterations(0);
    let sparse_grid = generate(32, 32, &sparse_config, &mut rng1);

    let mut rng2 = SeededRng::new(12345);
    let dense_config = CellularConfig::default()
      .with_fill_probability(0.7)
      .with_iterations(0);
    let dense_grid = generate(32, 32, &dense_config, &mut rng2);

    // Lower fill probability = fewer walls = more floor
    let sparse_floor = sparse_grid.count_type(TileType::Floor);
    let dense_floor = dense_grid.count_type(TileType::Floor);

    assert!(sparse_floor > dense_floor);
  }

  /// A seeded grid run for `iterations` steps, failing past `limit` steps
  /// rather than running on
  fn stepped(config: &CellularConfig, iterations: u32, limit: u32) -> GenerationGrid {
    let config = CellularConfig {
      iterations,
      ..config.clone()
    };
    let mut grid = GenerationGrid::new(24, 24);
    initialize_random(&mut grid, &config, &mut SeededRng::new(12345));
    run_steps_seen(&mut grid, &config, |done| {
      assert!(done <= limit, "ran {done} steps; the run is not bounded");
    });
    grid
  }

  /// The same, running every step with no early end
  fn every_step(config: &CellularConfig, iterations: u32) -> GenerationGrid {
    let mut grid = GenerationGrid::new(24, 24);
    initialize_random(&mut grid, config, &mut SeededRng::new(12345));
    for _ in 0..iterations {
      let before = grid.clone();
      step(&mut grid, &before, config);
    }
    grid
  }

  #[test]
  fn steps_end_once_the_grid_is_still() {
    let config = CellularConfig::default();
    let settled = stepped(&config, 100, 100);
    let endless = stepped(&config, u32::MAX, 1_000);
    assert!(endless.iter().eq(settled.iter()));
  }

  /// Every floor fills and every wall empties, so each step flips the
  /// inside of the grid and two grids alternate for ever. The fields are
  /// public, so a game can set these thresholds
  fn alternating() -> CellularConfig {
    CellularConfig {
      birth_threshold: 0,
      survival_threshold: 9,
      ..CellularConfig::default()
    }
  }

  #[test]
  fn steps_end_once_two_grids_alternate() {
    let config = alternating();
    let odd = stepped(&config, 3, 3);
    let endless = stepped(&config, u32::MAX, 1_000);
    assert!(endless.iter().eq(odd.iter()));
    let even = stepped(&config, 4, 4);
    let endless_even = stepped(&config, u32::MAX - 1, 1_000);
    assert!(endless_even.iter().eq(even.iter()));
    assert!(!odd.iter().eq(even.iter()), "the grids do alternate");
  }

  #[test]
  fn steps_give_the_grid_running_every_step_gives() {
    let configs = [
      CellularConfig::default(),
      CellularConfig::cave_preset(),
      CellularConfig::maze_preset(),
      CellularConfig::smooth_cave_preset(),
      alternating(),
    ];
    for config in &configs {
      for iterations in 0..24 {
        let ended = stepped(config, iterations, iterations);
        assert!(
          ended.iter().eq(every_step(config, iterations).iter()),
          "{config:?} with {iterations} steps"
        );
      }
    }
  }
}
