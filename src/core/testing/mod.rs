//! Run the engine without a window, for tests.
//!
//! [`HeadlessEngine`] drives a real scene through the full update and render
//! pipeline at a fixed timestep and reads frames back as pixels:
//!
//! ```rust,ignore
//! use ryo2d::prelude::*;
//! use ryo2d::testing::HeadlessEngine;
//!
//! #[test]
//! fn enemy_turns_red_when_hit() {
//!   // None (with a "skipping: no GPU" line) on machines without a GPU
//!   let Some(mut engine) = HeadlessEngine::new_or_skip(
//!     EngineBuilder::new().resolution(320, 180).start_scene(Arena::default()),
//!   ) else { return };
//!
//!   engine.step_frames(10).unwrap();
//!   engine.tap_key(KeyCode::Space);
//!   engine.step_frames(30).unwrap();
//!
//!   let frame = engine.frame().unwrap();
//!   assert_eq!(frame.get_pixel(160, 90).0, [255, 0, 0, 255]);
//! }
//! ```
//!
//! Headless runs play sound on kira's mock backend, silently: `ctx.audio()`
//! works as it does on a device. Their saves stay in memory, never on disk
//! ([`HeadlessEngine::saves`] is the store). They have no gamepads, no hot
//! reload and no dev windows; they never read or write `system.json` user
//! preferences, ignore `RYO_CAPTURE_*` and `RYO_INPUT`, and keep the FPS,
//! frame-timing and stats overlays off. `Ryo.toml` is honoured as in a normal build. Input
//! injected with `press_key`/`tap_key`/`press_mouse`/`mouse_move` is queued
//! like window events and seen from the next step; the engine's own debug
//! keys (F1-F5, F9, F10, F12) are inert headless. Seed any randomness your
//! scene uses if you compare frames exactly. Particles need no seed: a
//! headless engine seeds them from a fixed seed, so the same emitters added
//! in the same order repeat run to run, and
//! [`ParticleEmitter::with_seed`](crate::core::particles::ParticleEmitter::with_seed)
//! fixes one emitter's particles whatever else the scene adds.
//!
//! [`UiHarness`] runs UI frames with no window or GPU at all: a UI function
//! of `&mut UiContext` over scripted pointer, wheel and `ui.*` action input,
//! for unit-testing game UI.
//!
//! [`skeleton_sheet`] draws a skeleton's animations as a contact sheet, a
//! labelled grid of moments, to look at an animation without running a
//! game (`ryo2d sheet` on the command line).

#[cfg(test)]
mod atlas_bleeding;
#[cfg(test)]
mod capture_matches_frame;
mod error;
#[doc(hidden)]
pub mod fixtures;
#[cfg(test)]
mod font_gpu;
mod gpu;
#[cfg(test)]
mod gpu_world;
mod headless;
#[cfg(test)]
mod image_gpu;
#[cfg(test)]
mod mesh_gpu;
mod retain;
#[cfg(test)]
mod shader_gpu;
mod sheet;
#[cfg(test)]
mod tile_bleeding;
pub(crate) mod ui;

pub use error::HeadlessError;
// Why a frame could not be read back, which `HeadlessError::Capture` wraps
pub use crate::core::capture::{CaptureError, CaptureResult};
#[cfg(dev_tools)]
#[doc(hidden)]
pub use headless::HeadlessLogFeed;
pub use headless::{HeadlessEngine, OffscreenOptions, StepOutcome, offscreen_with_format};
pub use retain::PixelPair;
pub use sheet::{
  DEFAULT_MOMENTS, SHEET_GAP, SHEET_LABEL, SheetError, SheetOptions, SheetSkeleton, skeleton_sheet,
};
#[cfg(test)]
pub(crate) use ui::reload_and_wait;
pub use ui::{UiCacheStats, UiHarness};

pub use crate::core::audio::{AudioLogEntry, AudioLogKind};
pub use crate::core::logging::{LogCapture, capture_log, capture_log_bounded};
pub use crate::core::render::UiRenderStats;
pub use crate::core::saves::MemorySaves;
pub(crate) use gpu::shared_device;
pub use gpu::shared_gpu;
/// The image a readback returns ([`HeadlessEngine::frame`] and the rest):
/// the `image` crate's 8-bit RGBA buffer, so a test needs no `image`
/// dependency of its own to name it
pub use image::RgbaImage;

use std::time::Duration;

use glam::Vec2;

