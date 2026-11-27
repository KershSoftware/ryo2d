//! The world draws on the GPU from one z-sorted list: entities, `render_gpu`
//! sprites, trails and lines, composite tiles, shadows, debug overlays and the
//! transition fade.
//!
//! Tests skip when no GPU is available.

use std::time::Duration;

use ryo2d::prelude::*;
use ryo2d::testing::HeadlessEngine;

const RED: [u8; 4] = [220, 30, 40, 255];
const GREEN: [u8; 4] = [30, 200, 60, 255];
const BLUE: [u8; 4] = [30, 60, 230, 255];
const MAGENTA: [u8; 4] = [255, 0, 255, 255];

/// A `size` px square of `c`
fn solid_image(size: u32, c: [u8; 4]) -> Image {
  Image::solid_rect(size, size, c[0], c[1], c[2], c[3])
}

/// [`solid_image`], added to the scene's world
fn solid(ctx: &mut SceneContext, size: u32, c: [u8; 4]) -> Handle<Image> {
  ctx.assets().add(solid_image(size, c))
}

/// Whether a pixel is the test line's green (lines are slightly translucent,
/// so compare by channel dominance).
fn is_line(pixel: [u8; 4]) -> bool {
  pixel[1] > 200 && pixel[0] < 100 && pixel[2] < 100
}

/// A scene that spawns its entities in `on_enter`, optionally uploads
/// `render_gpu` sprites, draws a UI rect and idles.
struct Fixture {
  setup: fn(&mut SceneContext),
  /// `(image, centre x, centre y, size, z)` drawn through `render_gpu`,
  /// each image added on enter
  gpu_images: Vec<(Image, f32, f32, f32, i32)>,
  gpu_sprites: Vec<(Handle<Image>, f32, f32, f32, i32)>,
}

impl Fixture {
  fn new(setup: fn(&mut SceneContext)) -> Self {
    Self {
      setup,
      gpu_images: Vec::new(),
      gpu_sprites: Vec::new(),
    }
  }

  fn with_gpu_sprite(mut self, image: Image, x: f32, y: f32, size: f32, z: i32) -> Self {
    self.gpu_images.push((image, x, y, size, z));
    self
  }
}

impl Scene for Fixture {
  fn on_enter(&mut self, ctx: &mut SceneContext) {
    ctx.look().tonemap = Tonemap::Clamp;
    (self.setup)(ctx);
    for (image, x, y, size, z) in std::mem::take(&mut self.gpu_images) {
      let sprite = ctx.assets().add(image);
      self.gpu_sprites.push((sprite, x, y, size, z));
    }
  }

  fn update(&mut self, _ctx: &mut SceneContext, _dt: f32) -> SceneAction {
    SceneAction::Continue
  }

  fn render(&mut self, gpu: &mut GpuRenderContext) {
    for (sprite, x, y, size, z) in &self.gpu_sprites {
      let instance = SpriteInstance::new().with_transform(*x, *y, 0.0, *size, *size);
      let draw = SpriteDraw {
        z: *z,
        ..Default::default()
      };
      gpu.add_sprite(sprite, instance, draw);
    }
  }

  fn ui(&mut self, ui: &mut UiContext, _ctx: &mut SceneContext) -> SceneAction {
    ui.draw_rect(Rect::new(4.0, 4.0, 10.0, 10.0), Color::rgb(30, 60, 230));
    SceneAction::Continue
  }
}

fn start(builder: EngineBuilder) -> Option<HeadlessEngine> {
  HeadlessEngine::new_or_skip(builder)
}

fn frame_of(scene: Fixture, size: (u32, u32)) -> Option<image::RgbaImage> {
  let builder = EngineBuilder::new()
    .resolution(size.0, size.1)
    .start_scene(scene);
  let mut engine = start(builder)?;
  engine.step_frames(2).unwrap();
  Some(engine.frame().unwrap())
}

fn spawn_entity(ctx: &mut SceneContext, x: f32, y: f32, c: [u8; 4], z: i32) {
  let image = solid(ctx, 20, c);
  ctx.world.spawn((
    Transform::from_xy(x, y),
    Renderable::image(image)
      .with_anchor(Anchor::TopLeft)
      .with_z_order(z),
  ));
}

// ---------------------------------------------------------------------------
// One z order for everything
// ---------------------------------------------------------------------------

#[test]
fn particle_between_entities() {
  // Entities: red z 0 (x 10..30), blue z 10 (x 30..50), both y 20..40.
  // A sprite at z 5 covers x 20..40: over red, under blue.
  let scene = Fixture::new(|ctx| {
    spawn_entity(ctx, 10.0, 20.0, RED, 0);
    spawn_entity(ctx, 30.0, 20.0, BLUE, 10);
  })
  .with_gpu_sprite(solid_image(4, GREEN), 30.0, 30.0, 20.0, 5);
  let Some(frame) = frame_of(scene, (64, 64)) else {
    return;
  };
  let px = |x, y| frame.get_pixel(x, y).0;

  // Red only
  assert_eq!(px(14, 30), RED);
  // Red and the sprite: the sprite is in front
  assert_eq!(px(25, 30), GREEN, "sprite over the z-0 entity");
  // The sprite and blue: blue is in front
  assert_eq!(px(35, 30), BLUE, "z-10 entity over the sprite");
  // Blue only
  assert_eq!(px(46, 30), BLUE);
}

/// A horizontal green line across y 32 at `z`.
fn spawn_line(ctx: &mut SceneContext, z: i32) {
  let line = Line2D::horizontal(32.0, 0.0, 64.0, Color::new(0, 255, 0, 255), 4.0).with_z_order(z);
  ctx.world.spawn((Transform::from_xy(0.0, 0.0), line));
}

#[test]
fn trail_between_entities() {
  let scene = Fixture::new(|ctx| {
    spawn_entity(ctx, 10.0, 22.0, RED, 0);
    spawn_entity(ctx, 30.0, 22.0, BLUE, 10);
    spawn_line(ctx, 5);
  });
  let Some(frame) = frame_of(scene, (64, 64)) else {
    return;
  };
  let px = |x, y| frame.get_pixel(x, y).0;

  assert!(
    is_line(px(20, 32)),
    "line over the z-0 entity: {:?}",
    px(20, 32)
  );
  assert_eq!(px(40, 32), BLUE, "line under the z-10 entity");
  assert!(is_line(px(58, 32)), "line over the background");
  // Away from the line the entities show
  assert_eq!(px(20, 26), RED);
}

#[test]
fn equal_z_order_entity_sprite_trail() {
  // All at z 0 and overlapping: entity, then sprite, then trail on top.
  let scene = Fixture::new(|ctx| {
    spawn_entity(ctx, 10.0, 22.0, RED, 0);
    spawn_line(ctx, 0);
  })
  .with_gpu_sprite(solid_image(4, BLUE), 30.0, 32.0, 20.0, 0);
  let Some(frame) = frame_of(scene, (64, 64)) else {
    return;
  };
  let px = |x, y| frame.get_pixel(x, y).0;

  assert_eq!(px(14, 26), RED, "entity alone");
  assert_eq!(px(25, 26), BLUE, "sprite over the entity at equal z");
  assert!(is_line(px(14, 32)), "trail over the entity at equal z");
  assert!(is_line(px(30, 32)), "trail over the sprite at equal z");
}

#[test]
fn ysort_lower_draws_in_front() {
  // Two overlapping Y-sorted entities at one z. The one lower on screen
  // (larger y) is in front, whichever spawned first.
  let scene = Fixture::new(|ctx| {
    let sorted = |ctx: &mut SceneContext, y: f32, c: [u8; 4]| {
      (
        Transform::from_xy(20.0, y),
        Renderable::image(solid(ctx, 20, c)).with_anchor(Anchor::TopLeft),
        YSort::new(),
      )
    };
    // The lower one spawns first, so submission order would put it behind
    let low = sorted(ctx, 26.0, BLUE);
    ctx.world.spawn(low);
    let high = sorted(ctx, 20.0, RED);
    ctx.world.spawn(high);
  });
  let Some(frame) = frame_of(scene, (64, 64)) else {
    return;
  };
  // Overlap rows 26..40
  assert_eq!(frame.get_pixel(30, 33).0, BLUE, "lower entity in front");
  assert_eq!(frame.get_pixel(30, 22).0, RED);
  assert_eq!(frame.get_pixel(30, 44).0, BLUE);
}

#[test]
fn ysort_entities_stay_in_their_layer() {
  // A y-sorted entity at z 0 whose sort y is about 500 must still sit
  // between the z -1 and z 1 layers.
  let scene = Fixture::new(|ctx| {
    let image = solid(ctx, 20, RED);
    ctx.world.spawn((
      Transform::from_xy(20.0, 10.0),
      Renderable::image(image).with_anchor(Anchor::TopLeft),
      YSort {
        sort_offset: 500.0,
        ..YSort::new()
      },
    ));
  })
  .with_gpu_sprite(solid_image(4, GREEN), 20.0, 20.0, 20.0, -1)
  .with_gpu_sprite(solid_image(4, BLUE), 40.0, 20.0, 20.0, 1);
  let Some(frame) = frame_of(scene, (64, 64)) else {
    return;
  };
  // Sprites cover x 10..30 and 30..50; the entity covers x 20..40
  assert_eq!(
    frame.get_pixel(25, 20).0,
    RED,
    "entity over the z -1 sprite"
  );
  assert_eq!(
    frame.get_pixel(35, 20).0,
    BLUE,
    "z 1 sprite over the entity"
  );
}

#[test]
fn a_higher_layer_beats_a_far_down_ysort_entity() {
  let scene = Fixture::new(|ctx| {
    let image = solid(ctx, 20, RED);
    ctx.world.spawn((
      Transform::from_xy(20.0, 20.0),
      Renderable::image(image).with_anchor(Anchor::TopLeft),
      YSort {
        sort_offset: 2000.0,
        ..YSort::new()
      },
    ));
    spawn_entity(ctx, 30.0, 20.0, BLUE, 1);
  });
  let Some(frame) = frame_of(scene, (64, 64)) else {
    return;
  };
  assert_eq!(
    frame.get_pixel(35, 30).0,
    BLUE,
    "z 1 over the z 0 YSort entity"
  );
  assert_eq!(frame.get_pixel(25, 30).0, RED);
}

