//! Drawing the world: scene GPU sprites, entities, trails, lines, lights and
//! overlays into the frame's draw list, then the render pipeline.

use web_time::Instant;

use super::{Diagnostics, Engine, GpuState, PresentOutcome, SceneHost, UiPassState, WindowState};
use crate::core::asset::{Asset, AssetEvent, AssetId};
use crate::core::capture::CaptureState;
use crate::core::diagnostics::{DebugConfig, DebugStats, OverlayFlags, overlay_shapes};
use crate::core::ecs::interpolate::render_global;
use crate::core::ecs::kernel::{MessageCursor, Messages};
use crate::core::ecs::kernel::{QueryState, SystemIdMarker};
use crate::core::ecs::{
  DetectChangesMut, DrawLift, Entity, Floor, GlobalTransform, IsResource, Mut, Observer,
  PreviousGlobalTransform, Vec2, World, shaders_of,
};
use crate::core::graphics::camera_gpu::CameraGlobals;
use crate::core::graphics::camera_mut::main_view;
use crate::core::graphics::renderer::FrameError;
use crate::core::graphics::{
  Camera2d, CameraView, GpuRenderContext, Image, Presentation, RenderLayers, RenderTargets,
  ScreenMapping, SpriteGpuRenderer, WgpuRenderer, images_of,
};
use crate::core::graphics::{ParallaxLayer, parallax};
use crate::core::lighting::{
  FrameLight, Light2D, LightOccluder2D, LightingRenderer, LightingSettings, OccluderIndex,
  ShadowQuality,
};
use crate::core::particles::{DEFAULT_PARTICLE_BUDGET, ParticleStore};
use crate::core::render::batch::{
  Batch2D, Filter, LineLook, line_points, push_polyline, trail_points,
};
use crate::core::render::text::{
  TextSources, TextTargets, WorldTextFrame, emit_world_text, layout_world_text, prewarm,
};
use crate::core::render::tiles::TileLayerFrame;
use crate::core::render::ui::{UI_CAMERA, ui_view};
use crate::core::render::ui_renderer::UiFrame;
use crate::core::render::ui_retain::{StampSources, UiRenderEnv, shown_version};
use crate::core::render::{
  DebugDraw, DrawKind, FrameScene, LightingFrame, RenderPipeline, SpriteLook, SpriteShading,
  UiRenderStats,
};
use crate::core::settings::Settings;
use crate::core::shaders::EffectsManager;
use crate::core::text::{Fonts, TextEffects, TextIcons};
use crate::core::time::Time;
use crate::core::trail::{Line2D, Trail2D};
use crate::profile_scope;

/// What drawing a frame keeps from one frame to the next: the drawers, the
/// draw list, the scratch buffers a frame empties and refills, and where the
/// renderers have read the asset events to. Engine-owned, not a resource.
pub(super) struct DrawState {
  pub(super) entities: crate::core::render::EntityDrawer,
  pub(super) tiles: crate::core::render::tiles::TileDrawer,
  /// The engine's particles, one run per emitter (its query kept)
  pub(super) particles: crate::core::particles::ParticleDrawer,
  /// The glyph rasterizer for the `Fonts` registry
  pub(super) glyph_raster: crate::core::text::GlyphRasterizer,
  /// The text warnings already given
  pub(super) text_warned: std::collections::HashSet<u64>,
  /// Each camera's uniform buffer, kept across frames
  pub(super) camera_uniforms: crate::core::graphics::camera_gpu::CameraUniforms,
  /// The frame's cameras in render order (reused across frames)
  pub(super) camera_draws: Vec<crate::core::render::CameraDraw>,
  /// Each camera's globals: like `lights`, `parallax` and `poly_points`,
  /// one of extraction's buffers, emptied and refilled each frame (borrowed
  /// items are recycled into the frame's lifetime)
  pub(super) camera_globals: Vec<(Entity, CameraGlobals)>,
  pub(super) lights: Vec<FrameLight>,
  /// The lights' query, made the first frame
  pub(super) light_query: Option<QueryState<LightItem>>,
  /// The occluders' query, made the first lit frame
  pub(super) occluder_query: Option<QueryState<OccluderItem>>,
  pub(super) parallax: Vec<crate::core::graphics::SpriteInstance>,
  pub(super) poly_points: Vec<crate::core::render::batch::PolyPoint>,
  /// The texture cameras left out of the frame for want of their target
  pub(super) targetless_cameras: Vec<Entity>,
  /// The targetless cameras already warned about
  pub(super) warned_targetless: std::collections::HashSet<Entity>,
  pub(super) list: crate::core::render::DrawList,
  pub(super) batch_collector: crate::core::graphics::BatchCollector,
  /// Where the renderer has read the images' events to (their `Removed`
  /// free textures, their `Modified` start new ones), and the freed and
  /// changed ids of a frame (reused)
  pub(super) image_events: MessageCursor<AssetEvent<Image>>,
  pub(super) freed_images: Vec<AssetId<Image>>,
  pub(super) changed_images: Vec<AssetId<Image>>,
  /// Where the renderer has read the shaders' events to (their `Removed`
  /// free pipelines), and the freed ids of a frame (reused)
  pub(super) shader_events: MessageCursor<AssetEvent<crate::core::ecs::Shader>>,
  pub(super) freed_shaders: Vec<AssetId<crate::core::ecs::Shader>>,
  /// The checker drawn in place of an image that is not loaded (debug
  /// builds), added at startup
  pub(super) missing_image: crate::core::asset::Handle<Image>,
}

impl Engine {
  /// Render and present one frame: the single present path for window and
  /// headless runs.
  pub(super) fn present_frame(&mut self) -> PresentOutcome {
    let outcome = self.draw_frame();
    // This frame's debug shapes were drawn or skipped (the last fixed
    // step's stay until the next step)
    self.world.resource_mut::<DebugDraw>().end_frame();
    outcome
  }

