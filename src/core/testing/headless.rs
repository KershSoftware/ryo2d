//! `HeadlessEngine`: a real engine without a window.

use std::time::Duration;

use glam::IVec2;
use image::RgbaImage;
use winit::event::{MouseButton, MouseScrollDelta};
use winit::keyboard::KeyCode;

use super::ui::{UiCacheStats, UiSnapshot, runs_snapshot, ui_snapshot};
use super::{HeadlessError, shared_gpu};
use crate::core::asset::AssetsView;
use crate::core::audio::{AudioEngine, AudioLogEntry};
#[cfg(dev_tools)]
use crate::core::console::Console;
use crate::core::ecs::kernel::{IntoSystem, Messages, ScheduleSystem};
use crate::core::ecs::{Entity, World};
use crate::core::engine::{Engine, EngineBuilder, FrameOutcome};
use crate::core::error::ErrorReport;
use crate::core::graphics::{ScreenMapping, WgpuRenderer};
use crate::core::input::{GamepadButton, InputEvent, PadId, PadTrigger, Rumble, Stick};
use crate::core::particles::StepState;
use crate::core::render::UiRenderStats;
use crate::core::saves::MemorySaves;
use crate::core::ui::nav::nav_targets;
use crate::core::ui::widgets::scroll::drawn_bars;
use crate::core::ui::{Rect, UiEvent, UiId};

/// Largest supported render target side, in pixels.
const MAX_DIMENSION: u32 = 8192;

/// How the offscreen window stand-in is made.
#[derive(Debug, Clone, Copy)]
pub struct OffscreenOptions {
  pub(crate) format: wgpu::TextureFormat,
}

impl Default for OffscreenOptions {
  fn default() -> Self {
    Self {
      format: wgpu::TextureFormat::Rgba8UnormSrgb,
    }
  }
}

/// Offscreen options with a chosen target format, for testing output that
/// is not sRGB.
pub fn offscreen_with_format(format: wgpu::TextureFormat) -> OffscreenOptions {
  OffscreenOptions { format }
}

/// Whether the scene is still running after a step.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepOutcome {
  /// The scene is still running
  Running,
  /// The scene (or console) asked to quit; further steps do nothing
  Quit,
}

/// The engine running without a window. See the [module docs](crate::testing).
pub struct HeadlessEngine {
  pub(super) engine: Engine,
  presented: u64,
  quit: bool,
  pending_releases: Vec<KeyCode>,
  /// Tapped buttons, each with its virtual pad's number
  pending_pad_releases: Vec<(u8, GamepadButton)>,
  /// The node cache's debug spot checks, set before each step when asked
  /// for (`None`: as the engine has them, on in debug builds)
  ui_spot_check: Option<bool>,
  /// The particle systems' kept states when run outside a frame
  /// (`idle_particle_systems`), so only their first run makes them
  idle_step: StepState,
  idle_unscaled: StepState,
  /// The skeletons' frame pass, initialised once, for `skeleton_pass_time`
  idle_pose: Option<ScheduleSystem>,
}

impl HeadlessEngine {
  /// Build the engine headless and enter its initial scene.
  ///
  /// # Panics
  ///
  /// Panics if the builder has no start scene (`EngineBuilder::start_scene`).
  pub fn new(builder: EngineBuilder) -> Result<Self, HeadlessError> {
    Self::new_with(builder, OffscreenOptions::default())
  }

  /// [`new`](Self::new) with offscreen options (a different target format).
  pub fn new_with(
    builder: EngineBuilder,
    options: OffscreenOptions,
  ) -> Result<Self, HeadlessError> {
    Self::start(builder, options, 1.0)
  }

  /// A headless engine whose window has `scale_factor` physical pixels per
  /// logical pixel (a HiDPI display at 2.0).
  pub fn with_scale_factor(
    builder: EngineBuilder,
    scale_factor: f64,
  ) -> Result<Self, HeadlessError> {
    Self::start(builder, OffscreenOptions::default(), scale_factor)
  }

  /// [`with_scale_factor`](Self::with_scale_factor), or `None` (with a note)
  /// when this machine has no GPU.
  pub fn new_or_skip_with_scale_factor(builder: EngineBuilder, scale_factor: f64) -> Option<Self> {
    Self::or_skip(Self::with_scale_factor(builder, scale_factor))
  }

  /// The window starts at the game resolution in logical pixels.
  fn start(
    builder: EngineBuilder,
    options: OffscreenOptions,
    scale_factor: f64,
  ) -> Result<Self, HeadlessError> {
    let mut engine = builder.build_headless();
    // A project that could not be used stops the engine before it starts
    if let Some(error) = engine.project_failure() {
      return Err(HeadlessError::Project(error));
    }
    let (device, queue) = shared_gpu()?;
    // On before the start scene enters, so what it plays is in the log
    if let Some(mut audio) = engine.world_mut().get_resource_mut::<AudioEngine>() {
      audio.set_logging(true);
    }
    let (width, height) = engine.game_size();
    if !(1..=MAX_DIMENSION).contains(&width) || !(1..=MAX_DIMENSION).contains(&height) {
      return Err(HeadlessError::Resolution {
        width,
        height,
        max: MAX_DIMENSION,
      });
    }
    let physical = (
      (f64::from(width) * scale_factor).round().max(1.0) as u32,
      (f64::from(height) * scale_factor).round().max(1.0) as u32,
    );
    let mapping = ScreenMapping::new(engine.presentation(), physical, scale_factor);
    let mut renderer = WgpuRenderer::new_offscreen_mapped(device, queue, mapping, options.format);
    renderer.keep_scene_image();
    engine.init_gpu(renderer, scale_factor);
    Ok(Self {
      engine,
      presented: 0,
      quit: false,
      pending_releases: Vec::new(),
      pending_pad_releases: Vec::new(),
      ui_spot_check: None,
      idle_step: StepState::default(),
      idle_unscaled: StepState::default(),
      idle_pose: None,
    })
  }

