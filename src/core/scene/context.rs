//! The context scene callbacks receive.

use crate::core::asset::{Assets, AssetsView, Handle};
use crate::core::audio::AudioView;
use crate::core::console::ConsoleScope;
use crate::core::cursor::{CursorRequest, CursorStyle, CustomCursorData};
use crate::core::ecs::{
  Bundle, Entity, IntoScheduleConfigs, Message, Messages, Mut, Mutable, Resource, ScheduleSystem,
  World, WorldExt,
};
use crate::core::graphics::{CameraMut, Image, RenderTargets, ScreenMapping};
use crate::core::input::{Actions, Input};
use crate::core::lighting::LightingSettings;
use crate::core::messages::{SceneMessages, register_message};
use crate::core::particles::ParticlesView;
use crate::core::physics::Physics;
use crate::core::render::Look;
use crate::core::render::{DebugDraw, RenderPipeline};
use crate::core::saves::SavesView;
use crate::core::schedule::{Phase, SceneScheduleError, SceneSchedules};
use crate::core::settings::Settings;
use crate::core::shaders::EffectsManager;
use crate::core::text::Fonts;
use crate::core::tilemap::MapsView;
use crate::core::time::Time;
use crate::core::ui::{NodesView, Theme, UiTheme};
use crate::core::window::{DisplayMode, WindowInfo, WindowRequest};

#[cfg(test)]
use super::SceneSlot;

/// What a scene callback can reach.
///
/// `time` and `input` are the engine's resources, taken out of the world for
/// the duration of the callback (systems see them as resources as usual).
/// Everything else lives in `world`; the helpers below are shorthands for
/// it, `assets()` (the asset registry) among them. The engine inserts every
/// resource the helpers read before any scene runs.
pub struct SceneContext<'a> {
  pub world: &'a mut World,
  pub time: &'a mut Time,
  pub input: &'a mut Input,
  schedules: &'a mut SceneSchedules,
  messages: &'a mut SceneMessages,
  scope_id: u64,
}

