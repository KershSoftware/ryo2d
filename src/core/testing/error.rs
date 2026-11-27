//! Why a headless engine could not start, step or give its frame

use crate::core::capture::CaptureError;
use crate::core::config::ProjectError;
use crate::core::graphics::GpuError;

/// Errors from running the engine headless (`ryo2d::testing`)
#[derive(thiserror::Error, Debug)]
#[non_exhaustive]
pub enum HeadlessError {
  /// No GPU adapter is available on this machine
  #[error("no GPU adapter available")]
  NoGpu,

  /// The game's resolution cannot be drawn offscreen
  #[error("invalid resolution {width}x{height} (each side must be 1..={max})")]
  Resolution { width: u32, height: u32, max: u32 },

  /// A frame was asked for before one was presented
  #[error("no frame presented yet")]
  NoFrame,

  /// Rendering a frame failed
  #[error(transparent)]
  Gpu(#[from] GpuError),

  /// Reading a frame back failed
  #[error(transparent)]
  Capture(#[from] CaptureError),

  /// The project's Ryo.toml could not be used
  #[error(transparent)]
  Project(#[from] ProjectError),
}
