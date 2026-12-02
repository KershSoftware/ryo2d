//! The engine's set-up: what its world holds, and in what order it was made.
//!
//! A resource is an entity, so every resource, observer and message buffer
//! the set-up makes takes the next entity id: one made in another place
//! shifts every later id. The listing here names every component of a
//! windowless engine's world, and holds the order of the message buffers and
//! the asset stores to the tables below: the order `register_engine_messages`
//! and `insert_registry` make them in. It does not hold where the other
//! resources sit, nor what a window's GPU set-up adds, which a windowless
//! engine's world does not have; `RYO_WORLD_ORDER` writes the whole listing
//! to a file, to compare before and after a change.

use std::any::{TypeId, type_name};
use std::collections::HashMap;

use super::*;
use crate::core::ecs::kernel::Messages;
use crate::core::scene::{Scene, SceneAction, SceneContext};

struct EmptyScene;

impl Scene for EmptyScene {
  fn update(&mut self, _ctx: &mut SceneContext, _dt: f32) -> SceneAction {
    SceneAction::Continue
  }
}

/// A type's name without its module paths: `Messages<AssetEvent<Image>>`.
fn short_name<T: ?Sized + 'static>() -> String {
  let full = type_name::<T>();
  let mut out = String::new();
  let mut segment = String::new();
  for c in full.chars() {
    if c.is_alphanumeric() || c == '_' || c == ':' {
      segment.push(c);
    } else {
      out.push_str(segment.rsplit("::").next().unwrap_or(""));
      segment.clear();
      out.push(c);
    }
  }
  out.push_str(segment.rsplit("::").next().unwrap_or(""));
  out
}

macro_rules! named {
  ($($t:ty),* $(,)?) => {
    vec![$((TypeId::of::<$t>(), short_name::<$t>())),*]
  };
}

macro_rules! messages {
  ($($t:ty),* $(,)?) => {
    named![$(Messages<$t>),*]
  };
}

macro_rules! assets {
  ($($t:ty),* $(,)?) => {{
    use crate::core::asset::{AssetEvent, Assets};
    let mut names = Vec::new();
    $(names.extend(named![Assets<$t>, Messages<AssetEvent<$t>>]);)*
    names
  }};
}

/// Every component the engine's set-up puts in its world, by name.
fn world_names() -> HashMap<TypeId, String> {
  use crate::core::{
    audio, graphics, input, lighting, particles, physics, render, saves, scene_scope, settings,
    skeleton, text, tilemap, ui,
  };
  let mut names = named![
    // bevy_ecs's own
    crate::core::ecs::DefaultQueryFilters,
    crate::core::ecs::kernel::IsResource,
    crate::core::ecs::kernel::Observer,
    FallbackErrorHandler,
    crate::core::messages::MessageUpdaters,
    // the main camera
    crate::core::ecs::Transform,
    crate::core::ecs::GlobalTransform,
    graphics::Camera2d,
    graphics::CameraView,
    graphics::RenderLayers,
    graphics::MainCamera,
    graphics::CameraShake,
    crate::core::ecs::Interpolated,
    // resources
    crate::core::time::Time,
    input::Input,
    graphics::ScreenMapping,
    graphics::camera_mut::MainCameraDesign,
    crate::core::asset::AssetServer,
    audio::AudioEngine,
    particles::ParticleStore,
    skeleton::SkeletonStore,
    crate::core::shaders::EffectsManager,
    render::Look,
    lighting::LightingSettings,
    lighting::OccluderIndex,
    graphics::RenderTargets,
    render::DebugDraw,
    crate::core::window::WindowRequest,
    crate::core::cursor::CursorRequest,
    crate::core::window::WindowInfo,
    render::RenderPipeline,
    text::Fonts,
    text::BuiltinFonts,
    text::TextIcons,
    text::TextEffects,
    ui::UiTheme,
    physics::PhysicsPaused,
    scene_scope::SceneScopes,
    tilemap::padded::PaddedCache,
    super::frame::PendingTickCheck,
    physics::PhysicsConfig,
    physics::Physics,
    saves::SaveService,
    settings::Settings,
  ];
  #[cfg(dev_tools)]
  names.extend(named![
    crate::core::console::Console,
    crate::core::console::ConsoleCommands,
  ]);
  names.extend(asset_stores());
  names.extend(message_buffers());
  names.into_iter().collect()
}

/// The asset stores in the order `insert_registry` makes them: each type's
/// `Assets<T>`, then its `Messages<AssetEvent<T>>`. A new owner's types go
/// at the end, as its call goes at the end of that list.
fn asset_stores() -> Vec<(TypeId, String)> {
  use crate::core::{audio, graphics, particles, skeleton, text, tilemap, ui};
  assets![
    graphics::Image,
    crate::core::ecs::Shader,
    text::Font,
    text::BitmapFont,
    ui::UiFile,
    ui::Theme,
    audio::AudioClip,
    audio::Sound,
    audio::Music,
    audio::Mixer,
    tilemap::TileMap,
    tilemap::Tileset,
    tilemap::TileWorld,
    tilemap::LdtkProject,
    particles::ParticleEffect,
    skeleton::SkeletonData,
  ]
}