use crate::core::asset::{AssetServer, Assets, MemorySource};
use crate::core::audio::{AudioEngine, audio_system};
use crate::core::ecs::{Entity, World};
use crate::core::engine::insert_registry;
use crate::core::particles::ParticleEmitter;
use crate::core::particles::ParticleStore;
use crate::core::skeleton::{Part, Parts, Skeleton, SkeletonAttachment, SkeletonData};
use crate::core::time::Time;

/// Turns the log's stderr output on or off (for `benches/dev_tools.rs`,
/// which prints its own results there)
#[doc(hidden)]
pub fn set_log_stderr(on: bool) {
  crate::core::logging::set_stderr(on);
}

/// Whether the log's stderr output is on (for `tests/no_tools.rs`)
#[doc(hidden)]
pub fn log_stderr_on() -> bool {
  crate::core::logging::stderr_on()
}

/// What `EngineBuilder::build` does first, with the scripting variables
/// (`RYO_CAPTURE_FRAMES`, `RYO_INPUT`, ...) in `set` set: any one turns the
/// log's stderr output on (for `tests/no_tools.rs`)
#[doc(hidden)]
pub fn start_log_for_script(set: &[&str]) {
  crate::core::capture::start_log_for_script(|name| set.contains(&name));
}

/// Opens the log file in `folder` (`<folder>/logs/latest.log`, the last
/// one moved to `previous.log`) as a windowed game does, through the same
/// path; the path used, or `None` when it cannot be had (for
/// `benches/dev_tools.rs`, which measures a warning with a file open). Pair
/// it with [`close_log_file`].
#[doc(hidden)]
#[cfg(not(target_arch = "wasm32"))]
pub fn open_log_file(folder: &std::path::Path) -> Option<std::path::PathBuf> {
  crate::core::logging::open_log_file(folder)
}

/// Flushes the log file [`open_log_file`] opened and detaches it; the log
/// goes on without a file.
#[doc(hidden)]
#[cfg(not(target_arch = "wasm32"))]
pub fn close_log_file() {
  crate::core::logging::close_log_file();
}

/// How many records the log's ring holds, of every scope (for
/// `tests/e2e/dev_tools.rs`)
#[doc(hidden)]
#[cfg(dev_tools)]
pub fn log_ring_len() -> usize {
  crate::core::logging::ring_len()
}

/// The engine's debug switches as a project with this Ryo.toml resolves
/// them, over the engine's defaults, launched with the profiler asked for
/// (`ryo2d dev --profiler`) or not (for `tests/no_tools.rs`: a build without
/// tools turns every tool off)
#[doc(hidden)]
pub fn resolved_debug(
  ryo_toml: &str,
  profiler_requested: bool,
) -> crate::core::diagnostics::DebugConfig {
  crate::core::engine::EngineBuilder::new().resolved_debug(ryo_toml, profiler_requested)
}

/// Where the particles of `emitter` (an entity with an engine particle
/// emitter) are in the world, as its last step left them, oldest first (a
/// `Local` effect's through the emitter's frame in that step): its effect's
/// own, not those its sub-effects played; none without an emitter or a
/// particle store
#[doc(hidden)]
pub fn particle_positions(world: &World, emitter: Entity) -> Vec<Vec2> {
  let Some(slot) = world
    .get::<ParticleEmitter>(emitter)
    .map(|emitter| emitter.slot)
  else {
    return Vec::new();
  };
  world
    .get_resource::<ParticleStore>()
    .and_then(|store| store.pool(slot))
    .filter(|pool| pool.entity == emitter)
    .map_or_else(Vec::new, |pool| {
      let particles = &pool.main;
      particles
        .x
        .iter()
        .zip(&particles.y)
        .map(|(&x, &y)| {
          let at = Vec2::new(x, y);
          pool.local.map_or(at, |frame| frame.world_point(at))
        })
        .collect()
    })
}

/// Where the vertices of the mesh that slot `slot` of `entity`'s skeleton
/// shows are in the world, as its last step left them (moved by its
/// animations' deform keys; where its bones are, not between steps), in the
/// order of the attachment's vertices. None without a skeleton, its data, a
/// pose made for that data, or a mesh in the slot
#[doc(hidden)]
pub fn skeleton_mesh(world: &World, entity: Entity, slot: &str) -> Vec<Vec2> {
  let found = || {
    let skeleton = world.get::<Skeleton>(entity)?;
    let assets = world.get_resource::<Assets<SkeletonData>>()?;
    let handle = skeleton.data();
    let data = assets.get(handle)?;
    let seen = (handle.id(), assets.version(handle)?);
    let slot = data.slot(slot)?;
    let shown = skeleton.pose.slot_attachments.get(slot.index())?;
    let SkeletonAttachment::Mesh(mesh) = skeleton.skin_attachment(slot, shown.as_deref()?)? else {
      return None;
    };
    let root = skeleton.flip().under(skeleton.root());
    let mut parts = Parts::default();
    skeleton.parts(data, seen, root, None, &mut parts);
    parts.list.iter().find_map(|part| match part {
      Part::Mesh(part) if std::ptr::eq(part.mesh, mesh) => Some(parts.vertices(part).to_vec()),
      _ => None,
    })
  };
  found().unwrap_or_default()
}