  /// Names the draw's stages in order, each a function over the parts it
  /// needs; a new step joins the stage its work belongs to or is a stage of
  /// its own
  fn draw_frame(&mut self) -> PresentOutcome {
    let render_start = Instant::now();
    // A font a system added after the UI pass is known before any text is
    // laid out or its faces synced, with or without a GPU
    crate::core::text::fonts_follow_assets(&mut self.world);
    // A minimised window draws nothing until it comes back
    if self.window.minimized {
      return PresentOutcome::Skipped;
    }
    // Borrowed for the frame, beside `self.world` and the other parts
    let Some(gpu) = self.gpu.as_mut() else {
      return PresentOutcome::Skipped;
    };

    let camera = main_view(&mut self.world);
    sync_gpu_assets(gpu, &mut self.draw, &self.world);
    let clocks = {
      let time = self.world.resource::<Time>();
      FrameClocks {
        alpha: time.fixed.overstep_fraction(),
        real_time: time.real.elapsed(),
        game_time: time.game.elapsed(),
      }
    };

    let (counts, ui_build, gpu_frame) = {
      profile_scope!("cpu:render");
      let (draw, world, ui) = (&mut self.draw, &mut self.world, &mut self.ui);
      let (debug, diagnostics) = (&self.debug, &mut self.diagnostics);
      render_scenes(gpu, draw, world, &mut self.scripted.capture, &camera);
      collect_lights(gpu, draw, world, &camera, clocks.alpha);
      let presentation = self.config.presentation;
      let (lit, pixel_art) = plan_cameras(gpu, draw, world, presentation, clocks);
      let counts = collect_world(gpu, draw, ui, world, diagnostics, clocks);
      collect_shadows_and_lines(gpu, draw, world, debug, lit, clocks.alpha);
      let ui_build = build_ui(gpu, draw, ui, world, debug, pixel_art, clocks);
      prepare_batches(gpu, draw, ui, diagnostics, ui_build, clocks);
      let gpu_frame = finish_ui(gpu, ui, presentation, ui_build.ui_pass);
      (counts, ui_build, gpu_frame)
    };
    record_stats(
      &mut self.diagnostics,
      &self.world,
      &self.draw,
      &gpu_frame,
      counts,
      render_start,
    );

    profile_scope!("gpu:present");
    let present_start = Instant::now();
    let outcome = render_pipeline(
      gpu_frame,
      &self.draw,
      &mut self.ui,
      &mut self.world,
      &mut self.window,
      ui_build.ui_kept,
      clocks.real_time,
    );

    self
      .diagnostics
      .smoothed_stats
      .update(&self.diagnostics.stats);
    // The wait for the window's next image is vsync's pacing, not work
    let wait = self
      .renderer()
      .map_or(std::time::Duration::ZERO, |renderer| {
        renderer.acquire_wait()
      });
    self.diagnostics.timings.wait = wait;
    self.diagnostics.timings.present = present_start.elapsed().saturating_sub(wait);

    if matches!(outcome, PresentOutcome::Presented) {
      self.on_frame_presented();
    }
    outcome
  }
}

/// The clocks a frame is drawn at: how far into the next fixed step it is
/// (interpolation's blend), and real and game time
#[derive(Clone, Copy)]
struct FrameClocks {
  alpha: f32,
  real_time: f32,
  game_time: f32,
}

/// What the world's collection counted, for the frame's statistics
#[derive(Clone, Copy)]
struct FrameCounts {
  entity_sprites: usize,
  particles_drawn: u32,
}

/// What the UI's build decided, for the batches' prepare, the UI's frame and
/// the pipeline
#[derive(Clone, Copy)]
struct UiBuild {
  /// The UI draws on the pixel-art target, snapped like the world
  ui_on_target: bool,
  /// The UI image is kept from the last frame
  ui_kept: bool,
  /// The UI renderer built the frame's UI commands
  ui_built: bool,
  /// The `ui` pass runs: the UI was built and recorded anything
  ui_pass: bool,
}

/// The GPU state once the UI's frame is finished: that frame holds the UI
/// renderer and reads the batch's UI camera group, so the rest is borrowed
/// beside it until the pipeline has drawn
struct GpuFrame<'a> {
  renderer: &'a mut WgpuRenderer,
  sprites: &'a SpriteGpuRenderer,
  batch: &'a Batch2D,
  lighting: &'a mut LightingRenderer,
  ui_frame: Option<UiFrame<'a>>,
}

/// The GPU's copies of the world's images, shaders and font faces follow
/// the world's, before anything draws
fn sync_gpu_assets(gpu: &mut GpuState, draw: &mut DrawState, world: &World) {
  let GpuState {
    renderer: rend,
    sprites,
    batch,
    ..
  } = gpu;
  // Images freed since the last frame lose their textures at once, and
  // changed ones start their new ones, before anything draws; the checker
  // stands in for images that are not loaded (debug builds)
  let missing = Some(draw.missing_image.id());
  image_changes(
    world,
    &mut draw.image_events,
    (&mut draw.freed_images, &mut draw.changed_images),
  );
  sprites.sync_images(
    rend.device(),
    draw.freed_images.drain(..),
    draw.changed_images.drain(..),
    images_of(world),
    missing,
  );
  // Shaders freed since the last frame lose their pipelines at once
  freed_since(world, &mut draw.shader_events, &mut draw.freed_shaders);
  let shaders = shaders_of(world);
  sprites.sync_shaders(&draw.freed_shaders, shaders);
  rend.sync_shaders(&draw.freed_shaders, shaders);
  // New versions of shaders already drawn, made off the main thread, take
  // over before anything draws
  batch.sync_shaders(rend.device(), sprites);
  // Faces freed or changed since the last frame lose their glyphs, before
  // any text is drawn
  if let Some(fonts) = world.get_resource::<Fonts>() {
    sprites.sync_fonts(fonts);
  }
}

/// The scenes' `Scene::render` (the game's code, with the scene stack out
/// of the world) into the batch collector, and the frame capture asked for
fn render_scenes(
  gpu: &mut GpuState,
  draw: &mut DrawState,
  world: &mut World,
  capture: &mut CaptureState,
  camera: &CameraView,
) {
  let GpuState {
    renderer: rend,
    sprites,
    ..
  } = gpu;
  // The scenes' GPU-batched sprites
  draw.batch_collector.clear();
  if let Some(mut host) = world.remove_non_send::<SceneHost>() {
    let mut gpu_ctx = GpuRenderContext::new(
      &mut draw.batch_collector,
      sprites,
      camera,
      rend.screen_size(),
      world,
    );
    host.scenes.render(&mut gpu_ctx);
    world.insert_non_send(host);
  }

  if let Some(path) = capture.path_for_next_frame() {
    rend.request_capture(path);
  }
}

