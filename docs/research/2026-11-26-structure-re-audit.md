# Structure re-audit (2026-11-26)

A re-audit of the engine's structure at main 2c996753, made for `docs/specs/2026-11-26-structure-design.md`. Four read-only reviews each took one area; their headline claims were then checked by hand against the code (the dropped `Transition::None` change, `Engine::run` returning `Ok(())` after a failure, the `Animator` loop, the silent `Workspace::discover().ok()`, the missing `FixedSet::Skeletons`, the unused `EngineConfig.physics`, the public `core`, the unused `half` and `bitflags`, what `./dev test` runs, the leftover files). The rest is as the reviews reported it: a line marked VERIFIED was read in the code by its review, one marked SUSPECTED was inferred. The reviews' counting scripts were throwaway and are not kept.

Corrections made after the reviews:

- `./dev test:all` skips 14 of the 17 top-level test targets, not 17: it runs `integration`, `e2e` and, in release, `no_tools`. It also skips the doc tests, the skill examples and the other crates.
- There are four chain printers besides `AssetError::report`, not three: `settings/persist.rs`, `shaders/custom.rs`, an inline walk in `settings/sections.rs`, and `CliError::report` in `crates/ryo2d-cli/src/error.rs`.
- `AnimatedSprite` (`graphics/image.rs`) does blit on the CPU; it is used by nothing, and the design removes it.

Line numbers are as of 2c996753 and drift as the work lands: check a finding against the code before acting on it.


---

## The scene context, the scene trait, `Engine` and the frame

Scope: `src/core/scene/{context,manager,mod,cleanup}.rs`, `src/core/engine/{mod,frame,window,extract,rumble,slow_frame}.rs`, `src/core/schedule.rs`, `src/core/window.rs`, `src/core/cursor.rs`, `src/core/AGENTS.md` (the scene, cursor and builds-without-tools notes), plus a look at `src/core/ecs/AGENTS.md`, `src/core/config/AGENTS.md`, `.claude/skills/ryo-game-dev`, `ryo-engine-dev`, `ryo-api` where they record decisions in scope. Read only; no cargo.

VERIFIED = I read the code and it is as stated. SUSPECTED = inferred, not traced to the end.

### What the 2026-10-11 audit said, and what is true now

| Audit claim | Now |
|---|---|
| `SceneContext` has 14 public `&mut` fields, including renderer internals (`lighting`, `raycast`, `device`, `queue`) | Fixed. 3 public fields (`world`, `time`, `input`) and 3 private ones (`context.rs:41-48`). No device, queue or renderer. VERIFIED |
| About 40 methods mixing cursors, window requests, knockback, console | Now 64 `pub fn` (`grep -c`), but most are thin views or shorthands. Knockback and squash are gone from it. Still mixed: see Finding 2. VERIFIED |
| Built by hand in three places | Fixed. Built in one place: `SceneSlot::call` -> `SceneContext::scoped_parts` (`manager.rs:61-79`, `context.rs:71-92`). `SceneContext::scoped` (`context.rs:55-68`) is `#[cfg(test)]` only. VERIFIED |
| `render_ui` gets only `UiContext`, and its `SceneAction` is deferred | Fixed. `Scene::ui(&mut self, ui: &mut UiContext, ctx: &mut SceneContext) -> SceneAction` (`mod.rs:377`). The action applies at once, before the fixed steps, and the UI pass runs again once if the top scene changed (`frame.rs:596-625`). VERIFIED |
| `Engine` has ~90 fields and takes its renderers out of `Option`s every frame | Still true, and bigger: 106 declared fields (`mod.rs:204-422`), with the same take-and-put-back of 5 renderers (`extract.rs:76-84`, put back at `705-709`). VERIFIED |

### Findings, most costly first

#### 1. `Engine` is still a 106-field struct, and `draw_frame` is a 657-line function (maintainer cost: high). VERIFIED. Size L (split into M pieces)

- **Field count.** 106 declared fields (`mod.rs:205-421`). 15 of them are behind a hard `#[cfg]`, so a native dev build without the profiler has 100.
- **Fields grouped by concern** (all 106 accounted for):
  - **Core (5):** `config`, `window`, `renderer`, `world`, `schedules`
  - **GPU renderers, `Option`s taken each frame (4):** `sprite_gpu`, `batch`, `ui_renderer`, `lighting`
  - **Draw caches and scratch buffers (18):** `camera_uniforms`, `camera_draws`, `camera_globals`, `lights`, `light_query`, `occluder_query`, `parallax`, `poly_points`, `targetless_cameras`, `warned_targetless`, `draw_list`, `batch_collector`, `image_events`, `freed_images`, `changed_images`, `shader_events`, `freed_shaders`, `missing_image`
  - **Drawers (3):** `entity_drawer`, `tile_drawer`, `particle_drawer`
  - **Text (3):** `text`, `glyph_raster`, `text_warned`
  - **UI pass state (19):** `ui_commands`, `ui_images`, `ui_space`, `ui_retain`, `ui_draw_count`, `ui_mouse_capture`, `ui_binding_capture`, `prompts`, `prompt_icons`, `ui_memory`, `ui_rebuilds`, `ui_layout`, `ui_sources`, `theme_generation`, `sounds_generation`, `ui_sounds`, `sounds_played`, `ui_pass_index`, `ui_pass_log`
  - **Cursor (5):** `cursor_resolver`, `cursor_refresh`, `custom_cursor_cache`, `cursor_locked`, `console_cursor`
  - **Diagnostics and timing (12):** `frame_timings`, `ui_pass_time`, `entity_draw_time`, `batch_prepare_time`, `tools_time`, `smoothed_timings`, `overlay_mode`, `debug_stats`, `smoothed_stats`, `debug_keys_enabled`, `last_fps_log`, `slow_frame`
  - **Dev windows (6):** `profiler_window`, `logger_window`, `profiler_window_focused`, `logger_window_focused`, `pending_open_profiler`, `pending_open_logger`
  - **Window state (11):** `game_window_focused`, `pending_toggle_borderless`, `window_occluded`, `surface_needs_reconfigure`, `scale_factor`, `last_window_size`, `minimized`, `vsync`, `pending_vsync`, `skip_present`, `startup_error`
  - **Pads (3):** `gilrs`, `rumble`, `rumble_paused`
  - **Capture, scripting and headless (7):** `capture`, `input_script`, `headless`, `offscreen_run`, `offscreen_refused`, `offscreen_pace`, `memory_saves`
  - **Bookkeeping and identity (10):** `frames_run`, `last_scene_entries`, `applied_settings`, `log_folder`, `log_scope`, `game_name`, `game_version`, `store_name`, `proxy`, `startup`
- **`.take()` calls in `engine/*.rs`.** Only the five renderer takes are the borrow-checker workaround the audit complained about:
  - `extract.rs:77-80, 84`: `renderer`, `sprite_gpu`, `batch`, `ui_renderer`, `lighting` are taken for `draw_frame` and put back at `705-709`.
  - Every other take consumes a one-shot value, which is fine: `mod.rs:1022` (`startup_error`), `frame.rs:434,443` (closing a dev window), `frame.rs:1216` (`PendingTickCheck`), `window.rs:415` (`pending_vsync`), `window.rs:854` (the web start-up gate), `window.rs:1122-1123` (the cursor request), `rumble.rs:122`, `slow_frame.rs:32,41`. `frame.rs:2312, 2530` are in tests.
- **Latent hazard in the take.** `extract.rs:76-83` takes all four with `let (Some..,Some..,Some..,Some..) = (take(), take(), take(), take()) else { return Skipped }`. If any one is `None`, the others are already taken and are dropped for good. `init_gpu` sets all five together (`mod.rs:1617-1621`), so this cannot happen today. It is still an invariant that nothing enforces.
- **`draw_frame` (`extract.rs:69-725`, 657 lines) does about 12 jobs in one body:**
  - GPU sync of images, shaders and fonts
  - `Scene::render`
  - lights and the lighting settings
  - camera planning and uniforms
  - particles, parallax, tile layers, world text
  - trails, lines and debug shapes
  - shadow planning
  - the UI-retain decision and the UI build
  - the pipeline render
  - outcome mapping and timings

  This is the audit's "one function does several jobs" complaint, and it is still there.
- **The UI pass is the largest single concern on `Engine`.** It has 19 fields and lives in `frame.rs:587-1067` (`ui_pass`, `resolve_pointer`, `resolve_navigation`, `refresh_ui_theme`, `load_ui_sounds`, `play_ui_sounds`, `refresh_prompts`, `draw_ui` at 213 lines). The UI module notes (rule 6) deliberately keep this state out of the world, so the fix is a sub-struct, not resources.
- **Fix:**
  1. A `GpuState { renderer, sprites, batch, ui, lighting }` held in one `Option`, borrowed field by field inside `draw_frame` instead of taken.
  2. A `UiRuntime` sub-struct that owns the 19 UI fields, with `draw_ui` and its helpers moved into it (or into `ui/`).
  3. `draw_frame` split into named stage functions over a frame-scratch struct (`sync_gpu_assets`, `collect_lights`, `collect_world`, `collect_ui`, `render`).
- **Blast radius:** the tests reach into fields directly: `engine.engine.{lighting 8, sprite_gpu 7, draw_list 7, batch 6, ...}` in `src/core/testing/` and `tests/`.

#### 2. `SceneContext`: coherent views next to loose method families, and many two-ways (game-author cost: medium). VERIFIED. Size M

**Methods by group** (64 `pub fn`), with call sites in `examples/` (`grep -rE "ctx\.<m>("`; examples always name it `ctx`):

| Group | Methods (example calls) | Already a view? |
|---|---|---|
| Views | `assets` 256, `maps` 77, `audio` 53, `camera` 43, `settings` 17, `saves` 12, `particles` 6, `console` 2 | Yes. Coherent (`AssetsView`, `MapsView`, `AudioView`, `CameraMut`, `Mut<Settings>`, `SavesView`, `ParticlesView`, `ConsoleScope`) |
| Systems and messages | `messages` 39, `ui_events` 8, `add_systems` **0**, `write_message` 0 | Scene-slot state. Belongs on the context |
| Resource shorthands | `resource` 3, `insert_resource` 1, `resource_mut` 0, `resource_or_default` 0 | Duplicates of `ctx.world.*`, which the examples use instead (`ctx.world.insert_resource` 6, `ctx.world.resource` 5) |
| Resource accessors | `debug_draw` 22, `effects` 11, `fonts` 9, `actions` 8, `lighting` 7, `look` 4, `ui_theme` 4, `physics` 2, `follow_ui_theme` 1, `physics_mut` 0, `render_pipeline` 0, `render_targets` 0, `window` 0, `cursor` 0 | Each is `world.resource_mut::<X>()` (one exception: `fonts`, see below) |
| UI nodes (11) | `spawn_ui` 12, `ui_template` 14, `find_ui_in` 16, `ui_set` 15, `spawn_ui_in` 6, `find_ui` 3, `spawn_ui_file` 1, `update_ui` 1, `focus_ui` 1, `ui_get` 1, `ui_id` 0 | **Loose.** 70 calls |
| UI lists (6) | `ui_list_focus` 2, `ui_list_scroll_to` 1, `ui_list_index` 1, `ui_list_count` 0, `ui_list_refresh` 0, `ui_list_refresh_row` 0 | **Loose.** 4 calls |
| Hierarchy | `spawn_child` 16, `skip_interpolation` 4 | Duplicates of `WorldExt` methods on `ctx.world` |
| Screen and window | `screen_size` 30, `screen_width` 3, `screen_height` 3, `request_ui_scale` 3, `scale_factor` 1, `display_mode` 0 | **Loose**, next to `window()`. 40 calls |
| Cursor (9 plus `cursor()`) | `set_cursor` 4, `set_cursor_visible` 4, `set_cursor_confined` 2, `cursor_confinement_supported` 1, `set_custom_cursor_centered` 1, `show_cursor` 0, `hide_cursor` 0, `set_cursor_locked` 0, `set_custom_cursor` 0 | **Loose**, next to `cursor()`. 12 calls |

Other example uses: `ctx.world` 701 (`get_mut` 268, `get` 147, `spawn` 94, `despawn` 59), `ctx.input` 255, `ctx.time` 17.

**Two ways to do one thing** (`context.rs` lines):
- `ctx.resource/resource_mut/insert_resource` (247-262) vs `ctx.world.get_resource/...`
- `ctx.spawn_child` / `skip_interpolation` (604-611) vs the same `WorldExt` methods on `ctx.world`
- `ctx.actions()` (266) vs `ctx.input.actions_mut()`
- `ctx.window().ui_scale = Some(..)` (351) vs `ctx.request_ui_scale(..)` (662)
- `ctx.cursor().cursor = ..` (356) vs `ctx.set_cursor(..)` (669)
- `show_cursor` / `hide_cursor` vs `set_cursor_visible`
- `ctx.display_mode()` (651, reads `WindowInfo`) vs `ctx.settings().display_mode()` (reads `Settings`): two owners, see Finding 5
- `screen_size` / `screen_width` / `screen_height` (622-633): three readers of one value
- `physics()` / `physics_mut()` (276-283)
- `spawn_ui_file` vs `assets().load_now::<UiFile>()` + `root` + `spawn_ui`

**Hidden traps:**
- `ctx.fonts()` runs `fonts_follow_assets` before returning `Mut<Fonts>` (330-334). `ctx.resource_mut::<Fonts>()` and `ResMut<Fonts>` do not, so a font just added is missing there. Two ways that behave differently.
- `ctx.ui_events()` and `ctx.messages::<UiEvent>()` share one cursor ("read one or the other", 230-237). Using both silently loses events.

