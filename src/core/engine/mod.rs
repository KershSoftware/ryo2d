//! The engine: world, schedules, renderers and the window.
//!
//! [`EngineBuilder`] resolves settings and builds an [`Engine`];
//! [`Engine::run`] opens a window (`window.rs`) and runs one frame
//! (`frame.rs`) per redraw. Each frame ends by drawing the world
//! (`extract.rs`).

mod builder;
mod config;
mod extract;
mod frame;
mod frozen;
mod rumble;
mod slow_frame;
mod window;

#[cfg(dev_tools)]
use builder::ConsoleSetup;
pub use builder::EngineBuilder;
use builder::ResolvedBuild;
#[cfg(any(target_arch = "wasm32", test))]
use builder::{apply_settings_file, read_settings_file};
pub use config::EngineConfig;
use frozen::Frozen;
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;
use web_time::Instant;

use gilrs::Gilrs;
use winit::event_loop::EventLoop;
#[cfg(target_arch = "wasm32")]
use winit::event_loop::EventLoopProxy;
use winit::window::Window;

use crate::core::asset::{AssetServer, DiskSource, insert_registry};
use crate::core::audio::{AudioEngine, VolumeKind, audio_system, default_mixer};
use crate::core::capture::{AutoCaptureConfig, CaptureReport, CaptureState};
use crate::core::cursor::CursorRequest;
use crate::core::diagnostics::{
  DebugConfig, DebugStats, FrameTimings, OverlayMode, SmoothedDebugStats, SmoothedFrameTimings,
};
use crate::core::ecs::interpolate::snapshot_previous_transforms;
use crate::core::ecs::propagate::propagate_transforms;
use crate::core::ecs::{FallbackErrorHandler, IntoScheduleConfigs, Mut, Resource, World};
use crate::core::error::{EngineError, EngineResult, ErrorReport};
use crate::core::gameplay::register_gameplay_systems;
#[cfg(not(target_arch = "wasm32"))]
use crate::core::graphics::Presentation;
use crate::core::graphics::camera_mut::{
  camera_shake_system, camera_view_system, spawn_main_camera,
};
use crate::core::graphics::parallax::advance_parallax;
use crate::core::graphics::{BatchCollector, Gpu, ScreenMapping, SpriteGpuRenderer, WgpuRenderer};
use crate::core::input::Input;
use crate::core::input_script::InputScript;
use crate::core::lighting::{LightingRenderer, LightingSettings};
use crate::core::messages::register_engine_messages;
use crate::core::particles::{
  PARTICLE_HEADLESS_SEED, ParticleStore, step_particles, step_unscaled_particles,
};
#[cfg(not(target_arch = "wasm32"))]
use crate::core::particles::{StepState, run_particle_step, run_unscaled_step};
use crate::core::physics::sync::register_physics_systems;
use crate::core::physics::{Physics, PhysicsConfig};
use crate::core::render::batch::Batch2D;
use crate::core::render::ui_renderer::UiRenderer;
use crate::core::render::{
  DrawList, EntityDrawer, RenderPipeline, UiSpace, begin_debug_fixed_step, end_debug_fixed_step,
};
use crate::core::saves::{
  MemorySaves, QUIT_FLUSH_GIVE_UP, QUIT_FLUSH_WARN, SaveService, drain_save_results,
};
use crate::core::scene::{PhysicsPaused, SceneManager};
use crate::core::schedule::{
  EngineSchedules, FixedSet, Phase, PostUpdateSet, SceneSystems, UpdateSet,
};
use crate::core::settings::Settings;
use crate::core::settings::apply::AppliedSettings;
use crate::core::settings::persist::SettingsWriter;
use crate::core::shaders::EffectsManager;
use crate::core::systems::{record_trail_points, register_juice_systems};
use crate::core::text::{GlyphRasterizer, TextEngine, advance_text_reveal};
use crate::core::time::Time;
use crate::core::ui::immediate::UiCommands;
use crate::core::ui::layout::engine::LayoutEngine;
use crate::core::ui::memory::UiMemory;
use crate::core::window::{WindowInfo, WindowRequest};

#[cfg(dev_tools)]
pub(crate) use extract::game_entity_count;
pub(crate) use frame::publish_input_system;
use frame::{
  advance_clock_system, asset_registry_system, clear_trackers_system, scene_fixed_systems,
  scene_transition_system, scene_update_system, scene_update_systems, update_effects_system,
  update_messages_system,
};

/// Events the engine sends its own event loop.
// Only the web sends any
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
pub(crate) enum EngineEvent {
  /// The web's asynchronous GPU setup finished
  GpuReady(Box<Result<WgpuRenderer, crate::core::graphics::GpuError>>),
  /// The browser's save store opened, or did not within its time
  #[cfg(target_arch = "wasm32")]
  StoreLoaded(Box<Result<WebStore, crate::core::saves::SaveError>>),
}

/// The browser's save store, as it opens
#[cfg(target_arch = "wasm32")]
type WebStore = crate::core::saves::browser::BrowserStorage<crate::core::saves::idb::IdbStore>;

/// The web's start-up: the GPU and the browser's store, until both arrive
#[cfg(target_arch = "wasm32")]
type WebStartup = crate::core::saves::browser::StartupGate<
  Box<Result<WgpuRenderer, crate::core::graphics::GpuError>>,
  Box<Result<WebStore, crate::core::saves::SaveError>>,
>;

/// The scene stack. Its scenes are not `Send`, so it lives in the world as
/// a non-send resource that the scene systems take out while they run.
pub(crate) struct SceneHost {
  pub(crate) scenes: SceneManager,
}

/// A resource or message registration the builder defers to engine start.
type WorldSetup = Box<dyn FnOnce(&mut World)>;

/// A scene (or the console) asked to quit; the frame loop stops.
#[derive(Resource)]
pub(crate) struct QuitRequested;

/// What sets the frame rate: with vsync on the display's refresh rate
/// (`target_fps` is not used), with it off `target_fps`
pub(crate) fn frame_rate_summary(vsync: bool, target_fps: u32) -> String {
  if vsync {
    "vsync on: frames follow the display's refresh rate".to_string()
  } else {
    format!("vsync off: up to {target_fps} fps")
  }
}

/// Set the overlays' switches (`(show_fps, show_frame_timing, show_stats)`,
/// as `OverlayMode::to_flags` gives them) from wherever they are asked for:
/// the live switches, the overlay mode, the player's FPS setting and the
/// applied settings all follow, so the change is not applied again. A free
/// function, since the console's commands reach the engine's state through
/// `EngineHooks`
pub(crate) fn set_overlay(
  world: &mut World,
  debug: &mut DebugConfig,
  overlay: &mut OverlayMode,
  applied: &mut AppliedSettings,
  (show_fps, show_frame_timing, show_stats): (bool, bool, bool),
) {
  debug.show_fps = show_fps;
  debug.show_frame_timing = show_frame_timing;
  debug.show_stats = show_stats;
  *overlay = OverlayMode::from_flags(show_fps, show_frame_timing, show_stats);
  if let Some(mut settings) = world.get_resource_mut::<Settings>()
    && settings.show_fps() != show_fps
  {
    settings.set_show_fps(show_fps);
  }
  applied.values.show_fps = show_fps;
}

