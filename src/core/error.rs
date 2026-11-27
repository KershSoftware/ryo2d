//! Unified error types for the Ryo2D engine
//!
//! This module provides a hierarchy of error types:
//! - `EngineError` - Top-level engine errors
//! - `config::ProjectError` - A project's Ryo.toml that could not be used
//! - `ImageError` - Image decoding errors
//!
//! [`ErrorReport`] prints any of them with its causes.
//!
//! Assets that do not load, audio among them, give the registry's
//! `asset::AssetError`.
//!
//! All error types implement `std::error::Error` and use `thiserror` for
//! ergonomic error handling.

use std::path::PathBuf;
use thiserror::Error;

/// Top-level engine error type
///
/// This encompasses all errors that can occur within the engine.
/// Use this type for functions that may fail in multiple subsystems.
#[derive(Error, Debug)]
pub enum EngineError {
  /// Window creation or management failed
  #[error("Window error: {0}")]
  Window(String),

  /// Rendering error
  #[error("Render error: {0}")]
  Render(String),

  /// The project's Ryo.toml could not be used
  #[error(transparent)]
  Project(#[from] crate::core::config::ProjectError),

  /// The GPU could not be set up or was lost
  #[error(transparent)]
  Gpu(#[from] crate::core::graphics::GpuError),
}

/// Result type for engine operations
pub type EngineResult<T> = Result<T, EngineError>;

/// Errors that can occur when decoding images
#[derive(Error, Debug)]
pub enum ImageError {
  /// The bytes are not an image the `image` crate can decode (`Image::decode`)
  #[error(transparent)]
  Decode(#[from] image::ImageError),
}

/// Errors that can occur while capturing a frame
#[derive(Error, Debug)]
pub enum CaptureError {
  /// The texture's format can't be converted to RGBA8
  #[error("Texture format {0:?} is not supported for capture")]
  UnsupportedFormat(wgpu::TextureFormat),

  /// Copying or mapping the texture on the GPU failed
  #[error("GPU readback failed: {0}")]
  Readback(String),

  /// The output directory could not be created
  #[error("Failed to create capture directory {path}: {source}")]
  CreateDir {
    path: PathBuf,
    source: std::io::Error,
  },

  /// Encoding or writing the PNG failed
  #[error("Failed to write {path}: {source}")]
  Write {
    path: PathBuf,
    source: image::ImageError,
  },
}

/// Result type for capture operations
pub type CaptureResult<T> = Result<T, CaptureError>;

/// Errors from running the engine headless (`ryo2d::testing`)
#[derive(Error, Debug)]
pub enum HeadlessError {
  /// No GPU adapter is available on this machine
  #[error("no GPU adapter available")]
  NoGpu,

  /// Rendering a frame failed
  #[error("render failed: {0}")]
  Render(String),

  /// Reading a frame back failed
  #[error(transparent)]
  Capture(#[from] CaptureError),
}

/// Prints an error with its causes, for a log line or a message the player
/// reads. `Display` gives only the error's own message; the reason is
/// usually in its causes.
///
/// ```
/// use ryo2d::prelude::*;
///
/// let error = AssetError::decode(&AssetPath::parse("a.ron")?, "bad syntax");
/// assert_eq!(error.report(), "could not load \"a.ron\": bad syntax");
/// # Ok::<(), AssetError>(())
/// ```
pub trait ErrorReport {
  /// The error's message and each cause's, joined with ": "
  fn report(&self) -> String;
}

impl<E: std::error::Error + ?Sized> ErrorReport for E {
  fn report(&self) -> String {
    let mut text = self.to_string();
    let mut cause = self.source();
    while let Some(error) = cause {
      text.push_str(": ");
      text.push_str(&error.to_string());
      cause = error.source();
    }
    text
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn capture_error_display() {
    let err = CaptureError::UnsupportedFormat(wgpu::TextureFormat::R8Unorm);
    assert_eq!(
      format!("{}", err),
      "Texture format R8Unorm is not supported for capture"
    );
  }

  #[derive(Debug, thiserror::Error)]
  #[error("outer")]
  struct Outer(#[source] Inner);
  #[derive(Debug, thiserror::Error)]
  #[error("inner")]
  struct Inner(#[source] std::io::Error);

  fn nested(text: &'static str) -> Outer {
    Outer(Inner(std::io::Error::other(text)))
  }

  #[test]
  fn a_report_joins_an_error_and_its_causes() {
    assert_eq!(nested("innermost").report(), "outer: inner: innermost");
  }

  #[test]
  fn an_error_with_no_cause_reports_its_own_text() {
    assert_eq!(std::io::Error::other("alone").report(), "alone");
  }

  #[test]
  fn a_report_reads_through_a_box_and_an_arc() {
    let boxed: Box<dyn std::error::Error + Send + Sync> = Box::new(nested("x"));
    assert_eq!(boxed.report(), "outer: inner: x");
    assert_eq!(std::sync::Arc::new(nested("x")).report(), "outer: inner: x");
  }
}
