//! Why a frame could not be captured

use std::path::PathBuf;

/// Errors that can occur while capturing a frame
#[derive(thiserror::Error, Debug)]
pub enum CaptureError {
  /// The texture's format can't be converted to RGBA8
  #[error("Texture format {0:?} is not supported for capture")]
  UnsupportedFormat(wgpu::TextureFormat),

  /// Copying or mapping the texture on the GPU failed
  #[error("GPU readback failed")]
  Readback(#[source] Box<dyn std::error::Error + Send + Sync>),

  /// The output directory could not be created
  #[error("Failed to create capture directory {}", path.display())]
  CreateDir {
    /// The directory that could not be created
    path: PathBuf,
    /// Why it could not be created
    source: std::io::Error,
  },

  /// Encoding or writing the PNG failed
  #[error("Failed to write {}", path.display())]
  Write {
    /// The file that could not be written
    path: PathBuf,
    /// Why the image could not be encoded or written
    source: image::ImageError,
  },
}

impl CaptureError {
  /// A readback failure for a reason with no error value of its own
  pub(crate) fn readback(reason: &str) -> Self {
    Self::Readback(reason.into())
  }
}

/// Result type for capture operations
pub type CaptureResult<T> = Result<T, CaptureError>;

#[cfg(test)]
mod tests {
  use super::*;
  use crate::core::error::ErrorReport;

  #[test]
  fn capture_error_display() {
    let err = CaptureError::UnsupportedFormat(wgpu::TextureFormat::R8Unorm);
    assert_eq!(
      format!("{}", err),
      "Texture format R8Unorm is not supported for capture"
    );
  }

  #[test]
  fn a_capture_error_prints_its_cause_once() {
    let error = CaptureError::CreateDir {
      path: "/x".into(),
      source: std::io::Error::other("denied"),
    };
    assert_eq!(error.to_string(), "Failed to create capture directory /x");
    assert_eq!(
      error.report(),
      "Failed to create capture directory /x: denied"
    );
  }
}
