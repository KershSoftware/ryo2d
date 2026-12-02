//! The engine's top-level error: why the engine could not run, or the
//! failure that ended its run.

use thiserror::Error;

use crate::core::error::ErrorReport;

/// Why the engine could not run, or the failure that ended its run:
/// [`Engine::run`](crate::core::engine::Engine::run) returns it.
///
/// Each variant keeps the error that caused it as its `source`, and its
/// `Debug` is its [report](ErrorReport), so a `main` that returns
/// `EngineResult<()>` prints the whole reason when the run fails.
#[derive(Error)]
#[non_exhaustive]
pub enum EngineError {
  /// The window system's event loop could not start or failed
  #[error("the event loop could not run")]
  EventLoop(#[source] winit::error::EventLoopError),

  /// The window could not be created
  #[error("the window could not be created")]
  Window(#[source] winit::error::OsError),

  /// The GPU could not be set up or was lost
  #[error(transparent)]
  Gpu(#[from] crate::core::graphics::GpuError),

  /// The project's Ryo.toml could not be used
  #[error(transparent)]
  Project(#[from] crate::core::config::ProjectError),

  /// A resource the engine put in the world is gone: a game removed it.
  /// The frame checks at its start and after each stage a game's code runs
  /// in (a phase's systems, the scenes' `ui`, the draw), and ends the run at
  /// the first check that finds one missing
  #[error("the engine's resource `{0}` is missing: a game removed it")]
  MissingResource(&'static str),
}

impl std::fmt::Debug for EngineError {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    f.write_str(&self.report())
  }
}

/// Result type for engine operations
pub type EngineResult<T> = Result<T, EngineError>;
