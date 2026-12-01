//! The retained UI nodes as a scene reaches them: `ctx.nodes()`

use super::{UiEvent, UiInteraction, UiNode, UiNodes, bindings};
use crate::core::asset::AssetsView;
use crate::core::ecs::{Entity, World};
use crate::core::messages::SceneMessages;
use crate::core::ui::{BindValue, UiArgs, UiFile, UiFileError, UiId};

/// A scene's retained UI nodes: spawn trees (in code or from UI files),
/// find their nodes, set their bindings, drive their lists and read their
/// events. A scene gets one from `ctx.nodes()`; it borrows the context, so
/// take it for each use:
///
/// ```
/// use ryo2d::prelude::*;
///
/// fn open_menu(ctx: &mut SceneContext<'_>) {
///   let menu = ctx.nodes().spawn(
///     UiNode::column().child(UiNode::button("Play").name("play")).child(UiNode::button("Quit")),
///   );
///   let play = ctx.nodes().find_in(menu, "play");
///   # let _ = play;
/// }
/// ```
pub struct NodesView<'a> {
  world: &'a mut World,
  messages: &'a mut SceneMessages,
  scene: u64,
}

impl<'a> NodesView<'a> {
  /// The nodes of the scene `scene` in `world`, reading its events through
  /// `messages`
  pub(crate) fn new(world: &'a mut World, messages: &'a mut SceneMessages, scene: u64) -> Self {
    Self {
      world,
      messages,
      scene,
    }
  }

  /// Spawn a UI node tree as a root owned by this scene; it is despawned when
  /// the scene leaves the stack.
  pub fn spawn(&mut self, tree: UiNode) -> Entity {
    super::spawn_ui(self.world, self.scene, tree)
  }

  /// Load a UI file (`.ui.ron`, an asset path) at once through the asset
  /// registry, build its root and spawn it as a root owned by this scene, as
  /// `spawn` does. The tree holds the file.
  ///
  /// When the file changes (saved while hot reload is on, or reloaded with
  /// `ctx.assets().server().reload(path)`), or a file it imports does, the
  /// tree is brought in line with it in place before the next UI pass and a
  /// `UiReloaded` message names its root (and the root it replaced, if the
  /// file gave the root a new kind). Every mistake in the file comes back
  /// together, each with its line and column.
  ///
  /// ```
  /// use ryo2d::prelude::*;
  ///
  /// fn open_pause(ctx: &mut SceneContext<'_>) {
  ///   match ctx.nodes().spawn_file("ui/pause.ui.ron") {
  ///     Ok(menu) => {
  ///       let resume = ctx.nodes().find_in(menu, "resume");
  ///       # let _ = resume;
  ///     }
  ///     Err(error) => eprintln!("{error}"),
  ///   }
  /// }
  /// ```
  pub fn spawn_file(&mut self, path: &str) -> Result<Entity, UiFileError> {
    let mut assets = AssetsView::new(self.world);
    let file = assets.load_now::<UiFile>(path)?;
    let tree = file.root(&mut assets)?;
    Ok(self.spawn(tree))
  }

  /// Load a UI file at once through the asset registry and build an instance
  /// of its template `name` (or one it imports) with `args`, to spawn or add
  /// to a tree. Spawned anywhere, the instance follows the template when the
  /// file is reloaded.
  ///
  /// ```
  /// use ryo2d::prelude::*;
  ///
  /// fn add_item(ctx: &mut SceneContext<'_>, list: Entity, name: &str, count: u32) {
  ///   let args = UiArgs::new().with("name", name).with("count", count);
  ///   if let Ok(item) = ctx.nodes().template("ui/inventory.ui.ron", "Item", &args) {
  ///     ctx.nodes().spawn_in(list, item);
  ///   }
  /// }
  /// ```
  pub fn template(&mut self, path: &str, name: &str, args: &UiArgs) -> Result<UiNode, UiFileError> {
    let mut assets = AssetsView::new(self.world);
    let file = assets.load_now::<UiFile>(path)?;
    file.template(name, args, &mut assets)
  }

