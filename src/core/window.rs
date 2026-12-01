//! Window presentation settings and the requests scenes make of the window.

use glam::Vec2;

use crate::core::ecs::{Resource, World};
use crate::core::graphics::ScreenMapping;

pub use crate::core::config::DisplayMode;

/// Pending window configuration change requested by the game.
///
/// Set through `ctx.screen().set_ui_scale`; the window's size and display
/// mode are the player's `Settings`. The engine applies a change after the current update.
#[derive(Resource, Debug, Clone, Default)]
pub struct WindowRequest {
  /// New resolution width (None = no change)
  pub(crate) width: Option<u32>,
  /// New resolution height (None = no change)
  pub(crate) height: Option<u32>,
  /// New display mode (None = no change)
  pub(crate) display_mode: Option<DisplayMode>,
  /// A new UI scale (`None`: no change): `Some(Some(s))` is `s` render
  /// pixels per UI unit, `Some(None)` the automatic scale
  pub ui_scale: Option<Option<f32>>,
}

impl WindowRequest {
  /// Create a new empty window request
  pub fn new() -> Self {
    Self::default()
  }

  /// Check if any change is requested
  pub fn has_changes(&self) -> bool {
    self.width.is_some()
      || self.height.is_some()
      || self.display_mode.is_some()
      || self.ui_scale.is_some()
  }

  /// Clear all pending requests
  pub fn clear(&mut self) {
    self.width = None;
    self.height = None;
    self.display_mode = None;
    self.ui_scale = None;
  }
}

/// What the game can read about its window, kept current by the engine.
///
/// The engine keeps each of these here and nowhere else. Its fields are
/// private: a game reads them through these methods or `ctx.screen()`, and
/// only the engine changes them.
#[derive(Resource, Debug, Clone, Copy, PartialEq)]
pub struct WindowInfo {
  scale_factor: f64,
  display_mode: DisplayMode,
  vsync: bool,
  ui_scale: f32,
}

impl WindowInfo {
  /// The window facts at start-up: scale factor and UI scale 1 until the
  /// window and the UI space say otherwise
  pub(crate) fn new(display_mode: DisplayMode, vsync: bool) -> Self {
    Self {
      scale_factor: 1.0,
      display_mode,
      vsync,
      ui_scale: 1.0,
    }
  }

  /// DPI scale factor: 1.0 on standard displays, 2.0 on HiDPI.
  pub fn scale_factor(&self) -> f64 {
    self.scale_factor
  }

  /// The display mode the window is in (windowed, borderless, fullscreen).
  pub fn display_mode(&self) -> DisplayMode {
    self.display_mode
  }

  /// Whether frames wait for the display, as the renderer was last told.
  pub fn vsync(&self) -> bool {
    self.vsync
  }

  /// Render pixels to a UI unit, as in effect now: the unit a UI scale is
  /// asked for in, whether it was asked for or is the automatic one.
  pub fn ui_scale(&self) -> f32 {
    self.ui_scale
  }

  pub(crate) fn set_scale_factor(&mut self, scale_factor: f64) {
    self.scale_factor = scale_factor;
  }

  pub(crate) fn set_display_mode(&mut self, display_mode: DisplayMode) {
    self.display_mode = display_mode;
  }

  pub(crate) fn set_vsync(&mut self, vsync: bool) {
    self.vsync = vsync;
  }

  pub(crate) fn set_ui_scale(&mut self, ui_scale: f32) {
    self.ui_scale = ui_scale;
  }
}

/// The screen as a scene sees it: `ctx.screen()`.
///
/// ```
/// # use ryo2d::prelude::*;
/// fn on_enter(ctx: &mut SceneContext<'_>) {
///   let (w, h) = ctx.screen().size().into();
///   let _ = (w as f32, h as f32);
///   ctx.screen().set_ui_scale(Some(2.0));
/// }
/// ```
pub struct ScreenView<'a> {
  world: &'a mut World,
}

impl<'a> ScreenView<'a> {
  pub(crate) fn new(world: &'a mut World) -> Self {
    Self { world }
  }

  /// The size of screen space, in the game's own units: the resolution, or
  /// the window in logical pixels when the game is resolution independent.
  pub fn size(&self) -> Vec2 {
    self
      .world
      .get_resource::<ScreenMapping>()
      .map_or(Vec2::ONE, ScreenMapping::screen_size)
  }

  /// The window's DPI scale factor: 1.0 for standard displays, 2.0 for HiDPI.
  pub fn scale_factor(&self) -> f64 {
    self
      .world
      .get_resource::<WindowInfo>()
      .map_or(1.0, WindowInfo::scale_factor)
  }

  /// The current display mode (windowed, borderless, fullscreen).
  pub fn display_mode(&self) -> DisplayMode {
    self
      .world
      .get_resource::<WindowInfo>()
      .map(WindowInfo::display_mode)
      .unwrap_or_default()
  }

  /// Render pixels to a UI unit, as in effect now: the unit
  /// [`set_ui_scale`](Self::set_ui_scale) takes.
  pub fn ui_scale(&self) -> f32 {
    self
      .world
      .get_resource::<WindowInfo>()
      .map_or(1.0, WindowInfo::ui_scale)
  }

  /// Ask for a UI scale in render pixels per UI unit, or `None` for the
  /// automatic scale (UI units equal to screen units at any display scale).
  /// Applied after the frame.
  pub fn set_ui_scale(&mut self, scale: Option<f32>) {
    self.world.resource_mut::<WindowRequest>().ui_scale = Some(scale);
  }
}
