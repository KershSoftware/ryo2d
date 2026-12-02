---
name: ryo-engine-dev
description: Working on the Ryo2D engine - the frame's phases, module map, resources, public API, crates, the dev_tools build condition, logging in engine code, profiling scopes and testing (the build without tools included).
metadata:
  version: 2.18.0
---

# Ryo2D Engine Developer

You help developers work on the Ryo2D engine itself (games use `ryo-game-dev`).

## Read First

| Doc | Covers |
|-----|--------|
| `AGENTS.md` (root) | Workspace layout, dev scripts, conventions, commit rules |
| `src/core/AGENTS.md` | Cross-cutting design, the layers and their exceptions, time, input, cursor and window requests |
| `src/core/ecs/AGENTS.md` | Phases and sets, resource-scope rule, transforms, interpolation, pooling, messages |
| `src/core/systems/AGENTS.md` | Built-in systems and how to add one |
| `src/core/*/AGENTS.md` | Each module's conventions and decisions (read the nearest one) |
| `crates/ryo2d-cli/AGENTS.md` | The `ryo2d` command and the embedded skills |
| `docs/architecture/overview.md` | The big picture |
| Skills `ryo-ecs-internals`, `ryo-renderer`, `ryo-api` | ECS internals, the renderer, public signatures |

## The Frame

`Engine::frame` (`engine/frame.rs`) runs once per redraw, and on the unfocused tick at the background rate. Windowed and headless runs use the same function. `frame_stages` states the frame's order, and each stage game code can run in goes through `Engine::stage`, which follows it with the check that the engine's own resources are still in the world.

```
Engine::frame
│
├─ queue input        RYO_INPUT script, gamepads (gilrs), window events already queued
├─ First              advance the clocks · publish Input · advance every message buffer
│                     then the engine's debug keys consume their presses
├─ PreUpdate          a running scene transition, then the asset pump, chained: finished loads
│                     and reloads land, code changes' events are sent, unheld assets are freed
│                     (AssetEvent<T>); the font registry follows the font stores; then tile maps:
│                     spawn_maps (ready maps' landings sent to the map builder thread, finished
│                     ones landed whole, MapEvent), reload_maps (spawned maps follow saved
│                     files), stream_maps (streamed maps unload chunks far from every anchor,
│                     ask the chunk builder thread for the missing ones near them and land
│                     those back, nearest first, ChunkEvent) and follow_chunk_swaps (class
│                     tiles follow the chunks loaded and unloaded whole); beside them
│                     drain_save_results (finished saves as SaveFinished, the settings
│                     file's results to its writer, SettingsSaveFailed); then the console (a dev
│                     tool; while open: the log's new records, animation, input, commands)
├─ UI pass            Engine::ui_pass (engine/ui_pass.rs): resolve first, once a frame, against
│                     last frame's UI records: the pointer, the wheel, then focus and
│                     navigation from the ui.* actions; then each visible scene bottom-up:
│                     its node trees (unchanged subtrees copied, unchanged nodes replayed),
│                     then Scene::ui (each top-level container
│                     laid out by Taffy when its show() returns, popups at the scene's end),
│                     debug overlays, console; consumption and used actions applied to Input;
│                     a SceneAction applies at once (a scene change redraws the UI once)
├─ FixedUpdate × N    while the fixed clock holds a step; a quit ends the steps
│   ├─ Snapshot       debug shapes of the last step cleared; GlobalTransform → PreviousGlobalTransform
│   ├─ Juice          animation, tweens, sequences, property tweens, squash
│   ├─ Scene          transitions, Scene::update (active scene and those under updates_below), action
│   ├─ Game           the scenes' own FixedUpdate schedules, then the builder's systems
│   ├─ Movement       trigger behaviours, tile maps' collision sync, tile collider rebuilds, movement input,
│   │                 knockback, movement presets
│   ├─ Physics        one system running PhysicsSchedule: forget, track disabled, propagate, register,
│   │                 sync colliders, push, move characters, sync joints, step, read back, messages,
│   │                 trigger contents
│   ├─ Transforms     propagation, then the tile maps' floor lift
│   ├─ Skeletons      update_skeletons: each skeleton whose data is loaded, in entity order: its pose made
│   │                 anew for new data, its animation state advanced and applied over the setup pose,
│   │                 the game's attachments, constraint overrides and bone overrides written over that,
│   │                 its constraints applied in order (none for data without), its bones placed under
│   │                 its entity's GlobalTransform, its sockets and what is below them placed, then its
│   │                 SkeletonEvents and SkeletonTrackEvents written
│   ├─ Particles      step_particles: game-time emitters spawn, their particles move and die
│   └─ Trails         trail point recording; later debug shapes last one frame
├─ settings           Engine::apply_settings: a changed Settings goes to the mixer, the window
│                     request, vsync and the FPS overlay; Engine::save_settings: the changed
│                     bindings, then the settings writer's debounced system.json write
├─ Update             UpdateSet::Game: the scenes' own Update schedules, then the builder's systems
├─ PostUpdate         tile maps' occluder sync, then Transforms (propagation), then pose_new_skeletons
│                     (a skeleton added this frame, or whose data landed or reloaded in it, is posed
│                     where it stands and its sockets placed; a steady frame looks through none)
│                     → Camera (shake on real time, every CameraView)
│                     → Extract (parallax auto-scroll, timed effects, text reveals, unscaled particle
│                     emitters on real time); after Camera,
│                     audio_system: voice commands, mixer rebuilds, reloads, music, the listener
│                     and emitters, the game clock's holds and rates, the mock backend's render
├─ render             present_frame (engine/extract.rs): draw_frame's stages, in order:
│                     sync_gpu_assets (images, shaders, font faces) → render_scenes (Scene::render,
│                     GPU batches; the capture asked for) → collect_lights (lights, lighting settings,
│                     god rays) → plan_cameras (targets, cameras, the camera globals) → collect_world (the
│                     draw list, world space, sorted once: scene sprites, particle runs, parallax per
│                     camera, tile maps' visible chunks, built into the batch's chunk store when
│                     changed, entities, world text) → collect_shadows_and_lines (shadows and
│                     light items, trails' and lines' points (the GPU builds them), debug shapes
│                     per camera)
│                     → build_ui (UI commands into the UI renderer's own instances, unless the UI
│                     image is kept) → prepare_batches (camera uniforms, the sort, Batch2D::prepare:
│                     each camera's items into the 2D batch's draws, uploaded once) → finish_ui
│                     (the UI renderer's frame) → record_stats → render_pipeline, the RenderPipeline:
│                     per camera: clear → world → lighting → unlit_world (Rgba16Float, linear)
│                     per frame:  cameras → hdr_effects → tonemap → transition → post_process
│                                 → ui → composite → capture   (tonemap writes the display image)
└─ Last               physics removal and re-enable bookkeeping, clear_trackers,
                      check_change_ticks every 1024 frames
```

