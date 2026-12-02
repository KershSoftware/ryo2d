//! The engine builder, and the resolution of a build: the project's
//! settings, the builder's calls, the launch's overrides and the player's
//! settings file, layered into an `EngineConfig` and the rest of what
//! `Engine::new` needs.

use super::{Engine, EngineConfig, WorldSetup, headless_pace_from_env, scripted_run_from_env};

use std::collections::BTreeMap;
use std::sync::Arc;

use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::core::asset::{AssetLoader, AssetServer, AssetSource};
use crate::core::config::{DisplayMode, ProjectFile, UserPreference};
use crate::core::console::{CommandSpec, ConsoleCommand};
use crate::core::diagnostics::DebugConfig;
use crate::core::ecs::{IntoScheduleConfigs, Message, Resource, ScheduleSystem, World};
use crate::core::error::ErrorReport;
#[cfg(all(test, not(target_arch = "wasm32")))]
use crate::core::graphics::Presentation;
use crate::core::messages::register_message;
use crate::core::render::UiResolution;
use crate::core::saves::versions::VersionRegistry;
use crate::core::saves::{MemorySaves, SaveService, SaveVersions};
use crate::core::scene::Scene;
use crate::core::schedule::{EngineSchedules, Phase};
use crate::core::settings::file::{FORMAT as SETTINGS_FORMAT, SettingsFile};
use crate::core::settings::persist::SettingsWriter;
use crate::core::settings::sections::SectionRegistry;
use crate::core::settings::{EngineValues, Settings};

/// Builder pattern for Engine configuration
pub struct EngineBuilder {
  /// Settings set by builder calls, layered over project values in `resolve`
  pub(super) overrides: crate::core::config::resolve::BuilderOverrides,
  initial_scene: Option<Box<dyn Scene>>,
  /// The console calls made on the builder, in order
  #[cfg(dev_tools)]
  console_setup: Vec<ConsoleSetup>,
  /// Filters passed to `with_user_preferences`, combined when the engine is built
  pub(super) user_preferences: Vec<crate::core::config::UserPreferenceFilter>,
  /// Resources, message types and asset loaders the game registers,
  /// applied after the engine's own
  pending_resources: Vec<WorldSetup>,
  /// The game's engine-wide systems
  schedules: EngineSchedules,
  /// Where assets load from (`None`: the project's asset folder)
  asset_source: Option<Box<dyn AssetSource>>,
  /// Whether changed asset files reload (`None`: in windowed debug builds)
  hot_reload: Option<bool>,
  /// The saved types' versions, registered as `save_versions` is called
  save_versions: VersionRegistry,
  /// Where the saves are kept instead of the save folder
  memory_saves: Option<MemorySaves>,
  /// The game's Ryo.toml compiled in, for where none is found on disk
  project_file: ProjectFile,
  /// The game's settings sections, registered as `game_settings` is called
  sections: SectionRegistry,
  /// Why the project discovery found could not be used, kept for `run`
  project_error: Option<crate::core::config::ProjectError>,
  /// Whether the build takes the project's settings (its folders and
  /// assets are used either way)
  project_settings: bool,
  /// What a test has discovery find, in place of `Workspace::discover`
  #[cfg(test)]
  discovered: Option<Result<crate::core::config::Workspace, crate::core::config::ProjectError>>,
}

impl EngineBuilder {
  /// A builder with the engine's defaults. It installs the engine's log
  /// first, so what the build logs (Ryo.toml, the save folder, the settings
  /// file) reaches every output, even before the game logs anything.
  pub fn new() -> Self {
    crate::core::logging::ensure();
    EngineBuilder {
      overrides: Default::default(),
      initial_scene: None,
      #[cfg(dev_tools)]
      console_setup: Vec::new(),
      user_preferences: Vec::new(),
      pending_resources: Vec::new(),
      schedules: EngineSchedules::new(),
      asset_source: None,
      hot_reload: None,
      save_versions: VersionRegistry::default(),
      memory_saves: None,
      project_file: ProjectFile::none(),
      sections: SectionRegistry::default(),
      project_error: None,
      project_settings: true,
      #[cfg(test)]
      discovered: None,
    }
  }

  pub fn title(mut self, title: impl Into<String>) -> Self {
    self.overrides.title = Some(title.into());
    self
  }

  /// Set the game's resolution: screen space is `width`x`height`, drawn at
  /// the window's resolution and scaled by any factor to fit it, centred
  /// with bars where the aspect ratios differ ([`Presentation::Fit`](crate::core::graphics::Presentation::Fit); with
  /// `pixel_art = true` in Ryo.toml, the pixel-art target). Without one the
  /// game is resolution independent. Overrides Ryo.toml.
  pub fn resolution(mut self, width: u32, height: u32) -> Self {
    self.overrides.resolution = Some((width, height));
    self
  }

  /// Cap the frame rate when vsync is off.
  ///
  /// Overrides Ryo.toml (`[system] target_fps`, default 60). 0 is treated as
  /// 1, with a warning.
  pub fn target_fps(mut self, fps: u32) -> Self {
    self.overrides.target_fps = Some(fps);
    self
  }

  /// Set the target FPS when the window is unfocused. 0 = use target_fps.
  ///
  /// Overrides Ryo.toml.
  pub fn background_fps(mut self, fps: u32) -> Self {
    self.overrides.background_fps = Some(fps);
    self
  }

  /// Set whether to keep drawing when the window is unfocused (the game keeps
  /// running either way).
  ///
  /// Overrides Ryo.toml.
  pub fn background_rendering(mut self, enabled: bool) -> Self {
    self.overrides.background_rendering = Some(enabled);
    self
  }

