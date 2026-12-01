//! Layered resolution of startup settings.
//!
//! Every setting more than one source can set resolves in one order, each layer
//! overriding only what it actually sets:
//!
//! 1. Engine defaults
//! 2. Project values: `Ryo.toml` in dev, or the values `ryo2d build` embedded
//!    from it in release builds
//! 3. `EngineBuilder` calls
//!
//! The result is the game's defaults. The player's settings file applies over
//! the settings the game keeps, in `Settings` (`crate::core::settings`).

use super::project::ProjectLayer;
pub(crate) use super::project::{BuilderOverrides, ResolvedSettings};
use crate::core::graphics::screen::Presentation;

/// Engine default resolution.
pub(crate) const DEFAULT_RESOLUTION: (u32, u32) = (1280, 720);
/// Engine default master volume: 1, the mix as designed (0 dB on the
/// volume curve, amplitude = v²).
pub(crate) const DEFAULT_MASTER_VOLUME: f32 = 1.0;
/// Engine default music volume.
pub(crate) const DEFAULT_MUSIC_VOLUME: f32 = 1.0;
/// Engine default sound effects volume.
pub(crate) const DEFAULT_SFX_VOLUME: f32 = 1.0;
/// Engine default interface sounds volume.
pub(crate) const DEFAULT_UI_VOLUME: f32 = 1.0;
/// Engine default dialogue volume.
pub(crate) const DEFAULT_VOICE_VOLUME: f32 = 1.0;
/// Engine default ambience volume.
pub(crate) const DEFAULT_AMBIENCE_VOLUME: f32 = 1.0;
/// Engine default window title.
pub(super) const DEFAULT_TITLE: &str = "Ryo2D";

impl ResolvedSettings {
  /// How the world reaches the window: pixel art, a fit of the resolution a
  /// layer set, or resolution independent.
  pub(crate) fn presentation(&self) -> Presentation {
    let (width, height) = self.resolution;
    if self.pixel_art {
      Presentation::PixelArt { width, height }
    } else if self.resolution_set {
      Presentation::Fit { width, height }
    } else {
      Presentation::ResolutionIndependent
    }
  }
}

/// Layer project values and builder calls over the engine defaults. A
/// value a layer gives that the engine cannot take is changed as the
/// builder's call would change it, and warned of once a run.
pub(crate) fn resolve_settings(
  project: &ProjectLayer,
  builder: &BuilderOverrides,
) -> ResolvedSettings {
  resolve_settings_with(project, builder, &mut super::workspace::warn_once)
}

/// [`resolve_settings`], telling `warn` of each value it changed.
pub(crate) fn resolve_settings_with(
  project: &ProjectLayer,
  builder: &BuilderOverrides,
  warn: &mut dyn FnMut(String),
) -> ResolvedSettings {
  let mut s = ResolvedSettings::defaults();
  s.layer_project(project);
  // An empty Tiled project path in the project file is the default one; the
  // builder's is kept as given
  s.tiled_project = s.tiled_project.take().filter(|path| !path.is_empty());
  // The project's values, treated as the builder's calls treat theirs, and
  // checked only where the builder's call does not supersede them
  if builder.fixed_hz.is_none() && s.fixed_hz == 0 {
    warn("Ryo.toml: [system] fixed_hz = 0 is below 1, using 1".to_string());
    s.fixed_hz = 1;
  }
  if builder.target_fps.is_none() && s.target_fps == 0 {
    warn("Ryo.toml: [system] target_fps = 0 is below 1, using 1".to_string());
    s.target_fps = 1;
  }
  if builder.ui_scale.is_none() {
    s.ui_scale = valid_ui_scale(
      s.ui_scale,
      |scale| {
        format!(
          "Ryo.toml: [system] ui_scale = {scale} is not a positive number, using the automatic scale"
        )
      },
      warn,
    );
  }
  s.layer_builder(builder);
  // The frame pacing takes at least one frame a second: the value in effect
  if builder.target_fps == Some(0) {
    warn("EngineBuilder::target_fps: 0 is below 1, using 1".to_string());
    s.target_fps = 1;
  }
  if builder.ui_scale.is_some() {
    s.ui_scale = valid_ui_scale(
      s.ui_scale,
      |scale| {
        format!(
          "EngineBuilder::ui_scale: {scale} is not a positive number, using the automatic scale"
        )
      },
      warn,
    );
  }
  // 0 frames is no fixed buffer
  s.audio_buffer_frames = s.audio_buffer_frames.filter(|&frames| frames > 0);
  s.resolution_set = project.resolution.is_some() || builder.resolution.is_some();
  // Only the builder picks the window's size
  s.window_size = builder.window_size;

  s.master_volume = sanitize_volume(s.master_volume, DEFAULT_MASTER_VOLUME);
  s.music_volume = sanitize_volume(s.music_volume, DEFAULT_MUSIC_VOLUME);
  s.sfx_volume = sanitize_volume(s.sfx_volume, DEFAULT_SFX_VOLUME);
  s.ui_volume = sanitize_volume(s.ui_volume, DEFAULT_UI_VOLUME);
  s.voice_volume = sanitize_volume(s.voice_volume, DEFAULT_VOICE_VOLUME);
  s.ambience_volume = sanitize_volume(s.ambience_volume, DEFAULT_AMBIENCE_VOLUME);

  s
}

