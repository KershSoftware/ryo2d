//! What a module that owns things for each scene registers with the scene
//! stack: a [`SceneScope`] of functions the stack calls as a scene's code
//! begins and ends, as scenes are held and as one leaves, kept in the
//! [`SceneScopes`] resource in the order registered.
//!
//! A foundation module: it names only the ECS, so the modules below the
//! scene register their scopes without naming it.

use crate::core::ecs::{Resource, World};

/// How many subsystems can register a scene scope
pub(crate) const MAX_SCENE_SCOPES: usize = 8;

/// What a subsystem that owns things for each scene (the voices it plays,
/// the emitters and skeletons it adds, the console commands it registers)
/// gives the scene stack. Each function does nothing in a world without
/// the subsystem's resource.
#[derive(Clone, Copy)]
pub(crate) struct SceneScope {
  /// A callback of scene `scope` begins: make it current, and give back
  /// what was current
  pub enter: fn(&mut World, u64) -> Option<u64>,
  /// The callback ended: put `previous` back
  pub leave: fn(&mut World, Option<u64>),
  /// The scenes that are stopped under the top one, and those whose sound
  /// the top one holds
  pub hold: fn(&mut World, &SceneHolds),
  /// Scene `scope` left the stack
  pub release: fn(&mut World, u64),
}

/// The scope ids of the scenes held, bottom to top
pub(crate) struct SceneHolds<'a> {
  /// The scenes the stack does not update (below the lowest that updates)
  pub stopped: &'a [u64],
  /// The scenes not heard: `stopped` when the top scene
  /// [`holds_audio_below`](crate::core::scene::Scene::holds_audio_below), else none
  pub silenced: &'a [u64],
}

/// The registered scene scopes, in the order registered: a fixed number of
/// slots, `Copy`, so the manager takes it out of the world by value and
/// holds no borrow of it while it calls them. A world without it has none.
#[derive(Resource, Clone, Copy, Default)]
pub(crate) struct SceneScopes {
  slots: [Option<SceneScope>; MAX_SCENE_SCOPES],
  len: usize,
}

impl SceneScopes {
  /// Add `scope` after those registered: it is entered after them and left
  /// before them
  pub(crate) fn register(&mut self, scope: SceneScope) {
    let Some(slot) = self.slots.get_mut(self.len) else {
      log::error!("more than {MAX_SCENE_SCOPES} scene scopes registered; this one is ignored");
      return;
    };
    *slot = Some(scope);
    self.len += 1;
  }

  /// Each registered scope with its index, in the order registered
  pub(crate) fn scopes(&self) -> impl DoubleEndedIterator<Item = (usize, SceneScope)> + '_ {
    self
      .slots
      .iter()
      .enumerate()
      .filter_map(|(i, slot)| slot.map(|scope| (i, scope)))
  }
}

/// Register `scope` in `world`'s [`SceneScopes`], adding the resource if
/// it is missing
pub(crate) fn register_scene_scope(world: &mut World, scope: SceneScope) {
  world
    .get_resource_or_insert_with(SceneScopes::default)
    .register(scope);
}

#[cfg(test)]
mod tests {
  use super::*;

  /// A scope whose `enter` answers `N`, so each one registered is known
  fn numbered<const N: u64>() -> SceneScope {
    SceneScope {
      enter: |_, _| Some(N),
      leave: |_, _| {},
      hold: |_, _| {},
      release: |_, _| {},
    }
  }

  #[test]
  fn a_scope_past_the_most_is_not_registered_and_logs_an_error() {
    let log = crate::core::testing::capture_log();
    let mut scopes = SceneScopes::default();
    for scope in [
      numbered::<0>(),
      numbered::<1>(),
      numbered::<2>(),
      numbered::<3>(),
      numbered::<4>(),
      numbered::<5>(),
      numbered::<6>(),
      numbered::<7>(),
    ] {
      scopes.register(scope);
    }
    assert_eq!(log.count(log::Level::Error), 0, "eight fit");
    scopes.register(numbered::<8>());

    let mut world = World::new();
    let entered: Vec<_> = scopes
      .scopes()
      .map(|(_, scope)| (scope.enter)(&mut world, 1))
      .collect();
    assert_eq!(entered, (0..8).map(Some).collect::<Vec<_>>());
    assert_eq!(log.count(log::Level::Error), 1);
    assert_eq!(log.containing("more than 8 scene scopes registered"), 1);
  }
}