  /// Set whether VSync is enabled.
  ///
  /// - `true` - VSync on (Fifo: frames wait for the display, no tearing)
  /// - `false` - VSync off (Mailbox or Immediate, capped at `target_fps`)
  ///
  /// Default: `true`. Overrides Ryo.toml; a saved `vsync` in system.json overrides this when the
  /// [`with_user_preferences`](Self::with_user_preferences) filter includes `UserPreference::Vsync`.
  pub fn vsync(mut self, enabled: bool) -> Self {
    self.overrides.vsync = Some(enabled);
    self
  }

  /// The game's default shadow quality (default: `ShadowQuality::High`).
  ///
  /// Overrides Ryo.toml; a saved `shadow_quality` in system.json overrides this when the
  /// [`with_user_preferences`](Self::with_user_preferences) filter includes
  /// `UserPreference::ShadowQuality`.
  pub fn shadow_quality(mut self, quality: crate::core::lighting::ShadowQuality) -> Self {
    self.overrides.shadow_quality = Some(quality);
    self
  }

  /// Fixed updates per second (default 60): `Scene::update`, physics and
  /// every `FixedUpdate` system run at this rate. Clamped to at least 1.
  ///
  /// Overrides Ryo.toml (`[system] fixed_hz`).
  pub fn fixed_hz(mut self, hz: u32) -> Self {
    self.overrides.fixed_hz = Some(hz.max(1));
    self
  }

  /// Draw pixel art: the world renders into a `width`x`height` target that
  /// is scaled by a whole number to fit the window, centred with bars.
  /// Sets the resolution too. Overrides Ryo.toml.
  pub fn pixel_art(mut self, width: u32, height: u32) -> Self {
    self.overrides.pixel_art = Some(true);
    self.overrides.resolution = Some((width, height));
    self
  }

  /// Draw smoothly, not as pixel art, whatever Ryo.toml says (the contact
  /// sheet, whose engine starts in whatever project the command runs in)
  #[cfg(not(target_arch = "wasm32"))]
  pub(crate) fn pixel_art_off(mut self) -> Self {
    self.overrides.pixel_art = Some(false);
    self
  }

  /// The window's initial logical size (by default the resolution, shrunk to
  /// fit 1280x720 when larger, or for pixel art the largest whole multiple
  /// that fits 1280x720). A saved
  /// resolution preference overrides it when the `with_user_preferences`
  /// filter includes it.
  pub fn window_size(mut self, width: u32, height: u32) -> Self {
    self.overrides.window_size = Some((width, height));
    self
  }

  /// Whether the player can resize the window (default `true`).
  ///
  /// Overrides Ryo.toml (`[system] resizable`).
  pub fn resizable(mut self, resizable: bool) -> Self {
    self.overrides.resizable = Some(resizable);
    self
  }

  /// Set the display mode (windowed, fullscreen, or borderless).
  ///
  /// Overrides Ryo.toml. A saved preference overrides this when the
  /// `with_user_preferences` filter includes it.
  pub fn display_mode(mut self, mode: DisplayMode) -> Self {
    self.overrides.display_mode = Some(mode);
    self
  }

  /// Render pixels per UI unit. `2.0` draws the UI, rects and text alike,
  /// twice as big as one render pixel per unit would; mouse positions are
  /// converted to match.
  ///
  /// Overrides Ryo.toml (`[system] ui_scale`). Not called, the scale is the
  /// file's, and automatic when it sets none: UI units equal to screen
  /// units at any display scale. A value that is not a positive finite
  /// number is warned about and treated as automatic, still over the file.
  pub fn ui_scale(mut self, scale: f32) -> Self {
    self.overrides.ui_scale = Some(scale);
    self
  }

  /// The most particles alive at once, over every emitter (default
  /// [`DEFAULT_PARTICLE_BUDGET`](crate::core::particles::DEFAULT_PARTICLE_BUDGET),
  /// 20,000). A safety cap, not a quality setting: a spawn past it is
  /// dropped, with one warning per effect, and live particles are never cut
  /// short. Overrides Ryo.toml (`[system] particle_budget`).
  pub fn particle_budget(mut self, max: u32) -> Self {
    self.overrides.particle_budget = Some(max);
    self
  }

  /// Whether UI node trees replay their unchanged subtrees instead of
  /// building them every frame (default true). Off, they draw and behave
  /// the same, slower: for ruling caching out when chasing a UI bug.
  ///
  /// Overrides Ryo.toml (`[debug] ui_cache`, which a build without the
  /// developer tools ignores; this call it does not).
  pub fn ui_cache(mut self, on: bool) -> Self {
    self.overrides.ui_cache = Some(on);
    self
  }

  /// Whether UI node trees keep the layout and resolved output of unchanged
  /// subtrees between frames, copying them instead of replaying them
  /// (default true; only while `ui_cache` is on). Off, unchanged subtrees
  /// are replayed and resolved every frame: the same output, slower. For
  /// ruling fragments out when chasing a UI bug.
  ///
  /// Overrides Ryo.toml (`[debug] ui_fragments`, which a build without the
  /// developer tools ignores; this call it does not).
  pub fn ui_fragments(mut self, on: bool) -> Self {
    self.overrides.ui_fragments = Some(on);
    self
  }

  /// Whether the renderer keeps the UI image while the UI is unchanged and
  /// reuses the glyphs of unchanged texts (default true). Off, the whole UI
  /// is built and drawn every frame: the same pixels, slower. For ruling
  /// retention out when chasing a rendering bug.
  ///
  /// Overrides Ryo.toml (`[debug] ui_retain`, which a build without the
  /// developer tools ignores; this call it does not).
  pub fn ui_retain(mut self, on: bool) -> Self {
    self.overrides.ui_retain = Some(on);
    self
  }

