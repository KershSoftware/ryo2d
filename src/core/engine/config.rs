//! The build's configuration.

use crate::core::config::{DisplayMode, ResolvedSettings};
use crate::core::diagnostics::DebugConfig;
use crate::core::graphics::Presentation;

/// The engine's configuration as the build resolved it, never changed
/// after the build
#[derive(Debug, Clone)]
pub struct EngineConfig {
  /// Every project setting as resolved (the engine's defaults, then
  /// Ryo.toml, then the builder): the title, the resolution, the frame
  /// rates, the UI's scale and resolution, the particle budget, ...
  pub settings: ResolvedSettings,
  /// The debug switches the build resolved; the engine keeps its own live
  /// copy, which the function keys, the console and the settings change
  pub debug: DebugConfig,
  /// How the world reaches the window (the resolution is the canvas in
  /// [`Presentation::Fit`] and the target in [`Presentation::PixelArt`])
  pub presentation: Presentation,
  /// The window's first logical size, the player's when the game keeps
  /// it; `None` picks one from the resolution
  pub initial_window_size: Option<(u32, u32)>,
  /// The display mode the window opens in, the player's when the game
  /// keeps it
  pub initial_display_mode: DisplayMode,
  /// Path to window icon (PNG), after the launch's overrides (an icon.png
  /// beside the game). If None, uses embedded Ryo2D logo.
  pub icon_path: Option<std::path::PathBuf>,
}

impl Default for EngineConfig {
  fn default() -> Self {
    EngineConfig {
      settings: ResolvedSettings::defaults(),
      debug: DebugConfig::default(),
      presentation: Presentation::default(),
      initial_window_size: None,
      initial_display_mode: DisplayMode::default(),
      icon_path: None,
    }
  }
}
