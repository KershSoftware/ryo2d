//! Audio: the engine's player ([`AudioEngine`], reached through
//! `ctx.audio()`, playing [`Voice`]s on the buses of its [`Mixer`], at the
//! player's volume settings, heard from places in the world by an
//! [`AudioListener`], and [`Music`] on its one music player), the registry
//! assets it plays ([`Sound`] definitions, [`Music`] tracks, and the
//! [`AudioClip`]s they are made of)

mod clip;
mod engine;
mod log;
mod mix;
mod mixer;
mod music;
mod param;
mod settings;
mod sound;
mod spatial;
#[cfg(not(target_arch = "wasm32"))]
mod stream;
mod system;
mod view;
mod voice;

#[cfg(not(target_arch = "wasm32"))]
pub(crate) use clip::ClipBytes;
pub use clip::{AudioClip, AudioClipError};
pub(crate) use clip::{ClipData, DECODE_THRESHOLD, EncodedClip};
pub use engine::AudioEngine;
#[cfg(test)]
pub(crate) use engine::Meter;
pub(crate) use engine::{HEADLESS_SEED, register_scene_scope, stop_scene_music, unlock};
#[cfg(test)]
pub(crate) use engine::{in_scene, release_scene};
// For `ryo2d::testing`, which the web has not
#[cfg(not(target_arch = "wasm32"))]
pub use log::{AudioLogEntry, AudioLogKind};
pub(crate) use mix::OPEN_HZ;
pub use mixer::{
  BusDef, DistortionKind, DuckDef, EffectDef, EqKind, FocusLoss, MIXER_PATH, Mixer, SnapshotBus,
  SnapshotDef,
};
pub(crate) use mixer::{check_bus_name, default_mixer};
pub use music::{Music, MusicJoinError};
pub(crate) use music::{MusicData, join};
pub use param::Audio;
pub use settings::{VolumeKind, volume_to_db};
pub use sound::{Falloff, LimitRule, Sound, SoundClip, Spatial, VoiceLimit};
pub use spatial::{AudioEmitter, AudioListener, falloff_gain_db, pan_for};
#[cfg(not(target_arch = "wasm32"))]
pub(crate) use stream::{StreamInfo, open_probed};
#[doc(hidden)]
pub use system::audio_system;
pub use view::{AudioView, PlayOptions, Playable};
pub use voice::{Voice, VoicePick};

/// Register this module's asset types with their loaders in `world`, for the
/// engine's one list (`engine::insert_registry`), which fixes their order.
pub(crate) fn register_assets(
  world: &mut crate::core::ecs::World,
  server: &crate::core::asset::AssetServer,
) {
  use crate::core::asset::{AudioClipLoader, MixerLoader, MusicLoader, SoundLoader};
  server.register_asset::<AudioClip>(world);
  server.register_loader(AudioClipLoader::default());
  server.register_asset::<Sound>(world);
  server.register_loader(SoundLoader);
  server.register_asset::<Music>(world);
  server.register_loader(MusicLoader);
  server.register_asset::<Mixer>(world);
  server.register_loader(MixerLoader);
}