  /// What resolution the UI image has: `UiResolution::Render` (the default)
  /// draws the UI at the render size, so in pixel-art mode it is pixel art
  /// too; `UiResolution::Window` draws it at the window's resolution.
  ///
  /// Overrides Ryo.toml (`[system] ui_resolution`, `"render"` or `"window"`).
  pub fn ui_resolution(mut self, resolution: UiResolution) -> Self {
    self.overrides.ui_resolution = Some(resolution);
    self
  }

  /// Set a custom window icon from a PNG file (default: the Ryo2D logo).
  pub fn icon(mut self, path: impl Into<std::path::PathBuf>) -> Self {
    self.overrides.icon = Some(path.into());
    self
  }

  /// Show collider outlines. Overrides Ryo.toml.
  pub fn show_colliders(mut self, enabled: bool) -> Self {
    self.overrides.show_colliders = Some(enabled);
    self
  }

  /// Show the FPS counter. Overrides `Ryo.toml`; a saved user preference
  /// (see [`with_user_preferences`](Self::with_user_preferences)) overrides this.
  pub fn show_fps(mut self, enabled: bool) -> Self {
    self.overrides.show_fps = Some(enabled);
    self
  }

  /// Show velocity vectors. Overrides Ryo.toml.
  pub fn show_velocities(mut self, enabled: bool) -> Self {
    self.overrides.show_velocities = Some(enabled);
    self
  }

  /// Show entity origins. Overrides Ryo.toml.
  pub fn show_origins(mut self, enabled: bool) -> Self {
    self.overrides.show_origins = Some(enabled);
    self
  }

  /// Chooses which of the player's settings (`Settings`, `ctx.settings()`)
  /// the settings file, `system.json`, keeps; the others last for the
  /// session.
  ///
  /// Startup settings resolve in one order, each layer overriding only what it
  /// sets: engine defaults → `Ryo.toml` (dev) or the values `ryo2d build`
  /// embedded from it (release) → `EngineBuilder` calls. Those are the game's
  /// defaults, and the player's file applies over the settings in the filter
  /// (only the keys it holds). The file keeps only what the player changed,
  /// so a default changed later reaches every setting the player never
  /// touched. It is written a second after the last change to what it keeps,
  /// and at once when the game quits or is hidden. Without a filter or a game
  /// settings section ([`game_settings`](Self::game_settings)), `system.json`
  /// is never read or written. A headless build keeps it in its memory store,
  /// never on disk. Repeated calls combine their filters.
  pub fn with_user_preferences(
    mut self,
    filter: impl Into<crate::core::config::UserPreferenceFilter>,
  ) -> Self {
    // Read when the engine is built, so headless builds can skip it entirely
    self.user_preferences.push(filter.into());
    self
  }

  /// Start with `theme` as the UI theme (`ctx.ui_theme()` changes it later;
  /// `ctx.follow_ui_theme(handle)` follows a `.theme.ron` file through its
  /// reloads).
  pub fn ui_theme(self, theme: crate::core::ui::Theme) -> Self {
    self.insert_resource(crate::core::ui::UiTheme::new(theme))
  }

  /// Insert a resource every scene and system can reach
  /// (`ctx.world.get_resource::<T>()`, `Res<T>`). It persists across scene
  /// changes.
  pub fn insert_resource(mut self, value: impl Resource) -> Self {
    self
      .pending_resources
      .push(Box::new(move |world: &mut World| {
        world.insert_resource(value);
      }));
    self
  }

  /// Add systems to an engine phase for the whole run (scenes add their own
  /// with `SceneContext::add_systems`).
  ///
  /// In `FixedUpdate` and `Update`, a call whose systems are not ordered
  /// against anything outside it runs in the phase's `Game` set
  /// (`FixedSet::Game`: after the scene's `update`, before physics), after
  /// the systems scenes add with `SceneContext::add_systems`. A call that
  /// names a set or another call's system with `.in_set(..)`, `.before(..)`
  /// or `.after(..)` keeps exactly that order: one that must run before the
  /// scenes' systems names `.before(FixedSet::Game)` or
  /// `.before(UpdateSet::Game)`. A call that places itself gets no ordering
  /// of its own against the scenes' systems (one placed after a default
  /// group's system runs after them through it).
  pub fn add_systems<M>(
    mut self,
    phase: Phase,
    systems: impl IntoScheduleConfigs<ScheduleSystem, M>,
  ) -> Self {
    self.schedules.add_game_systems(phase, systems);
    self
  }

  /// Register a game message type up front (scenes also register one on
  /// their first `write_message`).
  pub fn add_message<T: Message>(mut self) -> Self {
    self
      .pending_resources
      .push(Box::new(|world: &mut World| register_message::<T>(world)));
    self
  }

  /// Adds a loader for the game's own asset type (and registers the type),
  /// before any scene starts. For an extension an engine loader of the same
  /// asset type also takes, the game's loader wins
  pub fn asset_loader<L: AssetLoader>(mut self, loader: L) -> Self {
    self
      .pending_resources
      .push(Box::new(move |world: &mut World| {
        // The engine's world always has its registry by now
        if let Some(registry) = world.get_resource::<AssetServer>().cloned() {
          registry.register_asset::<L::Asset>(world);
          registry.register_loader(loader);
        }
      }));
    self
  }

  /// Reads the class and enum types of Tiled maps from the Tiled project
  /// at `path`, an asset path (for example `"tiled/game.tiled-project"`).
  /// Without it the project is the one named by `[tilemap] tiled_project` in
  /// Ryo.toml, or `project.tiled-project` at the asset root if there is one.
  /// A project lets a map's objects, layers and tiles take their class's
  /// default for every member the file leaves out
  pub fn tiled_project(mut self, path: &str) -> Self {
    self.overrides.tiled_project = Some(path.to_string());
    self
  }

  /// Loads assets from `source` instead of the project's asset folder
  /// (`Workspace::assets_dir`); a test gives a `MemorySource`
  pub fn asset_source(mut self, source: impl AssetSource) -> Self {
    self.asset_source = Some(Box::new(source));
    self
  }

