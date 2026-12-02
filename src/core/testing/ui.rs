//! A UI with no window or GPU, driven frame by frame over scripted input

use std::sync::Arc;

use glam::Vec2;
use winit::event::MouseButton;
use winit::keyboard::KeyCode;

use crate::core::asset::{
  Asset, AssetError, AssetEvent, AssetServer, AssetSource, AssetsView, MemorySource, pump,
};
use crate::core::ecs::kernel::{Entity, Message, Messages, Tick, World};
use crate::core::engine::insert_registry;
use crate::core::input::{Direction, GamepadButton, InputView};
use crate::core::messages::{register_message, update_messages};
use crate::core::render::UiSpace;
use crate::core::text::{Fonts, TextEngine};
use crate::core::ui::image_sizes::ImageSizes;
use crate::core::ui::immediate::{PendingRebind, PromptContext, UiCommands};
use crate::core::ui::interact::{
  PointerInput, apply_scroll_requests, resolve_pointer, route_wheel,
};
use crate::core::ui::layout::engine::LayoutEngine;
use crate::core::ui::memory::UiMemory;
use crate::core::ui::nav::{NavInput, NavOutcome, resolve_focus};
use crate::core::ui::theme::{load_skin, warn_once};
use crate::core::ui::widgets::scroll::drag_ahead;
use crate::core::ui::{
  BindValue, Theme, UiConsumed, UiContext, UiEvent, UiFile, UiFileError, UiId, UiInput, UiListBind,
  UiNode, UiReloaded, nodes,
};
#[cfg(test)]
use crate::core::ui::{
  memory::Record,
  widgets::list::{ListState, item_id, state_id},
  widgets::scroll::ScrollState,
};

/// How long each frame lasts (seconds)
const FRAME: f64 = 1.0 / 60.0;

/// A UI with no window or GPU: memory, layout, text and the resolve step over
/// scripted input, one call per frame. For unit-testing game UI and for
/// benchmarks.
///
/// Each [`frame`](UiHarness::frame) resolves the input scripted since the
/// last one against the last frame's widgets, as the engine does before the
/// scenes' `ui` hooks, then runs the closure as the top scene's `ui`. A press
/// lands on what the last frame drew, so draw a frame before scripting input
/// for it. A frame that draws nothing (a read such as `ui.focused()`) leaves
/// the UI as the last frame that drew left it.
///
/// ```
/// use ryo2d::prelude::*;
/// use ryo2d::testing::UiHarness;
///
/// fn menu(ui: &mut UiContext<'_>) -> bool {
///   let mut quit = false;
///   ui.column().focus_scope().show(|ui| {
///     ui.button("Play").default_focus();
///     quit = ui.button("Quit").clicked();
///   });
///   quit
/// }
///
/// let mut ui = UiHarness::new(320.0, 240.0);
/// ui.frame(menu); // drawn once, so the next frame can resolve against it
/// ui.frame(menu); // the scope takes focus on its default
/// ui.action("ui.down");
/// ui.frame(menu);
/// ui.action("ui.confirm");
/// assert!(ui.frame(menu));
/// ```
pub struct UiHarness {
  pub(crate) memory: UiMemory,
  pub(crate) layout: LayoutEngine,
  pub(crate) text: TextEngine,
  /// The last frame's commands
  pub(crate) commands: UiCommands,
  size: (f32, f32),
  /// Render pixels per UI unit
  px_scale: f32,
  pointer: PointerInput,
  /// A wheel step for the next frame, in lines
  wheel: Vec2,
  /// A trackpad movement for the next frame, in logical pixels
  trackpad: Vec2,
  /// The navigation input for the next frame
  pub(crate) nav: NavInput,
  /// Keys pressed in the next frame
  pub(crate) keys: Vec<KeyCode>,
  /// Pad buttons pressed in the next frame
  pub(crate) pads: Vec<GamepadButton>,
  /// Text typed in the next frame
  pub(crate) typed: String,
  /// The IME's composition in the next frame
  pub(crate) preedit: String,
  /// Shift is held until it is let go
  pub(crate) shift: bool,
  /// Directions held until they are let go
  pub(crate) holding: [bool; 4],
  /// The scene `frame` runs as the top scene
  pub(crate) scene: u64,
  /// The outcome of the last frame that had navigation input
  pub(crate) outcome: NavOutcome,
  time: f64,
  /// What the widgets and the interaction rules read
  theme: Arc<Theme>,
  /// Moves with every theme the harness is given
  theme_generation: u64,
  /// What prompts read
  pub(crate) prompts: Arc<PromptContext>,
  /// The presses rebinding rows captured in the last frame
  pub(crate) rebinds: Vec<PendingRebind>,
  /// The entities of spawned UI nodes, and the asset registry UI files and
  /// images load through
  world: World,
  /// What the UI sizes images by, brought in line with the world's store
  /// at the start of each frame
  images: ImageSizes,
  /// The query `reload_trees` keeps over the trees built from UI files
  sources: nodes::SourceQuery,
  /// The last frame's node events
  last_events: Vec<UiEvent>,
  /// What the last frame's UI consumed of the input (formatted only for
  /// `frame_snapshot`)
  consumed: UiConsumed,
  /// Whether the node walk replays clean nodes (`set_ui_cache`)
  ui_cache: bool,
  /// Whether the walk spot-checks a clean node a frame (`set_ui_spot_check`)
  ui_spot_check: bool,
  /// Whether clean subtrees are copied from their kept fragments
  /// (`set_ui_fragments`)
  ui_fragments: bool,
  /// The next frame draws before the list pools are updated, as a rerun UI
  /// pass does (a scene switched from `ui` draws its new lists so)
  #[cfg(test)]
  pub(crate) skip_list_update: bool,
}

