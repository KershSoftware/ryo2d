//! The window: winit events in, window and cursor requests out, dev windows,
//! and frames while the window is unfocused.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;
use web_time::Instant;

use winit::application::ApplicationHandler;
use winit::event::{ElementState, Ime, TouchPhase, WindowEvent};
use winit::event_loop::ActiveEventLoop;
#[cfg(target_arch = "wasm32")]
use winit::event_loop::EventLoopProxy;
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::{CustomCursor, Window, WindowAttributes, WindowId};

#[cfg(target_arch = "wasm32")]
use super::WebStartup;
use super::frame::should_pace_frames;
use super::{Engine, EngineEvent, FrameOutcome, GpuState, SceneHost};
use crate::core::audio::AudioEngine;
use crate::core::config::DisplayMode;
#[cfg(dev_tools)]
use crate::core::cursor::CursorStyle;
use crate::core::cursor::{CursorRequest, CursorResolver, CursorShape};
use crate::core::error::EngineError;
use crate::core::graphics::WgpuRenderer;
use crate::core::graphics::renderer::RendererSettings;
use crate::core::graphics::screen::initial_window_size;
use crate::core::input::{Input, InputEvent};
use crate::core::render::RenderPipeline;
use crate::core::settings::Settings;
use crate::core::window::{WindowInfo, WindowRequest};

/// The window, and what the window loop keeps about it
pub(super) struct WindowState {
  /// The game window, there once it is made: natively with the GPU, on
  /// the web in `resumed`, before the GPU arrives (`gpu_arrived` finishes
  /// the set-up with it)
  pub(super) handle: Option<Arc<Window>>,
  /// The game window has the focus
  pub(super) focused: bool,
  /// The game window is to go borderless fullscreen and back, applied in
  /// `about_to_wait`
  pub(super) toggle_borderless: bool,
  /// The game window is hidden (covered, on another space, minimised):
  /// frames run but are not drawn
  pub(super) occluded: bool,
  /// The surface is to be configured again before the next draw
  pub(super) needs_reconfigure: bool,
  /// Delivers the web's asynchronous GPU setup and save store to the event loop
  #[cfg(target_arch = "wasm32")]
  pub(super) proxy: Option<EventLoopProxy<EngineEvent>>,
  /// The first scene waits for both
  #[cfg(target_arch = "wasm32")]
  pub(super) startup: WebStartup,
  pub(super) last_size: (u32, u32),
  /// The window has a zero side: frames run but nothing is drawn
  pub(super) minimized: bool,
  /// Run the frame's logic but do not draw it (an unfocused window with
  /// background rendering off)
  pub(super) skip_present: bool,
}

/// Which cursor the window shows, and how it is applied
pub(super) struct CursorState {
  /// The console's cursor override this frame (`None` = no opinion); the
  /// console itself is the world's `Console`
  #[cfg(dev_tools)]
  pub(super) console: Option<CursorStyle>,
  /// Which cursor the window shows: the console's override, else the game's
  pub(super) resolver: CursorResolver,
  /// The left button was released: show the cursor again (macOS applies a
  /// new icon lazily)
  pub(super) refresh: bool,
  pub(super) custom_cache: HashMap<String, CustomCursor>,
  pub(super) locked: bool,
}

/// The developer windows (native, a build with the tools; the profiler's
/// with its feature): each is a window and GPU surface of its own
#[cfg(all(dev_tools, not(target_arch = "wasm32")))]
pub(super) struct DevWindows {
  #[cfg(feature = "profiler")]
  pub(super) profiler: Option<crate::core::windows::profiler_window::ProfilerWindow>,
  pub(super) logger: Option<crate::core::windows::logger_window::LoggerWindow>,
  #[cfg(feature = "profiler")]
  pub(super) profiler_focused: bool,
  pub(super) logger_focused: bool,
  #[cfg(feature = "profiler")]
  pub(super) open_profiler: bool,
  pub(super) open_logger: bool,
}

/// Cursor grab mode and visibility for a focus change, or `None` when the
/// cursor isn't locked and nothing changes.
fn cursor_grab_for_focus(
  cursor_locked: bool,
  focused: bool,
) -> Option<(winit::window::CursorGrabMode, bool)> {
  use winit::window::CursorGrabMode;
  if !cursor_locked {
    return None;
  }
  if focused {
    // Regained focus: re-lock cursor
    Some((CursorGrabMode::Confined, false))
  } else {
    // Lost focus: release cursor so user can interact with other windows
    Some((CursorGrabMode::None, true))
  }
}

/// The display mode a window in `fullscreen` (`Window::fullscreen`) is in
fn display_mode_of(fullscreen: Option<&winit::window::Fullscreen>) -> DisplayMode {
  match fullscreen {
    None => DisplayMode::Windowed,
    Some(winit::window::Fullscreen::Borderless(_)) => DisplayMode::BorderlessFullscreen,
    Some(winit::window::Fullscreen::Exclusive(_)) => DisplayMode::ExclusiveFullscreen,
  }
}

/// One change a window request makes to the window
#[derive(Debug, Clone, Copy, PartialEq)]
enum WindowStep {
  Mode(DisplayMode),
  /// The inner size in physical pixels
  Size(u32, u32),
}

/// The changes `request` makes to the window, in the order to make them: a
/// return to a window before the size, so the size lands on the window, and
/// fullscreen after it, so fullscreen covers the screen (on Windows the last
/// resize wins, a fullscreen window's too)
fn window_steps(request: &WindowRequest) -> [Option<WindowStep>; 2] {
  let mode = request.display_mode.map(WindowStep::Mode);
  let size = request
    .width
    .zip(request.height)
    .map(|(width, height)| WindowStep::Size(width, height));
  if request.display_mode == Some(DisplayMode::Windowed) {
    [mode, size]
  } else {
    [size, mode]
  }
}

/// Whether `event` is a gesture of the player's that browsers let a page
/// start sound in, for the web's audio unlock: a key pressed, a mouse button,
/// or a touch lifted
fn is_user_gesture(event: &WindowEvent) -> bool {
  match event {
    WindowEvent::KeyboardInput { event, .. } => key_is_gesture(event.state, event.physical_key),
    WindowEvent::MouseInput { .. } => true,
    WindowEvent::Touch(touch) => touch_is_gesture(touch.phase),
    _ => false,
  }
}

