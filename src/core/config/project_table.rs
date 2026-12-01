// The project settings: each Ryo.toml key that becomes an engine setting,
// declared once. An entry gives its field and type, its section and key, the
// `RYO_EMBED_*` key `ryo2d build` ships it as (if any), its default (`none`:
// the resolved value is an `Option`, absent unless a layer sets it) and a
// sample unlike the default (in the build under test: the console and the
// dev window keys default on with the developer tools, off without), for the
// tests that check every entry. A doc comment on an entry documents its
// fields.
// `workspace_keys` are the other keys of the known sections, which the
// workspace reads itself, and `env` is `[env]` shipped as JSON.
//
// The crate reads this file in `config/project.rs`, which generates
// `ProjectLayer`, `ResolvedSettings` and `BuilderOverrides` from it, and
// `src/build.rs` includes it to track the embed keys.
project_settings! {
  settings {
    title: String = project.title, embed "RYO_EMBED_TITLE", default DEFAULT_TITLE.to_string(), sample "Sample Title";

    /// The fit or pixel-art resolution, or (when no layer sets one) the main
    /// camera's design area
    resolution: (u32, u32) = system.resolution, embed "RYO_EMBED_RESOLUTION", default DEFAULT_RESOLUTION, sample "1600x900";
    /// Whether `resolution` is a pixel-art target
    pixel_art: bool = system.pixel_art, embed "RYO_EMBED_PIXEL_ART", default false, sample true;
    display_mode: DisplayMode = system.display_mode, embed "RYO_EMBED_DISPLAY_MODE", default DisplayMode::Windowed, sample "borderless_fullscreen";
    vsync: bool = system.vsync, embed "RYO_EMBED_VSYNC", default true, sample false;
    shadow_quality: ShadowQuality = system.shadow_quality, embed "RYO_EMBED_SHADOW_QUALITY", default ShadowQuality::default(), sample "ultra";
    master_volume: f32 = system.master_volume, embed "RYO_EMBED_MASTER_VOLUME", default DEFAULT_MASTER_VOLUME, sample 0.3;
    music_volume: f32 = system.music_volume, embed "RYO_EMBED_MUSIC_VOLUME", default DEFAULT_MUSIC_VOLUME, sample 0.4;
    sfx_volume: f32 = system.sfx_volume, embed "RYO_EMBED_SFX_VOLUME", default DEFAULT_SFX_VOLUME, sample 0.5;
    ui_volume: f32 = system.ui_volume, embed "RYO_EMBED_UI_VOLUME", default DEFAULT_UI_VOLUME, sample 0.6;
    voice_volume: f32 = system.voice_volume, embed "RYO_EMBED_VOICE_VOLUME", default DEFAULT_VOICE_VOLUME, sample 0.7;
    ambience_volume: f32 = system.ambience_volume, embed "RYO_EMBED_AMBIENCE_VOLUME", default DEFAULT_AMBIENCE_VOLUME, sample 0.8;
    /// The audio device's buffer in frames; none (or 0): the device's own
    audio_buffer_frames: u32 = system.audio_buffer_frames, embed "RYO_EMBED_AUDIO_BUFFER_FRAMES", default none, sample 256;
    show_fps: bool = system.show_fps, embed "RYO_EMBED_SHOW_FPS", default DebugConfig::default().show_fps, sample true;
    background_fps: u32 = system.target_background_fps, embed "RYO_EMBED_BACKGROUND_FPS", default 0, sample 15;
    background_rendering: bool = system.background_rendering, embed "RYO_EMBED_BACKGROUND_RENDERING", default true, sample false;

    show_colliders: bool = debug.show_colliders, embed "RYO_EMBED_SHOW_COLLIDERS", default DebugConfig::default().show_colliders, sample true;
    show_velocities: bool = debug.show_velocities, embed "RYO_EMBED_SHOW_VELOCITIES", default DebugConfig::default().show_velocities, sample true;
    show_origins: bool = debug.show_origins, embed "RYO_EMBED_SHOW_ORIGINS", default DebugConfig::default().show_origins, sample true;
    show_frame_timing: bool = debug.show_frame_timing, embed "RYO_EMBED_SHOW_FRAME_TIMING", default DebugConfig::default().show_frame_timing, sample true;
    disable_debug_keys: bool = debug.disable_debug_keys, embed "RYO_EMBED_DISABLE_DEBUG_KEYS", default false, sample true;
    enable_profiler: bool = debug.enable_profiler, embed "RYO_EMBED_ENABLE_PROFILER", default DebugConfig::default().enable_profiler, sample true;
    logger_window: bool = debug.logger_window, embed "RYO_EMBED_LOGGER_WINDOW", default DebugConfig::default().logger_window, sample true;
    dev_window_keys: bool = debug.dev_window_keys, embed "RYO_EMBED_DEV_WINDOW_KEYS", default DebugConfig::default().dev_window_keys, sample !cfg!(dev_tools);
    dev_console: bool = debug.console, embed "RYO_EMBED_CONSOLE", default DebugConfig::default().dev_console, sample !cfg!(dev_tools);

    // Not embedded: a release finds icon.png beside the game
    icon: PathBuf = release.logo, default none, sample "art/logo.png";

    /// The Tiled project's asset path; none (or empty, in Ryo.toml):
    /// `project.tiled-project` at the asset root
    tiled_project: String = tilemap.tiled_project, embed "RYO_EMBED_TILED_PROJECT", default none, sample "maps/game.tiled-project";
  }

  workspace_keys {
    project.name,
    project.version,
    project.description,
    paths.entry_point,
    paths.save_data,
    paths.assets,
    release.portable embed "RYO_EMBED_PORTABLE",
    release.save_folder embed "RYO_EMBED_SAVE_FOLDER",
  }

  env embed "RYO_EMBED_ENV";
}