- Phases are `bevy_ecs` schedules owned by `EngineSchedules` (`schedule.rs`); sets are `FixedSet`, `UpdateSet`, `PostUpdateSet`. Every schedule uses the single-threaded executor.
- The UI pass and render are not schedules; they are engine methods between phases.
- Each stage of the draw is a private function in `engine/extract.rs` over the parts it needs (`GpuState`, `DrawState`, `UiPassState`, the world, `Diagnostics`, ...), never over `&mut Engine`: `draw_frame` holds the borrow of the GPU state and passes each stage disjoint borrows, and what crosses stages is `Copy` values, small structs of them and borrows (the camera view, `GpuFrame`), never a `Vec` made in the frame (the allocation guards `tests/tilemap_alloc.rs`, `tests/particles_alloc.rs` and `tests/dev_tools_alloc.rs` count whole frames). `draw_frame` keeps the render timer, the `cpu:render` scope (`render_scenes` to `finish_ui`), the `gpu:present` scope and present timer, the vsync wait and the presented frame. A new step of the draw goes into the stage whose work it is, at its place there, or becomes a stage of its own at its place in `draw_frame`'s list, moving no other step and no timer (the end-to-end suite, `cargo test -p ryo2d --test e2e`, compares what each step draws; `src/core/render/AGENTS.md`, Building the Frame).
- Engine systems are registered in `register_engine_systems` (`engine/mod.rs`), `register_juice_systems` (`systems/mod.rs`), `register_physics_systems` (`physics/sync.rs`), `register_gameplay_systems` (`gameplay/mod.rs`) and `register_tilemap_systems` (`tilemap/mod.rs`). Games add theirs with `EngineBuilder::add_systems` or `SceneContext::add_systems`.
- Three clocks (`time.rs`): `real` (wall), `game` (capped, scaled, pausable), `fixed` (constant steps fed by game time). Fixed-step code uses `time.fixed.timestep()`; real-time effects use `time.real`. Sprite shader globals carry game time in `x`.

## World and Engine State

| In the world (resources) | Engine-owned (`Engine`'s fields and parts) |
|--------------------------|-----------------------------------|
| `Time`, `Input`, `ScreenMapping`, `AssetServer` and one `Assets<T>` per asset type, `AudioEngine` (kira's manager, the buses and the voices; `ctx.audio()`), `ParticleStore` (the emitters' pools, the live count and the budget; `ctx.particles()`), `SkeletonStore` (crate-internal: which scenes' skeletons are held, and the numbers the step and the sockets' placings take), `SaveService` (the storage, the version chains and the save thread; `ctx.saves()`), `Settings` (the player's settings; `ctx.settings()`), `SettingsWriter` (when the game keeps settings), `EffectsManager`, `LightingSettings`, `Look`, `WindowRequest`, `CursorRequest`, `WindowInfo`, `RenderPipeline`, `RenderTargets`, `Fonts`, `TextIcons`, `TextEffects`, `Gpu` (after GPU init), `PhysicsPaused`, `PhysicsConfig`, `Physics`, `Console`, `ConsoleCommands` (with the dev tools), `FallbackErrorHandler`, `Messages<T>` per type | The GPU state (`GpuState`, `engine/gpu.rs`: the wgpu renderer with the camera images, the sprite textures, the 2D batch, the UI renderer (`ui_renderer`) and the lighting renderer), what drawing keeps between frames (`DrawState`: the draw list, the particle drawer, the tile drawer (`render/tiles.rs`; the padded tilesets it shares with map landings are the crate's `PaddedCache` resource), the camera and light buffers), the UI pass's state (`UiPassState`: the text engine (layout cache), the image sizes, the frame's UI commands, the UI space, retention, memory and layout), the window's, the cursor's and the developer windows' state, the diagnostics (timings, statistics, overlay), the pads (gilrs), the scripted run (capture state, `RYO_INPUT`), the player's settings as applied, the run's state (the first failure), and the debug switches (`Engine::debug`, their one live copy) |
| Non-send `SceneHost` (the scene stack), taken out by the scene systems while they run | |