/// The message buffers in the order `register_engine_messages` makes them. A
/// new owner's types go at the end, as its call goes at the end of that list.
fn message_buffers() -> Vec<(TypeId, String)> {
  use crate::core::{
    gameplay, input, particles, physics, saves, settings, skeleton, text, tilemap, ui,
  };
  messages![
    physics::CollisionStarted,
    physics::CollisionStopped,
    physics::TriggerEntered,
    physics::TriggerExited,
    physics::ContactForce,
    physics::JointBroken,
    crate::core::messages::TweenStarted,
    crate::core::messages::TweenCompleted,
    crate::core::messages::KnockbackStarted,
    crate::core::messages::KnockbackFinished,
    crate::core::messages::SquashStretchStarted,
    crate::core::messages::SquashStretchFinished,
    particles::ParticleCollision,
    particles::EmitterFinished,
    skeleton::SkeletonEvent,
    skeleton::SkeletonTrackEvent,
    gameplay::MovementEvent,
    gameplay::PickedUp,
    gameplay::Killed,
    gameplay::CheckpointReached,
    text::TextRevealed,
    ui::UiEvent,
    ui::UiReloaded,
    ui::UiListBind,
    tilemap::MapEvent,
    tilemap::FloorChanged,
    tilemap::ChunkEvent,
    saves::SaveFinished,
    settings::SettingsSaveFailed,
    input::PlayerJoined,
    input::PlayerPadLost,
  ]
}

/// Every entity of `world` in order of its index, one line each: the index
/// and the names of its components. Panics, naming the entity, on a
/// component `names` does not have.
fn list_world(world: &World, names: &HashMap<TypeId, String>) -> Vec<String> {
  let mut entities: Vec<_> = world.iter_entities().map(|e| e.id()).collect();
  entities.sort_by_key(|e| e.index());
  let mut missing = Vec::new();
  let lines = entities
    .into_iter()
    .map(|entity| {
      let components: Vec<String> = world
        .inspect_entity(entity)
        .expect("listed entities exist")
        .map(|(id, info)| {
          let name = info.type_id().and_then(|t| names.get(&t));
          name.cloned().unwrap_or_else(|| {
            missing.push(format!("entity {} component {id:?}", entity.index()));
            format!("?{id:?}")
          })
        })
        .collect();
      format!("{}: {}", entity.index(), components.join(", "))
    })
    .collect::<Vec<_>>();
  assert!(
    missing.is_empty(),
    "components the listing cannot name (give each a line in its table):\n{}\n\n{}",
    missing.join("\n"),
    lines.join("\n")
  );
  lines
}

/// Write `lines` to the path in `RYO_WORLD_ORDER`, when it is set.
fn write_world_order(lines: &[String]) {
  if let Some(path) = std::env::var_os("RYO_WORLD_ORDER") {
    std::fs::write(&path, lines.join("\n") + "\n").expect("the order file is written");
  }
}

#[test]
fn the_engines_world_lists_what_it_holds_in_the_order_it_was_made() {
  let resolved = EngineBuilder::new()
    .start_scene(EmptyScene)
    .resolve_in(None, true);
  let engine = Engine::new(resolved, true);
  let lines = list_world(&engine.world, &world_names());
  assert!(!lines.is_empty());
  write_world_order(&lines);
  // The components of the listing, entity after entity
  let components: Vec<&str> = lines
    .iter()
    .filter_map(|line| line.split_once(": "))
    .flat_map(|(_, components)| components.split(", "))
    .collect();
  let in_world = |kept: fn(&str) -> bool| -> Vec<String> {
    components
      .iter()
      .copied()
      .filter(|name| kept(name))
      .map(str::to_string)
      .collect()
  };
  let table = |names: Vec<(TypeId, String)>| -> Vec<String> {
    names.into_iter().map(|(_, name)| name).collect()
  };
  assert_eq!(
    in_world(|name| name.starts_with("Assets<") || name.starts_with("Messages<AssetEvent<")),
    table(asset_stores()),
    "the asset stores are not made in the order of `asset_stores`: `insert_registry` calls \
     its owners in this order and no other, and a new owner goes at the end of the list and \
     of the table"
  );
  assert_eq!(
    in_world(|name| name.starts_with("Messages<") && !name.starts_with("Messages<AssetEvent<")),
    table(message_buffers()),
    "the message buffers are not made in the order of `message_buffers`: \
     `register_engine_messages` calls its owners in this order and no other, and a new owner \
     goes at the end of the list and of the table"
  );
}

#[test]
fn engine_messages_register() {
  let mut world = World::new();
  register_engine_messages(&mut world);
  assert!(world.contains_resource::<Messages<crate::core::physics::CollisionStarted>>());
  assert!(world.contains_resource::<Messages<crate::core::messages::TweenCompleted>>());
}