#[test]
fn composite_tile_honours_z() {
  // Entity z 1 over a composite z 0 (overlap x 50..60); then the composite
  // above a z-(-1) entity.
  let scene = Fixture::new(|ctx| {
    spawn_entity(ctx, 40.0, 40.0, RED, 1);
    let tile = |ctx: &mut SceneContext| {
      CompositeTile::new().add_part(TilePart::static_part(solid(ctx, 20, GREEN), 0.0, 0.0))
    };
    let under = tile(ctx);
    ctx
      .world
      .spawn((Transform::from_xy(50.0, 40.0), under.with_z_order(0)));
    spawn_entity(ctx, 40.0, 10.0, RED, -1);
    let above = tile(ctx);
    ctx
      .world
      .spawn((Transform::from_xy(50.0, 10.0), above.with_z_order(0)));
  });
  let Some(frame) = frame_of(scene, (120, 90)) else {
    return;
  };
  let px = |x, y| frame.get_pixel(x, y).0;
  assert_eq!(
    px(55, 50),
    RED,
    "entity at the higher z covers the composite"
  );
  assert_eq!(px(65, 50), GREEN, "composite part beyond the entity");
  assert_eq!(
    px(55, 20),
    GREEN,
    "composite covers the entity at the lower z"
  );
  assert_eq!(px(45, 20), RED);
}

#[test]
fn trail_between_gpu_sprites() {
  let scene = Fixture::new(|ctx| spawn_line(ctx, 1))
    .with_gpu_sprite(solid_image(4, BLUE), 36.0, 32.0, 20.0, 2)
    .with_gpu_sprite(solid_image(4, RED), 28.0, 32.0, 20.0, 0);
  let Some(frame) = frame_of(scene, (64, 64)) else {
    return;
  };
  let px = |x, y| frame.get_pixel(x, y).0;
  assert_eq!(px(22, 24), RED);
  assert!(is_line(px(22, 32)), "line over the z-0 sprite");
  assert_eq!(px(30, 32), BLUE, "line under the z-2 sprite");
  assert!(is_line(px(60, 32)), "line over the background");
}

// ---------------------------------------------------------------------------
// Entities, shadows, overlays and the fade
// ---------------------------------------------------------------------------

#[test]
fn blob_shadow_under_its_entity() {
  let scene = Fixture::new(|ctx| {
    let sprite = ctx
      .assets()
      .add(Image::solid_rect(10, 10, 220, 30, 40, 255));
    let blob = BlobShadow {
      radius_x: 12.0,
      radius_y: 6.0,
      offset_y: 10.0,
      color: Color::new(0, 0, 0, 255),
      ..BlobShadow::default()
    };
    ctx.world.spawn((
      Transform::from_xy(60.0, 40.0),
      Renderable::image(sprite)
        .with_anchor(Anchor::TopLeft)
        .with_blob_shadow(blob),
    ));
  });
  let Some(frame) = frame_of(scene, (120, 90)) else {
    return;
  };
  let px = |x, y| frame.get_pixel(x, y).0;
  let background = px(110, 80);

  assert_eq!(px(65, 48), RED, "the sprite covers the shadow");
  assert_eq!(px(52, 50), [0, 0, 0, 255], "shadow beside the sprite");
  assert_eq!(px(110, 80), background);
  assert_ne!(background, [0, 0, 0, 255]);
}

/// The outlines are a developer tool: a build without them resolves them off
#[test]
#[cfg(dev_tools)]
fn debug_colliders_draw() {
  let scene = Fixture::new(|ctx| {
    ctx
      .world
      .spawn((Transform::from_xy(50.0, 40.0), Collider::rect(30.0, 20.0)));
  });
  let builder = EngineBuilder::new()
    .resolution(120, 90)
    .show_colliders(true)
    .start_scene(scene);
  let Some(mut engine) = start(builder) else {
    return;
  };
  engine.step_frames(2).unwrap();
  let frame = engine.frame().unwrap();
  let outline = frame
    .pixels()
    .filter(|p| p.0 == [0x60, 0x90, 0xff, 0xff])
    .count();
  // The outline of a 30x20 box is about 96 pixels
  assert!(outline > 60, "collider outline pixels: {outline}");
  // Centred on (50, 40): the top edge runs along y = 30, a whole
  // coordinate, so it draws the row above it, as a line there does
  assert_eq!(frame.get_pixel(60, 29).0, [0x60, 0x90, 0xff, 0xff]);
}

/// Draws a green unlit line and a UI rect, and pushes a fade through magenta.
struct FadesOut {
  started: bool,
}

/// The scene pushed over `FadesOut`; only the top scene draws UI.
struct Next;

impl Scene for Next {
  fn update(&mut self, _ctx: &mut SceneContext, _dt: f32) -> SceneAction {
    SceneAction::Continue
  }

  fn ui(&mut self, ui: &mut UiContext, _ctx: &mut SceneContext) -> SceneAction {
    ui.draw_rect(Rect::new(4.0, 4.0, 10.0, 10.0), Color::rgb(30, 60, 230));
    SceneAction::Continue
  }
}

impl Scene for FadesOut {
  fn on_enter(&mut self, ctx: &mut SceneContext) {
    let line =
      Line2D::horizontal(30.0, 10.0, 100.0, Color::new(0, 255, 0, 255), 4.0).with_lighting(false);
    ctx.world.spawn((Transform::from_xy(0.0, 0.0), line));
  }

  fn update(&mut self, _ctx: &mut SceneContext, _dt: f32) -> SceneAction {
    if self.started {
      return SceneAction::Continue;
    }
    self.started = true;
    // Push keeps the world, so the line stays under the fade
    SceneAction::PushWith(
      Box::new(Next),
      Transition::fade_color(Duration::from_millis(200), 255, 0, 255),
    )
  }

  fn ui(&mut self, ui: &mut UiContext, _ctx: &mut SceneContext) -> SceneAction {
    ui.draw_rect(Rect::new(4.0, 4.0, 10.0, 10.0), Color::rgb(30, 60, 230));
    SceneAction::Continue
  }
}

#[test]
fn transition_covers_trails_not_ui() {
  let builder = EngineBuilder::new()
    .resolution(120, 90)
    .start_scene(FadesOut { started: false });
  let Some(mut engine) = start(builder) else {
    return;
  };

  // Step until the fade-out has fully covered the frame
  let mut covered = None;
  for _ in 0..40 {
    engine.step().unwrap();
    let frame = engine.frame().unwrap();
    if frame.get_pixel(60, 30).0 == MAGENTA {
      covered = Some(frame);
      break;
    }
  }
  let frame = covered.expect("the fade never covered the line");
  assert_eq!(frame.get_pixel(8, 8).0, BLUE, "the UI draws above the fade");
  assert_eq!(frame.get_pixel(100, 70).0, MAGENTA);
}

#[test]
fn inactive_and_invisible_entities_do_not_draw() {
  let scene = Fixture::new(|ctx| {
    let image = solid(ctx, 10, RED);
    ctx.world.spawn((
      Transform::from_xy(10.0, 10.0),
      Renderable::image(image).with_anchor(Anchor::TopLeft),
      Disabled,
    ));
    let image = solid(ctx, 10, RED);
    ctx.world.spawn((
      Transform::from_xy(40.0, 10.0),
      Renderable::image(image)
        .with_anchor(Anchor::TopLeft)
        .with_visible(false),
    ));
    let image = solid(ctx, 10, RED);
    ctx.world.spawn((
      Transform::from_xy(70.0, 10.0),
      Renderable::image(image).with_anchor(Anchor::TopLeft),
    ));
  });
  let Some(frame) = frame_of(scene, (120, 90)) else {
    return;
  };
  assert_ne!(frame.get_pixel(15, 15).0, RED, "inactive entity drew");
  assert_ne!(frame.get_pixel(45, 15).0, RED, "invisible entity drew");
  assert_eq!(frame.get_pixel(75, 15).0, RED);
}

/// A y-sorted entity at `(x, y)` in layer `z`
fn spawn_sorted(ctx: &mut SceneContext, x: f32, y: f32, c: [u8; 4], z: i32) {
  let image = solid(ctx, 20, c);
  ctx.world.spawn((
    Transform::from_xy(x, y),
    Renderable::image(image)
      .with_anchor(Anchor::TopLeft)
      .with_z_order(z),
    YSort::default(),
  ));
}

#[test]
fn plain_sprites_draw_under_y_sorted_ones_in_their_layer() {
  // In every layer, whatever the sign of z or y, a plain floor sits under
  // the y-sorted characters on it
  for z in [-3, 0, 4] {
    let frame = {
      let builder = EngineBuilder::new()
        .resolution(64, 64)
        .start_scene(Fixture::new(match z {
          -3 => |ctx: &mut SceneContext| {
            spawn_sorted(ctx, 10.0, 10.0, RED, -3);
            spawn_entity(ctx, 0.0, 0.0, GREEN, -3);
          },
          0 => |ctx: &mut SceneContext| {
            spawn_sorted(ctx, 10.0, 10.0, RED, 0);
            spawn_entity(ctx, 0.0, 0.0, GREEN, 0);
          },
          _ => |ctx: &mut SceneContext| {
            spawn_sorted(ctx, 10.0, 10.0, RED, 4);
            spawn_entity(ctx, 0.0, 0.0, GREEN, 4);
          },
        }));
      let Some(mut engine) = start(builder) else {
        return;
      };
      engine.step_frames(2).unwrap();
      engine.frame().unwrap()
    };
    // The floor covers (0..20, 0..20); the character (10..30, 10..30)
    assert_eq!(
      frame.get_pixel(15, 15).0,
      RED,
      "z {z}: character over floor"
    );
    // (Clear of the fixture's UI rect)
    assert_eq!(frame.get_pixel(17, 5).0, GREEN, "z {z}: floor shows");
  }
}

/// Black left half, mid-grey (128) right half; pushes a fade through white
struct FadesToWhite {
  started: bool,
}