/// The lights at their world position, the lighting settings copied into
/// the lighting renderer, and the god rays
fn collect_lights(
  gpu: &mut GpuState,
  draw: &mut DrawState,
  world: &mut World,
  camera: &CameraView,
  alpha: f32,
) {
  let GpuState {
    renderer: rend,
    lighting,
    ..
  } = gpu;
  // Lights at their world position (occluders are read from the
  // occluder index as the shadows are planned, below)
  let lights = &mut draw.lights;
  // Kept, so a frame makes no query state
  let light_query = draw
    .light_query
    .get_or_insert_with(|| world.query::<LightItem>());
  lights_to_draw(world, light_query, alpha, lights);
  let mut settings = world.resource_mut::<LightingSettings>();
  lighting.set_enabled(
    settings
      .bypass_change_detection()
      .resolve(!lights.is_empty()),
  );
  let settings = world.resource::<LightingSettings>();
  lighting.set_ambient(*settings.ambient());
  lighting.set_atmosphere(settings.atmosphere().clone());
  let mut effects = world.resource_mut::<EffectsManager>();
  // Where each light draws, lifted on a floor
  let lights_at = lights.iter().map(|l| (l.position + l.lift, &l.light));
  crate::core::lighting::update_god_rays(
    &mut effects,
    lights_at,
    camera,
    rend.screen_size(),
    lighting.atmosphere(),
  );
}

/// The render targets' textures, the cameras in render order and each
/// one's camera globals (their uniforms are synced in `prepare_batches`);
/// gives whether the frame is lit and whether it is pixel art
fn plan_cameras(
  gpu: &mut GpuState,
  draw: &mut DrawState,
  world: &mut World,
  presentation: Presentation,
  clocks: FrameClocks,
) -> (bool, bool) {
  let GpuState {
    renderer: rend,
    sprites,
    lighting,
    ..
  } = gpu;
  let FrameClocks {
    real_time,
    game_time,
    ..
  } = clocks;
  // The render targets' textures, then the cameras in render order and
  // each one's camera globals: its matrix, image size, clocks and pixel
  // snapping (sprite effects and custom sprite shaders animate on game
  // time)
  let targets = world.get_resource::<RenderTargets>();
  if let Some(targets) = targets {
    sprites.sync_targets(rend.device(), targets);
  }
  let lit = lighting.is_enabled();
  let mut cameras = world.query::<(Entity, &Camera2d, &CameraView, Option<&RenderLayers>)>();
  crate::core::render::plan_cameras(
    cameras.iter(world),
    rend.render_size(),
    lit,
    world.get_resource::<RenderTargets>(),
    &mut draw.camera_draws,
    &mut draw.targetless_cameras,
  );
  for &camera in &draw.targetless_cameras {
    if draw.warned_targetless.insert(camera) {
      log::warn!("{camera:?} renders into a render target that does not exist; it draws nothing");
    }
  }
  lighting.sync_cameras(rend.device(), &draw.camera_draws);
  let pixel_art = matches!(presentation, Presentation::PixelArt { .. });
  // Their uniforms are synced once the UI camera is known (below)
  draw.camera_globals.clear();
  draw
    .camera_globals
    .extend(draw.camera_draws.iter().map(|camera| {
      let size = camera.rect.size();
      let globals = CameraGlobals::new(&camera.view, size, game_time, real_time, pixel_art);
      (camera.entity, globals)
    }));
  (lit, pixel_art)
}

/// The world into the draw list: the list and its streams emptied, the
/// scenes' sprites, the particles, the parallax layers, the maps' layers,
/// the entities and the world text
fn collect_world(
  gpu: &mut GpuState,
  draw: &mut DrawState,
  ui: &mut UiPassState,
  world: &mut World,
  diagnostics: &mut Diagnostics,
  clocks: FrameClocks,
) -> FrameCounts {
  let GpuState {
    renderer: rend,
    sprites,
    batch,
    ..
  } = gpu;
  let FrameClocks {
    alpha, game_time, ..
  } = clocks;
  // The list, and the streams its triangle and mesh items are ranges
  // of: the entity drawer adds the meshes, and trails, lines and debug
  // shapes the line stream
  draw.list.clear();
  batch.lines().clear();
  batch.meshes().clear();
  draw
    .batch_collector
    .push_to(&mut draw.list, DrawKind::Sprite, sprites, images_of(world));
  // The engine's particles: one run per emitter the cameras see
  let particles_drawn = {
    profile_scope!("cpu:render:particles");
    let start = Instant::now();
    let drawn = draw
      .particles
      .collect(world, &mut draw.list, sprites, alpha, &draw.camera_draws);
    let took = start.elapsed();
    if let Some(mut store) = world.get_resource_mut::<ParticleStore>() {
      store.times.draw = took;
    }
    drawn
  };
  // Parallax layers, laid out for each camera from its own view
  let quads = &mut draw.parallax;
  let mut parallax_layers = world.query::<(&ParallaxLayer, Option<&RenderLayers>)>();
  let images = images_of(world);
  for (layer, layers) in parallax_layers.iter(world) {
    let layers = layers.copied().unwrap_or_default();
    let Some(shown) = sprites.shown_image(layer.sprite.id(), images) else {
      continue;
    };
    let (width, height) = shown.size();
    let texels = Vec2::new(width as f32, height as f32);
    let texture = sprites.shown_texture(shown);
    let look = SpriteLook {
      shading: SpriteShading::Plain,
      blend: layer.blend,
      filter: layer.filter,
      lit: layer.lighting,
    };
    for camera in &draw.camera_draws {
      if !camera.layers.intersects(&layers) {
        continue;
      }
      parallax::layout(layer, texels, &camera.view, quads);
      for quad in quads.iter() {
        let seen = (layers, None, Some(camera.entity));
        let z = layer.z_order;
        let list = &mut draw.list;
        list.push_sprite_in(DrawKind::Sprite, z, texture, look, *quad, seen);
      }
    }
  }
  // Spawned maps' layers: their visible chunks (built into the batch's
  // chunk store when they change), rows and tile objects, which take
  // their places among the entities' draws, and image layers
  let tile_frame = TileLayerFrame {
    cameras: &draw.camera_draws,
    alpha,
    game_time,
  };
  draw.tiles.collect(
    world,
    &tile_frame,
    sprites,
    batch.chunks_mut(),
    &mut draw.list,
  );
  let entity_start = Instant::now();
  let entity_sprites = draw.entities.collect(
    world,
    &draw.camera_draws,
    alpha,
    sprites,
    rend.device(),
    rend.queue(),
    &mut draw.list,
    batch.meshes(),
    draw.tiles.ordered(),
  );
  diagnostics.entity_draw_time = entity_start.elapsed();
  // World text: lay out what changed, build the glyphs asked for ahead,
  // then each camera's glyph quads. The read is tolerant: `Fonts` is one
  // of the engine's own resources, so a missing one ends the run at the
  // next check
  if world.contains_resource::<Fonts>() {
    layout_world_text(world, &mut ui.text, &ui.prompts);
    let render_scale = world
      .get_resource::<ScreenMapping>()
      .map_or(1.0, |mapping| {
        mapping.render_size().0 as f32 / mapping.screen_size().x
      });
    let mut text_targets = TextTargets {
      raster: &mut draw.glyph_raster,
      sprites,
      device: rend.device(),
      queue: rend.queue(),
      list: &mut draw.list,
      warned: &mut draw.text_warned,
    };
    if let Some(mut fonts) = world.get_resource_mut::<Fonts>() {
      prewarm(fonts.bypass_change_detection(), &ui.text, &mut text_targets);
    }
    let text_frame = WorldTextFrame {
      cameras: &draw.camera_draws,
      render_scale,
      alpha,
      game_time,
    };
    emit_world_text(world, &ui.text, &text_frame, &mut text_targets);
  }
  FrameCounts {
    entity_sprites,
    particles_drawn,
  }
}