/// A key pressed, but Escape: browsers do not count it as the player's
fn key_is_gesture(state: ElementState, key: PhysicalKey) -> bool {
  state == ElementState::Pressed && key != PhysicalKey::Code(KeyCode::Escape)
}

/// A touch lifted: browsers do not count its start as the player's
fn touch_is_gesture(phase: TouchPhase) -> bool {
  phase == TouchPhase::Ended
}

/// The platform's inability to confine the cursor was warned about
static CONFINE_WARNED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Whether a frame is drawn: not while the window is hidden, nor while the
/// engine is throttled in the background without background rendering
fn should_present(occluded: bool, throttled: bool, background_rendering: bool) -> bool {
  !occluded && !(throttled && !background_rendering)
}

/// The monitor's native mode for exclusive fullscreen: the largest, at its
/// fastest refresh. `size_refresh` gives a mode's size and refresh rate (mHz).
fn native_mode<T>(
  modes: impl Iterator<Item = T>,
  size_refresh: impl Fn(&T) -> ((u32, u32), u32),
) -> Option<T> {
  modes.max_by_key(|mode| {
    let ((width, height), refresh) = size_refresh(mode);
    (u64::from(width) * u64::from(height), refresh)
  })
}

/// A video mode's size and refresh rate (mHz), for [`native_mode`]
fn mode_size_refresh(mode: &winit::monitor::VideoModeHandle) -> ((u32, u32), u32) {
  let size = mode.size();
  ((size.width, size.height), mode.refresh_rate_millihertz())
}

/// Why a frame ran long: only a steady frame of a visible, focused window
/// says the game cannot keep up
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(not(debug_assertions), allow(dead_code))]
enum FrameKind {
  /// The first frames build the GPU pipelines and upload the first assets
  Startup,
  /// A scene was entered: it loaded its assets
  SceneLoad,
  /// The window is hidden or unfocused: the system decides when it draws
  Background,
  Steady,
}

/// The kind of frame number `frame` (from 0) is
#[cfg_attr(not(debug_assertions), allow(dead_code))]
fn frame_kind(frame: u64, scene_entered: bool, visible_and_focused: bool) -> FrameKind {
  if frame < 2 {
    FrameKind::Startup
  } else if scene_entered {
    FrameKind::SceneLoad
  } else if !visible_and_focused {
    FrameKind::Background
  } else {
    FrameKind::Steady
  }
}

/// The dev windows: standalone native windows of a build with the tools
/// (the logger's, and the profiler's with its feature). Each call has a
/// counterpart below that does nothing, for a build without them and the web.
#[cfg(all(dev_tools, not(target_arch = "wasm32")))]
impl Engine {
  /// Closes the profiler window (its X button, through `CloseRequested`) and
  /// clears its focus flag; the window's drop removes its sink.
  #[cfg(feature = "profiler")]
  pub(super) fn close_profiler_window(&mut self) {
    self.dev_windows.profiler = None;
    self.dev_windows.profiler_focused = false;
  }

  /// Closes the logger window and clears its focus flag.
  pub(super) fn close_logger_window(&mut self) {
    self.dev_windows.logger = None;
    self.dev_windows.logger_focused = false;
  }

  /// The dev windows the run opens at start: the profiler for `ryo2d dev
  /// --profiler`, the logger for `[debug] logger_window`
  fn open_dev_windows_at_start(&mut self, event_loop: &ActiveEventLoop) {
    let Some(GpuState { renderer, .. }) = &self.gpu else {
      return;
    };
    let (Some(instance), Some(adapter)) = (renderer.instance(), renderer.adapter()) else {
      return;
    };
    #[cfg(feature = "profiler")]
    if std::env::var("RYO_PROFILER_AUTO_OPEN").is_ok() {
      self.dev_windows.profiler = crate::core::windows::profiler_window::ProfilerWindow::new(
        event_loop,
        renderer.device_arc(),
        renderer.queue_arc(),
        instance,
        adapter,
        self.debug.enable_profiler,
      );
    }
    if self.debug.logger_window {
      self.dev_windows.logger = crate::core::windows::logger_window::LoggerWindow::new(
        event_loop,
        renderer.device_arc(),
        renderer.queue_arc(),
        instance,
        adapter,
        self.run.log_scope,
      );
    }
  }

  /// Opens the windows F9 and F10 asked for. The requests are used up
  /// whether or not a window can open, so they are not retried every frame
  fn open_pending_dev_windows(&mut self, event_loop: &ActiveEventLoop) {
    #[cfg(feature = "profiler")]
    let profiler = std::mem::take(&mut self.dev_windows.open_profiler);
    let logger = std::mem::take(&mut self.dev_windows.open_logger);
    let Some(GpuState { renderer, .. }) = &self.gpu else {
      return;
    };
    let (Some(instance), Some(adapter)) = (renderer.instance(), renderer.adapter()) else {
      return;
    };
    #[cfg(feature = "profiler")]
    if profiler && self.dev_windows.profiler.is_none() {
      // Opening turns scopes on, even when enable_profiler wasn't set
      self.dev_windows.profiler = crate::core::windows::profiler_window::ProfilerWindow::new(
        event_loop,
        renderer.device_arc(),
        renderer.queue_arc(),
        instance,
        adapter,
        self.debug.enable_profiler,
      );
    }
    if logger && self.dev_windows.logger.is_none() {
      self.dev_windows.logger = crate::core::windows::logger_window::LoggerWindow::new(
        event_loop,
        renderer.device_arc(),
        renderer.queue_arc(),
        instance,
        adapter,
        self.run.log_scope,
      );
    }
  }

  /// Handles `event` when it is a dev window's: whether it was
  fn dev_window_event(&mut self, window_id: WindowId, event: &WindowEvent) -> bool {
    #[cfg(feature = "profiler")]
    if let Some(profiler) = &mut self.dev_windows.profiler
      && window_id == profiler.window_id()
    {
      match event {
        WindowEvent::CloseRequested => self.close_profiler_window(),
        WindowEvent::RedrawRequested => profiler.render(),
        WindowEvent::Focused(focused) => self.dev_windows.profiler_focused = *focused,
        _ => {
          profiler.handle_event(event);
        }
      }
      return true;
    }

    if let Some(logger) = &mut self.dev_windows.logger
      && window_id == logger.window_id()
    {
      match event {
        WindowEvent::CloseRequested => self.close_logger_window(),
        WindowEvent::RedrawRequested => logger.render(),
        WindowEvent::Focused(focused) => self.dev_windows.logger_focused = *focused,
        _ => {
          logger.handle_event(event);
        }
      }
      return true;
    }
    false
  }

