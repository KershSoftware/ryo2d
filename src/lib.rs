//! # Ryo2D
//!
//! A 2D game engine built in Rust.
//!
//! ## Quick Start
//!
//! ```no_run
//! use ryo2d::prelude::*;
//!
//! struct MyScene;
//!
//! impl Scene for MyScene {
//!     fn on_enter(&mut self, ctx: &mut SceneContext) {
//!         // Set up your game world
//!     }
//!
//!     fn update(&mut self, ctx: &mut SceneContext, dt: f32) -> SceneAction {
//!         // Game logic runs here
//!         SceneAction::Continue
//!     }
//! }
//!
//! fn main() {
//!     EngineBuilder::new()
//!         .title("My Game")
//!         .resolution(800, 600)
//!         .start_scene(MyScene)
//!         .build()
//!         .run()
//!         .unwrap();
//! }
//! ```
//!
//! ## Architecture
//!
//! Ryo2D's ECS (all in the [`prelude`]) holds the game state:
//!
//! - **Entities** are game objects: `ctx.world.spawn((Transform::from_xy(..), ..)).id()`
//! - **Components** are data on entities (`Transform`, `Renderable`, `RigidBody`, your own)
//! - **Resources** are world singletons (`Time`, `Input`, `Camera`, your own)
//! - **Systems** are functions over queries and resources, run in the engine's
//!   phases; gameplay runs at a fixed rate (`EngineBuilder::fixed_hz`)
//! - **Messages** carry buffered notifications between systems and scenes
//!
//! You implement the [`Scene`](prelude::Scene) trait for your game's flow:
//! `update(ctx, dt)` each fixed step, `ui(ui, ctx)` once a frame and
//! `render(gpu)` for batched GPU sprites. Scenes add their own systems with
//! `ctx.add_systems`.
//!
//! ## What a game names
//!
//! A game reaches the engine through [`prelude`], [`testing`] (native builds),
//! [`logging`], the log and profiler macros, [`project!`], [`wgpu`] and
//! [`rand`]. The engine's modules are private, so their paths do not resolve:
//!
//! ```compile_fail,E0603
//! use ryo2d::core::scene::Scene;
//! ```
//!
//! ```compile_fail,E0432
//! use ryo2d::ecs::World;
//! ```

mod core;

/// What the `ryo2d` command and other tools need from the engine's insides.
/// For tools, not for games, and with no promise of stability.
#[doc(hidden)]
pub mod tooling {
  /// The engine's version, which the `ryo2d` command reports
  pub const VERSION: &str = env!("CARGO_PKG_VERSION");
  pub use crate::core::config::project::{EMBED_KEYS, embedded_config_env};
  pub use crate::core::config::save_location::{release_save_folder, valid_save_folder};
  pub use crate::core::logging::set_stderr;
  #[cfg(not(target_arch = "wasm32"))]
  pub use crate::core::logging::stderr_on;
  #[cfg(not(target_arch = "wasm32"))]
  pub use crate::core::ui::file::check::{check_files, ui_files_under};

  // For the engine's own tests and benches, and the tile grids demo's test
  pub use crate::core::asset::pump;
  pub use crate::core::asset::{
    AudioClipLoader, FontLoader, ImageLoader, MusicLoader, SoundLoader, ThemeLoader, UiFileLoader,
  };
  pub use crate::core::audio::{AudioEngine, audio_system};
  pub use crate::core::capture::read_texture_rgba;
  pub use crate::core::ecs::propagate::propagate_transforms;
  pub use crate::core::gameplay::register_gameplay_systems;
  pub use crate::core::messages::register_engine_messages;
  pub use crate::core::profiler;
  pub use crate::core::schedule::EngineSchedules;
  pub use crate::core::systems::register_juice_systems;
  pub use crate::core::tilemap::edit_schedules;
  pub use crate::core::tilemap::padded::{PaddedSize, PaddedTilesets, padded_sizes};

  /// The networking's wire messages and dispatch, which its tests drive directly
  #[cfg(all(feature = "network", not(target_arch = "wasm32")))]
  pub mod network {
    pub use crate::core::network::action::{SerializedAction, apply_received_action};
    pub use crate::core::network::input::{InputBuffer, InputProcessor, SequencedInput};
    pub use crate::core::network::replication::{
      ComponentBatchMessage, ComponentRegistry, ComponentUpdateMessage, DespawnEntityMessage,
      DirtyTracker, FullStateSyncMessage, ReplicationMessage, SerializedComponent,
      SpawnEntityMessage,
    };
    pub use crate::core::network::rpc::RpcRegistry;
  }
}

