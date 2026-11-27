//! GPU setup and surface failures as values, not panics.

use std::sync::{Arc, Mutex};

/// Why the GPU could not be set up or kept running. Each wgpu failure is
/// kept as the error's source, so [`ErrorReport`](crate::core::error::ErrorReport)
/// prints wgpu's own reason after the engine's.
#[derive(Debug, Clone, thiserror::Error)]
#[non_exhaustive]
pub enum GpuError {
  /// No adapter could draw to the window
  #[error("no compatible GPU adapter")]
  NoAdapter(#[source] Arc<wgpu::RequestAdapterError>),
  /// The adapter would not give a device
  #[error("the GPU device could not be created")]
  RequestDevice(#[source] Arc<wgpu::RequestDeviceError>),
  /// The window gave no surface to draw on
  #[error("the window surface could not be created")]
  CreateSurface(#[source] Arc<wgpu::CreateSurfaceError>),
  /// The surface offers no texture format to draw in
  #[error("the window surface supports no texture format")]
  NoSurfaceFormat,
  /// The device was lost while the game ran
  #[error("the GPU device was lost ({reason:?}): {message}")]
  DeviceLost {
    reason: wgpu::DeviceLostReason,
    message: String,
  },
  /// An error no error scope caught
  #[error("the GPU reported an error")]
  Fault(#[source] Arc<wgpu::Error>),
  /// The surface reported a validation error when asked for a frame
  #[error("the window surface reported a validation error")]
  Surface,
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
}
