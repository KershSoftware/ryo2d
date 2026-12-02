//! Rapier physics: bodies, colliders and the simulation world.

mod body;
mod character;
mod collider;
mod config;
pub(crate) mod convert;
pub(crate) mod debug;
mod events;
mod hooks;
mod joint;
mod one_way;
mod query;
pub(crate) mod shape;
mod sweep;
pub(crate) mod sync;
#[cfg(test)]
pub(crate) mod test_util;
pub(crate) mod tiles;
mod triggers;
mod world;

pub use body::{AngularVelocity, BodyKind, RigidBody};
pub use character::{CharacterController, CharacterHit, CharacterMode, CharacterState};
pub use collider::{Collider, ColliderShape};
pub use config::PhysicsConfig;
pub use events::{
  CollisionStarted, CollisionStopped, Contact, ContactForce, JointBroken, TriggerEntered,
  TriggerExited,
};
pub use joint::{Joint, JointAnchor, JointKind, JointMotor};
pub use query::{Hit, Overlap, PointHit, QueryFilter, Touch};
pub use sync::PhysicsPaused;
pub(crate) use sync::physics_enabled;
pub(crate) use tiles::hex::HexCells;
#[cfg(test)]
pub(crate) use tiles::in_grid_space;
pub(crate) use tiles::{
  Boundary, GRID, HexSides, PlacedEdge, Point, TilePart, Traced, chain_points,
  rebuild_tile_colliders,
};
pub use tiles::{CellRect, CellShape, SlopeCorner, TileCell, TileColliders};
pub use triggers::TriggerContents;
pub use world::Physics;

/// Register this module's messages in `world`, for the engine's one list
/// (`engine::register_engine_messages`), which fixes their order.
pub(crate) fn register_messages(world: &mut crate::core::ecs::World) {
  use crate::core::messages::register_message;
  register_message::<CollisionStarted>(world);
  register_message::<CollisionStopped>(world);
  register_message::<TriggerEntered>(world);
  register_message::<TriggerExited>(world);
  register_message::<ContactForce>(world);
  register_message::<JointBroken>(world);
}