/// A world with the asset registry, as the engine's world starts: an
/// `AssetServer` over an empty `MemorySource`, and a store for each of the
/// engine's asset types. Its handles name assets only in this world, not in
/// an engine's or another world's. A store comes only from a world (`Assets` says
/// why), so a test with no engine adds its assets here:
///
/// ```
/// use ryo2d::prelude::*;
///
/// let mut world = ryo2d::testing::asset_world();
/// let dot = world
///   .resource_mut::<Assets<Image>>()
///   .add(Image::solid_rect(4, 4, 255, 255, 255, 255));
/// world.spawn((Transform::default(), Renderable::image(dot.clone())));
/// let images = world.resource::<Assets<Image>>();
/// assert_eq!(images.get(&dot).map(Image::width), Some(4));
/// ```
pub fn asset_world() -> World {
  asset_world_over(MemorySource::new())
}

/// [`asset_world`] over `files`, a `MemorySource` the caller keeps: for a
/// bench that loads files with no engine (`benches/tilemap.rs`)
#[doc(hidden)]
pub fn asset_world_over(files: MemorySource) -> World {
  let mut world = World::new();
  insert_registry(&mut world, AssetServer::new(files));
  world
}

/// [`asset_world`] with a clock and the audio engine on kira's mock backend
/// (silent, advanced by [`audio_step`]), its audio log on: a world to test
/// what plays, with no engine or audio device. Its picks and draws start
/// from the headless engine's fixed seed, so a test's variations repeat run
/// to run; `AudioView::seed` picks another sequence.
///
/// ```
/// use std::time::Duration;
/// use ryo2d::prelude::*;
/// use ryo2d::testing::{audio_step, audio_world};
///
/// let mut world = audio_world();
/// let beep = world
///   .resource_mut::<Assets<AudioClip>>()
///   .add(AudioClip::from_frames(48_000, &[[0.2, 0.2]; 2_400]).unwrap());
/// let voice = AudioView::new(&mut world).play(&beep);
/// assert!(voice.is_playing());
/// audio_step(&mut world, Duration::from_millis(100));
/// assert!(voice.is_stopped(), "a 50 ms beep is over after 100 ms");
/// ```
pub fn audio_world() -> World {
  let mut world = asset_world();
  add_audio(&mut world);
  world
}

/// [`audio_world`] whose registry reads `files`: a test (or bench) can save
/// over a file and reload it, as hot reload would
///
/// ```
/// use std::time::Duration;
/// use ryo2d::prelude::*;
/// use ryo2d::testing::{audio_step, audio_world_over};
///
/// let files = MemorySource::new();
/// let path = "audio/mixer.mixer.ron";
/// files.insert(path, r#"(buses: { "sfx": (volume: -6.0) })"#);
/// let mut world = audio_world_over(files.clone());
/// let server = world.resource::<AssetServer>().clone();
/// let mixer = server.load_now::<Mixer>(&mut world, path).unwrap();
/// let first = world.resource::<Assets<Mixer>>().version(&mixer);
/// // Save a change over the file, and reload it as hot reload would
/// files.insert(path, r#"(buses: { "sfx": (volume: -12.0) })"#);
/// server.reload(path);
/// while world.resource::<Assets<Mixer>>().version(&mixer) == first {
///   audio_step(&mut world, Duration::ZERO);
/// }
/// ```
pub fn audio_world_over(files: MemorySource) -> World {
  let mut world = World::new();
  insert_registry(&mut world, AssetServer::new(files));
  add_audio(&mut world);
  world
}

/// A mono 16-bit WAV file of `frames` frames at `rate`, every sample
/// `value`
#[cfg(test)]
pub(crate) fn wav(rate: u32, frames: usize, value: i16) -> Vec<u8> {
  wav_samples(rate, &vec![value; frames])
}