/// The main engine struct
pub struct Engine {
  /// What the build resolved
  config: Frozen<EngineConfig>,
  /// The live debug switches, begun as the build's
  debug: DebugConfig,
  window: Option<Arc<Window>>,
  renderer: Option<WgpuRenderer>,
  world: World,
  schedules: EngineSchedules,
  // GPU renderers the passes draw with (engine-owned, not resources)
  pub(crate) sprite_gpu: Option<SpriteGpuRenderer>,
  pub(crate) batch: Option<Batch2D>,
  /// The UI's own renderer (beside the batch, which it shares the UI
  /// camera's bind group with)
  ui_renderer: Option<UiRenderer>,
  pub(crate) lighting: Option<LightingRenderer>,
  entity_drawer: EntityDrawer,
  pub(crate) tile_drawer: crate::core::render::tiles::TileDrawer,
  /// The engine's particles, one run per emitter (its query kept)
  particle_drawer: crate::core::particles::ParticleDrawer,
  // Text layout (synced with `Fonts`), the glyph rasterizer for that
  // registry and the text warnings already given
  text: TextEngine,
  glyph_raster: GlyphRasterizer,
  pub(crate) text_warned: std::collections::HashSet<u64>,
  // Each camera's uniform buffer, kept across frames
  camera_uniforms: crate::core::graphics::camera_gpu::CameraUniforms,
  // The frame's cameras in render order (reused across frames), the
  // texture cameras left out for want of their target, and those already
  // warned about
  camera_draws: Vec<crate::core::render::CameraDraw>,
  // Extraction's buffers, emptied and refilled each frame (borrowed items
  // are recycled into the frame's lifetime)
  camera_globals: Vec<(
    crate::core::ecs::Entity,
    crate::core::graphics::camera_gpu::CameraGlobals,
  )>,
  lights: Vec<crate::core::lighting::FrameLight>,
  /// The lights' query, made the first frame
  light_query: Option<crate::core::ecs::kernel::QueryState<extract::LightItem>>,
  /// The occluders' query, made the first lit frame
  occluder_query: Option<crate::core::ecs::kernel::QueryState<extract::OccluderItem>>,
  parallax: Vec<crate::core::graphics::SpriteInstance>,
  poly_points: Vec<crate::core::render::batch::PolyPoint>,
  targetless_cameras: Vec<crate::core::ecs::Entity>,
  warned_targetless: std::collections::HashSet<crate::core::ecs::Entity>,
  draw_list: DrawList,
  batch_collector: BatchCollector,
  /// Where the renderer has read the images' events to (their `Removed`
  /// free textures, their `Modified` start new ones), and the freed and
  /// changed ids of a frame (reused)
  image_events: crate::core::ecs::kernel::MessageCursor<
    crate::core::asset::AssetEvent<crate::core::graphics::Image>,
  >,
  freed_images: Vec<crate::core::asset::AssetId<crate::core::graphics::Image>>,
  changed_images: Vec<crate::core::asset::AssetId<crate::core::graphics::Image>>,
  /// Where the renderer has read the shaders' events to (their `Removed`
  /// free pipelines), and the freed ids of a frame (reused)
  shader_events: crate::core::ecs::kernel::MessageCursor<
    crate::core::asset::AssetEvent<crate::core::ecs::Shader>,
  >,
  freed_shaders: Vec<crate::core::asset::AssetId<crate::core::ecs::Shader>>,
  /// The checker drawn in place of an image that is not loaded (debug
  /// builds), added at startup
  missing_image: crate::core::asset::Handle<crate::core::graphics::Image>,
  // UI: the frame's recorded draws and the UI space they are in
  ui_commands: UiCommands,
  /// What the UI sizes images by, brought in line with the world's store
  /// at the start of each UI pass
  ui_images: crate::core::ui::image_sizes::ImageSizes,
  /// The UI space; `set_ui_space` changes it
  ui_space: UiSpace,
  /// The UI scale the build (Ryo.toml or the builder) or a `WindowRequest`
  /// asked for (`None`: the automatic scale), which the UI space is
  /// computed at
  requested_ui_scale: Option<f32>,
  /// UI render retention: what the UI image holds
  ui_retain: crate::core::render::ui_retain::UiRetain,
  /// The draws the last frame's `ui` pass was given (0 when it did not run)
  ui_draw_count: u32,
  /// Mouse buttons whose press the UI took: until released, their held
  /// state and release are the UI's too
  ui_mouse_capture: Vec<winit::event::MouseButton>,
  /// Bindings of the UI actions the UI used (a direction, Confirm, Back,
  /// Tab, a tab switch): until released, gameplay never sees them
  ui_binding_capture: Vec<crate::core::input::Binding>,
  /// What input prompts read (the last device, the bindings, the game's
  /// glyphs), refreshed before each UI pass and read by world text
  prompts: std::sync::Arc<crate::core::ui::immediate::PromptContext>,
  /// When `TextIcons` last changed as `prompts` copied it
  prompt_icons: Option<crate::core::ecs::kernel::Tick>,
  /// What the UI remembers between frames: records, widget state, focus
  ui_memory: UiMemory,
  /// The `debug:ui-rebuilds` overlay's outlines
  ui_rebuilds: crate::core::ui::debug::RebuildsOverlay,
  /// Lays the UI's containers out, kept between frames
  ui_layout: LayoutEngine,
  /// The query `reload_trees` keeps over the trees built from UI files
  ui_sources: crate::core::ui::nodes::SourceQuery,
  /// The `UiTheme` generation whose skin images are loaded
  theme_generation: Option<u64>,
  /// The `UiTheme` generation whose sounds are loaded
  sounds_generation: Option<u64>,
  /// What the theme's UI sounds play, by event (`UiSound::ALL`'s order)
  ui_sounds: [Option<crate::core::ui::ThemeSoundSource>; 5],
  /// How many of this frame's UI sounds were played already (a rerun pass
  /// appends to the frame's list)
  sounds_played: usize,
  /// UI passes run this frame (a scene switched from `ui` runs a second)
  ui_pass_index: u32,
  /// What the frame's UI pass did besides drawing, for headless snapshots
  #[cfg(not(target_arch = "wasm32"))]
  ui_pass_log: frame::UiPassLog,
  /// The console's cursor override this frame (`None` = no opinion); the
  /// console itself is the world's `Console`
  #[cfg(dev_tools)]
  console_cursor: Option<crate::core::cursor::CursorStyle>,
  /// The last frame's console tick on the CPU (a closed console's check
  /// included); the dev windows are drawn by the window loop, outside a frame.
  /// The timer reads the clock twice a frame in every build with the tools,
  /// whether or not anything reads it
  #[cfg(dev_tools)]
  #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
  tools_time: std::time::Duration,
  /// Which cursor the window shows: the console's override, else the game's
  cursor_resolver: crate::core::cursor::CursorResolver,
  /// The left button was released: show the cursor again (macOS applies a
  /// new icon lazily)
  cursor_refresh: bool,
  pub(crate) capture: CaptureState,
  input_script: InputScript,
  frame_timings: FrameTimings,
  /// The last frame's UI pass on the CPU, its rerun passes included
  #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
  ui_pass_time: std::time::Duration,
  /// The last frame's entity drawer (`EntityDrawer::collect`) on the CPU
  #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
  entity_draw_time: std::time::Duration,
  /// The last frame's `Batch2D::prepare` on the CPU
  #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
  batch_prepare_time: std::time::Duration,
  smoothed_timings: SmoothedFrameTimings,
  overlay_mode: OverlayMode,
  debug_stats: DebugStats,
  smoothed_stats: SmoothedDebugStats,
  debug_keys_enabled: bool,
  last_fps_log: Instant,
  // The dev windows (native, a build with the tools; the profiler's with
  // its feature)
  #[cfg(all(feature = "profiler", not(target_arch = "wasm32")))]
  profiler_window: Option<crate::core::windows::profiler_window::ProfilerWindow>,
  #[cfg(all(dev_tools, not(target_arch = "wasm32")))]
  logger_window: Option<crate::core::windows::logger_window::LoggerWindow>,
  game_window_focused: bool,
  #[cfg(all(feature = "profiler", not(target_arch = "wasm32")))]
  profiler_window_focused: bool,
  #[cfg(all(dev_tools, not(target_arch = "wasm32")))]
  logger_window_focused: bool,
  #[cfg(all(feature = "profiler", not(target_arch = "wasm32")))]
  pending_open_profiler: bool,
  #[cfg(all(dev_tools, not(target_arch = "wasm32")))]
  pending_open_logger: bool,
  pending_toggle_borderless: bool,
  // Window and input plumbing
  gilrs: Option<Gilrs>,
  /// Each gilrs pad's motors, made once and reused
  rumble: rumble::RumblePlayer<rumble::GilrsMotors>,
  /// The game clock was paused at the last rumble pass (a pause stops rumble)
  rumble_paused: bool,
  custom_cursor_cache: HashMap<String, winit::window::CustomCursor>,
  cursor_locked: bool,
  /// The game window is hidden (covered, on another space, minimised):
  /// frames run but are not drawn
  window_occluded: bool,
  /// Frames run since the engine started, to tell the startup frames apart
  frames_run: u64,
  /// The scene manager's entry count after the last frame
  last_scene_entries: u64,
  /// A slow frame's warning, held until the window is known to have stayed up
  slow_frame: slow_frame::SlowFrameHold,
  surface_needs_reconfigure: bool,
  /// The first failure of the run (a project file that could not be used,
  /// the window, the GPU), returned from `run`
  exit_error: Option<EngineError>,
  // Delivers the web's asynchronous GPU setup and save store to the event loop
  #[cfg(target_arch = "wasm32")]
  proxy: Option<EventLoopProxy<EngineEvent>>,
  /// The first scene waits for both
  #[cfg(target_arch = "wasm32")]
  startup: WebStartup,
  last_window_size: (u32, u32),
  // The window has a zero side: frames run but nothing is drawn
  minimized: bool,
  /// A vsync setting to apply to the renderer after the frame
  pending_vsync: Option<bool>,
  /// The engine's settings as last applied
  applied_settings: AppliedSettings,
  /// Built headless (`HeadlessEngine`, `RYO_HEADLESS`): no wall-clock overlays
  headless: bool,
  /// Where a windowed native engine keeps its log file (the save folder)
  #[cfg(not(target_arch = "wasm32"))]
  log_folder: Option<std::path::PathBuf>,
  /// The log scope of the thread that built the engine: its frames log in
  /// it, and so do the threads it spawns (0 in a game; a test's capture)
  log_scope: u64,
  /// Run the frame's logic but do not draw it (an unfocused window with
  /// background rendering off)
  skip_present: bool,
  // Headless runs (`RYO_HEADLESS`), and the wall time each of their steps
  // takes at least (`RYO_HEADLESS_HZ`)
  offscreen_run: bool,
  offscreen_refused: bool,
  offscreen_pace: Option<std::time::Duration>,
  /// The game's name and version, for the console's `system:version`
  #[cfg(dev_tools)]
  game_name: Option<String>,
  #[cfg(dev_tools)]
  game_version: Option<String>,
  /// The name the browser keeps the saves under
  #[cfg(target_arch = "wasm32")]
  store_name: String,
  /// The store a headless engine (or a builder's `memory_saves`) keeps saves
  /// in, for `HeadlessEngine::saves`
  #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
  memory_saves: Option<MemorySaves>,
}