  /// Whether changed asset files reload while the game runs. When on, the
  /// engine watches the asset folder: an asset whose file is saved reloads
  /// under the same handle about 100 ms after the last write, and one whose
  /// new file does not load keeps its last good value.
  ///
  /// The default is on in windowed debug builds, and off in release and
  /// headless ones. `true` turns it on in any build, release and headless
  /// included, as tests of reloading do; `false` turns it off. The web build
  /// has no folder to watch
  pub fn hot_reload(mut self, on: bool) -> Self {
    self.hot_reload = Some(on);
    self
  }

  /// Registers the versions of a saved type `T`: its current version and a
  /// typed step from each older version, so `ctx.saves().load::<T>(..)`
  /// upgrades an older save through the steps. A type never registered is
  /// version 1. Registering `T` again replaces its versions
  ///
  /// ```
  /// use ryo2d::prelude::*;
  /// use serde::{Deserialize, Serialize};
  ///
  /// #[derive(Serialize, Deserialize)]
  /// struct HeroV1 { hp: u32 }
  /// #[derive(Serialize, Deserialize)]
  /// struct Hero { hp: u32, mp: u32 }
  ///
  /// let builder = EngineBuilder::new().save_versions(
  ///   SaveVersions::<Hero>::new(2).step(1, |old: HeroV1| Hero { hp: old.hp, mp: 0 }),
  /// );
  /// ```
  ///
  /// # Panics
  ///
  /// Here, at the call, when the versions have a gap: a step is missing, out
  /// of range or given twice, or the current version is 0
  pub fn save_versions<T: 'static>(mut self, versions: SaveVersions<T>) -> Self {
    self.save_versions.register(versions);
    self
  }

  /// Registers `T` as the game's own settings section `key`: scenes read it
  /// with `ctx.settings().game::<T>()` and change it with
  /// `ctx.settings().game_mut::<T>()`. It starts at `T::default()`, and the
  /// settings file keeps the fields that differ from it. Registering a key
  /// or a type again replaces it
  ///
  /// ```
  /// use ryo2d::prelude::*;
  /// use serde::{Deserialize, Serialize};
  ///
  /// #[derive(Default, Serialize, Deserialize)]
  /// struct Video { subtitles: bool }
  ///
  /// let builder = EngineBuilder::new().game_settings::<Video>("video");
  /// ```
  pub fn game_settings<T>(mut self, key: &str) -> Self
  where
    T: Default + Serialize + DeserializeOwned + Send + Sync + 'static,
  {
    self.sections.register::<T>(key, None);
    self
  }

  /// [`game_settings`](Self::game_settings) for a section whose type changed
  /// over the game's versions: an older section in the settings file upgrades
  /// through the typed steps of `versions`, as a save does
  /// ([`save_versions`](Self::save_versions)). Fields left at their default
  /// were never written, so an older section type should carry
  /// `#[serde(default)]`
  ///
  /// # Panics
  ///
  /// Here, at the call, when the versions have a gap
  pub fn game_settings_versioned<T>(mut self, key: &str, versions: SaveVersions<T>) -> Self
  where
    T: Default + Serialize + DeserializeOwned + Send + Sync + 'static,
  {
    self.sections.register(key, Some(versions));
    self
  }

  /// Keeps the saves and the settings file (`system.json`) in `store`, in
  /// memory, never on disk. A headless engine keeps them in memory anyway, in
  /// a store of its own without this; a test gives one to plant saves or
  /// settings before the engine starts, or to read what the game wrote
  /// (`HeadlessEngine::saves` gives the store either way)
  pub fn memory_saves(mut self, store: MemorySaves) -> Self {
    self.memory_saves = Some(store);
    self
  }

  /// Gives the game's Ryo.toml, compiled in with `ryo2d::project!()`, for
  /// builds with no Ryo.toml to read: the web, or a native run with none in
  /// the working directory or above. The values resolve as a `ryo2d build` of
  /// the same file does. A build's own values and a Ryo.toml on disk come
  /// first.
  pub fn project(mut self, file: ProjectFile) -> Self {
    self.project_file = file;
    self
  }

  /// Set the initial scene that will run when the engine starts.
  pub fn start_scene(mut self, scene: impl Scene + 'static) -> Self {
    self.initial_scene = Some(Box::new(scene));
    self
  }

  /// Register a console command for the whole run; its handler is called
  /// with the world and the command. A command named like a built-in
  /// replaces it, and a later call of the same name replaces an earlier one.
  /// A scene's commands (`ctx.console().command`) answer over these. A name
  /// that is empty or has a space is refused with a warning. Does nothing
  /// in a build without the developer tools.
  ///
  /// ```
  /// use ryo2d::prelude::*;
  ///
  /// #[derive(Resource, Default)]
  /// struct Gold(u32);
  ///
  /// let builder = EngineBuilder::new()
  ///   .insert_resource(Gold::default())
  ///   .console_command(
  ///     CommandSpec::new("game:gold", "Add gold").usage("game:gold <amount>"),
  ///     |world, cmd| {
  ///       let amount: u32 = cmd.arg(0)?;
  ///       world.resource_mut::<Gold>().0 += amount;
  ///       Ok(())
  ///     },
  ///   );
  /// # let _ = builder;
  /// ```
  pub fn console_command(
    self,
    spec: impl Into<CommandSpec>,
    handler: impl Fn(&mut World, &mut ConsoleCommand<'_>) -> Result<(), String> + Send + Sync + 'static,
  ) -> Self {
    #[cfg(dev_tools)]
    {
      let mut this = self;
      let spec = spec.into();
      if crate::core::console::valid_name(&spec.name) {
        this
          .console_setup
          .push(ConsoleSetup::Add(spec, Arc::new(handler)));
      }
      this
    }
    #[cfg(not(dev_tools))]
    {
      let _ = (spec, handler);
      self
    }
  }

  /// Remove the console command `name`, a built-in included, before the
  /// engine starts (after the calls made before this one). Does nothing in
  /// a build without the developer tools.
  pub fn remove_console_command(self, name: impl Into<String>) -> Self {
    #[cfg(dev_tools)]
    {
      let mut this = self;
      this.console_setup.push(ConsoleSetup::Remove(name.into()));
      this
    }
    #[cfg(not(dev_tools))]
    {
      let _ = name;
      self
    }
  }

  /// Build the engine (consumes the builder).
  ///
  /// In a `ryo2d build` release the process switches to the game's folder
  /// during this call, so relative paths are resolved against that folder
  /// afterwards. Resolve command-line file arguments before calling it.
  ///
  /// With `RYO_HEADLESS=1` in a dev build the engine is built like a
  /// `HeadlessEngine` (sound on the silent mock backend, its variations
  /// seeded so runs repeat; saves and settings in memory; no gamepads or
  /// wall-clock overlays) but keeps `RYO_CAPTURE_*` and `RYO_INPUT`, and `run` renders
  /// offscreen, each step taking at least its share of a second when
  /// `RYO_HEADLESS_HZ` is set. With any of those variables set, the log
  /// goes to stderr in every build.
  ///
  /// # Panics
  ///
  /// When no start scene was given: call [`start_scene`](Self::start_scene)
  /// before `build`
  pub fn build(self) -> Engine {
    // A scripted run shows its log in every build, before it says anything
    // about its variables
    crate::core::capture::start_log_for_script(|name| std::env::var_os(name).is_some());
    let (offscreen, warning) = crate::core::capture::headless_run_from_env();
    if let Some(warning) = warning {
      log::warn!("{warning}");
    }
    if !offscreen {
      return self.build_engine(false);
    }
    let mut engine = self.build_engine(true);
    let (capture, script, invalid) = scripted_run_from_env();
    let (pace, invalid_pace) = headless_pace_from_env();
    engine.prepare_offscreen_run(capture, script);
    engine.scripted.pace = pace;
    engine.scripted.refused = invalid || invalid_pace;
    engine
  }

  /// Build an engine for `testing::HeadlessEngine`: sound on the silent mock
  /// backend; saves and settings in memory; no gamepads, hot reload, capture
  /// env vars or wall-clock overlays.
  #[cfg(not(target_arch = "wasm32"))]
  pub(crate) fn build_headless(self) -> Engine {
    self.build_engine(true)
  }

  fn build_engine(self, headless: bool) -> Engine {
    let resolved = self.resolve(headless);
    Engine::new(resolved, headless)
  }

  /// Apply every configuration source in priority order, without creating the engine.
  fn resolve(self, headless: bool) -> ResolvedBuild {
    // Release bundles resolve assets and levels relative to their own folder
    if !headless {
      crate::core::config::save_location::enter_bundle_dir();
    }
    self.resolve_discovered(headless)
  }

  /// [`resolve`](Self::resolve) against the project discovery finds. A
  /// project file that could not be read or parsed resolves with no project
  /// files, and the error is kept for `run` to return. A working folder that
  /// cannot be read (always so on the web) is no project: the compiled-in
  /// file decides, as it does with no Ryo.toml.
  pub(super) fn resolve_discovered(mut self, headless: bool) -> ResolvedBuild {
    #[cfg(test)]
    let found = self
      .discovered
      .take()
      .unwrap_or_else(crate::core::config::Workspace::discover);
    #[cfg(not(test))]
    let found = crate::core::config::Workspace::discover();
    match found {
      Ok(workspace) => self.resolve_in(Some(&workspace), headless),
      Err(crate::core::config::ProjectError::CurrentDir(error)) => {
        // The web has no working folder to read
        if !cfg!(target_arch = "wasm32") {
          log::warn!(
            "{}; running without a Ryo.toml",
            crate::core::config::ProjectError::CurrentDir(error).report()
          );
        }
        self.resolve_in(None, headless)
      }
      Err(error) => {
        self.project_error = Some(error);
        self.resolve_in(None, headless)
      }
    }
  }

  /// Have discovery find `found` instead of looking from the working folder
  #[cfg(test)]
  pub(crate) fn discovered(
    mut self,
    found: Result<crate::core::config::Workspace, crate::core::config::ProjectError>,
  ) -> Self {
    self.discovered = Some(found);
    self
  }

  /// Take no settings from the project: the build resolves as if its
  /// Ryo.toml (or the compiled-in one) set nothing, while its folders and
  /// assets are used as before. For an engine that is a tool's, not the
  /// game's: the contact sheet sets everything it needs itself.
  #[cfg(not(target_arch = "wasm32"))]
  pub(crate) fn without_project_settings(mut self) -> Self {
    self.project_settings = false;
    self
  }

  /// [`resolve`](Self::resolve) against an explicit workspace (`None` = no project files).
  ///
  /// Order: engine defaults → embedded values (release) or Ryo.toml (dev) →
  /// builder calls, the game's defaults → the player's settings file over the
  /// settings the `with_user_preferences` filters keep, read through the save
  /// storage (a headless build's memory store, never the disk). A project
  /// that could not be used (discovery's error, or the compiled-in file's)
  /// is kept for `run`, and its saves and settings stay in memory too, as
  /// headless ones do, so nothing is written under the defaults it fell
  /// back to.
  pub(super) fn resolve_in(
    self,
    workspace: Option<&crate::core::config::Workspace>,
    headless: bool,
  ) -> ResolvedBuild {
    use crate::core::config::project::{ProjectLayer, compiled_embedded_value};
    use crate::core::config::resolve::resolve_settings;
    use crate::core::config::save_location::store_name;

    let initial_scene = self
      .initial_scene
      .expect("EngineBuilder requires a scene - call .start_scene() before .build()");

    let mut project_error = self.project_error;
    let embedded = ProjectLayer::from_embedded(compiled_embedded_value);
    let on_disk = workspace.filter(|ws| ws.has_config_file());
    let file = if embedded.is_none() && on_disk.is_none() {
      self.project_file.read().unwrap_or_else(|error| {
        project_error.get_or_insert(error);
        None
      })
    } else {
      None
    };

    // `names`: what names the browser's store, from the layer that won
    let (project, game_name, game_version, names) = match (embedded, on_disk, file) {
      (Some(embedded), ..) => {
        let folder = compiled_embedded_value("RYO_EMBED_SAVE_FOLDER").map(str::to_string);
        (embedded, None, None, (folder, None))
      }
      (None, Some(ws), _) => {
        let config = ws.config();
        (
          ProjectLayer::from_workspace(ws),
          Some(config.name.clone()),
          config.version.clone(),
          (
            config.release.save_folder.clone(),
            Some(config.name.clone()),
          ),
        )
      }
      (None, None, Some(file)) => (file.layer, None, None, (file.save_folder, file.name)),
      (None, None, None) => match workspace {
        Some(ws) => (
          ProjectLayer::from_workspace(ws),
          Some(ws.config().name.clone()),
          ws.config().version.clone(),
          (None, None),
        ),
        None => (ProjectLayer::default(), None, None, (None, None)),
      },
    };

    let project = if self.project_settings {
      project
    } else {
      ProjectLayer::default()
    };
    let settings = resolve_settings(&project.for_this_build(), &self.overrides);
    // Only the console names the game
    #[cfg(not(dev_tools))]
    let _ = (game_name, game_version);

    let (folder, name) = names;
    let store_name = store_name(
      folder.as_deref(),
      name.as_deref(),
      &settings.title,
      cfg!(target_arch = "wasm32"),
    );

    // Headless saves and settings stay in memory, never on disk, and so do
    // those of a project that could not be used
    let memory_saves = self
      .memory_saves
      .or_else(|| (headless || project_error.is_some()).then(MemorySaves::new));
    let saves = SaveService::new(self.save_versions);
    if let Some(storage) = save_storage(memory_saves.as_ref(), workspace) {
      saves.set_storage(storage);
    }

    // The player's settings: the resolved values as the defaults, then the
    // settings file, read when the game keeps any setting or section
    let kept = combined_filter(&self.user_preferences);
    let reads_file = !kept.is_empty() || !self.sections.is_empty();
    let mut player = Settings::new(player_defaults(&settings), kept, self.sections);
    let mut saved_bindings = None;
    // The file is written by the same rule as it is read: when the game
    // keeps anything (headless builds into their memory store)
    let settings_writer = reads_file.then(|| {
      // An older file's `env` is compared with the project's, as it was seeded from it
      let project_env = workspace
        .map(|ws| ws.config().env_json().into_iter().collect())
        .unwrap_or_default();
      let (writer, bindings) =
        apply_settings_file(read_settings_file(&saves, &project_env), &mut player);
      saved_bindings = bindings;
      writer
    });

    let mut debug = DebugConfig::default();
    apply_debug_settings(&mut debug, &settings, player.show_fps());
    let mut config = EngineConfig {
      debug,
      presentation: settings.presentation(),
      initial_window_size: Some(player.window_size()),
      initial_display_mode: player.display_mode(),
      icon_path: settings.icon.clone(),
      settings,
    };

    let exe = std::env::current_exe().ok();
    apply_launch_overrides(
      &mut config,
      std::env::var("RYO_PROFILER_AUTO_OPEN").is_ok(),
      exe.as_deref().and_then(std::path::Path::parent),
    );

    ResolvedBuild {
      config,
      initial_scene,
      settings: player,
      settings_writer,
      #[cfg(dev_tools)]
      game_name,
      #[cfg(dev_tools)]
      game_version,
      store_name,
      #[cfg(dev_tools)]
      console_setup: self.console_setup,
      pending_resources: self.pending_resources,
      schedules: self.schedules,
      saved_bindings,
      workspace: workspace.cloned(),
      asset_source: self.asset_source,
      // No watcher for a headless build, or a project that could not be used
      hot_reload: self
        .hot_reload
        .unwrap_or(cfg!(debug_assertions) && !headless && project_error.is_none()),
      saves,
      memory_saves,
      project_error,
    }
  }
}