/// A mono 16-bit WAV file at `rate` of `samples`
#[cfg(test)]
pub(crate) fn wav_samples(rate: u32, samples: &[i16]) -> Vec<u8> {
  let frames = samples.len();
  let data = u32::try_from(frames * 2).unwrap_or(u32::MAX);
  let mut bytes = Vec::with_capacity(44 + frames * 2);
  bytes.extend_from_slice(b"RIFF");
  bytes.extend_from_slice(&(36 + data).to_le_bytes());
  bytes.extend_from_slice(b"WAVEfmt ");
  bytes.extend_from_slice(&16u32.to_le_bytes());
  // PCM, one channel
  bytes.extend_from_slice(&1u16.to_le_bytes());
  bytes.extend_from_slice(&1u16.to_le_bytes());
  bytes.extend_from_slice(&rate.to_le_bytes());
  bytes.extend_from_slice(&(rate * 2).to_le_bytes());
  // Two bytes a frame, 16 bits a sample
  bytes.extend_from_slice(&2u16.to_le_bytes());
  bytes.extend_from_slice(&16u16.to_le_bytes());
  bytes.extend_from_slice(b"data");
  bytes.extend_from_slice(&data.to_le_bytes());
  for sample in samples {
    bytes.extend_from_slice(&sample.to_le_bytes());
  }
  bytes
}

/// [`audio_world`] with a meter on what the mock backend renders
#[cfg(test)]
pub(crate) fn metered_audio_world() -> (World, crate::core::audio::Meter) {
  metered_audio_world_over(MemorySource::new())
}

/// [`audio_world_over`] with a meter on what the mock backend renders
#[cfg(test)]
pub(crate) fn metered_audio_world_over(files: MemorySource) -> (World, crate::core::audio::Meter) {
  let mut world = audio_world_over(files);
  let (mut audio, meter) = AudioEngine::new_metered();
  audio.set_logging(true);
  audio.seed(crate::core::audio::HEADLESS_SEED);
  world.insert_resource(audio);
  (world, meter)
}

fn add_audio(world: &mut World) {
  world.insert_resource(Time::new(60));
  let mut audio = AudioEngine::new(false);
  audio.set_logging(true);
  audio.seed(crate::core::audio::HEADLESS_SEED);
  world.insert_resource(audio);
}

/// One frame of an [`audio_world`] lasting `dt` of real time: the clock
/// advances, the asset registry pumps, and the audio engine applies the
/// voices' commands and renders `dt` on the mock backend (in whole chunks
/// of 128 frames at 48 kHz, the rest carried to the next step); then the
/// change trackers are cleared, as the engine's `Last` clears them, so the
/// removal message `audio_system` writes as it takes its engine out of the
/// world does not pile up
pub fn audio_step(world: &mut World, dt: Duration) {
  if let Some(mut time) = world.get_resource_mut::<Time>() {
    time.advance(dt);
  }
  crate::core::asset::pump(world);
  audio_system(world);
  world.clear_trackers();
}

/// What the audio engine of a world made by [`audio_world`] did with each voice
/// and bus, oldest first: what [`HeadlessEngine::audio_log`] gives for an engine
///
/// The latest 4096 entries; none for a world with no audio engine.
///
/// ```
/// use std::time::Duration;
/// use ryo2d::prelude::*;
/// use ryo2d::testing::{AudioLogKind, audio_log, audio_step, audio_world};
///
/// let mut world = audio_world();
/// let beep = world
///   .resource_mut::<Assets<AudioClip>>()
///   .add(AudioClip::from_frames(48_000, &[[0.2, 0.2]; 2_400]).unwrap());
/// AudioView::new(&mut world).play(&beep);
/// audio_step(&mut world, Duration::from_millis(16));
/// let log = audio_log(&world);
/// assert!(log.iter().any(|entry| entry.kind == AudioLogKind::Start));
/// ```
pub fn audio_log(world: &World) -> Vec<AudioLogEntry> {
  world
    .get_resource::<AudioEngine>()
    .map(|audio| audio.log().to_vec())
    .unwrap_or_default()
}

#[cfg(test)]
mod tests {
  use std::time::Duration;

  use super::*;
  use crate::core::audio::{AudioClip, AudioView};

  #[test]
  fn the_audio_log_of_a_world_lists_what_its_engine_did() {
    let mut world = audio_world();
    let beep = world
      .resource_mut::<Assets<AudioClip>>()
      .add(AudioClip::from_frames(48_000, &[[0.2, 0.2]; 2_400]).unwrap());
    AudioView::new(&mut world).play(&beep);
    audio_step(&mut world, Duration::from_millis(16));
    assert!(
      audio_log(&world)
        .iter()
        .any(|entry| entry.kind == AudioLogKind::Start),
      "{:?}",
      audio_log(&world)
    );
    assert!(audio_log(&World::new()).is_empty());
  }
}