/// A UI scale the engine can draw at: one that is not a positive number is
/// none (the automatic scale), and `warn` is told what `message` says of it
fn valid_ui_scale(
  scale: Option<f32>,
  message: impl FnOnce(f32) -> String,
  warn: &mut dyn FnMut(String),
) -> Option<f32> {
  match scale {
    Some(scale) if !(scale.is_finite() && scale > 0.0) => {
      warn(message(scale));
      None
    }
    scale => scale,
  }
}

/// Clamp a volume to `0.0..=1.0`; NaN and infinities fall back to `default`.
fn sanitize_volume(volume: f32, default: f32) -> f32 {
  if volume.is_finite() {
    volume.clamp(0.0, 1.0)
  } else {
    default
  }
}

/// Overwrite `target` when a layer provides a value.
pub(super) fn set<T>(target: &mut T, value: Option<T>) {
  if let Some(value) = value {
    *target = value;
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  use crate::core::config::preferences::DisplayMode;
  use crate::core::config::project::{layering_cases, sample_layers};
  use crate::core::config::workspace::Workspace;
  use crate::core::diagnostics::DebugConfig;
  use crate::core::lighting::ShadowQuality;
  use crate::core::render::UiResolution;
  use std::path::PathBuf;

  #[test]
  fn out_of_range_volumes_are_clamped_and_non_finite_ones_default() {
    let project = ProjectLayer {
      master_volume: Some(f32::NAN),
      music_volume: Some(3.0),
      sfx_volume: Some(-1.0),
      ui_volume: Some(f32::INFINITY),
      voice_volume: Some(f32::NAN),
      ambience_volume: Some(0.25),
      ..ProjectLayer::default()
    };

    let s = resolve_settings(&project, &BuilderOverrides::default());

    // The default itself: the mix as designed, not a constant compared to itself
    assert_eq!(DEFAULT_MASTER_VOLUME, 1.0);
    assert_eq!(s.master_volume, DEFAULT_MASTER_VOLUME);
    assert_eq!(s.music_volume, 1.0);
    assert_eq!(s.sfx_volume, 0.0);
    assert_eq!(s.ui_volume, DEFAULT_UI_VOLUME);
    assert_eq!(s.voice_volume, DEFAULT_VOICE_VOLUME);
    assert_eq!(s.ambience_volume, 0.25);
  }

  fn builder_with_everything() -> BuilderOverrides {
    BuilderOverrides {
      title: Some("Builder".to_string()),
      resolution: Some((640, 480)),
      pixel_art: Some(false),
      window_size: None,
      display_mode: Some(DisplayMode::ExclusiveFullscreen),
      vsync: Some(false),
      shadow_quality: Some(ShadowQuality::Low),
      show_fps: Some(true),
      show_colliders: Some(true),
      show_velocities: Some(true),
      show_origins: Some(true),
      background_fps: Some(30),
      background_rendering: Some(false),
      icon: Some(PathBuf::from("builder.png")),
      tiled_project: Some("builder.tiled-project".to_string()),
      target_fps: Some(30),
      fixed_hz: Some(50),
      resizable: Some(true),
      ui_scale: Some(2.0),
      ui_resolution: Some(UiResolution::Render),
      particle_budget: Some(99),
      ui_cache: Some(true),
      ui_fragments: Some(true),
      ui_retain: Some(true),
      // No builder call sets these
      master_volume: None,
      music_volume: None,
      sfx_volume: None,
      ui_volume: None,
      voice_volume: None,
      ambience_volume: None,
      audio_buffer_frames: None,
      show_frame_timing: None,
      enable_profiler: None,
      disable_debug_keys: None,
      logger_window: None,
      dev_window_keys: None,
      dev_console: None,
    }
  }

  fn project_with_everything() -> ProjectLayer {
    ProjectLayer {
      title: Some("Project".to_string()),
      resolution: Some((800, 600)),
      pixel_art: Some(true),
      display_mode: Some(DisplayMode::BorderlessFullscreen),
      vsync: Some(true),
      shadow_quality: Some(ShadowQuality::Medium),
      master_volume: Some(0.3),
      music_volume: Some(0.4),
      sfx_volume: Some(0.5),
      ui_volume: Some(0.6),
      voice_volume: Some(0.7),
      ambience_volume: Some(0.8),
      audio_buffer_frames: Some(256),
      show_fps: Some(false),
      show_colliders: Some(false),
      show_velocities: Some(false),
      show_origins: Some(false),
      show_frame_timing: Some(true),
      enable_profiler: Some(true),
      disable_debug_keys: Some(true),
      logger_window: Some(true),
      dev_window_keys: Some(false),
      dev_console: Some(true),
      background_fps: Some(15),
      background_rendering: Some(true),
      icon: Some(PathBuf::from("project.png")),
      tiled_project: Some("project.tiled-project".to_string()),
      target_fps: Some(144),
      fixed_hz: Some(120),
      resizable: Some(false),
      ui_scale: Some(1.5),
      ui_resolution: Some(UiResolution::Window),
      particle_budget: Some(1234),
      ui_cache: Some(false),
      ui_fragments: Some(false),
      ui_retain: Some(false),
    }
  }

  #[test]
  fn defaults_apply_when_no_layer_sets_anything() {
    // Every field named, so an entry added to the table is added here; each
    // default is a value, not `ResolvedSettings::defaults()` read back. The
    // debug switches' defaults follow the build's tools, so they are
    // `DebugConfig::default()`'s
    let debug = DebugConfig::default();
    let ResolvedSettings {
      title,
      resolution,
      pixel_art,
      display_mode,
      vsync,
      shadow_quality,
      master_volume,
      music_volume,
      sfx_volume,
      ui_volume,
      voice_volume,
      ambience_volume,
      audio_buffer_frames,
      show_fps,
      background_fps,
      background_rendering,
      target_fps,
      fixed_hz,
      resizable,
      ui_scale,
      ui_resolution,
      particle_budget,
      show_colliders,
      show_velocities,
      show_origins,
      show_frame_timing,
      disable_debug_keys,
      enable_profiler,
      logger_window,
      dev_window_keys,
      dev_console,
      ui_cache,
      ui_fragments,
      ui_retain,
      icon,
      tiled_project,
      resolution_set,
      window_size,
    } = resolve_settings(&ProjectLayer::default(), &BuilderOverrides::default());

    assert_eq!(title, "Ryo2D");
    assert_eq!(resolution, (1280, 720));
    assert!(!pixel_art);
    assert_eq!(display_mode, DisplayMode::Windowed);
    assert!(vsync);
    assert_eq!(shadow_quality, ShadowQuality::High);
    assert_eq!(
      [
        master_volume,
        music_volume,
        sfx_volume,
        ui_volume,
        voice_volume,
        ambience_volume
      ],
      [1.0; 6]
    );
    assert_eq!(audio_buffer_frames, None);
    assert_eq!(show_fps, debug.show_fps);
    assert_eq!(background_fps, 0);
    assert!(background_rendering);
    assert_eq!(target_fps, 60);
    assert_eq!(fixed_hz, 60);
    assert!(resizable);
    assert_eq!(ui_scale, None);
    assert_eq!(ui_resolution, UiResolution::Render);
    assert_eq!(particle_budget, 20_000);
    assert_eq!(show_colliders, debug.show_colliders);
    assert_eq!(show_velocities, debug.show_velocities);
    assert_eq!(show_origins, debug.show_origins);
    assert_eq!(show_frame_timing, debug.show_frame_timing);
    assert!(!disable_debug_keys);
    assert_eq!(enable_profiler, debug.enable_profiler);
    assert_eq!(logger_window, debug.logger_window);
    assert_eq!(dev_window_keys, debug.dev_window_keys);
    assert_eq!(dev_console, debug.dev_console);
    assert_eq!(ui_cache, debug.ui_cache);
    assert_eq!(ui_fragments, debug.ui_fragments);
    assert_eq!(ui_retain, debug.ui_retain);
    assert_eq!(icon, None);
    assert_eq!(tiled_project, None);
    assert!(!resolution_set);
    assert_eq!(window_size, None);
  }

  #[test]
  fn the_file_s_empty_tiled_path_and_a_zero_frame_buffer_are_none_and_the_builder_s_empty_path_stays()
   {
    // An empty Tiled project path from the project file is none
    let (s, _) = resolve_text("[tilemap]\ntiled_project = \"\"\n");
    assert_eq!(s.tiled_project, None);
    // The builder's empty path is kept as given
    let s = resolve_settings(
      &ProjectLayer::default(),
      &BuilderOverrides {
        tiled_project: Some(String::new()),
        ..BuilderOverrides::default()
      },
    );
    assert_eq!(s.tiled_project.as_deref(), Some(""));
    // A buffer of 0 frames is none, from either layer
    let (s, _) = resolve_text("[system]\naudio_buffer_frames = 0\n");
    assert_eq!(s.audio_buffer_frames, None);
    let s = resolve_settings(
      &ProjectLayer::default(),
      &BuilderOverrides {
        audio_buffer_frames: Some(0),
        ..BuilderOverrides::default()
      },
    );
    assert_eq!(s.audio_buffer_frames, None);
  }

  #[test]
  #[cfg(dev_tools)]
  fn the_console_and_dev_keys_default_on_with_tools() {
    let s = resolve_settings(&ProjectLayer::default(), &BuilderOverrides::default());
    assert!(s.dev_console, "the console is on by default");
    assert!(s.dev_window_keys, "the dev window keys are on by default");
    // Ryo.toml's `[debug]` turns each off
    let ws = Workspace::from_toml_str(
      "[debug]\nconsole = false\ndev_window_keys = false\n",
      std::path::Path::new("game/Ryo.toml"),
      PathBuf::from("game"),
    )
    .unwrap();
    let s = resolve_settings(
      &ProjectLayer::from_workspace(&ws),
      &BuilderOverrides::default(),
    );
    assert!(!s.dev_console && !s.dev_window_keys);
    // A project that sets neither keeps them on
    let ws = Workspace::from_toml_str(
      "[project]\nname = \"g\"\n",
      std::path::Path::new("game/Ryo.toml"),
      PathBuf::from("game"),
    )
    .unwrap();
    let s = resolve_settings(
      &ProjectLayer::from_workspace(&ws),
      &BuilderOverrides::default(),
    );
    assert!(s.dev_console && s.dev_window_keys);
  }

  #[test]
  fn project_overrides_defaults() {
    let s = resolve_settings(&project_with_everything(), &BuilderOverrides::default());
    assert_eq!(s.title, "Project");
    assert_eq!(s.resolution, (800, 600));
    assert_eq!(s.display_mode, DisplayMode::BorderlessFullscreen);
    assert_eq!(
      (s.master_volume, s.music_volume, s.sfx_volume),
      (0.3, 0.4, 0.5)
    );
    assert_eq!(
      (s.ui_volume, s.voice_volume, s.ambience_volume),
      (0.6, 0.7, 0.8)
    );
    assert_eq!(s.audio_buffer_frames, Some(256));
    assert!(s.show_frame_timing && s.enable_profiler && s.disable_debug_keys);
    assert!(s.logger_window && !s.dev_window_keys && s.dev_console);
    assert_eq!((s.background_fps, s.background_rendering), (15, true));
    assert_eq!(s.icon, Some(PathBuf::from("project.png")));
    assert_eq!(s.tiled_project.as_deref(), Some("project.tiled-project"));
  }

  #[test]
  fn builder_overrides_project() {
    let s = resolve_settings(&project_with_everything(), &builder_with_everything());
    assert_eq!(s.title, "Builder");
    assert_eq!(s.resolution, (640, 480));
    assert_eq!(s.display_mode, DisplayMode::ExclusiveFullscreen);
    assert!(!s.vsync);
    assert!(s.show_fps && s.show_colliders && s.show_velocities && s.show_origins);
    assert_eq!((s.background_fps, s.background_rendering), (30, false));
    assert_eq!(s.icon, Some(PathBuf::from("builder.png")));
    assert_eq!(s.tiled_project.as_deref(), Some("builder.tiled-project"));
    // The builder has no volume setters, so the project's volumes stay
    assert_eq!(s.master_volume, 0.3);
  }

  #[test]
  fn from_workspace_maps_every_field() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
      dir.path().join("Ryo.toml"),
      r#"
[project]
title = "Layer Test"

[system]
resolution = "800x600"
vsync = false
display_mode = "borderless_fullscreen"
master_volume = 0.3
music_volume = 0.4
sfx_volume = 0.5
ui_volume = 0.6
voice_volume = 0.7
ambience_volume = 0.8
audio_buffer_frames = 512
show_fps = true
target_background_fps = 15
background_rendering = false

[debug]
console = true
show_colliders = true
show_velocities = true
show_origins = true
show_frame_timing = true
disable_debug_keys = true
enable_profiler = true
logger_window = true
dev_window_keys = false

[release]
logo = "art/logo.png"

[tilemap]
tiled_project = "maps/game.tiled-project"
"#,
    )
    .unwrap();
    let ws = Workspace::from_path(dir.path()).unwrap();

    let layer = ProjectLayer::from_workspace(&ws);

    assert_eq!(layer.title.as_deref(), Some("Layer Test"));
    assert_eq!(layer.resolution, Some((800, 600)));
    assert_eq!(layer.vsync, Some(false));
    assert_eq!(layer.display_mode, Some(DisplayMode::BorderlessFullscreen));
    assert_eq!(layer.master_volume, Some(0.3));
    assert_eq!(layer.music_volume, Some(0.4));
    assert_eq!(layer.sfx_volume, Some(0.5));
    assert_eq!(layer.ui_volume, Some(0.6));
    assert_eq!(layer.voice_volume, Some(0.7));
    assert_eq!(layer.ambience_volume, Some(0.8));
    assert_eq!(layer.audio_buffer_frames, Some(512));
    assert_eq!(layer.show_fps, Some(true));
    assert_eq!(layer.dev_console, Some(true));
    assert_eq!(layer.background_fps, Some(15));
    assert_eq!(layer.background_rendering, Some(false));
    assert_eq!(layer.show_colliders, Some(true));
    assert_eq!(layer.show_velocities, Some(true));
    assert_eq!(layer.show_origins, Some(true));
    assert_eq!(layer.show_frame_timing, Some(true));
    assert_eq!(layer.disable_debug_keys, Some(true));
    assert_eq!(layer.enable_profiler, Some(true));
    assert_eq!(layer.logger_window, Some(true));
    assert_eq!(layer.dev_window_keys, Some(false));
    assert_eq!(layer.icon, Some(dir.path().join("art/logo.png")));
    assert_eq!(
      layer.tiled_project.as_deref(),
      Some("maps/game.tiled-project")
    );
  }

  /// The settings a Ryo.toml's text resolves to with no builder call, and
  /// the warnings resolving them gave
  fn resolve_text(text: &str) -> (ResolvedSettings, Vec<String>) {
    resolve_text_under(text, &BuilderOverrides::default())
  }

  /// [`resolve_text`] under the builder's calls `builder`
  fn resolve_text_under(text: &str, builder: &BuilderOverrides) -> (ResolvedSettings, Vec<String>) {
    let ws = Workspace::from_toml_str(
      text,
      std::path::Path::new("game/Ryo.toml"),
      PathBuf::from("game"),
    )
    .unwrap();
    let mut warnings = Vec::new();
    let settings = resolve_settings_with(
      &ProjectLayer::from_workspace(&ws),
      builder,
      &mut |warning| warnings.push(warning),
    );
    (settings, warnings)
  }

  #[test]
  fn a_project_value_is_treated_as_the_builder_call_treats_it() {
    // `EngineBuilder::fixed_hz` takes at least 1
    let (s, warnings) = resolve_text("[system]\nfixed_hz = 0\n");
    assert_eq!(s.fixed_hz, 1);
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert!(warnings[0].contains("[system] fixed_hz"), "{warnings:?}");
    // A UI scale that is not a positive number is the automatic one
    for value in ["0.0", "-1.0", "nan"] {
      let (s, warnings) = resolve_text(&format!("[system]\nui_scale = {value}\n"));
      assert_eq!(s.ui_scale, None, "ui_scale = {value}");
      assert_eq!(warnings.len(), 1, "{warnings:?}");
      assert!(warnings[0].contains("[system] ui_scale"), "{warnings:?}");
    }
    // As is the builder's, with a warning
    let mut warnings = Vec::new();
    let s = resolve_settings_with(
      &ProjectLayer::default(),
      &BuilderOverrides {
        ui_scale: Some(-2.0),
        ..BuilderOverrides::default()
      },
      &mut |warning| warnings.push(warning),
    );
    assert_eq!(s.ui_scale, None);
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    // A value nothing changes warns of nothing
    let (s, warnings) = resolve_text("[system]\nfixed_hz = 30\nui_scale = 1.5\n");
    assert_eq!((s.fixed_hz, s.ui_scale), (30, Some(1.5)));
    assert_eq!(warnings, Vec::<String>::new());
  }

  #[test]
  fn a_file_value_the_builder_supersedes_is_not_warned_about() {
    let (s, warnings) = resolve_text_under(
      "[system]\nui_scale = -1.0\n",
      &BuilderOverrides {
        ui_scale: Some(2.0),
        ..BuilderOverrides::default()
      },
    );
    assert_eq!(s.ui_scale, Some(2.0));
    assert_eq!(warnings, Vec::<String>::new());
    let (s, warnings) = resolve_text_under(
      "[system]\nfixed_hz = 0\n",
      &BuilderOverrides {
        fixed_hz: Some(120),
        ..BuilderOverrides::default()
      },
    );
    assert_eq!(s.fixed_hz, 120);
    assert_eq!(warnings, Vec::<String>::new());
  }

  #[test]
  fn a_zero_target_fps_is_one_with_a_warning_naming_it() {
    let (s, warnings) = resolve_text("[system]\ntarget_fps = 0\n");
    assert_eq!(s.target_fps, 1);
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert!(warnings[0].contains("[system] target_fps"), "{warnings:?}");
    // The builder's, with its own warning
    let (s, warnings) = resolve_text_under(
      "",
      &BuilderOverrides {
        target_fps: Some(0),
        ..BuilderOverrides::default()
      },
    );
    assert_eq!(s.target_fps, 1);
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert!(
      warnings[0].contains("EngineBuilder::target_fps"),
      "{warnings:?}"
    );
    // The file's zero under the builder's rate is not warned about
    let (s, warnings) = resolve_text_under(
      "[system]\ntarget_fps = 0\n",
      &BuilderOverrides {
        target_fps: Some(144),
        ..BuilderOverrides::default()
      },
    );
    assert_eq!(s.target_fps, 144);
    assert_eq!(warnings, Vec::<String>::new());
  }

  #[test]
  fn every_table_entry_reaches_the_resolved_settings() {
    let defaults = resolve_settings(&ProjectLayer::default(), &BuilderOverrides::default());
    for (name, layer) in sample_layers() {
      let resolved = resolve_settings(&layer, &BuilderOverrides::default());
      assert_ne!(
        resolved, defaults,
        "`{name}` doesn't reach the resolved settings"
      );
    }
  }

  #[test]
  fn every_table_setting_is_layered_default_then_project_then_builder() {
    let none = BuilderOverrides::default;
    for case in layering_cases() {
      let name = case.name;
      let neither = resolve_settings(&ProjectLayer::default(), &none());
      assert!(
        (case.is_default)(&neither),
        "`{name}` isn't its default with no layer set"
      );
      let project = resolve_settings(&case.project_sample, &none());
      assert!(
        (case.is_sample)(&project),
        "`{name}` isn't the project's value"
      );
      let builder = resolve_settings(&ProjectLayer::default(), &case.builder_sample);
      assert!(
        (case.is_sample)(&builder),
        "`{name}` isn't the builder's value"
      );
      if let Some(builder_default) = &case.builder_default {
        let both = resolve_settings(&case.project_sample, builder_default);
        assert!(
          (case.is_default)(&both),
          "`{name}`: the builder's value doesn't win over the project's"
        );
      }
    }
  }

  #[test]
  fn every_builder_override_reaches_the_resolved_settings() {
    // Listed field by field, so a new override can't be left out of the test
    let BuilderOverrides {
      title,
      resolution,
      pixel_art,
      window_size,
      display_mode,
      vsync,
      shadow_quality,
      show_fps,
      show_colliders,
      show_velocities,
      show_origins,
      background_fps,
      background_rendering,
      icon,
      tiled_project,
      master_volume,
      music_volume,
      sfx_volume,
      ui_volume,
      voice_volume,
      ambience_volume,
      audio_buffer_frames,
      show_frame_timing,
      enable_profiler,
      disable_debug_keys,
      logger_window,
      dev_window_keys,
      dev_console,
      target_fps,
      fixed_hz,
      resizable,
      ui_scale,
      ui_resolution,
      particle_budget,
      ui_cache,
      ui_fragments,
      ui_retain,
    } = BuilderOverrides {
      title: Some("Builder".to_string()),
      resolution: Some((640, 480)),
      pixel_art: Some(true),
      window_size: Some((1024, 768)),
      display_mode: Some(DisplayMode::ExclusiveFullscreen),
      vsync: Some(false),
      shadow_quality: Some(ShadowQuality::Low),
      show_fps: Some(true),
      show_colliders: Some(true),
      show_velocities: Some(true),
      show_origins: Some(true),
      background_fps: Some(30),
      background_rendering: Some(false),
      icon: Some(PathBuf::from("builder.png")),
      tiled_project: Some("builder.tiled-project".to_string()),
      master_volume: Some(0.9),
      music_volume: Some(0.8),
      sfx_volume: Some(0.7),
      ui_volume: Some(0.6),
      voice_volume: Some(0.5),
      ambience_volume: Some(0.4),
      audio_buffer_frames: Some(512),
      show_frame_timing: Some(!DebugConfig::default().show_frame_timing),
      enable_profiler: Some(!DebugConfig::default().enable_profiler),
      disable_debug_keys: Some(true),
      logger_window: Some(!DebugConfig::default().logger_window),
      dev_window_keys: Some(!DebugConfig::default().dev_window_keys),
      dev_console: Some(!DebugConfig::default().dev_console),
      target_fps: Some(30),
      fixed_hz: Some(50),
      resizable: Some(false),
      ui_scale: Some(2.0),
      ui_resolution: Some(UiResolution::Window),
      particle_budget: Some(99),
      ui_cache: Some(false),
      ui_fragments: Some(false),
      ui_retain: Some(false),
    };
    let none = BuilderOverrides::default;
    let overrides = [
      ("title", BuilderOverrides { title, ..none() }),
      (
        "resolution",
        BuilderOverrides {
          resolution,
          ..none()
        },
      ),
      (
        "pixel_art",
        BuilderOverrides {
          pixel_art,
          ..none()
        },
      ),
      (
        "window_size",
        BuilderOverrides {
          window_size,
          ..none()
        },
      ),
      (
        "display_mode",
        BuilderOverrides {
          display_mode,
          ..none()
        },
      ),
      ("vsync", BuilderOverrides { vsync, ..none() }),
      (
        "shadow_quality",
        BuilderOverrides {
          shadow_quality,
          ..none()
        },
      ),
      ("show_fps", BuilderOverrides { show_fps, ..none() }),
      (
        "show_colliders",
        BuilderOverrides {
          show_colliders,
          ..none()
        },
      ),
      (
        "show_velocities",
        BuilderOverrides {
          show_velocities,
          ..none()
        },
      ),
      (
        "show_origins",
        BuilderOverrides {
          show_origins,
          ..none()
        },
      ),
      (
        "background_fps",
        BuilderOverrides {
          background_fps,
          ..none()
        },
      ),
      (
        "background_rendering",
        BuilderOverrides {
          background_rendering,
          ..none()
        },
      ),
      ("icon", BuilderOverrides { icon, ..none() }),
      (
        "tiled_project",
        BuilderOverrides {
          tiled_project,
          ..none()
        },
      ),
      (
        "master_volume",
        BuilderOverrides {
          master_volume,
          ..none()
        },
      ),
      (
        "music_volume",
        BuilderOverrides {
          music_volume,
          ..none()
        },
      ),
      (
        "sfx_volume",
        BuilderOverrides {
          sfx_volume,
          ..none()
        },
      ),
      (
        "ui_volume",
        BuilderOverrides {
          ui_volume,
          ..none()
        },
      ),
      (
        "voice_volume",
        BuilderOverrides {
          voice_volume,
          ..none()
        },
      ),
      (
        "ambience_volume",
        BuilderOverrides {
          ambience_volume,
          ..none()
        },
      ),
      (
        "audio_buffer_frames",
        BuilderOverrides {
          audio_buffer_frames,
          ..none()
        },
      ),
      (
        "show_frame_timing",
        BuilderOverrides {
          show_frame_timing,
          ..none()
        },
      ),
      (
        "enable_profiler",
        BuilderOverrides {
          enable_profiler,
          ..none()
        },
      ),
      (
        "disable_debug_keys",
        BuilderOverrides {
          disable_debug_keys,
          ..none()
        },
      ),
      (
        "logger_window",
        BuilderOverrides {
          logger_window,
          ..none()
        },
      ),
      (
        "dev_window_keys",
        BuilderOverrides {
          dev_window_keys,
          ..none()
        },
      ),
      (
        "dev_console",
        BuilderOverrides {
          dev_console,
          ..none()
        },
      ),
      (
        "target_fps",
        BuilderOverrides {
          target_fps,
          ..none()
        },
      ),
      ("fixed_hz", BuilderOverrides { fixed_hz, ..none() }),
      (
        "resizable",
        BuilderOverrides {
          resizable,
          ..none()
        },
      ),
      ("ui_scale", BuilderOverrides { ui_scale, ..none() }),
      (
        "ui_resolution",
        BuilderOverrides {
          ui_resolution,
          ..none()
        },
      ),
      (
        "particle_budget",
        BuilderOverrides {
          particle_budget,
          ..none()
        },
      ),
      ("ui_cache", BuilderOverrides { ui_cache, ..none() }),
      (
        "ui_fragments",
        BuilderOverrides {
          ui_fragments,
          ..none()
        },
      ),
      (
        "ui_retain",
        BuilderOverrides {
          ui_retain,
          ..none()
        },
      ),
    ];

    let defaults = resolve_settings(&ProjectLayer::default(), &none());
    for (name, builder) in overrides {
      let resolved = resolve_settings(&ProjectLayer::default(), &builder);
      assert_ne!(
        resolved, defaults,
        "`{name}` doesn't reach the resolved settings"
      );
    }
  }
}