impl EngineBuilder {
  /// The debug switches a project with this Ryo.toml resolves to, with the
  /// builder's calls over it and the launch's overrides
  /// (`testing::resolved_debug`). Text that is not TOML is no project.
  #[cfg(not(target_arch = "wasm32"))]
  pub(crate) fn resolved_debug(self, ryo_toml: &str, profiler_requested: bool) -> DebugConfig {
    use crate::core::config::project::ProjectLayer;
    use crate::core::config::resolve::resolve_settings;
    let project = crate::core::config::Workspace::from_toml_str(
      ryo_toml,
      std::path::Path::new("game/Ryo.toml"),
      "game".into(),
    )
    .ok()
    .filter(|_| self.project_settings)
    .map(|workspace| ProjectLayer::from_workspace(&workspace))
    .unwrap_or_default();
    let settings = resolve_settings(&project.for_this_build(), &self.overrides);
    let mut config = EngineConfig::default();
    apply_debug_settings(&mut config.debug, &settings, settings.show_fps);
    apply_launch_overrides(&mut config, profiler_requested, None);
    config.debug
  }
}

impl EngineBuilder {
  /// The presentation a project with this Ryo.toml resolves to, headless,
  /// with the builder's calls over it (the contact sheet's test of
  /// `pixel_art_off`). Text that is not TOML is no project.
  #[cfg(all(test, not(target_arch = "wasm32")))]
  pub(crate) fn resolved_presentation(self, ryo_toml: &str) -> Presentation {
    let workspace = crate::core::config::Workspace::from_toml_str(
      ryo_toml,
      std::path::Path::new("game/Ryo.toml"),
      "game".into(),
    )
    .ok();
    self
      .resolve_in(workspace.as_ref(), true)
      .config
      .presentation
  }
}

