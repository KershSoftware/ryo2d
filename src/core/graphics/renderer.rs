//! WGPU renderer for 2D games.
//!
//! This module provides a renderer that:
//! 1. Runs the render pipeline: the world is drawn on the GPU into the game texture
//! 2. Applies lighting and post-processing effects (optional)
//! 3. Composites the UI image (drawn on the GPU by the `ui` pass) last
//! 4. Presents the result with proper letterboxing/scaling

use std::path::PathBuf;
use std::sync::Arc;

#[cfg(not(target_arch = "wasm32"))]
use image::RgbaImage;

/// Default background color for the game framebuffer.
/// This color matches the UI demo background rgb(25, 25, 35) aka #191923.
/// Values are LINEAR (not sRGB) because wgpu applies sRGB encoding to the texture.
/// sRGB to linear conversion: ((srgb + 0.055) / 1.055)^2.4
pub const DEFAULT_BACKGROUND_COLOR: wgpu::Color = wgpu::Color {
  r: 0.0296, // sRGB 25 -> linear
  g: 0.0296, // sRGB 25 -> linear
  b: 0.0473, // sRGB 35 -> linear
  a: 1.0,
};
use winit::window::Window;

use crate::core::capture::{CaptureError, CaptureResult, CapturedFrame, read_texture_rgba};
use crate::core::render::{
  DrawList, EffectStages, FrameInfo, FrameScene, FrameTargets, RenderContext, RenderPipeline,
  TRANSITION_VISIBLE, pass_ids,
};
use crate::core::shaders::{EffectStage, EffectsManager, PostProcessPipeline};

use super::camera_images::CameraImages;
use super::gpu_error::{GpuError, GpuFault, SurfaceAction, SurfaceState, surface_action};
use super::screen::{Presentation, ScreenMapping};
use super::{Compositor, SpriteGpuRenderer};

/// Where finished frames go: the window surface or an offscreen texture.
/// Why a frame was not presented.
#[derive(Debug, Clone)]
pub(crate) enum FrameError {
  /// Nothing to draw into this frame (timeout, occluded window)
  Skip,
  /// The surface must be reconfigured before the next frame
  Reconfigure,
  /// The surface was lost and must be recreated
  Recreate,
  /// Rendering cannot continue
  Fatal(GpuError),
}

enum PresentTarget {
  Surface {
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
  },
  // Only the headless engine draws offscreen, which the web has not
  #[cfg(not(target_arch = "wasm32"))]
  Offscreen { texture: wgpu::Texture },
}

/// The texture an offscreen renderer presents into, read back by `read_frame`
#[cfg(not(target_arch = "wasm32"))]
fn offscreen_target(
  device: &wgpu::Device,
  width: u32,
  height: u32,
  format: wgpu::TextureFormat,
) -> wgpu::Texture {
  device.create_texture(&wgpu::TextureDescriptor {
    label: Some("Offscreen Target"),
    size: wgpu::Extent3d {
      width,
      height,
      depth_or_array_layers: 1,
    },
    mip_level_count: 1,
    sample_count: 1,
    dimension: wgpu::TextureDimension::D2,
    format,
    usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
    view_formats: &[],
  })
}

impl PresentTarget {
  /// The view to draw this frame into, plus the surface texture to present afterwards.
  /// The next frame's texture and view, and whether to reconfigure the
  /// surface after presenting it.
  fn acquire(&self) -> Result<(Option<wgpu::SurfaceTexture>, wgpu::TextureView, bool), FrameError> {
    match self {
      PresentTarget::Surface { surface, .. } => {
        let (state, output) = match surface.get_current_texture() {
          wgpu::CurrentSurfaceTexture::Success(output) => (SurfaceState::Success, Some(output)),
          wgpu::CurrentSurfaceTexture::Suboptimal(output) => {
            (SurfaceState::Suboptimal, Some(output))
          }
          wgpu::CurrentSurfaceTexture::Timeout => (SurfaceState::Timeout, None),
          wgpu::CurrentSurfaceTexture::Occluded => (SurfaceState::Occluded, None),
          wgpu::CurrentSurfaceTexture::Outdated => (SurfaceState::Outdated, None),
          wgpu::CurrentSurfaceTexture::Lost => (SurfaceState::Lost, None),
          wgpu::CurrentSurfaceTexture::Validation => (SurfaceState::Validation, None),
        };
        match (surface_action(state), output) {
          (SurfaceAction::Draw { then_reconfigure }, Some(output)) => {
            let view = output
              .texture
              .create_view(&wgpu::TextureViewDescriptor::default());
            Ok((Some(output), view, then_reconfigure))
          }
          (SurfaceAction::Draw { .. } | SurfaceAction::Skip, _) => Err(FrameError::Skip),
          (SurfaceAction::Reconfigure, _) => Err(FrameError::Reconfigure),
          (SurfaceAction::Recreate, _) => Err(FrameError::Recreate),
          (SurfaceAction::Fatal, _) => Err(FrameError::Fatal(GpuError::Surface)),
        }
      }
      #[cfg(not(target_arch = "wasm32"))]
      PresentTarget::Offscreen { texture } => Ok((
        None,
        texture.create_view(&wgpu::TextureViewDescriptor::default()),
        false,
      )),
    }
  }

