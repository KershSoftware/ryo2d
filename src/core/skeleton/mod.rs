//! 2D skeletal animation: characters built of parts on a hierarchy of
//! bones, posed by animations that are mixed, layered and queued.
//!
//! [`SkeletonData`] is the immutable asset: bones, slots, image regions,
//! skins of attachments, animations of timelines, and events, following
//! Spine's model. Build one in code with [`SkeletonData::builder`], or load
//! a `.skeleton.ron` file.
//!
//! A [`Skeleton`] component shows one on an entity, posed by the entity's
//! [`SkeletonAnimation`] in each fixed step, its constraints then bringing
//! bones to their targets, making them copy a target bone's transform, or
//! giving them secondary motion with springs that lag and swing back;
//! a [`BoneSocket`] on a child
//! entity rides one of its bones; and [`SkeletonEvent`] and
//! [`SkeletonTrackEvent`] messages tell the game what its animations did,
//! and a [`SkeletonSounds`] has the engine play the sounds its events name.
//! An entity with a `Renderable::skeleton()` draws its skeleton, its
//! regions and its meshes skinned to their bones and shaped by its
//! animations' deform keys, sorted, lit and shadowed as a sprite is, and
//! between fixed steps as an interpolated entity is.
//!
//! Not built: path constraints, clipping, linked meshes, and reading
//! another tool's files.

mod animation;
mod apply;
mod attachment;
mod bounds;
mod builder;
mod component;
mod constrain;
mod constraint;
mod curve;
mod data;
pub(crate) mod debug;
mod draw;
mod event;
mod ik;
mod pose;
mod scope;
mod skin;
mod socket;
mod sounds;
mod spring;
mod state;
mod system;
mod transform_constraint;
mod validate;

pub use animation::{SkeletonClip, SkeletonEventValues, SkeletonFrame, SkeletonTimeline};
pub use apply::SkeletonMixBlend;
pub use attachment::{
  BoundingBoxAttachment, MeshAttachment, MeshVertices, PointAttachment, RegionAttachment,
  SkeletonAttachment, SkeletonInfluence, WeightedVertices,
};
pub(crate) use bounds::Bounds;
pub use builder::{BoneSetup, SkeletonDataBuilder, SlotSetup};
pub use component::{
  BoneOverride, BoneSpace, IkConstraintOverride, Skeleton, SkeletonConstraintOverride,
  SpringConstraintOverride, TransformConstraintOverride,
};
pub use constraint::{
  IkBend, IkConstraint, IkSetup, MAX_CONSTRAINTS, SkeletonConstraint, SkeletonConstraintId,
  SpringConstraint, SpringConstraintSetup, SpringConstraintValues, TransformConstraint,
  TransformConstraintMix, TransformConstraintOffset, TransformConstraintSetup,
};
pub use curve::SkeletonCurve;
pub use data::{
  BoneData, BoneId, BoneInherit, SkeletonData, SkeletonEventAudio, SkeletonEventData,
  SkeletonRegion, SlotBlend, SlotData, SlotId,
};
#[cfg(test)]
pub(crate) use draw::bones_drawn;
pub(crate) use draw::{Carrier, Drawn, MeshPart, Part, Parts, RegionQuad};
pub use event::{SkeletonEvent, SkeletonTrackEvent};
pub use ik::IkValues;
pub(crate) use scope::{SkeletonStore, register_scene_scope};
#[cfg(test)]
pub(crate) use scope::{hold_scenes, in_scene};
pub use skin::SkeletonSkin;
pub use socket::BoneSocket;
pub(crate) use socket::skip_sockets;
pub use sounds::SkeletonSounds;
pub(crate) use sounds::play_skeleton_sounds;
pub use state::{
  SkeletonAnimation, SkeletonTrackEntry, SkeletonTrackEntryId, SkeletonTrackEventKind,
};
pub(crate) use system::{pose_new_skeletons, update_skeletons};
pub use validate::SkeletonError;

/// Register this module's messages in `world`, for the engine's one list
/// (`engine::register_engine_messages`), which fixes their order.
pub(crate) fn register_messages(world: &mut crate::core::ecs::World) {
  use crate::core::messages::register_message;
  register_message::<SkeletonEvent>(world);
  register_message::<SkeletonTrackEvent>(world);
}

/// Register this module's asset types with their loaders in `world`, for the
/// engine's one list (`engine::insert_registry`), which fixes their order.
pub(crate) fn register_assets(
  world: &mut crate::core::ecs::World,
  server: &crate::core::asset::AssetServer,
) {
  use crate::core::asset::SkeletonLoader;
  server.register_asset::<SkeletonData>(world);
  server.register_loader(SkeletonLoader);
}