/// Result of rendering and presenting one frame.
#[derive(Debug, Clone)]
pub(crate) enum PresentOutcome {
  /// The frame reached the screen (or offscreen target)
  Presented,
  /// Nothing was presented (surface outdated/lost, or no renderer yet)
  Skipped,
  /// Rendering failed in a way the window loop treats as fatal
  Fatal(crate::core::graphics::GpuError),
}

/// Result of one engine frame (logic + render).
#[derive(Debug, Clone)]
pub(crate) enum FrameOutcome {
  Presented,
  Skipped,
  /// The scene or console asked to quit; nothing was rendered
  Quit,
  /// Rendering failed fatally
  Fatal(crate::core::graphics::GpuError),
  /// The frame could not run; the reason was kept with `Engine::fail`
  Failed,
}

/// `RYO_CAPTURE_*` and `RYO_INPUT` from the environment, warnings reported;
/// the last value is whether any of them was invalid
fn scripted_run_from_env() -> (AutoCaptureConfig, InputScript, bool) {
  let (capture, warnings) = AutoCaptureConfig::from_env();
  for warning in &warnings {
    log::warn!("{}", warning);
  }
  let (script, warning) = InputScript::from_env();
  let invalid = !warnings.is_empty() || warning.is_some();
  if let Some(warning) = warning {
    log::warn!("{}", warning);
  }
  (capture, script, invalid)
}

/// `RYO_HEADLESS_HZ` from the environment, its warning reported: the wall
/// time each step of a headless run takes at least, and whether the value
/// was invalid
fn headless_pace_from_env() -> (Option<std::time::Duration>, bool) {
  let (pace, warning) = crate::core::capture::headless_pace_from_env();
  if let Some(warning) = &warning {
    log::warn!("{}", warning);
  }
  (pace, warning.is_some())
}

/// Systems that fail panic in debug builds and log in release builds.
fn handle_system_error(error: crate::core::ecs::SystemError, ctx: crate::core::ecs::ErrorContext) {
  if cfg!(debug_assertions) {
    crate::core::ecs::kernel::panic_on_error(error, ctx);
  } else {
    log::error!("{ctx}: {error}");
  }
}

/// Insert the resources scene callbacks and systems expect (the GPU ones
/// follow in `Engine::init_gpu`). The particle store holds the config's
/// budget, its emitters' engine seeds drawn from `particle_seed`.
pub(crate) fn init_world_resources(
  world: &mut World,
  config: &EngineConfig,
  registry: AssetServer,
  audio: AudioEngine,
  particle_seed: u64,
  vsync: bool,
) {
  let (w, h) = config.settings.resolution;
  world.insert_resource(Time::new(config.settings.fixed_hz));
  world.insert_resource(Input::new());
  world.insert_resource(ScreenMapping::new(config.presentation, (w, h), 1.0));
  spawn_main_camera(world, glam::Vec2::new(w as f32, h as f32));
  insert_registry(world, registry);
  world.insert_resource(audio);
  world.insert_resource(ParticleStore::new(
    config.settings.particle_budget,
    particle_seed,
  ));
  world.insert_resource(crate::core::skeleton::SkeletonStore::default());
  world.insert_resource(EffectsManager::new());
  world.insert_resource(crate::core::render::Look::default());
  world.insert_resource(LightingSettings::default());
  crate::core::lighting::insert_occluder_index(world);
  world.insert_resource(crate::core::graphics::RenderTargets::default());
  world.insert_resource(crate::core::render::DebugDraw::default());
  world.insert_resource(WindowRequest::default());
  world.insert_resource(CursorRequest::default());
  // The UI scale follows from the UI space, which `Engine::new` sets
  world.insert_resource(WindowInfo::new(config.initial_display_mode, vsync));
  world.insert_resource(RenderPipeline::default_2d());
  crate::core::text::insert_fonts(world);
  world.insert_resource(crate::core::text::TextIcons::default());
  world.insert_resource(crate::core::text::TextEffects::default());
  world.insert_resource(crate::core::ui::UiTheme::default());
  world.insert_resource(PhysicsPaused(false));
  // Audio first, so that it is entered first and left last
  crate::core::audio::register_scene_scope(world);
  crate::core::particles::register_scene_scope(world);
  crate::core::skeleton::register_scene_scope(world);
  #[cfg(dev_tools)]
  crate::core::console::register_scene_scope(world);
  // Shared by map landings and the map drawer from the first frame, so a
  // map spawned entering the first scene is padded off the frame too
  world.insert_resource(crate::core::tilemap::padded::PaddedCache::default());
  world.insert_resource(frame::PendingTickCheck::default());
  world.add_observer(frame::record_tick_check);
  world.insert_resource(PhysicsConfig::default());
  world.insert_resource(Physics::new());
  #[cfg(dev_tools)]
  world.insert_resource(crate::core::console::Console::new());
  world.insert_resource(FallbackErrorHandler(handle_system_error));
  register_engine_messages(world);
}

/// The engine's own systems, in their phases and sets.
fn register_engine_systems(schedules: &mut EngineSchedules) {
  schedules.add_systems(
    Phase::First,
    (
      advance_clock_system,
      publish_input_system,
      update_messages_system,
    )
      .chain(),
  );
  schedules.add_systems(
    Phase::PreUpdate,
    // The pump after the transition: in a switch's frame, what the leaving scene let go is
    // freed and what the entering one asked for is pumped before the new scene's UI pass.
    // Maps spawn after the pump, so a map whose asset lands this frame spawns this frame,
    // and a spawned map follows a saved file in the frame its reload lands; then streamed
    // maps load and unload chunks round their anchors, and class tiles follow the chunks
    // loaded and unloaded, before anything draws or collides
    (
      scene_transition_system,
      asset_registry_system,
      crate::core::tilemap::spawn_maps,
      crate::core::tilemap::reload_maps,
      crate::core::tilemap::stream_maps,
      crate::core::tilemap::follow_chunk_swaps,
    )
      .chain(),
  );
  schedules.add_systems(Phase::PreUpdate, drain_save_results);
  schedules.add_systems(
    Phase::FixedUpdate,
    (begin_debug_fixed_step, snapshot_previous_transforms)
      .chain()
      .in_set(FixedSet::Snapshot),
  );
  register_juice_systems(schedules);
  schedules.add_systems(
    Phase::FixedUpdate,
    scene_update_system.in_set(FixedSet::Scene),
  );
  schedules.add_systems(
    Phase::FixedUpdate,
    scene_fixed_systems
      .in_set(FixedSet::Game)
      .in_set(SceneSystems),
  );
  register_physics_systems(schedules);
  register_gameplay_systems(schedules);
  crate::core::tilemap::register_tilemap_systems(schedules);
  schedules.add_systems(
    Phase::FixedUpdate,
    propagate_transforms.in_set(FixedSet::Transforms),
  );
  schedules.add_systems(
    Phase::FixedUpdate,
    // A skeleton's event sounds play from the events its step just sent
    (
      crate::core::skeleton::update_skeletons,
      crate::core::skeleton::play_skeleton_sounds,
    )
      .chain()
      .in_set(FixedSet::Skeletons),
  );
  schedules.add_systems(
    Phase::FixedUpdate,
    step_particles.in_set(FixedSet::Particles),
  );
  schedules.add_systems(
    Phase::FixedUpdate,
    (record_trail_points, end_debug_fixed_step)
      .chain()
      .in_set(FixedSet::Trails),
  );
  schedules.add_systems(
    Phase::Update,
    scene_update_systems
      .in_set(UpdateSet::Game)
      .in_set(SceneSystems),
  );
  schedules.add_systems(
    Phase::PostUpdate,
    (
      propagate_transforms.in_set(PostUpdateSet::Transforms),
      // A skeleton added, or whose data landed or reloaded, since its last
      // step gets its pose and its sockets their places in this frame,
      // before anything reads where they are
      crate::core::skeleton::pose_new_skeletons
        .after(PostUpdateSet::Transforms)
        .before(crate::core::lighting::update_occluder_index)
        .before(PostUpdateSet::Camera),
      // After propagation, so the tile maps' occluders (built before it)
      // and every move of the frame are in the index
      crate::core::lighting::update_occluder_index.after(PostUpdateSet::Transforms),
      (camera_shake_system, camera_view_system)
        .chain()
        .in_set(PostUpdateSet::Camera),
      (advance_parallax, advance_text_reveal, update_effects_system)
        .chain()
        .in_set(PostUpdateSet::Extract),
      // Unscaled emitters, on the frame's real time
      step_unscaled_particles.in_set(PostUpdateSet::Extract),
      // After the scene's update and the cameras (the listener)
      audio_system.after(PostUpdateSet::Camera),
    ),
  );
  // Removal events last two tracker clears, and the fixed steps may not run
  // that often: physics tracks removals (including lost bodies and parents,
  // whose colliders the next step gives a new owner) and re-enables every
  // frame too, before the trackers are cleared. Additions and edits are
  // tick-based and wait for the next fixed step.
  schedules.add_systems(
    Phase::Last,
    (
      crate::core::physics::sync::forget_removed,
      crate::core::physics::sync::track_disabled,
      clear_trackers_system,
    )
      .chain(),
  );
}