impl Scene for FadesToWhite {
  fn on_enter(&mut self, ctx: &mut SceneContext) {
    let halves = Image::from_rgba(
      (0..32 * 64)
        .flat_map(|i| {
          let v = if i % 64 < 32 { 0 } else { 128 };
          [v, v, v, 255]
        })
        .collect(),
      64,
      32,
    )
    .expect("the pixels fill the image");
    let image = ctx.assets().add(halves);
    ctx.world.spawn((
      Transform::from_xy(0.0, 0.0),
      Renderable::image(image).with_anchor(Anchor::TopLeft),
    ));
  }

  fn update(&mut self, _ctx: &mut SceneContext, _dt: f32) -> SceneAction {
    if self.started {
      return SceneAction::Continue;
    }
    self.started = true;
    SceneAction::PushWith(
      Box::new(Next),
      Transition::fade_color(Duration::from_millis(300), 255, 255, 255),
    )
  }
}

#[test]
fn transition_fades_like_srgb_bytes() {
  let builder = EngineBuilder::new()
    .resolution(64, 32)
    .start_scene(FadesToWhite { started: false });
  let Some(mut engine) = start(builder) else {
    return;
  };
  // At fade opacity a, black becomes 255a and grey 128 + 127a, as the CPU
  // blended bytes; blending in linear light would hold grey back mid-fade
  let mut checked = 0;
  for _ in 0..40 {
    engine.step().unwrap();
    let frame = engine.frame().unwrap();
    let black = frame.get_pixel(20, 20).0[0] as f32;
    let grey = frame.get_pixel(50, 20).0[0] as f32;
    if (40.0..215.0).contains(&black) {
      let expected = 128.0 + black * 127.0 / 255.0;
      assert!(
        (grey - expected).abs() <= 3.0,
        "black {black}: grey {grey}, expected {expected}"
      );
      checked += 1;
    }
  }
  assert!(checked >= 2, "too few mid-fade frames ({checked})");
}

const ANCHOR_RED: [u8; 4] = [220, 30, 40, 255];

fn red_rect(ctx: &mut SceneContext, width: u32, height: u32) -> Handle<Image> {
  ctx
    .assets()
    .add(Image::solid_rect(width, height, 220, 30, 40, 255))
}

#[test]
fn a_sprite_is_centred_on_its_position_by_default() {
  // 10 x 10 at (20, 20): it covers 15..25 on both axes
  let scene = Fixture::new(|ctx| {
    let image = red_rect(ctx, 10, 10);
    ctx
      .world
      .spawn((Transform::from_xy(20.0, 20.0), Renderable::image(image)));
  });
  let Some(frame) = frame_of(scene, (48, 48)) else {
    return;
  };
  for (x, y) in [(15, 15), (24, 24), (20, 20)] {
    assert_eq!(frame.get_pixel(x, y).0, ANCHOR_RED, "({x}, {y}) inside");
  }
  for (x, y) in [(14, 20), (25, 20), (20, 14), (20, 25)] {
    assert_ne!(frame.get_pixel(x, y).0, ANCHOR_RED, "({x}, {y}) outside");
  }
}

#[test]
fn a_centred_sprite_stays_on_its_position_under_zoom() {
  // 10 x 10 at the camera's centre, zoomed 2x: 20 x 20 screen pixels around
  // the middle of the 64 x 64 frame, 22..42 on both axes
  let scene = Fixture::new(|ctx| {
    ctx.camera().set_position(32.0, 32.0);
    ctx.camera().set_zoom(2.0);
    let image = red_rect(ctx, 10, 10);
    ctx
      .world
      .spawn((Transform::from_xy(32.0, 32.0), Renderable::image(image)));
  });
  let Some(frame) = frame_of(scene, (64, 64)) else {
    return;
  };
  for (x, y) in [(23, 23), (32, 32), (41, 41)] {
    assert_eq!(frame.get_pixel(x, y).0, ANCHOR_RED, "({x}, {y}) inside");
  }
  for (x, y) in [(20, 32), (44, 32), (32, 20), (32, 44)] {
    assert_ne!(frame.get_pixel(x, y).0, ANCHOR_RED, "({x}, {y}) outside");
  }
}

#[test]
fn a_sprite_rotates_about_its_anchor() {
  // 20 wide, 10 tall, standing on (32, 32). A quarter turn clockwise (y is
  // down) lays it to the right of its feet: x 32..42, y 22..42
  let scene = Fixture::new(|ctx| {
    let image = red_rect(ctx, 20, 10);
    ctx.world.spawn((
      Transform::from_xy(32.0, 32.0).with_rotation(std::f32::consts::FRAC_PI_2),
      Renderable::image(image).with_anchor(Anchor::BottomCenter),
    ));
  });
  let Some(frame) = frame_of(scene, (64, 64)) else {
    return;
  };
  for (x, y) in [(34, 24), (40, 40), (37, 32)] {
    assert_eq!(frame.get_pixel(x, y).0, ANCHOR_RED, "({x}, {y}) inside");
  }
  // Turning about the middle instead would cover these
  for (x, y) in [(28, 20), (29, 34)] {
    assert_ne!(frame.get_pixel(x, y).0, ANCHOR_RED, "({x}, {y}) outside");
  }
}

#[test]
fn a_top_left_anchored_sprite_rotates_about_its_corner() {
  // 20 wide, 10 tall, top-left corner on (32, 32). A quarter turn clockwise
  // swings it down and to the left of the corner: x 22..32, y 32..52
  let scene = Fixture::new(|ctx| {
    let image = red_rect(ctx, 20, 10);
    ctx.world.spawn((
      Transform::from_xy(32.0, 32.0).with_rotation(std::f32::consts::FRAC_PI_2),
      Renderable::image(image).with_anchor(Anchor::TopLeft),
    ));
  });
  let Some(frame) = frame_of(scene, (64, 64)) else {
    return;
  };
  for (x, y) in [(24, 34), (30, 50), (27, 42)] {
    assert_eq!(frame.get_pixel(x, y).0, ANCHOR_RED, "({x}, {y}) inside");
  }
  // Turning about the middle instead would cover these
  for (x, y) in [(42, 30), (45, 40)] {
    assert_ne!(frame.get_pixel(x, y).0, ANCHOR_RED, "({x}, {y}) outside");
  }
}

/// Two images of one size are two textures: the second does not draw the
/// first one's pixels.
#[test]
fn two_images_of_one_size_draw_their_own_pixels() {
  let red = solid_image(20, RED);
  let blue = solid_image(20, BLUE);
  let scene = Fixture::new(|_| {})
    .with_gpu_sprite(red, 15.0, 15.0, 20.0, 0)
    .with_gpu_sprite(blue, 45.0, 15.0, 20.0, 0);
  let Some(frame) = frame_of(scene, (64, 32)) else {
    return;
  };
  assert_eq!(frame.get_pixel(15, 15).0, RED);
  assert_eq!(frame.get_pixel(45, 15).0, BLUE);
}

#[test]
fn a_rotated_camera_turns_the_world() {
  // A red square 10 px right of the camera centre shows 10 px above it
  // when the camera turns a quarter clockwise
  let scene = Fixture::new(|ctx| {
    ctx.camera().set_position(32.0, 32.0);
    ctx.camera().set_rotation(std::f32::consts::FRAC_PI_2);
    let image = red_rect(ctx, 4, 4);
    ctx
      .world
      .spawn((Transform::from_xy(42.0, 32.0), Renderable::image(image)));
  });
  let Some(frame) = frame_of(scene, (64, 64)) else {
    return;
  };
  assert_eq!(frame.get_pixel(32, 22).0, ANCHOR_RED);
  assert_ne!(frame.get_pixel(42, 32).0, ANCHOR_RED);
}

#[test]
fn a_fractional_position_is_not_truncated() {
  // At scale factor 2, a sprite whose left edge is at x = 10.5 starts at
  // physical pixel 21, not 20
  let scene = Fixture::new(|ctx| {
    let image = red_rect(ctx, 10, 10);
    ctx.world.spawn((
      Transform::from_xy(10.5, 10.0),
      Renderable::image(image).with_anchor(Anchor::TopLeft),
    ));
  });
  let builder = EngineBuilder::new().resolution(32, 32).start_scene(scene);
  let Some(mut engine) = HeadlessEngine::new_or_skip_with_scale_factor(builder, 2.0) else {
    return;
  };
  engine.step_frames(2).unwrap();
  let frame = engine.frame().unwrap();
  // Row 35: inside the sprite (20..40), below the fixture's UI square
  assert_ne!(frame.get_pixel(20, 35).0, ANCHOR_RED);
  assert_eq!(frame.get_pixel(21, 35).0, ANCHOR_RED);
  assert_eq!(frame.get_pixel(40, 35).0, ANCHOR_RED);
  assert_ne!(frame.get_pixel(41, 35).0, ANCHOR_RED);
}

#[test]
fn pixel_art_sprites_land_on_whole_pixels() {
  // The camera sits a third of a pixel off; every pixel of the sprite's row
  // is fully red or fully background, never a blend
  let scene = Fixture::new(|ctx| {
    ctx.camera().set_position(16.33, 16.0);
    let image = red_rect(ctx, 9, 9);
    ctx
      .world
      .spawn((Transform::from_xy(16.0, 16.0), Renderable::image(image)));
  });
  let builder = EngineBuilder::new().pixel_art(32, 32).start_scene(scene);
  let Some(mut engine) = HeadlessEngine::new_or_skip(builder) else {
    return;
  };
  engine.step_frames(2).unwrap();
  let frame = engine.frame().unwrap();
  let background = frame.get_pixel(0, 16).0;
  let reds = (0..32)
    .filter(|&x| frame.get_pixel(x, 16).0 == ANCHOR_RED)
    .count();
  assert_eq!(reds, 9);
  for x in 0..32 {
    let pixel = frame.get_pixel(x, 16).0;
    assert!(
      pixel == ANCHOR_RED || pixel == background,
      "blend at x = {x}: {pixel:?}"
    );
  }
}