impl UiHarness {
  /// A UI `width` by `height` UI units with the built-in fonts, at scale 1,
  /// in the dark theme, the pointer at the origin, with an asset registry
  /// over an empty `MemorySource` (`with_asset_source` gives another)
  pub fn new(width: f32, height: f32) -> UiHarness {
    let mut text = TextEngine::new();
    text.sync(&Fonts::with_builtins());
    let mut world = World::new();
    register_message::<UiEvent>(&mut world);
    register_message::<UiReloaded>(&mut world);
    register_message::<UiListBind>(&mut world);
    insert_registry(&mut world, AssetServer::new(MemorySource::new()));
    UiHarness {
      memory: UiMemory::new(),
      layout: LayoutEngine::new(),
      text,
      commands: UiCommands::default(),
      size: (width, height),
      px_scale: 1.0,
      pointer: PointerInput {
        position: Vec2::ZERO,
        pressed: [false; 2],
        released: [false; 2],
        down: [false; 2],
        time: 0.0,
        double_click: 0.3,
      },
      wheel: Vec2::ZERO,
      trackpad: Vec2::ZERO,
      nav: NavInput::default(),
      keys: Vec::new(),
      pads: Vec::new(),
      typed: String::new(),
      preedit: String::new(),
      shift: false,
      holding: [false; 4],
      scene: 1,
      outcome: NavOutcome::default(),
      time: 0.0,
      theme: Arc::new(Theme::dark()),
      theme_generation: 0,
      prompts: Arc::new(PromptContext::default()),
      rebinds: Vec::new(),
      world,
      images: ImageSizes::default(),
      sources: Default::default(),
      last_events: Vec::new(),
      consumed: UiConsumed::default(),
      ui_cache: true,
      ui_spot_check: false,
      ui_fragments: true,
      #[cfg(test)]
      skip_list_update: false,
    }
  }

  /// Spawn a UI node tree as a root of the harness's scene
  pub fn spawn_ui(&mut self, tree: UiNode) -> Entity {
    nodes::spawn_ui(&mut self.world, self.scene, tree)
  }

  /// Bring a spawned tree in line with `tree` in place, as `ctx.nodes().update`
  pub fn update_ui(&mut self, node: Entity, tree: UiNode) -> Entity {
    nodes::update_ui(&mut self.world, node, tree)
  }

  /// Load UI files and images from `source` in place of the empty
  /// `MemorySource`: a `DiskSource` over a folder, as the engine's registry
  /// reads the project's asset folder, or a `MemorySource` of the test's
  /// files. The registry starts afresh, so call it before loading anything
  pub fn with_asset_source(mut self, source: impl AssetSource) -> UiHarness {
    insert_registry(&mut self.world, AssetServer::new(source));
    self
  }