impl Engine {
  fn new(resolved: ResolvedBuild, headless: bool) -> Self {
    let ResolvedBuild {
      config,
      initial_scene,
      settings,
      #[cfg(dev_tools)]
      game_name,
      #[cfg(dev_tools)]
      game_version,
      #[cfg(target_arch = "wasm32")]
      store_name,
      #[cfg(not(target_arch = "wasm32"))]
        store_name: _,
      #[cfg(dev_tools)]
      console_setup,
      pending_resources,
      mut schedules,
      saved_bindings,
      workspace,
      asset_source,
      hot_reload,
      settings_writer,
      saves,
      memory_saves,
      project_error,
    } = resolved;

    // The log is installed before anything logs; another `log` logger set
    // first is kept, and said once on stderr
    crate::core::logging::ensure();
    let log_scope = crate::core::logging::current_scope();
    if headless {
      crate::core::logging::headless_run();
    }

    let initial_size = config.settings.resolution;
    // A project that could not be used keeps nothing on disk, as headless
    // runs do: the run ends before its first frame
    let keeps_files = !headless && project_error.is_none();
    #[cfg(not(target_arch = "wasm32"))]
    let log_folder = workspace
      .as_ref()
      .filter(|_| keeps_files)
      .map(crate::core::config::Workspace::save_location);

    // Tell players and developers where settings and saves are kept
    if keeps_files && let Some(workspace) = &workspace {
      log::info!("Save data: {}", workspace.save_location().display());
    }

    // Assets load from the project's asset folder unless the game gave a source
    let registry = AssetServer::with_source(asset_source.unwrap_or_else(|| {
      let root = workspace.as_ref().map_or_else(
        || std::path::PathBuf::from("assets"),
        crate::core::config::Workspace::assets_dir,
      );
      Box::new(DiskSource::new(root))
    }));
    // Changed files reload only while hot reload is on: otherwise no watcher starts
    if hot_reload {
      registry.start_watching();
    }

    // Initialize gamepad input (gracefully handle no gamepad support)
    let gilrs = if headless {
      None
    } else {
      match Gilrs::new() {
        Ok(g) => {
          log::info!("Gamepad support initialized");
          Some(g)
        }
        Err(e) => {
          log::warn!(
            "Could not initialize gamepad support: {}. Continuing without gamepads.",
            e
          );
          None
        }
      }
    };

    let mut debug = config.debug.clone();
    if headless {
      // Wall-clock overlays would make headless frames differ run to run
      debug.show_fps = false;
      debug.show_frame_timing = false;
      debug.show_stats = false;
      debug.logger_window = false;
      debug.dev_window_keys = false;
    }

    let debug_keys_enabled = !debug.disable_debug_keys && !headless;
    let initial_overlay_mode =
      OverlayMode::from_flags(debug.show_fps, debug.show_frame_timing, debug.show_stats);
    let requested_ui_scale = config.settings.ui_scale;
    let initial_ui_space = UiSpace::of(
      &ScreenMapping::new(config.presentation, initial_size, 1.0),
      requested_ui_scale,
      config.settings.ui_resolution,
    );

    // The built-ins, then the builder's console calls in the order made: a
    // builder command named like a built-in replaces it
    #[cfg(dev_tools)]
    let console_commands = {
      use crate::core::console::{ConsoleCommands, Handler, add_builtins};
      let mut commands = ConsoleCommands::default();
      add_builtins(&mut commands);
      for setup in console_setup {
        match setup {
          ConsoleSetup::Add(spec, handler) => commands.add(spec, Handler::World(handler)),
          ConsoleSetup::Remove(name) => {
            commands.remove(&name);
          }
        }
      }
      commands
    };

    let (capture_config, input_script) = if headless {
      (AutoCaptureConfig::default(), InputScript::default())
    } else {
      let (capture, script, _) = scripted_run_from_env();
      (capture, script)
    };

    let mut world = World::new();
    // On the device, or silently on kira's mock backend when headless or
    // when the device fails to open, at the player's volume settings
    let mut audio_engine = AudioEngine::open(!headless, config.settings.audio_buffer_frames);
    // A headless run picks clips and draws gains and pitches the same way
    // each time, so its captures and tests repeat
    if headless {
      audio_engine.seed(crate::core::audio::HEADLESS_SEED);
    }
    // And seeds its particle emitters the same way each time
    let particle_seed = if headless {
      PARTICLE_HEADLESS_SEED
    } else {
      rand::random()
    };
    for kind in VolumeKind::ALL {
      audio_engine.set_volume_setting(kind, settings.volume(kind));
    }
    let applied_settings = AppliedSettings::new(*settings.values());
    init_world_resources(
      &mut world,
      &config,
      registry,
      audio_engine,
      particle_seed,
      settings.vsync(),
    );
    // Headless engines have no gilrs: tests read the requests they log
    if headless {
      world.resource_mut::<Input>().record_rumble(true);
    }
    #[cfg(dev_tools)]
    {
      world.insert_resource(console_commands);
      // Everything the ring holds of this engine's scope: the builder's
      // warnings, and those of the game's `main`
      let (seq, mark) = crate::core::logging::mirror_start(log_scope);
      world
        .resource_mut::<crate::core::console::Console>()
        .start_log(seq, mark);
    }
    world.insert_resource(saves);
    world.insert_resource(settings);
    if let Some(writer) = settings_writer {
      world.insert_resource(writer);
    }
    if let Some(project) = &config.settings.tiled_project {
      let server = world.resource::<AssetServer>();
      server.register_loader(crate::core::tilemap::TiledMapLoader::with_project(
        project.clone(),
      ));
      server.register_loader(crate::core::tilemap::TiledTilesetLoader::with_project(
        project.clone(),
      ));
    }
    // The game's mixer builds the bus tree once it loads; without one, the
    // standard layout plays
    let mixer = default_mixer(world.resource::<AssetServer>());
    world.resource_mut::<AudioEngine>().set_mixer(mixer);
    // Drawn in place of an image that is not loaded (debug builds); held,
    // so it lives as long as the engine
    let missing_image =
      crate::core::asset::AssetsView::new(&mut world).add(crate::core::graphics::Image::checker());
    for insert in pending_resources {
      insert(&mut world);
    }
    if let Some(saved) = &saved_bindings {
      world
        .resource_mut::<Input>()
        .actions_mut()
        .load_saved(saved);
    }
    let values = *world.resource::<Settings>().values();
    world
      .resource_mut::<Input>()
      .set_player_deadzones(values.stick_deadzone, values.trigger_deadzone);
    world.insert_non_send(SceneHost {
      scenes: SceneManager::with_scene(initial_scene),
    });
    register_engine_systems(&mut schedules);

    let mut engine = Engine {
      config: Frozen::new(config),
      debug,
      window: None,
      renderer: None,
      world,
      schedules,
      sprite_gpu: None,
      batch: None,
      ui_renderer: None,
      lighting: None,
      entity_drawer: EntityDrawer::default(),
      tile_drawer: Default::default(),
      particle_drawer: Default::default(),
      text: TextEngine::new(),
      glyph_raster: GlyphRasterizer::new(),
      text_warned: Default::default(),
      camera_uniforms: Default::default(),
      camera_draws: Vec::new(),
      camera_globals: Vec::new(),
      lights: Vec::new(),
      light_query: None,
      occluder_query: None,
      parallax: Vec::new(),
      poly_points: Vec::new(),
      targetless_cameras: Vec::new(),
      warned_targetless: Default::default(),
      draw_list: DrawList::default(),
      batch_collector: BatchCollector::new(),
      image_events: Default::default(),
      freed_images: Vec::new(),
      changed_images: Vec::new(),
      shader_events: Default::default(),
      freed_shaders: Vec::new(),
      missing_image,
      ui_commands: UiCommands::default(),
      ui_images: Default::default(),
      ui_space: initial_ui_space,
      requested_ui_scale,
      ui_retain: Default::default(),
      ui_draw_count: 0,
      ui_mouse_capture: Vec::new(),
      ui_binding_capture: Vec::new(),
      prompts: Default::default(),
      prompt_icons: None,
      ui_memory: UiMemory::new(),
      ui_rebuilds: Default::default(),
      ui_layout: LayoutEngine::new(),
      ui_sources: Default::default(),
      // None: the starting theme's skins load on the first pass
      theme_generation: None,
      sounds_generation: None,
      ui_sounds: Default::default(),
      sounds_played: 0,
      ui_pass_index: 0,
      #[cfg(not(target_arch = "wasm32"))]
      ui_pass_log: frame::UiPassLog::default(),
      #[cfg(dev_tools)]
      console_cursor: None,
      #[cfg(dev_tools)]
      tools_time: std::time::Duration::ZERO,
      cursor_resolver: crate::core::cursor::CursorResolver::default(),
      cursor_refresh: false,
      capture: CaptureState::new(capture_config),
      input_script,
      frame_timings: FrameTimings::default(),
      ui_pass_time: std::time::Duration::ZERO,
      entity_draw_time: std::time::Duration::ZERO,
      batch_prepare_time: std::time::Duration::ZERO,
      smoothed_timings: SmoothedFrameTimings::default(),
      overlay_mode: initial_overlay_mode,
      debug_stats: DebugStats::default(),
      smoothed_stats: SmoothedDebugStats::default(),
      debug_keys_enabled,
      last_fps_log: Instant::now(),
      #[cfg(all(feature = "profiler", not(target_arch = "wasm32")))]
      profiler_window: None,
      #[cfg(all(dev_tools, not(target_arch = "wasm32")))]
      logger_window: None,
      game_window_focused: true,
      rumble: Default::default(),
      rumble_paused: false,
      #[cfg(all(feature = "profiler", not(target_arch = "wasm32")))]
      profiler_window_focused: false,
      #[cfg(all(dev_tools, not(target_arch = "wasm32")))]
      logger_window_focused: false,
      #[cfg(all(feature = "profiler", not(target_arch = "wasm32")))]
      pending_open_profiler: false,
      #[cfg(all(dev_tools, not(target_arch = "wasm32")))]
      pending_open_logger: false,
      pending_toggle_borderless: false,
      gilrs,
      custom_cursor_cache: HashMap::new(),
      cursor_locked: false,
      window_occluded: false,
      frames_run: 0,
      last_scene_entries: 0,
      slow_frame: slow_frame::SlowFrameHold::default(),
      surface_needs_reconfigure: false,
      exit_error: None,
      #[cfg(target_arch = "wasm32")]
      proxy: None,
      #[cfg(target_arch = "wasm32")]
      startup: WebStartup::new(),
      last_window_size: initial_size,
      minimized: false,
      pending_vsync: None,
      applied_settings,
      headless,
      #[cfg(not(target_arch = "wasm32"))]
      log_folder,
      log_scope,
      skip_present: false,
      offscreen_run: false,
      offscreen_refused: false,
      offscreen_pace: None,
      #[cfg(dev_tools)]
      game_name,
      #[cfg(dev_tools)]
      game_version,
      #[cfg(target_arch = "wasm32")]
      store_name,
      memory_saves,
    };
    // Given again though the struct holds it: this sets `WindowInfo`'s UI scale
    engine.set_ui_space(initial_ui_space);
    if let Some(error) = project_error {
      engine.fail(error.into());
    }
    engine
  }