pub use core::logging;
#[cfg(not(target_arch = "wasm32"))]
pub use core::testing;
/// Compiles the game's Ryo.toml into the binary: `ryo2d::project!()`, for
/// [`EngineBuilder::project`](prelude::EngineBuilder::project)
pub use ryo2d_derive::project;

// Re-export puffin so that profile_scope!/profile_function! macros resolve
// the `::puffin` path in downstream crates without requiring a direct dependency.
#[cfg(feature = "profiler")]
pub use puffin;

/// The GPU types the engine renders with. Custom [`RenderPass`](prelude::RenderPass)es
/// use these (`ryo2d::wgpu`), so a game needs no `wgpu` dependency of its own.
pub use wgpu;

/// The random number crate the engine and its optional crates use
/// (`ryo2d::rand`), so a game needs no `rand` dependency of its own, and one
/// that uses `ryo2d-inventory`'s loot tables has the version their signatures
/// take. It is a root and not part of the prelude: a game with its own `rand`
/// of another version keeps its own.
pub use rand;

/// The ECS crate behind the prelude, re-exported under its own name only so
/// the derive macros in the prelude resolve from a game crate. Never name it.
#[doc(hidden)]
pub use bevy_ecs;

/// Whether this build has the developer tools: on with debug assertions or the
/// `dev-tools` feature, off in a shipped game.
pub const DEV_TOOLS: bool = cfg!(dev_tools);

/// The prelude module - import everything you need with `use ryo2d::prelude::*`
///
/// The networking names (`NetworkClient`, `NetworkServer` and the rest) are here only
/// with the cargo feature `network`, off by default (`matchbox` turns it on), and never
/// in a web build.
pub mod prelude {
  // The ECS derives expand to paths rooted at the kernel crate's own name;
  // bringing that name into scope through this glob is what makes
  // `#[derive(Component)]` work in a game crate. Never name it in game code.
  #[doc(hidden)]
  pub use crate::bevy_ecs;

  // ECS: the kernel, Transform, the engine's components and glam's math types
  pub use crate::core::ecs::*;

  // Clocks, phases and what frames cost
  pub use crate::core::diagnostics::FrameCost;
  pub use crate::core::schedule::{FixedSet, Phase, PostUpdateSet, SceneScheduleError, UpdateSet};
  pub use crate::core::time::{FixedClock, GameClock, RealClock, Time};

  // Scenes
  pub use crate::core::scene::{
    PhysicsPaused, Scene, SceneAction, SceneCleanup, SceneContext, SlideDirection, Transition,
    downcast_return,
  };

  // The engine, its builder and the project file it takes
  pub use crate::core::config::ProjectFile;
  pub use crate::core::engine::{Engine, EngineBuilder};

  // Engine messages
  pub use crate::core::messages::{
    KnockbackFinished, KnockbackStarted, SquashStretchFinished, SquashStretchStarted,
    TweenCompleted, TweenStarted,
  };

  // Input (with winit's key, mouse button and scroll types)
  pub use crate::core::input::{
    Actions, AxisBinding, AxisSign, Binding, DEFAULT_STICK_DEADZONE, DEFAULT_TRIGGER_DEADZONE,
    Direction, GamepadButton, Input, InputDevice, InputEvent, MAX_DEADZONE, MAX_RUMBLE_SECONDS,
    PLAYERS, PadAxis, PadFamily, PadId, PadTrigger, PadView, PlayerId, PlayerInput, PlayerInputMut,
    PlayerJoined, PlayerPadLost, Rebound, Rumble, Stick, StickDirection, VIRTUAL_PADS,
    VectorBinding,
  };
  pub use winit::event::{MouseButton, MouseScrollDelta};
  pub use winit::keyboard::KeyCode;

  // Audio
  pub use crate::core::asset::{AudioClipSettings, ClipMode};
  pub use crate::core::audio::{
    Audio, AudioClip, AudioClipError, AudioEmitter, AudioListener, AudioView, BusDef,
    DistortionKind, DuckDef, EffectDef, EqKind, Falloff, FocusLoss, LimitRule, MIXER_PATH, Mixer,
    Music, MusicJoinError, PlayOptions, Playable, SnapshotBus, SnapshotDef, Sound, SoundClip,
    Spatial, Voice, VoiceLimit, VoicePick, VolumeKind, falloff_gain_db, pan_for, volume_to_db,
  };