  /// The asset registry of the harness's world, as scenes reach it with
  /// `ctx.assets()`: an `AssetServer` over an empty `MemorySource`, or the
  /// source `with_asset_source` gave. Each frame runs its pump first, as
  /// the engine does
  pub fn assets(&mut self) -> AssetsView<'_> {
    AssetsView::new(&mut self.world)
  }

  /// Load a UI file at once, build its root and spawn it, as
  /// `ctx.nodes().spawn_file`
  pub fn spawn_ui_file(&mut self, path: &str) -> Result<Entity, UiFileError> {
    let file = self.assets().load_now::<UiFile>(path)?;
    let tree = file.root(&mut self.assets())?;
    Ok(self.spawn_ui(tree))
  }

  /// Read a loaded UI file again, as hot reload does when it is saved, and
  /// wait until the reload lands: the next frame brings the trees built from
  /// it in line before drawing. A reload that fails keeps the file as it was
  /// and gives its error
  pub fn reload_ui(&mut self, path: &str) -> Result<(), Arc<AssetError>> {
    reload_and_wait::<UiFile>(&mut self.world, path)
  }

  /// The `M` messages written in the last frame, `UiReloaded` among them
  pub fn messages<M: Message + Clone>(&self) -> impl Iterator<Item = M> {
    self
      .world
      .get_resource::<Messages<M>>()
      .into_iter()
      .flat_map(|messages| messages.iter_current_update_messages().cloned())
  }

  /// The world UI nodes live in
  pub fn world(&self) -> &World {
    &self.world
  }

  /// The world UI nodes live in, to change
  pub fn world_mut(&mut self) -> &mut World {
    &mut self.world
  }

  /// Run the world's change-tick check and clamp the tick the node cache
  /// keeps with it, as the engine does every 1024 frames. The world checks
  /// only once bevy's threshold of ticks has passed since its last check;
  /// whether it did.
  #[doc(hidden)]
  pub fn check_change_ticks(&mut self) -> bool {
    let Some(check) = self.world.check_change_ticks() else {
      return false;
    };
    nodes::check_cache_ticks(&mut self.world, check);
    true
  }

  /// Age the world past bevy's maximum change age, as a long session does,
  /// then run the world's change-tick check and clamp the tick the node
  /// cache keeps ([`check_change_ticks`](Self::check_change_ticks)). Bevy
  /// moves the tick one at a time; an optimised build folds the loop.
  #[doc(hidden)]
  pub fn age_change_ticks(&mut self) {
    for _ in 0..=Tick::MAX.get() {
      self.world.increment_change_tick();
    }
    self.check_change_ticks();
  }

  /// The first node named `name` in the harness's UI trees
  pub fn find_ui(&self, name: &str) -> Option<Entity> {
    nodes::find_ui(&self.world, self.scene, name)
  }

  /// Set a named binding on the tree `node` belongs to, as `ctx.nodes().set`
  pub fn ui_set(&mut self, node: Entity, name: &str, value: impl Into<BindValue>) {
    nodes::bindings::set(&mut self.world, node, name, value.into());
  }

  /// A named binding's value on the tree `node` belongs to, as `ctx.nodes().get`
  pub fn ui_get<T: TryFrom<BindValue>>(&self, node: Entity, name: &str) -> Option<T> {
    nodes::bindings::get(&self.world, node, name).and_then(|value| T::try_from(value).ok())
  }

  /// Change the item count of the list node `list`, as `ctx.nodes().list_count`
  pub fn ui_list_count(&mut self, list: Entity, count: usize) {
    nodes::list_count(&mut self.world, list, count);
  }

  /// Bind every pooled row of the list node `list` again next frame, as
  /// `ctx.nodes().list_refresh`
  pub fn ui_list_refresh(&mut self, list: Entity) {
    nodes::list_refresh(&mut self.world, list, None);
  }

  /// Bind the row holding item `index` of the list node `list` again next
  /// frame, if it is pooled, as `ctx.nodes().list_refresh_row`
  pub fn ui_list_refresh_row(&mut self, list: Entity, index: usize) {
    nodes::list_refresh(&mut self.world, list, Some(index));
  }

  /// Scroll the list node `list` to item `index`, as `ctx.nodes().list_scroll_to`
  pub fn ui_list_scroll_to(&mut self, list: Entity, index: usize) {
    nodes::list_jump(&mut self.world, list, index, false);
  }

  /// Scroll the list node `list` to item `index` and give its row the focus,
  /// as `ctx.nodes().list_focus`
  ///
  /// ```
  /// use ryo2d::prelude::*;
  /// use ryo2d::testing::UiHarness;
  ///
  /// let mut ui = UiHarness::new(320.0, 240.0);
  /// ui.spawn_ui(UiNode::column().focus_scope().child(
  ///   UiNode::list(1000, 20.0).height(100.0).row_shape(|| UiNode::button("Pick")).name("list"),
  /// ));
  /// let list = ui.find_ui("list").expect("spawned");
  /// ui.frame(|_| {});
  /// ui.ui_list_focus(list, 700);
  /// for _ in 0..4 {
  ///   ui.frame(|_| {});
  /// }
  /// ui.action("ui.confirm");
  /// ui.frame(|_| {});
  /// let click = ui.events().iter().find(|e| e.kind == UiEventKind::Clicked);
  /// assert_eq!(click.and_then(|e| ui.ui_list_index(e.node)), Some(700));
  /// ```
  pub fn ui_list_focus(&mut self, list: Entity, index: usize) {
    nodes::list_jump(&mut self.world, list, index, true);
  }

  /// The item of the list row `node` belongs to, as `ctx.nodes().list_index`
  pub fn ui_list_index(&self, node: Entity) -> Option<usize> {
    nodes::list_index(&self.world, node)
  }

  /// The events the node trees sent in the last frame, in walk order
  pub fn events(&self) -> &[UiEvent] {
    &self.last_events
  }

  /// A node's id once it has been drawn: what `ctx.nodes().id` returns
  pub fn ui_id(&self, node: Entity) -> Option<UiId> {
    self
      .world
      .get::<nodes::UiInteraction>(node)
      .and_then(nodes::UiInteraction::id)
  }

  /// Turn the node cache on (the default) or off from the next frame. Off,
  /// the walk builds every node of every tree each frame and keeps no
  /// record, as before caching: for comparing output, or ruling caching out
  /// when chasing a bug.
  pub fn set_ui_cache(&mut self, on: bool) {
    self.ui_cache = on;
  }

  /// Turn fragments on (the default) or off from the next frame. On, with
  /// the node cache, a clean subtree keeps its layout and resolved output
  /// between frames and is copied instead of replayed; off, it is replayed
  /// and resolved every frame: the same output, slower.
  pub fn set_ui_fragments(&mut self, on: bool) {
    self.ui_fragments = on;
  }

  /// Turn the debug spot check on or off from the next frame (off by
  /// default; the engine's is on in debug builds). Each frame it builds one
  /// clean node in place of its replay, taking the records in turn
  /// ([`UiCacheStats::spot_checked`]), and compares the build with the
  /// record: a difference, something the node reads that changed unseen,
  /// warns once naming the node. Release builds have no spot check.
  pub fn set_ui_spot_check(&mut self, on: bool) {
    self.ui_spot_check = on;
  }

  /// What the node walk did in the last frame: the nodes it built (and
  /// which), and how many tree nodes it replayed from records instead
  pub fn ui_cache_stats(&self) -> UiCacheStats {
    UiCacheStats::of(&self.world, &self.memory)
  }

  /// Run the node cache's dirty check alone, as a frame runs it before
  /// drawing the harness scene's trees: what changed since the last check,
  /// then what must be built whatever changed (the interaction roles'
  /// holders, scroll areas, ..). What it marks is built next frame, as it
  /// would be. For benchmarks.
  #[doc(hidden)]
  pub fn ui_dirty_check(&mut self) {
    let space = self.space();
    self.images.refresh(&mut self.world);
    let mut context = UiContext::new(
      &mut self.commands,
      &mut self.text,
      &mut self.memory,
      &mut self.layout,
      space,
      UiInput::default(),
      Arc::clone(&self.theme),
      self.theme_generation,
      &self.images,
    );
    context.begin_scene(self.scene, true);
    nodes::dirty_check(&mut self.world, &context, self.scene);
  }

  /// Draw with `theme` (and take its interaction timings) from the next frame
  pub fn with_theme(mut self, theme: Theme) -> UiHarness {
    self.set_theme(theme);
    self
  }

  /// Draw with `theme` from the next frame, on a harness already built;
  /// its skins' images load through the harness's registry, as the engine
  /// loads them
  pub fn set_theme(&mut self, mut theme: Theme) {
    if theme.missing_skins() {
      let mut assets = AssetsView::new(&mut self.world);
      theme.load_skins(|source| load_skin(&mut assets, source));
    }
    self.theme = Arc::new(theme);
    self.theme_generation += 1;
  }

  /// The theme the next frame draws with
  #[cfg(test)]
  pub(crate) fn theme(&self) -> &Theme {
    &self.theme
  }

  /// Change the UI's size, in UI units, from the next frame
  pub fn resize(&mut self, width: f32, height: f32) {
    self.size = (width, height);
  }

  /// Draw `scale` render pixels per UI unit from the next frame (the UI
  /// keeps its size in UI units)
  #[cfg(test)]
  pub(crate) fn set_ui_scale(&mut self, scale: f32) {
    self.px_scale = scale;
  }

  /// Move the pointer to (x, y) in UI units
  pub fn move_to(&mut self, x: f32, y: f32) {
    self.pointer.position = Vec2::new(x, y);
  }

  /// Press the left button in the next frame; it stays down until `release`
  pub fn press(&mut self) {
    self.pointer.pressed[0] = true;
    self.pointer.down[0] = true;
  }

  /// Release the left button in the next frame
  pub fn release(&mut self) {
    self.pointer.released[0] = true;
    self.pointer.down[0] = false;
  }

  /// A wheel step of (dx, dy) lines in the next frame (+y scrolls up),
  /// routed without Shift
  pub fn wheel(&mut self, dx: f32, dy: f32) {
    self.wheel = Vec2::new(dx, dy);
  }

  /// A trackpad movement of (dx, dy) logical pixels in the next frame (+y
  /// scrolls up); a UI unit is a logical pixel here
  pub fn trackpad(&mut self, dx: f32, dy: f32) {
    self.trackpad = Vec2::new(dx, dy);
  }

  /// Press a UI action in the next frame (and release it after): `"ui.up"`,
  /// `"ui.down"`, `"ui.left"`, `"ui.right"`, `"ui.confirm"`, `"ui.back"`,
  /// `"ui.next"` (Tab), `"ui.tab_next"` or `"ui.tab_prev"`. Another name
  /// warns once and does nothing.
  pub fn action(&mut self, name: &str) {
    match name {
      "ui.up" => self.press_direction(Direction::Up),
      "ui.down" => self.press_direction(Direction::Down),
      "ui.left" => self.press_direction(Direction::Left),
      "ui.right" => self.press_direction(Direction::Right),
      "ui.confirm" => self.nav.confirm = true,
      "ui.back" => self.nav.back = true,
      "ui.next" => self.nav.next = true,
      "ui.tab_next" => self.nav.tab_next = true,
      "ui.tab_prev" => self.nav.tab_prev = true,
      _ => warn_once(format!("harness-action:{name}"), || {
        format!("UiHarness::action: \"{name}\" is not a UI action; ignored")
      }),
    }
  }

  /// The widget with the keyboard and gamepad focus after the last frame
  pub fn focused(&self) -> Option<UiId> {
    let focused = self.memory.interact.focused;
    (focused != UiId::NONE).then_some(focused)
  }

  /// The UI commands the last frame recorded
  pub fn command_count(&self) -> usize {
    self.commands.len()
  }

  /// The UI commands the last frame recorded that can show a pixel
  /// (`UiCommands::visible`), with their orders and slots, and the slot
  /// table, in `Debug` form: two frames that draw the same compare equal,
  /// with fragments on or off
  #[cfg(test)]
  pub(crate) fn commands_debug(&self) -> String {
    let visible: Vec<_> = self.commands.visible().collect();
    format!("{visible:?} {:?}", self.commands.slots())
  }

  /// Everything the oracle compares about the last frame: draw commands,
  /// every record, focus, the events and every UI component's value, in
  /// Debug form
  ///
  /// Also the interaction (sounds, Back and tab use, the drag), the widget
  /// states kept and each scope's remembered focus, the open modals, the
  /// navigation outcome, the captured rebinds and the input the UI took
  /// from the game. Two runs that differ in anything a player or the game
  /// can see differ here. A sprite's reference count is left out: it counts
  /// every holder, and what holds one is no one's business but the engine's.
  #[doc(hidden)]
  pub fn frame_snapshot(&self) -> String {
    ui_snapshot(&UiSnapshot {
      commands: &self.commands,
      memory: &self.memory,
      events: &self.last_events,
      outcome: &self.outcome.used,
      rebinds: &self.rebinds,
      consumed: &self.consumed,
      world: &self.world,
    })
  }

  /// The last frame's fragment runs (`runs_snapshot`): what
  /// `frame_snapshot` leaves out
  #[cfg(test)]
  pub(crate) fn runs_snapshot(&self) -> String {
    runs_snapshot(&self.commands)
  }

  /// Type `text` in the next frame: a focused text field takes it
  pub fn type_text(&mut self, text: &str) {
    self.typed.push_str(text);
  }

  /// What the last frame did to the layout's tree
  #[cfg(test)]
  pub(crate) fn layout_stats(&self) -> crate::core::ui::layout::engine::LayoutStats {
    self.layout.stats()
  }

  /// Where the scroll area `scroll` shows its contents from after the last
  /// frame, as `ui.scroll_offset` (zero for an area never drawn)
  #[cfg(test)]
  pub(crate) fn scroll_offset(&self, scroll: UiId) -> Vec2 {
    self
      .memory
      .peek_state::<ScrollState>(scroll)
      .map_or(Vec2::ZERO, |state| state.offset)
  }

  /// The size of the scroll area `scroll`'s contents as the last frame laid
  /// them out: never less than its view, unless it was given its height (a
  /// list's is its length)
  #[cfg(test)]
  pub(crate) fn scroll_content(&self, scroll: UiId) -> Vec2 {
    self
      .memory
      .peek_state::<ScrollState>(scroll)
      .expect("a scroll area drawn in the last frame")
      .content
  }

  /// The last frame's record of item `key`'s container in the list `list`
  #[cfg(test)]
  pub(crate) fn record_of_key(&self, list: UiId, key: usize) -> Option<Record> {
    let columns = self.memory.peek_state::<ListState>(state_id(list))?.columns;
    self.memory.drawn(item_id(list, columns, key)).copied()
  }

  /// What the list `list` remembers after the last frame (`None` for a
  /// list never drawn)
  #[cfg(test)]
  pub(crate) fn list_state(&self, list: UiId) -> Option<ListState> {
    self.memory.peek_state::<ListState>(state_id(list)).cloned()
  }

  /// The last frame's record of the widget or container `id`
  #[cfg(test)]
  pub(crate) fn record_of(&self, id: UiId) -> Option<Record> {
    self.memory.drawn(id).copied()
  }

  /// Press `direction` for the next frame (and release it after)
  pub(crate) fn press_direction(&mut self, direction: Direction) {
    let k = direction_index(direction);
    self.nav.pressed[k] = true;
    self.nav.held[k] = true;
  }

  /// One frame at 60 fps: resolve the scripted input (the pointer, the wheel
  /// and navigation) against the last frame, run `ui` as the top scene,
  /// reading the scripted keys, text and pointer, and finish the frame. The
  /// harness scene's node trees draw before `ui`, as a scene's do before its
  /// `ui`.
  pub fn frame<R>(&mut self, ui: impl FnOnce(&mut UiContext<'_>) -> R) -> R {
    self.frame_with_world(|context, _| ui(context))
  }

  /// [`frame`](Self::frame), with `ui` given the world the node trees live
  /// in too. The harness scene's node trees draw before `ui`, as a scene's
  /// do before its `ui`.
  pub fn frame_with_world<R>(&mut self, ui: impl FnOnce(&mut UiContext<'_>, &mut World) -> R) -> R {
    update_messages(&mut self.world);
    pump(&mut self.world);
    nodes::reload_trees(&mut self.world, &mut self.sources);
    self.time += FRAME;
    self.pointer.time = self.time;
    self.commands.clear();
    self.memory.begin_frame();
    self.layout.begin_frame();
    let scene = Some(self.scene);
    let metrics = self.theme.metrics.clone();
    self.pointer.double_click = f64::from(metrics.double_click);
    let pointer = resolve_pointer(
      &mut self.memory,
      &self.pointer,
      scene,
      &[],
      metrics.drag_threshold,
    );
    apply_scroll_requests(&mut self.memory);
    route_wheel(
      &mut self.memory,
      self.pointer.position,
      self.wheel,
      self.trackpad,
      false,
      scene,
      metrics.scroll_line,
    );
    let mut nav = self.nav;
    for (held, holding) in nav.held.iter_mut().zip(self.holding) {
      *held |= holding;
    }
    nav.shift |= self.shift;
    nav.dt = FRAME as f32;
    nav.repeat_delay = metrics.repeat_delay;
    nav.repeat_rate = metrics.repeat_rate;
    let moved = self.memory.interact.pointer != self.memory.interact.prev_pointer;
    let outcome = resolve_focus(&mut self.memory, &nav, scene, moved);
    let scripted = nav.held.contains(&true)
      || nav.confirm
      || nav.back
      || nav.next
      || nav.tab_next
      || nav.tab_prev;
    if scripted {
      self.outcome = outcome;
    }
    // A node list's thumb drag is followed before its pool is chosen; its
    // `show` follows it again
    drag_ahead(&mut self.memory, metrics.sizes.scrollbar);
    // List pools follow this frame's scrolling before any tree is drawn
    if !self.skips_list_update() {
      let frame = self.memory.frame();
      let screen = Vec2::new(self.size.0, self.size.1);
      nodes::update_lists(&mut self.world, &mut self.memory, frame, screen);
    }
    let space = self.space();
    // The keys, text and pointer as the UI reads them; a press over the UI
    // is the UI's, as in the engine
    let mut input = UiInput::from_view(self.view());
    for (button, consume) in [MouseButton::Left, MouseButton::Right]
      .into_iter()
      .zip(pointer.consume_press)
    {
      if consume {
        input.consume_mouse(button);
      }
    }
    // The UI sizes images as the store holds them now
    self.images.refresh(&mut self.world);
    let result = {
      let mut context = UiContext::new(
        &mut self.commands,
        &mut self.text,
        &mut self.memory,
        &mut self.layout,
        space,
        input,
        Arc::clone(&self.theme),
        self.theme_generation,
        &self.images,
      );
      context.set_dt(FRAME as f32);
      context.set_prompts(Arc::clone(&self.prompts));
      context.begin_scene(self.scene, true);
      nodes::set_cache_enabled(&mut self.world, self.ui_cache);
      nodes::set_fragments_enabled(&mut self.world, self.ui_fragments);
      nodes::set_spot_check(&mut self.world, self.ui_spot_check);
      nodes::begin_pass(&mut self.world);
      let events = nodes::draw_nodes(&mut self.world, &mut context, self.scene);
      self.last_events.clone_from(&events);
      // The commands the observers queue apply as their events are
      // delivered, as in the engine's UI pass
      nodes::deliver(&mut self.world, events);
      self.world.flush();
      let result = ui(&mut context, &mut self.world);
      let late = nodes::deliver_pending(&mut self.world);
      self.world.flush();
      self.last_events.extend(late);
      context.end_scene();
      self.rebinds = context.take_rebinds();
      self.consumed = context.input().consumed();
      result
    };
    self.commands.end_pass();
    // A frame that drew nothing is a read of the UI's state (`scroll_offset`):
    // the UI stays as the last drawn frame left it
    if self.memory.drew_nothing() {
      self.memory.rewind_frame();
    } else {
      self.memory.end_frame();
      self.layout.end_frame();
      nodes::end_frame(&mut self.world, &self.memory);
    }
    self.text.end_frame();
    // A press and a release last one frame, and so do navigation presses
    self.pointer.pressed = [false; 2];
    self.pointer.released = [false; 2];
    self.wheel = Vec2::ZERO;
    self.trackpad = Vec2::ZERO;
    self.keys.clear();
    self.pads.clear();
    self.typed.clear();
    self.preedit.clear();
    self.nav = NavInput {
      right_stick: self.nav.right_stick,
      device: self.nav.device,
      ..NavInput::default()
    };
    result
  }

  /// The UI's size and scale: UI units are render pixels unless a test
  /// set another scale
  fn space(&self) -> UiSpace {
    let s = self.px_scale;
    UiSpace {
      size: Vec2::new(self.size.0, self.size.1),
      px_scale: s,
      image: (
        (self.size.0 * s).ceil() as u32,
        (self.size.1 * s).ceil() as u32,
      ),
      mouse_scale: 1.0,
    }
  }

  /// Whether this frame skips the list update (a test's rerun pass)
  #[cfg(test)]
  fn skips_list_update(&mut self) -> bool {
    std::mem::take(&mut self.skip_list_update)
  }

  #[cfg(not(test))]
  fn skips_list_update(&mut self) -> bool {
    false
  }

  /// The next frame's scripted keys, text and pointer as the input sees them
  fn view(&self) -> InputView {
    let mut view = InputView {
      mouse: (self.pointer.position.x, self.pointer.position.y),
      text: self.typed.clone(),
      ime_preedit: self.preedit.clone(),
      ime_composing: !self.preedit.is_empty(),
      ..InputView::default()
    };
    for (k, button) in [MouseButton::Left, MouseButton::Right]
      .into_iter()
      .enumerate()
    {
      if self.pointer.down[k] {
        view.mouse_down.insert(button);
      }
      if self.pointer.pressed[k] {
        view.mouse_pressed.insert(button);
      }
      if self.pointer.released[k] {
        view.mouse_released.insert(button);
      }
    }
    for &key in &self.keys {
      view.keys_down.insert(key);
      view.keys_pressed.insert(key);
      view.keys_repeated.insert(key);
    }
    if self.shift {
      view.keys_down.insert(KeyCode::ShiftLeft);
    }
    view.gamepad_pressed.extend(self.pads.iter().copied());
    view
  }
}

/// What the node walk did in a frame ([`UiHarness::ui_cache_stats`])
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UiCacheStats {
  /// The nodes built (their builders ran)
  pub built: usize,
  /// The tree nodes replayed from their records instead of built: a widget
  /// is one, an open dropdown its trigger, list and options
  pub replayed: usize,
  /// The nodes built, in walk order
  pub rebuilt: Vec<Entity>,
  /// The node the debug spot check built in place of its replay and
  /// compared with its record (not counted in `built`)
  pub spot_checked: Option<Entity>,
  /// The node records the cache keeps
  pub records: usize,
  /// Clean subtrees copied from the fragments they kept, in place of a
  /// replay
  pub reused: usize,
  /// Kept fragments resolved again from what they kept (moved, resized or
  /// placed under another clip), in place of a replay
  pub resolved_again: usize,
  /// Clean subtrees replayed and kept as fragments
  pub captured: usize,
  /// The kept fragment the debug spot check resolved in place of its copy
  /// and compared with what it kept, by its root's id (not counted in
  /// `reused` or `captured`)
  pub spot_fragment: Option<UiId>,
  /// Kept fragments the spot check found differing from their resolve:
  /// never so while a fragment checks every input its output follows from
  pub spot_fragment_differed: usize,
  /// Kept fragments the debug spot check captured afresh in place of their
  /// copy (the fragment it checks, or the subtree of the node it builds)
  /// and found the same: copied in all but name (not counted in `reused`)
  pub spot_kept: usize,
}

/// What a UI snapshot is made of: one frame of a UI, from the harness or
/// the engine
pub(crate) struct UiSnapshot<'a> {
  /// The frame's UI commands
  pub(crate) commands: &'a UiCommands,
  /// The memory after the frame
  pub(crate) memory: &'a UiMemory,
  /// The node events the frame sent
  pub(crate) events: &'a [UiEvent],
  /// The UI actions navigation used
  pub(crate) outcome: &'a [&'static str],
  /// The presses rebinding rows captured
  pub(crate) rebinds: &'a [PendingRebind],
  /// What the UI consumed of the input
  pub(crate) consumed: &'a UiConsumed,
  /// The world the node trees live in
  pub(crate) world: &'a World,
}