#[test]
fn render_gpu_sprites_are_placed_in_the_world() {
  // A render_gpu sprite at world (40, 32) shows 10 px further left when the
  // camera moves 10 px right
  let scene = Fixture::new(|ctx| ctx.camera().set_position(42.0, 32.0)).with_gpu_sprite(
    solid_image(4, RED),
    40.0,
    32.0,
    4.0,
    0,
  );
  let Some(frame) = frame_of(scene, (64, 64)) else {
    return;
  };
  assert_eq!(frame.get_pixel(30, 32).0, RED);
  assert_ne!(frame.get_pixel(40, 32).0, RED);
}

#[test]
fn shake_moves_sprites_and_lines_together() {
  let scene = Fixture::new(|ctx| {
    let mut camera = ctx.camera();
    camera.configure_shake(12.0, 0.0);
    camera.add_trauma(1.0);
    // Green across y 32 (rows 30..34), under the sprite so its top shows
    spawn_line(ctx, -1);
    let image = solid(ctx, 10, RED);
    ctx.world.spawn((
      Transform::from_xy(40.0, 32.0),
      Renderable::image(image).with_anchor(Anchor::TopLeft),
    ));
  });
  let builder = EngineBuilder::new().resolution(64, 64).start_scene(scene);
  let Some(mut engine) = start(builder) else {
    return;
  };
  // Step until the shake has moved the view by at least 3 px vertically
  let mut shaken = None;
  for _ in 0..120 {
    engine.step_frames(1).unwrap();
    let mut views = engine.world_mut().query::<&CameraView>();
    let shake = views.iter(engine.world()).next().unwrap().shake;
    if shake.y.abs() >= 3.0 {
      shaken = Some(shake);
      break;
    }
  }
  let shake = shaken.expect("the shake never moved the view");
  let frame = engine.frame().unwrap();
  // The shake moves the view sideways too: sample where each one went
  let column = |x: f32| (x + shake.x).round() as u32;
  let first =
    |x: u32, hit: &dyn Fn([u8; 4]) -> bool| (0..64).find(|&y| hit(frame.get_pixel(x, y).0));
  let line_top = first(column(20.0), &is_line).unwrap();
  let sprite_top = first(column(45.0), &|p| p == RED).unwrap();
  // Unshaken they are 2 rows apart; a fractional shake can move their
  // anti-aliased edges a row apart (lines that ignored the shake would be
  // 2 + shake.y apart)
  let gap = sprite_top as i32 - line_top as i32;
  assert!((gap - 2).abs() <= 1, "{gap} rows apart at shake {shake}");
}

#[test]
fn a_rotated_camera_turns_lines_too() {
  let scene = Fixture::new(|ctx| {
    ctx.camera().set_position(32.0, 32.0);
    ctx.camera().set_rotation(std::f32::consts::FRAC_PI_2);
    spawn_line(ctx, 0); // horizontal through the centre
  });
  let Some(frame) = frame_of(scene, (64, 64)) else {
    return;
  };
  assert!(
    is_line(frame.get_pixel(32, 5).0),
    "now vertical through the centre"
  );
  assert!(!is_line(frame.get_pixel(5, 32).0));
}

/// A second camera spawned by a test scene.
fn spawn_camera(ctx: &mut SceneContext, at: Vec2, camera: Camera2d) -> Entity {
  ctx
    .world
    .spawn((Transform::from_xy(at.x, at.y), camera))
    .id()
}

#[test]
fn two_cameras_split_the_window() {
  let scene = Fixture::new(|ctx| {
    // Red at (-1000, 0), blue at (1000, 0); each half looks at one
    let image = solid(ctx, 16, RED);
    ctx
      .world
      .spawn((Transform::from_xy(-1000.0, 0.0), Renderable::image(image)));
    let image = solid(ctx, 16, BLUE);
    ctx
      .world
      .spawn((Transform::from_xy(1000.0, 0.0), Renderable::image(image)));
    ctx.camera().set_position(-1000.0, 0.0);
    ctx.camera().set_viewport(Viewport::new(0.0, 0.0, 0.5, 1.0));
    spawn_camera(
      ctx,
      Vec2::new(1000.0, 0.0),
      Camera2d {
        viewport: Viewport::new(0.5, 0.0, 0.5, 1.0),
        order: 1,
        ..Default::default()
      },
    );
  });
  let Some(frame) = frame_of(scene, (64, 32)) else {
    return;
  };
  assert_eq!(frame.get_pixel(16, 16).0, RED, "left half centre");
  assert_eq!(frame.get_pixel(48, 16).0, BLUE, "right half centre");
}

#[test]
fn an_overlay_camera_draws_over_the_main_view() {
  let scene = Fixture::new(|ctx| {
    let image = solid(ctx, 64, RED);
    ctx
      .world
      .spawn((Transform::from_xy(32.0, 32.0), Renderable::image(image)));
    let image = solid(ctx, 8, GREEN);
    ctx
      .world
      .spawn((Transform::from_xy(500.0, 500.0), Renderable::image(image)));
    spawn_camera(
      ctx,
      Vec2::new(500.0, 500.0),
      Camera2d {
        viewport: Viewport::new(0.75, 0.0, 0.25, 0.25),
        order: 1,
        clear: CameraClear::None,
        ..Default::default()
      },
    );
  });
  let Some(frame) = frame_of(scene, (64, 64)) else {
    return;
  };
  assert_eq!(frame.get_pixel(56, 8).0, GREEN, "the overlay's centre");
  assert_eq!(
    frame.get_pixel(50, 2).0,
    RED,
    "the overlay does not clear: the main view shows through"
  );
  assert_eq!(frame.get_pixel(20, 40).0, RED, "the main view");
}

#[test]
fn render_layers_choose_what_a_camera_sees() {
  let scene = Fixture::new(|ctx| {
    let image = solid(ctx, 8, GREEN);
    ctx.world.spawn((
      Transform::from_xy(16.0, 16.0),
      Renderable::image(image),
      RenderLayers::layer(1),
    ));
    ctx.camera().set_viewport(Viewport::new(0.0, 0.0, 0.5, 1.0));
    let right = spawn_camera(
      ctx,
      Vec2::new(16.0, 16.0),
      Camera2d {
        viewport: Viewport::new(0.5, 0.0, 0.5, 1.0),
        order: 1,
        ..Default::default()
      },
    );
    ctx.world.entity_mut(right).insert(RenderLayers::layer(1));
  });
  let Some(frame) = frame_of(scene, (64, 32)) else {
    return;
  };
  assert_ne!(
    frame.get_pixel(16, 16).0,
    GREEN,
    "the main camera sees layer 0 only"
  );
  assert_eq!(
    frame.get_pixel(48, 16).0,
    GREEN,
    "the second camera sees layer 1"
  );
}

#[test]
fn a_sprite_shows_what_a_texture_camera_saw_this_frame() {
  struct Mirror;
  impl Scene for Mirror {
    fn on_enter(&mut self, ctx: &mut SceneContext) {
      // Far away: a green square, seen by a camera that renders to a texture
      let image = solid(ctx, 16, GREEN);
      ctx
        .world
        .spawn((Transform::from_xy(1000.0, 1000.0), Renderable::image(image)));
      let target = ctx.render_targets().create(16, 16);
      ctx.world.spawn((
        Transform::from_xy(1000.0, 1000.0),
        Camera2d {
          target: CameraTarget::Texture(target),
          ..Default::default()
        },
      ));
      // Near: a sprite showing that texture
      ctx.world.spawn((
        Transform::from_xy(32.0, 32.0),
        Renderable::render_target(target),
      ));
    }
  }
  let builder = EngineBuilder::new().resolution(64, 64).start_scene(Mirror);
  let Some(mut engine) = start(builder) else {
    return;
  };
  engine.step_frames(1).unwrap();
  assert_eq!(
    engine.frame().unwrap().get_pixel(32, 32).0,
    GREEN,
    "on the first frame"
  );
}

#[test]
fn a_camera_skips_a_sprite_showing_its_own_target() {
  struct Loop;
  impl Scene for Loop {
    fn on_enter(&mut self, ctx: &mut SceneContext) {
      let target = ctx.render_targets().create(16, 16);
      // The texture camera looks at the very sprite that shows its texture
      ctx.world.spawn((
        Transform::from_xy(32.0, 32.0),
        Camera2d {
          target: CameraTarget::Texture(target),
          ..Default::default()
        },
      ));
      ctx.world.spawn((
        Transform::from_xy(32.0, 32.0),
        Renderable::render_target(target),
      ));
    }
  }
  let builder = EngineBuilder::new().resolution(64, 64).start_scene(Loop);
  let Some(mut engine) = start(builder) else {
    return;
  };
  // Reading and writing one texture in a pass would be a validation error
  engine.step_frames(3).unwrap();
}

#[test]
fn a_texture_camera_draws_into_its_viewport_of_the_target() {
  struct HalfMirror;
  impl Scene for HalfMirror {
    fn on_enter(&mut self, ctx: &mut SceneContext) {
      let image = solid(ctx, 4, GREEN);
      ctx
        .world
        .spawn((Transform::from_xy(1000.0, 1000.0), Renderable::image(image)));
      let target = ctx.render_targets().create(16, 16);
      // The left half of the target: an 8x16 view centred on the square
      ctx.world.spawn((
        Transform::from_xy(1000.0, 1000.0),
        Camera2d {
          target: CameraTarget::Texture(target),
          viewport: Viewport::new(0.0, 0.0, 0.5, 1.0),
          ..Default::default()
        },
      ));
      ctx.world.spawn((
        Transform::from_xy(32.0, 32.0),
        Renderable::render_target(target),
      ));
    }
  }
  let builder = EngineBuilder::new()
    .resolution(64, 64)
    .start_scene(HalfMirror);
  let Some(mut engine) = start(builder) else {
    return;
  };
  engine.step_frames(1).unwrap();
  let frame = engine.frame().unwrap();
  // The target spans window pixels 24..40; the square is target 2..6 by 6..10
  assert_eq!(
    frame.get_pixel(27, 32).0,
    GREEN,
    "the square, in the left half"
  );
  assert_ne!(
    frame.get_pixel(33, 32).0,
    GREEN,
    "not stretched over the right half"
  );
}