/// The shadows and the lights' items, the trails and lines, and the debug
/// shapes, into the draw list and the batch's line stream
fn collect_shadows_and_lines(
  gpu: &mut GpuState,
  draw: &mut DrawState,
  world: &mut World,
  debug_config: &DebugConfig,
  lit: bool,
  alpha: f32,
) {
  let GpuState {
    renderer: rend,
    sprites,
    batch,
    lighting,
    ..
  } = gpu;
  // Trails (world-space points), lines (at their entity) and the debug
  // overlays join the line stream as their points, one draw-list item
  // each, unless no camera sees them; the GPU builds their triangles
  let line_stream = batch.lines();
  // The shadowed lights the lit cameras see, each with its casting edges
  // from the occluder index, read where they are drawn and on their
  // floors (the atlas is drawn before the camera passes); then every
  // light, reading its slot of the atlas, for the lit cameras whose
  // layers and view reach it
  if lit {
    // Kept, so a frame makes no query state: the planner reads only
    // the occluders the index finds, one by one, through it
    let query = draw
      .occluder_query
      .get_or_insert_with(|| world.query::<OccluderItem>());
    let world = &*world;
    let quality = world
      .get_resource::<Settings>()
      .map_or_else(ShadowQuality::default, Settings::shadow_quality);
    // Lights past the cap draw unshadowed (warned once a run)
    lighting.plan_shadows(
      rend.device(),
      quality,
      &draw.lights,
      &draw.camera_draws,
      world.get_resource::<OccluderIndex>(),
      |entity| Some(planned_occluder(query.get(world, entity).ok()?, alpha)),
    );
    let slots = lighting.shadow_slots();
    for (i, light) in draw.lights.iter().enumerate() {
      let slot = slots.get(i).copied().flatten();
      if let Some(item) = crate::core::lighting::light_item(light, slot) {
        draw.list.push_light(item);
      }
    }
  }
  let points = &mut draw.poly_points;
  // Trails and lines copied into the line stream as their points
  {
    profile_scope!("cpu:render:lines");
    let mut trails = world.query::<(&Trail2D, Option<&RenderLayers>)>();
    let images = images_of(world);
    for (trail, layers) in trails.iter(world) {
      // A texture that is not loaded draws the checker (debug builds), or
      // no trail
      let texture = match trail.texture() {
        Some(image) => match sprites.texture_of(image.id(), images) {
          Some(texture) => Some(texture),
          None => continue,
        },
        None => None,
      };
      let Some(style) = trail_points(trail, points) else {
        continue;
      };
      let look = LineLook {
        lit: trail.lighting(),
        z: trail.z_order(),
        texture,
        blend: trail.blend(),
        filter: trail.filter(),
        layers: layers.copied().unwrap_or_default(),
        only_camera: None,
      };
      push_polyline(
        &mut draw.list,
        line_stream,
        points,
        &style,
        look,
        &draw.camera_draws,
      );
    }
    let line_look = |line: &Line2D, layers: Option<&RenderLayers>| LineLook {
      lit: line.lighting(),
      z: line.z_order(),
      texture: None,
      blend: line.blend(),
      filter: Filter::Default,
      layers: layers.copied().unwrap_or_default(),
      only_camera: None,
    };
    for (global, previous, line, layers) in world
      .query::<(
        &GlobalTransform,
        Option<&PreviousGlobalTransform>,
        &Line2D,
        Option<&RenderLayers>,
      )>()
      .iter(world)
    {
      let at = render_global(global, previous, alpha).translation();
      if let Some(style) = line_points(line, at, points) {
        let look = line_look(line, layers);
        push_polyline(
          &mut draw.list,
          line_stream,
          points,
          &style,
          look,
          &draw.camera_draws,
        );
      }
    }
  }
  // The overlays join the debug shapes, which each camera builds in its
  // own screen pixels
  let flags = OverlayFlags {
    colliders: debug_config.show_colliders,
    velocities: debug_config.show_velocities,
    origins: debug_config.show_origins,
    skeletons: debug_config.show_skeletons,
  };
  world.resource_scope(|world, mut debug: Mut<DebugDraw>| {
    overlay_shapes(world, flags, alpha, &mut debug);
  });
  let debug = world.resource::<DebugDraw>();
  for camera in &draw.camera_draws {
    debug.push_for_camera(camera, &mut draw.list, line_stream, points);
  }
}

