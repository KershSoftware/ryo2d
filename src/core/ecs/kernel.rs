//! Ryo2D's ECS kernel: the entity-component types the engine is built on.
//!
//! Game code reaches these through the prelude. The crate
//! that implements them is a dependency detail; nothing outside this file and
//! `Cargo.toml` names it.

pub use bevy_ecs::bundle::Bundle;
pub(crate) use bevy_ecs::change_detection::Tick;
// The world's change-tick check, for clamping schedules it does not own
pub(crate) use bevy_ecs::change_detection::CheckChangeTicks;
pub use bevy_ecs::change_detection::{DetectChanges, DetectChangesMut, Mut, Ref};
pub use bevy_ecs::component::{Component, Mutable};
// A component type's id, to find its removal messages
pub(crate) use bevy_ecs::component::ComponentId;
pub use bevy_ecs::entity::Entity;
// The world's entity count: propagation's bound on a hierarchy's depth
pub(crate) use bevy_ecs::entity::Entities;
// Maps and sets keyed by `Entity`, with a hash cheaper than SipHash
pub(crate) use bevy_ecs::entity::{EntityHashMap, EntityHashSet};
pub use bevy_ecs::entity_disabling::Disabled;
// The world's default query filter, which the engine's set-up test names
#[cfg(test)]
pub(crate) use bevy_ecs::entity_disabling::DefaultQueryFilters;
pub use bevy_ecs::error::BevyError;
pub(crate) use bevy_ecs::error::panic as panic_on_error;
pub(crate) use bevy_ecs::error::{ErrorContext, FallbackErrorHandler};
pub use bevy_ecs::event::{EntityEvent, Event};
pub use bevy_ecs::hierarchy::{ChildOf, Children};
pub(crate) use bevy_ecs::lifecycle::HookContext;
pub use bevy_ecs::lifecycle::RemovedComponents;
// A component's lifecycle, for observers: `On<Add<T>>` as an entity gains
// a `T`, `On<Insert<T>>` each time one is put on (added or put over), and
// `On<Remove<T>>` as it loses it, despawned too (the engine watches an
// entity disabled or enabled: its `Disabled` added or removed)
pub use bevy_ecs::lifecycle::{Add, Insert, Remove};
// A removal message, read through a `MessageCursor` outside a system
pub(crate) use bevy_ecs::lifecycle::RemovedComponentEntity;
pub use bevy_ecs::message::{Message, MessageCursor, MessageReader, MessageWriter, Messages};
pub use bevy_ecs::observer::{Observer, On};
pub(crate) use bevy_ecs::query::QueryState;
// Reading one tuple of an entity's components, registering what it names
pub use bevy_ecs::query::{Added, Allow, Changed, Has, Or, With, Without};
pub(crate) use bevy_ecs::query::{ReleaseStateQueryData, SingleEntityQueryData};
pub use bevy_ecs::system::Local;
pub(crate) use bevy_ecs::system::{ParamSet, SystemChangeTick, SystemIdMarker};
// A system parameter of the engine's own (`audio::Audio`), and the buffer
// it queues into, applied where the system's commands apply
pub(crate) use bevy_ecs::system::{Deferred, SystemBuffer, SystemMeta, SystemParam};
// A schedule that fails to build on conflicting systems (tests)
#[cfg(test)]
pub(crate) use bevy_ecs::schedule::{LogLevel, ScheduleBuildSettings};
pub(crate) use bevy_ecs::system::SystemState as EcsSystemState;
// Resources live on hidden entities; `IsResource` marks them so world-wide
// entity sweeps can leave them alone.
pub use bevy_ecs::resource::{IsResource, Resource};
pub(crate) use bevy_ecs::schedule::SingleThreadedExecutor;
pub(crate) use bevy_ecs::schedule::graph::Direction;
pub(crate) use bevy_ecs::schedule::{
  InternedSystemSet, NodeId, ScheduleCleanupPolicy, ScheduleGraph,
};
pub use bevy_ecs::schedule::{IntoScheduleConfigs, Schedule, ScheduleLabel, SystemSet};
pub use bevy_ecs::system::{
  Commands, EntityCommands, IntoSystem, Query, Res, ResMut, ScheduleSystem, System,
};
pub(crate) use bevy_ecs::world::{DeferredWorld, WorldId};
pub use bevy_ecs::world::{EntityWorldMut, World};