  // =============================================================================
  // Main Loop
  // =============================================================================

  /// Run the engine until the game quits or the window closes.
  ///
  /// Returns the failure that ended the run: a Ryo.toml that could not be
  /// used (before any window opens), the window or event loop, or the GPU.
  /// The failure is also written to the log once, with its causes. On the
  /// web the browser takes the loop and this returns at once, so only a
  /// failure found before then is returned; a later one is logged.
  ///
  /// With `RYO_HEADLESS=1` in a dev build this renders offscreen instead of
  /// opening a window (see [`capture`](crate::core::capture)).
  pub fn run(mut self) -> EngineResult<()> {
    // A project that could not be used stops the run before it starts
    if self.exit_error.is_some() {
      return self.finish_run();
    }

    #[cfg(not(target_arch = "wasm32"))]
    if self.offscreen_run {
      return self.run_offscreen();
    }

    #[cfg(not(target_arch = "wasm32"))]
    self.open_log_file();

    #[cfg(dev_tools)]
    Self::print_startup_banner(
      &self.config,
      &self.debug,
      self.world.resource::<WindowInfo>().vsync(),
      self.debug_keys_enabled,
    );

    log::info!("Initializing {}...", self.config.settings.title);
    let (width, height) = self.config.settings.resolution;
    log::info!("Resolution: {width}x{height}");
    log::info!(
      "Frame rate: {}",
      frame_rate_summary(
        self.world.resource::<WindowInfo>().vsync(),
        self.config.settings.target_fps
      )
    );

    let event_loop = match EventLoop::<EngineEvent>::with_user_event().build() {
      Ok(event_loop) => event_loop,
      Err(error) => {
        self.fail(EngineError::EventLoop(error));
        return self.finish_run();
      }
    };

    // The browser owns the loop: hand the engine to it and return
    #[cfg(target_arch = "wasm32")]
    {
      use winit::platform::web::EventLoopExtWebSys;
      console_error_panic_hook::set_once();
      self.proxy = Some(event_loop.create_proxy());
      event_loop.spawn_app(self);
      Ok(())
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
      if let Err(error) = event_loop.run_app(&mut self) {
        self.fail(EngineError::EventLoop(error));
      }
      // Lines logged after the loop's last event reach the file too
      crate::core::logging::flush_log_file();
      self.finish_run()
    }
  }

  /// Keeps the first failure of the run and writes its report to the log
  /// once, as an error; a failure after the first is not kept, and is logged
  /// as a warning that follows it (the run is already ending)
  pub(crate) fn fail(&mut self, error: EngineError) {
    if self.exit_error.is_some() {
      crate::core::logging::in_scope(self.log_scope, || {
        log::warn!("after the run had already failed: {}", error.report());
      });
      return;
    }
    crate::core::logging::in_scope(self.log_scope, || log::error!("{}", error.report()));
    self.exit_error = Some(error);
  }

  /// Whether a failure has been kept: the run is ending
  pub(crate) fn has_failed(&self) -> bool {
    self.exit_error.is_some()
  }

  /// Whether `outcome` ends the run; a fatal one is kept with [`fail`](Self::fail)
  /// (a failed one was kept by the frame)
  pub(crate) fn ends_run(&mut self, outcome: FrameOutcome) -> bool {
    match outcome {
      FrameOutcome::Presented | FrameOutcome::Skipped => false,
      FrameOutcome::Quit | FrameOutcome::Failed => true,
      FrameOutcome::Fatal(error) => {
        self.fail(error.into());
        true
      }
    }
  }

  /// The kept failure, taken, when it is a project that could not be used
  /// (`HeadlessEngine`, which reports it in place of a run)
  #[cfg(not(target_arch = "wasm32"))]
  pub(crate) fn project_failure(&mut self) -> Option<crate::core::config::ProjectError> {
    match self.exit_error.take()? {
      EngineError::Project(error) => Some(error),
      other => {
        self.exit_error = Some(other);
        None
      }
    }
  }

  /// What `run` returns once the loop has ended: the kept failure, if any
  pub(crate) fn finish_run(&mut self) -> EngineResult<()> {
    self.exit_error.take().map_or(Ok(()), Err)
  }

  /// A windowed native engine keeps the log in its save folder and writes a
  /// panic to it. A file that cannot be had is said once and the game runs
  /// without it.
  #[cfg(not(target_arch = "wasm32"))]
  fn open_log_file(&self) {
    let Some(folder) = &self.log_folder else {
      crate::core::logging::no_log_file();
      return;
    };
    if let Some(path) = crate::core::logging::open_log_file(folder) {
      log::info!("Log file: {}", path.display());
    }
  }