/// Whether the UI image is kept, and if not the UI's build by the UI
/// renderer
fn build_ui(
  gpu: &mut GpuState,
  draw: &mut DrawState,
  ui: &mut UiPassState,
  world: &World,
  debug_config: &DebugConfig,
  pixel_art: bool,
  clocks: FrameClocks,
) -> UiBuild {
  let GpuState {
    renderer: rend,
    sprites,
    ui_renderer,
    ..
  } = gpu;
  let real_time = clocks.real_time;
  // The UI, last: the frame's UI commands through the UI camera. On the
  // pixel-art target it snaps like the world; at window resolution it
  // does not
  let ui_on_target = pixel_art && ui.space.image == rend.render_size();
  let sources = match (
    world.get_resource::<Fonts>(),
    world.get_resource::<TextEffects>(),
    world.get_resource::<TextIcons>(),
  ) {
    (Some(fonts), Some(effects), Some(icons)) => Some(TextSources {
      fonts,
      engine: &ui.text,
      effects,
      icons,
      images: images_of(world),
    }),
    // A tolerant read: without `TextEffects` or `TextIcons` the UI is
    // drawn without text, and `Fonts` is one of the engine's own
    // resources, so a missing one ends the run at the next check
    _ => None,
  };
  // An unchanged UI keeps the UI image: none of it is built, uploaded
  // or drawn (render module notes, "UI render retention")
  let retain = debug_config.ui_retain;
  if !retain {
    ui.retain.clear();
  }
  let images = images_of(world);
  let showing = sprites.showing_old();
  let env = UiRenderEnv {
    space: ui.space,
    on_target: ui_on_target,
    text: sources.is_some(),
    fonts: ui.text.generation(),
    // By the version each sheet's texture shows, as the stamps are
    bitmaps: world.get_resource::<Fonts>().map_or(0, |fonts| {
      fonts.bitmap_stamp(|sheet| shown_version(images, showing, sheet))
    }),
  };
  let stamps = StampSources {
    images,
    icons: sources.as_ref().map(|sources| sources.icons),
    showing,
  };
  let ui_kept = retain
    && ui
      .retain
      .keep(&ui.commands, stamps, env, rend.ui_image_epoch());
  let mut text_targets = TextTargets {
    raster: &mut draw.glyph_raster,
    sprites,
    device: rend.device(),
    queue: rend.queue(),
    list: &mut draw.list,
    warned: &mut draw.text_warned,
  };
  // A changed UI is built by the UI renderer. It is drawn when it
  // recorded anything, also when all of it is culled: the `ui` pass then
  // clears the UI image, so an unchanged next frame keeps it
  let ui_built = !ui_kept;
  if ui_built {
    ui_renderer.build(
      &ui.commands,
      env,
      retain,
      (sources.as_ref(), images_of(world)),
      &mut text_targets,
      real_time,
    );
  }
  // Bind groups hold their textures alive: a kept UI image keeps only
  // those it was drawn with, and a frame without UI none
  if ui_kept {
    ui_renderer.image_kept();
  } else if ui.commands.is_empty() {
    ui_renderer.release();
  }
  let ui_pass = ui_built && !ui.commands.is_empty();
  let ((texts_built, texts_reused), (runs_copied, runs_built), slot_runs_copied) = if ui_built {
    (
      ui_renderer.text_counts(),
      ui_renderer.run_counts(),
      ui_renderer.slot_runs_copied(),
    )
  } else {
    ((0, 0), (0, 0), 0)
  };
  ui.retain.stats = UiRenderStats {
    kept: ui_kept,
    texts_built,
    texts_reused,
    glyph_evictions: sprites.glyph_evictions(),
    runs_copied,
    slot_runs_copied,
    runs_built,
    instances_written: 0,
  };
  UiBuild {
    ui_on_target,
    ui_kept,
    ui_built,
    ui_pass,
  }
}

/// The cameras' uniforms (the UI camera's with them), the draw list's
/// sort and the batch's prepare
fn prepare_batches(
  gpu: &mut GpuState,
  draw: &mut DrawState,
  ui: &UiPassState,
  diagnostics: &mut Diagnostics,
  ui_build: UiBuild,
  clocks: FrameClocks,
) {
  let GpuState {
    renderer: rend,
    sprites,
    batch,
    ui_renderer,
    ..
  } = gpu;
  let UiBuild {
    ui_on_target,
    ui_built,
    ui_pass,
    ..
  } = ui_build;
  let FrameClocks {
    real_time,
    game_time,
    ..
  } = clocks;
  // The UI camera's uniforms (the UI renderer binds the bind group the
  // batch makes for them)
  if ui_pass {
    let globals = CameraGlobals::new(
      &ui_view(&ui.space),
      ui.space.image,
      game_time,
      real_time,
      ui_on_target,
    );
    draw.camera_globals.push((UI_CAMERA, globals));
  }
  draw
    .camera_uniforms
    .sync(rend.device(), rend.queue(), &draw.camera_globals);
  batch.sync_cameras(rend.device(), &draw.camera_uniforms);
  draw.list.sorted();
  // The UI renderer's sprite textures are made resident with the
  // world's, then its frame is finished with their slots. A kept UI
  // image shows the last build's: they count as used, each once, so the
  // standalone cap and a full atlas free the textures shown least
  // recently
  if !ui_built {
    sprites.mark_shown(ui_renderer.kept_textures());
  }
  let ui_textures = if ui_built {
    ui_renderer.sprite_textures()
  } else {
    &[]
  };
  let prepare_start = Instant::now();
  batch.prepare(
    rend.device(),
    rend.queue(),
    &draw.list,
    &draw.camera_draws,
    sprites,
    ui_textures,
  );
  diagnostics.batch_prepare_time = prepare_start.elapsed();
}