/// A frame of a UI in `Debug` form: the draw commands that can show a
/// pixel (with their slots: a kept fragment's draws in a scroll area are
/// culled by the area's interest, wider than its view, so fragments on and
/// off compare equal), every record, focus, the events, the interaction,
/// the widget states kept (with their values) and each scope's remembered
/// focus, the open modals, the actions navigation used, the captured
/// rebinds, the input the UI took and every UI node's components. A
/// sprite's reference count is left out: it counts every holder, and what
/// holds one is no one's business but the engine's.
pub(crate) fn ui_snapshot(parts: &UiSnapshot<'_>) -> String {
  use std::fmt::Write;
  let memory = parts.memory;
  let mut out = String::new();
  let visible: Vec<_> = parts.commands.visible().collect();
  let _ = writeln!(out, "commands {visible:?}");
  let _ = writeln!(out, "slots {:?}", parts.commands.slots());
  let mut records: Vec<_> = memory.drawn_records().collect();
  records.sort_unstable_by_key(|&(id, _)| id);
  for (id, record) in records {
    let _ = writeln!(out, "record {id:?} {record:?}");
  }
  let focused = memory.interact.focused;
  let _ = writeln!(
    out,
    "focused {:?}",
    (focused != UiId::NONE).then_some(focused)
  );
  let _ = writeln!(out, "events {:?}", parts.events);
  let _ = writeln!(out, "interaction {:?}", memory.interact);
  for (id, scene, value) in memory.kept_states() {
    let _ = writeln!(out, "state {id:?} scene {scene} {value}");
  }
  let _ = writeln!(out, "scope focus {:?}", memory.kept_focus());
  let _ = writeln!(out, "modals {:?}", memory.modal_stack);
  let _ = writeln!(out, "outcome {:?}", parts.outcome);
  let _ = writeln!(out, "rebinds {:?}", parts.rebinds);
  let _ = writeln!(out, "consumed {}", consumed_debug(parts.consumed));
  out.push_str(&nodes::node_snapshot(parts.world));
  without_ref_counts(&out)
}