  fn format(&self) -> wgpu::TextureFormat {
    match self {
      PresentTarget::Surface { config, .. } => config.format,
      #[cfg(not(target_arch = "wasm32"))]
      PresentTarget::Offscreen { texture } => texture.format(),
    }
  }
}

/// Construction inputs that differ between window and offscreen renderers.
struct RendererParts {
  #[cfg(all(dev_tools, not(target_arch = "wasm32")))]
  instance: Option<wgpu::Instance>,
  adapter: Option<wgpu::Adapter>,
  device: Arc<wgpu::Device>,
  queue: Arc<wgpu::Queue>,
  target: PresentTarget,
  mapping: ScreenMapping,
  presentation_blocks: bool,
}

/// The present mode for `vsync`: on, `Fifo`, which waits for the display
/// (every surface supports it); off, `Mailbox`, else `Immediate`, else `Fifo`
pub(crate) fn present_mode_for(vsync: bool, supported: &[wgpu::PresentMode]) -> wgpu::PresentMode {
  let off = [wgpu::PresentMode::Mailbox, wgpu::PresentMode::Immediate];
  match off.into_iter().find(|mode| supported.contains(mode)) {
    Some(mode) if !vsync => mode,
    _ => wgpu::PresentMode::Fifo,
  }
}

/// How the window renderer is set up.
#[derive(Debug, Clone, Copy)]
pub struct RendererSettings {
  pub presentation: Presentation,
  pub vsync: Option<bool>,
}

/// Handles wgpu rendering of the game texture to screen.
pub struct WgpuRenderer {
  // Only set for window renderers (dev windows create extra surfaces from them)
  #[cfg(all(dev_tools, not(target_arch = "wasm32")))]
  instance: Option<wgpu::Instance>,
  adapter: Option<wgpu::Adapter>,
  target: PresentTarget,
  device: std::sync::Arc<wgpu::Device>,
  queue: std::sync::Arc<wgpu::Queue>,
  // The game texture the world passes draw into
  texture: wgpu::Texture,
  texture_view: wgpu::TextureView,
  // Final composite (scene + UI overlay to the target) and its shared resources
  compositor: Compositor,
  // The window cameras' own images, placed in the scene image each frame
  camera_images: CameraImages,
  // Lighting output, kept between frames and recreated with the game texture
  lit_texture: wgpu::Texture,
  lit_texture_view: wgpu::TextureView,
  // Screen space and the window: the scene renders at `render_size()`
  mapping: ScreenMapping,
  // The display effect stage; its buffer A is the display image
  display_effects: PostProcessPipeline,
  // The HDR effect stage, in the scene format
  hdr_effects: PostProcessPipeline,
  // Whether presentation blocks until vsync (Fifo mode)
  // When true, manual frame limiting should be skipped to avoid double-waiting
  presentation_blocks: bool,
  // Offscreen target for frame capture, created on first capture
  capture_texture: Option<wgpu::Texture>,
  // Composite every frame into `capture_texture` for `read_scene` (headless)
  keep_scene: bool,
  // Whether `capture_texture` holds the last frame's scene
  scene_current: bool,
  // Destination for the capture requested for the next presented frame
  pending_capture: Option<PathBuf>,
  // Result of the latest capture, collected by the engine
  capture_result: Option<CaptureResult<CapturedFrame>>,
  // Errors reported by the device's callbacks, picked up by the next frame
  fault: GpuFault,
  // The surface was suboptimal: reconfigure it after this frame
  needs_reconfigure: bool,
  // Whether the last frame blended the UI image (drawn or kept)
  ui_drawn: bool,
  // How long the last frame waited for the surface's next image (vsync
  // paces it; an offscreen target does not wait)
  acquire_wait: std::time::Duration,
}

/// Create the persistent lighting output texture at game resolution.
fn create_lit_texture(
  device: &wgpu::Device,
  width: u32,
  height: u32,
) -> (wgpu::Texture, wgpu::TextureView) {
  let texture = device.create_texture(&wgpu::TextureDescriptor {
    label: Some("Lit Scene Texture"),
    size: wgpu::Extent3d {
      width,
      height,
      depth_or_array_layers: 1,
    },
    mip_level_count: 1,
    sample_count: 1,
    dimension: wgpu::TextureDimension::D2,
    format: crate::core::render::SCENE_FORMAT,
    usage: wgpu::TextureUsages::RENDER_ATTACHMENT
      | wgpu::TextureUsages::TEXTURE_BINDING
      | wgpu::TextureUsages::COPY_SRC, // Allow copying to post-process texture
    view_formats: &[],
  });
  let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
  (texture, view)
}