  // Graphics
  pub use crate::core::graphics::{Gpu, GpuRenderContext, Image, Presentation, ScreenMapping};

  // Cameras
  pub use crate::core::graphics::{
    Camera2d, CameraBounds, CameraClear, CameraMut, CameraShake, CameraTarget, CameraView,
    MainCamera, Projection, RenderLayers, RenderTarget, RenderTargets, Viewport,
  };

  // Text
  pub use crate::core::text::{
    BitmapFont, Font, FontError, FontId, FontRender, FontRole, Fonts, Glow, GlyphContext, GlyphMod,
    Icon, IconSource, Outline, RichText, Shadow, Text2d, TextAlign, TextBounds, TextEffects,
    TextFont, TextIcons, TextLayoutOptions, TextOverflow, TextReveal, TextRevealed, TextSpan,
    TextStyle,
  };

  // Tiled rendering
  pub use crate::core::graphics::{CompositeTile, CompositeTileBuilder, TileDirection, TilePart};

  // Sprite animation
  pub use crate::core::graphics::{
    Animation, AnimationController, AnimationId, Animator, LoopMode, PlaybackState,
    ValidatedAnimator,
  };

  // Parallax layers
  pub use crate::core::graphics::{ParallaxLayer, TileMode};

  // GPU sprite batching (for high-performance particle systems)
  pub use crate::core::graphics::{BatchCollector, SpriteDraw, SpriteInstance};
  pub use crate::core::render::batch::{BlendMode, Filter};
  pub use crate::core::render::{DebugDraw, DebugPen};

  // Physics
  pub use crate::core::physics::{
    AngularVelocity, BodyKind, CellRect, CellShape, CharacterController, CharacterHit,
    CharacterMode, CharacterState, Collider, ColliderShape, CollisionStarted, CollisionStopped,
    Contact, ContactForce, Hit, Joint, JointAnchor, JointBroken, JointKind, JointMotor, Overlap,
    Physics, PhysicsConfig, PointHit, QueryFilter, RigidBody, SlopeCorner, TileCell, TileColliders,
    Touch, TriggerContents, TriggerEntered, TriggerExited,
  };

  // Gameplay
  pub use crate::core::gameplay::{
    Checkpoint, CheckpointReached, Dash, KillZone, Killed, MoveBindings, MoveIntent, MovementEvent,
    MovementEventKind, PickedUp, Pickup, PlatformerMovement, PlatformerState, Respawn,
    TopDownMovement, TopDownState, WallJump,
  };

  // 2D lighting
  pub use crate::core::lighting::{
    AmbientLight, Atmosphere, GodRaysQuality, Light2D, LightOccluder2D, LightingSettings,
    ShadowQuality, VolumetricSettings,
  };

  // Assets
  pub use crate::core::asset::{
    Asset, AssetChanges, AssetError, AssetEvent, AssetId, AssetLoader, AssetPath, AssetServer,
    AssetSettings, AssetSource, Assets, AssetsView, CheckContext, DiskSource, FontSettings, Handle,
    ImageSettings, LoadContext, LoadState, MemorySource, Progress, SvgSize, UntypedAssetId,
  };
  pub use crate::core::asset::{AssetStats, TypeStats};

  // Window and cursor
  pub use crate::core::cursor::{CursorRequest, CursorStyle, CursorView, CustomCursorData};
  pub use crate::core::window::{ScreenView, WindowInfo, WindowRequest};

  // Post-processing effects
  pub use crate::core::shaders::{EffectError, EffectStage, EffectsManager, PostProcessEffect};

  // Trail and line rendering
  pub use crate::core::trail::{
    Line2D, LineCap, LineEdge, LineJoin, TextureMode, Trail2D, TrailEffect, TrailPoint, TrailStyle,
  };

  // Particles
  pub use crate::core::particles::{
    AttractorType, Burst, CollisionConfig, CollisionResponse, ColorRange, Curve, CurveKey,
    DEFAULT_PARTICLE_BUDGET, DrawOrder, EmitShape, EmitterFinished, Flipbook, FrameMode, Gradient,
    GradientKey, MIN_BOUNCE_EVENT_SPEED, NoiseForce, ParticleAlign, ParticleAttractor,
    ParticleCollision, ParticleEffect, ParticleEmitter, Particles, ParticlesView, Space,
    SubEmitter, ValueRange,
  };