/// The UI renderer's frame, through the UI camera's group the prepare
/// made, and the end of the text engine's frame
fn finish_ui<'a>(
  gpu: &'a mut GpuState,
  ui: &mut UiPassState,
  presentation: Presentation,
  ui_pass: bool,
) -> GpuFrame<'a> {
  let GpuState {
    renderer: rend,
    sprites,
    batch,
    ui_renderer,
    lighting,
  } = gpu;
  let sprites: &SpriteGpuRenderer = sprites;
  let batch: &Batch2D = batch;
  let ui_frame = match batch.camera_group(UI_CAMERA) {
    Some(camera) if ui_pass => {
      Some(ui_renderer.finish(rend.device(), rend.queue(), sprites, presentation, camera))
    }
    _ => None,
  };
  ui.retain.stats.instances_written = ui_frame.map_or(0, |frame| frame.written());
  ui.text.end_frame();
  GpuFrame {
    renderer: rend,
    sprites,
    batch,
    lighting,
    ui_frame,
  }
}

/// The frame's statistics and its render time
fn record_stats(
  diagnostics: &mut Diagnostics,
  world: &World,
  draw: &DrawState,
  gpu: &GpuFrame<'_>,
  counts: FrameCounts,
  render_start: Instant,
) {
  let FrameCounts {
    entity_sprites,
    particles_drawn,
  } = counts;
  let ui_draws = gpu.ui_frame.map_or(0, |frame| frame.draw_count());
  diagnostics.ui_draw_count = ui_draws as u32;
  let (particles, particle_budget) = world
    .get_resource::<ParticleStore>()
    .map_or((0, DEFAULT_PARTICLE_BUDGET), |store| {
      (store.live(), store.budget())
    });
  let sprites = (entity_sprites + draw.batch_collector.sprite_count()) as u32;
  diagnostics.stats = DebugStats {
    entity_count: game_entity_count(world),
    draw_calls: (gpu.batch.draw_count() + ui_draws) as u32,
    sprite_count: sprites.saturating_add(particles_drawn),
    particles,
    particle_budget,
  };
  diagnostics.timings.render = render_start.elapsed();
}

/// The render pipeline over the frame, what the UI image holds after it,
/// and the frame's outcome
fn render_pipeline(
  gpu: GpuFrame<'_>,
  draw: &DrawState,
  ui: &mut UiPassState,
  world: &mut World,
  window: &mut WindowState,
  ui_kept: bool,
  real_time: f32,
) -> PresentOutcome {
  let GpuFrame {
    renderer: rend,
    sprites,
    batch,
    lighting,
    ui_frame,
  } = gpu;
  let overlay = transition_overlay(world);
  let result = world.resource_scope(|world, mut pipeline: Mut<RenderPipeline>| {
    let world: &World = world;
    let lighting = Some(&mut *lighting).filter(|l| l.is_enabled());
    let scene = FrameScene {
      sprites,
      batch: Some(batch),
      draw_list: &draw.list,
      lighting: lighting.map(|renderer| LightingFrame { renderer }),
      effects: world.resource::<EffectsManager>(),
      look: world.resource::<crate::core::render::Look>(),
      images: images_of(world),
      shaders: shaders_of(world),
      server: world.get_resource::<crate::core::asset::AssetServer>(),
      ui_frame,
      ui_size: ui.space.image,
      ui_kept,
      cameras: &draw.camera_draws,
      time: real_time,
      overlay,
    };
    rend.render_frame(&mut pipeline, scene)
  });

  // What the UI image holds now
  match &result {
    Ok(()) => ui
      .retain
      .presented(ui_kept, rend.ui_drawn(), rend.ui_image_epoch()),
    Err(_) => ui.retain.lost(),
  }

  match result {
    Ok(()) => {
      if rend.take_needs_reconfigure() {
        window.needs_reconfigure = true;
      }
      PresentOutcome::Presented
    }
    // Recoverable: reconfigure and draw the next frame
    Err(FrameError::Skip) => PresentOutcome::Skipped,
    Err(FrameError::Reconfigure) => {
      window.needs_reconfigure = true;
      PresentOutcome::Skipped
    }
    Err(FrameError::Recreate) => {
      if let Some(window) = &window.handle {
        let size = window.inner_size();
        rend.resize(size.width, size.height);
      }
      PresentOutcome::Skipped
    }
    Err(FrameError::Fatal(error)) => PresentOutcome::Fatal(error),
  }
}

/// The scene transition's fade colour and opacity.
fn transition_overlay(world: &World) -> ([u8; 3], f32) {
  let Some(host) = world.get_non_send::<SceneHost>() else {
    return ([0; 3], 0.0);
  };
  let [r, g, b, _] = host
    .scenes
    .transition_overlay_color()
    .unwrap_or([0, 0, 0, 255]);
  ([r, g, b], host.scenes.transition_overlay_alpha())
}

/// The ids of the `T`s freed since `cursor` last read the world's events,
/// in `freed` (emptied first)
fn freed_since<T: Asset>(
  world: &World,
  cursor: &mut MessageCursor<AssetEvent<T>>,
  freed: &mut Vec<AssetId<T>>,
) {
  freed.clear();
  if let Some(events) = world.get_resource::<Messages<AssetEvent<T>>>() {
    let removed = cursor.read(events).filter_map(|event| match event {
      AssetEvent::Removed { id } => Some(*id),
      _ => None,
    });
    freed.extend(removed);
  }
}

/// The images freed (`Removed`) and changed (`Modified`) since `cursor`
fn image_changes(
  world: &World,
  cursor: &mut MessageCursor<AssetEvent<Image>>,
  (freed, changed): (&mut Vec<AssetId<Image>>, &mut Vec<AssetId<Image>>),
) {
  freed.clear();
  changed.clear();
  if let Some(events) = world.get_resource::<Messages<AssetEvent<Image>>>() {
    for event in cursor.read(events) {
      match event {
        AssetEvent::Removed { id } => freed.push(*id),
        AssetEvent::Modified { id } => changed.push(*id),
        _ => {}
      }
    }
  }
}

/// The entities the game made: every entity but bevy's resources, observers
/// and registered systems. Counted per archetype, so the cost does not grow
/// with the entity count.
pub(crate) fn game_entity_count(world: &World) -> u32 {
  let internal: Vec<_> = [
    world.component_id::<IsResource>(),
    world.component_id::<Observer>(),
    world.component_id::<SystemIdMarker>(),
    world.component_id::<crate::core::graphics::MainCamera>(),
  ]
  .into_iter()
  .flatten()
  .collect();
  world
    .archetypes()
    .iter()
    .filter(|archetype| !internal.iter().any(|&id| archetype.contains(id)))
    .map(|archetype| archetype.len())
    .sum()
}

