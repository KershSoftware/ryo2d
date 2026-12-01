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
    /// The window title
    title: String = project.title, embed "RYO_EMBED_TITLE", default DEFAULT_TITLE.to_string(), sample "Sample Title";

    /// The fit or pixel-art resolution, or (when no layer sets one) the main
    /// camera's design area
    resolution: (u32, u32) = system.resolution, embed "RYO_EMBED_RESOLUTION", default DEFAULT_RESOLUTION, sample "1600x900";
    /// Whether `resolution` is a pixel-art target
    pixel_art: bool = system.pixel_art, embed "RYO_EMBED_PIXEL_ART", default false, sample true;
    /// The window's display mode: windowed, exclusive or borderless
    /// fullscreen (the player's setting starts from it)
    display_mode: DisplayMode = system.display_mode, embed "RYO_EMBED_DISPLAY_MODE", default DisplayMode::Windowed, sample "borderless_fullscreen";
    /// Whether frames wait for the display (the player's setting starts
    /// from it); off, `target_fps` caps them
    vsync: bool = system.vsync, embed "RYO_EMBED_VSYNC", default true, sample false;
    /// How finely lights' shadows are drawn (the player's setting starts
    /// from it)
    shadow_quality: ShadowQuality = system.shadow_quality, embed "RYO_EMBED_SHADOW_QUALITY", default ShadowQuality::default(), sample "ultra";
    /// The master volume, 0 to 1 on the volume curve (the player's setting
    /// starts from it, as with the other volumes)
    master_volume: f32 = system.master_volume, embed "RYO_EMBED_MASTER_VOLUME", default DEFAULT_MASTER_VOLUME, sample 0.3;
    /// The music volume, 0 to 1
    music_volume: f32 = system.music_volume, embed "RYO_EMBED_MUSIC_VOLUME", default DEFAULT_MUSIC_VOLUME, sample 0.4;
    /// The sound effects volume, 0 to 1
    sfx_volume: f32 = system.sfx_volume, embed "RYO_EMBED_SFX_VOLUME", default DEFAULT_SFX_VOLUME, sample 0.5;
    /// The interface sounds volume, 0 to 1
    ui_volume: f32 = system.ui_volume, embed "RYO_EMBED_UI_VOLUME", default DEFAULT_UI_VOLUME, sample 0.6;
    /// The dialogue volume, 0 to 1
    voice_volume: f32 = system.voice_volume, embed "RYO_EMBED_VOICE_VOLUME", default DEFAULT_VOICE_VOLUME, sample 0.7;
    /// The ambience volume, 0 to 1
    ambience_volume: f32 = system.ambience_volume, embed "RYO_EMBED_AMBIENCE_VOLUME", default DEFAULT_AMBIENCE_VOLUME, sample 0.8;
    /// The audio device's buffer in frames; none (or 0): the device's own
    audio_buffer_frames: u32 = system.audio_buffer_frames, embed "RYO_EMBED_AUDIO_BUFFER_FRAMES", default none, sample 256;
    /// Whether the FPS counter shows (the player's setting starts from it)
    show_fps: bool = system.show_fps, embed "RYO_EMBED_SHOW_FPS", default DebugConfig::default().show_fps, sample true;
    /// The frame rate while the window is unfocused; 0: `target_fps`
    background_fps: u32 = system.target_background_fps, embed "RYO_EMBED_BACKGROUND_FPS", default 0, sample 15;
    /// Whether the game keeps drawing while the window is unfocused (it
    /// keeps running either way)
    background_rendering: bool = system.background_rendering, embed "RYO_EMBED_BACKGROUND_RENDERING", default true, sample false;
    /// The frame rate cap while vsync is off
    target_fps: u32 = system.target_fps, embed "RYO_EMBED_TARGET_FPS", default 60, sample 144;
    /// Fixed updates per second (the fixed timestep is `1 / fixed_hz`), at
    /// least 1
    fixed_hz: u32 = system.fixed_hz, embed "RYO_EMBED_FIXED_HZ", default 60, sample 120;
    /// Whether the player can resize the window
    resizable: bool = system.resizable, embed "RYO_EMBED_RESIZABLE", default true, sample false;
    /// Render pixels per UI unit, a positive number; none: automatic, UI
    /// units equal to screen units at any display scale
    ui_scale: f32 = system.ui_scale, embed "RYO_EMBED_UI_SCALE", default none, sample 1.5;
    /// What resolution the UI image has: the render size, or the window's
    /// pixels also in pixel-art mode
    ui_resolution: UiResolution = system.ui_resolution, embed "RYO_EMBED_UI_RESOLUTION", default UiResolution::Render, sample "window";
    /// The most particles alive at once, over every emitter
    particle_budget: u32 = system.particle_budget, embed "RYO_EMBED_PARTICLE_BUDGET", default DEFAULT_PARTICLE_BUDGET, sample 1234;

    /// Whether collider outlines are drawn (a developer tool)
    show_colliders: bool = debug.show_colliders, embed "RYO_EMBED_SHOW_COLLIDERS", default DebugConfig::default().show_colliders, sample true;
    /// Whether physics bodies' velocities are drawn (a developer tool)
    show_velocities: bool = debug.show_velocities, embed "RYO_EMBED_SHOW_VELOCITIES", default DebugConfig::default().show_velocities, sample true;
    /// Whether entities' origins are drawn (a developer tool)
    show_origins: bool = debug.show_origins, embed "RYO_EMBED_SHOW_ORIGINS", default DebugConfig::default().show_origins, sample true;
    /// Whether the frame timing overlay shows (a developer tool)
    show_frame_timing: bool = debug.show_frame_timing, embed "RYO_EMBED_SHOW_FRAME_TIMING", default DebugConfig::default().show_frame_timing, sample true;
    /// Whether the F1-F5 debug keys do nothing (read once, at start)
    disable_debug_keys: bool = debug.disable_debug_keys, embed "RYO_EMBED_DISABLE_DEBUG_KEYS", default false, sample true;
    /// Whether profiler scopes are on from the start (a developer tool)
    enable_profiler: bool = debug.enable_profiler, embed "RYO_EMBED_ENABLE_PROFILER", default DebugConfig::default().enable_profiler, sample true;
    /// Whether the logger window opens at start (a developer tool)
    logger_window: bool = debug.logger_window, embed "RYO_EMBED_LOGGER_WINDOW", default DebugConfig::default().logger_window, sample true;
    /// Whether F9, F10 and F12 open the developer windows (a developer
    /// tool)
    dev_window_keys: bool = debug.dev_window_keys, embed "RYO_EMBED_DEV_WINDOW_KEYS", default DebugConfig::default().dev_window_keys, sample !cfg!(dev_tools);
    /// Whether the backquote key opens the developer console (a developer
    /// tool)
    dev_console: bool = debug.console, embed "RYO_EMBED_CONSOLE", default DebugConfig::default().dev_console, sample !cfg!(dev_tools);
    /// Whether UI node trees replay their unchanged subtrees (off: built
    /// every frame, the same output, slower; for chasing a UI bug)
    ui_cache: bool = debug.ui_cache, embed "RYO_EMBED_UI_CACHE", default DebugConfig::default().ui_cache, sample false;
    /// Whether UI node trees keep unchanged subtrees' layout and output
    /// between frames (off: the same output, slower)
    ui_fragments: bool = debug.ui_fragments, embed "RYO_EMBED_UI_FRAGMENTS", default DebugConfig::default().ui_fragments, sample false;
    /// Whether the renderer keeps the UI image while the UI is unchanged
    /// (off: the same pixels, slower)
    ui_retain: bool = debug.ui_retain, embed "RYO_EMBED_UI_RETAIN", default DebugConfig::default().ui_retain, sample false;

    // Not embedded: a release finds icon.png beside the game
    /// The window icon, a PNG; none: the Ryo2D logo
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