impl EngineBuilder {
  /// The settings a project with this Ryo.toml resolves to, headless, with
  /// the builder's calls over it (the contact sheet's test that it takes
  /// none from the project). Text that is not TOML is no project.
  #[cfg(all(test, not(target_arch = "wasm32")))]
  pub(crate) fn resolved_settings(
    self,
    ryo_toml: &str,
  ) -> crate::core::config::resolve::ResolvedSettings {
    let workspace = crate::core::config::Workspace::from_toml_str(
      ryo_toml,
      std::path::Path::new("game/Ryo.toml"),
      "game".into(),
    )
    .ok();
    self.resolve_in(workspace.as_ref(), true).config.settings
  }
}

/// The engine's debug switches from the resolved settings, the FPS counter
/// from the player's settings. A build without the developer tools turns
/// them off afterwards, in [`apply_launch_overrides`], the last word.
fn apply_debug_settings(
  debug: &mut DebugConfig,
  settings: &crate::core::config::resolve::ResolvedSettings,
  show_fps: bool,
) {
  debug.show_fps = show_fps;
  debug.show_colliders = settings.show_colliders;
  debug.show_velocities = settings.show_velocities;
  debug.show_origins = settings.show_origins;
  debug.disable_debug_keys = settings.disable_debug_keys;
  debug.show_frame_timing = settings.show_frame_timing;
  debug.enable_profiler = settings.enable_profiler;
  debug.logger_window = settings.logger_window;
  debug.dev_window_keys = settings.dev_window_keys;
  debug.dev_console = settings.dev_console;
  debug.ui_cache = settings.ui_cache;
  debug.ui_fragments = settings.ui_fragments;
  debug.ui_retain = settings.ui_retain;
}

