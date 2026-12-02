//! Navigation and Pathfinding System
//!
//! Provides grid-based A* pathfinding for game entities.
//!
//! # Overview
//!
//! The navigation system enables entities to find and follow paths through
//! a game world, avoiding obstacles. It consists of:
//!
//! - [`NavigationGrid`] - A cell-based walkability map: square cells over
//!   the world, or a tile layer's own cells
//! - [`Pathfinder`] - A* algorithm with optional time-slicing
//! - [`NavAgent`] - Component for entities that need pathfinding
//! - [`NavTarget`] - Component to set navigation destinations
//!
//! No engine system runs navigation: the game owns the grid and pathfinder,
//! drives each `NavAgent`'s state and moves its `Transform` along the path.
//!
//! # Quick Start
//!
//! ```ignore
//! use ryo2d::prelude::*;
//!
//! struct GameScene {
//!     nav_grid: NavigationGrid,
//!     pathfinder: Pathfinder,
//!     agent: Option<Entity>,
//! }
//!
//! impl Scene for GameScene {
//!     fn on_enter(&mut self, ctx: &mut SceneContext) {
//!         // Create navigation grid from world colliders
//!         self.nav_grid = NavigationBuilder::new(800.0, 600.0)
//!             .with_cell_size(16.0)
//!             .build_from_world(ctx.world);
//!
//!         // Spawn a navigating entity
//!         let agent = ctx.world.spawn((
//!             Transform::from_xy(100.0, 100.0),
//!             NavAgent::new(100.0),  // 100 px/second
//!         )).id();
//!         self.agent = Some(agent);
//!     }
//!
//!     fn update(&mut self, ctx: &mut SceneContext, dt: f32) -> SceneAction {
//!         // Set destination for an entity
//!         if let Some(agent) = self.agent && ctx.input.key_pressed(KeyCode::Space) {
//!             ctx.world.entity_mut(agent).insert(NavTarget::position(500.0, 400.0));
//!         }
//!         // ...then find the path and move the agent along it (see below)
//!         SceneAction::Continue
//!     }
//! }
//! ```
//!
//! # Grid Setup
//!
//! The navigation grid divides the world into cells and tracks which are walkable:
//!
//! ```ignore
//! // Manual grid creation
//! let mut grid = NavigationGrid::new(800.0, 600.0, 16.0);
//! grid.block_rect(100.0, 100.0, 200.0, 200.0);  // Block an area
//!
//! // Or build from world colliders automatically
//! let grid = NavigationBuilder::new(800.0, 600.0)
//!     .with_cell_size(16.0)
//!     .build_from_world(ctx.world);
//! ```
//!
//! # Tile layers
//!
//! A grid can instead be a window of a tile layer's own cells, on any grid
//! the layer has: six neighbours on hex, and on the others the eight of the
//! layer's square lattice, each step costing its world distance over the
//! shortest step, so an isometric path takes its screen distance.
//! `GridCoord`s are then the layer's cells, signed:
//!
//! ```ignore
//! if let Some(layer) = ctx.maps().grid(map, "ground") {
//!     let window = CellRect::new(IVec2::splat(-32), IVec2::splat(32));
//!     let mut grid = NavigationGrid::for_layer(layer, window);
//!     // The map's colliding cells, placed by its whole world transform
//!     grid.block_tiles(&tiles, map_global.affine());
//! }
//! ```
//!
//! # Floors
//!
//! A grid is on a floor ([`NavigationGrid::floor`]), and each [`PathNode`]
//! carries its grid's. A [`FloorNavigation`] is a grid for each floor over
//! the same cells, joined at [`StairLink`]s, so a path can climb from one
//! floor to another. A game can make one itself ([`FloorNavigation::new`]),
//! and a tile map with storeys gives one (`MapsView::floor_navigation`),
//! as here:
//!
//! ```ignore
//! let floors = ctx.maps().floor_navigation(map, bounds)?;
//! // `from` and `to` where characters stand on those floors (their
//! // `Transform`s), not where they draw
//! let result = pathfinder.find_floor_path(&floors, from, Floor::GROUND, to, Floor::On(1));
//! // Each waypoint's `floor` is the floor to be on there: it changes
//! // between two waypoints at a stair cell
//! ```
//!
//! # Pathfinding
//!
//! Find paths synchronously or with time-slicing for many agents:
//!
//! ```ignore
//! // Synchronous (blocks until complete)
//! let result = pathfinder.find_path(&grid, start_x, start_y, goal_x, goal_y);
//! if let PathResult::Found(path) = result {
//!     // Use the path
//! }
//!
//! // Time-sliced (for 100+ agents)
//! let config = PathfinderConfig::default().with_time_slicing(50);
//! let mut pathfinder = Pathfinder::with_config(config);
//!
//! let (request_id, _) = pathfinder.start_pathfinding(&grid, x1, y1, x2, y2);
//!
//! // Each frame, continue processing
//! match pathfinder.continue_pathfinding(&grid, request_id) {
//!     PathResult::Found(path) => { /* done */ }
//!     PathResult::InProgress => { /* keep waiting */ }
//!     PathResult::NoPath => { /* failed */ }
//!     _ => {}
//! }
//! ```
//!
//! # Path Smoothing
//!
//! Computed paths can be smoothed for more natural movement:
//!
//! ```ignore
//! // Line-of-sight smoothing removes unnecessary waypoints
//! let agent = NavAgent::new(100.0)
//!     .with_smoothing(PathSmoothing::LineOfSight);
//!
//! // Spline smoothing creates curved paths
//! let agent = NavAgent::new(100.0)
//!     .with_smoothing(PathSmoothing::Spline);
//! ```

mod agent;
mod floors;
mod grid;
mod layer;
mod path;
mod pathfinder;
pub mod steering;

// Re-export public API
pub use agent::{NavAgent, NavAgentState, NavTarget};
pub use floors::{FloorNavigation, StairLink};
pub use grid::{CellState, GridCoord, NavigationBuilder, NavigationGrid};
pub use path::{NavPath, PathNode, PathSmoothing};
pub use pathfinder::{PathResult, Pathfinder, PathfinderConfig, PathfindingState};