  /// Make [`run`](Self::run) render offscreen with these schedules (`RYO_HEADLESS`).
  pub(crate) fn prepare_offscreen_run(&mut self, capture: AutoCaptureConfig, script: InputScript) {
    self.capture = CaptureState::new(capture);
    self.input_script = script;
    self.offscreen_run = true;
  }

  /// `RYO_HEADLESS`: run without a window, one fixed update per frame.
  #[cfg(not(target_arch = "wasm32"))]
  fn run_offscreen(mut self) -> EngineResult<()> {
    // A scripted run with a typo would capture the wrong thing or never end
    if self.offscreen_refused {
      log::error!("not running: fix the invalid RYO_* values above");
      std::process::exit(2);
    }
    log::info!(
      "{} at {}x{}, no window",
      self.config.settings.title,
      self.config.settings.resolution.0,
      self.config.settings.resolution.1
    );
    if !self.capture.exits_after_last() {
      log::info!("no RYO_CAPTURE_EXIT=1 with RYO_CAPTURE_FRAMES: running until the scene quits");
    }
    if let Some(pace) = self.offscreen_pace {
      log::info!(
        "paced: each step takes at least {:.2} ms of wall time",
        pace.as_secs_f64() * 1000.0
      );
    }
    if self.run_offscreen_frames()? {
      std::process::exit(1);
    }
    Ok(())
  }

  /// The offscreen loop: step until the scene quits or `RYO_CAPTURE_EXIT` is
  /// met, then flush captures. Returns whether a scheduled capture failed.
  ///
  /// Each step advances the game by the fixed timestep whatever the wall
  /// time; with a pace (`RYO_HEADLESS_HZ`) a step that finishes early sleeps
  /// out the rest of it, so work off the main thread (a map's landing, an
  /// asset's load) gets the wall time a windowed run would give it.
  #[cfg(not(target_arch = "wasm32"))]
  pub(crate) fn run_offscreen_frames(&mut self) -> EngineResult<bool> {
    let (device, queue) = match crate::core::testing::shared_device() {
      Ok(gpu) => gpu,
      Err(error) => {
        self.fail(error.into());
        return self.finish_run().map(|()| false);
      }
    };
    let mapping = ScreenMapping::new(self.config.presentation, self.game_size(), 1.0);
    self.init_gpu(
      WgpuRenderer::new_offscreen_mapped(
        device,
        queue,
        mapping,
        wgpu::TextureFormat::Rgba8UnormSrgb,
      ),
      1.0,
    );

    let dt = self.fixed_timestep();
    // No frame after a first scene that removed an engine resource
    while !self.has_failed() {
      let started = std::time::Instant::now();
      let outcome = self.frame(Some(dt));
      // The requests read the resources a failed frame found missing
      if !matches!(outcome, FrameOutcome::Failed) {
        self.apply_headless_requests();
      }
      let reports = self.capture.poll_writes();
      self.report_captures(reports);
      if self.ends_run(outcome) || self.capture.exit_requested() {
        break;
      }
      if let Some(rest) = self
        .offscreen_pace
        .and_then(|pace| pace.checked_sub(started.elapsed()))
      {
        std::thread::sleep(rest);
      }
    }

    // However the loop ended, write the settings, finish in-flight writes
    // and report frames that were never presented
    self.flush_settings();
    self.flush_saves();
    let reports = self.capture.finish();
    self.report_captures(reports);
    self.finish_run()?;
    Ok(self.capture.exit_with_failure())
  }

  /// Print startup banner to console with useful info.
  #[cfg(dev_tools)]
  fn print_startup_banner(
    config: &EngineConfig,
    debug: &DebugConfig,
    vsync: bool,
    debug_keys: bool,
  ) {
    let version = env!("CARGO_PKG_VERSION");

    println!();
    println!("  {} | Ryo2D v{}", config.settings.title, version);
    println!(
      "  {}x{} | {}",
      config.settings.resolution.0,
      config.settings.resolution.1,
      frame_rate_summary(vsync, config.settings.target_fps)
    );
    println!();
    if debug.dev_console {
      println!("  `      Developer console");
    }
    if debug_keys {
      println!("  F1-F4  Debug overlays");
      println!("  F5     Toggle borderless");
    }
    if debug.dev_window_keys {
      println!("  F9     Logger");
      #[cfg(feature = "profiler")]
      println!("  F10    Profiler");
      println!("  F12    Capture frame");
    }
    println!();
  }

  /// The fixed logic timestep.
  #[cfg(not(target_arch = "wasm32"))]
  pub(crate) fn fixed_timestep(&self) -> std::time::Duration {
    self.world.resource::<Time>().fixed.timestep_duration()
  }

  /// Writes the settings file now if what it keeps changed (the game quits
  /// or is hidden), with the bindings changed since the last frame. On the
  /// way out it runs before `flush_saves`, which then waits for it too
  pub(crate) fn flush_settings(&mut self) {
    if !self.world.contains_resource::<SettingsWriter>() {
      return;
    }
    let bindings = self.changed_bindings();
    self.with_settings_writer(|writer, settings, saves| {
      if let Some(map) = bindings {
        writer.set_bindings(map);
      }
      writer.flush_now(settings, saves);
    });
  }

  /// Runs `f` on the settings writer with the settings and the saves; does
  /// nothing in a build that keeps no settings
  pub(crate) fn with_settings_writer(
    &mut self,
    f: impl FnOnce(&mut SettingsWriter, &Settings, &SaveService),
  ) {
    self
      .world
      .try_resource_scope(|world, mut writer: Mut<SettingsWriter>| {
        if let (Some(settings), Some(saves)) = (
          world.get_resource::<Settings>(),
          world.get_resource::<SaveService>(),
        ) {
          f(&mut writer, settings, saves);
        }
      });
  }

  /// The player's bindings that differ from the defaults, when they changed
  /// since the last call
  pub(crate) fn changed_bindings(&mut self) -> Option<BTreeMap<String, Vec<String>>> {
    let mut input = self.world.get_resource_mut::<Input>()?;
    let actions = input.actions_mut();
    actions.take_dirty().then(|| actions.saved_map())
  }

  /// Finishes the queued save writes as the engine quits: warns after 3 s
  /// and gives up after 10 s. Called on every way out; once the writes are
  /// done it returns at once
  pub(crate) fn flush_saves(&self) {
    if let Some(saves) = self.world.get_resource::<SaveService>() {
      saves.flush(QUIT_FLUSH_WARN, QUIT_FLUSH_GIVE_UP);
    }
  }

  /// The browser's store arrived (the web's start-up, before the first
  /// scene): the saves keep their files in it, and the settings file is read
  /// from it and applied as `Engine::new` applies it. A store that did not
  /// open leaves saves unavailable, and the settings at their defaults for
  /// the session
  #[cfg(any(target_arch = "wasm32", test))]
  pub(crate) fn store_arrived(
    &mut self,
    store: Result<Arc<dyn crate::core::saves::storage::Storage>, crate::core::saves::SaveError>,
  ) {
    let read = {
      let Some(saves) = self.world.get_resource::<SaveService>() else {
        return;
      };
      if !crate::core::saves::browser::install(saves, store)
        || !self.world.contains_resource::<SettingsWriter>()
      {
        return;
      }
      // The web never kept a file of an older format, whose `env` is
      // compared with the project's
      read_settings_file(saves, &serde_json::Map::new())
    };
    let mut settings = self.world.resource_mut::<Settings>();
    let (writer, bindings) = apply_settings_file(read, &mut settings);
    let values = *settings.values();
    self.world.insert_resource(writer);
    if let Some(mut audio) = self.world.get_resource_mut::<AudioEngine>() {
      for (kind, volume) in VolumeKind::ALL.into_iter().zip(values.volumes) {
        audio.set_volume_setting(kind, volume);
      }
    }
    let mut input = self.world.resource_mut::<Input>();
    if let Some(saved) = &bindings {
      input.actions_mut().load_saved(saved);
    }
    input.set_player_deadzones(values.stick_deadzone, values.trigger_deadzone);
    // The renderer exists already: it is told after the frame
    self.pending_vsync = Some(values.vsync);
    // The page sizes the canvas, and fullscreen waits for the player's
    // gesture, so the window is not asked again for what the file holds
    self.applied_settings = AppliedSettings::new(values);
    if !self.headless {
      let flags = (
        values.show_fps,
        self.debug.show_frame_timing,
        self.debug.show_stats,
      );
      set_overlay(
        &mut self.world,
        &mut self.debug,
        &mut self.overlay_mode,
        &mut self.applied_settings,
        flags,
      );
    }
  }

  /// The store the saves are kept in, when it is memory (headless)
  #[cfg(not(target_arch = "wasm32"))]
  pub(crate) fn memory_saves(&self) -> Option<&MemorySaves> {
    self.memory_saves.as_ref()
  }