/// A frame's fragment runs in `Debug` form: a `runs` line (how many, and
/// whether they hold their draws: in the order of their ranges, which do
/// not overlap), then each run's tag. What a snapshot leaves out: with
/// fragments off there are none, so two runs are compared without them.
pub(crate) fn runs_snapshot(commands: &UiCommands) -> String {
  use std::fmt::Write;
  let runs = commands.runs();
  let held = if commands.runs_hold() {
    "held"
  } else {
    "not held"
  };
  let mut out = String::new();
  let _ = writeln!(out, "runs {} {held}", runs.len());
  for run in runs {
    let _ = writeln!(out, "run {run:?}");
  }
  out
}

impl UiCacheStats {
  /// What the node walk of `world`'s trees did in the last pass, with
  /// `memory`'s fragments (nothing, in a world without node trees)
  pub(crate) fn of(world: &World, memory: &UiMemory) -> UiCacheStats {
    let fragments = memory.fragment_stats;
    nodes::cache_stats(world)
      .map(|stats| UiCacheStats {
        built: stats.built,
        replayed: stats.replayed,
        rebuilt: stats.rebuilt.clone(),
        spot_checked: stats.spot_checked,
        records: nodes::cache_records(world),
        reused: fragments.reused,
        resolved_again: fragments.resolved_again,
        captured: fragments.captured,
        spot_fragment: fragments.spot,
        spot_fragment_differed: fragments.spot_differed,
        spot_kept: fragments.spot_kept,
      })
      .unwrap_or_default()
  }
}

