//! Which scene a skeleton belongs to, and the scenes stopped under another:
//! a skeleton animates while its scene updates, so a scene stopped under
//! another has its skeletons frozen with it, as its particles, physics and
//! voices are. A scene transition doesn't stop them.

use super::component::Skeleton;
use crate::core::ecs::{Allow, Disabled, Resource, World};
use crate::core::scene_scope::{SceneScope, register_scene_scope as register_scene_scope_in};

/// What the world keeps of its skeletons as a whole: the scene whose code
/// runs, which a skeleton added now belongs to, the scenes held, how many
/// skeletons and sockets have been added, which tells the frame's pass
/// when there may be one without a pose or a place, the number of the
/// last placing, and the number of the last fixed step
#[derive(Resource, Debug, Default)]
pub(crate) struct SkeletonStore {
  /// The scene whose code runs now; `None` is the engine's own code
  scope: Option<u64>,
  /// The scenes a scene above stops
  held: Vec<u64>,
  /// How many times a `Skeleton` or a `BoneSocket` has been put on an
  /// entity
  added: u64,
  /// How many times the frame's pass has looked through the skeletons
  looks: u64,
  /// How many times a skeleton has been posed anew for its sockets to be
  /// placed on
  placings: u64,
  /// How many fixed steps the skeletons' step has run
  steps: u64,
}

impl SkeletonStore {
  /// A skeleton was put on an entity: it belongs to the scene whose code
  /// runs, which is returned
  pub(crate) fn add(&mut self) -> Option<u64> {
    self.added += 1;
    self.scope
  }

  /// A socket was put on an entity
  pub(crate) fn add_socket(&mut self) {
    self.added += 1;
  }

  /// How many skeletons and sockets have been added
  pub(crate) fn additions(&self) -> u64 {
    self.added
  }

  /// The number of a skeleton's new placing: one no placing in this world
  /// has had, from 1
  pub(crate) fn next_placing(&mut self) -> u64 {
    self.placings += 1;
    self.placings
  }

  /// A fixed step of the skeletons begins: its number, from 1. A skeleton
  /// keeps the number of its last step, which tells a step that follows
  /// on from one that follows a step it missed, and a skeleton drawn
  /// between its last two steps from one that stands still
  pub(crate) fn next_step(&mut self) -> u64 {
    self.steps += 1;
    self.steps
  }

  /// The number of the last fixed step (0: none yet)
  pub(crate) fn step(&self) -> u64 {
    self.steps
  }

  /// The frame's pass looked through the skeletons for one without a pose
  pub(crate) fn looked(&mut self) {
    self.looks += 1;
  }

  /// How many times it has
  #[cfg(test)]
  pub(crate) fn looks(&self) -> u64 {
    self.looks
  }

  /// Whether a skeleton of `scope` is held: its scene's skeletons while the
  /// scene is, and a skeleton of no scene while any scene is
  pub(crate) fn holds(&self, scope: Option<u64>) -> bool {
    match scope {
      Some(scope) => self.held.contains(&scope),
      None => !self.held.is_empty(),
    }
  }
}

/// The scene stack's view of the skeletons: the skeletons a scene's code
/// adds are that scene's, held with it, and left to no scene as it exits
pub(crate) fn register_scene_scope(world: &mut World) {
  register_scene_scope_in(
    world,
    SceneScope {
      enter,
      leave,
      hold: |world, holds| hold_scenes(world, holds.stopped.iter().copied()),
      release: release_scene,
    },
  );
}

/// Scene `scope`'s code begins: the skeletons it adds belong to that scene.
/// The scope that was current; `None` in a world without a skeleton store
fn enter(world: &mut World, scope: u64) -> Option<u64> {
  world
    .get_resource_mut::<SkeletonStore>()
    .and_then(|mut store| store.scope.replace(scope))
}

/// The scene's code ended: `previous` is current again
fn leave(world: &mut World, previous: Option<u64>) {
  if let Some(mut store) = world.get_resource_mut::<SkeletonStore>() {
    store.scope = previous;
  }
}

