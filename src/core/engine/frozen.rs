//! A value that is read and never changed: the engine's build config.
//!
//! Its field is private to this module, so no engine module can write
//! through it or build a replacement.

/// A value that is read and never changed
pub(crate) struct Frozen<T>(T);

impl<T> Frozen<T> {
  /// The engine's constructor, `Engine::new`, is its one caller
  pub(super) fn new(value: T) -> Self {
    Frozen(value)
  }
}

impl<T> std::ops::Deref for Frozen<T> {
  type Target = T;

  fn deref(&self) -> &T {
    &self.0
  }
}