/// `consumed` in `Debug` form, each list sorted (the UI keeps them in
/// hash sets)
fn consumed_debug(consumed: &UiConsumed) -> String {
  fn sorted<T: std::fmt::Debug>(items: &[T]) -> Vec<String> {
    let mut items: Vec<String> = items.iter().map(|item| format!("{item:?}")).collect();
    items.sort_unstable();
    items
  }
  format!(
    "keys {:?} mouse {:?} pad {:?} text {} scroll {}",
    sorted(&consumed.keys),
    sorted(&consumed.mouse),
    sorted(&consumed.gamepad),
    consumed.text,
    consumed.scroll
  )
}

/// `debug` with each sprite's `ref_count: n` made `ref_count: _`
fn without_ref_counts(debug: &str) -> String {
  const FIELD: &str = "ref_count: ";
  let mut out = String::with_capacity(debug.len());
  let mut rest = debug;
  while let Some(at) = rest.find(FIELD) {
    let (before, after) = rest.split_at(at + FIELD.len());
    out.push_str(before);
    out.push('_');
    rest = after.trim_start_matches(|c: char| c.is_ascii_digit());
  }
  out.push_str(rest);
  out
}

/// A direction's place in `NavInput`'s arrays
pub(crate) fn direction_index(direction: Direction) -> usize {
  match direction {
    Direction::Up => 0,
    Direction::Down => 1,
    Direction::Left => 2,
    Direction::Right => 3,
  }
}