  /// The window (or offscreen target) is now `width x height` physical
  /// pixels. A zero side (minimised) skips frames until it comes back.
  pub(crate) fn resize_window(&mut self, width: u32, height: u32) {
    self.minimized = width == 0 || height == 0;
    if self.minimized {
      return;
    }
    self.last_window_size = (width, height);
    let scale_factor = self.world.resource::<WindowInfo>().scale_factor();
    let mapping = ScreenMapping::new(self.config.presentation, (width, height), scale_factor);
    self.apply_mapping(mapping);
  }

  /// The window's scale factor is now `scale_factor` (the GPU's set-up, or
  /// the OS moved the window): `WindowInfo`, `Input` and the screen mapping
  /// (with the UI space) follow
  pub(crate) fn set_scale_factor(&mut self, scale_factor: f64) {
    self
      .world
      .resource_mut::<WindowInfo>()
      .set_scale_factor(scale_factor);
    self
      .world
      .resource_mut::<Input>()
      .set_scale_factor(scale_factor);
    let (width, height) = self.last_window_size;
    self.resize_window(width, height);
  }

  /// Follow a new screen mapping: the UI space, the renderer's targets
  /// (the UI image among them), the lighting projection and the camera's
  /// viewport (position, zoom and shake are kept).
  fn apply_mapping(&mut self, mapping: ScreenMapping) {
    let Some(renderer) = &mut self.renderer else {
      return;
    };
    let space = UiSpace::of(
      &mapping,
      self.requested_ui_scale,
      self.config.settings.ui_resolution,
    );
    renderer.set_mapping(mapping, space.image);
    self.world.insert_resource(mapping);
    self.set_ui_space(space);
  }

  /// Recompute the UI space for the current mapping (after a UI-scale
  /// change; the UI image keeps its size)
  pub(super) fn refresh_ui_space(&mut self) {
    if let Some(renderer) = &self.renderer {
      let mapping = renderer.mapping();
      let space = UiSpace::of(
        &mapping,
        self.requested_ui_scale,
        self.config.settings.ui_resolution,
      );
      self.set_ui_space(space);
    }
  }

  /// The UI is now in `space`, and `WindowInfo` holds its scale
  fn set_ui_space(&mut self, space: UiSpace) {
    self.ui_space = space;
    self
      .world
      .resource_mut::<WindowInfo>()
      .set_ui_scale(space.px_scale);
  }

  /// How the world reaches the window.
  #[cfg(not(target_arch = "wasm32"))]
  pub(crate) fn presentation(&self) -> Presentation {
    self.config.presentation
  }

  /// The pointer moved to `(x, y)` physical window pixels: queue it in screen
  /// space (over the bars too, outside `0..screen_size`).
  pub(crate) fn cursor_moved(&mut self, x: f64, y: f64) {
    let position = match &self.renderer {
      Some(renderer) => renderer
        .mapping()
        .window_to_screen(glam::Vec2::new(x as f32, y as f32)),
      None => glam::Vec2::new(x as f32, y as f32),
    };
    self
      .world
      .resource_mut::<Input>()
      .queue(crate::core::input::InputEvent::MouseMove {
        x: f64::from(position.x),
        y: f64::from(position.y),
      });
  }

  #[cfg(not(target_arch = "wasm32"))]
  pub(crate) fn game_size(&self) -> (u32, u32) {
    self.config.settings.resolution
  }

  #[cfg(not(target_arch = "wasm32"))]
  pub(crate) fn world(&self) -> &World {
    &self.world
  }

  #[cfg(not(target_arch = "wasm32"))]
  pub(crate) fn world_mut(&mut self) -> &mut World {
    &mut self.world
  }