/// A console call made on the builder, applied over the built-ins in order
#[cfg(dev_tools)]
pub(super) enum ConsoleSetup {
  Add(CommandSpec, Arc<crate::core::console::WorldHandler>),
  Remove(String),
}

/// Engine settings after every configuration source has been applied.
pub(super) struct ResolvedBuild {
  pub(super) config: EngineConfig,
  pub(super) initial_scene: Box<dyn Scene>,
  /// The player's settings: the resolved defaults with the settings file
  /// applied
  pub(super) settings: Settings,
  /// Writes the settings file, over the file as read (`None`: the game keeps
  /// no settings, and the file is neither read nor written)
  pub(super) settings_writer: Option<SettingsWriter>,
  /// The game's name and version, for the console
  #[cfg(dev_tools)]
  pub(super) game_name: Option<String>,
  #[cfg(dev_tools)]
  pub(super) game_version: Option<String>,
  /// The name the browser keeps the saves under
  #[cfg_attr(
    all(not(target_arch = "wasm32"), not(test)),
    expect(dead_code, reason = "only the web names a store; tests check the name")
  )]
  pub(super) store_name: String,
  #[cfg(dev_tools)]
  pub(super) console_setup: Vec<ConsoleSetup>,
  pub(super) pending_resources: Vec<WorldSetup>,
  pub(super) schedules: EngineSchedules,
  /// The player's saved input bindings, when bindings are a user preference
  pub(super) saved_bindings: Option<BTreeMap<String, Vec<String>>>,
  /// The project, found once (`None`: no working directory)
  pub(super) workspace: Option<crate::core::config::Workspace>,
  /// Where assets load from (`None`: the project's asset folder)
  pub(super) asset_source: Option<Box<dyn AssetSource>>,
  /// Whether changed asset files reload
  pub(super) hot_reload: bool,
  /// The saves, on their storage, holding the saved types' versions
  pub(super) saves: SaveService,
  /// The store a headless engine (or a builder's `memory_saves`) keeps its
  /// saves and settings in
  pub(super) memory_saves: Option<MemorySaves>,
  /// Why the project could not be used, for `run` to return
  pub(super) project_error: Option<crate::core::config::ProjectError>,
}

impl Default for EngineBuilder {
  fn default() -> Self {
    Self::new()
  }
}

/// Settings that come from how the game was launched, applied after layering.
///
/// - `profiler_requested` (`ryo2d dev --profiler` sets `RYO_PROFILER_AUTO_OPEN`)
///   turns the profiler on so puffin scopes are collected.
/// - With no icon configured, an `icon.png` beside the executable (put there by
///   `ryo2d build`) is used; otherwise the embedded Ryo2D logo is.
///
/// Last, a build without the developer tools turns every switch that shows
/// one off, whatever the project, the builder or the launch set.
pub(super) fn apply_launch_overrides(
  config: &mut EngineConfig,
  profiler_requested: bool,
  exe_dir: Option<&std::path::Path>,
) {
  if profiler_requested {
    config.debug.enable_profiler = true;
  }
  if config.icon_path.is_none()
    && let Some(icon_path) = exe_dir.map(|dir| dir.join("icon.png"))
    && icon_path.exists()
  {
    config.icon_path = Some(icon_path);
  }
  #[cfg(not(dev_tools))]
  config.debug.switch_tools_off();
}