  /// Like [`new`](Self::new), but returns `None` (and prints a skip line) when
  /// there is no GPU, so tests can `return` early. Panics on any other error.
  pub fn new_or_skip(builder: EngineBuilder) -> Option<Self> {
    Self::new_or_skip_with(builder, OffscreenOptions::default())
  }

  /// [`new_or_skip`](Self::new_or_skip) with offscreen options.
  pub fn new_or_skip_with(builder: EngineBuilder, options: OffscreenOptions) -> Option<Self> {
    Self::or_skip(Self::new_with(builder, options))
  }

  fn or_skip(engine: Result<Self, HeadlessError>) -> Option<Self> {
    match engine {
      Ok(engine) => Some(engine),
      Err(HeadlessError::NoGpu) => {
        eprintln!("skipping: no GPU available for HeadlessEngine");
        None
      }
      Err(error) => panic!("failed to start HeadlessEngine: {}", error.report()),
    }
  }

  /// Run one frame: exactly one fixed update, then render.
  ///
  /// # Errors
  ///
  /// [`HeadlessError::Gpu`] or [`HeadlessError::Engine`] when the frame, or
  /// the engine's set-up, failed: the engine has then ended, and every later
  /// step is `Ok(StepOutcome::Quit)`.
  pub fn step(&mut self) -> Result<StepOutcome, HeadlessError> {
    let dt = self.engine.fixed_timestep();
    self.frame_of(dt)
  }

  /// Run one frame `real` long: as many fixed updates as the game clock's
  /// time allows (none in a pause or hitstop, two in a frame two fixed
  /// steps long), then render, as a window's frame of that length would.
  ///
  /// # Panics
  ///
  /// Panics if the frame fails to render.
  #[doc(hidden)]
  pub fn step_real(&mut self, real: Duration) {
    if let Err(error) = self.frame_of(real) {
      panic!("a headless frame failed: {error}");
    }
  }

  /// One frame of `real` time
  fn frame_of(&mut self, real: Duration) -> Result<StepOutcome, HeadlessError> {
    if self.quit {
      return Ok(StepOutcome::Quit);
    }
    // The set-up failed: the first scene removed an engine resource
    if self.engine.has_failed() {
      self.quit = true;
      self.engine.finish_run()?;
      return Ok(StepOutcome::Quit);
    }
    if let Some(on) = self.ui_spot_check {
      crate::core::ui::nodes::set_spot_check(self.engine.world_mut(), on);
    }
    let outcome = self.engine.frame(Some(real));
    // The requests and releases read the resources a failed frame found missing
    if !matches!(outcome, FrameOutcome::Failed(_)) {
      self.engine.apply_headless_requests();
      for key in self.pending_releases.drain(..) {
        self.engine.input_mut().queue(InputEvent::Key {
          key,
          pressed: false,
        });
      }
      for (pad, button) in self.pending_pad_releases.drain(..) {
        self.engine.input_mut().queue(InputEvent::VirtualPadButton {
          pad,
          button,
          pressed: false,
        });
      }
    }
    self.step_result(outcome)
  }

  /// What a step whose frame had `outcome` returns
  fn step_result(&mut self, outcome: FrameOutcome) -> Result<StepOutcome, HeadlessError> {
    match outcome {
      FrameOutcome::Presented => {
        self.presented += 1;
        Ok(StepOutcome::Running)
      }
      FrameOutcome::Skipped => Ok(StepOutcome::Running),
      FrameOutcome::Quit => {
        self.quit = true;
        Ok(StepOutcome::Quit)
      }
      // A failed engine has ended, and the caller has its error: nothing
      // is kept or logged
      FrameOutcome::Fatal(error) => {
        self.quit = true;
        Err(HeadlessError::Gpu(error))
      }
      FrameOutcome::Failed(error) => {
        self.quit = true;
        Err(HeadlessError::Engine(error))
      }
    }
  }

  /// Run up to `frames` frames, stopping early if the scene quits.
  pub fn step_frames(&mut self, frames: u32) -> Result<StepOutcome, HeadlessError> {
    for _ in 0..frames {
      if self.step()? == StepOutcome::Quit {
        return Ok(StepOutcome::Quit);
      }
    }
    Ok(StepOutcome::Running)
  }

  /// Number of frames presented so far.
  pub fn frame_count(&self) -> u64 {
    self.presented
  }

  /// The last presented frame (scene + UI) at game resolution, origin top-left.
  ///
  /// Returns an error if no frame has been presented yet.
  pub fn frame(&self) -> Result<RgbaImage, HeadlessError> {
    if self.presented == 0 {
      return Err(HeadlessError::NoFrame);
    }
    Ok(self.engine.read_frame()?)
  }

  /// Resize as if the window became `width x height`; the game is scaled
  /// into it.
  pub fn resize(&mut self, width: u32, height: u32) {
    self.engine.resize_window(width, height);
  }

  /// The last presented window, bars included (`frame` is the scene image
  /// inside them).
  pub fn window_frame(&self) -> Result<RgbaImage, HeadlessError> {
    if self.presented == 0 {
      return Err(HeadlessError::NoFrame);
    }
    Ok(self.engine.read_window()?)
  }