  #[cfg(not(target_arch = "wasm32"))]
  pub(crate) fn input_mut(&mut self) -> crate::core::ecs::Mut<'_, Input> {
    self.world.resource_mut::<Input>()
  }

  /// The UI's memory: its records, focus and widget state
  #[cfg(not(target_arch = "wasm32"))]
  pub(crate) fn ui_memory(&self) -> &UiMemory {
    &self.ui_memory
  }

  #[cfg(not(target_arch = "wasm32"))]
  pub(crate) fn ui_memory_mut(&mut self) -> &mut UiMemory {
    &mut self.ui_memory
  }

  /// What the UI's render step did in the last frame
  #[cfg(not(target_arch = "wasm32"))]
  pub(crate) fn ui_render_stats(&self) -> crate::core::render::UiRenderStats {
    self.ui_retain.stats
  }

  /// The draws the last frame's `ui` pass was given
  #[cfg(not(target_arch = "wasm32"))]
  pub(crate) fn ui_draw_count(&self) -> u32 {
    self.ui_draw_count
  }

  /// Take the debug keys and follow the FPS setting as a windowed engine
  /// does, every tool key on (`HeadlessEngine::windowed_debug_keys`)
  #[cfg(not(target_arch = "wasm32"))]
  pub(crate) fn windowed_debug_keys(&mut self) {
    self.headless = false;
    self.debug_keys_enabled = !self.debug.disable_debug_keys;
    self.debug.dev_window_keys = true;
    self.debug.dev_console = true;
  }

  /// Whether F5 asked for borderless fullscreen (applied with a window)
  #[cfg(not(target_arch = "wasm32"))]
  pub(crate) fn borderless_toggle_pending(&self) -> bool {
    self.pending_toggle_borderless
  }

  /// The debug switches: for a test to turn an overlay on, and for the
  /// contact sheet to keep them off
  #[cfg(not(target_arch = "wasm32"))]
  pub(crate) fn debug_config_mut(&mut self) -> &mut DebugConfig {
    &mut self.debug
  }

  /// How many pipelines game shaders have: the batch's for sprite shaders
  /// and both effect stages' for custom effects
  #[cfg(not(target_arch = "wasm32"))]
  pub(crate) fn shader_pipeline_count(&self) -> usize {
    let sprites = self
      .batch
      .as_ref()
      .map_or(0, |batch| batch.custom_pipeline_count());
    let effects = self
      .renderer
      .as_ref()
      .map_or(0, |renderer| renderer.custom_effect_pipeline_count());
    sprites + effects
  }

  /// Whether game shader `id` waits to be drawn at its current version, by
  /// the sprite renderer or an effect stage: its new version is not yet
  /// drawn with a pipeline the GPU accepted
  #[cfg(not(target_arch = "wasm32"))]
  pub(crate) fn shader_reload_pending(
    &self,
    id: crate::core::asset::AssetId<crate::core::ecs::Shader>,
  ) -> bool {
    let shaders = crate::core::ecs::shaders_of(&self.world);
    let sprites = self
      .sprite_gpu
      .as_ref()
      .is_some_and(|gpu| gpu.custom_shader_pending(id, shaders));
    let effects = self
      .renderer
      .as_ref()
      .is_some_and(|renderer| renderer.custom_effect_pending(id, shaders));
    sprites || effects
  }

  /// The gates of the threads game shaders compile on: the batch's and
  /// both effect stages' (tests)
  #[cfg(test)]
  pub(crate) fn shader_compile_gates(
    &self,
  ) -> Vec<std::sync::Arc<crate::core::shaders::compile::CompileGate>> {
    let mut gates = Vec::new();
    if let Some(batch) = self.batch.as_ref() {
      gates.push(batch.compile_gate());
    }
    if let Some(renderer) = self.renderer.as_ref() {
      gates.extend(renderer.compile_gates());
    }
    gates
  }

  /// Compiles sent to the shader threads so far, and how many are out
  /// (tests)
  #[cfg(test)]
  pub(crate) fn shader_compiles(&self) -> (usize, usize) {
    let (sprites, out) = self
      .batch
      .as_ref()
      .map_or((0, false), |batch| batch.compiles());
    let (effects, effects_out) = self
      .renderer
      .as_ref()
      .map_or((0, 0), |renderer| renderer.effect_compiles());
    (sprites + effects, usize::from(out) + effects_out)
  }

  /// The last frame's render step on the CPU (building, uploading and
  /// encoding; not the UI pass)
  #[cfg(not(target_arch = "wasm32"))]
  pub(crate) fn render_time(&self) -> std::time::Duration {
    self.frame_timings.render + self.frame_timings.present
  }

  /// The last frame's console tick on the CPU, the developer tools' own
  /// per-frame time
  #[cfg(all(dev_tools, not(target_arch = "wasm32")))]
  pub(crate) fn tools_time(&self) -> std::time::Duration {
    self.tools_time
  }

  /// The last frame's UI pass: recording the scenes' UI, the node walk,
  /// layout and resolve, the overlays and the console (not the render side)
  #[cfg(not(target_arch = "wasm32"))]
  pub(crate) fn ui_pass_time(&self) -> std::time::Duration {
    self.ui_pass_time
  }

  /// The last frame's entity drawer on the CPU: the entities' sprites and
  /// skeletons turned into draw items (`benches/skeleton.rs`)
  #[cfg(not(target_arch = "wasm32"))]
  pub(crate) fn entity_draw_time(&self) -> std::time::Duration {
    self.entity_draw_time
  }

  /// The last frame's `Batch2D::prepare` on the CPU: the frame's textures
  /// made resident, its items placed and laid into draws for each camera,
  /// and the instances, triangles and meshes uploaded
  /// (`benches/skeleton.rs`)
  #[cfg(not(target_arch = "wasm32"))]
  pub(crate) fn batch_prepare_time(&self) -> std::time::Duration {
    self.batch_prepare_time
  }

  /// What the particle systems took when they last ran, on the CPU: the
  /// fixed step and the unscaled pass together, and the drawer (the
  /// `cpu:particles` and `cpu:render:particles` scopes)
  #[cfg(not(target_arch = "wasm32"))]
  pub(crate) fn particle_times(&self) -> (std::time::Duration, std::time::Duration) {
    self
      .world
      .get_resource::<ParticleStore>()
      .map_or(Default::default(), |store| {
        (store.times.step + store.times.unscaled, store.times.draw)
      })
  }

  /// One run of the particle systems outside a frame (the fixed step, the
  /// unscaled pass and the drawer), on `step` and `unscaled` as their kept
  /// states, as an idle frame runs them (`benches/particles.rs`)
  #[cfg(not(target_arch = "wasm32"))]
  pub(crate) fn run_particle_systems(&mut self, step: &mut StepState, unscaled: &mut StepState) {
    run_particle_step(&mut self.world, step);
    run_unscaled_step(&mut self.world, unscaled);
    if let Some(gpu) = self.sprite_gpu.as_mut() {
      self.particle_drawer.collect(
        &mut self.world,
        &mut self.draw_list,
        gpu,
        0.0,
        &self.camera_draws,
      );
    }
  }

  /// The UI commands the last frame recorded
  #[cfg(not(target_arch = "wasm32"))]
  pub(crate) fn ui_commands(&self) -> &UiCommands {
    &self.ui_commands
  }

  /// What the last frame's UI pass did besides drawing
  #[cfg(not(target_arch = "wasm32"))]
  pub(crate) fn ui_pass_log(&self) -> &frame::UiPassLog {
    &self.ui_pass_log
  }

  /// The top scene's scope id (`None` with no scene)
  #[cfg(not(target_arch = "wasm32"))]
  pub(crate) fn top_scope(&self) -> Option<u64> {
    self
      .world
      .get_non_send::<SceneHost>()
      .and_then(|host| host.scenes.top_scope())
  }

  #[cfg(not(target_arch = "wasm32"))]
  pub(crate) fn read_frame(&self) -> crate::core::capture::CaptureResult<image::RgbaImage> {
    match &self.renderer {
      Some(renderer) => renderer.read_scene(),
      None => Err(crate::core::capture::CaptureError::readback(
        "renderer not initialized",
      )),
    }
  }

  /// The presented window, bars included (offscreen renderers only).
  #[cfg(not(target_arch = "wasm32"))]
  pub(crate) fn read_window(&self) -> crate::core::capture::CaptureResult<image::RgbaImage> {
    match &self.renderer {
      Some(renderer) => renderer.read_frame(),
      None => Err(crate::core::capture::CaptureError::readback(
        "renderer not initialized",
      )),
    }
  }

  /// Finish GPU-dependent setup once a renderer exists (window or offscreen).
  ///
  /// Creates the sprite, UI and lighting renderers and the batch, inserts the
  /// `Gpu` resource and the profiler, then enters the initial scene. An
  /// engine resource that scene removed is kept with `fail`: the caller
  /// ends the run (`has_failed`).
  pub(crate) fn init_gpu(&mut self, renderer: WgpuRenderer, scale_factor: f64) {
    let format = renderer.game_texture_format();
    // Sprites sample as their filter says, by default nearest for pixel art
    // and smooth at the window's resolution (the batch resolves it)
    let sprite_gpu = SpriteGpuRenderer::new(renderer.device(), renderer.queue());
    let batch = Batch2D::new(renderer.device(), format, self.config.presentation);
    let ui_renderer = UiRenderer::new(renderer.device(), batch.camera_layout());
    // Each camera is lit in light targets of its own size
    let lighting = LightingRenderer::new(renderer.device(), format);
    let mapping = renderer.mapping();

    self.world.insert_resource(Gpu {
      device: renderer.device_arc(),
      queue: renderer.queue_arc(),
    });
    // Tilesets pad into images the device's textures hold
    if let Some(cache) = self
      .world
      .get_resource::<crate::core::tilemap::padded::PaddedCache>()
    {
      let side = renderer.device().limits().max_texture_dimension_2d;
      cache.lock().set_texture_limit(side);
    }

    self.renderer = Some(renderer);
    self.sprite_gpu = Some(sprite_gpu);
    self.batch = Some(batch);
    self.ui_renderer = Some(ui_renderer);
    self.lighting = Some(lighting);
    // The mapping is built from the config's presentation and the given
    // scale factor at the renderer's size, whatever the renderer was built
    // with
    self.last_window_size = mapping.physical_size();
    self.set_scale_factor(scale_factor);

    // Enables puffin scope collection so F10 can open the profiler later
    // (a no-op without the `profiler` feature)
    crate::core::profiler::init(self.debug.enable_profiler);

    frame::with_host(&mut self.world, |world, host| {
      host.scenes.enter_initial(world);
      host.scenes.sync_pauses(world);
    });
    // The first scene's `on_enter` is game code: a window's loop reads the
    // engine's resources before the first frame checks them
    if !self.engine_resources_present() {
      return;
    }

    log::info!("Engine initialized successfully!");
    log::info!(
      "Game loop using fixed timestep: {}Hz updates",
      self.config.settings.fixed_hz
    );
  }

  /// Advance the capture schedule after a frame reached the screen.
  fn on_frame_presented(&mut self) {
    let result = self
      .renderer
      .as_mut()
      .and_then(WgpuRenderer::take_capture_result);
    let reports = self.capture.on_presented(result);
    self.report_captures(reports);
  }

  /// Log capture outcomes to the log and the console.
  fn report_captures(&mut self, reports: Vec<CaptureReport>) {
    for report in reports {
      match report {
        CaptureReport::Written { frame, path } => {
          let message = format!("frame {frame} → {}", path.display());
          log::info!("captured {message}");
          #[cfg(dev_tools)]
          if let Some(mut console) = self
            .world
            .get_resource_mut::<crate::core::console::Console>()
          {
            console.print_system(format!("Captured {message}"));
          }
        }
        CaptureReport::Failed { frame, error } => {
          let message = format!("FAILED frame {frame}: {error}");
          log::warn!("capture {message}");
          #[cfg(dev_tools)]
          if let Some(mut console) = self
            .world
            .get_resource_mut::<crate::core::console::Console>()
          {
            console.print_error(format!("Capture {message}"));
          }
        }
      }
    }
  }

  /// The stats of the last frame (tests, and the headless engine's reads)
  #[cfg(not(target_arch = "wasm32"))]
  pub(crate) fn debug_stats(&self) -> &DebugStats {
    &self.debug_stats
  }

  /// The log scope its frames log in (the headless engine's log feed)
  #[cfg(all(dev_tools, not(target_arch = "wasm32")))]
  pub(crate) fn log_scope(&self) -> u64 {
    self.log_scope
  }

  /// The UI renderer, between frames (tests)
  #[cfg(test)]
  pub(crate) fn ui_renderer(&self) -> Option<&UiRenderer> {
    self.ui_renderer.as_ref()
  }

  /// The last frame's draw list, in draw order
  #[cfg(test)]
  pub(crate) fn draw_list(&self) -> &DrawList {
    &self.draw_list
  }

  /// The lighting renderer, once the renderers exist (tests)
  #[cfg(test)]
  pub(crate) fn lighting(&self) -> Option<&LightingRenderer> {
    self.lighting.as_ref()
  }

  /// Per-camera GPU state: the uniform buffers, the camera images and the
  /// cameras' light targets.
  #[cfg(test)]
  pub(crate) fn camera_gpu_entries(&self) -> usize {
    let images = self
      .renderer
      .as_ref()
      .map_or(0, WgpuRenderer::camera_image_count);
    let lights = self
      .lighting
      .as_ref()
      .map_or(0, LightingRenderer::camera_count);
    self.camera_uniforms.len() + images + lights
  }
}

impl Drop for Engine {
  fn drop(&mut self) {
    // A setting changed or a save queued just before the engine goes still lands
    self.flush_settings();
    self.flush_saves();
  }
}

#[cfg(test)]
mod saves_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod ui_image_tests;
#[cfg(test)]
mod ui_theme_tests;