  /// A game frame begins: the profiler window counts its time
  fn dev_windows_frame_start(&mut self) {
    #[cfg(feature = "profiler")]
    if let Some(profiler) = &mut self.dev_windows.profiler {
      profiler.track_frame_time();
    }
  }

  /// Draws the open dev windows (each throttles itself)
  fn render_dev_windows(&mut self) {
    #[cfg(feature = "profiler")]
    if let Some(profiler) = &mut self.dev_windows.profiler {
      profiler.render();
    }
    if let Some(logger) = &mut self.dev_windows.logger {
      logger.render();
    }
  }

  /// Whether a dev window has the focus
  fn dev_window_focused(&self) -> bool {
    #[cfg(feature = "profiler")]
    if self.dev_windows.profiler_focused {
      return true;
    }
    self.dev_windows.logger_focused
  }

  /// A focused dev window gets no redraw events of its own: ask for one
  fn redraw_focused_dev_windows(&self) {
    #[cfg(feature = "profiler")]
    if self.dev_windows.profiler_focused
      && let Some(profiler) = &self.dev_windows.profiler
    {
      profiler.request_redraw();
    }
    if self.dev_windows.logger_focused
      && let Some(logger) = &self.dev_windows.logger
    {
      logger.request_redraw();
    }
  }
}

/// No dev windows: a build without the tools, or the web
#[cfg(not(all(dev_tools, not(target_arch = "wasm32"))))]
impl Engine {
  fn open_dev_windows_at_start(&mut self, _event_loop: &ActiveEventLoop) {}

  fn open_pending_dev_windows(&mut self, _event_loop: &ActiveEventLoop) {}

  fn dev_window_event(&mut self, _window_id: WindowId, _event: &WindowEvent) -> bool {
    false
  }

  fn dev_windows_frame_start(&mut self) {}

  fn render_dev_windows(&mut self) {}

  fn dev_window_focused(&self) -> bool {
    false
  }

  fn redraw_focused_dev_windows(&self) {}
}

impl Engine {
  /// Show the window and start the engine on its new renderer (native at
  /// once, the web when its async GPU setup arrives).
  fn finish_gpu_setup(
    &mut self,
    event_loop: &ActiveEventLoop,
    window: Arc<winit::window::Window>,
    mut renderer: WgpuRenderer,
  ) {
    // Present a first frame before showing the window, to avoid a white flash
    let _ = renderer.render_blank_frame(&mut RenderPipeline::default_2d());
    window.set_visible(true);

    let scale_factor = window.scale_factor();
    self.window.handle = Some(window);
    self.cursor.resolver.window_reset();
    self.init_gpu(renderer, scale_factor);
    // The first scene removed one of the engine's resources
    if self.has_failed() {
      event_loop.exit();
      return;
    }
    self.open_dev_windows_at_start(event_loop);
  }

  /// The web's GPU set-up arrived: start the engine on it, or stop
  fn gpu_arrived(
    &mut self,
    event_loop: &ActiveEventLoop,
    gpu: Result<WgpuRenderer, crate::core::graphics::GpuError>,
  ) {
    match gpu {
      Ok(renderer) => {
        if let Some(window) = self.window.handle.clone() {
          let size = window.inner_size();
          self.finish_gpu_setup(event_loop, window, renderer);
          // The page sized the canvas while the GPU was on its way
          if size.width > 0 && size.height > 0 && !self.has_failed() {
            self.resize_window(size.width, size.height);
          }
        }
      }
      Err(error) => {
        self.fail(error.into());
        event_loop.exit();
      }
    }
  }

  fn renderer_settings(&self) -> RendererSettings {
    RendererSettings {
      presentation: self.config.presentation,
      vsync: Some(self.world.resource::<WindowInfo>().vsync()),
    }
  }

  /// Apply a requested UI scale (`None`: the automatic scale).
  fn apply_ui_scale(&mut self, scale: Option<f32>) {
    self.ui.requested_scale = scale;
    self.refresh_ui_space();
  }

  /// Apply the window requests that still make sense without a window: UI
  /// scale, and a vsync setting (which an offscreen renderer ignores).
  /// Resolution and display mode requests are ignored.
  #[cfg(not(target_arch = "wasm32"))]
  pub(crate) fn apply_headless_requests(&mut self) {
    let request = std::mem::take(&mut *self.world.resource_mut::<WindowRequest>());
    if let Some(scale) = request.ui_scale {
      self.apply_ui_scale(scale);
    }
    self.apply_pending_vsync();
  }

  /// Turn vsync on or off as the settings last asked: the renderer is told,
  /// then `WindowInfo`
  fn apply_pending_vsync(&mut self) {
    let Some(vsync) = self.player_settings.pending_vsync.take() else {
      return;
    };
    if let Some(GpuState { renderer, .. }) = &mut self.gpu {
      renderer.set_vsync(vsync);
    }
    self.world.resource_mut::<WindowInfo>().set_vsync(vsync);
  }

  /// Apply pending window configuration changes from the game, the display
  /// mode and the size in `window_steps`' order
  fn apply_window_request(&mut self, window: &Arc<Window>, request: WindowRequest) {
    for step in window_steps(&request).into_iter().flatten() {
      match step {
        WindowStep::Mode(mode) => self.apply_display_mode(window, mode),
        // A resolution request sizes the window; the game's resolution stays
        WindowStep::Size(width, height) => {
          let new_size = winit::dpi::PhysicalSize::new(width, height);
          if let Some(actual_size) = window.request_inner_size(new_size) {
            self.window.last_size = (actual_size.width, actual_size.height);
          }
        }
      }
    }

    if let Some(scale) = request.ui_scale {
      self.apply_ui_scale(scale);
    }
  }