/// A 16x16 colour square drawn with `blend` over a 32x32 grey one.
struct Over(BlendMode);

impl Scene for Over {
  fn on_enter(&mut self, ctx: &mut SceneContext) {
    let image = solid(ctx, 32, [100, 100, 100, 255]);
    ctx
      .world
      .spawn((Transform::from_xy(16.0, 16.0), Renderable::image(image)));
    let image = solid(ctx, 16, [120, 60, 30, 255]);
    ctx.world.spawn((
      Transform::from_xy(16.0, 16.0),
      Renderable::image(image).with_z_order(1).with_blend(self.0),
    ));
  }

  fn update(&mut self, _ctx: &mut SceneContext, _dt: f32) -> SceneAction {
    SceneAction::Continue
  }
}

fn centre_with(blend: BlendMode) -> Option<[u8; 4]> {
  let mut engine = start(
    EngineBuilder::new()
      .resolution(32, 32)
      .start_scene(Over(blend)),
  )?;
  engine.step_frames(2).unwrap();
  Some(engine.frame().unwrap().get_pixel(16, 16).0)
}

#[test]
fn blend_modes_combine_as_named() {
  let Some(alpha) = centre_with(BlendMode::Alpha) else {
    return;
  };
  let additive = centre_with(BlendMode::Additive).unwrap();
  let multiply = centre_with(BlendMode::Multiply).unwrap();
  let screen = centre_with(BlendMode::Screen).unwrap();
  assert_eq!(alpha, [120, 60, 30, 255], "alpha covers");
  for c in 0..3 {
    assert!(additive[c] > 100, "additive brightens: {additive:?}");
    assert!(multiply[c] < 100, "multiply darkens: {multiply:?}");
    assert!(
      screen[c] >= 100 && screen[c] <= additive[c],
      "screen: {screen:?} vs {additive:?}"
    );
  }
}

#[test]
fn a_transparent_render_target_shows_without_dark_edges() {
  struct Glass;
  impl Scene for Glass {
    fn on_enter(&mut self, ctx: &mut SceneContext) {
      // White ground; a half-transparent red square seen two ways
      let image = solid(ctx, 64, [255, 255, 255, 255]);
      ctx
        .world
        .spawn((Transform::from_xy(32.0, 16.0), Renderable::image(image)));
      let red = solid(ctx, 8, [220, 30, 40, 128]);
      ctx.world.spawn((
        Transform::from_xy(16.0, 16.0),
        Renderable::image(red.clone()).with_z_order(1),
      ));
      ctx
        .world
        .spawn((Transform::from_xy(500.0, 500.0), Renderable::image(red)));
      let target = ctx.render_targets().create(8, 8);
      ctx.world.spawn((
        Transform::from_xy(500.0, 500.0),
        Camera2d {
          target: CameraTarget::Texture(target),
          clear: CameraClear::None,
          ..Default::default()
        },
      ));
      ctx.world.spawn((
        Transform::from_xy(48.0, 16.0),
        Renderable::render_target(target).with_z_order(1),
      ));
    }
    fn update(&mut self, _ctx: &mut SceneContext, _dt: f32) -> SceneAction {
      SceneAction::Continue
    }
  }
  let Some(mut engine) = start(EngineBuilder::new().resolution(64, 32).start_scene(Glass)) else {
    return;
  };
  engine.step_frames(2).unwrap();
  let frame = engine.frame().unwrap();
  let (direct, shown) = (frame.get_pixel(16, 16).0, frame.get_pixel(48, 16).0);
  for c in 0..3 {
    assert!(direct[c].abs_diff(shown[c]) <= 2, "{direct:?} vs {shown:?}");
  }
}

#[test]
fn nearest_and_linear_differ_when_magnified() {
  struct Checker(Filter);
  impl Scene for Checker {
    fn on_enter(&mut self, ctx: &mut SceneContext) {
      let texels = vec![0, 0, 0, 255, 255, 255, 255, 255];
      let sprite = ctx
        .assets()
        .add(Image::from_rgba(texels, 2, 1).expect("the pixels fill the image"));
      ctx.world.spawn((
        Transform::from_xy(16.0, 16.0).with_scale(Vec2::splat(16.0)),
        Renderable::image(sprite).with_filter(self.0),
      ));
    }
    fn update(&mut self, _ctx: &mut SceneContext, _dt: f32) -> SceneAction {
      SceneAction::Continue
    }
  }
  let middle = |filter| {
    let mut engine = start(
      EngineBuilder::new()
        .resolution(32, 32)
        .start_scene(Checker(filter)),
    )?;
    engine.step_frames(2).unwrap();
    Some(engine.frame().unwrap().get_pixel(15, 16).0)
  };
  let Some(nearest) = middle(Filter::Nearest) else {
    return;
  };
  let linear = middle(Filter::Linear).unwrap();
  assert!(
    nearest[0] == 0 || nearest[0] == 255,
    "nearest is one texel: {nearest:?}"
  );
  assert!(
    linear[0] > 10 && linear[0] < 245,
    "linear mixes near the edge: {linear:?}"
  );
}

#[test]
fn an_unlit_sprite_keeps_full_brightness_in_the_dark() {
  let scene = Fixture::new(|ctx| {
    ctx.lighting().set_ambient(AmbientLight::dark());
    ctx.lighting().set_enabled(true);
    let red = solid(ctx, 8, RED);
    ctx
      .world
      .spawn((Transform::from_xy(8.0, 8.0), Renderable::image(red.clone())));
    ctx.world.spawn((
      Transform::from_xy(24.0, 8.0),
      Renderable::image(red).with_lighting(false),
    ));
  });
  let Some(frame) = frame_of(scene, (32, 16)) else {
    return;
  };
  assert!(frame.get_pixel(8, 8).0[0] < 60, "lit and dark");
  assert_eq!(frame.get_pixel(24, 8).0, RED, "unlit");
}

#[test]
fn a_custom_shader_draws_with_two_blend_modes_in_one_frame() {
  struct TwoBlends;
  impl Scene for TwoBlends {
    fn on_enter(&mut self, ctx: &mut SceneContext) {
      let shader = ctx.assets().add(Shader::from_wgsl(
        "two-blends",
        "fn sprite(in: SpriteIn, params: Params) -> vec4<f32> { return sample(in.uv); }",
      ));
      let grey = solid(ctx, 64, [100, 100, 100, 255]);
      ctx
        .world
        .spawn((Transform::from_xy(32.0, 16.0), Renderable::image(grey)));
      let colour = solid(ctx, 8, [120, 60, 30, 255]);
      for (x, blend) in [(16.0, BlendMode::Alpha), (48.0, BlendMode::Additive)] {
        ctx.world.spawn((
          Transform::from_xy(x, 16.0),
          Renderable::image(colour.clone())
            .with_z_order(1)
            .with_blend(blend),
          Material::custom(shader.clone()),
        ));
      }
    }
    fn update(&mut self, _ctx: &mut SceneContext, _dt: f32) -> SceneAction {
      SceneAction::Continue
    }
  }
  let Some(mut engine) = start(
    EngineBuilder::new()
      .resolution(64, 32)
      .start_scene(TwoBlends),
  ) else {
    return;
  };
  // Custom pipelines are used from the frame after their check
  engine.step_frames(4).unwrap();
  let frame = engine.frame().unwrap();
  assert_eq!(frame.get_pixel(16, 16).0, [120, 60, 30, 255]);
  assert!(frame.get_pixel(48, 16).0[0] > 120, "additive brightens");
}

#[test]
fn a_fractional_quad_keeps_its_width_as_it_moves_in_pixel_art() {
  /// A 3-texel-wide red bar scaled by 1.5 at `x`.
  struct Bar(f32);
  impl Scene for Bar {
    fn on_enter(&mut self, ctx: &mut SceneContext) {
      let bar = ctx.assets().add(Image::solid_rect(3, 4, 220, 30, 40, 255));
      ctx.world.spawn((
        Transform::from_xy(self.0, 8.0).with_scale(Vec2::splat(1.5)),
        Renderable::image(bar),
      ));
    }
    fn update(&mut self, _ctx: &mut SceneContext, _dt: f32) -> SceneAction {
      SceneAction::Continue
    }
  }
  let width_at = |x: f32| {
    let builder = EngineBuilder::new().pixel_art(32, 16).start_scene(Bar(x));
    let mut engine = start(builder)?;
    engine.step_frames(2).unwrap();
    let frame = engine.frame().unwrap();
    Some(
      (0..32)
        .filter(|&px| frame.get_pixel(px, 8).0 == RED)
        .count(),
    )
  };
  let Some(a) = width_at(10.2) else {
    return;
  };
  let b = width_at(10.7).unwrap();
  assert_eq!(a, b, "the bar is {a} then {b} pixels wide");
}

/// A 64x64 one-texel checker drawn at an eighth of its size.
struct Shrunk(Filter);

impl Scene for Shrunk {
  fn on_enter(&mut self, ctx: &mut SceneContext) {
    let mut data = Vec::with_capacity(64 * 64 * 4);
    for i in 0..64 * 64 {
      let v = if (i % 64 + i / 64) % 2 == 0 { 0 } else { 255 };
      data.extend_from_slice(&[v, v, v, 255]);
    }
    let checker = ctx
      .assets()
      .add(Image::from_rgba(data, 64, 64).expect("the pixels fill the image"));
    ctx.world.spawn((
      Transform::from_xy(16.0, 16.0).with_scale(Vec2::splat(0.125)),
      Renderable::image(checker).with_filter(self.0),
    ));
  }
  fn update(&mut self, _ctx: &mut SceneContext, _dt: f32) -> SceneAction {
    SceneAction::Continue
  }
}

#[test]
fn a_shrunk_checker_averages_to_grey_with_mipmaps() {
  let centre = |filter| {
    let mut engine = start(
      EngineBuilder::new()
        .resolution(32, 32)
        .start_scene(Shrunk(filter)),
    )?;
    engine.step_frames(2).unwrap();
    Some(engine.frame().unwrap().get_pixel(16, 16).0)
  };
  let Some(linear) = centre(Filter::Linear) else {
    return;
  };
  let nearest = centre(Filter::Nearest).unwrap();
  assert!(
    (160..=215).contains(&linear[0]),
    "linear with mips is grey: {linear:?}"
  );
  assert!(
    nearest[0] < 10 || nearest[0] > 245,
    "nearest is one texel: {nearest:?}"
  );
}