  // Skeletons (each name says it is the skeleton's, so it stays distinct from
  // particles' Curve, the UI's Skin, sprites' Animation and any other part of
  // the prelude)
  pub use crate::core::skeleton::{
    BoneData, BoneId, BoneInherit, BoneOverride, BoneSetup, BoneSocket, BoneSpace,
    BoundingBoxAttachment, IkBend, IkConstraint, IkConstraintOverride, IkSetup, IkValues,
    MeshAttachment, MeshVertices, PointAttachment, RegionAttachment, Skeleton, SkeletonAnimation,
    SkeletonAttachment, SkeletonClip, SkeletonConstraint, SkeletonConstraintId,
    SkeletonConstraintOverride, SkeletonCurve, SkeletonData, SkeletonDataBuilder, SkeletonError,
    SkeletonEvent, SkeletonEventAudio, SkeletonEventData, SkeletonEventValues, SkeletonFrame,
    SkeletonInfluence, SkeletonMixBlend, SkeletonRegion, SkeletonSkin, SkeletonSounds,
    SkeletonTimeline, SkeletonTrackEntry, SkeletonTrackEntryId, SkeletonTrackEvent,
    SkeletonTrackEventKind, SlotBlend, SlotData, SlotId, SlotSetup, SpringConstraint,
    SpringConstraintOverride, SpringConstraintSetup, SpringConstraintValues, TransformConstraint,
    TransformConstraintMix, TransformConstraintOffset, TransformConstraintOverride,
    TransformConstraintSetup, WeightedVertices,
  };

  // Tilemaps
  pub use crate::core::tilemap::{
    CHUNK_SIZE, CellOutline, ChunkEvent, ChunkOwned, ChunkRequest, ChunkTiles, Climber,
    FloorChanged, GridShape, ImageLayer, IntGrid, IntGridKey, Lattice, LayerGrid, LayerInfo,
    LayerKind, LayerRef, LdtkLevel, LdtkProject, MapEvent, MapFloor, MapFloors, MapGrid, MapIds,
    MapLayer, MapLayerRef, MapObject, MapObjectData, MapOccluder, MapRoot, MapStream, MapTile,
    MapsView, Neighbour, NeighbourDirection, ObjectShape, Properties, PropertyValue, SavedChunks,
    StaggerAxis, StaggerIndex, StreamAnchor, StreamStatus, Tile, TileData, TileFlip, TileFrame,
    TileGrid, TileLayerData, TileMap, TileShape, TileTransformations, TileWorld, Tileset,
    TilesetImage, TilesetSource, URect, WangColor, WangKind, WangSet, WangTile, WorldLayout,
    WorldLevel, WorldLevelOf, WorldRef,
  };

  // Render pipeline
  pub use crate::core::render::{
    AutoExposure, ColorGrading, ColorLut, FrameInfo, Look, LutError, PassScope, RenderContext,
    RenderPass, RenderPipeline, RenderPipelineError, Tonemap, pass_ids,
  };

  // Workspace and config
  pub use crate::core::config::{ProjectError, ReleaseConfig, Workspace, WorkspaceConfig};
  pub use crate::core::diagnostics::DebugConfig;

  // Saves
  pub use crate::core::saves::{
    Loaded, SaveError, SaveFinished, SaveHeader, SaveInfo, SaveOp, SaveSlot, SaveVersions, Saves,
    SavesView,
  };

  // Settings
  pub use crate::core::settings::{Settings, SettingsSaveFailed};

  // Preferences
  pub use crate::core::config::preferences::{
    DisplayMode, Resolution, UserPreference, UserPreferenceFilter, parse_resolution,
  };

  // UI
  pub use crate::core::render::UiResolution;
  pub use crate::core::ui::{
    Align, Anchor, BindValue, Color, Edges, FocusRing, Justify, Length, ListResponse, LookPatch,
    Looks, Metrics, NodesView, Painter, Palette, Rect, Response, Sense, Sizes, Skin, TextLook,
    TextRole, TextRoles, Theme, ThemeError, ThemeFont, ThemeSound, ThemeSoundSource, TweenColor,
    TweenFloat, TweenRect, TweenVec2, UiArg, UiArgs, UiChecked, UiConsumed, UiContext, UiDisabled,
    UiEvent, UiEventKind, UiFile, UiFileError, UiFileIssue, UiHidden, UiId, UiImage, UiIndex,
    UiInput, UiInteraction, UiLabel, UiListBind, UiListRow, UiLook, UiName, UiNode, UiNodeKind,
    UiOptions, UiReloaded, UiRoot, UiSlot, UiSounds, UiText, UiTextValue, UiTheme, UiTooltip,
    UiTween, UiTweenLoop, UiValue, Variant, WidgetKind, WidgetLooks, WidgetState,
  };