  /// Put the window in `mode`
  fn apply_display_mode(&mut self, window: &Arc<Window>, mode: DisplayMode) {
    match mode {
      DisplayMode::Windowed => {
        window.set_fullscreen(None);
        window.set_decorations(true);
      }
      DisplayMode::ExclusiveFullscreen => {
        // The current monitor's native resolution
        if let Some(monitor) = window.current_monitor()
          && let Some(video_mode) = native_mode(monitor.video_modes(), mode_size_refresh)
        {
          window.set_fullscreen(Some(winit::window::Fullscreen::Exclusive(video_mode)));
        }
      }
      DisplayMode::BorderlessFullscreen => {
        // Clear maximized first (see the F5 toggle below)
        window.set_maximized(false);
        window.set_fullscreen(Some(winit::window::Fullscreen::Borderless(
          window.current_monitor(),
        )));
      }
    }
    self.set_display_mode(mode);
    self.window.needs_reconfigure = true;
  }

  /// The window as the OS left it (a resize, a fullscreen toggle of the
  /// OS's), into `Settings` as already applied, so nothing is asked of the
  /// window again: its display mode, and while windowed its logical size
  pub(super) fn follow_os_window(&mut self, mode: DisplayMode, logical_size: Option<(u32, u32)>) {
    if mode != self.world.resource::<WindowInfo>().display_mode() {
      self.set_display_mode(mode);
    }
    if mode == DisplayMode::Windowed
      && let Some((width, height)) = logical_size
    {
      if let Some(mut settings) = self.world.get_resource_mut::<Settings>()
        && settings.window_size() != (width, height)
      {
        settings.set_window_size(width, height);
      }
      if let Some(settings) = self.world.get_resource::<Settings>() {
        self.player_settings.applied.values.window_size = settings.window_size();
      }
    }
  }

  /// The window is now in `mode` (the game's request, F5 or the OS):
  /// `WindowInfo` and `Settings` follow, the last as already applied
  fn set_display_mode(&mut self, mode: DisplayMode) {
    self
      .world
      .resource_mut::<WindowInfo>()
      .set_display_mode(mode);
    if let Some(mut settings) = self.world.get_resource_mut::<Settings>()
      && settings.display_mode() != mode
    {
      settings.set_display_mode(mode);
    }
    self.player_settings.applied.values.display_mode = mode;
  }

  /// Show a cursor: a system icon, or a sprite's (made once, then cached).
  fn apply_cursor_shape(
    &mut self,
    window: &Arc<Window>,
    event_loop: &ActiveEventLoop,
    shape: CursorShape,
  ) {
    match shape {
      CursorShape::Style(style) => window.set_cursor(winit::window::Cursor::Icon(style.to_winit())),
      CursorShape::Custom(custom_data) => {
        if let Some(cached) = self.cursor.custom_cache.get(&custom_data.id) {
          window.set_cursor(cached.clone());
        } else {
          match winit::window::CustomCursor::from_rgba(
            custom_data.rgba.clone(),
            custom_data.width,
            custom_data.height,
            custom_data.hotspot_x,
            custom_data.hotspot_y,
          ) {
            Ok(source) => {
              let cursor = event_loop.create_custom_cursor(source);
              window.set_cursor(cursor.clone());
              self
                .cursor
                .custom_cache
                .insert(custom_data.id.clone(), cursor);
            }
            Err(e) => {
              log::warn!("Failed to create custom cursor: {:?}", e);
              // Not the console's icon left behind: the default, once
              window.set_cursor(winit::window::Cursor::Icon(
                crate::core::cursor::CursorStyle::Default.to_winit(),
              ));
              self.cursor.resolver.fell_back();
            }
          }
        }
      }
    }
  }

  /// Apply the rest of the game's cursor requests: visibility, lock, confine.
  fn apply_cursor_request(&mut self, window: &Arc<Window>, request: CursorRequest) {
    use winit::window::CursorGrabMode;

    if let Some(visible) = request.visible {
      window.set_cursor_visible(visible);
    }

    // Lock (FPS-style: confined and hidden, raw motion via DeviceEvent)
    if let Some(locked) = request.locked {
      if locked {
        // Confined (ClipCursor on Windows) reliably keeps the cursor off other
        // monitors; raw deltas arrive whatever the grab mode
        let _ = window.set_cursor_grab(CursorGrabMode::Confined);
        window.set_cursor_visible(false);
        self.cursor.locked = true;
      } else {
        let _ = window.set_cursor_grab(CursorGrabMode::None);
        window.set_cursor_visible(true);
        self.cursor.locked = false;
      }
    } else if let Some(confined) = request.confined {
      self.set_cursor_confined(window, confined);
    }
  }

  /// Keep the cursor inside the window, or free it. Where the platform
  /// cannot confine a cursor (macOS, the web) it stays free, warned once.
  fn set_cursor_confined(&mut self, window: &Window, confined: bool) {
    use winit::window::CursorGrabMode;
    if confined
      && crate::core::cursor::confinement_supported()
      && window.set_cursor_grab(CursorGrabMode::Confined).is_ok()
    {
      return;
    }
    let _ = window.set_cursor_grab(CursorGrabMode::None);
    if confined && !CONFINE_WARNED.swap(true, std::sync::atomic::Ordering::Relaxed) {
      log::warn!("This platform cannot confine the cursor; it stays free");
    }
  }

  /// Load a window icon from a file path or use the embedded default logo.
  fn load_window_icon(icon_path: Option<&std::path::Path>) -> Option<winit::window::Icon> {
    if let Some(path) = icon_path {
      if let Ok(img) = image::open(path) {
        let rgba = img.into_rgba8();
        let (width, height) = rgba.dimensions();
        return winit::window::Icon::from_rgba(rgba.into_raw(), width, height).ok();
      }
      log::warn!("Failed to load custom icon from {:?}, using default", path);
    }

    let logo_bytes = include_bytes!("../../assets/logo.png");
    let img = image::load_from_memory(logo_bytes).ok()?;
    let rgba = img.into_rgba8();
    let (width, height) = rgba.dimensions();
    winit::window::Icon::from_rgba(rgba.into_raw(), width, height).ok()
  }