#[test]
fn a_translucent_corner_is_no_darker_than_its_segments() {
  let scene = Fixture::new(|ctx| {
    let line = Line2D::new(
      vec![
        Vec2::new(4.0, 8.0),
        Vec2::new(40.0, 8.0),
        Vec2::new(40.0, 28.0),
      ],
      Color::new(255, 255, 255, 128),
      6.0,
    )
    .with_join(LineJoin::Miter)
    .with_lighting(false);
    ctx.world.spawn((Transform::from_xy(0.0, 0.0), line));
  });
  let Some(frame) = frame_of(scene, (48, 32)) else {
    return;
  };
  let (segment, corner) = (frame.get_pixel(20, 8).0, frame.get_pixel(40, 8).0);
  for c in 0..3 {
    assert!(
      segment[c].abs_diff(corner[c]) <= 2,
      "segment {segment:?} corner {corner:?}"
    );
  }
}

#[test]
fn a_tiled_trail_repeats_its_texture_without_seams() {
  let scene = Fixture::new(|ctx| {
    // 8x2 texture: left half red, right half blue
    let mut data = Vec::new();
    for _ in 0..2 {
      for x in 0..8 {
        data.extend_from_slice(if x < 4 { &RED } else { &BLUE });
      }
    }
    let texture = ctx
      .assets()
      .add(Image::from_rgba(data, 8, 2).expect("the pixels fill the image"));
    // Untapered, so every pixel along it is a whole texel
    let mut trail = Trail2D::new(Color::WHITE, 6.0)
      .with_end_width(6.0)
      .with_length(32)
      .with_fade(false)
      .with_texture(texture)
      .with_texture_mode(TextureMode::Tile)
      .with_tile_length(8.0)
      .with_filter(Filter::Nearest)
      .with_lighting(false);
    trail.populate_line(4.0, 8.0, 60.0, 8.0, 32);
    ctx.world.spawn((Transform::from_xy(0.0, 0.0), trail));
  });
  let Some(frame) = frame_of(scene, (64, 16)) else {
    return;
  };
  let row: Vec<[u8; 4]> = (8..56).map(|x| frame.get_pixel(x, 8).0).collect();
  assert!(
    row.iter().all(|p| *p == RED || *p == BLUE),
    "every pixel is a texel: {row:?}"
  );
  let changes = row.windows(2).filter(|w| w[0] != w[1]).count();
  assert!(
    (10..=13).contains(&changes),
    "a stripe every 4 pixels: {changes} changes"
  );
}

#[test]
fn an_additive_line_brightens_what_is_under_it() {
  let scene = Fixture::new(|ctx| {
    let image = solid(ctx, 32, [100, 100, 100, 255]);
    ctx
      .world
      .spawn((Transform::from_xy(16.0, 8.0), Renderable::image(image)));
    let line = Line2D::horizontal(8.0, 0.0, 32.0, Color::new(120, 60, 30, 255), 4.0)
      .with_blend(BlendMode::Additive)
      .with_z_order(1)
      .with_lighting(false);
    ctx.world.spawn((Transform::from_xy(0.0, 0.0), line));
  });
  let Some(frame) = frame_of(scene, (32, 16)) else {
    return;
  };
  let p = frame.get_pixel(16, 8).0;
  assert!(p[0] > 120 && p[1] > 100 && p[2] > 100, "{p:?}");
}

#[test]
fn every_trail_style_draws() {
  let scene = Fixture::new(|ctx| {
    for (i, style) in [TrailStyle::Solid, TrailStyle::Soft, TrailStyle::Glow]
      .into_iter()
      .enumerate()
    {
      let y = 6.0 + i as f32 * 10.0;
      let mut trail = Trail2D::new(Color::new(30, 200, 60, 255), 6.0)
        .with_style(style)
        .with_fade(false)
        .with_lighting(false);
      trail.populate_line(4.0, y, 40.0, y, 8);
      ctx.world.spawn((Transform::from_xy(0.0, 0.0), trail));
    }
  });
  let Some(frame) = frame_of(scene, (48, 32)) else {
    return;
  };
  for y in [6, 16, 26] {
    // The glow row peaks at 89 now that the colour is decoded (it was a
    // dimmer fraction of a brighter, undecoded green)
    assert!(frame.get_pixel(20, y).0[1] > 80, "style at row {y}");
  }
}

#[test]
fn separate_trails_do_not_connect() {
  let scene = Fixture::new(|ctx| {
    for y in [4.0, 28.0] {
      let mut trail = Trail2D::new(Color::new(30, 200, 60, 255), 4.0)
        .with_fade(false)
        .with_lighting(false);
      trail.populate_line(4.0, y, 40.0, y, 8);
      ctx.world.spawn((Transform::from_xy(0.0, 0.0), trail));
    }
  });
  let Some(frame) = frame_of(scene, (48, 32)) else {
    return;
  };
  assert!(
    (10..22).all(|y| frame.get_pixel(20, y).0[1] < 100),
    "nothing between the trails"
  );
}

/// Draws a horizontal debug line every update (camera zoomed out 4x).
struct DebugLine;

impl Scene for DebugLine {
  fn on_enter(&mut self, ctx: &mut SceneContext) {
    ctx.camera().set_zoom(0.25);
  }
  fn update(&mut self, ctx: &mut SceneContext, _dt: f32) -> SceneAction {
    let centre = ctx.camera().position();
    ctx.debug_draw().line(
      centre - Vec2::new(40.0, 0.0),
      centre + Vec2::new(40.0, 0.0),
      Color::new(30, 200, 60, 255),
    );
    SceneAction::Continue
  }
}

#[test]
fn a_debug_line_is_one_pixel_wide_when_zoomed_out() {
  let Some(mut engine) = start(
    EngineBuilder::new()
      .resolution(64, 32)
      .start_scene(DebugLine),
  ) else {
    return;
  };
  engine.step_frames(2).unwrap();
  let frame = engine.frame().unwrap();
  let rows = (0..32)
    .filter(|&y| frame.get_pixel(32, y).0[1] > 150)
    .count();
  assert_eq!(rows, 1);
}

/// On a pixel-art target, a debug line and a `Line2D`, each a pixel wide,
/// along the whole coordinate y = 600 (the camera centred on it)
struct WholeCoordinateLines;

impl Scene for WholeCoordinateLines {
  fn on_enter(&mut self, ctx: &mut SceneContext) {
    ctx.look().tonemap = Tonemap::Clamp;
    ctx.camera().set_position(32.0, 600.0);
    ctx.world.spawn((
      Transform::from_xy(0.0, 0.0),
      Line2D::horizontal(600.0, 36.0, 60.0, Color::WHITE, 1.0).with_edge(LineEdge::Hard),
    ));
  }
  fn update(&mut self, ctx: &mut SceneContext, _dt: f32) -> SceneAction {
    ctx
      .debug_draw()
      .line(Vec2::new(4.0, 600.0), Vec2::new(28.0, 600.0), Color::WHITE);
    SceneAction::Continue
  }
}

#[test]
fn a_debug_line_on_pixel_art_breaks_ties_as_a_line_does() {
  // A point on a whole coordinate takes the pixel above it (or to its
  // left), as the rasteriser's top-left rule and sprites do: the debug line
  // (Smooth, on pixel centres) and the Hard `Line2D` along y = 600 both draw
  // world row 599, the image's row 31 with the camera's centre on row 32's
  // top edge
  let Some(mut engine) = start(
    EngineBuilder::new()
      .pixel_art(64, 64)
      .start_scene(WholeCoordinateLines),
  ) else {
    return;
  };
  engine.step_frames(2).unwrap();
  let frame = engine.frame().unwrap();
  let rows = |x: u32| -> Vec<u32> {
    (0..64)
      .filter(|&y| frame.get_pixel(x, y).0[0] > 128)
      .collect()
  };
  assert_eq!(rows(48), [31], "the line");
  assert_eq!(rows(16), [31], "the debug line");
}

#[test]
fn split_screen_cameras_each_see_their_own_parallax() {
  let scene = Fixture::new(|ctx| {
    // A screen-fixed layer (scroll 0) sits at each viewport's top-left
    let green = solid(ctx, 8, GREEN);
    ctx.world.spawn(ParallaxLayer::new(&green));
    ctx.camera().set_viewport(Viewport::new(0.0, 0.0, 0.5, 1.0));
    ctx.world.spawn((
      Transform::from_xy(1000.0, 0.0),
      Camera2d {
        viewport: Viewport::new(0.5, 0.0, 0.5, 1.0),
        order: 1,
        ..Default::default()
      },
    ));
  });
  let Some(frame) = frame_of(scene, (64, 32)) else {
    return;
  };
  assert_eq!(frame.get_pixel(2, 2).0, GREEN, "left camera");
  assert_eq!(frame.get_pixel(34, 2).0, GREEN, "right camera");
}

#[test]
fn pixel_art_sprites_turn_with_a_rotated_camera() {
  /// A 16x16 red square at the view's centre, the camera turned by `angle`.
  struct Turned(f32);
  impl Scene for Turned {
    fn on_enter(&mut self, ctx: &mut SceneContext) {
      ctx.camera().set_position(32.0, 16.0);
      ctx.camera().set_rotation(self.0);
      let image = solid(ctx, 16, RED);
      ctx
        .world
        .spawn((Transform::from_xy(32.0, 16.0), Renderable::image(image)));
    }
    fn update(&mut self, _ctx: &mut SceneContext, _dt: f32) -> SceneAction {
      SceneAction::Continue
    }
  }
  let reds = |builder: EngineBuilder| {
    let mut engine = start(builder)?;
    engine.step_frames(2).unwrap();
    let frame = engine.frame().unwrap();
    Some(frame.pixels().filter(|p| p.0 == RED).count())
  };
  for angle in [0.3, std::f32::consts::FRAC_PI_4] {
    let Some(smooth) = reds(
      EngineBuilder::new()
        .resolution(64, 32)
        .start_scene(Turned(angle)),
    ) else {
      return;
    };
    let pixel_art = reds(
      EngineBuilder::new()
        .pixel_art(64, 32)
        .start_scene(Turned(angle)),
    )
    .unwrap();
    // The same turned square, give or take its edge pixels
    assert!(
      pixel_art.abs_diff(smooth) <= 40,
      "at {angle} rad: {pixel_art} red pixels in pixel art, {smooth} smooth"
    );
  }
}

