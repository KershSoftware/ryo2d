//! What the engine draws with, made together once the GPU is ready

use super::Engine;
use crate::core::graphics::{SpriteGpuRenderer, WgpuRenderer};
use crate::core::lighting::LightingRenderer;
use crate::core::render::batch::Batch2D;
use crate::core::render::ui_renderer::UiRenderer;

/// What the engine draws with, made together once the GPU is ready
///
/// The engine holds it as one `Option`: `None` until `init_gpu`, then all of
/// it, never part. The draw borrows it. These are engine-owned, not
/// resources.
pub(super) struct GpuState {
  pub(super) renderer: WgpuRenderer,
  /// The sprite textures, the game's shaders and the glyph pages
  pub(super) sprites: SpriteGpuRenderer,
  pub(super) batch: Batch2D,
  /// The UI's own renderer (beside the batch, which it shares the UI
  /// camera's bind group with)
  pub(super) ui_renderer: UiRenderer,
  pub(super) lighting: LightingRenderer,
}

impl Engine {
  /// The renderer, once the GPU is ready
  pub(super) fn renderer(&self) -> Option<&WgpuRenderer> {
    self.gpu.as_ref().map(|gpu| &gpu.renderer)
  }

  /// The sprite renderer, once the GPU is ready
  #[cfg(not(target_arch = "wasm32"))]
  pub(crate) fn sprites(&self) -> Option<&SpriteGpuRenderer> {
    self.gpu.as_ref().map(|gpu| &gpu.sprites)
  }

  /// The sprite renderer, once the GPU is ready, to change between frames
  /// (tests)
  #[cfg(test)]
  pub(crate) fn sprites_mut(&mut self) -> Option<&mut SpriteGpuRenderer> {
    self.gpu.as_mut().map(|gpu| &mut gpu.sprites)
  }

  /// The 2D batch, once the GPU is ready
  #[cfg(not(target_arch = "wasm32"))]
  pub(crate) fn batch(&self) -> Option<&Batch2D> {
    self.gpu.as_ref().map(|gpu| &gpu.batch)
  }

  /// The 2D batch, once the GPU is ready, to change between frames
  #[cfg(not(target_arch = "wasm32"))]
  pub(crate) fn batch_mut(&mut self) -> Option<&mut Batch2D> {
    self.gpu.as_mut().map(|gpu| &mut gpu.batch)
  }
}