  /// Bookkeeping after a frame: the slow-frame warning, the once-a-second
  /// log line. The frame published its own timings (`publish_frame_cost`);
  /// the warning measures from `frame_start` here, waits and dev windows
  /// included.
  fn after_frame(&mut self, frame_start: Instant) {
    let elapsed = frame_start.elapsed();

    let frame = self.diagnostics.frames_run;
    self.diagnostics.frames_run += 1;
    let entries = self
      .world
      .get_non_send::<SceneHost>()
      .map_or(self.diagnostics.last_scene_entries, |host| {
        host.scenes.entries()
      });
    let scene_entered = entries != self.diagnostics.last_scene_entries;
    self.diagnostics.last_scene_entries = entries;

    // A frame over 33 ms (under 30 fps) warns only in steady play; startup,
    // scene loads and a hidden or unfocused window are expected to run long.
    // The warning is held a moment: a window macOS is hiding stalls its last
    // frame before it says so.
    #[cfg(debug_assertions)]
    {
      let now = Instant::now();
      if let Some(warning) = self.diagnostics.slow_frame.due(now) {
        log::warn!("{warning}");
      }
      let total_ms = elapsed.as_secs_f64() * 1000.0;
      if total_ms > 33.0 {
        let visible_and_focused = self.window.focused && !self.window.occluded;
        match frame_kind(frame, scene_entered, visible_and_focused) {
          FrameKind::Steady => {
            let warning = format!(
              "SLOW FRAME - Total: {:.1}ms | Update: {:.1}ms | Render: {:.1}ms | Present: {:.1}ms",
              total_ms,
              self.diagnostics.timings.update.as_secs_f64() * 1000.0,
              self.diagnostics.timings.render.as_secs_f64() * 1000.0,
              self.diagnostics.timings.present.as_secs_f64() * 1000.0,
            );
            if let Some(earlier) = self.diagnostics.slow_frame.hold(now, warning) {
              log::warn!("{earlier}");
            }
          }
          FrameKind::Startup => {
            log::debug!("Startup frame took {:.1}ms", total_ms)
          }
          FrameKind::SceneLoad => {
            log::debug!("Scene load frame took {:.1}ms", total_ms)
          }
          FrameKind::Background => {}
        }
      }
    }
    #[cfg(not(debug_assertions))]
    let _ = (frame, scene_entered, elapsed);

    if self.diagnostics.last_fps_log.elapsed() >= Duration::from_secs(1) {
      self.diagnostics.last_fps_log = Instant::now();
      if self.debug.show_frame_timing {
        log::debug!(
          "FPS: {:.0} | Update: {:.2}ms | Render: {:.2}ms | Present: {:.2}ms | Total: {:.2}ms",
          self.diagnostics.smoothed_timings.fps,
          self.diagnostics.timings.update.as_secs_f64() * 1000.0,
          self.diagnostics.timings.render.as_secs_f64() * 1000.0,
          self.diagnostics.timings.present.as_secs_f64() * 1000.0,
          self.diagnostics.timings.total.as_secs_f64() * 1000.0,
        );
      }
    }
  }

  /// The game window gained or lost focus
  pub(crate) fn game_focus_changed(&mut self, focused: bool) {
    self.window.focused = focused;
    if !focused {
      self.drop_hidden_slow_frame();
      // Cmd+Tab or Alt+Tab press a modifier here and release it elsewhere
      self.world.resource_mut::<Input>().forget_held_keys();
      self.stop_every_rumble();
    }
  }

  /// The window just hid or lost focus: a slow frame still held was the
  /// system holding the window's last frame, not the game
  fn drop_hidden_slow_frame(&mut self) {
    if self.diagnostics.slow_frame.window_hidden() {
      log::debug!("A slow frame was the window being hidden");
    }
  }

  /// A frame while the game window is unfocused (no redraw events arrive).
  ///
  /// `throttle` (no window of ours has focus) caps the rate to the background
  /// FPS and draws only with `background_rendering`. Otherwise a dev window
  /// has focus: draw at full rate and refresh the dev windows.
  fn unfocused_tick(&mut self, event_loop: &ActiveEventLoop, throttle: bool) {
    let frame_start = Instant::now();
    if !throttle {
      self.dev_windows_frame_start();
      #[cfg(feature = "profiler")]
      crate::core::profiler::new_frame();
    }

    self.window.skip_present = !should_present(
      self.window.occluded,
      throttle,
      self.config.settings.background_rendering,
    );
    let outcome = self.frame(None);
    self.window.skip_present = false;
    if self.ends_run(outcome) {
      event_loop.exit();
      return;
    }
    self.after_frame(frame_start);

    let fps = if throttle && self.config.settings.background_fps > 0 {
      self.config.settings.background_fps
    } else {
      self.config.settings.target_fps
    };
    let target = Duration::from_secs_f64(1.0 / f64::from(fps.max(1)));
    let elapsed = frame_start.elapsed();
    // The browser paces frames, and the web cannot sleep
    if elapsed < target && !cfg!(target_arch = "wasm32") {
      std::thread::sleep(target - elapsed);
    }

    if !throttle {
      // After the sleep, so the profiler reads the whole frame's duration
      self.render_dev_windows();
    }
  }
}