**Renderer internals?**
- No. `render_pipeline()` (custom passes), `render_targets()` (render to texture) and `fonts()` (render modes, roles) are documented game features (`ryo-renderer`, `ryo-api`, `ryo-text` skills).
- In examples: `fonts` 9 calls in 6 files (the five games' `look.rs` and the text demo); `render_pipeline` 0; `render_targets` 0. Moving the last two behind a `ctx.render()` view would break no example.
- The one real internal in reach is `Gpu` (the wgpu device and queue) in the prelude (`lib.rs:146`). It has 0 example uses; see Finding 12.

**Smaller points:**
- `ctx.saves(&self)` takes `&self` where every other view takes `&mut self` (143).
- The `ui_id` doc points at a `ctx.ui()` that does not exist (474).
- `add_systems` has 0 example call sites. The feature the audit asked for exists and is tested, but no demo or game shows it.

**Fix:**
- Add `ctx.ui_nodes()` (spawn, find, set/get, focus, update, template, `list(..)`), a `ctx.screen()` view (size, scale factor, display mode, UI scale request) and a `ctx.cursor()` view (style, visible, confine, lock, custom).
- Drop `window()`, the `resource*` shorthands, `spawn_child`, `skip_interpolation` and `physics_mut`. Keep `messages`, `add_systems` and the existing views.
- Blast radius about 126 example call sites (74 UI, 40 screen, 12 cursor), plus skills and doc tests.

#### 3. A transition-less `*With` action drops the scene silently (game-author cost: high per hit, rare). VERIFIED. Size S

- `SceneManager::start_transition` returns early on `Transition::None` (`manager.rs:461-464`), and `handle_action` routes every `*With` variant there (`437-456`).
- So `SwitchWith(scene, Transition::None)` (also `PushWith`, `ResetWith`, `PopWith`, `PopReturnWith`) does nothing: no switch, no warning.
- A game that picks its transition at run time (a "reduce motion" setting giving `Transition::None` or `Transition::default()`) loses its scene change.
- No test covers it (`grep "With(.*Transition::None"`: nothing).
- **Fix:** in `handle_action`, map a `None` transition to the immediate action.

#### 4. `Time` and `Input` are taken out of the world for every scene callback (game-author cost: medium; a documented trap). VERIFIED. Size M, if changed at all

- `scoped_parts` nests `world.resource_scope` for `Time` and `Input` (`context.rs:79-80`).
- The notes record the consequence: `ctx.world.resource::<Time>()` panics inside a callback, and a system run on `ctx.world` that takes `Res<Time>` fails (`ecs/AGENTS.md:47`, `ryo-game-dev` SKILL:145, `ryo-api` SKILL:403).
- I found no engine code that trips over it:
  - Everything reachable from a callback that reads them uses `get_resource` or `Option<Res<..>>` (`audio/system.rs:22`, `skeleton/system.rs:83`, `gameplay/zones.rs:281`, `platformer.rs:328`, `frame.rs:1133`).
  - UI node observers are delivered outside the scoped context (`manager.rs:569-577`).
  - No example or optional crate reads `<Time>` or `<Input>` from the world (`grep` of `examples/` and `crates/`: nothing).
- **The cost falls on game code:** any `fn helper(world: &mut World)` shared between systems and scenes (the optional crates' style) panics when called from a scene with a world read of `Time` or `Input`.
- It is a deliberate decision, made so `ctx.input` and `ctx.world` borrow apart.
- **Possible fix:** leave both in the world and give `ctx.input()` / `ctx.time()` accessors. That touches 272 example field uses, mechanically, and loses the split borrow (`let input = ctx.input(); ctx.world.spawn(..)` would no longer compile). Weigh it in the design. Keeping it as is, with the documented rule, is defensible.

#### 5. Live window and debug state has two to four owners, and `EngineConfig` doubles as live state (maintainer cost: medium). VERIFIED. Size M

| State | Copies |
|---|---|
| Display mode | `config.display_mode`, `WindowInfo.display_mode`, `Settings`, `applied_settings.values.display_mode`. Synced by `set_display_mode` (`window.rs:495-505`) and `follow_os_window` (`475-492`) |
| Scale factor | `Engine.scale_factor`, `WindowInfo.scale_factor`, `Input`'s factor. Set in two places, `mod.rs:1597-1602` and `window.rs:982-987` |
| Show FPS | `Settings`, `applied_settings`, `config.debug.show_fps`, and the derived `overlay_mode` (`frame.rs:236-245`). The console's `EngineHooks` writes `config.debug` and `overlay` directly (`frame.rs:553-560`), and F-keys toggle `config.debug.show_colliders` (`frame.rs:420`) |
| Vsync | `Settings`, `applied_settings`, `Engine.vsync`, `pending_vsync` |
| UI scale | `config.ui_scale` (written at run time, `window.rs:397`) and `WindowRequest.ui_scale`. The game cannot read the scale in effect |

- `EngineConfig` is resolved at build time, then mutated at run time (`window.rs:397, 496`; `frame.rs:241, 420`). It is both the build record and live state.
- `EngineConfig.physics` is dead: it is always the default (`mod.rs:127`) and inserted at `523`. Games set physics with `EngineBuilder::insert_resource(PhysicsConfig)` (`ryo-physics` SKILL:342), which wins only because `pending_resources` run after `init_world_resources` (`mod.rs:830`). That order is undocumented.
- **Fix:**
  - Freeze `EngineConfig` after build.
  - Make `WindowInfo` the single owner of live window facts (add the UI scale), with the engine reading it rather than keeping copies.
  - Make the debug switches a resource (or one `Diagnostics` sub-struct) that the console, F-keys and overlays all go through.
  - Remove `EngineConfig.physics`.

#### 6. Scene ownership and scene-action application are threaded by hand in several places (maintainer cost: medium). VERIFIED. Size S for actions, M for scopes

- **Three ambient "current scene" scopes.**
  - `audio::in_scene`, `particles::in_scene` and `skeleton::in_scene` each set and restore a scope field on their own resource around every scene call (`manager.rs:172-176`; `audio/engine.rs:5701`, `particles/scope.rs:12`, `skeleton/scope.rs:95`).
  - The same three appear again in `release_scope` (`150-158`, plus the console's `clear_scope`) and `sync_audio_holds` (`737-746`).
  - A fourth scene-owned subsystem means editing the manager in three places.
  - Each call also takes `get_resource_mut` on all three resources, so they read as changed every frame (SUSPECTED to matter only to change detection on those resources).
- **Action application is repeated four times.** "Apply an action, `sync_pauses`, insert `QuitRequested` if it ended" appears in:
  - `ui_pass` (`frame.rs:604-613`)
  - `scene_update_system` (`1256-1264`)
  - `scene_transition_system` (`1269-1281`)
  - the console's `apply` (`console/dispatch.rs:145-160`)

  The "a transition blocks scene changes" rule is likewise written three ways: `manager.rs:396-398` (update skipped), `585-587` (`ui_pass`), and `dispatch.rs:153`.
- **`PhysicsPaused` depends on the caller.** `push`, `pop` and `switch` update the audio, particle and skeleton holds themselves (`sync_audio_holds`) but not `PhysicsPaused`. Every caller must remember `sync_pauses`. All current callers do.
- **Fix:**
  - Give `SceneManager` one `apply(action, world) -> Applied { Done, Quit, Waiting }` that syncs pauses itself.
  - Replace the three ambient scopes with one `CurrentScene` scope and a small trait or registry for "scene exited" and "scenes held" that subsystems register into.

#### 7. Configuration layering is uneven, and a setting is declared in many places (maintainer and game-author cost: low-medium). VERIFIED. Size M

- **Two kinds of builder call.**
  - Some write `self.config` and are never layered over Ryo.toml: `target_fps` (1806), `fixed_hz` (1852), `resizable` (1885), `ui_scale` (1904), `particle_budget` (1914), `ui_cache` / `ui_fragments` / `ui_retain` (1922-1944), `ui_resolution` (1949).
  - Others write `overrides` and are layered: title, resolution, pixel art, window size, display mode, vsync, shadow quality, the `show_*` switches, background FPS and rendering, icon, Tiled project.
  - Example: Ryo.toml has `system.target_background_fps` (`project_table.rs`) but no foreground `target_fps`.
- **Adding a setting takes edits in several places:**
  - the table line
  - a `ResolvedSettings` field
  - a `BuilderOverrides` field
  - the copy in `resolve_in` (`mod.rs:2415-2425`)
  - `WorkspaceConfig::apply_project` (`config/AGENTS.md:44`)
  - and usually an `EngineConfig` field and an `EngineValues` / `Settings` field when the player can change it

  These are three overlapping structs (`EngineConfig`, `ResolvedSettings`, `BuilderOverrides`). The macro table (`project_settings!`) is good; the copying around it is the cost.
- **Fix:** make every builder call an override in one table-driven struct, so a setting is declared once and `EngineConfig` is derived from it.

#### 8. The scene-schedule check does not know `FixedSet::Skeletons` (game-author cost: low). VERIFIED. Size S

- `engine_sets()` (`schedule.rs:333-352`) lists 9 of the 10 `FixedSet`s and omits `Skeletons`. `holds` (`356-373`) omits it too.
- So a scene system `.after(FixedSet::Skeletons)` or `.in_set(FixedSet::Skeletons)` is accepted silently, and has no effect, because the scene's schedule has no such set. The same placement against `Particles` is refused with `EngineSet`.
- Exactly what the module notes promise not to do ("refused rather than silently ignored", `ecs/AGENTS.md:41`).
- **Fix:** add the entry and a test, or derive the list from the enum.

#### 9. The order of builder systems against scene systems inside `FixedSet::Game` is not written down (cost: low). SUSPECTED. Size S

- `scene_fixed_systems` (`mod.rs:572-575`) and a builder call's default group (`schedule.rs:221-227`) are both placed in `FixedSet::Game` with no order between them. The same holds for `UpdateSet::Game`.
- With the single-threaded executor the order is fixed for a given registration, but no note says which runs first.
- **Fix:** order them explicitly (for example, scene systems before builder `Game` systems) and say so.

#### 10. Scene hook asymmetries (game-author cost: low). VERIFIED. Size S-M

- `on_enter`, `on_exit`, `on_pause` and `on_resume` return `()` (`mod.rs:333-348`); only `update` and `ui` return a `SceneAction`.
  - A splash that decides in `on_enter` to skip, or a scene that wants to pop again in `on_resume` after a `PopReturn`, must set a flag and return the action from its next `ui` or `update`.
  - Not wrong, but `on_enter` and `on_resume` returning `SceneAction` would cost little (the manager would apply it after the enter or resume).
- `render(&mut self, gpu: &mut GpuRenderContext)` gets no `SceneContext`, only `gpu.world` read-only (`gpu_context.rs:36`). That is reasonable for a draw hook. 3 example uses.
- `update` is fixed-step only. Per-frame scene logic means `ui` or `add_systems(Phase::Update, ..)`. That is deliberate (`src/core/AGENTS.md`, Time).
- Nothing is lost: `update` and `ui` actions apply; a lower scene's action is dropped with a once-only warning (`manager.rs:47-57`); a scene change during a transition is ignored (only `Quit`), as documented.

#### 11. Panics reachable from game code or a missing resource (cost: low-medium). VERIFIED. Size S

There is no `unwrap()`, `panic!`, `assert!` or `unreachable!` in the non-test code of these files. What can panic:

- **`mod.rs:2334`**, `.expect("EngineBuilder requires a scene - call .start_scene() before .build()")`. **Reachable from game code** (a builder without a scene). Fix: take the scene in `EngineBuilder::new(scene)` / `build(scene)`, or return a `Result`.
- **`frame.rs:1249`**, `with_host`'s `.expect("SceneHost is inserted at engine start and only taken by these systems")`. A programming invariant. No game code can call `with_host` re-entrantly; the console uses `remove_non_send` with a fallback (`console/dispatch.rs:119, 145`).
- **`manager.rs:392`**, `world.resource::<Time>()` in `SceneManager::update`. An invariant: it is called outside any scoped context.
- **`world.resource::<X>()` / `resource_mut::<X>()` throughout the frame**: `frame.rs` ~40 sites (`Time`, `Input`, `UiTheme`, `WindowRequest`), `extract.rs:65, 121, 159-168, 469, 655-656` (`DebugDraw`, `Time`, `LightingSettings`, `EffectsManager`, `Look`), `window.rs:406, 497, 983, 1113, 1117` (`WindowRequest`, `WindowInfo`, `CursorRequest`), and the context accessors `context.rs:178, 272, 277, 282, 287, 293, 299, 323, 340, 352, 357`.
  - These panic **if a game removes an engine resource** with `ctx.world.remove_resource::<EffectsManager>()` or similar. That is a user mistake, but nothing prevents it.
  - The policy is inconsistent: `extract.rs` tolerates a removed `Fonts` and text resources ("none if the game removed `Fonts`"), and `screen_size` / `scale_factor` fall back to 1x1 / 1.0 (`context.rs:635-648`), while everything else panics.
  - Fix: pick one rule. Either engine resources cannot be removed (documented, and checked once a frame with one clear error), or every engine read tolerates absence.
- `save_versions` and `game_settings_versioned` panic at the call on gapped versions. Documented under `# Panics`; fine.

GPU, window and asset absence do not panic here:
- No renderer yields `Skipped` (`extract.rs:76-83`, `frame.rs:856`).
- A GPU fault yields `FrameOutcome::Fatal` (`frame.rs:80-83`).
- A startup GPU error returns from `run` (`mod.rs:1022`).
- An unloaded custom cursor image is ignored (`context.rs:709-714`).

#### 12. Small structural leftovers (cost: low). VERIFIED. Size S each

- `WindowRequest` is a public resource with one public field and three `pub(crate)` ones (`window.rs:12-22`). `ctx.window()` has 0 example uses. Make it crate-internal and keep `request_ui_scale`.
- `CursorHotspot` (`cursor.rs:126-135`) is a public enum used nowhere (not in the prelude, 0 references). `CursorRequest` and its `CustomCursorData` have public fields, so a game can forge a cursor id.
- `Gpu` (the wgpu device and queue) is in the prelude (`lib.rs:146`) with 0 example uses.
- `SceneManager` (with `pub fn push/pop/switch(.., world)`) and `EngineConfig` (all-public fields) are reachable as `ryo2d::core::scene::SceneManager` and `ryo2d::core::engine::EngineConfig` because `pub mod core`. Not in the prelude; could be `pub(crate)`.
- The F5 borderless toggle (`window.rs:1139-1159`) re-implements part of `apply_display_mode` (`446-472`). Two paths change the display mode.
- Window requests are applied by two different functions: `about_to_wait` for windows (`window.rs:1111-1133`) and `apply_headless_requests` for headless runs (`405-411`). Headless never drains `CursorRequest` (harmless).

### Q5: how the big files are organised

| File | Lines | Code / tests | Biggest functions | Jobs in the file |
|---|---|---|---|---|
| `engine/frame.rs` | 3,303 | 1,293 / 2,010 (`#[cfg(test)]` at 1294 and 3278) | `draw_ui` 213 (855), `handle_tool_keys` 86 (384), `frame_in_scope` 82 (79), `apply_settings` 68 (179), `console_tick` 53 (493), `poll_gamepads` 53 (311) | the loop, settings apply and save, rumble, gilrs polling, debug and tool keys, console tick and lines, the UI pass (587-1067, about 480 lines), pacing, and the engine's own systems (clock, input, messages, asset pump, effects, tick checks, scene systems). Several jobs, the UI pass the largest |
| `engine/mod.rs` | 2,785 | 2,777 / 8 (tests are four sibling files: `tests.rs` 3,365, `saves_tests.rs` 234, `ui_image_tests.rs` 325, `ui_theme_tests.rs` 211 = 4,135) | `Engine::new` 326 (647; about 125 of it is the struct literal), `resolve_in` 137 (2323), `register_engine_systems` 113 (532), `read_settings_file` 69, `init_gpu` 53 | the struct, `EngineConfig`, world init, system registration, run and offscreen run, 51 `pub(crate)`/`pub(super)` accessors (mostly for `HeadlessEngine` and tests), and `EngineBuilder` with resolution (1735-2565, about 830 lines, half of it docs) |
| `scene/manager.rs` | 2,899 | 754 / 2,145 | `update_transition` 54, `handle_action` 46, `ui_pass` 41 | Healthy: one job (the stack), small functions, heavily tested |
| `engine/extract.rs` | 1,092 | 856 / 236 | **`draw_frame` 657** | Finding 1 |
| `engine/window.rs` | 1,310 | 1,173 / 137 | `window_event` 175, `resumed` 103, `about_to_wait` 80 | The winit handler, dev windows, display mode, cursor application |
| `schedule.rs` | 740 | 493 / 247 | `add_systems` (scene) 67, `places_itself` 35 | Fine apart from Finding 8 |
| `cursor.rs` | 524 | 264 / 260 | small | Fine |

**Is the frame's order stated in one readable place?** Yes, mostly.
- `Engine::frame_in_scope` (`frame.rs:79-160`) reads top to bottom: fault check, input script, gamepads, `First`, debug keys, `PreUpdate`, console, UI pass, fixed loop, `end_fixed_steps`, settings apply and save, quit, `Update`, `PostUpdate`, rumble, present, `Last`, tick clamp, `after_frame` script, frame cost.
- The order of systems within phases is in `register_engine_systems` (`mod.rs:532-644`), and the whole tree is drawn in `ryo-engine-dev` SKILL "The Frame".
- What is not in that one place: the post-frame window work (`after_frame` and `about_to_wait` in `window.rs`, which apply window and cursor requests and the F5 toggle) and the headless counterpart.

### Q6: `EngineBuilder`

Public methods (40):
- `new`, `title`, `resolution`, `target_fps`, `background_fps`, `background_rendering`, `vsync`, `shadow_quality`, `fixed_hz`, `pixel_art`, `window_size`, `resizable`, `display_mode`, `ui_scale`
- `particle_budget`, `ui_cache`, `ui_fragments`, `ui_retain`, `ui_resolution`, `icon`, `show_colliders`, `show_fps`, `show_velocities`, `show_origins`, `with_user_preferences`, `ui_theme`
- `insert_resource`, `add_systems`, `add_message`, `asset_loader`, `tiled_project`, `asset_source`, `hot_reload`, `save_versions`, `game_settings`, `game_settings_versioned`, `memory_saves`, `project`
- `start_scene`, `console_command`, `remove_console_command`, `build`

Duplication and must-set-twice:
- `pixel_art(w, h)` also sets the resolution (fine).
- `ui_theme(theme)` is `insert_resource(UiTheme::new(theme))` (fine).
- The display mode, window size, vsync and show FPS defaults come from builder or Ryo.toml, and are then overridden by the player's `system.json` under `with_user_preferences`. Correct and documented.
- Physics config has no builder call and goes through `insert_resource`, while `EngineConfig.physics` sits unused (Finding 5).
- Nothing must be set in two places by a game. The duplication is internal (Finding 7).

### Q3: construction and the `resource_scope` nesting

One construction site (`manager.rs:75`), reached from `enter_top`, `push` / `pop` / `switch` / `clear` (`on_pause`, `on_exit`, `on_resume`), `update`, `ui_pass`, and the console's `call_scope` (`manager.rs:633-643`, `console/dispatch.rs:119-129`). The nesting causes no engine-side failure I could find (Finding 4). The documented workaround is the rule "use the fields". `SceneHost` is also out of the world during callbacks; the console builtin that reads it falls back (`console/builtins.rs:449`).

### What is good and should not be churned

- The scene stack and lifecycle (`manager.rs` code is 754 lines of small functions and 2,145 lines of tests):
  - `SceneCleanup` flags (`mod.rs:75-141`, `cleanup.rs`)
  - deterministic per-manager scope ids (`manager.rs:99-103`)
  - the transition state machine
  - the dropped-action warning
  - the scene-owned schedules with their `EngineSet` / `AlreadyAdded` refusals (`schedule.rs:396-473`)
- The single `SceneContext` construction site, its small field set, and its view types (`AssetsView`, `AudioView`, `SavesView`, `ParticlesView`, `MapsView`, `ConsoleScope`, `CameraMut`). Splitting the rest should follow that pattern.
- The `ui` hook getting both contexts, with its action applied immediately and a single rerun (`frame.rs:596-625`).
- `frame_in_scope` as the one readable frame order, the engine-dev skill's frame tree, and "the UI pass and render are not schedules".
- "Resources over engine fields" for game-shared state, and the deliberate choice to keep UI memory and caches out of the world (UI notes rule 6: no entity-id shift). Fix `Engine` with sub-structs, not by moving that state into resources.
- Change-tick clamping of the engine-owned schedules (`frame.rs:1193-1231`).
- The `#[cfg(dev_tools)]` discipline (paired `console_rect` / `console_cursor` functions).
- `CursorResolver` (small, tested); the deferred `CursorRequest` model.
- `scene/cleanup.rs` and `scene/mod.rs`: fine as they are.


---

## Errors, panics and how failures are reported

Scope: non-test library code in `src/` (the `ryo2d` crate), `crates/ryo2d-procgen`, `crates/ryo2d-inventory`. `src/core/network/` and `src/core/testing/` are reported separately. The working tree had one unrelated uncommitted change (`src/core/logging/mod.rs`, a reordered `use`), which does not affect anything here.

VERIFIED means I read the code. SUSPECTED means I inferred it from code I did not fully trace. Nothing was run: no cargo.

### Headline

- **Panics are almost gone.** Non-test library code has **40** panic sites: 17 `unwrap()`, 6 `expect(`, 4 `panic!`, 1 `unreachable!` and 12 `assert!`/`assert_eq!`. 6 of the 12 asserts are compile-time `const _: () = assert!(..)`, so **34 can fire at run time**. In 2026-10 the audit found panics all over the engine. **0 `.lock().unwrap()`**: all 56 lock sites recover from poisoning with `PoisonError::into_inner`. The network module has 0 panics outside its tests.
- Of the 34 runtime sites, **6 can be reached from a game's input** (category a). There are **5 startup-only** sites (builder configuration), 6 internal invariants with an explaining message, and 17 internal invariants with no message.
- A plain grep misses the worst problems: **empty-range panics in `rand::gen_range`** (procgen and loot), **a divide-by-zero**, and **two infinite loops** in sprite animation, all driven by values the game passes.
- **Failure reporting at the top is the weakest part.** `Engine::run` returns `Ok(())` when the window cannot be created and when the GPU fails mid-run. A Ryo.toml that is not valid TOML is dropped silently in dev. `EngineError` and `GpuError` still carry `String` payloads with no `source()`.
- Chains: `AssetError` and `SaveError` are well built, but only `AssetError` has a chain printer (`report()`). Three more private chain walkers have grown up elsewhere. The skills teach `warn!("{error}")` on `AssetError` and `SaveError`, and that drops the cause.

### Method: telling library code from test code

A script did this:

1. It strips comments and the contents of string and char literals, keeping offsets and line numbers.
2. It excludes whole files: `*tests.rs`, `test_util.rs`, anything under a `tests/` directory, and every file pulled in by `#[cfg(test)] mod x;` (38 such files, found by resolving the module path). `src/core/testing/` and `src/core/network/` are classed separately.
3. It finds every `#[cfg(test)]`, `#[cfg(all(test, ..))]` and `#[cfg(all(.., test, ..))]` attribute and excludes the item that follows:
   - a `mod {}`, `fn`, `impl` or `struct` up to its matching brace;
   - a `use`, `const` or `mod x;` up to its `;`;
   - a struct field or field initialiser up to the next `,` at depth 0.

   The field rule was added after my first pass skipped the `impl` block that followed a `#[cfg(test)] field: T,`, for example at `ui/id.rs:129`, `audio/engine.rs:1545` and `lighting/atlas.rs:73`. The counts were the same before and after the fix.
4. Spot-checks:
   - `src/core/asset/server.rs` (3,755 lines) has a `#[cfg(test)] fn limit_workers` at line 305 and `mod tests` at line 1635. All 232 raw hits sit at line 1674 or later, and all are classed as test. 0 are classed as library.
   - `src/core/saves/versions.rs` has `mod tests` at line 280. Lines 148, 155, 165 and 179 are classed as library and the 36 hits from line 322 on as test, which matches the source.
   - `src/core/lighting/occluder.rs`: lines 81 and 105 are library, lines 320 on are test (its `mod tests` is at line 313).
5. `debug_assert*` is not counted. `unwrap_or*`, `unwrap_or_else` and `expect_err` do not match the patterns.

---

### 1. Public error types

`thiserror` is in use unless the table says "hand impl".

| Type | Where | Variants | Flattened `String` payloads (construction site, the real error that was available) | `source()` | Verdict |
|---|---|---|---|---|---|
| `EngineError` | `src/core/error.rs:21` | `Window(String)`, `Render(String)`, `WorkspaceError(String)`, `Gpu(#[from] GpuError)` | **Window**: `engine/mod.rs:1003` from `winit::error::EventLoopError` (`format!("{}", e)`); `:1018` from `EventLoopError`. **Render**: `:1089` from `HeadlessError` (`e.to_string()`); `:1135` from a `String` fault that was itself flattened from `wgpu::Error` (`graphics/renderer.rs:291`). **WorkspaceError**: `config/workspace.rs:173` from `io::Error` (`current_dir`); `:235` from `toml::de::Error`; `:323` from `io::Error` (read); `:457` from `io::Error` (create_dir). Every site had a real error. | Only `Gpu` (transparent) | **Fix** (VERIFIED) |
| `GpuError` | `src/core/graphics/gpu_error.rs:7` | `NoAdapter(String)`, `RequestDevice(String)`, `CreateSurface(String)`, `DeviceLost(String)` | `renderer.rs:264` from `wgpu::CreateSurfaceError`; `:275` from `wgpu::RequestAdapterError`; `:288` from `wgpu::RequestDeviceError`; `:297` gets the device-lost message as a `String` (legitimate), but the callback drops the `_reason` (`DeviceLostReason`). The type derives `Clone, PartialEq, Eq`, which is probably why it holds strings. | None | **Fix** (VERIFIED) |
| `ImageError` | `error.rs:44` | `Decode(#[from] image::ImageError)` transparent | – | Yes | Good |
| `CaptureError` | `error.rs:52` | `UnsupportedFormat(wgpu::TextureFormat)`, `Readback(String)`, `CreateDir{path, source: io::Error}`, `Write{path, source: image::ImageError}` | **Readback**: `capture/readback.rs:91` from `wgpu::PollError`; `:93` from `mpsc::RecvError`; `:94` from `wgpu::BufferAsyncError`; `:99` from the mapped-range error. The other `Readback` sites (`renderer.rs:406, 743, 919, 1035`, `engine/mod.rs:1565, 1576`, `readback.rs:109`) are plain messages, which is fine. | Partly: `CreateDir` and `Write` use a field named `source`, which thiserror treats as the source. But `Display` also prints `{source}`, so a chain printer shows the cause twice. | Minor fix; dev-tools path |
| `HeadlessError` | `error.rs:81` | `NoGpu`, `Render(String)`, `Capture(#[from] CaptureError)` | `testing/headless.rs:226` from the frame's fatal `String`; `:126, 250, 265` plain messages | Only `Capture` | Harness; low |
| `AssetError` | `src/core/asset/error.rs:10` | `NotFound`, `Io{#[source] io::Error}`, `Decode{#[source] Box<dyn Error>}`, `NoLoader`, `Dependency{#[source] Arc<AssetError>}`, `Cycle`, `InvalidPath` | The type itself is good. Loaders often pass a `String` as the `Decode` source; see "Loader flattening" below. | Yes, plus `report()` | **Good** |
| `SaveError` | `src/core/saves/error.rs:4` | `Io{#[source]}`, `Corrupt{slot, reason: String}`, `NewerVersion`, `NotFound`, `InvalidSlot`, `StorageFull`, `Unavailable`, `Serialize(#[source] Box)`, `Deserialize{#[source] Box}` | `Corrupt.reason` is a message by design. Two sites flatten a parser error: `saves/container.rs:215` and `:231` (`ron::de::SpannedError`, `format!("..: {e}")`). `:144` drops a `FromUtf8Error`. | Yes, but it has no `report()` | **Good**; small nit |
| `ThemeError` | `src/core/ui/theme/file.rs:11` (hand impl, `impl Error {}`) | `Io{path, error: String}`, `Serialize{error: String}` | `theme/file.rs` `Theme::save`: `Serialize` from `ron::Error` (`e.to_string()`), `Io` from `io::Error` (`e.to_string()`). Both had real errors. | None | **Fix** (VERIFIED) |
| `SkeletonError` | `src/core/skeleton/validate.rs:27` (hand impl) | `struct {item: String, problem: String}` | Validation messages; there is no underlying error. The loader's RON parse error goes to `AssetError::decode` as a string with line and column (`asset/loaders/skeleton.rs:254-261`). | n/a (a leaf) | Good |
| `UiFileError` | `src/core/ui/file/error.rs:40` (hand impl) | `struct {issues: Vec<UiFileIssue{path, line, column, message}>}` | A diagnostic list by design. Asset failures go in as `error.report()` (`ui/file/error.rs:133, 156`), so the text is complete but the error cannot be downcast. | n/a | Good (deliberate) |
| `SceneScheduleError` | `src/core/schedule.rs:278` | `UnsupportedPhase`, `EngineSet(&'static str)`, `AlreadyAdded(&Location)` | The `&'static str` is a set name, not a flattened error | Leaf | Good |
| `TransitionError<S>` | `src/core/state_machine/fsm.rs:14` (hand impl) | `NotAllowed{from,to}`, `AlreadyInState` | – | Leaf | Good |
| `LutError` | `src/core/render/look.rs:122` | `WrongSize`, `NotLoaded` | – | Leaf | Good |
| `RenderPipelineError` | `src/core/render/pipeline.rs:8` | `DuplicatePass(String)`, `UnknownPass(String)`: pass ids | – | Leaf | Good |
| `AudioClipError` | `src/core/audio/clip.rs:79` | `ZeroSampleRate` | – | Leaf | Good |
| `MusicJoinError` | `src/core/audio/music.rs:123` | `StreamedIntro`, `StreamedLoop`, `Rates`, `EmptyLoop` | – | Leaf | Good |
| `EffectError` | `src/core/shaders/manager.rs:14` | `DuplicateName(String)` | – | Leaf | Good |
| `FontError` | `src/core/text/fonts.rs:91` | `Invalid`, `NoFace(u32)`, `EmptyBitmap` | `FontRef::from_index` returns `Option`, so there was no source to keep | Leaf | Good |
| `InventoryError` | `crates/ryo2d-inventory/src/error.rs:7` | `SlotOutOfBounds`, `SlotEmpty`, `InventoryFull`, `ItemNotFound(String)`, `InvalidQuantity`, `UnknownDataType`, `ValidationFailed(String)`, `Io(#[from])`, `Json(#[from])` | `ValidationFailed` is a validator message (`equipment.rs:52`), which is fine | Yes, but `Io` and `Json` print `"{0}"` and also expose it as the source, so a chain printer prints it twice | Good; nit |
| `SheetError` (harness) | `src/core/testing/sheet.rs:160` | `NoGpu`, `Load(String)`, `UnknownAnimation`, `UnknownSkin`, `Options(String)`, `Render(String)` | `Load` comes from an `AssetError` report; `Render` comes from `HeadlessError` (`sheet.rs:184`, `other.to_string()`) | None | Harness/CLI; low |
| Network: `NetworkError`, `ReplicationError`, `ActionError` | `network/error.rs:7, 42`, `network/action.rs:330` | Almost all `String` payloads; `ActionError` has a hand `Display` | 12 to 14 `to_string()`/`format!` constructions | None | Parked; rewrite with the rethink |

Loader-internal `Result<_, String>` (VERIFIED, low cost): the loaders build `String` messages and wrap them in `AssetError::decode`. Most of these are validation messages with no underlying error, which is fine. Where an error existed and was flattened:

- `asset/loaders/image.rs:141`: `usvg::Error`.
- `ui/theme/file.rs:43-46`: ron and serde_json errors.
- `audio/mixer.rs:318`: ron error.
- `tilemap/stream.rs:230, 236`: base64 and zlib errors.
- `tilemap/tiled/data.rs:106, 116, 148`: base64, zstd and the read error.
- `tilemap/tiled/objects.rs:135, 138, 181` and `tiled/project.rs:599, 654`: serde errors.

A **failed dependency** is also turned into a decode string rather than `AssetError::Dependency`, although that variant exists: `asset/loaders/music.rs:117, 197`, `sound.rs:92, 251`, `theme.rs:52`, `particles.rs:185`, `tilemap/tiled/objects.rs:131`, `tiled/world_file.rs:222-275`. The messages are complete, because each one carries `report()` with position context. A game cannot match on the cause, for example a `NotFound` on the clip a sound needs.

### 2. Public functions that throw the failure reason away

`Result<_, String>` in the public API (VERIFIED):

- Console: `Command::arg` and `Command::arg_or` (`console/command.rs:123, 140`), and the handler signature `Result<(), String>` (`console/command.rs:264`, `console/scope.rs:72`, `EngineBuilder::console_command` at `engine/mod.rs:2224`). The `String` is the text the console prints, so this is a deliberate user-facing message type, not a flattened cause. **Acceptable**; leave it.
- There are no public `Result<_, Box<dyn Error>>` or `Result<_, ()>`.

The ones a game author will hit, where a failure turns into `bool`, `()` or a log line:

1. **`Engine::run` returns `Ok(())` on a window or GPU failure** (VERIFIED), at `engine/window.rs:770-776` and `:716-718`, `:1019-1021`, with the `run` match at `engine/mod.rs:1016-1025`:
   - `event_loop.create_window` failing is logged and the loop exits, but nothing is stored.
   - A `FrameOutcome::Fatal(msg)` exits the loop the same way. That outcome comes from a device lost, an uncaptured wgpu validation error (`renderer.rs:291-298`), or `SurfaceAction::Fatal` (`renderer.rs:115`).
   - `run` checks only `startup_error`, which is set only when GPU setup fails. So the game's `main` sees success and exits with code 0.
   - The offscreen path does keep the fatal error (`engine/mod.rs:1111-1135`). The windowed path is inconsistent with it.
2. **A Ryo.toml that is not valid TOML is ignored silently in dev** (VERIFIED). `EngineBuilder::resolve` calls `Workspace::discover().ok()` (`engine/mod.rs:2313`). The parse failure is an `EngineError::WorkspaceError` (`config/workspace.rs:235`) and `.ok()` discards it. The fallback, `self.project_file.read()`, warns only when the game embeds `ryo2d::project!()`; otherwise the run uses defaults with no message. Unknown keys and wrongly typed values do warn (`warn_once`), so only the most basic mistake is silent.
3. **`MapsView::set_tile` returns `bool`, and false means four different things** (VERIFIED): "nothing changed", "no such map or layer" (a misspelt layer name), "out of bounds" and "the tile does not fit" (`tilemap/view.rs:238`, `tilemap/edit.rs:293-313`, `layer_entity` at `edit.rs:53`, which never warns). The same holds for `TileGrid::set` (`tilemap/grid.rs:379`) and `ChunkTiles::set`, which returns `()` (`tilemap/stream.rs:104`). SUSPECTED that the `fill` family and `set_intgrid` behave the same way.
4. **`MemorySource::insert(path, bytes)`** returns `()`. On an invalid path it logs `MemorySource::insert: {error}` and drops the bytes (`asset/source.rs:196-201`). The asset is then simply missing later (VERIFIED).
5. `TileColliders::add_shape` returns `u16::MAX` past 65,535 shapes, with a warning (`physics/tiles.rs:996`). This is documented and rare, so it is acceptable.
6. Audio `play` and its relatives return a `Voice` that is "already stopped" when refused, and warn once (`audio/view.rs:110-127`). This is documented and is a deliberate fire-and-forget design. Acceptable.
7. `Image::from_rgba`, `LightOccluder2D::polygon` and the like **panic** where they could return a `Result`; see section 3.

### 3. Panics in non-test library code

#### Counts per top-level module (library only)

| Module | Total | Breakdown |
|---|---|---|
| core/shaders | 9 | 8 `unwrap`, 1 `unreachable` |
| ryo2d-procgen | 6 | 6 `unwrap` |
| core/state_machine | 4 | 3 `expect`, 1 `assert` |
| core/saves | 4 | 3 `panic`, 1 `assert` |
| core/ui | 3 | 3 const `assert` |
| core/trail | 2 | 2 `unwrap` |
| core/render | 2 | 2 const `assert` |
| core/lighting | 2 | 2 `assert` |
| core/graphics | 2 | 2 `assert_eq` |
| core/engine | 2 | 2 `expect` |
| core/settings | 1 | 1 `panic` |
| core/messages | 1 | 1 `expect` |
| core/tilemap | 1 | 1 const `assert` |
| core/console | 1 | 1 `unwrap` |
| ryo2d-inventory | 0 | |
| **all library** | **40** | 17 `unwrap`, 6 `expect`, 4 `panic`, 1 `unreachable`, 12 `assert` |
| core/network (parked) | 0 | |
| core/testing (harness) | 8 | 5 `panic`, 3 `assert` (`testing/retain.rs` 6, `testing/headless.rs:169, 189` 2, the latter documented under `# Panics`). Acceptable for a test harness. |
| test code (excluded) | 23,480 | for reference |

#### Classification (all VERIFIED)

**(a) Reachable from a game's input: 6 sites (7 entry points)**

| Site | Public entry point | What triggers it | Documented? |
|---|---|---|---|
| `lighting/occluder.rs:81` | `LightOccluder2D::polygon(vertices)` | fewer than 3 vertices | yes (`# Panics`) |
| `lighting/occluder.rs:105` | `LightOccluder2D::chain(vertices)` | fewer than 2 vertices | yes |
| `graphics/image.rs:126` | `Image::from_rgba(data, w, h)` | `data.len() != w*h*4`. Also, `w*h*4` is computed in `u32` and overflows (a debug panic) for sides around 32k or more | no |
| `graphics/animation.rs:97` | `Animation::with_frame_durations(name, frames, durations)` | the two lengths differ | no |
| `state_machine/stack.rs:126` | `StateStack::with_max_depth(0)` | 0 | yes |
| `settings/resource.rs:340` (`unregistered`) | `Settings::game::<T>()`, `Settings::game_mut::<T>()` (`:186`, `:198`) | `T` was not registered with `EngineBuilder::game_settings` | yes, with a helpful message |

These panic sites were **not found by the grep** but are also category (a). All VERIFIED by reading:

| Site | Entry point | Trigger |
|---|---|---|
| `ryo2d-procgen/src/poisson.rs:100-101, 123` (`rng.gen_range`) | `poisson::generate`, `generate_in_circle`, `generate_with_mask`, `builder.poisson_points` | `width <= 0` or `height <= 0` (an empty `0.0..0.0` range); `min_distance <= 0` (an empty or negative range). With `min_distance == 0`, `cell_size` is 0, `grid_width` becomes `inf as usize` (saturated) and `vec![..; usize::MAX*..]` panics on capacity overflow (`:90-95`) |
| `ryo2d-procgen/src/bsp.rs:356-359` | BSP generation with a `BspConfig` (all fields `pub`) | `max_room_width < min_room_width` (or the same for height) gives an empty `gen_range` range. `room_padding * 2` is a `u32` multiply that panics in debug on overflow |
| `ryo2d-procgen/src/wfc.rs:450-451` | WFC `generate` | every remaining candidate has weight 0, so `gen_range(0.0..0.0)` |
| `ryo2d-inventory/src/loot.rs:98` | `LootTable::entry(id, w, 5..=1)` then `roll` | an empty quantity range |
| `ryo2d-inventory/src/loot.rs:93` | `LootTable::roll` | a NaN or infinite weight: the `total <= 0.0` guard (`:89`) lets NaN through and `gen_range(0.0..NaN)` panics |
| `graphics/image.rs:616` | `AnimatedSprite::from_sheet(sheet, 0, fps)` | integer divide by zero (and `% 0` in `update`, `:635`) |

**Hangs, which are worse than a panic** (VERIFIED by reading, not run):

- `graphics/animation.rs:283-292`, `Animator::update`: with `LoopMode::Loop` or `PingPong` and every frame duration at or below 0 (`Animation::new(name, frames, 0.0)`, or 0 in `with_frame_durations`), `while time_in_frame >= 0` never ends, because `advance_frame` keeps returning true. The same happens with `speed = f32::INFINITY` (`set_speed` clamps only from below, `:233`). No duration is clamped anywhere in `Animation`.
- `graphics/image.rs:631-636`, `AnimatedSprite::update`: an `fps` below 0, or an infinite `fps`, gives a `frame_duration` at or below 0, so the loop never ends.

**(b) An internal invariant with an explaining message: 6 sites**

- `messages/scene.rs:36`: the cursor's type is keyed by `TypeId`.
- `state_machine/stack.rs:137, 145, 153`: "StateStack should never be empty". This holds: `pop` stops at 1 and `reset` pushes after clearing. Note that `current()` documents `# Panics` for a case that cannot happen.
- `engine/frame.rs:1249`: `SceneHost` taken.
- `shaders/pipeline.rs:1122`: `unreachable!`, because bloom has its own path.

**(c) An internal invariant with no message: 17 sites**

- `shaders/pipeline.rs:1102-1118` (8): `get_pipeline` calls `.as_ref().unwrap()` on pipelines that `ensure_pipeline_exists` builds just before (`:773-775`, with a comment at the call site `:804`). The 2026-10 audit flagged these too. They cannot be reached today, but they are fragile. The worst of the set.
- `ryo2d-procgen/src/cellular.rs:247, 331-334` (5): guarded by `is_empty()` checks just above.
- `ryo2d-procgen/src/mst.rs:115`: `partial_cmp().unwrap()` on distances computed from `i32` centres, which are never NaN. However, `grid.rs:84-85` subtracts `i32` values that can overflow in debug for extreme `pub center` values.
- `trail/line.rs:522-523` (2): guarded by `len() > 2`.
- `console/mod.rs:909`: guarded by `!is_empty()`.

**(d) Lock poisoning: 0 sites.** Every lock recovers with `unwrap_or_else(PoisonError::into_inner)` or `.lock().ok()`, for example `asset/server.rs:248`, `graphics/bind_groups.rs:66` and `gpu_error.rs:42`.

**(e) Startup only (builder configuration): 5 sites**

- `engine/mod.rs:2334`: `.expect("EngineBuilder requires a scene - call .start_scene() before .build()")`. A clear message, but `build`'s docs have no `# Panics` section.
- `saves/versions.rs:148, 155, 165, 179`: an invalid `SaveVersions`, reached from `EngineBuilder::save_versions` and the versioned `game_settings` (`engine/mod.rs:2124, 2161`). Documented under `# Panics` with good messages.

**Compile-time asserts (not runtime): 6 sites.** `ui/layout/mod.rs:253, 257, 261`, `render/batch/chunks.rs:195`, `render/ui_renderer/instance.rs:145`, `tilemap/occluders.rs:163`.

#### Durations and casts on game values

All `Duration::from_secs_f32/f64` sites in library code were checked:

- **Safe:** `time.rs:108` (`try_` after `max(0)`), `engine/rumble.rs:117` (the `Rumble` is sanitised first, `input/rumble.rs:36-40`), `audio/mixer.rs:759, 776-777` (validated by `EffectDef::check`, `mixer.rs:621-656`), `audio/mixer.rs:701` (guarded), loader sites (`try_`), and `particles/step.rs:379` (`try_`).
- **The transition `from_secs_f32` that the 2026-10 audit flagged is fixed:** `scene/manager.rs:477` now clamps with `dt.max(0.0)`, its `dt` comes from the engine, transitions take `Duration`, and `SceneManager` is not in the prelude.
- **Particle ranges are fixed:** the engine's own `ParticleRng::range` is used (`particles/value.rs:106`), so `gen_range` cannot panic there.
- **`as usize` on game values:** `poisson.rs:90-91` (above). `GenerationGrid::new` (`procgen/grid.rs:153, 165`), `cellular.rs:223` and `noise.rs:266` compute `(width * height) as usize` in `u32`, which panics in debug and wraps to a too-small buffer in release for very large sizes (SUSPECTED that indexing then panics in release). Tile-set arithmetic is properly checked (`tilemap/tileset.rs:254-265`, "a file can claim any numbers"). I did not audit all 406 `as usize` sites. Tilemap parsing visibly guards with limits (`tiled/data.rs:143` `read_limited`, `tiled/build.rs:209` `layer_cells`).

#### Status of the 2026-10 audit's panic list

| 2026-10 item | Now |
|---|---|
| GPU init panics | Fixed: `GpuError` |
| `TextureManager` asserts | Fixed: the type is gone |
| `get_pipeline` unwraps | Still there (c); not reachable |
| Clip stack asserts | Fixed: `pop_clip` warns once (`ui/immediate/context.rs:1596`) |
| Occluder vertex count assert | Still there; documented (a) |
| Particle ranges | Fixed |
| Negative `dt` in transitions | Fixed |

### 4. `src/core/error.rs`

**Dependencies now** (VERIFIED):

- `wgpu`, for `CaptureError::UnsupportedFormat(wgpu::TextureFormat)`.
- `image`, for `ImageError::Decode` and `CaptureError::Write`.
- `crate::core::graphics::GpuError`, for `EngineError::Gpu`.
- The `network::replication` dependency is gone.

The file mixes three unrelated things: the top-level `EngineError`, an image decode error used by `Image::decode`, and capture and headless errors that belong to `capture/` and `testing/`. `testing/mod.rs:85` re-exports `HeadlessError`; the prelude exports `EngineError`, `EngineResult`, `ImageError` and `GpuError` (`lib.rs:309-310`).

**Is `EngineError` still the right top-level type?** It is the right idea, but today it is only `Engine::run`'s error plus the `Workspace` API's error. No other subsystem uses it: assets, saves, audio and UI each have their own error and do not convert into it. That is fine. The type should stay small and be what `run` returns, with typed sources.

Who constructs the `String` variants, and what was available there:

- **`Window`**: `engine/mod.rs:1003` and `:1018`. In both places a `winit::error::EventLoopError` was available. `create_window`'s `winit::error::OsError` (`window.rs:770`) is not returned at all.
- **`Render`**:
  - `engine/mod.rs:1089`: a `HeadlessError`, from `shared_gpu`.
  - `engine/mod.rs:1135`: `FrameOutcome::Fatal(String)`. That string comes from either `renderer.rs:291`, a `wgpu::Error` stringified in the `on_uncaptured_error` callback, or `:297`, a `GpuError::DeviceLost` stringified, after which `DeviceLostReason` is dropped.

  Both paths are offscreen only. The windowed path drops the fatal error (section 2, item 1).
- **`WorkspaceError`**: `config/workspace.rs:173`, `:235`, `:323`, `:457`, with `io::Error` or `toml::de::Error` available at each. At `:173`, the `current_dir` failure has no path context either.

**What `run` and `build` return:**

- `EngineBuilder::build(self) -> Engine` (`engine/mod.rs:2274`) cannot fail. It panics without a start scene, and a broken Ryo.toml is ignored.
- `Engine::run(self) -> EngineResult<()>` (`engine/mod.rs:982`). In the offscreen path it calls `std::process::exit(2)` and `exit(1)` from library code (`:1056`, `:1078`). That path is for scripted dev runs only, but it skips the game's `main` cleanup.

**Can a game's `main` print a useful chain?** Partly:

- `EngineError::Gpu(GpuError::NoAdapter("…wgpu text…"))` prints well with `Display`. However, the canonical skill example is `.build().run().unwrap()` (`.claude/skills/ryo-game-dev/SKILL.md:104-112`). With `unwrap`, a game without a GPU dies with `called Result::unwrap() on an Err value: Gpu(NoAdapter("…"))`, which is `Debug` output inside a panic.
- A `fn main() -> Result<(), EngineError>` prints `Error: Gpu(NoAdapter(…))`, also `Debug`.
- `source()` adds nothing, because the leaves are strings.
- A window or mid-run GPU failure gives `Ok(())`.

### 5. Logging on failure

Chain printers in the engine (VERIFIED):

- `AssetError::report()` (`asset/error.rs:100`). A method, so it exists only on `AssetError`. The asset code uses it consistently, at about 20 library sites, e.g. `asset/server.rs:299, 1172, 1606` and `ui/theme/mod.rs:672`.
- `settings/persist.rs:233` `error_chain` (private), used at `:162`.
- `shaders/custom.rs:191` `error_chain` (private, a duplicate), used at `:272`.
- `settings/sections.rs:270-274`, an inline walk.
- **`logging/` has no chain helper.**

Where the chain is lost:

- **Engine logs:** of the 56 warn and error calls in library code that name an error variable without a chain helper, almost all log leaf errors whose `Display` is the whole story: `io::Error`, `notify::Error`, gilrs, cpal and kira errors, and validation strings. Two exceptions:
  - `engine/mod.rs:477`: system errors are logged in release builds as `{ctx}: {error}`. `SystemError` is `bevy_ecs`'s boxed error, so whatever the game's system returned loses its causes. SUSPECTED; the type is opaque.
  - `engine/window.rs:381, 773, 813`: these log `GpuError` and `OsError` with `Display`. That is complete today only because `GpuError` is a flat string.
- **The skills teach the lossy pattern (VERIFIED).** These two print only the top line, e.g. `could not load "hero.skeleton.ron"` with no reason:
  - `ryo-skeleton/SKILL.md:48`: `Err(error) => warn!("no hero: {error}")` on `load_now`, which returns `Arc<AssetError>`.
  - `ryo-particles/SKILL.md:35`: the same pattern.

  These two print `could not access save file "x"` without the `io::Error`, because `SaveError` keeps its cause in `source()` and has no `report()`:
  - `ryo-config-save/SKILL.md:510`: `warn!("saving {} failed: {error}", ...)` on `SaveError`.
  - `ryo-tilemap/SKILL.md:897`: the same.

  `ryo-assets` and `ryo-tilemap:54` do use `.report()`. A game author following one skill gets the chain; following another, they do not.

---

### Ranked findings (cost to a game author)

| # | Finding | Status | Fix idea | Size |
|---|---|---|---|---|
| 1 | `Engine::run` returns `Ok(())` after a window-creation failure or a fatal GPU error mid-run (device lost, validation); the reason is only in the log | VERIFIED | Store the fatal error the way `startup_error` is stored; add `EngineError::Window(#[source] winit::error::OsError)` and a typed `DeviceLost`/`Gpu` variant; return it from `run` | S |
| 2 | Hangs: `Animator::update` with frame durations at or below 0 (or infinite speed), and `AnimatedSprite::update` with fps below 0 or infinite | VERIFIED (read) | Clamp durations to a minimum (or treat 0 as "hold") in `Animation::new`, `with_frame_durations` and `set_speed`; cap loop iterations per update | S |
| 3 | A Ryo.toml that is not valid TOML is dropped silently in dev (`discover().ok()`) | VERIFIED | `match` and `log::warn!` the error (or fail `build`); add the file path to the error | S |
| 4 | Game-input panics: procgen `poisson` (size or distance at or below 0), `bsp` (min greater than max), `wfc` (zero weights), inventory `LootTable` (empty quantity range, NaN weight), `AnimatedSprite::from_sheet(_, 0, _)`, `Image::from_rgba` length mismatch, `Animation::with_frame_durations` length mismatch, `LightOccluder2D::polygon/chain` | VERIFIED | Validate and return a `Result` (or clamp and warn) at each public constructor; use `checked_mul` for sizes | S to M (~10 sites; each change is small, plus the procgen and inventory signatures) |
| 5 | `EngineError` (`Window`, `Render`, `WorkspaceError`) and `GpuError` hold `String`s with no `source()`; the skill teaches `.run().unwrap()`, so failures surface as `Debug` in a panic | VERIFIED | Typed `#[source]` fields (`EventLoopError`, `OsError`, `io::Error`, `toml::de::Error`, `wgpu::Request*Error` behind an `Arc` to keep `Clone`); a `report()` for `EngineError`; change the skill to `fn main() -> ExitCode` that prints the report | M |
| 6 | No shared chain printer: `report()` exists only on `AssetError`; three private copies elsewhere; skills print `{error}` for `AssetError` and `SaveError` and lose the cause | VERIFIED | One `pub fn report(&dyn Error) -> String`, or an `ErrorReport` extension trait, in `logging` and the prelude; `AssetError::report` delegates to it; replace the three copies; fix the 4 skill snippets | S |
| 7 | `MapsView::set_tile` (and `TileGrid::set`, `ChunkTiles::set`) return `bool`/`()`, which conflates an unknown map or layer with "no change" | VERIFIED (others SUSPECTED) | `warn_once!` on an unknown map or layer; or return `Result<bool, MapEditError>` | S (warn) / M (Result across the edit API) |
| 8 | `ThemeError` keeps `String` copies of `io::Error` and `ron::Error`, with a hand `Display` and no `source()` | VERIFIED | Convert to thiserror with `#[source]` fields | S |
| 9 | `MemorySource::insert` swallows an invalid path | VERIFIED | Return `Result<(), AssetError>` | S |
| 10 | `error.rs` mixes unrelated types and depends on `wgpu` and `image` | VERIFIED | Move `CaptureError` to `capture/`, `HeadlessError` to `testing/`, `ImageError` beside `Image`; keep `error.rs` for `EngineError` alone | S |
| 11 | Loaders flatten dependency failures into decode strings instead of `AssetError::Dependency`, and flatten parser errors with `to_string()` | VERIFIED | Use `Dependency { error }` and keep parser errors as the boxed source (with a context wrapper) | M |
| 12 | `CaptureError::Readback(String)` flattens wgpu and mpsc errors; `CaptureError::CreateDir/Write` and `InventoryError::Io/Json` print their source in `Display` too, so a chain printer shows it twice | VERIFIED | `#[source]` fields; drop `{source}` and `{0}` from the messages | S |
| 13 | `get_pipeline`'s 8 bare unwraps (unreachable today); the procgen unwraps | VERIFIED | Have `ensure_pipeline_exists` return the pipeline, or use `let Some(..) else` with a log | S |
| 14 | `EngineBuilder::build` panics without `start_scene`, with no `# Panics` doc | VERIFIED | Document it, or make the start scene a `new()` argument | S |
| – | Network: `NetworkError`, `ReplicationError`, `ActionError` are all `String`s, with 12 to 14 flattening sites and 0 panics in library code | VERIFIED | Fold into the network rethink | – |

### What is already good (no change needed)

- Panic discipline in the library: 34 runtime sites in about 548 source files, no lock unwraps, and the 2026-10 list mostly cleared.
- `AssetError`: typed, `#[non_exhaustive]`, a real `source()` chain, `report()` used consistently in engine logs, and the skills mostly teach it.
- `SaveError`: a typed chain throughout; only two parser-error sites flatten.
- Leaf error types are well formed and need nothing: `AudioClipError`, `MusicJoinError`, `FontError`, `LutError`, `RenderPipelineError`, `EffectError`, `SceneScheduleError`, `TransitionError`, `SkeletonError`, `UiFileError` (a deliberate diagnostics list), `ImageError` (transparent) and `InventoryError` (apart from the duplicate print).
- Values that reach timers and devices are sanitised: rumble, mixer effect times, transition `dt`, particle ranges and the audio weighted pick (`audio/engine.rs:6185`).
- GPU setup returns `GpuError` rather than panicking; surface states map to explicit actions (`gpu_error.rs:21-34`).
- The console's `Result<(), String>` is a reasonable user-message type, not a flattened cause.


---

## The public surface, layering, messages and dependencies

Date: 2026-11-26. Branch `main` at 2c996753 (working tree had an unrelated edit to `src/core/logging/mod.rs`).
Method: read-only. Python scripts over the sources; test code excluded wherever the question says so (`#[cfg(...test...)] mod` blocks, files declared under a test cfg, `tests/` dirs, `*tests.rs`); doc comments excluded from the dependency table. No cargo was run.
Tags: **VERIFIED** = I read the code or the count comes from a script whose output I spot-checked; **SUSPECTED** = inferred, or the count could be off by a few.

---

### Ranked findings (cost to a game author or an agent writing a game)

| # | Finding | Tag | Fix idea | Size |
|---|---------|-----|----------|------|
| 1 | The prelude has **713 visible names** (715 `pub use` entries; `Anchor` comes in twice as the same type; plus the hidden `bevy_ecs`). That is almost double the audit's ~380. It includes 16 engine asset loaders, engine system functions, 6 ECS modules leaked by the `ecs::*` glob, and 60 networking names (wire messages and dispatch functions among them). 312 names have zero uses in `examples/`; 112 are used neither by an example nor by any skill except `ryo-api`'s own listing | VERIFIED | Cut the prelude to what games spawn, query, implement or store (the rule already in `ryo-engine-dev` "Public API"). Move loaders, wire types, system functions and plumbing out. Optionally add area preludes (`ryo2d::net::prelude`, `ryo2d::skeleton::*`) | M |
| 2 | **`ryo2d::core` is fully public and not `#[doc(hidden)]`** (`src/lib.rs:50`), so there is a second, larger API: about 211 more names can be reached as `ryo2d::core::…`, among them `Engine`, `SceneManager`, `WgpuRenderer`, the dev windows, `register_*` functions and engine systems. This contradicts three written rules: `src/core/AGENTS.md:12` ("internals stay private"), `ryo-engine-dev` SKILL ("games use only `ryo2d::prelude::*` (plus `ryo2d::testing`)"), and `docs/architecture/overview.md:17` (the CLI reaches internals "only through the doc-hidden `ryo2d::tooling`"; in fact the CLI uses `ryo2d::core::config::Workspace` in 4 files). The skills point agents into `core`, examples import from it 13 times, and the `project!` derive expands to `::ryo2d::core::config::ProjectFile` | VERIFIED | First `#[doc(hidden)]` on `core` (S). Then make it `pub(crate)`: export what games need from the prelude or `ryo2d::testing`, and what tests and the CLI need from a doc-hidden `ryo2d::tooling` (or `internal`) module | S, then M-L |
| 3 | **Gaps.** Types that prelude signatures name, or that games and tests need, are not exported: `GameClock`, `RealClock`, `FixedClock` (the types of `Time`'s pub fields), `Playable` (the parameter of `play`), 20 UI builder types (`Container`, `Button`, `Slider`, `List`, `Scroll`, ...), winit's `MouseScrollDelta` (inside `InputEvent::Scroll`), `PhysicsPaused`, `AudioLogKind`/`AudioLogEntry` (6 example test files import them from `core`), `ProjectFile`, `DebugConfig`, `FrameTimings`, and `image::RgbaImage` (returned by `testing`; 4 example crates add their own `image` dependency because of it) | VERIFIED | Re-export them from the prelude (clocks, `Playable`, the UI builders, `MouseScrollDelta`) or from `ryo2d::testing` (audio log, `RgbaImage`, `PhysicsPaused`) | S |
| 4 | **Glob collisions.** `Path` (std::path), `Command` (std::process), `Add`/`Insert`/`Remove` (std::ops::Add, observer events), `Event`, `Image` (the image crate), `Rect`, `Color`, `Span`, `Channel`, `Direction` (beside `NeighbourDirection` and `TileDirection`), `Trigger` (a gamepad trigger, beside physics' `TriggerEntered`), `Transition` (scenes) beside `TransitionError` (state machines). The prelude already renames 40 skeleton names and `Align`/`Look` to avoid internal clashes. No std-prelude name is shadowed (`Result`, `Error`, `Option`, `Duration`, `Instant` are not exported) | VERIFIED | Rename at the source: `NavPath`, `ConsoleCommand`, `PadTrigger`, `SceneTransition`/`StateTransitionError`. Keep the skeleton's prefixes as the real names, not aliases | S-M |
| 5 | **Networking cannot be switched off.** `network` is compiled on every native build, and `renet`/`renet_netcode` are non-optional (`Cargo.toml` native deps). Its 60 prelude names are `cfg(not(wasm32))`, so the web prelude differs. It is also the easiest module to extract: nothing in `src/core` imports it, and it imports only `ecs` and `input` | VERIFIED | Move it to `crates/ryo2d-net` (the rule "a feature that only some games need belongs in a crate", `ryo-engine-dev`), or at least put it behind a `network` feature. It is parked, so record this as the target | M |
| 6 | **Layering is one big cycle.** 35 of the 41 top-level `core` modules form one strongly connected component, with 41 mutual pairs. Only `hash`, `logging`, `clipboard`, `profiler`, `state_machine` and `network` sit outside it. The main causes: `Color`/`Rect`/`Anchor` live in `ui::types`; `asset` registers and loads every feature's types; `ecs` holds components that know about assets, render, skeleton and particles; `messages/mod.rs` registers every feature's messages. No written module layering exists | VERIFIED | Move `Color`/`Rect` to a foundation module (S). Have each module register its own assets and messages (M). Write the layering down and check it with a script in `./dev check` (S) | M-L |
| 7 | **Unused or heavy dependencies:** `half` and `bitflags` are declared but used nowhere in `src/`, `tests/` or `benches/`. `image = "0.25"` with default features builds `ravif`/`rav1e`, an AVIF encoder (fingerprints in `target/`), though the engine only decodes. There are two `nalgebra` (0.34 via `fdsm`, 0.35 via `rapier2d`) and several `glam`s | VERIFIED (glam build count SUSPECTED) | Drop `half` and `bitflags`; give `image` `default-features = false` and list the formats `ImageLoader` supports | S |
| 8 | Public items nothing references: 70 pub items outside network occur only at their definition anywhere in the workspace, and 20 of them are in no skill either. There are also game-specific constants in the engine's `Color` (`HEALTH_RED`, `MANA_BLUE`, `XP_GOLD`, `PANEL_BG`, ...) | VERIFIED | Delete them, or make them `pub(crate)` | S |
| 9 | Messages: **all 32 message types are registered and written by engine code**. None is dead (the audit found 14) | VERIFIED | Nothing needed. Minor: `ParticleCollision` is registered twice | — |
| 10 | Dead and legacy code: **no TODO, FIXME, HACK, XXX, `todo!`, `unimplemented!` or `#[deprecated]`** in non-test `src/`. 44 of the 47 `allow(dead_code)` are `cfg_attr` platform or test gates | VERIFIED | Nothing needed | — |

---

### Q1. The prelude (`src/lib.rs:94-385`)

#### Count (VERIFIED: every `pub use` list expanded, and the `crate::core::ecs::*` glob through `ecs/mod.rs` and `ecs/kernel.rs`)

- 715 entries, 714 distinct names: `Anchor` arrives through the ecs glob and from `ui`, and is the same type (`ui/types.rs:205` re-exports `ecs::transform::Anchor`).
- 713 visible names, after leaving out the `#[doc(hidden)] bevy_ecs` (`lib.rs:98-99`).
- 60 are native-only (networking), 2 of them only with the `matchbox` feature, so a web build sees 653.
- Kinds: 9 module or crate names (`interpolate`, `kernel`, `pooling`, `propagate`, `transform`, `world_ext` from the glob, plus `steering`, `pass_ids` and `rand`), 8 macros (`trace`, `debug`, `info`, `warn`, `error`, `warn_once`, `profile_function`, `profile_scope`), 12 constants, 11 free functions; the rest are types and traits.

| Area (lib.rs comment) | Names |
|---|---|
| ECS (glob): kernel 45, engine components 38, glam 7 | 90 |
| ECS modules leaked by the glob | 6 |
| Clocks, phases, frame cost | 7 |
| Scenes | 7 |
| Engine builder | 1 |
| Engine messages (juice) | 6 |
| Input (incl. winit `KeyCode`, `MouseButton`) | 32 |
| Audio (6 from `asset`, 31 from `audio`) | 37 |
| Graphics | 6 |
| Cameras | 13 |
| Text | 27 |
| Composite tiles | 4 |
| Sprite animation | 7 |
| Parallax | 2 |
| GPU batching and debug draw | 7 |
| Physics | 33 |
| Gameplay | 18 |
| Lighting | 8 |
| Assets | 33 |
| Window and cursor | 4 |
| Post-processing | 4 |
| Trails and lines | 9 |
| Particles | 27 |
| Skeleton (40 of the 56 renamed with `as`) | 56 |
| Tilemaps | 69 |
| Render pipeline | 13 |
| Workspace/config, saves, settings, preferences | 2 + 10 + 2 + 5 |
| UI | 71 |
| Errors | 4 |
| Navigation | 16 |
| State machines | 4 |
| Networking: core 16, matchbox 2, replication 17, RPC 6, input 6, actions 9, prediction 4 | 60 |
| Profiling macros, console, log macros + `DEV_TOOLS`, `rand` + `Rng` | 2 + 3 + 7 + 2 |
| Hidden `bevy_ecs` | 1 |

#### Engine internals in the prelude (VERIFIED unless marked)

These names have zero uses in `examples/`, and outside `ryo-api`'s listing at most a passing skill mention:

- **Engine asset loaders (16):** `AudioClipLoader`, `MixerLoader`, `MusicLoader`, `SoundLoader`, `BitmapFontLoader`, `FontLoader`, `ImageLoader`, `ParticleEffectLoader`, `ShaderLoader`, `SkeletonLoader`, `ThemeLoader`, `UiFileLoader`, `LdtkLoader`, `TileWorldLoader`, `TiledMapLoader`, `TiledTilesetLoader`.
  - They are registered by the engine (`insert_registry`). Each has 0 to 1 test uses and no example use. A game needs only the `AssetLoader` trait and `*Settings` types.
- **Engine system functions:**
  - `read_move_bindings` (`gameplay/intent.rs:122`, registered by the engine at `gameplay/mod.rs:46`).
  - Through the leaked modules, `propagate::propagate_transforms`, `interpolate::snapshot_previous_transforms` and `interpolate::render_global`. `ryo-api` SKILL.md:132 says these are "outside the prelude", but the glob of `ecs::*` brings the `pub mod`s in (`ecs/mod.rs:9-14`).
- **Networking wire and plumbing types:** `ComponentBatchMessage`, `ComponentUpdateMessage`, `DespawnEntityMessage`, `FullStateSyncMessage`, `SpawnEntityMessage`, `ReplicationMessage`, `SerializedComponent`, `SerializedRpc`, `SerializedAction`, `DirtyTracker`, `ComponentRegistry`, `InputProcessor`, `NetworkInputTrait`, `SequencedInput`, `ReplicationManager`, and the free functions `apply_received_action`, `execute_action*` (4), `try_execute_action`. All have 0 example uses except `SerializedRpc`/`RpcTypeId` (leap-king).
- **Math or helper functions:** `falloff_gain_db`, `pan_for`, `volume_to_db`, `parse_resolution` (0 example and 0 skill uses beyond ryo-api; 8 test uses), `downcast_return`.
- **Project or CLI types:** `Workspace`, `WorkspaceConfig` (WorkspaceConfig has 0 example uses; it exposes `toml::Value`, `config/workspace.rs:140`).
- **Stats and diagnostics:** `AssetStats`, `TypeStats`, `PoolStats`, `MIN_BOUNCE_EVENT_SPEED`.
- **ECS plumbing a scene-based game never names:** `ScheduleSystem`, `IntoSystem`, `IsResource`, `Mutable`, `SystemError`, `Schedule`, `ScheduleLabel`, `SystemSet`, `EntityEvent`, `Observer`. Some appear in public signatures, so they may need to stay, but no example uses any of them.
- **Renderer-facing types, legitimate for `Scene::render` and custom passes, which no example uses:** `Gpu`, `BatchCollector`, `SpriteDraw`, `SpriteInstance`, `RenderContext`, `RenderPipeline`, `PassScope`, `FrameInfo`, `pass_ids`, `EffectsManager`. Keep these, but they are candidates for a `ryo2d::render` sub-prelude.

Notable: no example uses `Query`, `Commands`, `Res`, `ResMut`, `MessageReader` or `MessageWriter`. Every example game and demo is written in `Scene` callbacks over `ctx.world` (VERIFIED, `rg -w Query examples` = 0). The whole systems half of the API is taught only by the skills.

#### Names with zero uses outside `src/`, among the 712 checked (all except the hidden `bevy_ecs`), not just a sample

- **Zero uses in `examples/`:** 312.
- **Zero uses in `examples/` and in every skill except `ryo-api`:** 112. They are:
  - ECS: `Mat4`, `DetectChanges`, `DetectChangesMut`, `EntityEvent`, `RemovedComponents`, `IntoScheduleConfigs`, `EntityCommands`, `IntoSystem`, `ScheduleSystem`
  - Input: `PlayerInput`, `PlayerInputMut`, `VIRTUAL_PADS`
  - Audio: `AudioClipLoader`, `MixerLoader`, `MusicLoader`, `SoundLoader`, `DistortionKind`, `EqKind`, `FocusLoss`, `MusicJoinError`
  - Graphics and cameras: `AnimatedSprite`, `CameraBounds`, `RenderTarget`, `TilePart`, `PlaybackState`, `DebugPen`
  - Physics and gameplay: `JointKind`, `read_move_bindings`
  - Assets: `AssetSettings` and 8 loaders
  - Post-processing, trails, particles: `PostProcessEffect`, `TrailPoint`, `AttractorType`, `ColorRange`, `CurveKey`, `GradientKey`
  - Skeleton: `BoneData`, `IkConstraint`, `SlotData`, `SpringConstraint`, `SkeletonTrackEntry`, `TransformConstraint`
  - Tilemaps: `IntGridKey`, `LayerRef`, `TileTransformations`, `URect`, `WangColor`, `WangTile` and 4 loaders
  - Render, config, preferences: `LutError`, `WorkspaceConfig`, `parse_resolution`
  - UI: `UiLook`, `FocusRing`, `Metrics`, `Palette`, `TextLook`, `TextRoles`, `ThemeError`, `ThemeFont`, `ThemeSoundSource`, `UiArg`, `UiInput`, `UiNodeKind`, `UiSounds`, `WidgetLooks`, `WidgetState`
  - Errors and state machines: `EngineError`, `ImageError`, `TransitionError`, `TransitionResult`
  - Networking: 37 names (all of replication except `Replicated`/`NetworkEntityBuilder`, the action functions, `InputBuffer`/`InputProcessor`/..., `IceServer`, `LOCAL_HOST_ID`, the error/result aliases)
- Many of the 112 are legitimate (error types, enums named in fields). The cut-candidates are the loaders, the network wire types and functions, `read_move_bindings`, the leaked modules, and the ECS plumbing.

#### Collisions in a glob import (VERIFIED: the names are exported; the effects are standard Rust glob rules)

- An explicit `use` beats the glob, so nothing fails to compile. The cost is confusion: a game file that writes `Path::new("x")` or `Command::new("git")` without its own import gets the navigation or console type and a baffling error.
  - With std: `Path` (navigation), `Command` (console), `Add` (an observer event, vs `std::ops::Add`).
  - With common crates or concepts: `Image` (vs the `image` crate, which examples depend on), `Rect`/`Color` (ui), `Span` (text, vs tracing), `Channel` (network, vs mpsc/crossbeam), `Event` (bevy's observer event, beside `AssetEvent`, `UiEvent`, `MapEvent`, `NetworkEvent`, which are messages or other things), `Trigger` (a gamepad trigger), `Direction` (input), `Insert`/`Remove`.
- Within the engine:
  - The prelude must alias 40 skeleton names (`lib.rs:233-254`) plus `Align as ParticleAlign` and `ui::Look as UiLook`. That shows the flat namespace is already saturated.
  - `Transition` (scene) vs `TransitionError`/`TransitionResult` (state machine) read as one family but are not.
- Good: no std-prelude name is shadowed (`Option`, `Result`, `Error`, `Vec`, `Box`, ...). `Duration` and `Instant` are not exported.

---

### Q2. Public outside the prelude

#### Top-level paths (VERIFIED, `src/lib.rs`)

| Path | Hidden? |
|---|---|
| `ryo2d::prelude` | no |
| `ryo2d::core` (`lib.rs:50`), the whole engine | **no** |
| `ryo2d::ecs` (= `core::ecs`), `ryo2d::logging` (= `core::logging`), `ryo2d::testing` (native) | no; inside `testing`, 22 doc-hidden helpers |
| `ryo2d::tooling` | `#[doc(hidden)]` (`lib.rs:54`) |
| `ryo2d::bevy_ecs` | `#[doc(hidden)]` (`lib.rs:86`) |
| `ryo2d::wgpu`, `ryo2d::project!`, `ryo2d::DEV_TOOLS`, `ryo2d::puffin` (feature `profiler`) | no |
| Crate-root macros (`#[macro_export]`): `trace`, `debug`, `info`, `warn`, `error`, `warn_once` (`logging/macros.rs`), `profile_function`, `profile_scope` (`profiler.rs`) | no |
| `ryo2d::logging::log` (the `log` crate) | `#[doc(hidden)]` |

The crate has 86 `#[doc(hidden)]` attributes, 42 of them in `testing/headless.rs`.

#### Reachable through `ryo2d::core` (VERIFIED)

- 86 of 525 module files are reachable, meaning every ancestor `mod` is `pub`. Most modules are private or `pub(crate)` and re-export what they mean to (5,326 `pub(crate)` occurrences), which is good practice inside `core`.
- About 211 names can be reached as `ryo2d::core::<module>::<name>` but not from the prelude. Worst modules:
  - `testing`: 38, intended (it is `ryo2d::testing`).
  - `skeleton`: 26, the unprefixed originals of the prelude's aliases (`Attachment`, `Constraint`, `Timeline`, `Region`, ...), plus `MAX_IK_BONES`/`MAX_CONSTRAINTS` and `Frame`.
  - `ui`: 20 (`Container`, `Button`, `Checkbox`, `ChoiceList`, `Custom`, `Dropdown`, `ImageWidget`, `List`, `Modal`, `Prompt`, `Radio`, `Rebind`, `Scroll`, `Slider`, `Slot`, `Tabs`, `TextInput`, `Toggle`, `UiConsumed`, `UiTweenCallback`). These are builder return types that games need. A gap.
  - `logging`: 13, intended (`ryo2d::logging`).
  - `capture`: 9 (`CaptureState`, `CapturedFrame`, `write_png`, `read_texture_rgba`, ...): engine internals.
  - `network`: 9, including the debug helpers `warn_if_not_dirty` and friends (`network/debug.rs:60-176`).
  - `diagnostics`: 8 (`DebugConfig`, `FrameTimings`, `DebugStats`, `colors`, `time_block`).
  - `schedule`: 8 (`EngineSchedules`, `SceneSchedules`, the six labels).
  - `tilemap`: 8 (`padded::*`, doc-hidden, and `edit_schedules`, doc-hidden).
  - `graphics`: 7 (`WgpuRenderer`, `SpriteGpuRenderer`, `RendererSettings`, `SPRITE_SHADER`, `get_sprite_effect`, ...: renderer internals).
  - `windows`: 7 (`LoggerWindow`, `ProfilerWindow`, `DevWindowRenderer`, ...).
  - `navigation`: 7 (steering functions and `PathfindingState`).
  - `systems`: 6 (`update_tweens`, `animate_sprites`, `register_juice_systems`, ...).
  - `audio`: 6 (`AudioEngine`, `Playable`, the doc-hidden log).
  - `messages`: 5 (`register_message`, `update_messages`, `clear_messages`, `register_engine_messages`, `SceneMessages`).
  - `gameplay`: 4 (system functions and `register_gameplay_systems`).
  - `profiler`: 4, `shaders`: 4, `time`: 3 (clocks, a gap), `engine`: 2 (`Engine`, `EngineConfig`), `scene`: 2 (`SceneManager`, `PhysicsPaused`).
- Who uses this route (VERIFIED):
  - Integration tests: `register_engine_messages`, `register_gameplay_systems`, `register_juice_systems`, `EngineSchedules`, `PhysicsPaused`, `asset::pump`, `CaptureError`, `HeadlessError`, profiler helpers.
  - Benches: `Engine`, `SpriteGpuRenderer`, `edit_schedules`.
  - Examples (13 imports): `AudioLogKind`/`AudioLogEntry` ×7, `network::NetworkError` ×3 (redundant: it is in the prelude), `network::action::{ActionContext, NetworkAction}` (also redundant), `scene::PhysicsPaused` ×2, `tilemap::padded` ×1.
  - `ryo2d-procgen`: `core::navigation::{NavigationGrid, CellState}`, both also in the prelude.
  - CLI: `core::config::Workspace` (4 files).
  - Derive: `::ryo2d::core::config::ProjectFile` (`crates/ryo2d-derive/src/lib.rs:436,441`).
  - Skills: `ryo-api` SKILL.md:679 (`Playable`), 1390-1391 (`ReleaseConfig`, `ProjectFile`), 1468 (UI builders), 1775-1776 (`AudioEngine`, `AudioLogKind`); `ryo-audio`:487; `ryo-profiler`:59 (`FrameTimings`).

#### Could be `pub(crate)`, per module

- In reachable files, **43 free items** are not in the prelude and are referenced nowhere outside `src/`. The worst are `network/debug.rs` (8), `windows/*` (6), `graphics/renderer.rs` and `graphics/sprite_gpu.rs` (6), `tilemap/padded.rs` (4), `time.rs` (3, the clocks: these should be exported, not hidden), `messages/mod.rs` (3), `capture` (2), `schedule` (2), `config/workspace.rs` (2) and `cursor.rs` (2).
- **About 31 more** are used outside only by tests or benches (`register_*`, `EngineSchedules`, `Engine`, profiler and logging helpers). These belong in a doc-hidden tooling module, not public `core`.
- **92 `pub` free items sit in private modules.** They are unreachable, so harmless, but `unreachable_pub` would flag them. Over all of `core`, 3,212 of 4,119 `pub` items (free and associated) are in unreachable files.
- No lint enforces any of this: there is no `#![warn(missing_docs)]` or `unreachable_pub` (VERIFIED, grep of `lib.rs` and `Cargo.toml`).

#### Stated rule (VERIFIED)

- `src/core/AGENTS.md:12`: "**Minimal public surface** - expose only what users need via the `lib.rs` prelude; internals stay private".
- `.claude/skills/ryo-engine-dev/SKILL.md` "Workspace" and "Public API" (around lines 159-176): "games use only `ryo2d::prelude::*` (plus `ryo2d::testing`)"; "Export from the prelude what games spawn, query, implement or store"; "Keep engine plumbing out: system functions, `SceneManager`, renderers, registration helpers"; "ECS items arrive through the `crate::core::ecs::*` glob, so anything `pub` in `ecs/mod.rs` is public".
- `docs/architecture/overview.md:17`: the CLI reaches internals "only through the doc-hidden `ryo2d::tooling`". This is false: 4 CLI files use `ryo2d::core::config::Workspace`.
- The code breaks the rule in three ways: `core` is public; `read_move_bindings` is a system function in the prelude; the glob leaks `propagate`/`interpolate`.

---

### Q3. Prelude vs the `ryo-api` skill (1,792 lines)

- **Prelude to skill (VERIFIED):** 711 of the 713 visible names appear in `ryo-api/SKILL.md` as whole words. The two missing are `world_ext` and the hidden `bevy_ecs`. 707 appear inside a backtick span; `Pool`, `RenderStyle`, `kernel` and `pooling` appear only in code blocks or prose. In this direction the agreement is essentially complete.
- **Skill to prelude (VERIFIED by reading each hit):** about 520 capitalised identifiers in backticks are not prelude names, but nearly all are enum variants (`Phase::PreUpdate`, `Easing` cases, error variants, `KeyCode` keys). The real types the skill documents that the prelude does not export:
  - Signature types reachable only through `core`: `GameClock`, `RealClock`, `FixedClock` (SKILL.md:311-317), `Playable` (658, 674, 679), the UI builders (`Container`, `Button`, `Slider`, `List`, `Scroll`, `Dropdown`, `Checkbox`, `Radio`, `Tabs`, `TextInput`, `Modal`, `Prompt`, `ImageWidget`, `Slot`, `Toggle`, `Rebind`, `ChoiceList`, `Custom`; 1468 and on), `PhysicsPaused` (907), `ProjectFile`, `ReleaseConfig`, `DebugConfig` (540, 1390-1391), and the original skeleton names (`TransformMix` at 1139, `Attachment`, `Region`).
  - External types re-exported nowhere: winit's `MouseScrollDelta` (648, in `InputEvent`), `image::RgbaImage` (1147, 1755), `SystemParam` (672, 1161: named as a concept only).
  - In `ryo2d::testing` or `ryo2d::logging`, which is correct: `HeadlessEngine`, `UiHarness`, `StepOutcome`, `MemorySaves`, `LogCapture`, `LogRecord`, `LevelFilter`, `SheetOptions`, `SheetSkeleton`, `SheetError`, `UiCacheStats`, `UiRenderStats`, `AudioLogEntry`/`AudioLogKind` (doc-hidden).
- Net: the skill is accurate. The mismatches are in the code: it tells agents to name `ryo2d::core::…` paths because those types were never exported.

---

### Q4. Layering inside `src/core`

#### Dependency table (VERIFIED: `crate::core::X` paths in non-test, non-comment code; counts are lines)

```
asset       -> audio(10) ecs(13) error graphics(6) hash logging messages particles(3) render skeleton(5) text(4) tilemap(8) ui(8)
audio       -> asset(10) config ecs(10) graphics hash time
capture     -> error logging
config      -> diagnostics error graphics lighting logging ui
console     -> asset capture diagnostics ecs engine(3) logging scene(4) settings text time ui(4)
cursor      -> ecs
diagnostics -> ecs graphics physics render skeleton text ui
ecs         -> asset(2) graphics(2) particles render shaders skeleton ui(5)
engine      -> (34 modules)
error       -> graphics
gameplay    -> ecs input messages physics schedule time
graphics    -> asset(22) capture ecs error hash physics render(20) shaders(7) state_machine text(7) time ui(3)
input       -> ecs
input_script-> input
lighting    -> ecs graphics hash render shaders ui
messages    -> ecs gameplay input particles physics saves settings skeleton text tilemap ui
navigation  -> ecs physics state_machine tilemap
network     -> ecs input
particles   -> asset ecs graphics hash messages physics render time ui
physics     -> diagnostics ecs hash render scene schedule time ui
render      -> asset ecs graphics(46) hash lighting shaders(15) skeleton text tilemap trail ui(18)
saves       -> ecs logging settings
scene       -> (22 modules)
schedule    -> ecs
settings    -> audio config ecs input lighting saves
shaders     -> asset ecs graphics logging
skeleton    -> asset audio diagnostics ecs graphics hash particles render time ui(8)
systems     -> asset ecs graphics messages schedule text time trail ui
testing     -> (23 modules)
text        -> asset ecs graphics hash render time ui(8)
tilemap     -> asset(19) ecs(19) gameplay graphics hash(15) lighting logging messages navigation physics(17) render schedule time ui(11)
time        -> ecs
trail       -> asset ecs graphics render ui
ui          -> asset(22) audio clipboard diagnostics ecs(27) graphics(19) hash input(13) logging messages render(22) text(28) trail(5)
window      -> config ecs
windows     -> clipboard graphics logging text
hash, logging, clipboard, profiler, state_machine -> nothing
```

#### Cycles (VERIFIED)

- One strongly connected component covers 35 modules: every module except `hash`, `logging`, `clipboard`, `profiler`, `state_machine` and `network`.
- 41 mutual pairs: asset with audio, ecs, graphics, particles, render, skeleton, text, tilemap and ui; console–engine; console–scene; diagnostics with physics, skeleton and ui; ecs with graphics, particles, render, shaders, skeleton and ui; engine–testing; error–graphics; gameplay–messages; graphics with render, shaders, text and ui; lighting–render; messages with particles, tilemap and ui; navigation–tilemap; physics–scene; render with skeleton, text, tilemap, trail and ui; saves–settings; text–ui; trail–ui.

#### Edges that look wrong (VERIFIED, file:line)

- **`Color` and `Rect` live in `ui`.** That is the root of most `X -> ui` edges. Fifteen modules import `ui` only, or mostly, for `Color`, `Rect` or `Anchor`: `ecs/lerp.rs:9`, `ecs/tween.rs:29`, `ecs/renderable.rs:48`, `ecs/material.rs:58`, `ecs/sprite_effects.rs:25`, graphics, lighting, particles, physics, skeleton, systems, trail, tilemap, text, diagnostics, console.
- **`ecs` (the foundation) reaches up:**
  - `ecs/renderable.rs:44-48`: `asset::{Assets, Handle}`, `graphics::{Image, RenderTarget, TileDirection}`, `render::batch::{BlendMode, Filter}`, `ui::Color`.
  - `ecs/material.rs:56-58`: `asset`, `shaders`.
  - `ecs/world_ext.rs:7-9`: `graphics::MainCamera`, `particles::ParticleEmitter`, `skeleton::{Skeleton, skip_sockets}`.
- **`messages/mod.rs`:**
  - `register_engine_messages` (`messages/mod.rs:97-131`) imports nine feature modules: physics (line 19), particles, skeleton, gameplay, text, ui, tilemap, saves, settings and input (lines 113-131).
  - `messages/builtin.rs` is now clean: it imports only `ecs::kernel::{Entity, Message}` (line 3). The audit's `events/builtin.rs` problem is gone.
- **`error.rs:36`:** `EngineError::Gpu(#[from] graphics::GpuError)`. The audit's error → wgpu/image/network::replication edges are gone; this one remains.
- **`asset` registers every feature's types:**
  - `asset/mod.rs:57-86` registers `ui::Theme` and `ui::UiFile`, and lines 64-69 register the tilemap types.
  - `asset/loaders/*` hold the loaders for audio, skeleton, theme, particles, tilemap and ui files.
  - So asset ↔ (audio, particles, skeleton, text, tilemap, ui, graphics) are all cycles.
- **`physics` reaches up:**
  - `physics/sync.rs:44`: `scene::PhysicsPaused`. The resource lives in `scene`.
  - `physics/debug.rs:11-13`: `diagnostics`, `render`, `ui`.
- **`graphics` reaches sideways:** `graphics/tile.rs:29` takes `physics::Collider` (composite tiles); `graphics/animation.rs:47` takes `state_machine::StateMachine`.
- **`settings` imports `audio` and `lighting`:** `settings/resource.rs:9,13`, for `VolumeKind` and `ShadowQuality`. Saves and settings form a cycle.
- **`tilemap` imports `gameplay`:** `tilemap/mod.rs:122` orders the stairs `.before(gameplay::apply_kill_zones)`. This is documented and deliberate (`gameplay/AGENTS.md:11`). Tilemap ↔ navigation is a cycle: `tilemap/view.rs:17,612-633` against navigation's tilemap imports.
- **`console` imports `engine`:** `console/dispatch.rs:16`, `console/builtins.rs:19,204`.
- **`engine` imports `testing`:** `engine/mod.rs:1089`, `run_offscreen_frames` uses `testing::shared_gpu`.
- **Low-level modules are clean:** `time`, `input`, `schedule`, `cursor` and `window` depend only on `ecs` (and `config`), and `hash`, `logging` and `profiler` depend on nothing.

#### Written intended layering

- No module-level layering exists. These are the only statements (VERIFIED):
  - Crate level: "Dependencies point toward the core" (`AGENTS.md:46`, `overview.md:17`). This holds: `src/` uses no crate in `crates/` except the `ryo2d-derive` proc macro.
  - `gameplay/AGENTS.md:7`: "`gameplay` depends on `physics`, never the reverse". This holds: physics imports nothing from gameplay.
  - `ryo-engine-dev`: "New kernel types go through `ecs/kernel.rs`". This holds.
- Fix sequence:
  1. Move `Color`/`Rect` (and `Anchor`, already in `ecs`) to a foundation module (S-M). This breaks about 15 edges.
  2. Move `PhysicsPaused` to `physics` or `schedule`, and `GpuError` into `error` (S).
  3. Give each feature module a `register(world, server)` that adds its own messages and assets, called by `engine` (M). This breaks the `messages` → feature and `asset` → feature cycles.
  4. Write the intended layers into `src/core/AGENTS.md` and check them with a script that reads the imports in `./dev check` (S).

---

### Q5. Messages (VERIFIED)

There are 32 public message types (`derive(Message)`; there is no manual `impl Message`). All are registered: 31 in `register_engine_messages`, and `AssetEvent<T>` per asset type at `asset/server.rs:321`.

| Type | Written by (non-test) | Read in examples (files) |
|---|---|---|
| CollisionStarted, CollisionStopped | physics/tiles.rs, tilemap/collision.rs, physics/sync.rs | 3, 1 |
| TriggerEntered, TriggerExited, ContactForce | physics/sync.rs | 3, **0**, 1 |
| JointBroken | physics/joint.rs, sync.rs | 1 |
| TweenStarted, TweenCompleted | systems/tween.rs | **0**, 1 |
| KnockbackStarted, KnockbackFinished | gameplay/knockback.rs | 1, 1 |
| SquashStretchStarted, SquashStretchFinished | systems/squash_stretch.rs | 1, 1 |
| ParticleCollision | particles/forces.rs:222 (`write_message_batch`) | **0** |
| EmitterFinished | particles/step.rs:590 | **0** |
| SkeletonEvent, SkeletonTrackEvent | skeleton/system.rs | 1, **0** |
| MovementEvent | gameplay/platformer.rs, top_down.rs | 2 |
| PickedUp, Killed, CheckpointReached | gameplay/zones.rs | 3, 2, 1 |
| TextRevealed | text/world.rs | **0** |
| UiEvent, UiReloaded, UiListBind | ui/nodes/draw.rs and events.rs, reconcile.rs, list.rs | **0**, 5, 1 |
| MapEvent, FloorChanged, ChunkEvent | tilemap/spawn.rs, stairs.rs and floors.rs, stream.rs | 9, 2, 4 |
| SaveFinished | saves/view.rs | 3 |
| SettingsSaveFailed | saves/view.rs:312 | **0** |
| PlayerJoined, PlayerPadLost | input/players.rs, engine/frame.rs | 1, 1 |
| AssetEvent<T> | asset/pump.rs:310-361 | 5 |

- **Defined and never written: none.** The audit counted at least 14.
- Every type is documented in 2 to 7 skill files.
- The eight types no example reads are all documented and are engine-written, so they are legitimate API.
- Minor: `ParticleCollision` is registered twice, at `particles/forces.rs:221` and `messages/mod.rs:113`. Re-registering is a no-op by design (`messages/mod.rs:64-67`).

---

### Q6. Cargo features and dependencies

#### Features (root `Cargo.toml`)

| Feature | What it gates |
|---|---|
| `default-fonts` (default) | The embedded fonts. Can be switched off |
| `dev-tools` | Console, dev windows, debug keys, the log ring in a release build (debug builds always have them, via `src/build.rs`) |
| `profiler` | `puffin`, and turns on `dev-tools` |
| `matchbox` | `matchbox_socket` (WebRTC) |

What a game cannot switch off (VERIFIED):
- **Networking**: `renet` and `renet_netcode` are non-optional native deps, and `pub mod network` is behind `cfg(not(wasm32))` only (`core/mod.rs:17-18`).
- Audio (kira, symphonia, cpal), physics (rapier2d), gamepads (gilrs).
- The file watcher: `notify` is always native, so `asset/watch.rs` is in release builds too (`asset/mod.rs:25-26`).
- Of these only networking is clearly a "some games" feature by the engine's own rule.

#### Declared but unused (VERIFIED, grep of every dependency name in `src/`, `tests/` and `benches/`)

- `half`: its last use was removed in 909f4c00.
- `bitflags`: no use.
- `getrandom_02` (wasm) has no code use. That is deliberate: it enables the `js` feature.
- Every other dependency is used.

#### Duplicate versions in `Cargo.lock`, for the heavy crates

- `wgpu` 30.0.1, `winit` 0.30.12, `image` 0.25.9: one version each. Good.
- `nalgebra`: 0.34.2 (from `fdsm` 0.8, the MSDF generator) and 0.35.0 (from `rapier2d`). VERIFIED.
- `glam`: the engine uses 0.31; kira 0.12.6 needs 0.34; `bevy_reflect` lists 0.33 but is optional and not built (no fingerprint). The lock lists 21 glam versions because `nalgebra 0.34.2` lists convert-glam014 to 032. `target/debug/.fingerprint` shows 9 glam builds across profiles, so the compiled set is smaller (SUSPECTED; it depends on feature unification).
- `image` default features pull `ravif` → `rav1e`, an AVIF encoder, and `rav1e` fingerprints are in `target/` (VERIFIED). The engine only decodes. `default-features = false` with explicit formats saves a heavy build for every game. `ryo2d-cli` and `demo-kit` also use default `image`.
- Transitive and harmless: `rand` 0.8 (engine, ggrs, noise) and 0.9 (via rav1e); `thiserror` 1 and 2; `bitflags` 1 and 2.

#### Optional crates (VERIFIED)

- **`ryo2d-procgen`** uses the engine in `tilemap.rs` (prelude: `TileMap`, `IVec2`) and `grid.rs`/`config.rs`, through `ryo2d::core::navigation::{NavigationGrid, CellState}` (`grid.rs:6`, `config.rs:162-163`), although both are in the prelude.
- **`ryo2d-inventory`** uses the engine in one file, `world.rs` (`Component`, `World`, `Entity`, `Transform`, about 60 lines). Everything else is plain Rust plus serde.
- Both depend on all of `ryo2d`, but a game has the engine anyway, so the cost is negligible. Inventory could drop the dependency by putting `world.rs` behind a feature, if it should be usable on a server. Not worth doing now.

---

### Q7. Dead and legacy code (VERIFIED, non-test code under `src/`)

| Marker | Count |
|---|---|
| `TODO`, `FIXME`, `HACK`, `XXX`, `todo!`, `unimplemented!`, `#[deprecated]`, "deprecated" | **0** |
| `allow(dead_code)` | 47 |
| `expect(dead_code, reason = …)` | 4 (saves/mod.rs:17, engine/mod.rs:2544, console/mod.rs:206 and 417) |
| `allow(unused_*)` | 1 (`ui/nodes/bindings.rs:295`, `cfg_attr(not(debug_assertions))`) |
| "legacy" | 10 |

- Of the 47 `allow(dead_code)`, 34 are `cfg_attr(target_arch = "wasm32", …)`, the rest `not(test)`, `not(debug_assertions)` or `not(feature = "matchbox")` gates. Only 2 are plain:
  - `ui/file/document.rs:64`: a handle field kept to hold images alive. Legitimate.
  - `text/layout.rs:93`: "Read by the UI's tests". Could be `cfg(test)`.
  - Per module: graphics 16, engine 9, audio 4, network 4, the rest 1-2 each.
- "legacy": 9 in `saves/versions.rs` and `saves/container.rs` (reading the old save format, legitimate) and 1 in `windows/profiler_window.rs:42` ("Legacy scope colors").
- "old " (162 hits) is ordinary English ("the old value") and nothing to act on.

#### Public items with zero references (VERIFIED: the name occurs only at its definition across `src/`, `examples/`, `tests/`, `crates/` and `benches/`)

- 70 pub items outside network, and 14 inside network.
  - Most are small builder or setter methods that the skills document but nothing exercises: `Time::set_max_delta`, `CharacterController::with_max_slope`/`with_snap_to_ground`/`with_skin`, `apply_force_at`, `EngineBuilder::game_settings_versioned`, `ShadersManager::disable_crt`, ...
  - Untested public API is a doc-rot risk.
- The 20 in no skill either:
  - `CursorHotspot` (cursor.rs:127)
  - Trail setters `set_lifetime`, `set_fade_distance`, `set_texture`, `set_texture_mode`, `set_tile_length` (trail/trail.rs:711-815)
  - `right_stick_x` (input/devices.rs:367)
  - `FULLSCREEN_QUAD` (shaders/mod.rs:65), `texture_a_view` and `texture_b_view` (shaders/pipeline.rs:1520, 1530)
  - `pixel_buffer_mut` (windows/dev_window.rs:321)
  - `SceneManager::transition_progress`, `top_mut` and `debug_stack` (scene/manager.rs:256, 680, 686)
  - `game_texture_view` (graphics/renderer.rs:600), `clear_cache` (graphics/sprite_gpu.rs:1105)
  - `_SCROLLBAR_THUMB_HOVER` (console/mod.rs:192, "for future drag support")
- Game-specific constants in the engine's `Color` (`ui/types.rs:78-84`): `HEALTH_RED`, `MANA_BLUE`, `STAMINA_GREEN`, `XP_GOLD`, `PANEL_BG`, `PANEL_BORDER`. `MANA_BLUE`, `PANEL_BG` and `PANEL_BORDER` are referenced nowhere.
- Rustdoc: no `missing_docs` lint. A rough check finds a handful of prelude types without a `///` (for example `PoolConfig` and `PoolStats` at `ecs/pooling.rs:24,44`), and about 8% of pub methods under `core` (including methods on private types) without one. SUSPECTED: the counts are approximate, because the check only looks at the line above the item.

---

### Already good

- The audit's specific complaints are fixed: procgen, inventory, raycast and the legacy collision system are out of the prelude; `events/builtin.rs` is gone, and `messages/builtin.rs` depends only on `ecs`; there are no dead message types; `error.rs` no longer reaches into wgpu, image or network.
- `ryo-api` mirrors the prelude almost perfectly (711 of 713 names). The mismatches are code gaps, not skill rot.
- The source is very clean of debris: no TODO, FIXME or `#[deprecated]`, and the dead-code allows are platform gates with reasons.
- Single versions of wgpu, winit and image; the crate-level direction holds (core → only `ryo2d-derive`); `tooling` and test hooks are doc-hidden.
- Inside `core` the default is `pub(crate)` (5,326 uses) with re-exports at module roots, so most of the 4,119 `pub` items cannot be reached from outside. The leak is the handful of `pub mod` chains plus `core` itself being public.
- `network`, though parked, is already isolated: no module imports it, so extracting it later is mechanical.

### Suggested order for the clean-up design

1. Hide `core` (`#[doc(hidden)]`), and move the CLI, test and derive needs to `ryo2d::tooling` (S, then M).
2. Fill the gaps (clocks, `Playable`, UI builders, `MouseScrollDelta`, audio log and `RgbaImage` in `testing`) (S).
3. Trim the prelude: loaders, system functions, leaked `ecs` modules (make them `pub(crate)` or stop the glob), network wire types; fix the colliding names (M).
4. Move networking to a crate or a feature (M; at its rethink).
5. Layering: `Color`/`Rect` to a foundation module, `PhysicsPaused` and `GpuError` moves, per-module registration, a written layer map with a check script (M-L).
6. Housekeeping: drop `half` and `bitflags`, trim `image` features, remove the 20 orphans and the game colours (S).


---

## File sizes, where things live, and whether the documentation is true

Branch `main` at 2c996753, read-only. Nothing in the repository was changed, cargo was not run, and no git command that changes state was run.

Tags: **VERIFIED** means I read the code or file. **SUSPECTED** means inferred and not fully checked. Sizes: S is under 200 lines changed, M under 1,000, L more. Findings are ranked by what they cost an agent or a maintainer.

---

### Ranked findings (summary)

| # | Finding | Cost | Fix idea | Size |
|---|---------|------|----------|------|
| 1 | `./dev test` does not run "all tests" as root AGENTS.md says. `test:all` also skips 17 test targets, among them the 3,885-line `tests/skeleton.rs` GPU suite | An agent's "before finishing" check misses whole suites | Make `test` or `test:all` run `cargo test --workspace` (plus `--include-ignored`), and fix the root table | S |
| 2 | `audio/engine.rs`: 6,521 code lines, with one `impl EngineState` of about 3,960 lines | The largest file by far, and an agent cannot hold it | Split into `audio/engine/{manager,voices,mixer_apply,reloads,play,music,update,log,test_hooks,room}.rs` | L (mechanical) |
| 3 | Inline test modules dominate the large files: 22 files hold at least 1,500 inline test lines each (about 61k lines in all), and `tilemap/tiled/mod.rs` is 15 code lines plus 3,126 test lines | Files read as 2 to 4 times their real size, so an agent opens 8k lines to change 2.6k | Move test modules of 1,500 lines or more to sibling `tests.rs` files (the codebase already does this in 12+ places) | L lines, S risk |
| 4 | `systems/` is a leftover, and `ecs/` is a grab bag. Juice components live in `ecs/` and their systems in `systems/`. Knockback's component is in `ecs/` but its system is in `gameplay/`. `Renderable`, `material` and `sprite_effects` sit in `ecs/` | Finding the code for one feature means looking in 2 or 3 places, and the engine-dev skill misdescribes `systems/` | Move each system beside its component (or into one `juice/` module) and remove `systems/` | M |
| 5 | The `graphics/` and `render/` boundary is stated but not kept. Imports run both ways (graphics to render: 22 lines in 8 files; render to graphics: 76 lines). Renderers live in both. `graphics/mod.rs` docs are stale. Draw order is documented twice | Agents put new GPU code in either place, and the two draw-order texts can drift | Restate the boundary (resources and components vs. the frame), move `TexKey`/`SlotPage` to one side, fix the mod doc | M (doc and small moves); L for a real merge |
| 6 | `testing/` (the public harness) also holds about 7,000 lines of private `#[cfg(test)]` GPU tests in 8 files, plus a production feature (`sheet.rs`, used by `ryo2d sheet`) | The public module's folder hides what is API | Move the GPU tests to `testing/gpu_tests/` (or beside their modules); keep `sheet.rs` but say why it lives there | S to M |
| 7 | Old integration tests repeat the unit tests (knockback, squash_stretch, tweening, trail, transform, y_sort: about 2,300 lines) | Double maintenance, and old naming that contradicts the notes' rule-naming | Delete the duplicates and keep only the tests that go through the engine | S to M |
| 8 | `docs/backlog/follow-ups.md`: 1,195 lines, 33 sections, about 190 bullets. Of 11 items sampled, 4 are already fixed and 1 cites a file that no longer exists | Agents chase fixed bugs | Triage the sections from 4a-4h and earlier against the code | S to M |
| 9 | Stale facts in skills and notes: 3 dangling names (2 in notes, 1 in a skill), a wrong `systems/` row, the "nothing in src uses crates/" claim, an incomplete benches list, missing profiler scopes, the "trail renderer" in the overview, `core/AGENTS.md` saying input/ has no notes | Small, but agents believe them | Edit the lines | S |
| 10 | History and progress labels in notes ("4g's profile", "sub-project 3b", "6a's dense grid", review dates): about 16 places in 8 files | Notes are meant to state rules | Remove or move them to `docs/backlog` records | S |
| 11 | Repository leftovers: `build.sh`/`build.ps1` (dead, print `target/release/ryo2d-demo`); empty untracked `src/cli/` and `src/bin/`; coverage's `--ignore-filename-regex="cli"` (a leftover from `src/cli`, and it now excludes `clipboard.rs` and the audio clip files); stale `docs/research/RESEARCH.md` | Confusion, and wrong coverage | Delete; change the regex to nothing (coverage is `--lib` only) | S |
| 12 | Examples: `embedded()` is copied identically in 6 examples; demo layout is mixed (26 demos keep `main.rs` at the crate root, 14 under `src/`); some demos overlap (bloom vs. look; lighting, lighting-volumetric and shadows) | Minor | Add `MemorySource::from_static(&[(&str, &[u8])])` and pick one layout | S |
| 13 | Loose top-level files: `input_script.rs` belongs in `input/`; `window.rs`, `cursor.rs`, `engine/window.rs` and the dev-tool folder `windows/` share a name; `config/AGENTS.md` Gotchas documents frame timings, which belong to `diagnostics/` | Minor navigation cost | Move `input_script.rs` into `input/script.rs`; rename `windows/` to `dev_windows/`; move the timings paragraph | S |

**What is good and should be left alone:**
- The nested notes cite real code. I checked 9,110 backticked names (file names, function, type and test names) across 39 notes. Only 2 names in notes are truly dangling. Every `docs/...` path cited anywhere exists.
- `docs/plans/` is empty, as the rule says.
- No stray generated files are tracked: no `*.log`, no `data/`, no PNGs outside assets, docs or fixtures.
- `dev.sh` and `dev.ps1` offer the same commands.
- The `config/` vs. `settings/` boundary is clear and stated.
- The engine-development skills on disk are current: no hecs, no `engine.rs`, no `ecs/components.rs` description, no raycast pass, no `src/cli/AGENTS.md`.
- Crates are small (largest file 926 lines).
- The demo standard is followed in the samples.

---

### 1. File sizes

#### Method

A script walks every `.rs` file under `src/` and `crates/`.
- A file is **all test** when its parent declares it as `#[cfg(test)] mod x;` (also `cfg(all(test, …))`, but never `not(test)`). Children of a test file count as test too.
- **Inline test** lines run from a `#[cfg(..test..)]` line followed by `mod x {` to the closing `}` at the same indentation. rustfmt guarantees that indentation.
- A first version used brace counting, and raw strings with quotes broke it (it gave `tilemap/spawn.rs` 173 test lines; the real figure is 2,121). The indentation method replaced it.
- Test *items* outside test modules (for example, the many `#[cfg(test)]` hooks inside `audio/engine.rs`) count as code. Code figures are therefore slightly high.

Spot checks (VERIFIED):
- `audio/engine.rs`: `#[cfg(test)] mod tests` opens at line 6522, and the file ends at line 7808, giving 1,287 test lines. The script says 1,287.
- `physics/tiles.rs`: `mod tests` at 2674 and `mod with_physics` at 4910 run to line 8615, giving 5,941 test lines. The script says 5,941.

Totals: `src/` holds 528 `.rs` files and 403,363 lines, of which 196,212 (49%) are test lines. 73 files exceed 1,500 lines. No file in `crates/` does.

#### Files over 1,500 lines, sorted by non-test lines

| Code | Test | Total | File |
|---:|---:|---:|---|
| 6521 | 1287 | 7808 | src/core/audio/engine.rs |
| 2785 | 0 | 2785 | src/core/engine/mod.rs (its tests are in 4 sibling files) |
| 2674 | 5941 | 8615 | src/core/physics/tiles.rs |
| 2462 | 550 | 3012 | src/core/ui/tree.rs |
| 2362 | 1140 | 3502 | src/core/ui/immediate/context.rs |
| 2047 | 0 | 2047 | src/core/tilemap/stream.rs (tests in stream/tests.rs) |
| 1982 | 1411 | 3393 | src/core/text/engine.rs |
| 1863 | 2262 | 4125 | src/core/ui/nodes/draw.rs |
| 1756 | 180 | 1936 | src/core/render/entities.rs |
| 1729 | 581 | 2310 | src/core/graphics/atlas.rs |
| 1708 | 411 | 2119 | src/core/render/tiles.rs |
| 1692 | 3201 | 4893 | src/core/tilemap/occluders.rs |
| 1675 | 1798 | 3473 | src/core/audio/mixer.rs |
| 1663 | 3402 | 5065 | src/core/skeleton/state.rs |
| 1634 | 2121 | 3755 | src/core/asset/server.rs |
| 1601 | 0 | 1601 | src/core/render/ui_renderer/build.rs |
| 1589 | 300 | 1889 | src/core/physics/world.rs |
| 1583 | 784 | 2367 | src/core/input/actions.rs |
| 1542 | 52 | 1594 | src/core/tilemap/tiled/build.rs |
| 1539 | 35 | 1574 | src/core/shaders/pipeline.rs |
| 1530 | 1619 | 3149 | src/core/skeleton/component.rs |
| 1515 | 66 | 1581 | src/core/ui/nodes/node.rs |
| 1496 | 5453 | 6949 | src/core/skeleton/ik.rs |
| 1481 | 2121 | 3602 | src/core/tilemap/spawn.rs |
| 1465 | 504 | 1969 | src/core/render/text.rs |
| 1453 | 2143 | 3596 | src/core/asset/loaders/skeleton.rs |
| 1390 | 473 | 1863 | src/core/graphics/sprite_gpu.rs |
| 1359 | 2457 | 3816 | src/core/skeleton/validate.rs |
| 1358 | 952 | 2310 | src/core/physics/tiles/outline.rs |
| 1337 | 1870 | 3207 | src/core/ui/nodes/cache.rs |
| 1294 | 2009 | 3303 | src/core/engine/frame.rs |
| 1242 | 530 | 1772 | src/core/ui/file/build.rs |
| 1242 | 2261 | 3503 | src/core/ui/nodes/list.rs |
| 1174 | 626 | 1800 | src/core/tilemap/padded.rs |
| 1165 | 3959 | 5124 | src/core/tilemap/collision.rs |
| 1159 | 497 | 1656 | src/core/text/fonts.rs |
| 1146 | 411 | 1557 | src/core/input/pads.rs |
| 1065 | 751 | 1816 | src/core/ecs/tween.rs |
| 1049 | 1009 | 2058 | src/core/ui/widgets/list.rs |
| 1022 | 839 | 1861 | src/core/tilemap/grid.rs |
| 1019 | 666 | 1685 | src/core/ui/file/document.rs |
| 1008 | 2730 | 3738 | src/core/physics/character.rs |
| 989 | 2946 | 3935 | src/core/physics/sync.rs |
| 924 | 591 | 1515 | src/core/ui/nav.rs |
| 894 | 956 | 1850 | src/core/ui/nodes/reconcile.rs |
| 881 | 752 | 1633 | src/core/ui/layout/engine.rs |
| 869 | 762 | 1631 | src/core/saves/service.rs |
| 856 | 912 | 1768 | src/core/navigation/grid.rs |
| 825 | 701 | 1526 | src/core/tilemap/wang.rs |
| 754 | 2145 | 2899 | src/core/scene/manager.rs |
| 721 | 1277 | 1998 | src/core/skeleton/apply.rs |
| 717 | 920 | 1637 | src/core/network/replication/manager.rs |
| 654 | 2363 | 3017 | src/core/skeleton/constrain.rs |
| 615 | 1000 | 1615 | src/core/gameplay/platformer.rs |
| 599 | 1952 | 2551 | src/core/audio/engine/virtuals.rs |
| 597 | 1180 | 1777 | src/core/lighting/plan.rs |
| 534 | 1672 | 2206 | src/core/skeleton/system.rs |
| 520 | 1071 | 1591 | src/core/skeleton/draw.rs |
| 457 | 1425 | 1882 | src/core/audio/spatial.rs |
| 323 | 1347 | 1670 | src/core/audio/sound.rs |
| 178 | 1357 | 1535 | src/core/tilemap/ldtk/mod.rs |
| 31 | 1628 | 1659 | src/core/audio/system.rs |
| 15 | 3126 | 3141 | src/core/tilemap/tiled/mod.rs |
| 0 | 4817 | 4817 | src/core/render/ui_renderer/gpu_tests.rs (test file) |
| 0 | 3391 | 3391 | src/core/tilemap/stream/tests.rs (test file) |
| 0 | 3365 | 3365 | src/core/engine/tests.rs (test file) |
| 0 | 3301 | 3301 | src/core/render/batch/polyline.rs (test file, see note) |
| 0 | 3009 | 3009 | src/core/ui/nodes/oracle_tests.rs (test file) |
| 0 | 2314 | 2314 | src/core/testing/gpu_world.rs (test file) |
| 0 | 2290 | 2290 | src/core/render/batch/line_cover_tests.rs (test file) |
| 0 | 2081 | 2081 | src/core/tilemap/reload/tests.rs (test file) |
| 0 | 1731 | 1731 | src/core/tilemap/view/tests.rs (test file) |
| 0 | 1502 | 1502 | src/core/tilemap/grid_shape/tests.rs (test file) |

Note: `render/batch/polyline.rs` is declared `#[cfg(test)] mod polyline;` (`render/batch/mod.rs:19-20`). It is the CPU reference builder the GPU line pieces are tested against, and its module doc says so (`polyline.rs:1-11`). The file name reads like engine code, though. An agent looking for the line builder will open it first. Renaming it to `polyline_reference.rs` would cost nothing. VERIFIED.

#### The 15 largest by non-test lines (all VERIFIED by outline and read)

1. **`audio/engine.rs` (6,521 code).** It holds several concerns:
   - the kira `Manager` and web `Unlock` (303-516);
   - sources and playback types (517-1048);
   - the voice table, limits and requests (1048-1447);
   - `AudioEngine`/`EngineState` (1448);
   - then one `impl EngineState` from 1720 to 5683 (about 3,960 lines), which itself holds test hooks (1880-1970, 2521-2620), scopes and emitters (2004-2283), volumes, snapshots and mix (2284-2620), mixer rebuild, retire and ring-out (2621-2960), replay and reloads (2961-3515), play, queue and pending (3516-4060), music (4061-4323), start, filter and limits (4324-5017), the frame update and follow (5018-5550) and the log (5552-5683);
   - spatial `Room`/`Span` (6004-6360).

   **A natural split exists.** It is a clear outlier: the next largest file has under half its code. A sibling `engine/virtuals.rs` already exists, so the folder pattern is set.
2. **`engine/mod.rs` (2,785).** `Engine` (struct at 204, impl 646-1726, about 50 thin crate-internal accessors at 1341-1713) and `EngineBuilder` (1735-2566, with `ResolvedBuild`, `SettingsRead`, `ConsoleSetup`), plus `init_world_resources`/`register_engine_systems`. **Natural split**: `engine/builder.rs` (about 1,000 lines), and perhaps `engine/accessors.rs` for the test and bench reads.
3. **`physics/tiles.rs` (2,674 code, 5,941 test).** The cell model (`TileCell`, `CellShape`, `Cells`, `CellPolygon`, 41-665), `TileColliders` storage, building and spawning (665-1852), and `Boundary`/`TileBuild` (1852-2674). It already has `tiles/{hex,outline,pack,runs,shape}.rs`. **The cheap win is moving the tests out** (69% of the file). After that, `tiles/cells.rs` is a natural piece.
4. **`ui/tree.rs` (2,462).** Subtree, node and draw data (38-281), `ResolveCx` resolution (281-802), `Placing` (802-1242), `CopyAt` (1242-1527), re-resolve, keep and capture (1527-1818), slots, nine-slice and text placement. **Splittable** into `tree/{data,resolve,place,copy,capture}.rs`, but it is cohesive ("the subtree and its resolution"). Low priority.
5. **`ui/immediate/context.rs` (2,362).** One `UiContext` impl (411-2364): scope, ids, focus and nav (483-905), node and tape building (1003-1460), clips (1587-1730), drawing primitives and text (1739-2348). **Natural split**: `context/{tree_build,clip,draw}.rs` as further `impl UiContext` blocks. follow-ups.md:1169 already asks for this ("context.rs (~4.5k lines) … want splitting"); it is now 3.5k.
6. **`tilemap/stream.rs` (2,047).** Chunk data and `SavedChunks` (94-490), the components `MapStream`, `StreamAnchor`, `ChunkOwned` and `ChunkEvent` (490-755), `StreamWork` (755-1657), and chunking geometry (1657-2047). **Natural split**: `stream/{saved,work,chunking}.rs`.
7. **`text/engine.rs` (1,982).** `TextEngine` (85-1232), span runs and placement (1232-1455), `RevealClock` (1455-1572), and a monospace `Grid`/`Cell` (1572-1984). **Small split**: `reveal.rs` and `grid.rs` out.
8. **`ui/nodes/draw.rs` (1,863 code, 2,262 test).** The node walk. The code is cohesive; the tests are 7 inline submodules (`tests`, `values`, `lists`, `drag`, `dialogs`, `embedding`, `cache_tests`, 1858-4125). **Move the tests out.**
9. **`render/entities.rs` (1,756).** `DrawOrder`/`OrderedDraw` (84-197), `EntityDrawer` (233-429), placement, shading and emitter (429-782), runs and meshes (782-1103+). Cohesive. A `draw_order.rs` could come out. Leave it.
10. **`graphics/atlas.rs` (1,729).** The CPU packer `AtlasLayout` (103-323), the GPU `TextureAtlas` pages, standalones and spreads (323-1345), and uploads (`PreparedUpload`, 1345-1731). **Natural split**: `atlas/{layout,upload}.rs`.
11. **`render/tiles.rs` (1,708).** Layer looks, `TileDrawer`, views, image layers (`Picture`) and tile objects. Cohesive (map drawing). Leave it.
12. **`tilemap/occluders.rs` (1,692 code, 3,201 test).** One `MapShadows` impl. Cohesive. **Move the tests out** (65%).
13. **`audio/mixer.rs` (1,675).** The definitions (`Mixer`, `BusDef`, `EffectDef`, 57-866), the `.mixer.ron` file forms (`MixerFile` and friends, 867-1035), and the runtime `BusTree` (1035-1677). **Natural split**: `mixer/{def,file,tree}.rs`.
14. **`skeleton/state.rs` (1,663 code, 3,402 test).** One `SkeletonAnimation` impl. Cohesive. **Move the tests out.**
15. **`asset/server.rs` (1,634 code, 2,121 test).** One `AssetServer`. Cohesive. **Move the tests out.**

#### Inline vs. sibling tests (VERIFIED)

- **Inline is the dominant convention.** 390 files carry an inline `#[cfg(test)] mod`.
- About 25 modules use sibling test files: `console/tests.rs`, `engine/{tests,saves_tests,ui_image_tests,ui_theme_tests}.rs`, `particles/tests/*`, `render/ui_renderer/{tests,gpu_tests}.rs`, `render/ui_retain/{tests,gpu_tests}.rs`, `render/batch/*_tests.rs`, `render/entities/cull_tests.rs`, `tilemap/{grid_shape,reload,stairs,stream,view}/tests.rs`, `ui/nodes/oracle_tests.rs`, plus the `test_util.rs` helpers.
- Nothing in the notes says when to use which.

Candidates to move (inline test lines at least 1,500; the percentage is test share of the file):

| File | Inline test lines | Share |
|---|---:|---:|
| physics/tiles.rs | 5,941 | 69% |
| skeleton/ik.rs | 5,453 | 78% |
| tilemap/collision.rs | 3,959 | 77% |
| skeleton/state.rs | 3,402 | 67% |
| tilemap/occluders.rs | 3,201 | 65% |
| tilemap/tiled/mod.rs | 3,126 | 99%; a `mod.rs` that is a test file |
| physics/sync.rs | 2,946 | 74% |
| physics/character.rs | 2,730 | 73% |
| skeleton/validate.rs | 2,457 | |
| skeleton/constrain.rs | 2,363 | 78% |
| ui/nodes/draw.rs | 2,262 | |
| ui/nodes/list.rs | 2,261 | |
| scene/manager.rs | 2,145 | 73% |
| asset/loaders/skeleton.rs | 2,143 | |
| asset/server.rs | 2,121 | |
| tilemap/spawn.rs | 2,121 | |
| engine/frame.rs | 2,009 | |
| audio/engine/virtuals.rs | 1,952 | |
| ui/nodes/cache.rs | 1,870 | |
| audio/mixer.rs | 1,798 | |
| skeleton/system.rs | 1,672 | |
| audio/system.rs | 1,628 | 98% |
| skeleton/component.rs | 1,619 | |

A rule such as "a test module over about 500 lines goes to a sibling `tests.rs`" would make the file sizes honest. Size: L by line count, S in risk (pure moves).

---

### 2. Where things live in `src/core/`

#### Loose top-level files (VERIFIED)

| File | Lines | Holds | Verdict |
|---|---:|---|---|
| `clipboard.rs` | 78 | System clipboard (none on the web) | Used by `ui/widgets/text_edit.rs`, `windows/logger_window.rs` and the console. A platform shim; acceptable at the top. |
| `cursor.rs` | 524 | `CursorRequest`, `CursorResolver` | Fine. It pairs with `window.rs`. |
| `hash.rs` | 133 | `FastHasher`/`FastMap` | Fine (a crate-wide utility). |
| `input_script.rs` | 780 | `RYO_INPUT` scripting | **Misplaced**: it is input. `input/AGENTS.md:19` already documents it, so it belongs at `input/script.rs`. |
| `profiler.rs` | 279 | puffin macros | Fine, but its examples use made-up scope names (`inner_loop`, `collect_sprites`, `submit_batches`, `profiler.rs:31,82,87`) unlike the engine's `cpu:` convention. |
| `schedule.rs` | 740 | `Phase`, sets, `EngineSchedules` | Fine. |
| `time.rs` | 469 | `Time` and its clocks | Fine. |
| `window.rs` | 62 | Presentation settings and window requests | Fine, but see the naming clash below. |
| `error.rs` | 107 | Error hierarchy | Fine. |

**Name clash (VERIFIED).** `window.rs` holds window requests, `engine/window.rs` the winit handler, and `windows/` the developer tool windows. An agent asked to "change the window" has three candidates. Renaming `windows/` to `dev_windows/` removes most of the ambiguity. S.

#### Folders

- **`systems/` (904 lines). Leftover (VERIFIED).** It holds four juice systems: `animate_sprites`, the tween systems, `update_squash_stretch` and `record_trail_points` (`systems/mod.rs:3-11`). Their components live elsewhere:
  - `graphics/animation.rs` (the `Animator`);
  - `ecs/tween.rs` and `ecs/property_tween.rs`;
  - `ecs/squash_stretch.rs`;
  - `trail/trail.rs`.

  Every other module keeps its own systems: `physics/sync.rs`, `gameplay/`, `tilemap/` (`register_tilemap_systems`), `skeleton/system.rs`, `particles/`, `audio/system.rs`. Knockback shows the inconsistency: its component is `ecs/knockback.rs` (579 lines) and its system is `gameplay/knockback.rs`.

  The engine-dev skill's row "`systems/` | The built-in systems (juice, physics, trails)" (`.claude/skills/ryo-engine-dev/SKILL.md:125`) is false for physics, which registers from `physics/sync.rs:977`.

  `systems::test_util` (`systems/mod.rs:33`) is the one piece used beyond the folder (by `gameplay/knockback.rs` and `gameplay/intent.rs`). Fix: put each system beside its component (or create one `juice/` module holding tween, squash and stretch, knockback and sprite animation), move `test_util` to `ecs/test_util.rs`, and delete `systems/` and its AGENTS.md. M.
- **`ecs/` (9,962 lines). Grab bag (VERIFIED).** `ecs/AGENTS.md:3` states this on purpose: the kernel, plus "Ryo2D's components (`Transform` and friends, `Renderable`, `Velocity`, `Floor`, the juice components)". In practice it holds:
  - the kernel and transforms (fine);
  - rendering concepts: `renderable.rs` (1,041 lines), `sprite_effects.rs` (1,024), `material.rs` (677), `y_sort.rs` (616);
  - gameplay concepts: `knockback.rs`, `squash_stretch.rs`, `tween.rs` (1,816).

  The likely reason is that the prelude exports `ecs::*` (`ryo-engine-dev/SKILL.md:171`: "anything pub in ecs/mod.rs is public"). That is a re-export convenience, not a reason for the files to live there. SUSPECTED: moving `renderable`, `material` and `sprite_effects` to `graphics/`, and the juice components beside their systems, while keeping `ecs/mod.rs` re-exports, changes nothing for games. M.
- **`gameplay/` (4,373).** Cohesive: movement presets, intent, zones and the knockback system. Its notes match it. Fine.
- **`windows/` (2,967).** Dev tool windows. Fine apart from the name.
- **`diagnostics/` (1,192).** `DebugConfig` (`flags.rs`), overlays and frame timings. Fine. The frame-timing paragraph lives in `config/AGENTS.md`, Gotchas ("Frame timings: `Engine::frame` measures…"); it belongs in `diagnostics/AGENTS.md` (17 lines). S.
- **`graphics/` (12,621) beside `render/` (36,590).**
  - **Boundary as stated** (`graphics/AGENTS.md:3`): graphics holds the renderers the passes call (`WgpuRenderer`, `SpriteGpuRenderer`, compositor, camera images), the screen mapping, cameras, render targets, sprites, sprite animation, composite tiles and parallax. render holds the frame (extraction, draw order, placement, passes) and the 2D batch.
  - **Not kept (VERIFIED):**
    - `render/ui_renderer/` is a renderer, and so are `render/batch/gpu.rs` and `render/batch/pipelines.rs`. The lighting renderer is in `lighting/`.
    - graphics imports render in 8 files (22 lines): `TexKey` from `render::ui_renderer` (`graphics/sprite_gpu.rs:27`), `render::batch::{BlendMode, Sampling}`, `SCENE_FORMAT` (5 uses in `renderer.rs`), `Look`, `CameraDraw`. render imports graphics in 76 lines.
    - follow-ups.md:1115 already records "`TexKey` duplicates `SlotPage` and makes `graphics` import `render::ui_renderer`".
  - **Stale module doc (VERIFIED).** `graphics/mod.rs:4` says "`Image` / `AnimatedSprite` - Image data and CPU blitting", but no blit exists in `image.rs`. `graphics/mod.rs:6` says "`SpriteGpuRenderer` - GPU sprite batching for particles/effects", but it keeps the textures and shader sources (`graphics/AGENTS.md:3`).
  - **Two homes for draw order (VERIFIED).** `graphics/AGENTS.md:24` and `render/AGENTS.md:135-141` both describe it. They agree today, but they are two sources of truth.
  - **Name collision.** `graphics/tile.rs` (`CompositeTile`, sprites laid as tiles) and `render/tiles.rs` (tile-map drawing) and `tilemap/` all say "tile". SUSPECTED confusion for agents.
  - Fix: one paragraph in each note stating the rule ("graphics: GPU resources and the components games put on entities; render: what happens in a frame"), move `TexKey` beside `SlotPage`, correct `graphics/mod.rs`, and keep draw order only in `render/AGENTS.md`. S to M. Merging the folders would be L and is not obviously worth it.
- **`settings/` beside `config/`. Good (VERIFIED).** `config/AGENTS.md:5` and `settings/AGENTS.md:3` state the split: project (Ryo.toml, resolution, save location) vs. the player's `system.json`, and the code follows it. The one borderline piece: `config/preferences.rs` holds `UserPreference`, `UserPreferenceFilter`, `DisplayMode` and `Resolution`, which are the player's setting types, yet they live in config. The note explains this as "the types that say which of the player's saved settings a game uses". Acceptable; leave it.
- **`capture/` (1,015).** Frame capture. Name and place match. Fine.
- **`testing/` (11,138). Mixed (VERIFIED).** The public harness is `headless.rs`, `ui.rs`, `retain.rs` (`PixelPair`), `gpu.rs` (`shared_gpu`), `fixtures.rs` and `mod.rs`. It also holds:
  - 8 private `#[cfg(test)]` GPU test files totalling about 7,000 lines: `atlas_bleeding`, `capture_matches_frame`, `font_gpu`, `gpu_world` (2,314), `image_gpu` (1,169), `mesh_gpu` (1,068), `shader_gpu` (703) and `tile_bleeding` (1,250), declared at `testing/mod.rs:49-70`. They test graphics and render internals. Their place is beside `HeadlessEngine` because they need it and crate-private access.
  - `sheet.rs` (1,058), the skeleton contact sheet, which is a production feature behind `ryo2d sheet` (`crates/ryo2d-cli/src/commands/sheet.rs`).

  Fix: a `testing/gpu_tests/` subfolder, one line in `testing/AGENTS.md` naming it, and a one-line note on why `sheet.rs` is here (it needs the headless engine). S.
- **Folders without notes:** `engine/`, `messages/`, `scene/`. `src/core/AGENTS.md` covers them by design.

#### Pre-rework leftovers (VERIFIED)

- `systems/` (above).
- Coverage's `--ignore-filename-regex="cli"` in `dev.sh:540,559,578` and `dev.ps1:499,519,539`. It was written when the CLI lived in `src/cli`. Coverage is `--lib` (or `--test integration`) on the root crate, so today the regex only hides `src/core/clipboard.rs`, `src/core/audio/clip.rs` and `src/core/asset/loaders/audio_clip.rs` from the report.
- Empty, untracked directories `src/cli/` and `src/bin/`, both dated 2026-11-18 (the CLI move). git does not track them; they are only on this disk. Delete them.
- Old-style integration tests (section 4).

---

### 3. Documentation truth

#### Root `AGENTS.md` (VERIFIED)

| Claim | Code | Verdict |
|---|---|---|
| `./dev test` — "Run all tests" (AGENTS.md, dev-scripts table) | `dev.sh:506-509`, `dev.ps1:462-466`: `cargo test --lib --test integration` | **False.** It skips e2e and also the 17 test targets below. |
| `./dev check`, `./dev lint`, `./dev coverage`, `./dev help`, `./dev <example>`, `./dev` menu | `dev.sh:493,500,529,597`; `dev.ps1:441,453,488,568` | True. `coverage` exists (alias of `coverage:unit`). |
| `./dev demos:tour` (cited by the engine-dev skill and `examples/demos/AGENTS.md`) | `dev.sh:475`, `dev.ps1:423` | Exists in both. |
| The two scripts offer the same commands | Both have demos:run-all, demos:kill-all, demos:tour, web, check, lint, test, test:unit, test:integration, test:e2e, test:all, coverage[:unit\|:integration\|:all], watch, help | **True: parity.** |
| Workspace layout: `tests/integration`, `tests/e2e` | `tests/` also holds 17 more top-level test targets (13 alloc-counting binaries, `skeleton.rs` with 3,885 lines, `skeleton_reload.rs`, `builder_log.rs`, `virtual_pad_warn.rs`, `no_tools.rs`), plus `tests/common`, `tests/fixtures` | Incomplete; misleading about where skeleton GPU tests live. |
| The core's only dependency in `crates/` is `ryo2d-derive` | `Cargo.toml:63`, `src/lib.rs:73` | True. |

What `./dev test:all` (`dev.sh:523-528`) actually runs: `--lib --test integration --test e2e` plus `no_tools`. It never runs:
- `tests/skeleton.rs` and `tests/skeleton_reload.rs`;
- the 13 `*_alloc.rs` guards;
- `builder_log`, `virtual_pad_warn`;
- `tests/skill-examples`;
- the CLI, procgen, inventory and demo-kit crate tests;
- doc tests.

A plain `cargo test` at the root also skips the workspace members. Only `cargo test --workspace` covers them. The notes' "Before finishing: `cargo test`" therefore also misses the CLI and the skill examples. Fix: `test:all` runs `cargo test --workspace -- --include-ignored` plus `no_tools`, and the root table says what `test` covers. S.

#### `src/core/AGENTS.md` (78 lines, VERIFIED)

- Line 3 lists `input/` among "the root-level files and folders without one". `src/core/input/AGENTS.md` exists (38 lines), and line 28 of the same file says "see its AGENTS.md". Self-contradiction. S.
- 192 code names checked; 0 dangling.

#### Nested notes: inventory and dangling names

Method: every backticked file name (`*.rs`, `*.wgsl`, …) is checked against the repository's file names. Every snake_case identifier with an underscore, and every CamelCase identifier with an inner capital, is checked against all identifiers in `src`, `crates`, `tests`, `examples`, `benches`, `.claude/skills`, the scripts and `Cargo.toml`. Hits were then read by hand to drop examples, maths symbols, crate-internal names and asset suffixes such as `.ui.ron`.

| Notes file | Lines | Names checked | Truly dangling |
|---|---:|---:|---|
| src/core/skeleton/AGENTS.md | 454 | 1,117 | 0 (misses are maths: `h_sub`, `replaced_at`; and `_*` test-name stems) |
| src/core/ui/AGENTS.md | 314 | 866 | 0 (`anchor_id` is a parameter in prose) |
| src/core/text/AGENTS.md | 217 | 90 | 0 |
| src/core/render/AGENTS.md | 212 | 674 | 0 (`DownlevelFlags` is wgpu's) |
| src/core/audio/AGENTS.md | 194 | 411 | **1**: `room_on` (line 86); the code is `BusTree::has_room`, `audio/mixer.rs:1451`. (`reverb.rs` at 111 is a kira file; `StreamingSound` and `UnsupportedChannelConfiguration` are kira's) |
| src/core/physics/AGENTS.md | 172 | 574 | 0 (`SupportMap`, `hooks_involved` are parry/rapier; `two_characters_spawned_on_one_point_*` is a glob over 2 real tests at `physics/character.rs:1488,1513`) |
| src/core/saves/AGENTS.md | 166 | 258 | 0 (`GameSaveData` is the old format's name, described as old) |
| src/core/shaders/AGENTS.md | 129 | 246 | 0 |
| src/core/settings/AGENTS.md | 115 | 205 | 0 |
| src/core/particles/AGENTS.md | 110 | 305 | 0 |
| src/core/tilemap/AGENTS.md | 105 | 1,431 | **1**: `level_cells` (line 83); the code is `PlannedLayer::cells`, `tilemap/ldtk/build.rs:646` |
| src/core/ecs/AGENTS.md | 104 | 173 | 0 |
| src/core/asset/AGENTS.md | 92 | 248 | 0 (`LevelLoader` is a worked example) |
| src/core/graphics/AGENTS.md | 83 | 123 | 0 |
| src/core/gameplay/AGENTS.md | 82 | 234 | 0 |
| src/core/AGENTS.md | 78 | 192 | 0 (but see the line 3 contradiction above) |
| src/core/logging/AGENTS.md | 69 | 117 | 0 |
| src/core/config/AGENTS.md | 68 | 149 | 0 |
| src/core/network/AGENTS.md | 63 | 25 | 0 |
| src/core/console/AGENTS.md | 58 | 120 | 0 |
| src/core/lighting/AGENTS.md | 55 | 183 | 0 (`shadow_rgb` is a formula) |
| src/core/navigation/AGENTS.md | 54 | 137 | 0 |
| src/core/testing/AGENTS.md | 52 | 235 | 0 |
| src/core/windows/AGENTS.md | 46 | 63 | 0 (`MyWindow` is an example) |
| src/core/ui/immediate/AGENTS.md | 45 | 61 | 0 |
| src/core/input/AGENTS.md | 38 | 394 | 0 (`next_ff_id` is gilrs') |
| src/core/state_machine/AGENTS.md | 37 | 19 | 0 |
| src/core/systems/AGENTS.md | 29 | 43 | 0 (but the folder is a leftover, section 2) |
| src/core/trail/AGENTS.md | 28 | 65 | 0 |
| src/core/network/replication/AGENTS.md | 28 | 34 | 0 |
| src/core/network/transport/AGENTS.md | 26 | 12 | 0 |
| src/core/capture/AGENTS.md | 24 | 29 | 0 |
| src/core/diagnostics/AGENTS.md | 17 | 44 | 0 |
| src/core/network/rpc/AGENTS.md | 15 | 6 | 0 |
| crates/ryo2d-cli/AGENTS.md | 30 | 123 | 0 (`embedded_skills.rs` is generated into `OUT_DIR`, as it says) |
| crates/ryo2d-inventory/AGENTS.md | 32 | 19 | 0 |
| crates/ryo2d-procgen/AGENTS.md | 24 | 19 | 0 |
| tests/common/AGENTS.md | 33 | 10 | 0 |
| examples/demos/AGENTS.md | 111 | 42 | 0 |

**Headline: 9,110 names checked, 2 dangling in notes.** Every `docs/specs`, `docs/backlog`, `docs/research` and `docs/architecture` path cited by any note, skill, README or overview exists. This is very good and should be kept. The `cargo` named-test discipline works.

#### Engine-development skills (read from disk)

The disk copy of `ryo-engine-dev` (version 2.13.0) does **not** mention hecs, `engine.rs`, `ecs/components.rs` as the component home, a raycast pass, or `src/cli/AGENTS.md`. `attic/` is described correctly (line 163). False or stale statements on disk (VERIFIED):

| Skill:line | Claim | Code |
|---|---|---|
| ryo-engine-dev:125 | `systems/` holds "the built-in systems (juice, physics, trails)" | Physics registers from `physics/sync.rs:977`; `systems/mod.rs` has no physics |
| ryo-engine-dev:166 | "nothing in `src/` uses a crate in `crates/`" | `src/lib.rs:73` `pub use ryo2d_derive::project;` and `Cargo.toml:63` (root AGENTS.md states the exception correctly) |
| ryo-engine-dev:189 | Benches: foundation, physics, text, ui, ui_render, assets, audio, tilemap | `Cargo.toml:125-177` also registers `saves`, `particles`, `lighting`, `skeleton`, `lines`, `dev_tools` (6 missing) |
| ryo-engine-dev:229 | The engine's scopes list | Code also has `cpu:render:lines` and `cpu:skeletons` (from `grep profile_scope!`); both missing here |
| ryo-profiler:97 | `cpu:physics` measures one Rapier step (`step_physics`) | The function is `step_simulation` (`physics/sync.rs:722-723`) |
| ryo-profiler (scope table) | All engine scopes | `cpu:skeletons` missing |
| ryo-ecs-internals:144 | Registration functions | Omits `register_tilemap_systems` (`tilemap/mod.rs:110`); incomplete rather than false |
| ryo-renderer | 301 names checked, 0 dangling | OK |

#### `docs/architecture/overview.md` (537 lines) and `README.md` (239 lines)

- The frame order (overview:43-93) matches `ecs/AGENTS.md`'s phase table and the engine-dev skill. The `Phase` enum (`schedule.rs:27-40`) has the six phases claimed ("six schedules", overview:27). VERIFIED.
- overview:35 lists engine-owned "renderers (sprite, lighting, **trail**, compositor, post-process, …)". There is no trail renderer: trails and lines go to the batch's line stream (`graphics/AGENTS.md:19`). **False.** VERIFIED.
- The overview's module map (485-515) and crate list (5-17) match the tree, except that `tests/` lists only integration and e2e (as root AGENTS.md does). `hash.rs`, `clipboard.rs` and `input_script.rs` are not listed (minor).
- The CLI table (433-442) matches `crates/ryo2d-cli/src/commands/`. VERIFIED.
- README's commands and dependencies are true. `./install # Windows` (README:36) relies on PowerShell resolving `install.ps1`, which is fine.

#### History and progress labels in notes (VERIFIED)

The project rule is that notes state rules. These lines carry history, stage labels or dates instead:

- `render/AGENTS.md:195`: "(92% of building the UI's draw items in 4g's profile)"
- `render/AGENTS.md:85`: "…no longer stops the doubled or empty columns" (describes an old fix)
- `render/AGENTS.md:124`: "clips no longer break draws" (history)
- `physics/AGENTS.md:29`: "(owner decision, 2026-10-14)"
- `physics/AGENTS.md:124`: "(measured at the end of sub-project 3b; …)"
- `physics/AGENTS.md:139,160`: "6a's dense grid capped a side…", "packs as 6a's did"
- `physics/AGENTS.md:144`: "(2026-11-06, three runs…)", "measured on 2026-11-05 at commit 4cf03aff"
- `tilemap/AGENTS.md:58`: "(2026-11-06, three runs)"
- `tilemap/AGENTS.md:61`: "(release, measured once; 6a made 16 lookups)"
- `asset/AGENTS.md:3`: "(5a: measured)"
- `asset/AGENTS.md:62`: "It used to move when a reload started…"
- `lighting/AGENTS.md:9`: "(tried 2026-11-11)"
- `navigation/AGENTS.md:31`: "a ruling made at review (2026-11-07)"
- `trail/AGENTS.md:11`: "(as 2a's trail renderer did)"

About 16 lines in 8 files. The measurement figures belong in `docs/backlog/*.md`, which most notes already cite. Most other "no longer" hits (about 30) are rules ("a component no longer one-way…"), not history. S.

---

### 4. Tests' organisation

#### Layout (VERIFIED)

- `tests/integration/` has 24 files and `tests/e2e/` has 31. Each is registered by `#[path]` in `tests/integration.rs` and `tests/e2e.rs` (`tests/common/AGENTS.md` says so).
- `tests/skill-examples/` is a workspace crate whose `build.rs` (193 lines) extracts the skills' Rust fences.
- There are 17 more top-level targets, listed below.

| Target | Lines | Own binary because |
|---|---:|---|
| `*_alloc.rs` (asset_pump, audio, dev_tools, input_players, particles, tilemap with 2,629 lines, ui, ui_cache, ui_list, ui_nav) | 75-2,629 each | `#[global_allocator]` (legitimate) |
| `builder_log.rs`, `virtual_pad_warn.rs` | 14, 21 | Process-global log state (legitimate) |
| `no_tools.rs` | 241 | Release-profile, `#![cfg(not(dev_tools))]` (legitimate) |
| `skeleton.rs` | 3,885 | **No reason given.** Headless GPU tests that belong in `tests/e2e/`, beside `e2e/skeleton*.rs` (4 files). Not run by `./dev test:e2e` or `test:all`. |
| `skeleton_reload.rs` | 225 | **No reason given.** Asset-world tests that fit `tests/integration/`. |

#### Tests that repeat unit tests (VERIFIED by comparing names, SUSPECTED for the full extent)

| Integration file | Lines | Tests | Repeats |
|---|---:|---:|---|
| knockback.rs | 381 | 20 | `knockback_new`, `from_angle`, `decay_rate`, `stop`, `restart`, `replaces_when_no_accumulate` mirror `ecs/knockback.rs:406-570`; `a_dynamic_body_takes_the_push_once` mirrors `gameplay/knockback.rs:151` |
| squash_stretch.rs | 346 | 16 | `squash_stretch_new`, `decay_rate`, `axis`, `preserve_volume`, `stop`, `apply` mirror `ecs/squash_stretch.rs`'s `test_*` units |
| tweening.rs | 527 | 23 | (7 `regression_*`) SUSPECTED, same pattern |
| trail.rs | 361 | 17 | SUSPECTED |
| transform.rs | 228 | 15 | SUSPECTED |
| y_sort.rs | 477 | 15 | SUSPECTED |

These six files (about 2,300 lines) are pre-rework in style (`regression_*`, `*_new`). Their last edits date from 2026-10-12 to 2026-10-24. Keep the few that go through the engine (`the_fixed_update_drives_knockback_and_reports_it` and the like) and delete the rest. S to M.

`tests/integration/{network,network_action,network_input,prediction,profiler}.rs`, last touched February to October 2026, belong to the deferred networking. Not judged.

#### Duplicated helpers (VERIFIED)

- `fn engine(..)`: 27 definitions in src, tests and benches. They are one-line wrappers over `HeadlessEngine::new_or_skip(builder…)` with different parameters, so consolidating them gains little. **Not a finding.**
- `fn close`/`fn near` float comparisons: about 30 copies (for example `ecs/transform.rs:373`, `ecs/propagate.rs:354`, `graphics/camera2d.rs:246`, `graphics/screen.rs:182`, `particles/{draw,space,sub}.rs`, `tilemap/{spawn,floors}.rs`, `tests/integration/transform.rs:21`). Tolerances differ (1e-2 to 1e-4) on purpose per domain. A shared `test_util::assert_near(a, b, tol)` would be S but low value. Optional.
- Module-local `test_util.rs` files (`ui`, `physics`, `tilemap`, `gameplay`, `particles/testing.rs`, `systems::test_util`) are scoped to their module and do not duplicate one another. Fine.

#### `src/core/testing/` vs. private test utilities

They do not overlap in function. `testing/` is the public harness, and `ui/test_util::UiDriver` wraps `UiHarness` with keys and pads (`ryo-engine-dev:192`). The overlap is one of **place**: 8 private GPU test files sit inside the public module's folder (section 2).

---

### 5. Examples

#### Inventory (lines of `.rs`; tests/ share)

| Example | Lines | in tests/ |
|---|---:|---:|
| demo-kit | 3,555 | 1,269 |
| anchor-positioning | 202 | 0 |
| asset-loading | 955 | 387 |
| audio | 3,831 | 419 |
| bloom | 303 | 0 |
| camera-shake | 176 | 0 |
| character | 1,220 | 281 |
| console | 688 | 195 |
| controller | 1,151 | 0 |
| cursor | 494 | 0 |
| dpi-scaling | 207 | 0 |
| hierarchy-sprites | 258 | 0 |
| inventory | 812 | 0 |
| knockback | 414 | 0 |
| lighting | 438 | 22 |
| lighting-volumetric | 480 | 0 |
| look | 475 | 0 |
| networking | 1,155 | 0 |
| particles | 1,560 | 95 |
| pathfinding | 595 | 0 |
| physics | 709 | 0 |
| post-processing | 338 | 0 |
| procgen | 332 | 0 |
| profile-and-log | 468 | 0 |
| saves | 1,039 | 151 |
| shadows | 2,494 | 168 |
| skeleton | 4,992 | 2,338 |
| sprite-shaders | 479 | 0 |
| squash-stretch | 276 | 0 |
| state-machine | 590 | 0 |
| steering | 346 | 0 |
| text | 1,031 | 0 |
| tile-grids | 8,638 | 3,132 |
| tilemap | 6,904 | 1,444 |
| time-control | 270 | 0 |
| trails | 937 | 0 |
| tweening | 1,359 | 0 |
| ui | 7,010 | 1,871 |
| ui-animations | 885 | 0 |
| validated-animator | 366 | 0 |
| y-sorting | 690 | 0 |
| games/breakout | 4,141 | 1,454 |
| games/bullet-hell | 3,974 | 142 |
| games/flappy | 1,760 | 26 |
| games/leap-king | 5,834 | 552 |
| games/nigh_t | 404 | 0 |

#### Findings

- **Standard followed (VERIFIED, 5 samples plus a scan of all 40).**
  - Every demo depends on `demo-kit`, and every `main` builds through `Demo::new` (or a lib's `demo()`).
  - Digits appear only as page actions, never as presets: validated-animator 1-5 "Try a transition" (`validated-animator/main.rs:154-190`), controller rumble 1-3, audio buses and solo keys, console log levels, and the ui dialogue.
  - No reserved keys are listed; the kit panics on those at startup anyway.
- **Copy-pasted helper (VERIFIED).** `fn embedded() -> MemorySource` (loop over `EMBEDDED`, `files.insert`) is byte-identical in 6 examples: audio, breakout, character, particles, skeleton, tilemap (for example `demos/audio/src/embedded.rs:182`, `games/breakout/src/embedded.rs:66`). `MemorySource` has only `new`, `insert` and `remove` (`asset/source.rs:189-215`). Fix: an engine constructor from a static slice. S. `use_game_look` is identical in 4 of the 5 games, but games are meant to be standalone projects; leave it.
- **Layout is mixed (VERIFIED).** 26 demos keep `main.rs` (and `lib.rs`, `scenes/`) at the crate root; 14 use `src/`. Harmless, but an agent writing a new demo has two patterns to copy. Pick one in `examples/demos/AGENTS.md`. S (moves).
- **Overlap (SUSPECTED; needs an owner's call).**
  - bloom ("bright pixels bleed light") vs. look ("emission … bloom glows only from light above its threshold").
  - lighting, lighting-volumetric and shadows (three lighting demos; shadows has 2,494 lines and its own tests).
  - knockback, squash-stretch, camera-shake and time-control are four tiny juice demos (176-414 lines each) that could be pages of one "juice" demo.
- `games/nigh_t` (404 lines, no tests, "a dark atmospheric game") is a stub compared with the other four games. SUSPECTED leftover. Ask the owner.

---

### 6. Repository hygiene

- **Tracked junk: none (VERIFIED).** `git ls-files` shows no `*.log`, `*.png`/`*.gif` outside `assets/`, `docs/assets/` or fixtures, and no `data/` files. The root holds only config, scripts and the two documents.
- **`build.sh` and `build.ps1` (44 and 50 lines): dead (VERIFIED).** Nothing references them. They run `cargo build` on the root lib and print "Binary location: target/release/ryo2d-demo" (`build.sh:40-43`), a binary that does not exist. Delete them. S.
- **Empty untracked `src/cli/` and `src/bin/`** (2026-11-18). Delete them. S.
- **`docs/plans/`** does not exist, which is correct by the rule.
- **`docs/research/RESEARCH.md` (285 lines, last touched 2026-10-11).** It is "features … not yet fully implemented". Several items are now done: #5 skeletal animation, #6 inventory (`crates/ryo2d-inventory`), #9 input rebinding, #18 screenshot capture, #20 local multiplayer (players). **Stale.** `.gitignore:27-28` makes a special exception to keep it. Update or delete it. `raycasting-pseudo3d.md` (578 lines) goes with `attic/`.
- **`attic/` (26,547 lines, untouched since 2026-10-12).** The raycaster and its demo, documented consistently in the root AGENTS.md, the overview and the engine-dev skill as "returns as `crates/ryo2d-raycast`". It costs nothing in the build. Its README carries a date. Leave it, or move it to a branch or tag if it will not return soon (an owner's call).
- **`docs/backlog/` is not "ideas for later"** (root AGENTS.md "Other docs"). Of its 12 files, 8 are measurement records titled "speed and limits" or "(Sub-project 5a)", which notes cite as the record behind a guard. `ui-retained-nodes.md` (474 lines) is the 4c-4i history with sections marked "(done)" and "(measured)". Either rename the folder (for example `docs/records/` for measurements) or fix the root line. S.
- **`docs/backlog/follow-ups.md`: 1,195 lines, 33 `##` sections, about 190 bullets.** Sections are named by sub-project ("Floors (6b, stage 6)", "UI (4a-4e)"). The header itself warns that "Items from earlier sub-projects … some may have been fixed since". Ten items sampled, plus one:

| Line | Item | Now |
|---|---|---|
| 1179 | "3a: … the engine never calls `check_change_ticks`" | **Fixed**: `engine/frame.rs:1238` `world.check_change_ticks()`, and core AGENTS.md "Change Ticks" |
| 1169 | "`context.rs` (~4.5k lines) and `input/mod.rs` (~2.8k lines) want splitting" | **Half fixed**: `input/mod.rs` is 903 lines; `context.rs` is 3,502 |
| 1147 | "`logical_to_screen` is undocumented" | **Fixed**: documented at `engine/frame.rs:633-634` |
| 1168 | "4d: `reload_trees` makes a `QueryState` every frame" | **Fixed**: the engine keeps `ui_sources: SourceQuery` (`engine/mod.rs:294`) |
| 1144 | "doc comment wraps awkwardly (`config/debug.rs` ~236)" | **Stale path**: `config/debug.rs` no longer exists (now `diagnostics/flags.rs`) |
| 1115 | `TexKey` duplicates `SlotPage`, graphics imports `render::ui_renderer` | Still true (`graphics/sprite_gpu.rs:27`) |
| 1134 | `UiRenderStats` public without `#[doc(hidden)]` | Still true (`testing/mod.rs:87`) |
| 1113 | `plan_runs` allocates a fresh `Vec<Run>` | Still true (`render/ui_renderer/runs.rs:55`) |
| 1185 | `BindGroupCache` resets past 64 entries | Still true (`graphics/bind_groups.rs`, `MAX_CACHED`, `groups.clear()`) |
| 1191 | The prelude glob exposes `propagate`, `interpolate`, `kernel` | Still true (`ecs/mod.rs:9-12` `pub mod`) |
| 1195 | `ryo2d init` turns every backslash into `/` | Still true (`crates/ryo2d-cli/src/commands/init.rs:166`) |

4 of 11 are fixed or half fixed and 1 cites a missing file. Expect about a third of the pre-4i sections (lines 1110-1195, and probably more) to be stale. Fix: one triage pass that checks each bullet against the code, merges the sections under module headings rather than sub-project labels, and moves the owner rulings (Input, at the top) to the input notes or spec. S to M.

---

### Suggested order for the structure design

1. **S fixes, low risk:**
   - correct the dev-script table and `test:all`;
   - correct the coverage regex;
   - delete `build.*`, `src/cli/` and `src/bin/`;
   - correct the 3 dangling names and the 6 stale skill or overview lines;
   - correct `core/AGENTS.md:3`;
   - remove the about 16 history lines from notes;
   - triage `follow-ups.md`.
2. **Test moves** (pure moves, large line counts): sibling `tests.rs` for the 22 files with large inline tests; `tests/skeleton.rs` into `tests/e2e/`; delete the duplicate integration tests; `testing/gpu_tests/`.
3. **Module moves:**
   - dissolve `systems/` and the juice part of `ecs/`;
   - move `input_script.rs` into `input/`;
   - rename `windows/` to `dev_windows/`;
   - restate the graphics and render boundary and move `TexKey`.
4. **File splits**, in order of payoff: `audio/engine.rs`, `engine/mod.rs` (builder), `audio/mixer.rs`, `tilemap/stream.rs`, `graphics/atlas.rs`, `ui/immediate/context.rs`, `text/engine.rs`. Leave `render/entities.rs`, `render/tiles.rs`, `tilemap/occluders.rs`, `skeleton/state.rs`, `asset/server.rs` and `ui/tree.rs` whole once their tests are out.