impl WgpuRenderer {
  /// Create a new renderer.
  ///
  /// # Arguments
  /// - `window`: The window to render to
  /// - `presentation`: how the world reaches the window
  /// - `vsync`: `Some(true)` or `None` = Fifo (waits for the display); `Some(false)` = Mailbox, else Immediate
  pub async fn new(window: Arc<Window>, settings: RendererSettings) -> Result<Self, GpuError> {
    let RendererSettings {
      presentation,
      vsync,
    } = settings;
    let size = window.inner_size();
    let mapping = ScreenMapping::new(
      presentation,
      (size.width, size.height),
      window.scale_factor(),
    );

    // Create wgpu instance
    let mut descriptor =
      wgpu::InstanceDescriptor::new_with_display_handle(Box::new(Arc::clone(&window)));
    descriptor.backends = wgpu::Backends::all();
    let instance = wgpu::Instance::new(descriptor);

    let surface = instance
      .create_surface(window)
      .map_err(|e| GpuError::CreateSurface(Arc::new(e)))?;

    // Request adapter
    let adapter = instance
      .request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::default(),
        compatible_surface: Some(&surface),
        force_fallback_adapter: false,
        apply_limit_buckets: false,
      })
      .await
      .map_err(|e| GpuError::NoAdapter(Arc::new(e)))?;

    // Request device and queue (wrapped in Arc for sharing with profiler window)
    let (device, queue) = adapter
      .request_device(&wgpu::DeviceDescriptor {
        label: Some("Ryo2D Device"),
        required_features: wgpu::Features::empty(),
        required_limits: wgpu::Limits::default(),
        memory_hints: Default::default(),
        experimental_features: wgpu::ExperimentalFeatures::disabled(),
        trace: wgpu::Trace::Off,
      })
      .await
      .map_err(|e| GpuError::RequestDevice(Arc::new(e)))?;
    // Errors no scope catches, and a lost device, end the run at the next frame
    let fault = GpuFault::default();
    let uncaptured = fault.clone();
    device.on_uncaptured_error(Arc::new(move |error: wgpu::Error| {
      uncaptured.record(GpuError::Fault(Arc::new(error)));
    }));
    let lost = fault.clone();
    device.set_device_lost_callback(move |reason, message| {
      lost.record(GpuError::DeviceLost { reason, message });
    });
    let device = std::sync::Arc::new(device);
    let queue = std::sync::Arc::new(queue);

    // Configure surface
    let surface_caps = surface.get_capabilities(&adapter);
    let surface_format = surface_caps
      .formats
      .iter()
      .find(|f| f.is_srgb())
      .copied()
      .or_else(|| surface_caps.formats.first().copied())
      .ok_or(GpuError::NoSurfaceFormat)?;

    // With vsync off, presenting does not wait: the engine paces the frames
    // to target_fps
    let present_mode = present_mode_for(vsync.unwrap_or(true), &surface_caps.present_modes);

    let config = wgpu::SurfaceConfiguration {
      usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
      format: surface_format,
      width: size.width.max(1),
      height: size.height.max(1),
      present_mode,
      alpha_mode: surface_caps
        .alpha_modes
        .first()
        .copied()
        .unwrap_or(wgpu::CompositeAlphaMode::Auto),
      view_formats: vec![],
      desired_maximum_frame_latency: 2,
      color_space: wgpu::SurfaceColorSpace::Auto,
    };
    surface.configure(&device, &config);
    let mut renderer = Self::from_parts(RendererParts {
      #[cfg(all(dev_tools, not(target_arch = "wasm32")))]
      instance: Some(instance),
      adapter: Some(adapter),
      device,
      queue,
      target: PresentTarget::Surface { surface, config },
      mapping,
      presentation_blocks: present_mode == wgpu::PresentMode::Fifo,
    });
    renderer.fault = fault;
    Ok(renderer)
  }

  /// Create a renderer that draws into an offscreen texture instead of a window.
  ///
  /// The target is `width × height` (the game resolution), so frames are never
  /// letterboxed. Read them back with [`read_frame`](Self::read_frame).
  #[cfg(test)]
  pub fn new_offscreen(
    device: Arc<wgpu::Device>,
    queue: Arc<wgpu::Queue>,
    width: u32,
    height: u32,
  ) -> Self {
    Self::new_offscreen_with_format(
      device,
      queue,
      width,
      height,
      wgpu::TextureFormat::Rgba8UnormSrgb,
    )
  }

  /// [`new_offscreen`](Self::new_offscreen) with a chosen target format
  /// (tests of non-sRGB output).
  #[cfg(test)]
  pub fn new_offscreen_with_format(
    device: Arc<wgpu::Device>,
    queue: Arc<wgpu::Queue>,
    width: u32,
    height: u32,
    format: wgpu::TextureFormat,
  ) -> Self {
    let mapping = ScreenMapping::new(Presentation::ResolutionIndependent, (width, height), 1.0);
    Self::new_offscreen_mapped(device, queue, mapping, format)
  }

  /// An offscreen renderer standing in for a window of `mapping`'s physical
  /// size.
  #[cfg(not(target_arch = "wasm32"))]
  pub(crate) fn new_offscreen_mapped(
    device: Arc<wgpu::Device>,
    queue: Arc<wgpu::Queue>,
    mapping: ScreenMapping,
    format: wgpu::TextureFormat,
  ) -> Self {
    let (width, height) = mapping.physical_size();
    let texture = offscreen_target(&device, width, height, format);
    Self::from_parts(RendererParts {
      #[cfg(all(dev_tools, not(target_arch = "wasm32")))]
      instance: None,
      adapter: None,
      device,
      queue,
      target: PresentTarget::Offscreen { texture },
      mapping,
      presentation_blocks: false,
    })
  }

  /// Read the last frame drawn to an offscreen target: the window, bars
  /// included.
  ///
  /// Window renderers can't read their surface back; use
  /// [`request_capture`](Self::request_capture) instead.
  #[cfg(not(target_arch = "wasm32"))]
  pub fn read_frame(&self) -> CaptureResult<RgbaImage> {
    match &self.target {
      PresentTarget::Offscreen { texture } => read_texture_rgba(&self.device, &self.queue, texture),
      PresentTarget::Surface { .. } => Err(CaptureError::readback(
        "window surfaces can't be read back; use request_capture",
      )),
    }
  }

  /// Build the textures, pipelines and buffers shared by every target type.
  fn from_parts(parts: RendererParts) -> Self {
    let RendererParts {
      #[cfg(all(dev_tools, not(target_arch = "wasm32")))]
      instance,
      adapter,
      device,
      queue,
      target,
      mapping,
      presentation_blocks,
    } = parts;
    let target_format = target.format();
    let (game_width, game_height) = mapping.render_size();
    // The engine sets the UI image's size with the mapping (`set_mapping`)
    let (ui_width, ui_height) = mapping.render_size();

    // Create the game texture (where the world is drawn)
    let texture = device.create_texture(&wgpu::TextureDescriptor {
      label: Some("Game Texture"),
      size: wgpu::Extent3d {
        width: game_width,
        height: game_height,
        depth_or_array_layers: 1,
      },
      mip_level_count: 1,
      sample_count: 1,
      dimension: wgpu::TextureDimension::D2,
      format: crate::core::render::SCENE_FORMAT,
      usage: wgpu::TextureUsages::TEXTURE_BINDING
        | wgpu::TextureUsages::COPY_DST
        | wgpu::TextureUsages::COPY_SRC // Allow copying from this texture for post-processing
        | wgpu::TextureUsages::RENDER_ATTACHMENT, // Allow GPU sprite rendering to this texture
      view_formats: &[],
    });

    let texture_view = texture.create_view(&wgpu::TextureViewDescriptor::default());

    let compositor = Compositor::new(&device, target_format, ui_width, ui_height);
    let camera_images = CameraImages::new(&device, crate::core::render::SCENE_FORMAT);
    let (lit_texture, lit_texture_view) = create_lit_texture(&device, game_width, game_height);

    // Fill the game texture with a dark charcoal background, which is presented
    // immediately to prevent a flash on startup
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
      label: Some("Initial Game Texture Clear"),
    });
    {
      let _clear = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("Initial Game Texture Clear"),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
          view: &texture_view,
          depth_slice: None,
          resolve_target: None,
          ops: wgpu::Operations {
            // sRGB 45 grey in linear light
            load: wgpu::LoadOp::Clear(wgpu::Color {
              r: 0.0262,
              g: 0.0262,
              b: 0.0262,
              a: 1.0,
            }),
            store: wgpu::StoreOp::Store,
          },
        })],
        depth_stencil_attachment: None,
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
      });
    }
    queue.submit(std::iter::once(encoder.finish()));

    // Create the display effect stage
    let display_effects = PostProcessPipeline::new(
      &device,
      game_width,
      game_height,
      wgpu::TextureFormat::Rgba8UnormSrgb,
    );

    let hdr_effects = PostProcessPipeline::new(
      &device,
      game_width,
      game_height,
      crate::core::render::SCENE_FORMAT,
    );

    let mut renderer = WgpuRenderer {
      #[cfg(all(dev_tools, not(target_arch = "wasm32")))]
      instance,
      adapter,
      device,
      queue,
      target,
      texture,
      texture_view,
      compositor,
      camera_images,
      lit_texture,
      lit_texture_view,
      mapping,
      display_effects,
      hdr_effects,
      presentation_blocks,
      capture_texture: None,
      keep_scene: false,
      scene_current: false,
      pending_capture: None,
      capture_result: None,
      fault: GpuFault::default(),
      needs_reconfigure: false,
      ui_drawn: false,
      acquire_wait: std::time::Duration::ZERO,
    };

    // Initialize viewport transform
    renderer.update_viewport_transform();

    renderer
  }

  /// How screen space maps to the window.
  pub fn mapping(&self) -> ScreenMapping {
    self.mapping
  }

  /// The size the scene renders at, in pixels.
  pub fn render_size(&self) -> (u32, u32) {
    self.mapping.render_size()
  }

  /// The size of screen space (what the world's projection and the UI span).
  pub fn screen_size(&self) -> glam::Vec2 {
    self.mapping.screen_size()
  }

  /// Check if presentation blocks until vsync (Fifo mode).
  ///
  /// When this returns true, manual frame limiting should be skipped
  /// to avoid double-waiting (vsync already limits framerate).
  pub fn presentation_blocks(&self) -> bool {
    self.presentation_blocks
  }

  /// Get a reference to the wgpu device.
  ///
  /// Used by GPU sprite renderer for creating resources.
  pub fn device(&self) -> &wgpu::Device {
    &self.device
  }

  /// Get a shared reference to the wgpu device.
  ///
  /// Used for creating additional rendering contexts (e.g., profiler window).
  pub fn device_arc(&self) -> std::sync::Arc<wgpu::Device> {
    std::sync::Arc::clone(&self.device)
  }

  /// Get a reference to the wgpu queue.
  ///
  /// Used by GPU sprite renderer for uploading data.
  pub fn queue(&self) -> &wgpu::Queue {
    &self.queue
  }

  /// Get a shared reference to the wgpu queue.
  ///
  /// Used for creating additional rendering contexts (e.g., profiler window).
  pub fn queue_arc(&self) -> std::sync::Arc<wgpu::Queue> {
    std::sync::Arc::clone(&self.queue)
  }

  /// Get a reference to the wgpu adapter (window renderers only).
  ///
  /// Used for creating additional surfaces (e.g., profiler window).
  #[cfg(all(dev_tools, not(target_arch = "wasm32")))]
  pub fn adapter(&self) -> Option<&wgpu::Adapter> {
    self.adapter.as_ref()
  }

  /// Get a reference to the wgpu instance (window renderers only).
  ///
  /// Used for creating additional surfaces (e.g., profiler window).
  #[cfg(all(dev_tools, not(target_arch = "wasm32")))]
  pub fn instance(&self) -> Option<&wgpu::Instance> {
    self.instance.as_ref()
  }

  /// The format the world renders in: linear HDR
  pub fn game_texture_format(&self) -> wgpu::TextureFormat {
    crate::core::render::SCENE_FORMAT
  }

  /// Resize the window target, keeping the presentation, scale factor and
  /// UI image (the engine sizes that with the next mapping). A zero side (a
  /// minimised window) is ignored.
  pub fn resize(&mut self, new_width: u32, new_height: u32) {
    if new_width == 0 || new_height == 0 {
      return;
    }
    let ui_image = self.compositor.ui_size();
    self.set_mapping(
      self.mapping.with_physical((new_width, new_height)),
      ui_image,
    );
  }

  /// Turns vsync on (presenting waits for the display) or off: the window
  /// surface is reconfigured with the present mode for it. An offscreen
  /// target has no present mode, and the browser paces the web's frames, so
  /// both do nothing.
  pub fn set_vsync(&mut self, vsync: bool) {
    if cfg!(target_arch = "wasm32") {
      return;
    }
    let (PresentTarget::Surface { surface, config }, Some(adapter)) =
      (&mut self.target, &self.adapter)
    else {
      return;
    };
    let mode = present_mode_for(vsync, &surface.get_capabilities(adapter).present_modes);
    if mode != config.present_mode {
      config.present_mode = mode;
      surface.configure(&self.device, config);
    }
    self.presentation_blocks = mode == wgpu::PresentMode::Fifo;
  }

  /// Follow a new mapping with a UI image of `ui_image` pixels: reconfigure
  /// the window target when its physical size changed, recreate the
  /// scene-sized textures when the render size changed and the UI image
  /// when its size changed, and move the composite rectangle.
  pub fn set_mapping(&mut self, mapping: ScreenMapping, ui_image: (u32, u32)) {
    let (width, height) = mapping.physical_size();
    let resized = mapping.physical_size() != self.mapping.physical_size();
    match &mut self.target {
      PresentTarget::Surface { surface, config } => {
        if resized {
          config.width = width;
          config.height = height;
        }
        // At the same size, reconfiguring is how a lost or outdated surface
        // comes back
        surface.configure(&self.device, config);
      }
      // An offscreen target stands in for the window
      #[cfg(not(target_arch = "wasm32"))]
      PresentTarget::Offscreen { texture } => {
        if resized {
          *texture = offscreen_target(&self.device, width, height, texture.format());
        }
      }
    }
    let old = std::mem::replace(&mut self.mapping, mapping);
    if old.render_size() != mapping.render_size() {
      let (width, height) = mapping.render_size();
      self.recreate_scene_targets(width, height);
    }
    let ui_image = (ui_image.0.max(1), ui_image.1.max(1));
    if self.compositor.ui_size() != ui_image {
      self
        .compositor
        .resize_ui(&self.device, ui_image.0, ui_image.1);
    }
    self.update_viewport_transform();
  }

  /// Recreate every texture the scene renders into at `width`x`height`.
  fn recreate_scene_targets(&mut self, new_width: u32, new_height: u32) {
    // Recreate texture with new size
    self.texture = self.device.create_texture(&wgpu::TextureDescriptor {
      label: Some("Game Texture"),
      size: wgpu::Extent3d {
        width: new_width,
        height: new_height,
        depth_or_array_layers: 1,
      },
      mip_level_count: 1,
      sample_count: 1,
      dimension: wgpu::TextureDimension::D2,
      format: crate::core::render::SCENE_FORMAT,
      usage: wgpu::TextureUsages::TEXTURE_BINDING
        | wgpu::TextureUsages::COPY_DST
        | wgpu::TextureUsages::COPY_SRC
        | wgpu::TextureUsages::RENDER_ATTACHMENT,
      view_formats: &[],
    });

    self.texture_view = self
      .texture
      .create_view(&wgpu::TextureViewDescriptor::default());

    (self.lit_texture, self.lit_texture_view) =
      create_lit_texture(&self.device, new_width, new_height);
    self
      .display_effects
      .resize(&self.device, new_width, new_height);
    self.hdr_effects.resize(&self.device, new_width, new_height);
    self.compositor.forget_sources();

    // Recreated at the new size on the next capture
    self.capture_texture = None;
    self.scene_current = false;
  }

  /// Point the composite at the screen rectangle in the window.
  fn update_viewport_transform(&mut self) {
    self
      .compositor
      .set_viewport_transform(&self.queue, self.mapping.ndc_rect());
  }

  /// Keep every frame's scene image (scene and UI before the letterbox, at
  /// [`render_size`](Self::render_size)) for [`read_scene`](Self::read_scene).
  #[cfg(not(target_arch = "wasm32"))]
  pub(crate) fn keep_scene_image(&mut self) {
    self.keep_scene = true;
  }

  /// The last frame's scene image, kept by
  /// [`keep_scene_image`](Self::keep_scene_image).
  #[cfg(not(target_arch = "wasm32"))]
  pub(crate) fn read_scene(&self) -> CaptureResult<RgbaImage> {
    match &self.capture_texture {
      Some(texture) if self.scene_current => read_texture_rgba(&self.device, &self.queue, texture),
      _ => Err(CaptureError::readback(
        "no scene image kept for the last frame",
      )),
    }
  }

  /// The UI image's epoch (`Compositor::ui_epoch`)
  pub(crate) fn ui_image_epoch(&self) -> u64 {
    self.compositor.ui_epoch()
  }

  /// Whether the last frame blended the UI image (drawn by its `ui` pass,
  /// or kept)
  pub(crate) fn ui_drawn(&self) -> bool {
    self.ui_drawn
  }

  /// Bring both effect stages' custom effects in line with the shader
  /// store: the shaders freed since the last frame (`removed`) go at once,
  /// with their pipelines, and new versions made off the main thread take
  /// over. Call once a frame, before anything draws
  pub(crate) fn sync_shaders(
    &mut self,
    removed: &[crate::core::asset::AssetId<crate::core::ecs::Shader>],
    shaders: &crate::core::asset::Assets<crate::core::ecs::Shader>,
  ) {
    self
      .hdr_effects
      .sync_shaders(&self.device, removed, shaders);
    self
      .display_effects
      .sync_shaders(&self.device, removed, shaders);
  }

  /// Whether the effect shader `id` waits to run at its current version in
  /// either stage (tests and benches)
  #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
  pub(crate) fn custom_effect_pending(
    &self,
    id: crate::core::asset::AssetId<crate::core::ecs::Shader>,
    shaders: &crate::core::asset::Assets<crate::core::ecs::Shader>,
  ) -> bool {
    self.hdr_effects.custom_pending(id, shaders) || self.display_effects.custom_pending(id, shaders)
  }

  /// Both effect stages' shader threads' gates (tests)
  #[cfg(test)]
  pub(crate) fn compile_gates(&self) -> [Arc<crate::core::shaders::compile::CompileGate>; 2] {
    [
      self.hdr_effects.compile_gate(),
      self.display_effects.compile_gate(),
    ]
  }

  /// Compiles sent to both effect stages' shader threads, and how many are
  /// out (tests)
  #[cfg(test)]
  pub(crate) fn effect_compiles(&self) -> (usize, usize) {
    let (hdr, display) = (self.hdr_effects.compiles(), self.display_effects.compiles());
    (
      hdr.0 + display.0,
      usize::from(hdr.1) + usize::from(display.1),
    )
  }

  /// How many pipelines the custom effects of both stages have (tests)
  // The headless engine reads it, which the web has not
  #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
  pub(crate) fn custom_effect_pipeline_count(&self) -> usize {
    self.hdr_effects.custom_pipeline_count() + self.display_effects.custom_pipeline_count()
  }

  /// Render a frame by running `pipeline`'s passes on one encoder.
  pub(crate) fn render_frame(
    &mut self,
    pipeline: &mut RenderPipeline,
    mut scene: FrameScene<'_>,
  ) -> Result<(), FrameError> {
    self.ui_drawn = false;
    let ui_kept = scene.ui_kept;
    let asked = web_time::Instant::now();
    let acquired = self.target.acquire();
    self.acquire_wait = asked.elapsed();
    let (output, view, then_reconfigure) = acquired?;
    self.needs_reconfigure |= then_reconfigure;
    let capture_path = self.prepare_capture();
    let screen = self.mapping.screen_size();
    let (render_width, render_height) = self.mapping.render_size();
    let frame = FrameInfo {
      screen_width: screen.x,
      screen_height: screen.y,
      render_width,
      render_height,
      world: !scene.draw_list.items().is_empty(),
      lighting: scene.lighting.is_some(),
      hdr_effects: scene.effects.has_active_effects_in(EffectStage::Hdr),
      effects: scene.effects.has_active_effects_in(EffectStage::Display),
      ui: scene.ui_frame.is_some(),
      transition: scene.overlay.1 > TRANSITION_VISIBLE,
      capture: capture_path.is_some() || self.keep_scene,
    };
    // The UI image matches what the UI was drawn for (a renderer resized on
    // its own keeps its old UI image until the engine's next mapping)
    if frame.ui && self.compositor.ui_size() != scene.ui_size {
      let (width, height) = scene.ui_size;
      self.compositor.resize_ui(&self.device, width, height);
    }
    let sprites = scene.sprites;
    self
      .camera_images
      .sync(&self.device, scene.cameras, |target| {
        sprites.target_image(target)
      });
    let mut encoder = self
      .device
      .create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("Frame Encoder"),
      });
    // The shadowed lights' maps, once a frame, before any camera pass reads
    // them (internal work, not a pass of the pipeline)
    if let Some(lighting) = scene.lighting.as_mut() {
      lighting.renderer.encode_shadows(&mut encoder, &self.queue);
    }
    // Every line corner, once a frame, before any camera pass draws a line
    // (internal work, skipped with no lines)
    if let Some(batch) = scene.batch {
      batch.encode_corners(&mut encoder);
    }
    let captured;
    let ui_drawn;
    {
      let targets = FrameTargets {
        game: &self.texture,
        game_view: &self.texture_view,
        lit: &self.lit_texture,
        lit_view: &self.lit_texture_view,
        compositor: &self.compositor,
        camera_images: &self.camera_images,
        output_view: &view,
        capture: (capture_path.is_some() || self.keep_scene)
          .then_some(self.capture_texture.as_ref())
          .flatten(),
      };
      let mut ctx = RenderContext::new(
        &self.device,
        &self.queue,
        &mut encoder,
        frame,
        targets,
        scene,
        EffectStages {
          hdr: &mut self.hdr_effects,
          display: &mut self.display_effects,
        },
      );
      // A kept UI image is blended as it is, unless the game turned the
      // `ui` pass off
      ctx.ui_drawn = ui_kept && pipeline.is_enabled(pass_ids::UI) == Some(true);
      pipeline.execute(&mut ctx);
      captured = ctx.captured;
      ui_drawn = ctx.ui_drawn;
    }
    self.ui_drawn = ui_drawn;
    {
      // The frame's writes (a spread's bands among them) go with it
      crate::profile_scope!("cpu:render:submit");
      self.queue.submit(std::iter::once(encoder.finish()));
    }
    if let Some(output) = output {
      self.queue.present(output);
    }
    self.scene_current = captured;
    // Only read back what the capture pass drew; otherwise the texture is stale or blank
    if captured {
      self.finish_capture(capture_path);
    } else if capture_path.is_some() {
      self.capture_result = Some(Err(CaptureError::readback("capture pass did not run")));
    }
    Ok(())
  }

  /// Render a frame with no sprites, trails, lights, effects or UI.
  ///
  /// Used to put something on screen before the engine's renderers exist.
  pub(crate) fn render_blank_frame(
    &mut self,
    pipeline: &mut RenderPipeline,
  ) -> Result<(), FrameError> {
    let sprites = SpriteGpuRenderer::new(&self.device, &self.queue);
    let effects = EffectsManager::new();
    let look = crate::core::render::Look::default();
    let images = crate::core::asset::Assets::new();
    let draw_list = DrawList::default();
    let scene = FrameScene {
      sprites: &sprites,
      batch: None,
      draw_list: &draw_list,
      lighting: None,
      effects: &effects,
      look: &look,
      images: &images,
      shaders: crate::core::ecs::no_shaders(),
      server: None,
      ui_frame: None,
      ui_size: self.compositor.ui_size(),
      ui_kept: false,
      cameras: &[],
      time: 0.0,
      overlay: ([0; 3], 0.0),
    };
    self.render_frame(pipeline, scene)
  }

  /// Capture the next presented frame (scene and UI before the letterbox, at
  /// the render size) to `path`.
  ///
  /// Replaces any pending request. Collect the outcome with
  /// [`take_capture_result`](Self::take_capture_result) after rendering.
  /// Whether the surface asked to be reconfigured (and forget the request).
  pub(crate) fn take_needs_reconfigure(&mut self) -> bool {
    std::mem::take(&mut self.needs_reconfigure)
  }

  /// How long the last frame waited for the window's next image to draw
  /// into: vsync's pacing, not work
  pub(crate) fn acquire_wait(&self) -> std::time::Duration {
    self.acquire_wait
  }

  /// How many window cameras have an image of their own.
  #[cfg(test)]
  pub(crate) fn camera_image_count(&self) -> usize {
    self.camera_images.len()
  }

  /// A GPU error a device callback reported since the last call.
  pub(crate) fn take_fault(&self) -> Option<GpuError> {
    self.fault.take()
  }

  pub fn request_capture(&mut self, path: PathBuf) {
    self.pending_capture = Some(path);
  }

  /// Take the result of the latest capture, if one ran since the last call.
  pub fn take_capture_result(&mut self) -> Option<CaptureResult<CapturedFrame>> {
    self.capture_result.take()
  }

  /// Take the pending request and make sure the capture texture matches the
  /// render size (also when the scene image is kept every frame).
  fn prepare_capture(&mut self) -> Option<PathBuf> {
    let path = self.pending_capture.take();
    if path.is_none() && !self.keep_scene {
      return None;
    }
    let (width, height) = self.mapping.render_size();
    let up_to_date = self
      .capture_texture
      .as_ref()
      .is_some_and(|t| t.width() == width && t.height() == height);
    if !up_to_date {
      self.capture_texture = Some(self.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("Frame Capture Texture"),
        size: wgpu::Extent3d {
          width,
          height,
          depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        // Must match the output target's format (window surface or offscreen
        // texture): the final-composite pipelines target it
        format: self.target.format(),
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
      }));
    }
    path
  }

  /// Read the capture texture back once the frame's commands were submitted.
  fn finish_capture(&mut self, path: Option<PathBuf>) {
    let Some(path) = path else {
      return;
    };
    let result = match &self.capture_texture {
      Some(texture) => read_texture_rgba(&self.device, &self.queue, texture)
        .map(|image| CapturedFrame { image, path }),
      None => Err(CaptureError::readback("capture texture missing")),
    };
    self.capture_result = Some(result);
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn a_new_render_size_recreates_every_scene_texture() {
    let Ok((device, queue)) = crate::core::testing::shared_gpu() else {
      return; // no GPU on this machine
    };
    let mut renderer = WgpuRenderer::new_offscreen(device, queue, 64, 48);
    renderer.resize(96, 80);

    let size = |t: &wgpu::Texture| (t.width(), t.height());
    assert_eq!(size(&renderer.texture), (96, 80));
    assert_eq!(size(&renderer.lit_texture), (96, 80));
    // The UI image is the engine's to size, with the mapping
    assert_eq!(renderer.compositor.ui_size(), (64, 48));
    renderer.set_mapping(renderer.mapping(), (100, 40));
    assert_eq!(renderer.compositor.ui_size(), (100, 40));
    let post = &renderer.display_effects;
    assert_eq!(size(post.texture_a()), (96, 80));
    assert_eq!(size(post.texture_b()), (96, 80));

    // Resizing must keep the usages the textures were created with
    assert!(
      post
        .texture_a()
        .usage()
        .contains(wgpu::TextureUsages::COPY_SRC)
    );
    assert!(
      post
        .texture_b()
        .usage()
        .contains(wgpu::TextureUsages::COPY_SRC)
    );

    renderer
      .render_blank_frame(&mut RenderPipeline::default_2d())
      .expect("render after resize");
  }

  #[test]
  fn a_zero_size_resize_is_ignored() {
    let Ok((device, queue)) = crate::core::testing::shared_gpu() else {
      return; // no GPU on this machine
    };
    let mut renderer = WgpuRenderer::new_offscreen(device, queue, 64, 48);
    renderer.resize(0, 0);
    renderer.resize(0, 10);
    renderer.resize(10, 0);

    assert_eq!(renderer.render_size(), (64, 48));
    assert_eq!(
      (renderer.texture.width(), renderer.texture.height()),
      (64, 48)
    );
  }

  #[test]
  fn capture_without_the_capture_pass_reports_an_error() {
    let Ok((device, queue)) = crate::core::testing::shared_gpu() else {
      return; // no GPU on this machine
    };
    let mut renderer = WgpuRenderer::new_offscreen(device, queue, 32, 32);
    let mut pipeline = RenderPipeline::default_2d();
    pipeline
      .set_enabled(crate::core::render::pass_ids::CAPTURE, false)
      .expect("capture pass exists");

    renderer.request_capture(std::env::temp_dir().join("ryo2d-capture-disabled.png"));
    renderer.render_blank_frame(&mut pipeline).expect("render");

    let result = renderer.take_capture_result().expect("a capture result");
    assert!(
      matches!(result, Err(CaptureError::Readback(_))),
      "capture should report an error, got ok: {}",
      result.is_ok()
    );
  }
}