  /// Move the pointer to `(x, y)` physical window pixels, mapped to screen
  /// space like a real cursor (over the bars too).
  pub fn mouse_move_window(&mut self, x: f32, y: f32) {
    self.engine.cursor_moved(f64::from(x), f64::from(y));
  }

  /// The engine itself, for the engine's own tests
  #[cfg(test)]
  pub(crate) fn engine_mut(&mut self) -> &mut Engine {
    &mut self.engine
  }

  /// The ECS world, for inspecting entities between steps.
  pub fn world(&self) -> &World {
    self.engine.world()
  }

  /// The ECS world, for spawning or changing entities between steps.
  pub fn world_mut(&mut self) -> &mut World {
    self.engine.world_mut()
  }

  /// The asset registry, as scenes reach it with `ctx.assets()`: load, get
  /// and add assets between steps. Queued loads arrive in a step's pump
  pub fn assets(&mut self) -> AssetsView<'_> {
    AssetsView::new(self.engine.world_mut())
  }

  /// The store the engine keeps its saves and settings in: a headless
  /// engine's are in memory, never on disk. Plant a save or settings in it or
  /// read what the game wrote, by file name (`slot1.ryo-save`,
  /// `system.json`); `EngineBuilder::memory_saves` gives the engine a store
  /// before it starts
  pub fn saves(&self) -> MemorySaves {
    self.engine.memory_saves().cloned().unwrap_or_default()
  }

  /// Hold `key` down from the next step until [`release_key`](Self::release_key).
  pub fn press_key(&mut self, key: KeyCode) {
    self
      .engine
      .input_mut()
      .queue(InputEvent::Key { key, pressed: true });
  }

  /// Release `key`; the next step sees it as just released.
  pub fn release_key(&mut self, key: KeyCode) {
    self.engine.input_mut().queue(InputEvent::Key {
      key,
      pressed: false,
    });
  }

  /// Deliver typed text, as a window's text event does alongside a key press
  /// (`press_key` and `tap_key` type nothing).
  pub fn type_text(&mut self, text: &str) {
    self
      .engine
      .input_mut()
      .queue(InputEvent::Text(text.to_string()));
  }

  /// Press `key` for the next step only; it is released after that step.
  pub fn tap_key(&mut self, key: KeyCode) {
    self.press_key(key);
    self.pending_releases.push(key);
  }

  /// Hold a mouse button down from the next step.
  pub fn press_mouse(&mut self, button: MouseButton) {
    self.engine.input_mut().queue(InputEvent::MouseButton {
      button,
      pressed: true,
    });
  }

  /// Release a mouse button.
  pub fn release_mouse(&mut self, button: MouseButton) {
    self.engine.input_mut().queue(InputEvent::MouseButton {
      button,
      pressed: false,
    });
  }

  /// Move the mouse to `(x, y)` in game coordinates.
  pub fn mouse_move(&mut self, x: f32, y: f32) {
    self.engine.input_mut().queue(InputEvent::MouseMove {
      x: f64::from(x),
      y: f64::from(y),
    });
  }

  /// Hold a button of virtual pad 0 down from the next step (the pad
  /// connects on first use).
  pub fn press_pad(&mut self, button: GamepadButton) {
    self.press_pad_n(0, button);
  }

  /// Release a button of virtual pad 0.
  pub fn release_pad(&mut self, button: GamepadButton) {
    self.release_pad_n(0, button);
  }

  /// Press a button of virtual pad 0 for the next step only; it is released
  /// after that step.
  pub fn tap_pad(&mut self, button: GamepadButton) {
    self.tap_pad_n(0, button);
  }

  /// Hold a stick of virtual pad 0 at `(x, y)` (-1..1 each axis, +y up)
  /// until set again.
  pub fn set_stick(&mut self, stick: Stick, x: f32, y: f32) {
    self.set_stick_n(0, stick, x, y);
  }

  /// Hold a button of virtual pad `pad` (0 to 3) down from the next step;
  /// the pad connects on first use.
  pub fn press_pad_n(&mut self, pad: u8, button: GamepadButton) {
    self.engine.input_mut().queue(InputEvent::VirtualPadButton {
      pad,
      button,
      pressed: true,
    });
  }

  /// Release a button of virtual pad `pad`.
  pub fn release_pad_n(&mut self, pad: u8, button: GamepadButton) {
    self.engine.input_mut().queue(InputEvent::VirtualPadButton {
      pad,
      button,
      pressed: false,
    });
  }

  /// Press a button of virtual pad `pad` for the next step only.
  pub fn tap_pad_n(&mut self, pad: u8, button: GamepadButton) {
    self.press_pad_n(pad, button);
    self.pending_pad_releases.push((pad, button));
  }

  /// Hold a stick of virtual pad `pad` at `(x, y)` until set again.
  pub fn set_stick_n(&mut self, pad: u8, stick: Stick, x: f32, y: f32) {
    self
      .engine
      .input_mut()
      .queue(InputEvent::VirtualPadStick { pad, stick, x, y });
  }

  /// Hold a trigger of virtual pad `pad` at `value` (0..1) until set again.
  pub fn set_trigger_n(&mut self, pad: u8, trigger: PadTrigger, value: f32) {
    self
      .engine
      .input_mut()
      .queue(InputEvent::VirtualPadTrigger {
        pad,
        trigger,
        value,
      });
  }

  /// Connect virtual pad `pad` from the next step (it would on first use).
  pub fn connect_pad_n(&mut self, pad: u8) {
    self
      .engine
      .input_mut()
      .queue(InputEvent::VirtualPadConnected(pad));
  }

  /// Disconnect virtual pad `pad` from the next step: what it held is
  /// released, and connecting it again gives it back its `PadId`.
  pub fn disconnect_pad_n(&mut self, pad: u8) {
    self
      .engine
      .input_mut()
      .queue(InputEvent::VirtualPadDisconnected(pad));
  }

  /// Turn the mouse wheel by `(dx, dy)` lines in the next step.
  pub fn wheel(&mut self, dx: f32, dy: f32) {
    self
      .engine
      .input_mut()
      .queue(InputEvent::Scroll(MouseScrollDelta::LineDelta(dx, dy)));
  }

  /// Move a trackpad by `(dx, dy)` logical pixels in the next step (+y
  /// scrolls up); the logical form, so the window's scale factor is not
  /// applied (queue `InputEvent::Scroll` with a `PixelDelta` for winit's
  /// physical pixels).
  pub fn trackpad(&mut self, dx: f32, dy: f32) {
    self
      .engine
      .input_mut()
      .queue(InputEvent::ScrollPixels { x: dx, y: dy });
  }

  /// The UI widget with the keyboard and gamepad focus, as the last step
  /// resolved it (`None` when nothing has it).
  pub fn ui_focused(&self) -> Option<UiId> {
    let focused = self.engine.ui_memory().interact.focused;
    (focused != UiId::NONE).then_some(focused)
  }

  /// What directional navigation can reach in the top scene, as last drawn:
  /// each focusable widget (enabled, shown, in a focus scope, not
  /// `nav_skip`) and its rect in UI units, by draw order. While a modal or
  /// another trapping scope is open, only the widgets inside it.
  pub fn ui_focusables(&self) -> Vec<(UiId, Rect)> {
    nav_targets(self.engine.ui_memory(), self.engine.top_scope())
  }

  /// Give widget `id` the focus at the next step's focus resolve, as
  /// `UiContext::request_focus` does (when it can take it then).
  pub fn focus_ui(&mut self, id: UiId) {
    self.engine.ui_memory_mut().request_focus(id);
  }

  /// Everything about the last frame's UI that a player or the game can see,
  /// in `Debug` form, as `UiHarness::frame_snapshot`: the draw commands,
  /// every record, the focus, the node events (those not yet dropped by a
  /// message update), the interaction, the widget states and their values,
  /// the open modals, the UI actions navigation used, the captured rebinds,
  /// the input the UI took and every UI node's components. Two runs that
  /// differ in any of these differ here.
  #[doc(hidden)]
  pub fn ui_snapshot(&self) -> String {
    let engine = &self.engine;
    let events: Vec<UiEvent> = engine
      .world()
      .get_resource::<Messages<UiEvent>>()
      .map(|messages| messages.iter_current_update_messages().cloned().collect())
      .unwrap_or_default();
    let log = engine.ui_pass_log();
    ui_snapshot(&UiSnapshot {
      commands: engine.ui_commands(),
      memory: engine.ui_memory(),
      events: &events,
      outcome: &log.used,
      rebinds: &log.rebinds,
      consumed: &log.consumed.consumed(),
      world: engine.world(),
    })
  }

  /// Turn the node cache's debug spot checks on or off from the next step,
  /// as `UiHarness::set_ui_spot_check`: each frame they build a clean node
  /// in place of its replay and capture a kept fragment in place of its
  /// copy, comparing each with what was kept. On in the engine's debug
  /// builds; release builds have none.
  #[doc(hidden)]
  pub fn set_ui_spot_check(&mut self, on: bool) {
    self.ui_spot_check = Some(on);
  }

  /// The last frame's fragment runs (each kept fragment's commands, tagged
  /// for the UI image's retention) in `Debug` form: a `runs` line (how many,
  /// and whether they hold their draws), then each run's tag. What
  /// [`ui_snapshot`](Self::ui_snapshot) leaves out, since with fragments off
  /// there are none.
  #[doc(hidden)]
  pub fn ui_runs_snapshot(&self) -> String {
    runs_snapshot(self.engine.ui_commands())
  }

  /// The last frame's scroll slots, slot 0 (no scroll area) first: each
  /// one's clip (UI units, absolute; `None` for slot 0) and where its
  /// contents' origin is drawn (whole render pixels). A scroll area that
  /// scrolls moves its slot's origin.
  #[doc(hidden)]
  pub fn ui_scroll_slots(&self) -> Vec<(Option<Rect>, [i32; 2])> {
    self
      .engine
      .ui_commands()
      .slots()
      .iter()
      .map(|slot| (slot.clip, slot.offset))
      .collect()
  }

  /// The scrollbars the last frame drew whose thumbs show: each scroll
  /// area's id, the axis its bar scrolls (0 sideways, 1 down), the bar's
  /// track and its thumb, in UI units, absolute, in draw order. A press on
  /// the thumb grabs it, and the drag follows the pointer along the track.
  #[doc(hidden)]
  pub fn ui_scrollbars(&self) -> Vec<(UiId, usize, Rect, Rect)> {
    drawn_bars(self.engine.ui_memory())
  }

  /// What the node walk did in the last UI pass: the nodes it built (and
  /// which), and how many tree nodes it replayed from records
  #[doc(hidden)]
  pub fn ui_cache_stats(&self) -> UiCacheStats {
    UiCacheStats::of(self.engine.world(), self.engine.ui_memory())
  }

  /// What the UI's render step did in the last frame: whether it kept the
  /// UI image, the texts it built and reused
  #[doc(hidden)]
  pub fn ui_render_stats(&self) -> UiRenderStats {
    self.engine.ui_render_stats()
  }

  /// The draws the last frame's `ui` pass was given: none when the UI image
  /// was kept or the UI drew nothing
  #[doc(hidden)]
  pub fn ui_draw_count(&self) -> u32 {
    self.engine.ui_draw_count()
  }

  /// Take the debug keys and follow the FPS counter's setting as a windowed
  /// engine does, with every tool key switched on (a headless engine leaves
  /// both alone): for tests of the keys a shipped game takes
  #[doc(hidden)]
  pub fn windowed_debug_keys(&mut self) {
    self.engine.windowed_debug_keys();
  }

  /// Whether F5 asked for borderless fullscreen, which a window would apply
  #[doc(hidden)]
  pub fn borderless_toggle_pending(&self) -> bool {
    self.engine.borderless_toggle_pending()
  }

  /// The engine's debug switches, for a test to turn an overlay on
  #[cfg(test)]
  pub(crate) fn debug_config_mut(&mut self) -> &mut crate::core::diagnostics::DebugConfig {
    self.engine.debug_config_mut()
  }

  /// The engine's UI renderer (tests)
  #[cfg(test)]
  pub(crate) fn ui_renderer(&self) -> Option<&crate::core::render::ui_renderer::UiRenderer> {
    self.engine.ui_renderer()
  }

  /// The generation of glyph page `page` (`None`: no such page), changed
  /// when an eviction clears it (tests)
  #[cfg(test)]
  pub(crate) fn glyph_page_generation(
    &self,
    page: crate::core::graphics::GlyphPage,
  ) -> Option<u64> {
    self.engine.sprites()?.glyph_page_generation(page)
  }

  /// Every rumble request made, oldest first (the newest 4096 at least),
  /// as clamped, with a stop (`stop_rumble`, a pause, a focus loss, a scene
  /// change, a pad going) as `Rumble::STOP`: what the game asked of each
  /// pad (no headless engine has gilrs)
  pub fn rumble_log(&self) -> &[(PadId, Rumble)] {
    self
      .engine
      .world()
      .get_resource::<crate::core::input::Input>()
      .map_or(&[], |input| input.rumble_log())
  }

  /// The audio log: each voice's start, stop and changes, oldest first (the
  /// latest 4096). Headless engines play on kira's mock backend, silently,
  /// with the log on from the start
  #[doc(hidden)]
  pub fn audio_log(&self) -> Vec<AudioLogEntry> {
    self
      .engine
      .world()
      .get_resource::<AudioEngine>()
      .map(|audio| audio.log().to_vec())
      .unwrap_or_default()
  }

  /// How many textures the renderer keeps: images', named pixels' and
  /// render targets' (tests that watch an image's texture go with it)
  #[doc(hidden)]
  pub fn texture_count(&self) -> usize {
    self.engine.sprites().map_or(0, |gpu| gpu.texture_count())
  }

  /// How many times an image's pixels have been written to the GPU (tests
  /// that watch what is uploaded again)
  #[doc(hidden)]
  pub fn image_uploads(&self) -> u64 {
    self.engine.sprites().map_or(0, |gpu| gpu.image_uploads())
  }

  /// Whether image `id`'s new version is being written into a new texture
  /// over frames while its old texture draws (benches that measure a reload
  /// until its new pixels are drawn)
  #[doc(hidden)]
  pub fn image_upload_pending(
    &self,
    id: crate::core::asset::AssetId<crate::core::graphics::Image>,
  ) -> bool {
    self
      .engine
      .sprites()
      .is_some_and(|gpu| gpu.upload_pending(id))
  }

  /// How many images are being written into new textures over frames
  /// (tests that watch a dropped one go)
  #[cfg(test)]
  pub(crate) fn spread_uploads(&self) -> usize {
    self.engine.sprites().map_or(0, |gpu| gpu.spread_uploads())
  }

  /// Write at most `bytes` of image pixels a frame into textures being
  /// replaced (tests that spread a small image over many frames)
  #[cfg(test)]
  pub(crate) fn set_upload_budget(&mut self, bytes: u64) {
    if let Some(gpu) = self.engine.sprites_mut() {
      gpu.set_upload_budget(bytes);
    }
  }

  /// Give every image a texture of its own from now on, as a full atlas
  /// does (tests of that fallback)
  #[cfg(test)]
  pub(crate) fn refuse_atlas_pages(&mut self) {
    if let Some(gpu) = self.engine.sprites_mut() {
      gpu.refuse_atlas_pages();
    }
  }

  /// How many pipelines game shaders have: one per blend mode a sprite
  /// shader is drawn with, and one per custom effect's source (tests that
  /// watch a freed shader's pipelines go)
  #[doc(hidden)]
  pub fn shader_pipeline_count(&self) -> usize {
    self.engine.shader_pipeline_count()
  }

  /// Whether game shader `id`'s current version waits to be drawn: its
  /// pipeline is not yet made and accepted by the GPU, by the sprite
  /// renderer or an effect stage that draws it (benches that measure a
  /// reload until it is drawn)
  #[doc(hidden)]
  pub fn shader_reload_pending(
    &self,
    id: crate::core::asset::AssetId<crate::core::ecs::Shader>,
  ) -> bool {
    self.engine.shader_reload_pending(id)
  }

  /// Holds the next compile on every shader thread until released, or
  /// releases them (tests of what draws while a new version compiles)
  #[cfg(test)]
  pub(crate) fn hold_shader_compiles(&mut self, hold: bool) {
    for gate in self.engine.shader_compile_gates() {
      gate.hold(hold);
    }
  }

  /// The shader threads' gates, to release them once the engine is gone
  /// (tests)
  #[cfg(test)]
  pub(crate) fn shader_compile_gates(
    &self,
  ) -> Vec<std::sync::Arc<crate::core::shaders::compile::CompileGate>> {
    self.engine.shader_compile_gates()
  }

  /// Compiles sent to the shader threads so far (tests)
  #[cfg(test)]
  pub(crate) fn shader_compiles_started(&self) -> usize {
    self.engine.shader_compiles().0
  }

  /// Compiles out on the shader threads (tests)
  #[cfg(test)]
  pub(crate) fn shader_compiles_out(&self) -> usize {
    self.engine.shader_compiles().1
  }

  /// How many glyphs of `font` the glyph atlas holds (tests that watch a
  /// freed font's glyphs go)
  #[doc(hidden)]
  pub fn glyph_count(&self, font: crate::core::text::FontId) -> usize {
    self.engine.sprites().map_or(0, |gpu| gpu.glyphs_of(font))
  }

  /// How many glyph pages (and their textures) there are, of every format
  /// (tests that watch an emptied page freed)
  #[doc(hidden)]
  pub fn glyph_page_count(&self) -> usize {
    self
      .engine
      .sprites()
      .map_or(0, |gpu| gpu.glyph_page_count())
  }

  /// How many textures have room in the atlas: a rect on a page or a
  /// standalone texture (tests that watch an image's room freed)
  #[doc(hidden)]
  pub fn atlas_rects(&self) -> usize {
    self.engine.sprites().map_or(0, |gpu| gpu.atlas_rects())
  }

  /// How many GPU resources the shadow atlas has made since the engine
  /// started (its texture, bind groups and edge buffer, each time it grew
  /// or changed quality): tests that watch a settled frame make none
  #[doc(hidden)]
  pub fn shadow_atlas_builds(&self) -> u64 {
    self
      .engine
      .lighting()
      .map_or(0, |lighting| lighting.shadow_atlas_builds())
  }

  /// The tile chunks the batch holds built, each as its layer entity and
  /// chunk, sorted (tests that watch what a view built and culled)
  #[doc(hidden)]
  pub fn tile_chunks(&self) -> Vec<(Entity, IVec2)> {
    let mut chunks: Vec<(Entity, IVec2)> = self
      .engine
      .batch()
      .map(|batch| batch.chunks().built_chunks().collect())
      .unwrap_or_default();
    chunks.sort_by_key(|&(layer, chunk)| (layer, chunk.y, chunk.x));
    chunks
  }

  /// The tile chunks the batch holds built with a tile leaving its cell's
  /// box, each as its layer entity and chunk, sorted: only a layer drawn in
  /// Tiled's order builds its chunks knowing that (benches that hold a map
  /// to that path)
  #[doc(hidden)]
  pub fn spilling_tile_chunks(&self) -> Vec<(Entity, IVec2)> {
    let mut chunks: Vec<(Entity, IVec2)> = self
      .engine
      .batch()
      .map(|batch| batch.chunks().spilling_chunks().collect())
      .unwrap_or_default();
    chunks.sort_by_key(|&(layer, chunk)| (layer, chunk.y, chunk.x));
    chunks
  }

  /// The last frame's tile chunk draws, in draw order, each as its layer
  /// entity, chunk, tileset, and the instances of the tileset's part of the
  /// chunk it draws (the first, and how many) (tests of how a layer's
  /// chunks draw)
  #[doc(hidden)]
  pub fn tile_draws(&self) -> Vec<(Entity, IVec2, u16, u32, u32)> {
    self.engine.tile_drawer().chunk_draws().collect()
  }

  /// One frame's settings work with nothing changed: the engine's change
  /// check and the settings writer's tick (`benches/saves.rs`). Whether the
  /// engine has a settings writer
  #[doc(hidden)]
  pub fn idle_settings(&mut self) -> bool {
    self.engine.apply_settings();
    self.engine.save_settings(web_time::Instant::now());
    self
      .world()
      .contains_resource::<crate::core::settings::persist::SettingsWriter>()
  }

  /// Keeps the saves and the settings file in the folder `dir` on disk from
  /// now on, as a windowed game keeps them in its save folder (made if
  /// missing), in place of the memory store, which [`saves`](Self::saves)
  /// still gives (`benches/saves.rs`, for a write's disk cost)
  #[doc(hidden)]
  pub fn save_to_folder(&mut self, dir: impl Into<std::path::PathBuf>) -> std::io::Result<()> {
    let storage = crate::core::saves::files::FileStorage::new(dir.into())?;
    self
      .world()
      .resource::<crate::core::saves::SaveService>()
      .set_storage(std::sync::Arc::new(storage));
    Ok(())
  }

  /// The last frame's statistics, as the F1 stats show them unsmoothed:
  /// entities, draw calls, sprites submitted (the engine's particles among
  /// them), live particles and the particle budget
  #[doc(hidden)]
  pub fn debug_stats(&self) -> crate::core::diagnostics::DebugStats {
    self.engine.debug_stats().clone()
  }

  /// Print `lines` lines of 80 characters to the console (for
  /// `benches/dev_tools.rs`)
  #[doc(hidden)]
  #[cfg(dev_tools)]
  pub fn console_fill(&mut self, lines: usize) {
    let text = "x".repeat(80);
    if let Some(mut console) = self.world_mut().get_resource_mut::<Console>() {
      for _ in 0..lines {
        console.print(text.as_str());
      }
    }
  }

  /// Open or close the console without its toggle key (for
  /// `benches/dev_tools.rs`)
  #[doc(hidden)]
  #[cfg(dev_tools)]
  pub fn console_open(&mut self, open: bool) {
    if let Some(mut console) = self.world_mut().get_resource_mut::<Console>() {
      console.visible = open;
    }
  }

  /// Run `line` in the console as if typed (it is echoed, then run), and
  /// give the lines it printed after the echo: the command's own, then its
  /// error. A scene change it asks for happens at once; a quit ends the next
  /// step.
  ///
  /// In every build, so a game's command test compiles in a release test run
  /// too. A build without the developer tools (`cargo test --release`) has
  /// no console: there it runs nothing and returns an empty `Vec`, so a
  /// release test run sees no output (check [`DEV_TOOLS`](crate::DEV_TOOLS)
  /// before asserting on the lines).
  pub fn console_run(&mut self, line: &str) -> Vec<String> {
    #[cfg(dev_tools)]
    {
      self.engine.console_run(line)
    }
    #[cfg(not(dev_tools))]
    {
      let _ = line;
      Vec::new()
    }
  }

  /// The console's lines, oldest first (for `tests/e2e/dev_tools.rs`)
  #[doc(hidden)]
  #[cfg(dev_tools)]
  pub fn console_lines(&self) -> Vec<String> {
    self
      .world()
      .get_resource::<Console>()
      .map(|console| console.lines().map(|line| line.text.clone()).collect())
      .unwrap_or_default()
  }

  /// A logger window's reading of this engine's log, with no window: a
  /// `LogFeed` of its log scope, from the oldest record the ring holds (for
  /// `tests/e2e/dev_tools.rs`)
  #[doc(hidden)]
  #[cfg(dev_tools)]
  pub fn log_feed(&self) -> HeadlessLogFeed {
    HeadlessLogFeed(crate::core::windows::log_feed::LogFeed::new(
      self.engine.log_scope(),
    ))
  }

  /// The developer tools' own time in the last frame: the console's tick,
  /// a closed console's check included (the dev windows are drawn by the
  /// window loop, outside a frame) (for `benches/dev_tools.rs`)
  #[doc(hidden)]
  #[cfg(dev_tools)]
  pub fn tools_time(&self) -> Duration {
    self.engine.tools_time()
  }

  /// The last frame's render step on the CPU (building, uploading and
  /// encoding the frame; not the UI pass)
  #[doc(hidden)]
  pub fn render_time(&self) -> Duration {
    self.engine.render_time()
  }

  /// The particle systems' time on the CPU when they last ran: the fixed
  /// step and the unscaled pass together (the profiler's `cpu:particles`),
  /// and the drawer (its `cpu:render:particles`) (`benches/particles.rs`)
  #[doc(hidden)]
  pub fn particle_systems_time(&self) -> (Duration, Duration) {
    self.engine.particle_times()
  }

  /// `calls` runs of the particle systems outside a frame, as an idle
  /// frame runs them (the fixed step, the unscaled pass and the drawer):
  /// their time, altogether, for the no-emitters guard of
  /// `benches/particles.rs`, with no timers of the frame's in the measure
  #[doc(hidden)]
  pub fn idle_particle_systems(&mut self, calls: u32) -> Duration {
    let start = web_time::Instant::now();
    for _ in 0..calls {
      self
        .engine
        .run_particle_systems(&mut self.idle_step, &mut self.idle_unscaled);
    }
    start.elapsed()
  }

  /// The last frame's entity drawer on the CPU: the sprites' and skeletons'
  /// draw items, built from the world (`benches/skeleton.rs`)
  #[doc(hidden)]
  pub fn entity_draw_time(&self) -> Duration {
    self.engine.entity_draw_time()
  }

  /// The last frame's `Batch2D::prepare` on the CPU: the draw list's items
  /// placed and laid into each camera's draws, and the frame's instances,
  /// triangles and meshes uploaded (`benches/skeleton.rs`)
  #[doc(hidden)]
  pub fn batch_prepare_time(&self) -> Duration {
    self.engine.batch_prepare_time()
  }

  /// Timestamp the line corner pass's start and end into `set`, at `at`
  /// and `at + 1`, every frame it runs (`benches/lines.rs`, which counts it
  /// with the world passes); `None` stops it
  #[doc(hidden)]
  pub fn stamp_line_corners(&mut self, stamps: Option<(wgpu::QuerySet, u32)>) {
    if let Some(batch) = self.engine.batch_mut() {
      batch.stamp_corners(stamps);
    }
  }

  /// Whether the last frame ran the line corner pass: a stream of few
  /// points works its corners out in its vertices instead
  /// (`benches/lines.rs`, which then takes no corner stamps)
  #[doc(hidden)]
  pub fn line_corners_built(&self) -> bool {
    self
      .engine
      .batch()
      .is_some_and(|batch| batch.builds_corners())
  }

  /// `calls` runs of the skeletons' frame pass (`pose_new_skeletons`) outside
  /// a frame, on a system initialised once: their time, altogether. A call
  /// looks through the skeletons only if one was added since the last (as a
  /// frame does), so a steady call is the pass's cost with nothing new
  /// (`benches/skeleton.rs`)
  #[doc(hidden)]
  pub fn skeleton_pass_time(&mut self, calls: u32) -> Duration {
    let mut system = self.idle_pose.take().unwrap_or_else(|| {
      let mut system: ScheduleSystem = Box::new(IntoSystem::into_system(
        crate::core::skeleton::pose_new_skeletons,
      ));
      system.initialize(self.engine.world_mut());
      system
    });
    let start = web_time::Instant::now();
    for _ in 0..calls {
      let _ = system.run((), self.engine.world_mut());
    }
    let took = start.elapsed();
    self.idle_pose = Some(system);
    took
  }

  /// The last frame's UI pass on the CPU: the scenes' UI, the node walk,
  /// layout, resolve and the overlays (not the render side)
  #[doc(hidden)]
  pub fn ui_pass_time(&self) -> Duration {
    self.engine.ui_pass_time()
  }
}