/// Reload the asset at `path` in `world` through its registry, pumping until
/// the reload lands (`Modified`) or fails (`ReloadFailed`), as a frame's pump
/// applies a saved file. A path that was not loaded loads, and lands when it
/// is in. Gives up after five seconds
pub(crate) fn reload_and_wait<T: Asset>(
  world: &mut World,
  path: &str,
) -> Result<(), Arc<AssetError>> {
  let asset_path = crate::core::asset::AssetPath::parse(path).map_err(Arc::new)?;
  let gave_up = |why: &str| Arc::new(AssetError::decode(&asset_path, why.to_string()));
  let server = AssetsView::new(world).server().clone();
  let asset = server.load::<T>(path);
  let Some(mut events) = world
    .get_resource::<Messages<AssetEvent<T>>>()
    .map(Messages::get_cursor_current)
  else {
    return Err(gave_up("its type has no events in this world"));
  };
  server.reload(path);
  let start = std::time::Instant::now();
  loop {
    pump(world);
    let Some(messages) = world.get_resource::<Messages<AssetEvent<T>>>() else {
      return Err(gave_up("its type has no events in this world"));
    };
    let landed = events.read(messages).find_map(|event| match event {
      AssetEvent::Added { id } | AssetEvent::Modified { id } if *id == asset.id() => Some(Ok(())),
      AssetEvent::Failed { id, error } | AssetEvent::ReloadFailed { id, error }
        if *id == asset.id() =>
      {
        Some(Err(Arc::clone(error)))
      }
      _ => None,
    });
    if let Some(landed) = landed {
      return landed;
    }
    if start.elapsed() > std::time::Duration::from_secs(5) {
      return Err(gave_up("the reload did not land in 5 s"));
    }
    std::thread::sleep(std::time::Duration::from_millis(1));
  }
}