/// Run `f` as scene `scope`'s code: the skeletons it adds belong to that
/// scene, and are held with it. A world without a skeleton store just runs
/// `f`
#[cfg(test)]
pub(crate) fn in_scene<R>(world: &mut World, scope: u64, f: impl FnOnce(&mut World) -> R) -> R {
  let previous = enter(world, scope);
  let result = f(world);
  leave(world, previous);
  result
}

/// The scenes `scopes` are stopped by a scene above: the skeletons they
/// added are frozen (they neither advance nor send anything, and their
/// sockets stay where they are), and so are skeletons of no scene while
/// any is held, until they update again. Called as the stack changes and
/// after each step; the store is touched only when the scenes held change
pub(crate) fn hold_scenes(world: &mut World, scopes: impl Iterator<Item = u64> + Clone) {
  let changed = world
    .get_resource::<SkeletonStore>()
    .is_some_and(|store| !store.held.iter().copied().eq(scopes.clone()));
  if changed && let Some(mut store) = world.get_resource_mut::<SkeletonStore>() {
    store.held.clear();
    store.held.extend(scopes);
  }
}

/// Scene `scope` exited: the skeletons it added that outlive it belong to
/// no scene now, held while any scene is
pub(crate) fn release_scene(world: &mut World, scope: u64) {
  if !world.contains_resource::<SkeletonStore>() {
    return;
  }
  let mut skeletons = world.query_filtered::<&mut Skeleton, Allow<Disabled>>();
  for mut skeleton in skeletons.iter_mut(world) {
    if skeleton.scope() == Some(scope) {
      skeleton.set_scope(None);
    }
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  use crate::core::asset::Assets;
  use crate::core::skeleton::SkeletonData;
  use crate::testing::asset_world;

  fn skeleton(world: &mut World) -> Skeleton {
    let data = SkeletonData::builder().build().expect("an empty skeleton");
    Skeleton::new(world.resource_mut::<Assets<SkeletonData>>().add(data))
  }

  #[test]
  fn a_skeleton_records_the_scene_it_was_added_in() {
    let mut world = asset_world();
    world.insert_resource(SkeletonStore::default());
    let made = skeleton(&mut world);
    let outside = world.spawn(made.clone()).id();
    let inside = in_scene(&mut world, 4, |world| world.spawn(made.clone()).id());
    // The scope is the scene's only while its code runs
    let after = world.spawn(made.clone()).id();
    let scope = |world: &World, entity| world.get::<Skeleton>(entity).expect("a skeleton").scope();
    assert_eq!(scope(&world, outside), None);
    assert_eq!(scope(&world, inside), Some(4));
    assert_eq!(scope(&world, after), None);
    // One put on an entity by another scene's code is that scene's
    in_scene(&mut world, 7, |world| {
      world.entity_mut(inside).insert(made.clone());
    });
    assert_eq!(scope(&world, inside), Some(7));
    // A scene that exits leaves its skeletons to no scene, disabled ones
    // too
    world.entity_mut(inside).insert(Disabled);
    release_scene(&mut world, 4);
    assert_eq!(scope(&world, inside), Some(7));
    release_scene(&mut world, 7);
    assert_eq!(scope(&world, inside), None);
  }

  #[test]
  fn held_scenes_hold_their_skeletons_and_those_of_no_scene() {
    let mut world = World::new();
    world.insert_resource(SkeletonStore::default());
    let holds = |world: &World, scope| world.resource::<SkeletonStore>().holds(scope);
    assert!(!holds(&world, None) && !holds(&world, Some(1)));
    hold_scenes(&mut world, [1].into_iter());
    assert!(holds(&world, Some(1)));
    assert!(!holds(&world, Some(2)));
    assert!(holds(&world, None), "no scene's: held while any is");
    hold_scenes(&mut world, std::iter::empty());
    assert!(!holds(&world, None) && !holds(&world, Some(1)));
  }
}