/// The floor a light or occluder is on and how far up it draws: its
/// `DrawLift` (its own floor's, or its nearest ancestor's with one), else
/// its own `Floor` unlifted, else the ground floor
fn floor_and_lift(drawn: Option<&DrawLift>, floor: Option<&Floor>) -> (Floor, Vec2) {
  match (drawn, floor) {
    (Some(drawn), _) => (drawn.floor, drawn.lift),
    (None, Some(&floor)) => (floor, Vec2::ZERO),
    (None, None) => (Floor::GROUND, Vec2::ZERO),
  }
}

/// The lights to draw this frame, where they stand (blended for
/// interpolated entities, like their sprites), with the layers that see
/// them and their floors and lifts.
fn lights_to_draw(
  world: &World,
  query: &mut QueryState<LightItem>,
  alpha: f32,
  out: &mut Vec<FrameLight>,
) {
  out.clear();
  out.extend(
    query
      .iter(world)
      .map(|(global, previous, light, layers, drawn, floor)| {
        let (floor, lift) = floor_and_lift(drawn, floor);
        FrameLight {
          position: render_global(global, previous, alpha).translation(),
          light: light.clone(),
          layers: layers.copied().unwrap_or_default(),
          floor,
          lift,
        }
      }),
  );
}

pub(super) type LightItem = (
  &'static GlobalTransform,
  Option<&'static PreviousGlobalTransform>,
  &'static Light2D,
  Option<&'static RenderLayers>,
  Option<&'static DrawLift>,
  Option<&'static Floor>,
);

pub(super) type OccluderItem = (
  &'static GlobalTransform,
  Option<&'static PreviousGlobalTransform>,
  &'static LightOccluder2D,
  Option<&'static DrawLift>,
  Option<&'static Floor>,
);

/// An occluder where it stands (blended for interpolated entities, its
/// rotation kept) and on its floor, borrowed from the world rather than
/// copied. Shadows are cast where occluders stand, so their lift is not
/// needed: a light's shadows draw by its own.
fn planned_occluder<'w>(
  (global, previous, occluder, drawn, floor): (
    &GlobalTransform,
    Option<&PreviousGlobalTransform>,
    &'w LightOccluder2D,
    Option<&DrawLift>,
    Option<&Floor>,
  ),
  alpha: f32,
) -> (GlobalTransform, &'w LightOccluder2D, Floor) {
  let (floor, _) = floor_and_lift(drawn, floor);
  (render_global(global, previous, alpha), occluder, floor)
}

#[cfg(test)]
mod tests {
  use super::*;
  use crate::core::ecs::Transform;
  use crate::core::types::Color;

  /// An interpolated entity that moved from x = 0 to x = 10 in the last step.
  fn moved(world: &mut World, part: impl crate::core::ecs::Bundle) {
    world.spawn((
      Transform::from_xy(10.0, 0.0),
      PreviousGlobalTransform {
        global: GlobalTransform::from_transform(&Transform::from_xy(0.0, 0.0)),
        skip: false,
      },
      part,
    ));
  }

  #[test]
  fn interpolated_lights_and_occluders_draw_where_their_sprites_do() {
    let mut world = World::new();
    moved(&mut world, Light2D::point(Color::WHITE, 5.0));
    moved(&mut world, LightOccluder2D::rect(4.0, 4.0));
    let mut lights = Vec::new();
    let mut light_query = world.query();
    lights_to_draw(&world, &mut light_query, 0.5, &mut lights);
    assert_eq!(lights[0].position, Vec2::new(5.0, 0.0));
    let mut query = world.query::<OccluderItem>();
    let occluders: Vec<_> = query
      .iter(&world)
      .map(|item| planned_occluder(item, 0.5))
      .collect();
    assert_eq!(occluders[0].0.translation(), Vec2::new(5.0, 0.0));
  }

  #[test]
  fn a_held_light_on_a_floor_casts_that_floor_s_shadows_drawn_lifted() {
    use crate::core::asset::Assets;
    use crate::core::ecs::ChildOf;
    use crate::core::lighting::{casting_edges, light_item};
    use crate::core::tilemap::test_util::MapWorld;
    use crate::core::tilemap::{MapRoot, TileMap};

    let mut maps = MapWorld::new();
    // A map of 8 x 4 cells of 16 px whose floor 1 draws 32 px up, its layers
    // empty
    let mut map = TileMap::new(glam::UVec2::new(8, 4), glam::UVec2::splat(16));
    map.add_tile_layer("ground");
    let upper = map.add_tile_layer("upper");
    map.layers[upper].info.floor = 1;
    map.layers[upper].info.offset = Vec2::new(0.0, -32.0);
    let handle = maps.world.resource_mut::<Assets<TileMap>>().add(map);
    maps.spawn(MapRoot::new(handle));
    // A hero on floor 1 holding a torch (a child), among walls on floor 1,
    // on the ground floor (no `Floor`) and on every floor
    let world = &mut maps.world;
    let hero = world
      .spawn((Transform::from_xy(60.0, 40.0), Floor::On(1)))
      .id();
    let torch = Light2D::point(Color::WHITE, 100.0).with_shadows();
    world.spawn((Transform::from_xy(4.0, 0.0), torch, ChildOf(hero)));
    let wall = LightOccluder2D::rect(4.0, 16.0);
    world.spawn((Transform::from_xy(100.0, 40.0), wall.clone(), Floor::On(1)));
    world.spawn((Transform::from_xy(20.0, 40.0), wall.clone()));
    world.spawn((Transform::from_xy(64.0, 10.0), wall, Floor::Every));
    maps.frame();

    let mut lights = Vec::new();
    let mut light_query = maps.world.query();
    lights_to_draw(&maps.world, &mut light_query, 1.0, &mut lights);
    let [torch] = lights.as_slice() else {
      panic!("one light: {lights:?}");
    };
    let lift = Vec2::new(0.0, -32.0);
    assert_eq!(torch.position, Vec2::new(64.0, 40.0), "where it stands");
    assert_eq!((torch.floor, torch.lift), (Floor::On(1), lift));
    let mut query = maps.world.query::<OccluderItem>();
    let occluders: Vec<_> = query
      .iter(&maps.world)
      .map(|item| planned_occluder(item, 1.0))
      .collect();
    let mut floors: Vec<(i32, Floor)> = occluders
      .iter()
      .map(|(at, _, floor)| (at.translation().x as i32, *floor))
      .collect();
    floors.sort_by_key(|&(x, _)| x);
    assert_eq!(
      floors,
      [(20, Floor::GROUND), (64, Floor::Every), (100, Floor::On(1))]
    );

    // It casts from floor 1's wall and every floor's, where it stands (the
    // atlas is in ground space), and draws itself lifted, where the light
    // shader reads its shadows from the atlas
    let cast = casting_edges(torch, &occluders);
    let theirs: Vec<_> = occluders
      .iter()
      .filter(|(.., floor)| *floor != Floor::GROUND)
      .cloned()
      .collect();
    let mut on_every = torch.clone();
    on_every.floor = Floor::Every;
    assert!(!cast.is_empty());
    assert_eq!(cast, casting_edges(&on_every, &theirs));
    assert!(cast.iter().all(|edge| edge.light == [64.0, 40.0]));
    // The ground floor's wall casts for a light on the ground
    let ground: Vec<_> = occluders
      .iter()
      .filter(|(.., floor)| *floor == Floor::GROUND)
      .cloned()
      .collect();
    let mut grounded = torch.clone();
    grounded.floor = Floor::GROUND;
    assert!(!casting_edges(&grounded, &ground).is_empty());
    let Some(item) = light_item(torch, None) else {
      panic!("a usable light");
    };
    let at = torch.position;
    assert_eq!(item.instance.transform[2][..2], [64.0, 8.0]);
    let reach = Vec2::splat(100.0);
    assert_eq!((item.min, item.max), (at + lift - reach, at + lift + reach));
  }

