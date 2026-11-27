//! GPU setup and surface failures as values, not panics.

use std::sync::{Arc, Mutex};

/// Why the GPU could not be set up or kept running. Each wgpu failure is
/// kept as the error's source, so [`ErrorReport`](crate::core::error::ErrorReport)
/// prints wgpu's own reason after the engine's.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub enum GpuError {
  /// No adapter could draw to the window
  NoAdapter(Arc<wgpu::RequestAdapterError>),
  /// The adapter would not give a device
  RequestDevice(Arc<wgpu::RequestDeviceError>),
  /// The window gave no surface to draw on
  CreateSurface(Arc<wgpu::CreateSurfaceError>),
  /// The surface offers no texture format to draw in
  NoSurfaceFormat,
  /// The device was lost while the game ran; wgpu's message may be empty
  DeviceLost {
    reason: wgpu::DeviceLostReason,
    message: String,
  },
  /// An error no error scope caught. Its message names the kind and its
  /// source is wgpu's inner error: wgpu's own text repeats that error's
  /// whole chain, so it is skipped
  Fault(Arc<wgpu::Error>),
  /// The surface reported a validation error when asked for a frame
  Surface,
}

impl std::fmt::Display for GpuError {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    match self {
      Self::NoAdapter(_) => f.write_str("no compatible GPU adapter"),
      Self::RequestDevice(_) => f.write_str("the GPU device could not be created"),
      Self::CreateSurface(_) => f.write_str("the window surface could not be created"),
      Self::NoSurfaceFormat => f.write_str("the window surface supports no texture format"),
      Self::DeviceLost { reason, message } if message.is_empty() => {
        write!(f, "the GPU device was lost ({reason:?})")
      }
      Self::DeviceLost { reason, message } => {
        write!(f, "the GPU device was lost ({reason:?}): {message}")
      }
      Self::Fault(error) => f.write_str(match error.as_ref() {
        wgpu::Error::Validation { .. } => "the GPU reported a validation error",
        wgpu::Error::OutOfMemory { .. } => "the GPU ran out of memory",
        wgpu::Error::Internal { .. } => "the GPU reported an internal error",
      }),
      Self::Surface => f.write_str("the window surface reported a validation error"),
    }
  }
}

impl std::error::Error for GpuError {
  fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
    match self {
      Self::NoAdapter(error) => Some(error.as_ref()),
      Self::RequestDevice(error) => Some(error.as_ref()),
      Self::CreateSurface(error) => Some(error.as_ref()),
      // wgpu's source is the error its description was written from
      Self::Fault(error) => std::error::Error::source(error.as_ref()),
      Self::NoSurfaceFormat | Self::DeviceLost { .. } | Self::Surface => None,
    }
  }
}

/// What the surface reported when asked for the next frame's texture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SurfaceState {
  Success,
  Suboptimal,
  Timeout,
  Occluded,
  Outdated,
  Lost,
  Validation,
}

/// What the frame does about it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SurfaceAction {
  Draw { then_reconfigure: bool },
  Skip,
  Reconfigure,
  Recreate,
  Fatal,
}

pub(crate) fn surface_action(state: SurfaceState) -> SurfaceAction {
  match state {
    SurfaceState::Success => SurfaceAction::Draw {
      then_reconfigure: false,
    },
    SurfaceState::Suboptimal => SurfaceAction::Draw {
      then_reconfigure: true,
    },
    SurfaceState::Timeout | SurfaceState::Occluded => SurfaceAction::Skip,
    SurfaceState::Outdated => SurfaceAction::Reconfigure,
    SurfaceState::Lost => SurfaceAction::Recreate,
    SurfaceState::Validation => SurfaceAction::Fatal,
  }
}

/// A GPU error reported by a callback, picked up by the next frame.
#[derive(Clone, Default)]
pub(crate) struct GpuFault(Arc<Mutex<Option<GpuError>>>);

impl GpuFault {
  /// Keeps the first error until it is taken
  pub(crate) fn record(&self, error: GpuError) {
    if let Ok(mut slot) = self.0.lock() {
      slot.get_or_insert(error);
    }
  }

  pub(crate) fn take(&self) -> Option<GpuError> {
    self.0.lock().ok().and_then(|mut slot| slot.take())
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  use crate::core::error::ErrorReport;

  #[test]
  fn every_surface_state_has_an_action() {
    use SurfaceAction::*;
    assert_eq!(
      surface_action(SurfaceState::Success),
      Draw {
        then_reconfigure: false
      }
    );
    assert_eq!(
      surface_action(SurfaceState::Suboptimal),
      Draw {
        then_reconfigure: true
      }
    );
    assert_eq!(surface_action(SurfaceState::Timeout), Skip);
    assert_eq!(surface_action(SurfaceState::Occluded), Skip);
    assert_eq!(surface_action(SurfaceState::Outdated), Reconfigure);
    assert_eq!(surface_action(SurfaceState::Lost), Recreate);
    assert_eq!(surface_action(SurfaceState::Validation), Fatal);
  }

  #[test]
  fn a_fault_is_taken_once() {
    let fault = GpuFault::default();
    fault.record(GpuError::Surface);
    fault.clone().record(GpuError::DeviceLost {
      reason: wgpu::DeviceLostReason::Unknown,
      message: "gone".into(),
    });
    assert!(matches!(fault.take(), Some(GpuError::Surface)));
    assert!(fault.take().is_none());
  }

  #[test]
  fn a_lost_device_says_why() {
    let error = GpuError::DeviceLost {
      reason: wgpu::DeviceLostReason::Unknown,
      message: "gone".into(),
    };
    assert_eq!(error.to_string(), "the GPU device was lost (Unknown): gone");
  }

  #[test]
  fn a_lost_device_with_no_message_ends_with_its_reason() {
    let error = GpuError::DeviceLost {
      reason: wgpu::DeviceLostReason::Destroyed,
      message: String::new(),
    };
    assert_eq!(error.to_string(), "the GPU device was lost (Destroyed)");
  }

  #[derive(Debug, thiserror::Error)]
  #[error("the buffer is too small")]
  struct TooSmall;

  #[test]
  fn a_gpu_fault_reports_each_cause_once_on_one_line() {
    // wgpu's description repeats its source's whole chain over several lines
    let error = GpuError::Fault(Arc::new(wgpu::Error::Validation {
      source: Box::new(TooSmall),
      description: "Validation Error\n\nCaused by:\n  the buffer is too small\n".into(),
    }));
    let report = error.report();
    assert_eq!(
      report.matches("the buffer is too small").count(),
      1,
      "{report}"
    );
    assert!(!report.contains('\n'), "{report}");
    assert_eq!(
      report,
      "the GPU reported a validation error: the buffer is too small"
    );
  }
}