impl ApplicationHandler<EngineEvent> for Engine {
  fn resumed(&mut self, event_loop: &ActiveEventLoop) {
    // The web can resume a page that already has its canvas
    if self.window.handle.is_some() {
      return;
    }
    let (width, height) = initial_window_size(
      self.config.presentation,
      self.config.settings.resolution,
      self.config.initial_window_size,
    );

    let display_mode = self.world.resource::<WindowInfo>().display_mode();
    // Hidden until the first frame is presented, to avoid a white flash
    let window_attrs = WindowAttributes::default()
      .with_title(&self.config.settings.title)
      .with_inner_size(winit::dpi::LogicalSize::new(width, height))
      .with_resizable(self.config.settings.resizable)
      .with_decorations(display_mode != DisplayMode::BorderlessFullscreen)
      .with_visible(false);
    // On the web the window is a canvas appended to the page, sized by the
    // page's CSS rather than an inline size
    #[cfg(target_arch = "wasm32")]
    let window_attrs = {
      use winit::platform::web::WindowAttributesExtWebSys;
      let mut window_attrs = window_attrs.with_append(true).with_prevent_default(true);
      window_attrs.inner_size = None;
      window_attrs
    };

    let window = match event_loop.create_window(window_attrs) {
      Ok(window) => Arc::new(window),
      Err(error) => {
        self.fail(EngineError::Window(error));
        event_loop.exit();
        return;
      }
    };

    match display_mode {
      DisplayMode::Windowed => {}
      DisplayMode::ExclusiveFullscreen => {
        if let Some(monitor) = window.current_monitor()
          && let Some(video_mode) = native_mode(monitor.video_modes(), mode_size_refresh)
        {
          window.set_fullscreen(Some(winit::window::Fullscreen::Exclusive(video_mode)));
        }
      }
      DisplayMode::BorderlessFullscreen => {
        window.set_fullscreen(Some(winit::window::Fullscreen::Borderless(
          window.current_monitor(),
        )));
      }
    }

    // With vsync on this is the frame rate, whatever target_fps says
    if let Some(refresh) = window
      .current_monitor()
      .and_then(|monitor| monitor.refresh_rate_millihertz())
    {
      log::info!("Display refresh: {:.0} Hz", f64::from(refresh) / 1000.0);
    }

    window.set_ime_allowed(true);
    if let Some(icon) = Self::load_window_icon(self.config.icon_path.as_deref()) {
      window.set_window_icon(Some(icon));
    }

    let settings = self.renderer_settings();
    #[cfg(not(target_arch = "wasm32"))]
    match pollster::block_on(WgpuRenderer::new(Arc::clone(&window), settings)) {
      Ok(renderer) => self.finish_gpu_setup(event_loop, window, renderer),
      Err(error) => {
        self.fail(error.into());
        event_loop.exit();
      }
    }
    // The web sets the GPU up asynchronously, and opens the browser's save
    // store alongside it (read whole, so loads stay synchronous);
    // `user_event` finishes once both have arrived
    #[cfg(target_arch = "wasm32")]
    {
      use crate::core::saves::idb::{OPEN_TIMEOUT, open_in_time};

      let proxy = self.window.proxy.clone();
      let gpu_window = Arc::clone(&window);
      wasm_bindgen_futures::spawn_local(async move {
        let result = WgpuRenderer::new(gpu_window, settings).await;
        if let Some(proxy) = proxy {
          let _ = proxy.send_event(EngineEvent::GpuReady(Box::new(result)));
        }
      });
      let proxy = self.window.proxy.clone();
      let store_name = self.player_settings.store_name.clone();
      wasm_bindgen_futures::spawn_local(async move {
        let store = open_in_time(&store_name, OPEN_TIMEOUT).await;
        if let Some(proxy) = proxy {
          let _ = proxy.send_event(EngineEvent::StoreLoaded(Box::new(store)));
        }
      });
      self.window.handle = Some(window);
      self.cursor.resolver.window_reset();
    }
  }

  fn user_event(&mut self, event_loop: &ActiveEventLoop, event: EngineEvent) {
    #[cfg(target_arch = "wasm32")]
    {
      match event {
        EngineEvent::GpuReady(gpu) => self.window.startup.gpu_ready(gpu),
        EngineEvent::StoreLoaded(store) => self.window.startup.store_ready(store),
      }
      // The first scene waits for both, so it loads from the store
      let Some((gpu, store)) = self.window.startup.take() else {
        return;
      };
      self.store_arrived(
        (*store).map(|store| Arc::new(store) as Arc<dyn crate::core::saves::storage::Storage>),
      );
      self.gpu_arrived(event_loop, *gpu);
    }
    #[cfg(not(target_arch = "wasm32"))]
    match event {
      EngineEvent::GpuReady(gpu) => self.gpu_arrived(event_loop, *gpu),
    }
  }

  fn window_event(
    &mut self,
    event_loop: &ActiveEventLoop,
    window_id: WindowId,
    event: WindowEvent,
  ) {
    if self.dev_window_event(window_id, &event) {
      return;
    }
    // A failed run is exiting: its events would read resources a failed
    // frame found missing, and no frame runs after it
    if self.has_failed() {
      return;
    }

    // The web opens its audio at the player's first gesture: browsers start
    // a page's sound only inside one (elsewhere it opened at start)
    if is_user_gesture(&event) {
      crate::core::audio::unlock(&mut self.world);
    }

    match &event {
      WindowEvent::KeyboardInput { event, .. } => {
        let mut input = self.world.resource_mut::<Input>();
        if let PhysicalKey::Code(key) = event.physical_key {
          input.queue(InputEvent::Key {
            key,
            pressed: event.state == winit::event::ElementState::Pressed,
          });
        }
        // Typed text (not control characters, not Ctrl/Alt shortcuts)
        if event.state == winit::event::ElementState::Pressed
          && let Some(text) = &event.text
        {
          let ctrl_held =
            input.key_down(KeyCode::ControlLeft) || input.key_down(KeyCode::ControlRight);
          let alt_held = input.key_down(KeyCode::AltLeft) || input.key_down(KeyCode::AltRight);
          if !ctrl_held && !alt_held && !text.chars().all(|c| c.is_control()) {
            input.queue(InputEvent::Text(text.to_string()));
          }
        }
      }
      WindowEvent::MouseInput { state, button, .. } => {
        if *state == winit::event::ElementState::Released
          && *button == winit::event::MouseButton::Left
        {
          self.cursor.refresh = true;
        }
        self
          .world
          .resource_mut::<Input>()
          .queue(InputEvent::MouseButton {
            button: *button,
            pressed: *state == winit::event::ElementState::Pressed,
          });
      }
      WindowEvent::CursorMoved { position, .. } => {
        // While locked, motion comes from DeviceEvent::MouseMotion instead
        if !self.cursor.locked {
          self.cursor_moved(position.x, position.y);
        }
      }
      WindowEvent::MouseWheel { delta, .. } => {
        self
          .world
          .resource_mut::<Input>()
          .queue(InputEvent::Scroll(*delta));
      }
      WindowEvent::Ime(ime_event) => {
        let event = match ime_event {
          Ime::Enabled => InputEvent::ImeEnabled,
          Ime::Disabled => InputEvent::ImeDisabled,
          Ime::Preedit(text, cursor) => InputEvent::ImePreedit {
            text: text.clone(),
            cursor: *cursor,
          },
          Ime::Commit(text) => InputEvent::ImeCommit(text.clone()),
        };
        self.world.resource_mut::<Input>().queue(event);
      }
      WindowEvent::Resized(new_size) => {
        self.resize_window(new_size.width, new_size.height);
        if let Some(window) = self.window.handle.clone() {
          // The page sizes the web's canvas, not the player
          let windowed_size =
            (!self.window.minimized && !cfg!(target_arch = "wasm32")).then(|| {
              let size = new_size.to_logical::<u32>(window.scale_factor());
              (size.width, size.height)
            });
          self.follow_os_window(display_mode_of(window.fullscreen().as_ref()), windowed_size);
          window.request_redraw();
        }
      }
      WindowEvent::Occluded(occluded) => {
        // Hidden: frames run but are not drawn, so presenting cannot wait
        // on a drawable the system will not give
        self.window.occluded = *occluded;
        log::debug!("Occluded: {}", occluded);
        if *occluded {
          self.drop_hidden_slow_frame();
          // The web's page hidden, which may be the last the game hears
          self.flush_settings();
        }
      }
      WindowEvent::Focused(focused) => {
        self.game_focus_changed(*focused);
        // The mix follows the mixer's `on_focus_loss`
        if let Some(mut audio) = self.world.get_resource_mut::<AudioEngine>() {
          audio.set_focused(*focused);
        }
        // Release the grab on Alt-Tab and restore it on return
        if let Some((grab, visible)) = cursor_grab_for_focus(self.cursor.locked, *focused)
          && let Some(window) = &self.window.handle
        {
          let _ = window.set_cursor_grab(grab);
          window.set_cursor_visible(visible);
        }
      }
      WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
        // A resize event follows; screen space, and with it the UI space,
        // changes with the factor now
        self.set_scale_factor(*scale_factor);
      }
      _ => {}
    }

