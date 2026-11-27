//! One GPU device for every headless engine in the process.
//!
//! Creating devices concurrently deadlocks on some platforms (seen on Windows),
//! so tests running in parallel share this one.

use std::sync::{Arc, OnceLock};

use super::HeadlessError;
use crate::core::graphics::GpuError;

type Gpu = (Arc<wgpu::Device>, Arc<wgpu::Queue>);

static SHARED: OnceLock<Result<Gpu, GpuError>> = OnceLock::new();

/// The process-wide headless device and queue, created on first use.
///
/// Returns [`HeadlessError::NoGpu`] when the machine has no usable adapter.
pub fn shared_gpu() -> Result<Gpu, HeadlessError> {
  shared_device().map_err(|_| HeadlessError::NoGpu)
}

/// [`shared_gpu`], keeping wgpu's reason when there is no device
pub(crate) fn shared_device() -> Result<Gpu, GpuError> {
  SHARED
    .get_or_init(|| pollster::block_on(create()))
    .as_ref()
    .map(|(device, queue)| (Arc::clone(device), Arc::clone(queue)))
    .map_err(Clone::clone)
}

async fn create() -> Result<Gpu, GpuError> {
  let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle();
  descriptor.backends = wgpu::Backends::all();
  let instance = wgpu::Instance::new(descriptor);
  let adapter = instance
    .request_adapter(&wgpu::RequestAdapterOptions {
      power_preference: wgpu::PowerPreference::default(),
      compatible_surface: None,
      force_fallback_adapter: false,
      apply_limit_buckets: false,
    })
    .await
    .map_err(|error| GpuError::NoAdapter(Arc::new(error)))?;
  // Timestamps where the adapter has them, for the benches' GPU times
  let features = adapter.features() & wgpu::Features::TIMESTAMP_QUERY;
  let (device, queue) = adapter
    .request_device(&wgpu::DeviceDescriptor {
      label: Some("Ryo2D Headless Device"),
      required_features: features,
      required_limits: wgpu::Limits::default(),
      memory_hints: Default::default(),
      experimental_features: wgpu::ExperimentalFeatures::disabled(),
      trace: wgpu::Trace::Off,
    })
    .await
    .map_err(|error| GpuError::RequestDevice(Arc::new(error)))?;
  Ok((Arc::new(device), Arc::new(queue)))
}