  /// Spawn a UI node tree under `parent`, after its last child; `None`
  /// (and a warning) if `parent` is not a container node.
  pub fn spawn_in(&mut self, parent: Entity, tree: UiNode) -> Option<Entity> {
    super::spawn_ui_in(self.world, parent, tree)
  }

  /// Bring a spawned UI tree in line with `tree`, in place: children are
  /// matched by key (`UiNode::key`, else the name, else the kind and
  /// position), new ones spawned and missing ones despawned. Matched nodes
  /// keep their entities, components, focus and widget state, and a value the
  /// game or the player wrote stays unless `tree` changes it. Subtrees added
  /// with `spawn_in` stay where they were. Returns `node`, or the node that
  /// replaced it if `tree` is a different kind. A node not spawned from a tree
  /// warns once and is returned as it is.
  ///
  /// ```
  /// use ryo2d::prelude::*;
  ///
  /// fn choices(lines: &[&str]) -> UiNode {
  ///   UiNode::column().focus_scope().children(lines.iter().map(|l| UiNode::button(*l).name(*l)))
  /// }
  ///
  /// // `choices` was spawned from `choices(&["Ask more", "Bye"])`: "Bye" keeps
  /// // its entity (and the focus), "Ask more" is despawned, "Trade" spawned
  /// fn next_line(ctx: &mut SceneContext<'_>, choices_node: Entity) {
  ///   ctx.nodes().update(choices_node, choices(&["Trade", "Bye"]));
  /// }
  /// ```
  pub fn update(&mut self, node: Entity, tree: UiNode) -> Entity {
    super::update_ui(self.world, node, tree)
  }

  /// A UI node's id once it has been drawn, to read its scroll offset
  /// (`ui.scroll_offset(id)` in `Scene::ui`) and the like; `None` before
  /// that.
  pub fn id(&self, node: Entity) -> Option<UiId> {
    self
      .world
      .get::<UiInteraction>(node)
      .and_then(UiInteraction::id)
  }

  /// Give a UI node the keyboard and gamepad focus once it is drawn (next
  /// frame, if it can take focus). A request for a node not drawn yet waits
  /// for it.
  pub fn focus(&mut self, node: Entity) {
    self
      .world
      .get_resource_or_insert_with(UiNodes::default)
      .pending_focus = Some(node);
  }

  /// The first node named `name` in this scene's UI trees (not in a list's
  /// rows: find those from the row, with `find_in`).
  pub fn find(&self, name: &str) -> Option<Entity> {
    super::find_ui(self.world, self.scene, name)
  }

  /// The first node named `name` in the tree under `root` (included). A
  /// list's rows are searched only from the row itself (`root` a row that a
  /// `UiListBind` named).
  pub fn find_in(&self, root: Entity, name: &str) -> Option<Entity> {
    super::find_ui_in(self.world, root, name)
  }

  /// Set a named binding on the UI tree `node` belongs to: every widget bound
  /// to `name` and every label or tooltip showing it update. A value equal to
  /// the one held does nothing, so setting one every frame is cheap. Values
  /// are kept per root, so two trees from one file never share them, and
  /// per row of a list: `set(row, ..)` fills that row only.
  pub fn set(&mut self, node: Entity, name: &str, value: impl Into<BindValue>) {
    bindings::set(self.world, node, name, value.into());
  }

  /// A named binding's value on the UI tree `node` belongs to, as `T`
  /// (`f32`, `f64`, `i32`, `u32`, `usize`, `bool` or `String`)
  pub fn get<T: TryFrom<BindValue>>(&self, node: Entity, name: &str) -> Option<T> {
    bindings::get(self.world, node, name).and_then(|value| T::try_from(value).ok())
  }