/// Where the saves are kept: `memory` when given, else the project's save
/// folder (native); `None` (saves unavailable) without either
fn save_storage(
  memory: Option<&MemorySaves>,
  workspace: Option<&crate::core::config::Workspace>,
) -> Option<Arc<dyn crate::core::saves::storage::Storage>> {
  if let Some(memory) = memory {
    return Some(Arc::new(memory.clone()));
  }
  #[cfg(not(target_arch = "wasm32"))]
  {
    use crate::core::saves::files::FileStorage;
    let folder = workspace?.save_location();
    match FileStorage::new(folder.clone()) {
      Ok(storage) => Some(Arc::new(storage)),
      Err(error) => {
        log::warn!(
          "saves are unavailable: could not create the save folder {} ({error})",
          folder.display()
        );
        None
      }
    }
  }
  #[cfg(target_arch = "wasm32")]
  {
    let _ = workspace;
    None
  }
}

/// Every preference any `with_user_preferences` call asked for.
fn combined_filter(
  filters: &[crate::core::config::UserPreferenceFilter],
) -> crate::core::config::UserPreferenceFilter {
  use crate::core::config::{UserPreference, UserPreferenceFilter};
  UserPreferenceFilter::only(
    UserPreference::all()
      .iter()
      .copied()
      .filter(|pref| filters.iter().any(|filter| filter.contains(*pref))),
  )
}

/// The player's settings at the resolved values: the game's defaults
fn player_defaults(settings: &crate::core::config::resolve::ResolvedSettings) -> EngineValues {
  EngineValues {
    volumes: [
      settings.master_volume,
      settings.music_volume,
      settings.sfx_volume,
      settings.ui_volume,
      settings.voice_volume,
      settings.ambience_volume,
    ],
    // The window the game opens when the player has not picked one
    window_size: crate::core::graphics::screen::initial_window_size(
      settings.presentation(),
      settings.resolution,
      settings.window_size,
    ),
    display_mode: settings.display_mode,
    vsync: settings.vsync,
    show_fps: settings.show_fps,
    shadow_quality: settings.shadow_quality,
    // The game sets its deadzones on `Input`; the player's override them
    stick_deadzone: None,
    trigger_deadzone: None,
  }
}

/// The settings file as [`read_settings_file`] found it
pub(super) struct SettingsRead {
  /// `None`: none was read, so the defaults stand
  file: Option<SettingsFile>,
  /// The file stays where it is unread (it could not be read, or set
  /// aside), so it must not be overwritten
  unread: bool,
  /// A damaged file's set-aside, while the storage commits it (the
  /// browser's)
  aside: Option<crate::core::saves::storage::Completion>,
}

/// Applies the settings file read to `settings`, warning of its bad values;
/// returns the writer over it and the player's saved bindings, when kept
pub(super) fn apply_settings_file(
  read: SettingsRead,
  settings: &mut Settings,
) -> (SettingsWriter, Option<BTreeMap<String, Vec<String>>>) {
  let file = read.file.unwrap_or_default();
  let mut warnings = Vec::new();
  settings.apply_file(&file, &mut warnings);
  for warning in warnings {
    log::warn!("{warning}");
  }
  let bindings = if settings.is_kept(UserPreference::Bindings) {
    file.bindings.clone()
  } else {
    None
  };
  // A file this engine could not fully read is never overwritten
  let read_only = read.unread || file.format > SETTINGS_FORMAT;
  let writer = SettingsWriter::new(file, read_only, settings).after_set_aside(read.aside);
  (writer, bindings)
}

/// The settings file, read through the save storage. A damaged file is set
/// aside as `system.json.damaged` and its newest whole copy (the backup)
/// read instead, else none: the defaults. Warns of what it could not read
pub(super) fn read_settings_file(
  saves: &SaveService,
  project_env: &serde_json::Map<String, serde_json::Value>,
) -> SettingsRead {
  use crate::core::saves::storage::{Origin, Recovery};
  use crate::core::settings::file::{self, DAMAGED_NAME, FILE_NAME, Parsed};

  let mut read = SettingsRead {
    file: None,
    unread: false,
    aside: None,
  };
  let found = match saves.recover_named(FILE_NAME, file::verify) {
    Ok(Recovery::Missing) => return read,
    Ok(Recovery::Damaged) => None,
    Ok(Recovery::Found { bytes, from }) => Some((bytes, from)),
    Err(error) => {
      log::warn!("could not read {FILE_NAME} ({error}); using the defaults");
      read.unread = true;
      return read;
    }
  };
  // Another copy is read when the file itself is damaged, or gone in a crash
  if found
    .as_ref()
    .is_none_or(|(_, from)| *from != Origin::Current)
  {
    let then = match &found {
      None => "using the defaults",
      Some((_, Origin::Backup)) => "using its backup",
      Some(_) => "using its newest whole copy",
    };
    match saves.set_aside_named(FILE_NAME, DAMAGED_NAME).poll() {
      Ok(Err(error)) if error.kind() == std::io::ErrorKind::NotFound => {
        if found.is_none() {
          log::warn!("the backup of {FILE_NAME} is damaged; {then}");
        }
      }
      Ok(Err(error)) => {
        read.unread = true;
        log::warn!("{FILE_NAME} is damaged and could not be set aside ({error}); {then}");
      }
      result => {
        // Renaming in a store that commits later: the writer waits for it
        if let Err(pending) = result {
          read.aside = Some(pending);
        }
        log::warn!("{FILE_NAME} is damaged: set aside as {DAMAGED_NAME}; {then}");
      }
    }
  }
  let Some((bytes, _)) = found else {
    return read;
  };
  match file::parse(&bytes, project_env) {
    Parsed::Read { file, warnings } | Parsed::Newer { file, warnings } => {
      for warning in warnings {
        log::warn!("{warning}");
      }
      read.file = Some(file);
    }
    // Not met: a copy that verified is a JSON object
    Parsed::Damaged(reason) => {
      log::warn!("could not read {FILE_NAME} ({reason}); using the defaults");
      read.unread = true;
    }
  }
  read
}