- `Engine` is `config`, `debug`, `world` and `schedules`, which no one concern owns, and eleven parts (`gpu`, `draw`, `ui`, `window`, `cursor`, `dev_windows`, `diagnostics`, `pads`, `scripted`, `player_settings`, `run`; `dev_windows` only in a native build with the developer tools): plain structs the engine owns, never resources, since a resource is an entity and one more shifts every later entity's id. **A new field of the engine goes in the part of the concern that owns it**; it goes on `Engine` only when no one concern owns it, and never in the world as a resource. A part's fields are `pub(super)` (private, for a part declared in `engine/mod.rs`, which its child modules reach all the same), and code outside `engine/` reaches one through a method on `Engine` (`src/core/AGENTS.md`, The engine's parts).
- `init_world_resources` (`engine/mod.rs`) inserts the resources when the engine is built, windowed or headless; `Gpu` follows in `init_gpu`.
- `SceneContext` has the fields `world`, `time` and `input` and a method for each subsystem; the views it hands out (`nodes()`, `cursor()`, `screen()`, `assets()`, `audio()`, ...) borrow the context. **It has no shorthand for what a field gives**: a resource is `ctx.world.get_resource::<T>()`, a child `ctx.world.spawn_child`, the actions `ctx.input.actions_mut()`; a method that only forwards to one of those is not added (`src/core/AGENTS.md`, Scenes).
- Scene callbacks get `Time` and `Input` as `SceneContext` fields, taken out of the world for the callback (`SceneContext::scoped`); `ctx.assets()` is an `AssetsView` borrowing the world (the `AssetServer` and the stores stay resources), and `ctx.audio()` an `AudioView` over the `AudioEngine` resource. Systems always see them as resources. Cameras are entities (`Camera2d`); the main one (`MainCamera`) is spawned with the world and survives world cleanup, and `ctx.camera()` edits it.
- **Live window facts have one owner, `WindowInfo`** (scale factor, display mode, vsync, the UI scale in effect): its fields are private, a game reads it through its methods or `ctx.screen()`, and only the engine functions named in `src/core/AGENTS.md` (Window facts) write it, through its crate-private setters; `EngineConfig` is what the build resolved and is never changed after it (`Frozen`: shared access only), and the debug switches the run changes live on `Engine::debug`, not in the config.
- A project setting is one line in the settings table (`config/project_table.rs`), which gives its default, its layering (defaults, `Ryo.toml`, the builder) and the `Ryo.toml` key, the embedding and the misspelt-key warning; the builder call writes `BuilderOverrides` (`src/core/config/AGENTS.md`).
- One call applies a scene action: `SceneManager::apply` (from the UI pass, `scene_update_system` and the console). Audio, particles, skeletons and the console's commands register a `SceneScope` in `SceneScopes`, so the scene manager names none of them (`src/core/AGENTS.md`, Scenes).
- The engine checks that its own resources are present at the start of a frame and after each stage in which game code can run (`missing_engine_resource`, `engine/frame.rs`); a missing one ends the run with `EngineError::MissingResource`. A resource the engine always inserts and reads without a fallback is added to `ENGINE_RESOURCES` (`engine/frame.rs`), which the check and its tests share. **A new stage of the frame** goes into `frame_stages` through the runner, `self.stage(..)?`, so the resource check follows it, as it follows each stage there; **a new step of the draw** goes into `extract.rs` as a stage, a function over the parts it needs, at its place in `draw_frame`'s list.
- Per-frame requests from scenes to the window go through resources applied in `about_to_wait` (`engine/window.rs`), never by borrowing the window during a callback: `WindowRequest` carries the game's UI scale and, crate-internally, the window size and display mode `Engine::apply_settings` takes from `Settings`; `CursorRequest` the cursor. The window's own changes (a resize, the OS's or F5's fullscreen) flow back into `Settings` through `Engine::set_display_mode` and `follow_os_window`, so nothing is asked of the window twice. The window's cursor is resolved there too (`CursorResolver`): the console's per-frame override (`Engine::console_cursor`, `None` = no opinion), else the game's last cursor, applied only when it changes and once more when the left button is released.

## Module Map (`src/core/`)

| Module | Purpose |
|--------|---------|
| `engine/` | `Engine` and the parts declared in `mod.rs`; `builder.rs` `EngineBuilder` and the resolution of a build, `config.rs` `EngineConfig`; `error.rs` `EngineError` and `EngineResult`; `gpu.rs` `GpuState`; `frame.rs` the frame's stages and their runner, `ui_pass.rs` the UI pass and its state (`UiPassState`), `extract.rs` `DrawState` and the draw's stages (world to draw list, and present), `window.rs` the winit handler and the window's, cursor's and developer windows' state, `rumble.rs` the pads' motors, `slow_frame.rs` the slow-frame warnings, `frozen.rs` the build config's read-only holder |
| `schedule.rs` | `Phase`, the sets, `EngineSchedules`, `SceneSchedules` |
| `time.rs` | `Time` and the three clocks |
| `input/`, `input_script.rs` | `Input` rebuilt each frame from `InputEvent`s (virtual pad events included), the last-used device; `actions.rs` named actions with bindings, groups, rebinding with swaps and saved overrides; `labels.rs` prompt labels and `PadFamily`; `RYO_INPUT` scripting (keys, mouse, wheel, pad buttons, sticks) |
| `ecs/` | Kernel re-exports, `Transform`/`GlobalTransform`, propagation, interpolation, pooling, the engine's components |
| `systems/` | The built-in systems (juice, physics, trails) |
| `messages/` | Message registration, the juice components' messages, per-scene cursors |
| `scene/` | `Scene`, `SceneAction`, `SceneContext`, `SceneManager`, cleanup |
| `render/` | `RenderPipeline` of `RenderPass`es (camera and frame scopes), the draw list, entity extraction, the frame's camera plan, the 2D batch (`batch/`: keys, planning, pipelines, the line stream the GPU builds lines from), `DebugDraw` |
| `graphics/` | `Image`, the wgpu renderer, sprite textures (by image id) and game shader sources, cameras and render targets, the screen mapping, texture registry and mipmapped atlas, bind-group helper, compositor, sprite animation, tiles, `ParallaxLayer` |
| `shaders/` | Post-process effects (`EffectsManager`) and sprite shaders |
| `lighting/` | 2D lights, occluders, `LightingSettings` |
| `physics/` | Rapier integration, `RigidBody`, `Collider`, `Physics`, the character controller, one-way colliders, triggers, tile colliders |
| `gameplay/` | On top of physics: `MoveIntent` and bindings, the platformer and top-down presets, knockback, trigger behaviours (`Pickup`, `KillZone`, `Checkpoint`, `Respawn`) |
| `tilemap/` | Tile maps: the data model, the Tiled and LDtk readers (registry loaders), `MapRoot` and the landing on the map builder thread, `MapsView` (`ctx.maps()`) with edits and Wang terrain, map collision and occluders kept in step with the tiles, worlds, hot reload, padded tilesets; drawn by `render/tiles.rs`; `src/core/tilemap/AGENTS.md` |
| `skeleton/` | Skeletal animation: `SkeletonData` and its builder and validation, the animation state (tracks, mixing, queues, events), `Skeleton` with its skins, attachments, bone and constraint overrides, the constraints (IK solves, transform constraints, the constraint pass), `BoneSocket`, the fixed step and the frame's pose pass, scene holds (`SkeletonStore`), the region quads the entity drawer pushes as runs and the meshes it skins (CPU skinning, deform offsets) and pushes as items of their own, the `debug:skeletons` overlay; the `.skeleton.ron` loader is `asset/loaders/skeleton.rs`; `src/core/skeleton/AGENTS.md` |
| `particles/`, `trail/`, `navigation/`, `state_machine/` | Feature modules |
| `text/` | Fonts (`Fonts`), `TextStyle`, rich text and markup, layout (Parley), glyph rasterization (swash, fdsm), effects, reveal, `Text2d` and `CpuText` for the dev windows; GPU-free |
| `ui/` | `UiContext` and absolute drawing (`immediate/`); ids (`id.rs`), `UiMemory` (records, widget state, focus memory), layout over Taffy (`layout/`, the only Taffy code), the subtree and its resolution (`tree.rs`), containers, widgets (`widgets/`), popups and modals, the pointer and wheel resolve (`interact.rs`), focus and navigation (`nav.rs`), the theme (`theme/`), node trees (`nodes/`) and their cache (`nodes/cache.rs`, the records and the dirty set; `tape.rs`, what a build pushed and its replay; `fragment.rs`, the unchanged subtrees kept and copied), UI files (`file/`), virtual lists (`widgets/list.rs`, `nodes/list.rs`), the `debug:ui` and `debug:ui-rebuilds` overlays (`debug.rs`) |
| `hash.rs` | The engine's fast hasher (`FastHasher`, `FastMap`, `FastSet`, `fast_hash`) for keys it makes itself: ids, the UI's memory and layout maps, the text caches; never SipHash, never saved |
| `types.rs` | `Color` and `Rect`, the plain value types the whole engine uses, and `parse_hex` (`#rrggbb` or `#rrggbbaa`); a foundation module, naming nothing else of the engine |
| `scene_scope.rs` | `SceneScope`, `SceneScopes` and `register_scene_scope`: what a module that owns things for each scene (audio, particles, skeletons, the console's commands) registers with the scene stack; a foundation module, naming only `ecs` |
| `asset/` | The asset registry: `AssetId` and `Handle`, the `Assets<T>` stores, `AssetServer` (keys, loaders, sources, worker threads), the pump (`pump.rs`), the watcher and its debounce (`watch.rs`), the engine's loaders (`loaders/`); `src/core/asset/AGENTS.md` |
| `audio/` | The audio engine on kira: `AudioEngine` (device or mock backend, the voice table, limits, holds, reloads, the web's unlock), the bus tree and mixer, snapshots and ducks, spatial sound, the music player, the streamed clips' decoder (`stream.rs`), `audio_system`; `src/core/audio/AGENTS.md` |
| `config/` | The project: `Workspace` and `Ryo.toml` reading (misspelt keys warned), the project-settings table declared once (`project_table.rs`: Ryo.toml, `RYO_EMBED_*`, `src/build.rs`), `resolve_settings`, `ProjectFile` (`ryo2d::project!()`), the save location and the browser store's name, the preference filter; `src/core/config/AGENTS.md` |
| `saves/` | Game saves: `SavesView` / `Saves`, the save service and its writer thread, the checksummed save file, `SaveVersions`, the crash-safe replace and recover, the folder, browser (IndexedDB) and memory stores; `src/core/saves/AGENTS.md` |
| `settings/` | The player's settings: `Settings` and its game sections, `system.json` (format 3, older formats converted), the debounced `SettingsWriter`; `src/core/settings/AGENTS.md` |
| `diagnostics/` | The runtime `DebugConfig`, frame timings (`FrameCost`) and the F1 overlays' drawing; `src/core/diagnostics/AGENTS.md` |
| `console/` | Developer console and commands (a dev tool but `ConsoleCommand`, `CommandSpec` and `ConsoleScope`); `src/core/console/AGENTS.md` |
| `capture/` | Frame capture to PNG (`RYO_CAPTURE_*`) |
| `testing/` | `HeadlessEngine` (pad, wheel, trackpad and UI-focus helpers, its in-memory saves), `UiHarness` (UI frames without a GPU), `shared_gpu`, `MemorySaves` |
| `network/` | Client/server, replication, RPC (`ryo-network`); the `network` feature, native only |
| `windows/` | Dev tool windows (profiler, logger; native dev tools); they draw `CpuText` (JetBrains Mono through the text module), with no hand-made font; `src/core/windows/AGENTS.md` |
| `logging/` | The log: the engine's `log::Log`, levels per target (`RYO_LOG`), stderr, the browser console, the log file and panic hook, the ring the dev tools read, `capture_log` for tests, the prelude's macros; `src/core/logging/AGENTS.md` |
| `window.rs`, `cursor.rs` | Window modes and requests, cursor requests |
| `profiler.rs`, `error.rs` | Puffin macros; `ErrorReport`, to print any error with its causes (each error type lives beside what it describes) |

## Layers

The modules of `src/core` are in four layers, lowest first; `src/core/AGENTS.md` ("Layers" and "Upward dependencies") holds the lists, and `tests/integration/layers.rs` reads them from there:

- **Foundation**: what every other layer is written with, needing nothing above it (the ECS, time, schedules, messages, logging, `Color` and `Rect`, the scene scopes).
- **Platform**: what talks to the machine and holds what a frame is drawn with (the window, input, assets, audio, graphics, the renderer, text with its fonts and glyphs, shaders, the project file).
- **Features**: what a game builds with (UI, particles, skeletons, tile maps, physics, gameplay, saves, settings, networking, ...).
- **The scene and the engine**: `scene`, `console`, `windows` (the dev windows), `engine` and `testing`, which run the rest.

The rules:

- **A module names its own layer or a lower one.** Imports inside a layer are free. Naming a higher layer is an upward dependency and stands only with a line in the notes saying what crosses, why, and what would remove it (`no_module_names_a_higher_layer_without_a_named_exception`); a line no import needs fails too (`every_named_exception_is_still_needed`), and two numbers written in the test are exact: the number of lines (`the_list_of_upward_dependencies_has_as_many_lines_as_written_here`, `EXCEPTION_LINES`) and the number of lines of code that cross (`the_engine_names_a_higher_layer_as_often_as_written_here`, `UPWARD_IMPORTS`).
- **Test code may reach anywhere**: a file declared under `cfg(test)`, and an item, field or statement that carries it, is not read.
- **What a new module is for decides its layer** (the layers' descriptions); what it names bounds that from below, since it cannot sit under a module it names without a line in the notes. It goes on that layer's line in the notes; until it has one, `every_module_of_the_engine_is_in_one_layer` fails and asks for it. The notes' form is checked by `the_notes_layers_and_exceptions_read_as_written`.
- **When the layering test fails**, move the item the import names down to the importing module's layer (a shared value type to `types`, a registration to its owner's function), or move the importing module up if it sits in too low a layer for what it is for (free when nothing below its new layer names it). Only when neither is right, add a line to the notes with its reason and raise `EXCEPTION_LINES` and `UPWARD_IMPORTS` in the test.
- **Message and asset types are registered by their own module**, in its `register_messages` and `register_assets` (the `messages` module's own is `register_juice_messages`); the engine's set-up calls those functions from two lists in a fixed order (`register_engine_messages` and `insert_registry`, `engine/mod.rs`). Keep that order: a resource is an entity, so a registration added in the middle or moved shifts every later entity's id. A new owner goes at the end of its list, which keeps the earlier stores' ids but still shifts everything made after the list. `the_engines_world_lists_what_it_holds_in_the_order_it_was_made` (`engine/setup_tests.rs`) holds the order of the message buffers and the asset stores to its own tables (a new owner goes at the end of the list and of the table), and writes the world's entities, in the order they were made, to the path in `RYO_WORLD_ORDER`: compare the file before and after a change to the set-up.

## Workspace

| Path | Rule |
|------|------|
| `src/lib.rs` | The crate's roots, the only public surface: games use `ryo2d::prelude::*`, `ryo2d::testing`, `ryo2d::logging` and the macros; the engine's modules are private, and the CLI, tests and benches reach what they need through the hidden `ryo2d::tooling` |
| `crates/ryo2d-cli` | The `ryo2d` command (binary `ryo2d`); depends on `ryo2d`, so games never compile it |
| `crates/ryo2d-derive` | `#[derive(NetworkInput)]`, re-exported by `ryo2d` with the `network` feature |
| `crates/ryo2d-procgen`, `crates/ryo2d-inventory` | Optional crates on top of `ryo2d`, each with its own prelude and AGENTS.md |
| `attic/` | Parked code outside the workspace, not compiled (the raycaster and its demo) |
| `examples/demo-kit`, `examples/demos/*`, `examples/games/*` | The demo shell, feature demos, sample games |

Dependencies point toward the core: the optional crates and the CLI depend on `ryo2d`, never the reverse (the core's only dependency in `crates/` is the `ryo2d-derive` proc macro), and the `ryo2d` prelude exports the core only. A feature that only some games need belongs in a crate.

## Public API

The surface's rules, as `src/core/AGENTS.md` (The public surface) states them; the tests named are in `tests/integration/surface.rs` unless another file is given:

- **The public roots**: `ryo2d::prelude`, `ryo2d::testing` (native builds), `ryo2d::logging`, the log and profiler macros, `ryo2d::project!`, `ryo2d::wgpu`, `ryo2d::rand` (the random number crate, a root and not in the prelude, so a game's own `rand` of another version is the one its files name; the prelude has its trait `Rng`) and `ryo2d::DEV_TOOLS`. Hidden from the docs: `ryo2d::tooling`, and the `bevy_ecs` and (with `profiler`) `puffin` re-exports the derives and the profiler macros expand to; games never name them. The engine's modules (`core`) are private and there is no `ryo2d::ecs`: an item is public only when a root exports it, and a path through `core` or `ecs` does not resolve (the two `compile_fail` examples in the crate docs of `lib.rs`, `cargo test -p ryo2d --doc`). Nothing outside `src/` names an engine module path (`nothing_outside_the_engine_names_an_engine_module_path`); log targets and symbol names in strings keep the module's full path under `core`, since a module's path is what the log records, public or not.
- **The prelude holds what a game uses**: what it spawns, queries, implements, stores or must name in a signature, and nothing else, so `use ryo2d::prelude::*` is a game's one import. The engine's loaders (a game writes its own with `AssetLoader`), its systems, its scene manager and renderers, its registration plumbing, its modules (the ECS's are `pub(crate) mod`, since the prelude globs `ecs/mod.rs`, where anything `pub` is exported; new kernel types go through `ecs/kernel.rs`) and the networking's wire messages and dispatch stay out. A family of types a game meets only through calls, such as the UI's builders, is a module of the prelude (`widgets`), so its common names stay out of every game file. Held by `the_prelude_exports_none_of_the_engines_loaders`, `the_prelude_carries_no_networking_wire_or_dispatch_name` and `every_function_and_module_in_the_prelude_is_listed`, whose `LOWER_CASE` list names every function, module, macro and crate the prelude exports: one more is a line there, written on purpose.
- **A public name is the type's own and shadows no common name**: the prelude has no `as` alias, and exports none of `Path`, `Command`, `Trigger`, `Span` or a name of the standard prelude (`the_prelude_exports_every_name_under_its_own_name`, `the_prelude_shadows_no_name_a_game_file_is_likely_to_use`; and no module re-exports a name publicly under another, which a glob would carry into the prelude: `no_module_of_the_engine_re_exports_a_name_publicly_under_another`). bevy_ecs's own names stay as they are.
- **What a prelude signature names is exported**, by the prelude, or by `ryo2d::testing` for what its harness returns (`every_type_a_prelude_signature_names_can_be_named`, with the `nameable` and `testing_names` modules beside it, which write each such type in a function of a game's own).
- **`ryo2d::tooling` is for the engine's own tools and tests**: it holds what something outside `src/` names (the `ryo2d` command, the engine's integration tests and benches, a bundled demo's test) and nothing else (`tooling_holds_only_what_something_outside_the_engine_names`); an item that only the engine uses stays out of it. It promises nothing, and no game, and no skill for building games, names it (`no_game_and_no_skill_for_games_names_tooling`). An item nothing public reaches is reported unused, as a private item is: it is exported through `tooling` if something outside `src/` uses it, made `#[cfg(test)]` if only unit tests of other things use it, conditioned on the feature or target whose build uses it, and deleted otherwise, never quieted with an `allow`. The builds to check are the native development build (with and without `network`, with `profiler`), the release build, the web build (`wasm32-unknown-unknown`, which has no `testing`), the release build of `tests/no_tools.rs` and the workspace: `./dev check` builds each of them (the workspace's test and bench targets apart), and `./dev lint` runs clippy over the workspace, test and bench targets included, and over the engine alone in the native development, web and release builds.
- **Networking is a cargo feature**, `network`, off by default (`matchbox` turns it on; it is never built for the web). With it on, the prelude carries the networking names a game uses; the wire and dispatch internals are not in the prelude either way (with it, the engine's own tests reach them through `ryo2d::tooling::network`, which exists only then). One `cfg` switches it because nothing in the engine names networking outside its module, the module list and the prelude (`networking_is_named_only_in_its_module_the_module_list_and_the_prelude`, `src/core/mod.rs`).
- **The `ryo-api` skill names every export** (`the_api_skill_names_every_prelude_export`): a new prelude name gets an entry, with its signature or fields, in the section for its area, and a name inside a module of the prelude is written with it (`widgets::Button`, beside the `UiContext` method that returns it). The other direction is held by the skills' examples, which compile against the prelude (`tests/skill-examples`), and by the module-path test above.

In engine code:

- Engine code that keeps something built from an asset keys it by `AssetId` (and the store's version), never by a `Handle`: only handles keep assets alive, so a cache holding one keeps what the game let go. A new engine asset type is registered with its loader by its module's `register_assets`, which the engine's set-up (`insert_registry`, `engine/mod.rs`) calls from one list in a fixed order. How to add one: `src/core/asset/AGENTS.md`.
- Rustdoc every public item; it is the API reference.
- No `unwrap()` in library code; return `Result` with the module's error type, which lives in the module.
- **A game's values never panic or hang a public function.** Where a value has a nearest meaning, use it (a frame duration of zero becomes the shortest allowed); where it has none, make something that does nothing (an occluder with too few vertices casts no shadow, a generator given no room returns no points). Either way `warn_once!` naming the function and the value. A function that builds data from raw bytes returns a `Result` (`Image::from_rgba`). Only a mistake in a game's set-up that fails the first time the line runs, whatever the player does, may panic, and it says so under `# Panics`.

## Errors

- **A variant keeps its cause as its source**: an error that was at hand is never flattened into a `String`. `Display` says what failed at its own level and does not repeat its source's text. An asset loader that reports another asset's failure uses `AssetError::decode_caused`, so a game can walk the chain (`AssetError::missing()` finds the file that was not found).
- **Print an error with its causes through `ErrorReport::report()`** (the prelude's trait, on any `std::error::Error`); do not write another copy, and do not build a message from `{error}` where the error can have a source.
- **`Engine::run` returns the first failure and logs it once**; code that ends a run calls `Engine::fail`, which keeps the first failure and logs a later one as a warning. `EngineError`'s `Debug` is its report, so a `main` that returns `EngineResult<()>` prints the chain with no code of its own.
- A parser's error (RON, JSON, XML) may stay a message with its position: its text is the whole story.

## Adding a Component or System

See `ryo-ecs-internals` and `src/core/systems/AGENTS.md`. In short: derive `Component`, export it, write a system over `Query`/`Res`, put it in a set, test it through a `Schedule` with `systems::test_util`.

## Testing

| Layer | Where | Run |
|-------|-------|-----|
| Unit | beside the code (`#[cfg(test)]`) | `cargo test --lib --features network` |
| Integration | `tests/integration/` (target `integration`) | `cargo test --test integration --features network` |
| End-to-end, GPU | `tests/e2e/` with `HeadlessEngine` (target `e2e`) | `cargo test --test e2e --features network`, `./dev.sh test:e2e` |
| Demo tour | every page of every demo, headless | `./dev.sh demos:tour [demo...]` → `target/demo-tour/<demo>/page-N.png` |
| Benchmarks | `benches/` (criterion): `foundation`, `physics`, `text` (the HUD frame, GPU), `ui` (guards: a 200-widget settings screen within 5% of 48.5 µs, its node version unchanged under 15 µs and with its focus moving every frame under 18 µs, a 2,000-node static tree under 100 µs, a 10,000-row virtual list under 50 µs and within 10% of the same at 100 rows, and a 10,000-row node list within the larger of 10% or 10 µs of the closure one; reported: an embedded node tree, the node cache's dirty check, a 1,000-row list, an empty frame; no GPU; `src/core/ui/AGENTS.md`, Benchmarks), `ui_render`, `assets` (a scene's start with `load_now` and with `load`, and a guard on the frame time of large hot reloads), `audio` (guards on 64 voices' main-thread time, 256 virtual loops ranked against 64 heard, `play`, a streamed `play` and reload landings, in an audio world; 1,024 virtual loops printed beside them), `tilemap` (GPU: guards on a static 1024 x 1024 map's frame, a one-tile edit's chunk, loop and occluder rebuilds, and a 256 x 256 map's load and landing; the record is `docs/backlog/tilemap.md`) | `cargo bench --bench ui` |

- Rendering regressions: write the failing pixel assertion in `tests/e2e/` first (see `src/core/testing/AGENTS.md`).
- UI behaviour: unit tests drive frames with `ui::test_util::UiDriver` (a `UiHarness` plus keys, pad buttons, held directions and scenes); games use the public `ryo2d::testing::UiHarness`.
- Node tree caching: the on/off oracle (`src/core/ui/nodes/oracle_tests.rs`) is the test of record. A change to what a node's build reads or does needs a scenario there that fails without it (`src/core/ui/AGENTS.md`, Cached node trees).
- The engine alone builds without networking (the `network` feature): `--features network` runs its tests too, as the `./dev.sh test:*` commands do. A workspace command needs nothing, as the networking demo and `leap-king` turn it on.
- `cargo test` takes one name filter; several go after `--`: `cargo test --lib -- core::scene core::audio`.
- Verify a rendering change from captures, not guesses: `RYO_CAPTURE_FRAMES=<n> RYO_CAPTURE_EXIT=1 RYO_CAPTURE_DIR=<abs dir>`, plus `RYO_HEADLESS=1` (no window) and `RYO_INPUT="60:Digit2 120:ArrowRight"` to reach pages behind keys (`ryo-cli`).

## Dev Scripts

```bash
./dev.sh check            # engine + every example
./dev.sh lint             # clippy, tests included
./dev.sh test             # every test in the workspace (test:unit, test:integration, test:e2e; test:all adds the release build without tools)
./dev.sh <example>        # run an example (-d dev mode, -p profiler, -r release)
./dev.sh demos:tour       # capture every demo page
./dev.sh coverage         # coverage reports
```

`./dev.ps1` is the Windows twin. `./dev.sh test` runs every test in the workspace, the e2e suite included; the ignored tests (timings and clipboard) are in no command and run by hand, by name (`cargo test -p ryo2d --lib --release -- --ignored <name>`). Before finishing: `cargo check`, `cargo clippy` and `./dev.sh test`.

## Developer Tools: the `dev_tools` Condition

The developer tools (the console, the dev windows, the debug keys and overlays, the log's ring) are in a build only under the cfg `dev_tools`, which `src/build.rs` sets when debug assertions are on or the `dev-tools` feature is (`ryo2d build --dev-tools`; the `profiler` feature brings it too). `ryo2d::DEV_TOOLS` reads it. A game built with plain `ryo2d build` holds none of their code or strings.

- Gate a tool with `#[cfg(dev_tools)]` on items and fields, never `if cfg!(..)` around live code. Where both builds call into a tool, write a pair of small `cfg`ed functions (`Engine::console_rect`, `console_cursor`). Game-facing calls (`ctx.console()`, `ConsoleCommand`, `CommandSpec`, the builder's console calls, the log macros) exist in both builds and do nothing without the tools.
- `[debug]` switches resolve off in a build without the tools, whatever the project or the builder set (`DebugConfig::switch_tools_off`; `src/core/config/AGENTS.md`).
- The engine's tests also run in a release build, without the tools (`cargo test --release -p ryo2d`): a test of a tool is gated `#[cfg(dev_tools)]`. `cargo test --release --test no_tools` runs `tests/no_tools.rs`, what a shipped build leaves out (empty in a development run), and `cargo check -p ryo2d --lib --release` and `cargo check -p console-demo --release` keep that build warning-free. Details: `src/core/AGENTS.md`, A build without the tools.

## Logging

- Engine code logs with `log::trace!` to `log::error!` (the `log` crate; the target is the module path, so engine records are under `ryo2d::`). No `println!` or `eprintln!` in engine library code outside `crates/ryo2d-cli/`, `src/core/network/` and the logging module's own stderr output.
- A log call must not format before its level is known (`log`'s macros check first), and an output never holds a lock another output waits on.
- Games log with the prelude's `info!` and the rest, under `game::`; a crate calling `log` directly is a library to the log (default level `warn`).
- **A thread the engine spawns** runs its body through `logging::scoped(..)`, read on the spawning thread, so its records carry its engine's log scope and reach that engine's console and a test's capture; a new spawn site must do the same (`src/core/logging/AGENTS.md`, Scopes and the frame).
- **Tests** open `capture_log()` before building any engine, world or asset server, and assert on it; they never read stderr and never lower a level default (raising one only under the levels guard).

## Profiling

- `profile_scope!("name")` / `profile_function!()` (`profiler.rs`, `use crate::profile_scope;` inside the engine); no-ops without the `profiler` feature, and recorded only while scopes are on (the profiler window open, or `[debug] enable_profiler`).
- The engine's scopes are named `cpu:…` or `gpu:…` (the prefix colours the bar): `cpu:update`, `cpu:physics`, `cpu:particles`, `cpu:render`, `cpu:render:particles`, `cpu:render:submit`, `cpu:atlas:spread texture`, `cpu:atlas:spread first band`, `gpu:present`, `cpu:scene_push`, `cpu:scene_switch`; add scopes inside systems that may be slow.
- `windows/profiler_window.rs` is a separate CPU-drawn flamegraph window (a puffin sink, throttled to 10 FPS, bars fade instead of flickering); it turns scopes on while open. Run with `./dev.sh <example> -p` or `ryo2d dev --profiler`, which build with `--features ryo2d/profiler` (no game feature needed). More in `ryo-profiler`.

## Documentation Homes

| What | Where |
|------|-------|
| API | Rustdoc on public items |
| Using the engine | Skills in `.claude/skills/` (the one copy: the CLI embeds every `<name>/SKILL.md` there at build time) |
| Module conventions and decisions | The nearest `AGENTS.md` |
| The big picture | `docs/architecture/` |
| Designs and their reasons | `docs/specs/` |

## Demos

Feature demos share one shell (keys, settings panel, layout) through `examples/demo-kit`; see `examples/demos/AGENTS.md`.