/// A logger window's `LogFeed` with no window, from
/// [`HeadlessEngine::log_feed`] (for `tests/e2e/dev_tools.rs`)
#[doc(hidden)]
#[cfg(dev_tools)]
pub struct HeadlessLogFeed(crate::core::windows::log_feed::LogFeed);

#[cfg(dev_tools)]
impl HeadlessLogFeed {
  /// Takes the records logged since the last poll, as the window does each
  /// time it draws; returns how many the filter shows
  pub fn poll(&mut self) -> usize {
    self.0.poll()
  }

  /// Every row kept, oldest first, as the window shows it (`target: message`
  /// after the time, frame, level and origin)
  pub fn rows(&self) -> Vec<String> {
    self
      .0
      .rows()
      .iter()
      .map(crate::core::windows::log_feed::row_text)
      .collect()
  }

  /// How many rows it keeps
  pub fn len(&self) -> usize {
    self.0.rows().len()
  }

  /// Whether it keeps no row
  pub fn is_empty(&self) -> bool {
    self.0.rows().is_empty()
  }

  /// The warnings and errors the ring dropped before the feed read them
  pub fn missed(&self) -> u64 {
    self.0.missed()
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  use crate::core::config::ProjectError;
  use crate::core::error::EngineError;
  use crate::core::scene::{Scene, SceneAction, SceneContext};

  struct EmptyScene;

  impl Scene for EmptyScene {
    fn update(&mut self, _ctx: &mut SceneContext, _dt: f32) -> SceneAction {
      SceneAction::Continue
    }
  }

  #[test]
  fn a_headless_engine_reports_a_project_file_that_cannot_be_read() {
    let result = HeadlessEngine::new(
      EngineBuilder::new()
        .resolution(64, 64)
        .start_scene(EmptyScene)
        .discovered(Err(ProjectError::Read {
          path: "Ryo.toml".into(),
          source: std::io::Error::other("denied"),
        })),
    );
    assert!(matches!(
      result,
      Err(HeadlessError::Project(ProjectError::Read { .. }))
    ));
  }

  #[test]
  fn a_headless_engine_that_failed_has_ended() {
    use crate::core::ecs::ResMut;
    use crate::core::schedule::Phase;

    #[derive(crate::core::ecs::Resource, Default)]
    struct Frames(u32);

    let log = crate::core::testing::capture_log();
    let Some(mut engine) = HeadlessEngine::new_or_skip(
      EngineBuilder::new()
        .resolution(64, 64)
        .start_scene(EmptyScene)
        .insert_resource(Frames::default())
        .add_systems(Phase::First, |mut frames: ResMut<Frames>| frames.0 += 1),
    ) else {
      return;
    };
    engine.step().unwrap();
    engine
      .world_mut()
      .remove_resource::<crate::core::render::Look>();
    assert!(matches!(
      engine.step(),
      Err(HeadlessError::Engine(EngineError::MissingResource("Look")))
    ));
    let frames = engine.world().resource::<Frames>().0;
    // The engine has ended: no later step runs a frame
    for _ in 0..2 {
      assert!(matches!(engine.step(), Ok(StepOutcome::Quit)));
    }
    assert_eq!(engine.world().resource::<Frames>().0, frames);
    // The caller has the error: the engine logged none
    assert_eq!(
      log.count(log::Level::Error),
      0,
      "{:#?}",
      log.warnings_and_errors()
    );
  }

  #[test]
  fn a_step_whose_frame_failed_fatally_or_on_a_resource_returns_its_error_and_ends_the_engine() {
    use crate::core::ecs::ResMut;
    use crate::core::graphics::GpuError;
    use crate::core::schedule::Phase;

    #[derive(crate::core::ecs::Resource, Default)]
    struct Frames(u32);

    let engine = || {
      HeadlessEngine::new_or_skip(
        EngineBuilder::new()
          .resolution(64, 64)
          .start_scene(EmptyScene)
          .insert_resource(Frames::default())
          .add_systems(Phase::First, |mut frames: ResMut<Frames>| frames.0 += 1),
      )
    };
    // No test can make the draw fail fatally, so the outcome is made here
    let Some(mut fatal) = engine() else {
      return;
    };
    let result = fatal.step_result(FrameOutcome::Fatal(GpuError::Surface));
    assert!(
      matches!(result, Err(HeadlessError::Gpu(GpuError::Surface))),
      "{result:?}"
    );
    let Some(mut failed) = engine() else {
      return;
    };
    let result = failed.step_result(FrameOutcome::Failed(EngineError::MissingResource("Look")));
    assert!(
      matches!(
        result,
        Err(HeadlessError::Engine(EngineError::MissingResource("Look")))
      ),
      "{result:?}"
    );
    // Either way the engine has ended: the next step runs no frame
    for mut ended in [fatal, failed] {
      assert!(matches!(ended.step(), Ok(StepOutcome::Quit)));
      assert_eq!(ended.world().resource::<Frames>().0, 0);
    }
  }
}