  #[test]
  fn a_map_chain_s_own_floor_filters_shadows() {
    use std::sync::Arc;

    use glam::{IVec2, UVec2};

    use crate::core::asset::Assets;
    use crate::core::ecs::{Has, With};
    use crate::core::lighting::casting_edges;
    use crate::core::tilemap::test_util::MapWorld;
    use crate::core::tilemap::{
      MapOccluder, MapRoot, Tile, TileData, TileMap, TileShape, Tileset, TilesetImage,
      TilesetSource,
    };

    // A map of 8 x 4 cells of 16 px with a solid block on the ground floor
    // at (1, 1), and one on floor 1, 32 px up, at (6, 1)
    let mut set = Tileset::new("blocks", UVec2::splat(16), TilesetImage::Collection);
    let points = vec![
      Vec2::ZERO,
      Vec2::new(16.0, 0.0),
      Vec2::splat(16.0),
      Vec2::new(0.0, 16.0),
    ];
    let block = TileData {
      shapes: vec![TileShape {
        points,
        ..TileShape::default()
      }],
      ..TileData::default()
    };
    set.insert_tile(0, block);
    let mut map = TileMap::new(UVec2::new(8, 4), UVec2::splat(16));
    map.add_tileset(TilesetSource::Embedded(Arc::new(set)));
    let ground = map.add_tile_layer("ground");
    let upper = map.add_tile_layer("upper");
    map.layers[upper].info.floor = 1;
    map.layers[upper].info.offset = Vec2::new(0.0, -32.0);
    for (layer, x) in [(ground, 1), (upper, 6)] {
      if let Some(tiles) = map.tiles_mut(layer) {
        tiles.set(IVec2::new(x, 1), Some(Tile::new(0, 0)));
      }
    }
    let mut maps = MapWorld::new();
    let handle = maps.world.resource_mut::<Assets<TileMap>>().add(map);
    maps.spawn(MapRoot::new(handle));
    // A shadowed light between the blocks on each floor
    let light = Light2D::point(Color::WHITE, 200.0).with_shadows();
    maps
      .world
      .spawn((Transform::from_xy(64.0, 24.0), light.clone()));
    maps
      .world
      .spawn((Transform::from_xy(64.0, 24.0), light, Floor::On(1)));
    maps.frame();

    // The map's chains: floor 1's carry its `Floor` and, left out of the
    // lift, no `DrawLift`, so each is on its own floor; the ground floor's
    // carry neither
    let mut chains = maps
      .world
      .query_filtered::<(Option<&Floor>, Has<DrawLift>), With<MapOccluder>>();
    let mut floors: Vec<Option<Floor>> = chains
      .iter(&maps.world)
      .map(|(floor, lifted)| {
        assert!(!lifted, "a map's chain draws through its layer");
        floor.copied()
      })
      .collect();
    floors.sort_by_key(|floor| floor.and_then(Floor::number));
    assert_eq!(floors, [None, Some(Floor::On(1))]);
    // The lights, each on its floor, then the occluders, each on its own
    let mut lights = Vec::new();
    let mut light_query = maps.world.query();
    lights_to_draw(&maps.world, &mut light_query, 1.0, &mut lights);
    let mut lit: Vec<Floor> = lights.iter().map(|light| light.floor).collect();
    lit.sort_by_key(|floor| floor.number());
    assert_eq!(lit, [Floor::GROUND, Floor::On(1)]);
    let mut query = maps.world.query::<OccluderItem>();
    let occluders: Vec<_> = query
      .iter(&maps.world)
      .map(|item| planned_occluder(item, 1.0))
      .collect();
    let mut drawn: Vec<Floor> = occluders.iter().map(|(.., floor)| *floor).collect();
    drawn.sort_by_key(|floor| floor.number());
    assert_eq!(drawn, [Floor::GROUND, Floor::On(1)]);

    // Each light casts from its own floor's chain alone
    for light in &lights {
      let edges = |floor: Floor| {
        let theirs: Vec<_> = occluders
          .iter()
          .filter(|(.., on)| *on == floor)
          .cloned()
          .collect();
        let mut on_every = light.clone();
        on_every.floor = Floor::Every;
        casting_edges(&on_every, &theirs)
      };
      let other = if light.floor == Floor::GROUND {
        Floor::On(1)
      } else {
        Floor::GROUND
      };
      assert!(!edges(light.floor).is_empty() && !edges(other).is_empty());
      assert_eq!(
        casting_edges(light, &occluders),
        edges(light.floor),
        "{light:?}"
      );
    }
  }
}
