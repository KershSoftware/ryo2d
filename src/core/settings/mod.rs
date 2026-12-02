//! The player's settings.
//!
//! [`Settings`] is the live resource: the volumes, window size, display mode,
//! vsync and FPS counter, plus the game's own typed sections. The settings
//! file, `system.json`, keeps only the kept settings that differ from the
//! game's defaults, so a default changed later reaches every setting the
//! player never touched. Files from older engines convert as they load.

pub(crate) mod apply;
pub(crate) mod file;
pub(crate) mod persist;
mod resource;
pub(crate) mod sections;

pub use persist::SettingsSaveFailed;
pub use resource::Settings;

use crate::core::audio::VolumeKind;
use crate::core::config::DisplayMode;
use crate::core::config::resolve::DEFAULT_RESOLUTION;
use crate::core::lighting::ShadowQuality;

/// The engine's settings, as [`Settings`] holds them and its defaults
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct EngineValues {
  /// In [`VolumeKind::ALL`] order
  pub(crate) volumes: [f32; 6],
  /// The window's size in logical pixels
  pub(crate) window_size: (u32, u32),
  pub(crate) display_mode: DisplayMode,
  pub(crate) vsync: bool,
  pub(crate) show_fps: bool,
  pub(crate) shadow_quality: ShadowQuality,
  /// The player's stick and trigger deadzones; `None` is the game's
  pub(crate) stick_deadzone: Option<f32>,
  pub(crate) trigger_deadzone: Option<f32>,
}

impl Default for EngineValues {
  fn default() -> Self {
    EngineValues {
      volumes: VolumeKind::ALL.map(VolumeKind::default_value),
      window_size: DEFAULT_RESOLUTION,
      display_mode: DisplayMode::Windowed,
      vsync: true,
      show_fps: false,
      shadow_quality: ShadowQuality::default(),
      stick_deadzone: None,
      trigger_deadzone: None,
    }
  }
}

/// Register this module's messages in `world`, for the engine's one list
/// (`engine::register_engine_messages`), which fixes their order.
pub(crate) fn register_messages(world: &mut crate::core::ecs::World) {
  use crate::core::messages::register_message;
  register_message::<SettingsSaveFailed>(world);
}