#[cfg(all(test, feature = "default-fonts"))]
mod tests {
  use super::*;

  #[test]
  fn reloading_a_type_with_no_events_is_an_error() {
    struct Unregistered;
    impl Asset for Unregistered {}
    let mut h = UiHarness::new(320.0, 240.0);
    let reloaded = reload_and_wait::<Unregistered>(h.world_mut(), "a.txt");
    assert!(reloaded.is_err());
  }

  #[test]
  fn a_frame_runs_the_asset_pump() {
    use crate::core::asset::{Asset, AssetError, AssetLoader, LoadContext};

    struct Note(String);
    impl Asset for Note {}
    struct NoteLoader;
    impl AssetLoader for NoteLoader {
      type Asset = Note;
      type Settings = ();
      fn extensions(&self) -> &[&'static str] {
        &["note"]
      }
      fn load(&self, bytes: Vec<u8>, _: &(), cx: &mut LoadContext<'_>) -> Result<Note, AssetError> {
        String::from_utf8(bytes)
          .map(Note)
          .map_err(|e| AssetError::decode(cx.path(), e))
      }
    }

    let files = MemorySource::new();
    files.insert("hello.note", "hi");
    let mut h = UiHarness::new(320.0, 240.0);
    let server = AssetServer::new(files);
    server.register_asset::<Note>(&mut h.world);
    server.register_loader(NoteLoader);
    insert_registry(&mut h.world, server);
    let note = h.assets().load::<Note>("hello.note");
    // A queued load lands only in a pump, and nothing but `frame` pumps here
    let start = std::time::Instant::now();
    while !h.assets().state(&note).is_loaded() {
      assert!(
        start.elapsed() < std::time::Duration::from_secs(5),
        "timed out: no frame put the note in its store"
      );
      h.frame(|_| {});
      std::thread::sleep(std::time::Duration::from_millis(1));
    }
    assert_eq!(
      h.assets().get(&note).map(|note| note.0.as_str()),
      Some("hi")
    );
  }

  #[test]
  fn with_asset_source_loads_through_the_source_given() {
    let files = MemorySource::new();
    files.insert("hello.ui.ron", r#"(root: Text(text: "from memory"))"#);
    let mut h = UiHarness::new(320.0, 240.0).with_asset_source(files);
    let loaded = h.assets().load_now::<UiFile>("hello.ui.ron");
    assert!(loaded.is_ok(), "the memory source's file: {loaded:?}");
  }

  #[test]
  fn with_asset_source_reads_a_folder_through_a_disk_source() {
    let dir = tempfile::tempdir().expect("temp dir");
    std::fs::write(
      dir.path().join("hello.ui.ron"),
      r#"(root: Text(text: "from disk", name: "hello"))"#,
    )
    .expect("write");
    let source = crate::core::asset::DiskSource::new(dir.path());
    let mut h = UiHarness::new(320.0, 240.0).with_asset_source(source);
    let root = h.spawn_ui_file("hello.ui.ron");
    assert!(root.is_ok(), "the folder's file: {root:?}");
  }

  #[test]
  fn a_snapshot_holds_the_values_of_the_widget_states() {
    fn area(ui: &mut UiContext<'_>) {
      ui.scroll().width(200.0).height(60.0).show(|ui| {
        for i in 0..20 {
          ui.text(format!("Line {i}")).draw();
        }
      });
    }
    let mut h = UiHarness::new(320.0, 240.0);
    h.frame(area);
    h.frame(area);
    let still = h.frame_snapshot();
    assert!(
      still.contains("ScrollState { offset: Vec2(0.0, 0.0)"),
      "{still}"
    );
    h.move_to(20.0, 20.0);
    h.wheel(0.0, -2.0);
    h.frame(area);
    let scrolled = h.frame_snapshot();
    let line = |s: &str| {
      s.lines()
        .find(|l| l.starts_with("state "))
        .map(str::to_string)
    };
    assert_ne!(
      line(&still),
      line(&scrolled),
      "the offset is in the snapshot"
    );
  }

  #[test]
  fn a_trackpad_follows_the_fingers_and_a_wheel_eases() {
    fn area(ui: &mut UiContext<'_>) -> UiId {
      ui.scroll()
        .id("s")
        .width(200.0)
        .height(60.0)
        .show(|ui| {
          for i in 0..20 {
            ui.text(format!("Line {i}")).draw();
          }
        })
        .id
    }
    let mut h = UiHarness::new(320.0, 240.0);
    let id = h.frame(area);
    h.frame(area);
    h.move_to(20.0, 20.0);
    h.trackpad(0.0, -17.5);
    h.frame(area);
    assert_eq!(h.scroll_offset(id).y, 17.5, "the same frame, no easing");
    // The way back, clamped at the top
    h.trackpad(0.0, 100.0);
    h.frame(area);
    assert_eq!(h.scroll_offset(id).y, 0.0);
    h.wheel(0.0, -1.0);
    h.frame(area);
    let eased = h.scroll_offset(id).y;
    assert!(eased > 0.0 && eased < 40.0, "a wheel line eases: {eased}");
  }
}