/// Two additive white squares (2.0 in linear light), halved by a multiply.
struct PileUp;

impl Scene for PileUp {
  fn on_enter(&mut self, ctx: &mut SceneContext) {
    let white = solid(ctx, 32, [255, 255, 255, 255]);
    for z in 0..2 {
      ctx.world.spawn((
        Transform::from_xy(16.0, 16.0),
        Renderable::image(white.clone())
          .with_z_order(z)
          .with_blend(BlendMode::Additive),
      ));
    }
    // sRGB 188 is half in linear light
    let image = solid(ctx, 32, [188, 188, 188, 255]);
    ctx.world.spawn((
      Transform::from_xy(16.0, 16.0),
      Renderable::image(image)
        .with_z_order(2)
        .with_blend(BlendMode::Multiply),
    ));
  }

  fn update(&mut self, _ctx: &mut SceneContext, _dt: f32) -> SceneAction {
    SceneAction::Continue
  }
}

#[test]
fn light_above_white_survives_until_the_tonemap() {
  let Some(mut engine) = start(EngineBuilder::new().resolution(32, 32).start_scene(PileUp)) else {
    return;
  };
  engine.step_frames(2).unwrap();
  let pixel = engine.frame().unwrap().get_pixel(16, 16).0;
  // 2.0 halved is 1.0 (white); an image clamped at 1.0 shows 188
  assert!(pixel[0] > 230, "{pixel:?}");
}

#[test]
fn a_glowing_line_over_white_keeps_its_look() {
  // A glowing line over a grey of `below`
  fn glow_over(ctx: &mut SceneContext, below: u8) {
    let image = solid(ctx, 64, [below, below, below, 255]);
    ctx.world.spawn((
      Transform::from_xy(0.0, 0.0),
      Renderable::image(image)
        .with_anchor(Anchor::TopLeft)
        .with_z_order(0),
    ));
    let mut trail = Trail2D::new(Color::new(100, 200, 255, 255), 20.0)
      .with_style(TrailStyle::Glow)
      .with_fade(false)
      .with_lighting(false);
    // Through the centres of pixel row 31, the glow's core
    trail.populate_line(4.0, 31.5, 60.0, 31.5, 8);
    ctx.world.spawn((Transform::from_xy(0.0, 0.0), trail));
  }
  let core_red = |scene| frame_of(scene, (64, 64)).map(|frame| frame.get_pixel(32, 31).0[0]);
  let (Some(over_white), Some(over_black)) = (
    core_red(Fixture::new(|ctx| glow_over(ctx, 255))),
    core_red(Fixture::new(|ctx| glow_over(ctx, 0))),
  ) else {
    return;
  };
  // Glow alpha peaks above 1 at the core, which hides what is below
  // whole; above 1 it must not subtract from it, so the core is the same
  // over white as over black (0.127, the decoded 100, times the core's
  // brightness and alpha, about 1.7 averaged over its pixel)
  assert!(
    over_white.abs_diff(over_black) <= 1 && over_white > 110,
    "core red {over_white} over white, {over_black} over black"
  );
}

#[test]
fn a_line_shows_the_colour_it_names() {
  let scene = Fixture::new(|ctx| {
    ctx.world.spawn((
      Transform::from_xy(0.0, 0.0),
      Line2D::horizontal(16.0, 0.0, 32.0, Color::rgb(128, 128, 128), 8.0),
    ));
  });
  let Some(frame) = frame_of(scene, (32, 32)) else {
    return;
  };
  let pixel = frame.get_pixel(16, 16).0;
  // Read as linear (the old rule) it showed about 188
  assert!(pixel[0].abs_diff(128) <= 1, "{pixel:?}");
}

/// The sRGB byte a white line shows where it covers `cover` of a pixel
/// whose background shows `background`
fn white_over(cover: f32, background: u8) -> u8 {
  let b = background as f32 / 255.0;
  let below = if b <= 0.040_45 {
    b / 12.92
  } else {
    ((b + 0.055) / 1.055).powf(2.4)
  };
  let cover = cover.clamp(0.0, 1.0);
  let c = cover + (1.0 - cover) * below;
  let encoded = if c <= 0.003_130_8 {
    12.92 * c
  } else {
    1.055 * c.powf(1.0 / 2.4) - 0.055
  };
  (encoded * 255.0).round() as u8
}

/// A one-pixel box's overlap with a strip of half width `hw` whose centre
/// line is `d` away (both in pixels)
fn strip_cover(d: f32, hw: f32) -> f32 {
  ((d + 0.5).min(hw) - (d - 0.5).max(-hw)).clamp(0.0, 1.0)
}

#[test]
fn the_fringe_is_one_pixel_of_the_image_drawn() {
  // A white line 1.75 pixels of its image each side of its centre, which
  // lies on a row's middle: the rows two away, whose centres lie a quarter
  // pixel past its edge, show a quarter cover. They are drawn only when the
  // fringe reaches a pixel of that image past the edge, and covered by a
  // quarter only when the distances are counted in its pixels
  struct Case {
    name: &'static str,
    builder: fn() -> EngineBuilder,
    /// Where the line's centre row and the column read are in the frame
    row: u32,
    column: u32,
  }
  struct ImageCamera;
  impl Scene for ImageCamera {
    fn on_enter(&mut self, ctx: &mut SceneContext) {
      ctx.look().tonemap = Tonemap::Clamp;
      // Seen at zoom 2 by a camera drawing into a 32 x 32 image, shown
      // pixel for pixel by a sprite over the frame's 16..48
      let target = ctx.render_targets().create(32, 32);
      ctx.world.spawn((
        Transform::from_xy(1000.0, 1000.0),
        Camera2d {
          target: CameraTarget::Texture(target),
          zoom: 2.0,
          ..Default::default()
        },
      ));
      ctx.world.spawn((
        Transform::from_xy(32.0, 32.0),
        Renderable::render_target(target),
      ));
      ctx.world.spawn((
        Transform::from_xy(0.0, 0.0),
        Line2D::horizontal(1000.25, 980.0, 1020.0, Color::WHITE, 1.75),
      ));
    }
  }
  struct Turned;
  impl Scene for Turned {
    fn on_enter(&mut self, ctx: &mut SceneContext) {
      ctx.look().tonemap = Tonemap::Clamp;
      let angle = 0.3f32;
      ctx.camera().set_position(32.0, 16.0);
      ctx.camera().set_rotation(angle);
      // Along the camera's x axis, half a pixel below its centre
      let turn = Vec2::from_angle(angle);
      let at = |x: f32, y: f32| Vec2::new(32.0, 16.0) + turn.rotate(Vec2::new(x, y));
      ctx.world.spawn((
        Transform::from_xy(0.0, 0.0),
        Line2D::segment(at(-40.0, 0.5), at(40.0, 0.5), Color::WHITE, 3.5),
      ));
    }
  }
  struct Fitted;
  impl Scene for Fitted {
    fn on_enter(&mut self, ctx: &mut SceneContext) {
      ctx.look().tonemap = Tonemap::Clamp;
      // 64 x 32 world units over a 96 x 48 image: 1.5 pixels a unit
      ctx.camera().set_projection(Projection::Fit {
        width: 64.0,
        height: 32.0,
      });
      ctx.camera().set_position(32.0, 16.0);
      ctx.world.spawn((
        Transform::from_xy(0.0, 0.0),
        Line2D::horizontal(16.0 + 1.0 / 3.0, -10.0, 74.0, Color::WHITE, 7.0 / 3.0),
      ));
    }
  }
  let cases = [
    Case {
      name: "a camera drawing into an image",
      builder: || {
        EngineBuilder::new()
          .resolution(64, 64)
          .start_scene(ImageCamera)
      },
      row: 32,
      column: 32,
    },
    Case {
      name: "a turned camera",
      builder: || EngineBuilder::new().resolution(64, 32).start_scene(Turned),
      row: 16,
      column: 32,
    },
    Case {
      name: "a fitted view at 1.5",
      builder: || EngineBuilder::new().resolution(96, 48).start_scene(Fitted),
      row: 24,
      column: 48,
    },
  ];
  for case in cases {
    let Some(mut engine) = start((case.builder)()) else {
      return;
    };
    engine.step_frames(2).unwrap();
    let frame = engine.frame().unwrap();
    let background = frame.get_pixel(case.column, case.row + 6).0[0];
    for offset in -3i32..=3 {
      let y = (case.row as i32 + offset) as u32;
      let shown = frame.get_pixel(case.column, y).0[0];
      let expected = white_over(strip_cover(offset.abs() as f32, 1.75), background);
      assert!(
        shown.abs_diff(expected) <= 3,
        "{}: row {offset} from the centre shows {shown}, not {expected}",
        case.name
      );
    }
  }
}

#[test]
fn a_miter_tip_reaching_into_view_is_drawn() {
  // A sharp corner just left of the view, 20 wide: its miter's tip reaches
  // 3.6 half widths, 36 units, to the right of the corner, about 21 into
  // the view, while its points and their half widths stay out of it
  let scene = Fixture::new(|ctx| {
    let corner = Vec2::new(-15.0, 32.0);
    let back = |angle: f32| corner + Vec2::from_angle(angle) * 100.0;
    let half = 16.0f32.to_radians();
    ctx.world.spawn((
      Transform::from_xy(0.0, 0.0),
      Line2D::new(
        vec![
          back(std::f32::consts::PI - half),
          corner,
          back(std::f32::consts::PI + half),
        ],
        Color::new(0, 255, 0, 255),
        20.0,
      ),
    ));
  });
  let Some(frame) = frame_of(scene, (64, 64)) else {
    return;
  };
  let pixel = frame.get_pixel(8, 32).0;
  assert!(is_line(pixel), "{pixel:?}");
}