impl SceneContext<'_> {
  /// Build a context for `slot` over `world`, run `f`, put the scoped resources back.
  ///
  /// Panics if `Time` or `Input` is not a resource (the engine inserts both
  /// at startup).
  #[cfg(test)]
  pub(crate) fn scoped<R>(
    world: &mut World,
    slot: &mut SceneSlot,
    f: impl FnOnce(&mut SceneContext<'_>) -> R,
  ) -> R {
    Self::scoped_parts(
      world,
      &mut slot.schedules,
      &mut slot.messages,
      slot.scope_id,
      f,
    )
  }

  /// `scoped` over a slot's parts, so the caller can hold the slot's scene too.
  pub(super) fn scoped_parts<R>(
    world: &mut World,
    schedules: &mut SceneSchedules,
    messages: &mut SceneMessages,
    scope_id: u64,
    f: impl FnOnce(&mut SceneContext<'_>) -> R,
  ) -> R {
    schedules.begin_callback();
    world.resource_scope(|world, mut time: Mut<Time>| {
      world.resource_scope(|world, mut input: Mut<Input>| {
        let mut ctx = SceneContext {
          world,
          time: &mut time,
          input: &mut input,
          schedules,
          messages,
          scope_id,
        };
        f(&mut ctx)
      })
    })
  }

  // --- assets ---

  /// The asset registry: load, get and add assets of every type. The view
  /// borrows the context, so take it for each use:
  ///
  /// ```
  /// use ryo2d::prelude::*;
  ///
  /// struct Level(String);
  /// impl Asset for Level {}
  ///
  /// fn level_name(ctx: &mut SceneContext<'_>, level: &Handle<Level>) -> Option<String> {
  ///   ctx.assets().get(level).map(|level| level.0.clone())
  /// }
  /// ```
  pub fn assets(&mut self) -> AssetsView<'_> {
    AssetsView::new(self.world)
  }

  // --- audio ---

  /// The audio engine: play sounds, each returning the [`Voice`](crate::core::audio::Voice)
  /// that controls it. The view borrows the context, so take it for each use:
  ///
  /// ```
  /// use ryo2d::prelude::*;
  ///
  /// fn coin(ctx: &mut SceneContext<'_>, clip: &Handle<AudioClip>) -> Voice {
  ///   ctx.audio().play(clip)
  /// }
  /// ```
  pub fn audio(&mut self) -> AudioView<'_> {
    AudioView::new(self.world)
  }

  // --- saves ---

  /// The game's saves: save, load, list and delete slots. A save is checked
  /// and queued here, and written on a thread of its own (a `SaveFinished`
  /// message reports it); a load is immediate. The view borrows the context,
  /// so take it for each use:
  ///
  /// ```
  /// use ryo2d::prelude::*;
  ///
  /// fn best(ctx: &mut SceneContext<'_>) -> u32 {
  ///   ctx.saves().load::<u32>("best").map_or(0, |saved| saved.data)
  /// }
  /// ```
  pub fn saves(&self) -> SavesView<'_> {
    SavesView::new(self.world)
  }

  // --- particles ---

  /// The engine's particles: play an effect once where something happened,
  /// read the live count against the budget, or clear every particle. The
  /// view borrows the context, so take it for each use:
  ///
  /// ```
  /// use ryo2d::prelude::*;
  ///
  /// fn explode(ctx: &mut SceneContext<'_>, sparks: &Handle<ParticleEffect>, at: Vec2) {
  ///   ctx.particles().play_at(sparks, at);
  /// }
  /// ```
  pub fn particles(&mut self) -> ParticlesView<'_> {
    ParticlesView::new(self.world)
  }

  // --- settings ---

  /// The player's settings: the volumes, the window size, the display mode,
  /// vsync, the FPS counter and the game's own sections. A change applies
  /// the same frame, after the scene's update:
  ///
  /// ```
  /// use ryo2d::prelude::*;
  ///
  /// fn mute_music(ctx: &mut SceneContext<'_>) {
  ///   ctx.settings().set_volume(VolumeKind::Music, 0.0);
  /// }
  /// ```
  pub fn settings(&mut self) -> Mut<'_, Settings> {
    self.world.resource_mut::<Settings>()
  }

  // --- maps ---

  /// The spawned maps ([`MapRoot`](crate::core::tilemap::MapRoot) entities):
  /// read and edit their tiles, and convert between world positions and
  /// cells. The view borrows the context, so take it for each use:
  ///
  /// ```
  /// use ryo2d::prelude::*;
  ///
  /// fn wall_at(ctx: &mut SceneContext<'_>, map: Entity, at: Vec2) -> bool {
  ///   let maps = ctx.maps();
  ///   maps
  ///     .world_to_cell(map, "collision", at)
  ///     .and_then(|cell| maps.intgrid(map, "collision", cell))
  ///     .is_some()
  /// }
  /// ```
  pub fn maps(&mut self) -> MapsView<'_> {
    MapsView::new(self.world)
  }

  // --- systems and messages ---

  /// Add systems that run while this scene is active (or below an
  /// `updates_below` scene) and go away with it. Add them once, in
  /// `on_enter`.
  ///
  /// Only `Phase::FixedUpdate` and `Phase::Update` take scene systems, and
  /// they run in the phase's `Game` set (`FixedSet::Game`: after the scene's
  /// `update`, before physics; `UpdateSet::Game`). A call is refused, adding
  /// none of its systems, when it places them anywhere else
  /// (`SceneScheduleError::EngineSet`; `EngineBuilder::add_systems` places
  /// systems anywhere), or when this place in the code added any of them in
  /// an earlier callback, as a call in `update` would every step
  /// (`SceneScheduleError::AlreadyAdded`).
  #[track_caller]
  pub fn add_systems<M>(
    &mut self,
    phase: Phase,
    systems: impl IntoScheduleConfigs<ScheduleSystem, M>,
  ) -> Result<(), SceneScheduleError> {
    self.schedules.add_systems(phase, systems, self.world)
  }

  /// Every `T` written since this scene last read them.
  pub fn messages<T: Message + Clone>(&mut self) -> Vec<T> {
    self.messages.read::<T>(self.world)
  }

  /// Write a message for systems and scenes to read; registers `T` on first use.
  pub fn write_message<T: Message>(&mut self, message: T) {
    register_message::<T>(self.world);
    self.world.resource_mut::<Messages<T>>().write(message);
  }

  // --- resources ---

  pub fn resource<T: Resource>(&self) -> Option<&T> {
    self.world.get_resource::<T>()
  }

  pub fn resource_mut<T: Resource<Mutability = Mutable>>(&mut self) -> Option<Mut<'_, T>> {
    self.world.get_resource_mut::<T>()
  }

  /// The resource, inserting `T::default()` first if it is missing.
  pub fn resource_or_default<T: Resource<Mutability = Mutable> + Default>(&mut self) -> Mut<'_, T> {
    self.world.get_resource_or_insert_with(T::default)
  }

  pub fn insert_resource<T: Resource>(&mut self, value: T) {
    self.world.insert_resource(value);
  }

  /// The game's actions and their bindings ([`Actions`]): bind "jump" here and
  /// read it with `ctx.input.action_pressed("jump")`
  pub fn actions(&mut self) -> &mut Actions {
    self.input.actions_mut()
  }

  /// Screen-wide post-process effects.
  pub fn effects(&mut self) -> Mut<'_, EffectsManager> {
    self.world.resource_mut::<EffectsManager>()
  }

  /// The simulation: forces and impulses, queries and contact state.
  pub fn physics(&self) -> &Physics {
    self.world.resource::<Physics>()
  }

  /// The simulation, to apply forces and impulses (queued for the next step).
  pub fn physics_mut(&mut self) -> Mut<'_, Physics> {
    self.world.resource_mut::<Physics>()
  }

  /// The frame's look: exposure, the tonemap curve and colour grading.
  pub fn look(&mut self) -> Mut<'_, Look> {
    self.world.resource_mut::<Look>()
  }

  /// Whether lighting runs (forced on or off), ambient light and atmosphere.
  /// Volumetric lighting is per light (`Light2D`).
  pub fn lighting(&mut self) -> Mut<'_, LightingSettings> {
    self.world.resource_mut::<LightingSettings>()
  }

  /// The UI theme every scene's UI draws with. `set` or `modify` it and the
  /// change applies from the next frame.
  pub fn ui_theme(&mut self) -> Mut<'_, UiTheme> {
    self.world.resource_mut::<UiTheme>()
  }

  /// Follow the theme asset `theme` with the UI theme: used at once if it is
  /// loaded (one still loading is used when it lands), so `ui_theme().get()`
  /// straight after returns it and a `modify` straight after lasts until the
  /// asset next changes; and used again whenever it changes (its file saved,
  /// or `Assets<Theme>::get_mut`). `ui_theme().set(..)` stops following.
  ///
  /// ```ignore
  /// if let Ok(theme) = ctx.assets().load_now::<Theme>("ui/game.theme.ron") {
  ///   ctx.follow_ui_theme(theme);
  /// }
  /// ```
  pub fn follow_ui_theme(&mut self, theme: Handle<Theme>) {
    crate::core::ui::theme::follow_now(self.world, theme);
  }

  /// The frame's render pipeline: toggle built-in passes or insert game passes.
  ///
  /// The pipeline belongs to the engine, so changes persist across scene
  /// transitions. A pass a scene inserts keeps running after the scene
  /// pops unless the scene removes it.
  pub fn render_pipeline(&mut self) -> Mut<'_, RenderPipeline> {
    self.world.resource_mut::<RenderPipeline>()
  }

  /// The fonts text can use ([`Fonts`]): the faces of the built-in fonts
  /// and of the fonts in `ctx.assets()`, a font added there just before
  /// included. Pick a face's render mode, choose the fonts the built-in
  /// roles use
  pub fn fonts(&mut self) -> Mut<'_, Fonts> {
    // A font the scene has just added is there, with its face
    crate::core::text::fonts_follow_assets(self.world);
    self.world.resource_mut::<Fonts>()
  }

  /// Debug lines, rectangles, circles, arrows and crosses over the world
  /// ([`DebugDraw`]): drawn until the next fixed step when added in
  /// `update`, for one frame otherwise.
  pub fn debug_draw(&mut self) -> Mut<'_, DebugDraw> {
    self.world.resource_mut::<DebugDraw>()
  }

  /// The render targets: textures cameras render into and sprites show.
  /// Changes reach the GPU at the next frame.
  pub fn render_targets(&mut self) -> Mut<'_, RenderTargets> {
    self.world.get_resource_or_init::<RenderTargets>()
  }

  /// Pending window changes (resolution, display mode, UI scale), applied
  /// after the frame.
  pub fn window(&mut self) -> Mut<'_, WindowRequest> {
    self.world.resource_mut::<WindowRequest>()
  }

  /// Pending cursor changes, applied after the frame.
  pub fn cursor(&mut self) -> Mut<'_, CursorRequest> {
    self.world.resource_mut::<CursorRequest>()
  }

  /// The developer console: register this scene's commands, which leave
  /// with it, and print to the console. Does nothing in a build without
  /// the developer tools.
  pub fn console(&mut self) -> ConsoleScope<'_> {
    ConsoleScope::new(self.world, self.scope_id)
  }

  // --- UI nodes ---

  /// This scene's retained UI nodes: spawn trees (in code or from UI files),
  /// find their nodes, set their bindings, drive their lists and read their
  /// events. The view borrows the context, so take it for each use:
  ///
  /// ```
  /// use ryo2d::prelude::*;
  ///
  /// fn show_score(ctx: &mut SceneContext<'_>, score: u32) {
  ///   if let Some(hud) = ctx.nodes().find("hud") {
  ///     ctx.nodes().set(hud, "score", score);
  ///   }
  /// }
  /// ```
  pub fn nodes(&mut self) -> NodesView<'_> {
    NodesView::new(self.world, self.messages, self.scope_id)
  }

  // --- hierarchy and interpolation ---

  /// Spawn `bundle` as a child of `parent`.
  pub fn spawn_child(&mut self, parent: Entity, bundle: impl Bundle) -> Entity {
    self.world.spawn_child(parent, bundle)
  }

  /// Draw the entity at its new transform next frame instead of sliding there.
  pub fn skip_interpolation(&mut self, entity: Entity) {
    self.world.skip_interpolation(entity);
  }

  // --- screen and window ---

  /// The main camera: move, zoom, turn and shake it, and convert between
  /// screen and world positions.
  pub fn camera(&mut self) -> CameraMut<'_> {
    CameraMut::main_or_spawn(self.world)
  }

  /// The size of screen space (logical pixels, or the pixel-art target).
  pub fn screen_size(&self) -> (f32, f32) {
    let size = self.screen_size_vec();
    (size.x, size.y)
  }

  pub fn screen_width(&self) -> f32 {
    self.screen_size_vec().x
  }

  pub fn screen_height(&self) -> f32 {
    self.screen_size_vec().y
  }

  fn screen_size_vec(&self) -> glam::Vec2 {
    self
      .world
      .get_resource::<ScreenMapping>()
      .map_or(glam::Vec2::ONE, ScreenMapping::screen_size)
  }

  /// The window's DPI scale factor: 1.0 for standard displays, 2.0 for HiDPI.
  pub fn scale_factor(&self) -> f64 {
    self
      .world
      .get_resource::<WindowInfo>()
      .map_or(1.0, |info| info.scale_factor)
  }

  /// The current display mode (windowed, borderless, fullscreen).
  pub fn display_mode(&self) -> DisplayMode {
    self
      .world
      .get_resource::<WindowInfo>()
      .map(|info| info.display_mode)
      .unwrap_or_default()
  }

  /// Request a UI scale in render pixels per UI unit, or `None` for the
  /// automatic scale (UI units equal to screen units at any display
  /// scale). Applied after the frame.
  pub fn request_ui_scale(&mut self, scale: Option<f32>) {
    self.window().ui_scale = Some(scale);
  }

  // --- cursor ---

  /// Set the mouse cursor style.
  pub fn set_cursor(&mut self, style: CursorStyle) {
    self.cursor().cursor = Some(style);
  }

  pub fn set_cursor_visible(&mut self, visible: bool) {
    self.cursor().visible = Some(visible);
  }

  pub fn show_cursor(&mut self) {
    self.set_cursor_visible(true);
  }

  pub fn hide_cursor(&mut self) {
    self.set_cursor_visible(false);
  }

  /// Keep the cursor inside the window. macOS and the web cannot confine a
  /// cursor: there it stays free and the engine warns once (see
  /// [`cursor_confinement_supported`](Self::cursor_confinement_supported)).
  pub fn set_cursor_confined(&mut self, confined: bool) {
    self.cursor().confined = Some(confined);
  }

  /// Whether [`set_cursor_confined`](Self::set_cursor_confined) can keep the
  /// cursor in the window here (not on macOS, iOS, Android or the web), for
  /// offering the option only where it works
  pub fn cursor_confinement_supported(&self) -> bool {
    crate::core::cursor::confinement_supported()
  }

  /// Lock the cursor in place for FPS-style mouse look; motion arrives as
  /// `input.mouse_delta()`.
  pub fn set_cursor_locked(&mut self, locked: bool) {
    self.cursor().locked = Some(locked);
  }

  /// Use an image as the cursor; the hotspot is the click point, in pixels
  /// from the image's top-left. An image that is not loaded leaves the
  /// cursor as it is.
  pub fn set_custom_cursor(&mut self, image: &Handle<Image>, hotspot_x: u16, hotspot_y: u16) {
    let Some(images) = self.world.get_resource::<Assets<Image>>() else {
      return;
    };
    let (Some(shown), Some(version)) = (images.get(image), images.version(image)) else {
      return;
    };
    let id = image.id();
    let data = CustomCursorData {
      rgba: shown.data().to_vec(),
      width: shown.width() as u16,
      height: shown.height() as u16,
      hotspot_x,
      hotspot_y,
      // A changed or reloaded image is another cursor
      id: format!("image-{}v{}-{version}", id.index(), id.generation()),
    };
    self.cursor().custom_cursor = Some(data);
  }

  /// Use an image as the cursor with the hotspot at its centre.
  pub fn set_custom_cursor_centered(&mut self, image: &Handle<Image>) {
    let Some(size) = self.assets().get(image).map(|i| (i.width(), i.height())) else {
      return;
    };
    let hotspot_x = (size.0 / 2) as u16;
    let hotspot_y = (size.1 / 2) as u16;
    self.set_custom_cursor(image, hotspot_x, hotspot_y);
  }
}