    match event {
      WindowEvent::CloseRequested => {
        log::info!("Close requested, exiting...");
        event_loop.exit();
      }
      // Nothing to draw until the GPU is ready (the web sets it up late)
      WindowEvent::RedrawRequested if self.gpu.is_some() => {
        self.dev_windows_frame_start();
        crate::core::profiler::new_frame();

        if self.window.needs_reconfigure {
          self.window.needs_reconfigure = false;
          if let (Some(window), Some(GpuState { renderer, .. })) =
            (&self.window.handle, &mut self.gpu)
          {
            let size = window.inner_size();
            if size.width > 0 && size.height > 0 {
              renderer.resize(size.width, size.height);
            }
          }
        }

        let frame_start = Instant::now();
        self.window.skip_present = !should_present(self.window.occluded, false, true);
        let outcome = self.frame(None);
        self.window.skip_present = false;
        let presented = matches!(outcome, FrameOutcome::Presented);
        if self.ends_run(outcome) {
          event_loop.exit();
          return;
        }

        // Dev windows draw from here while the game has focus (unfocused
        // windows get no redraw events on Windows)
        if self.window.focused {
          self.render_dev_windows();
        }

        self.after_frame(frame_start);
        let presentation_blocks = self
          .renderer()
          .is_some_and(WgpuRenderer::presentation_blocks);
        if should_pace_frames(presentation_blocks, presented) {
          self.pace_frame();
        }
      }
      _ => {}
    }
  }

  fn device_event(
    &mut self,
    _event_loop: &ActiveEventLoop,
    _device_id: winit::event::DeviceId,
    event: winit::event::DeviceEvent,
  ) {
    // While the cursor is locked, raw mouse motion is the mouse delta
    if self.cursor.locked
      && !self.has_failed()
      && let winit::event::DeviceEvent::MouseMotion { delta } = event
    {
      self
        .world
        .resource_mut::<Input>()
        .queue(InputEvent::RawMouseMotion {
          dx: delta.0,
          dy: delta.1,
        });
    }
  }

  fn suspended(&mut self, _event_loop: &ActiveEventLoop) {
    // The app goes to the background (mobile), and may be killed there
    self.flush_settings();
  }

  fn exiting(&mut self, _event_loop: &ActiveEventLoop) {
    // Last event on every exit path. On macOS, Cmd+Q exits the process right
    // after this without returning from `run_app`, so the settings and queued
    // saves are written and captures flushed here. The settings go first, so
    // the saves' flush waits for them too.
    // gilrs' force feedback thread sets the motors on its 50 ms tick: wait
    // two ticks so the stop reaches a running motor before the process ends
    // (the web has no force feedback, and no thread to wait for)
    if self.stop_every_rumble() && cfg!(not(target_arch = "wasm32")) {
      std::thread::sleep(std::time::Duration::from_millis(110));
    }
    self.flush_settings();
    self.flush_saves();
    let reports = self.scripted.capture.finish();
    self.report_captures(reports);
    #[cfg(not(target_arch = "wasm32"))]
    crate::core::logging::flush_log_file();
    #[cfg(not(target_arch = "wasm32"))]
    if self.scripted.capture.exit_with_failure() {
      std::process::exit(1);
    }
  }

  fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
    // The browser wakes the loop for each animation frame it is asked for
    event_loop.set_control_flow(if cfg!(target_arch = "wasm32") {
      winit::event_loop::ControlFlow::Wait
    } else {
      winit::event_loop::ControlFlow::Poll
    });
    // A failed run is exiting: no requests to apply (they read resources a
    // failed frame found missing) and no frame to ask for
    if self.has_failed() {
      return;
    }

    #[cfg(not(target_arch = "wasm32"))]
    crate::core::logging::tick_log_file();

    // Report finished captures and honour RYO_CAPTURE_EXIT
    let reports = self.scripted.capture.poll_writes();
    self.report_captures(reports);
    if self.scripted.capture.exit_requested() {
      event_loop.exit();
      return;
    }

    self.apply_pending_vsync();
    if let Some(window) = self.window.handle.clone() {
      let request = std::mem::take(&mut *self.world.resource_mut::<WindowRequest>());
      if request.has_changes() {
        self.apply_window_request(&window, request);
      }
      let mut request = std::mem::take(&mut *self.world.resource_mut::<CursorRequest>());
      // The console's override over the game's last cursor, applied only
      // when it changes (or the left button was released)
      let refresh = std::mem::take(&mut self.cursor.refresh);
      let shape = self.cursor.resolver.resolve(
        request.cursor.take(),
        request.custom_cursor.take(),
        self.console_cursor(),
        refresh,
      );
      if let Some(shape) = shape {
        self.apply_cursor_shape(&window, event_loop, shape);
      }
      if request.has_changes() {
        self.apply_cursor_request(&window, request);
      }
    }

    // Dev window requests (F9/F10)
    self.open_pending_dev_windows(event_loop);

    // F5: toggle borderless
    if std::mem::take(&mut self.window.toggle_borderless)
      && let Some(window) = self.window.handle.clone()
    {
      match self.world.resource::<WindowInfo>().display_mode() {
        DisplayMode::Windowed => {
          // Clear maximized first: on Windows a maximized window's client area
          // is held to the work area, which keeps fullscreen off the taskbar
          window.set_maximized(false);
          window.set_fullscreen(Some(winit::window::Fullscreen::Borderless(None)));
          self.set_display_mode(DisplayMode::BorderlessFullscreen);
          log::info!("Switched to borderless fullscreen");
        }
        DisplayMode::BorderlessFullscreen | DisplayMode::ExclusiveFullscreen => {
          window.set_fullscreen(None);
          window.set_decorations(true);
          self.set_display_mode(DisplayMode::Windowed);
          log::info!("Switched to windowed mode");
        }
      }
      self.window.needs_reconfigure = true;
    }

    // An unfocused game window gets no redraw events (Windows): run its frame
    // here, throttled unless a dev window has focus. The browser paces the
    // web's frames, focused or not.
    if !self.window.focused && !cfg!(target_arch = "wasm32") {
      let throttle = !self.dev_window_focused();
      self.unfocused_tick(event_loop, throttle);
    } else if let Some(window) = &self.window.handle {
      window.request_redraw();
    }
    self.redraw_focused_dev_windows();
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  use winit::window::CursorGrabMode;

  /// The keys and touches the web's audio unlock counts: browsers do not
  /// let a page start sound on Escape, a key's release or a touch's start
  #[test]
  fn a_gesture_is_a_key_pressed_but_escape_or_a_touch_lifted() {
    let (pressed, space) = (ElementState::Pressed, PhysicalKey::Code(KeyCode::Space));
    assert!(key_is_gesture(pressed, space));
    assert!(!key_is_gesture(pressed, PhysicalKey::Code(KeyCode::Escape)));
    assert!(!key_is_gesture(ElementState::Released, space));
    assert!(touch_is_gesture(TouchPhase::Ended));
    for phase in [
      TouchPhase::Started,
      TouchPhase::Moved,
      TouchPhase::Cancelled,
    ] {
      assert!(!touch_is_gesture(phase), "{phase:?}");
    }
  }

  #[test]
  fn cursor_grab_for_focus_no_action_when_not_locked() {
    assert_eq!(cursor_grab_for_focus(false, true), None);
    assert_eq!(cursor_grab_for_focus(false, false), None);
  }

  #[test]
  fn cursor_grab_for_focus_releases_on_focus_lost() {
    assert_eq!(
      cursor_grab_for_focus(true, false),
      Some((CursorGrabMode::None, true))
    );
  }

  #[test]
  fn cursor_grab_for_focus_restores_on_focus_gained() {
    assert_eq!(
      cursor_grab_for_focus(true, true),
      Some((CursorGrabMode::Confined, false))
    );
  }

  #[test]
  fn a_hidden_window_draws_nothing() {
    assert!(should_present(false, false, true));
    assert!(!should_present(true, false, true), "occluded");
    assert!(
      !should_present(false, true, false),
      "throttled without background rendering"
    );
    assert!(
      should_present(false, true, true),
      "throttled with background rendering"
    );
  }

  #[test]
  fn a_size_lands_on_a_window_and_never_shrinks_a_fullscreen_one() {
    use WindowStep::{Mode, Size};
    // The steps in the order they are taken
    let steps = |display_mode, size: Option<(u32, u32)>| {
      let request = WindowRequest {
        width: size.map(|(width, _)| width),
        height: size.map(|(_, height)| height),
        display_mode,
        ui_scale: None,
      };
      window_steps(&request)
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
    };
    let size = Some((800, 600));
    // Back to a window first, then the size, so it lands on the window
    assert_eq!(
      steps(Some(DisplayMode::Windowed), size),
      [Mode(DisplayMode::Windowed), Size(800, 600)]
    );
    // Fullscreen last: it covers the screen whatever size was asked
    for mode in [
      DisplayMode::BorderlessFullscreen,
      DisplayMode::ExclusiveFullscreen,
    ] {
      assert_eq!(
        steps(Some(mode), size),
        [Size(800, 600), Mode(mode)],
        "{mode:?}"
      );
    }
    assert_eq!(
      steps(Some(DisplayMode::BorderlessFullscreen), None),
      [Mode(DisplayMode::BorderlessFullscreen)]
    );
    assert_eq!(steps(None, size), [Size(800, 600)]);
    assert_eq!(steps(None, None), []);
  }

  #[test]
  fn the_os_fullscreen_state_maps_to_a_display_mode() {
    use winit::window::Fullscreen;
    assert_eq!(display_mode_of(None), DisplayMode::Windowed);
    assert_eq!(
      display_mode_of(Some(&Fullscreen::Borderless(None))),
      DisplayMode::BorderlessFullscreen
    );
  }

  #[test]
  fn exclusive_fullscreen_takes_the_largest_mode_at_its_fastest_refresh() {
    let modes = [
      ((1920, 1080), 144_000),
      ((3456, 2234), 60_000),
      ((3456, 2234), 120_000),
      ((1280, 720), 120_000),
    ];
    assert_eq!(
      native_mode(modes.into_iter(), |mode| *mode),
      Some(((3456, 2234), 120_000))
    );
    assert_eq!(
      native_mode(std::iter::empty::<((u32, u32), u32)>(), |mode| *mode),
      None
    );
  }

  #[test]
  fn slow_frames_warn_only_in_steady_play() {
    assert_eq!(frame_kind(0, false, true), FrameKind::Startup);
    assert_eq!(frame_kind(1, false, true), FrameKind::Startup);
    assert_eq!(frame_kind(500, true, true), FrameKind::SceneLoad);
    assert_eq!(frame_kind(500, false, false), FrameKind::Background);
    assert_eq!(frame_kind(500, false, true), FrameKind::Steady);
  }
}