// ---------------------------------------------------------------------------
// Mirrored transforms
// ---------------------------------------------------------------------------

const BLACK: [u8; 4] = [0, 0, 0, 255];

/// An image 8 x 6 px: a blue top row over a red left half and a green right
/// half, so that a mirror and a half turn show differently
fn two_tone() -> Image {
  let data: Vec<u8> = (0..8 * 6)
    .flat_map(|i| match (i % 8, i / 8) {
      (_, 0) => BLUE,
      (x, _) if x < 4 => RED,
      _ => GREEN,
    })
    .collect();
  Image::from_rgba(data, 8, 6).expect("the pixels fill the image")
}

/// How a two-tone image is expected to show: its box's left, top and width
/// (it is 6 px high), whether its halves are swapped, and whether its blue
/// row is at the top
#[derive(Clone, Copy)]
struct TwoTone {
  left: u32,
  top: u32,
  width: u32,
  mirrored: bool,
  blue_on_top: bool,
}

/// Checks every pixel of a 64 px frame: the two-tone image as `shown`, the
/// black boxes of `under` where it does not cover them, and the background
/// (the bottom-right pixel) everywhere else
fn assert_two_tone(
  frame: &image::RgbaImage,
  shown: TwoTone,
  under: &[(u32, u32, u32, u32)],
  what: &str,
) {
  let background = frame.get_pixel(63, 63).0;
  let blue_row = if shown.blue_on_top {
    shown.top
  } else {
    shown.top + 5
  };
  for y in 0..64 {
    for x in 0..64 {
      let in_box = (shown.left..shown.left + shown.width).contains(&x)
        && (shown.top..shown.top + 6).contains(&y);
      let want = if in_box && y == blue_row {
        BLUE
      } else if in_box {
        let left_half = x < shown.left + shown.width / 2;
        if left_half != shown.mirrored {
          RED
        } else {
          GREEN
        }
      } else if under
        .iter()
        .any(|&(x0, y0, w, h)| (x0..x0 + w).contains(&x) && (y0..y0 + h).contains(&y))
      {
        BLACK
      } else {
        background
      };
      assert_eq!(frame.get_pixel(x, y).0, want, "{what}: pixel ({x}, {y})");
    }
  }
}

/// A scene that draws nothing of its own
struct Bare;

impl Scene for Bare {
  fn on_enter(&mut self, ctx: &mut SceneContext) {
    ctx.look().tonemap = Tonemap::Clamp;
  }
}

/// A pixel-art engine 64 px square with nothing in it
fn empty_stage() -> Option<HeadlessEngine> {
  start(EngineBuilder::new().pixel_art(64, 64).start_scene(Bare))
}

/// A frame `numerator / denominator` of a fixed step long, which must run
/// no step: it draws that much further between the last two steps
fn part_step(engine: &mut HeadlessEngine, numerator: u32, denominator: u32) {
  let time = engine.world().resource::<Time>();
  let (timestep, steps) = (time.fixed.timestep_duration(), time.fixed.step_count());
  engine.step_real(timestep * numerator / denominator);
  let now = engine.world().resource::<Time>().fixed.step_count();
  assert_eq!(now, steps, "part of a step runs no step");
}

#[test]
fn a_sprite_under_a_mirrored_transform_draws_mirrored() {
  let Some(mut engine) = empty_stage() else {
    return;
  };
  let image = engine
    .world_mut()
    .resource_mut::<Assets<Image>>()
    .add(two_tone());
  // One sprite at a time, 8 x 6 px with its centre on (32, 32): it spans
  // x 28..36 and y 29..35
  let shown = |engine: &mut HeadlessEngine, transform: Transform, renderable: Renderable| {
    let entity = engine.world_mut().spawn((transform, renderable)).id();
    engine.step_frames(2).unwrap();
    let frame = engine.frame().unwrap();
    engine.world_mut().despawn(entity);
    frame
  };
  let centred = TwoTone {
    left: 28,
    top: 29,
    width: 8,
    mirrored: false,
    blue_on_top: true,
  };
  let at = |scale: Vec2| Transform::from_xy(32.0, 32.0).with_scale(scale);
  let sprite = || Renderable::image(image.clone());
  assert_two_tone(
    &shown(&mut engine, at(Vec2::ONE), sprite()),
    centred,
    &[],
    "as it is",
  );

  // A negative x scale mirrors it left to right: its halves swap, and its
  // top row stays on top (a half turn would put it at the bottom)
  let mirrored = TwoTone {
    mirrored: true,
    ..centred
  };
  let left_to_right = Vec2::new(-1.0, 1.0);
  assert_two_tone(
    &shown(&mut engine, at(left_to_right), sprite()),
    mirrored,
    &[],
    "scaled (-1, 1)",
  );
  // A negative y scale mirrors it top to bottom
  let upside_down = TwoTone {
    blue_on_top: false,
    ..centred
  };
  assert_two_tone(
    &shown(&mut engine, at(Vec2::new(1.0, -1.0)), sprite()),
    upside_down,
    &[],
    "scaled (1, -1)",
  );
  // A mirror and a flip of the same axis undo each other
  assert_two_tone(
    &shown(&mut engine, at(left_to_right), sprite().with_flip_x(true)),
    centred,
    &[],
    "scaled (-1, 1) and flipped left to right",
  );
  // Both axes negative is a half turn, not a mirror
  let turned = TwoTone {
    mirrored: true,
    blue_on_top: false,
    ..centred
  };
  assert_two_tone(
    &shown(&mut engine, at(Vec2::new(-1.0, -1.0)), sprite()),
    turned,
    &[],
    "scaled (-1, -1)",
  );

  // Its anchor mirrors with it: placed by its top-left corner on (32, 32),
  // the mirrored sprite lies left of that corner, x 24..32 and y 32..38,
  // and its drop shadow (black, 12 px down) is its own shape there
  let cornered = sprite().with_anchor(Anchor::TopLeft).with_drop_shadow(
    DropShadow::new()
      .offset(0.0, 12.0)
      .color(Color::new(0, 0, 0, 255)),
  );
  let left_of_corner = TwoTone {
    left: 24,
    top: 32,
    ..mirrored
  };
  assert_two_tone(
    &shown(&mut engine, at(left_to_right), cornered),
    left_of_corner,
    &[(24, 44, 8, 6)],
    "mirrored about its top-left corner",
  );

  // A child of a mirrored parent is mirrored about the parent: 10 px right
  // and 4 down of a parent on (32, 32) scaled (-1, 1), its centre is on
  // (22, 36)
  let parent = engine.world_mut().spawn(at(left_to_right)).id();
  let child = engine
    .world_mut()
    .spawn((Transform::from_xy(10.0, 4.0), sprite(), ChildOf(parent)))
    .id();
  engine.step_frames(2).unwrap();
  let below_parent = TwoTone {
    left: 18,
    top: 33,
    ..mirrored
  };
  assert_two_tone(
    &engine.frame().unwrap(),
    below_parent,
    &[],
    "under a mirrored parent",
  );
  engine.world_mut().despawn(child);
}

/// An engine with an interpolated two-tone sprite centred on (32, 32),
/// scaled (`x`, 1), after two steps
fn interpolated_two_tone(x: f32) -> Option<(HeadlessEngine, Entity)> {
  let mut engine = empty_stage()?;
  let world = engine.world_mut();
  let image = world.resource_mut::<Assets<Image>>().add(two_tone());
  let sprite = world
    .spawn((
      Transform::from_xy(32.0, 32.0).with_scale(Vec2::new(x, 1.0)),
      Renderable::image(image),
      Interpolated,
    ))
    .id();
  engine.step_frames(2).unwrap();
  Some((engine, sprite))
}

/// Scales `sprite` to (`x`, 1) and runs the step that sees it
fn scale_to(engine: &mut HeadlessEngine, sprite: Entity, x: f32) {
  let mut transform = engine.world_mut().get_mut::<Transform>(sprite).unwrap();
  transform.scale = Vec2::new(x, 1.0);
  engine.step().unwrap();
}

/// The two-tone image centred on (32, 32), `width` px wide
fn centred(width: u32, mirrored: bool) -> TwoTone {
  TwoTone {
    left: 32 - width / 2,
    top: 29,
    width,
    mirrored,
    blue_on_top: true,
  }
}

#[test]
fn an_interpolated_mirrored_sprite_keeps_its_mirror_between_steps() {
  // Mirrored and growing from 8 to 16 px wide in one step: the frame of
  // the whole step draws it as it was, and half a step later it is 12 px
  // wide, still mirrored, its top row on top
  let Some((mut engine, sprite)) = interpolated_two_tone(-1.0) else {
    return;
  };
  scale_to(&mut engine, sprite, -2.0);
  assert_two_tone(&engine.frame().unwrap(), centred(8, true), &[], "as it was");
  part_step(&mut engine, 1, 2);
  let half = engine.frame().unwrap();
  assert_two_tone(&half, centred(12, true), &[], "half way, still mirrored");
}

#[test]
fn a_sprite_mirrored_in_a_step_closes_and_opens_without_turning() {
  // Turned round in one step, from (2, 1) to (-2, 1), it closes and opens
  // again the other way: a quarter of the way it is 8 px wide as it was,
  // three quarters of the way 8 px wide and mirrored, and its top row is
  // on top all along
  let Some((mut engine, sprite)) = interpolated_two_tone(2.0) else {
    return;
  };
  scale_to(&mut engine, sprite, -2.0);
  assert_two_tone(&engine.frame().unwrap(), centred(16, false), &[], "wide");
  part_step(&mut engine, 1, 4);
  let closing = engine.frame().unwrap();
  assert_two_tone(&closing, centred(8, false), &[], "a quarter of the way");
  part_step(&mut engine, 1, 2);
  let opening = engine.frame().unwrap();
  assert_two_tone(&opening, centred(8, true), &[], "three quarters of the way");
}