  /// Change the item count of the list node `list` (`UiNode::list`). Rows
  /// past the new end are released next frame and the view is clamped to
  /// the new length. A focus on an item past the end moves to the new last
  /// item (it goes when the list is empty). The count is state, as a
  /// widget's value is: a reload or `update` writes it only when the
  /// tree's count changed. On a node that is not a list it warns once and
  /// does nothing, as every `list_*` call does.
  pub fn list_count(&mut self, list: Entity, count: usize) {
    super::list_count(self.world, list, count);
  }

  /// Send a `UiListBind` again next frame for every pooled row of the list
  /// node `list`, after the game's data changed. The rows keep drawing what
  /// they showed until the game binds them.
  pub fn list_refresh(&mut self, list: Entity) {
    super::list_refresh(self.world, list, None);
  }

  /// Send a `UiListBind` again next frame for the row holding item `index`
  /// of the list node `list`, if it is pooled (none is needed for a row not
  /// pooled: it is bound when it next shows)
  pub fn list_refresh_row(&mut self, list: Entity, index: usize) {
    super::list_refresh(self.world, list, Some(index));
  }

  /// Scroll the list node `list` by the least that shows item `index`'s
  /// row. A jump further than the view lands one view short next frame and
  /// eases the rest, so it never sweeps through the rows between. An index
  /// past the end is the last item.
  pub fn list_scroll_to(&mut self, list: Entity, index: usize) {
    super::list_jump(self.world, list, index, false);
  }

  /// Scroll the list node `list` to item `index`, as
  /// [`list_scroll_to`](Self::list_scroll_to), and give the keyboard
  /// and gamepad focus to the first focusable node of its row (depth first:
  /// a widget that takes the focus, neither hidden nor disabled). The row is
  /// pooled wherever the list is heading, and the focus lands up to two
  /// frames after the row is bound. An index past the end is the last item;
  /// an empty list, or a row with nothing focusable, drops it.
  ///
  /// ```
  /// use ryo2d::prelude::*;
  ///
  /// // "Jump to rank": the leaderboard's row for `rank` takes the focus
  /// fn jump_to_rank(ctx: &mut SceneContext<'_>, rank: usize) {
  ///   if let Some(board) = ctx.nodes().find("board") {
  ///     ctx.nodes().list_focus(board, rank.saturating_sub(1));
  ///   }
  /// }
  /// # let _ = jump_to_rank;
  /// ```
  pub fn list_focus(&mut self, list: Entity, index: usize) {
    super::list_jump(self.world, list, index, true);
  }

  /// The index of the item whose list row `node` belongs to (the nearest
  /// row up from it, itself included), so a `UiEvent` from a widget in a
  /// row maps to its item; `None` for a node in no list row
  ///
  /// ```
  /// use ryo2d::prelude::*;
  ///
  /// // The rank of the leaderboard row whose button was clicked
  /// fn picked(ctx: &mut SceneContext<'_>) -> Option<usize> {
  ///   let mut nodes = ctx.nodes();
  ///   let clicks: Vec<UiEvent> = nodes.events();
  ///   clicks
  ///     .iter()
  ///     .filter(|event| event.kind == UiEventKind::Clicked)
  ///     .find_map(|event| nodes.list_index(event.node))
  ///     .map(|index| index + 1)
  /// }
  /// # let _ = picked;
  /// ```
  pub fn list_index(&self, node: Entity) -> Option<usize> {
    super::list_index(self.world, node)
  }

  /// This scene's UI events since it last asked: those of its own nodes,
  /// read through a position of their own, so `ctx.messages::<UiEvent>()`
  /// (every scene's events) neither takes them nor loses any to this.
  pub fn events(&mut self) -> Vec<UiEvent> {
    let scene = self.scene;
    let mut events = self.messages.read_apart::<UiEvent>(self.world);
    events.retain(|event| event.scene == scene);
    events
  }
}