  /// The builder each of `UiContext`'s widget methods returns, for a helper's signature
  pub mod widgets {
    pub use crate::core::ui::{
      Button, Checkbox, ChoiceList, Container, Custom, Dropdown, ImageWidget, List, Modal,
      Progress, Prompt, Radio, Rebind, Scroll, Slider, Slot, Tabs, TextInput, Toggle,
    };
  }

  // Errors
  pub use crate::core::error::{EngineError, EngineResult, ErrorReport};
  pub use crate::core::graphics::{GpuError, ImageError};

  // Navigation and pathfinding
  pub use crate::core::navigation::{
    CellState, FloorNavigation, GridCoord, NavAgent, NavAgentState, NavPath, NavTarget,
    NavigationBuilder, NavigationGrid, PathNode, PathResult, PathSmoothing, Pathfinder,
    PathfinderConfig, StairLink, steering,
  };

  // State machines
  pub use crate::core::state_machine::{
    StateMachine, StateStack, TransitionError, TransitionRecord, TransitionResult,
  };

  // Networking: the cargo feature `network` (off by default; `matchbox` turns it
  // on), native only, so without it none of these names are here
  #[cfg(all(feature = "network", not(target_arch = "wasm32")))]
  pub use crate::core::network::{
    Channel, ClientId, ClientLike, LOCAL_HOST_ID, ListenServer, NetworkClient, NetworkClientConfig,
    NetworkError, NetworkEvent, NetworkResult, NetworkServer, NetworkServerConfig,
    ReplicationError, ReplicationResult, ServerLike, TransportConfig,
  };

  // WebRTC transport (requires the `matchbox` feature)
  #[cfg(all(feature = "matchbox", not(target_arch = "wasm32")))]
  pub use crate::core::network::{IceServer, WebRtcConfig};

  // Network replication
  #[cfg(all(feature = "network", not(target_arch = "wasm32")))]
  pub use crate::core::network::replication::{
    Authority, ComponentTypeId, NetworkEntity, NetworkEntityBuilder, NetworkId, NetworkedValue,
    Replicated, ReplicationManager,
  };

  // RPC
  #[cfg(all(feature = "network", not(target_arch = "wasm32")))]
  pub use crate::core::network::rpc::{ReceivedRpc, Rpc, RpcTarget, RpcTypeId, SerializedRpc};

  // Network input (derive macro and helpers)
  #[cfg(all(feature = "network", not(target_arch = "wasm32")))]
  pub use crate::core::network::input::{NetworkInput, NetworkInputTrait, NetworkedInputHandler};

  // Network actions (local and networked execution)
  #[cfg(all(feature = "network", not(target_arch = "wasm32")))]
  pub use crate::core::network::action::{
    ActionContext, ActionError, NetworkAction, execute_action, execute_action_broadcast,
    execute_action_server, try_execute_action,
  };

  // Client-side prediction
  #[cfg(all(feature = "network", not(target_arch = "wasm32")))]
  pub use crate::core::network::prediction::{
    Predicted, PredictionHelper, ServerPositionUpdate, UpdateResult,
  };

  // Profiling (macros are no-ops without the `profiler` feature)
  pub use crate::core::profiler::{profile_function, profile_scope};

  // Developer console commands (they do nothing in a build without the tools)
  pub use crate::core::console::{CommandSpec, ConsoleCommand, ConsoleScope};

  // The log's macros for game code, under the `game` target
  pub use crate::{debug, error, info, trace, warn, warn_once};

  pub use crate::DEV_TOOLS;

  // The random number trait, for `gen_range` and the rest on a generator; the
  // crate itself is `ryo2d::rand`, outside the prelude
  pub use rand::Rng;
}

#[cfg(test)]
mod tests {
  /// A debug test build (a release one is `tests/no_tools.rs`'s)
  #[test]
  #[cfg(dev_tools)]
  #[allow(clippy::assertions_on_constants)]
  fn dev_tools_are_on_in_a_test_build() {
    assert!(crate::DEV_TOOLS);
  }
}
