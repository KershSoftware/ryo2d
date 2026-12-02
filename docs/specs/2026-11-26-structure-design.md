# The engine's structure: failures that surface, one shape for the context and the engine, a public surface that is meant, and files where you look for them

The third of three sub-projects from the audit's remaining smaller items (the CLI, done; input, done; the engine's structure). The owner said "skip questions": the design follows what a professional engine does, and the calls below are mine unless marked as the owner's.

The October audit (`docs/research/2026-10-11-engine-audit.md`: "Scene and `SceneContext`", "Events, errors, layering", "Public surface") found a god-object scene context, an `Engine` of about 90 fields, errors made of strings, panics a game could reach, a prelude of about 380 names and a core that depended on its feature modules. Six weeks of rebuilding followed, each piece on its own, so the whole was never looked at again. A re-audit on 2026-11-26 (main 2c996753; four read-only reviews, their main claims checked by hand; recorded in `docs/research/2026-11-26-structure-re-audit.md`, which holds the lists this design counts from) found most of the audit's points fixed:

- `SceneContext` has 3 public fields (it had 14) and is built in one place; the `ui` hook gets the context and its action applies at once.
- No message type is dead (there were 14); `messages/builtin.rs` depends only on the ECS; procgen, inventory and the raycaster are out of the core.
- Library code has 34 places that can panic at run time and none on a lock; asset and save errors carry their causes.
- The module notes are true: of 9,110 code names cited in 39 notes, 2 point at nothing.

What it found wrong:

- **Failures that vanish.** `Engine::run` returns `Ok(())` when the window cannot be made or the GPU fails mid-run. A `Ryo.toml` that is not valid TOML is ignored without a word. A scene change with `Transition::None` (`SwitchWith(scene, Transition::None)`) is dropped. A scene system placed against `FixedSet::Skeletons` is accepted and never runs. `Animator::update` loops forever on a frame duration of zero or an infinite speed. About ten more panics hang on values a game passes (an empty range in procgen or a loot table, a byte length, a vertex count).
- **Errors without causes at the top.** `EngineError` and `GpuError` hold strings flattened from errors that were at hand; only `AssetError` can print its chain, and four private copies of that printer exist (three in the engine, one in the CLI); four skills print an error without its cause.
- **`Engine` has 106 fields**, takes five renderers out of `Option`s every frame, and draws the frame in one 657-line function. Display mode is kept in four places, the scale factor in three.
- **`SceneContext` has 64 methods**: coherent views (`assets()`, `audio()`, `maps()`) beside 17 loose UI-node methods, 9 cursor methods and 6 screen methods, with about ten pairs of two ways to do one thing, two of which behave differently.
- **The prelude has 713 names** (16 engine loaders, engine system functions, 60 networking names, 6 leaked ECS modules; 312 are used by no example) while types its own signatures name are missing (the UI builders, the clocks), and `ryo2d::core` is public, so about 211 internal names are reachable and the skills send agents there. Networking cannot be switched off. 35 of the 41 top-level modules form one dependency cycle, and no layering is written down.
- **Files.** `./dev test` does not run all tests as the root notes say, and `./dev test:all` still skips 14 of the 17 top-level test targets, the doc tests, the skill examples and the other crates. `audio/engine.rs` holds 6,521 lines of code. Half of `src/` is tests, 22 files carry 1,500 or more inline test lines, and one `mod.rs` is 15 lines of code under 3,126 of tests. `systems/` is a leftover, and `graphics/` and `render/` import each other across a boundary the notes state.

## Intent

A game author, or an agent writing a game, who hits a failure is told what failed and why: the engine does not fail silently, hang or panic on a game's values. The scene context has one way to do each thing. `ryo2d::prelude` (with `ryo2d::testing` and `ryo2d::logging`) is the whole public API, and every name in it is meant. An agent working on the engine opens a file and finds one concern with its tests beside it, and the commands the notes name run what they say.

## Four parts, built and merged in order

Each part has its own plan, branch and approval, and leaves main working. The order puts behaviour first and moves last, so a plan's file paths stay true while it runs.

1. **Nothing fails silently**: failures reach the game's `main`, errors carry their causes, a game's values cannot crash or hang the engine, and the test commands run everything.
2. **One shape for the scene context and the engine**: views instead of loose methods, one owner for each piece of live state, and an `Engine` made of named parts.
3. **A public surface that is meant**: a private `core`, a prelude of what games use, a written layering held by a test.
4. **Files where you look for them**: tests beside the code in their own files, leftovers dissolved, the biggest files split, the last stale lines corrected.

The goals for parts 2 to 4 say what must be true; names and the order of tasks inside them are settled when each is planned, against the code the earlier parts leave.

## Part 1: Nothing fails silently

1. **`Engine::run` returns every failure that ended the run.** A window that cannot be created, a GPU that is lost or reports a fault mid-run, an event loop that fails and a project file that cannot be read all come back as `Err(EngineError)`; today the first two return `Ok(())`. The engine writes the failure to its log, with its causes, before it returns. On the web `run` returns at once because the browser owns the loop, and a failure goes to the log as it does today.
2. **`EngineError` and what it wraps carry their causes.** Each variant holds the error that caused it as its source (winit's event-loop and OS errors, `GpuError`, the project file's I/O or TOML error with its path); no variant is a `String` flattened from an error that was at hand. The same holds for `GpuError`, `ThemeError`, `CaptureError::Readback` and `HeadlessError`. A fatal frame carries a `GpuError`, not a `String`. An error's `Display` says what failed at its own level and does not repeat its source's text. `error.rs` holds `EngineError` alone: the capture, headless and image errors move beside what raises them.
3. **One way to print an error with its causes.** `ErrorReport::report()`, in the prelude, works on any `std::error::Error` and gives the message and each cause on one line (`could not load "a.png": no such file`), the text `AssetError::report` gives today. `AssetError::report` and the CLI's `CliError::report` give their text through it, the engine's three private copies go, and the engine uses it wherever it logs an error that can have a source.
4. **A game's `main` shows a failure readably with no code of its own.** `EngineError`'s `Debug` prints the report, so `fn main() -> EngineResult<()> { EngineBuilder::new()…build().run() }` prints the chain and exits non-zero, and `.unwrap()` shows the same text. The `init` template, the skills and the bundled games and demos use that `main`.
5. **A project file that cannot be read stops the run.** A `Ryo.toml` that exists but is not valid TOML, or cannot be opened, makes `run` return `EngineError::Project`, naming the file and the position; `HeadlessEngine::new` returns the same failure. The copy a game compiles in with `ryo2d::project!()` is held to the same rule (today it is warned about and ignored), on the web too: there `run` returns the error before the browser takes the loop. No `Ryo.toml` still means defaults, and a wrong value or an unknown key still only warns. `build()` cannot fail, so the engine it returns holds the error for `run`, and until then it creates and writes nothing on disk (no save folder, no settings file) under the defaults it fell back to. The `Workspace` API returns a `ProjectError` with typed sources, which the CLI wraps.
6. **No public function panics or loops forever on a value a game passes at run time.**
   - Where the value has a nearest meaning it is used: a frame duration of zero or less becomes the shortest the engine allows, an infinite speed the fastest, and an `Animator` does a bounded amount of work in one update whatever it is given.
   - Where it has none, the call makes something that does nothing: an occluder with too few vertices casts no shadow, a loot entry with an empty range drops nothing, a generator given no room returns no points.
   - Either way it warns once, naming the function and the value.
   - A function that builds data from raw bytes returns a `Result` instead: `Image::from_rgba` returns `Result<Image, ImageError>`.
   - What may still panic, documented under `# Panics`: a mistake in a game's set-up that fails the first time the line runs, whatever the player does (no start scene, gapped save versions, a settings type never registered).
   - The re-audit read every place library code can panic at run time (34) and looked for the hangs and range panics a search misses; the sites it found are this goal's scope, and the rule is written into the notes for code to come. They are: `Animator` and `Animation` (durations, speed, mismatched lengths), `Image::from_rgba`, `LightOccluder2D::polygon` and `chain`, `StateStack::with_max_depth(0)`, `ryo2d-procgen` (Poisson sampling, BSP, WFC, grid sizes that overflow), `ryo2d-inventory`'s `LootTable`.
   - `AnimatedSprite` is removed: a CPU sheet player left from before the GPU renderer, used by nothing, with a hang, a divide by zero and unchecked indexing of its own.
7. **An asset's error keeps a failed dependency's error as its cause.** Where a loader reports that something it needs did not load (a sound's clip, a theme's image, a map's tileset), that asset's own error is a source in the chain, not text formatted into a message as today. A game can walk the chain to the `NotFound` on the clip a sound names. The report keeps the position context it has today (which line of the definition named the dependency). A parser's error stays a message with its position: its text is the whole story, and nothing is gained by its type.
8. **A scene change or a scene system is never dropped silently.** `PushWith`, `PopWith`, `PopReturnWith`, `SwitchWith` and `ResetWith` with `Transition::None` act at once, as the plain action does. Every set of `FixedSet`, `UpdateSet` and `PostUpdateSet` is known to the scene-schedule check, from one list that a test holds against the enums, so a set added later cannot be missed.
9. **Editing a tile on a map or layer that does not exist warns once**, naming it; today it returns `false` exactly as "nothing changed" does.
10. **An internal invariant explains itself.** The 17 bare `unwrap`s on invariants that the re-audit lists (the post-process `get_pipeline`'s eight, procgen's six, the trail's two, the console's one) become code that cannot fail or carry a message that says why.
11. **The test commands run what they say.** `./dev test` runs every test in the workspace that needs nothing special (the engine, the other crates, every integration and end-to-end target, the skill examples, doc tests). `./dev test:all` adds the release build without tools; the ignored tests are timings and clipboard tests, run by hand. The root notes describe both and list where tests live. Coverage loses a filter left from when the CLI lived in `src/cli`, which now hides three unrelated files. `dev.sh` and `dev.ps1` stay equal.

## Part 2: One shape for the scene context and the engine

1. **Every group of context methods is a view.** The UI-node methods, the screen and window reads and the cursor methods each become one view beside `assets()`, `audio()` and `maps()`, and the loose methods go.
2. **One way to do each thing on the context.** The duplicates go: the `resource*` shorthands for `ctx.world`, `spawn_child` and `skip_interpolation` beside the same `WorldExt` methods, `actions()` beside `input.actions_mut()`, `show_cursor` and `hide_cursor` beside `set_cursor_visible`, the three screen-size readers, `physics()` and `physics_mut()`, and the window request beside `request_ui_scale`. The two traps go with them: fonts added as assets are seen whichever way `Fonts` is read, and UI events have one reader.
3. **One place applies a scene action.** The frame, the scene systems and the console apply an action through one `SceneManager` call that keeps the pauses in step and reports whether the run should end; today the same steps are written four times. A subsystem that owns things per scene (audio, particles, skeletons) registers one hook for "this scene is current", "this scene left" and "these scenes are held", so a fourth does not mean editing the manager in three places.
4. **The order of a scene's systems against the builder's in the `Game` sets is written down and held by a test.**
5. **`Engine` is made of named parts.** Its fields are grouped into sub-structs by concern (the GPU state, the UI pass's state, window state, diagnostics, developer windows, the cursor). The GPU state sits in one `Option` and is borrowed, not taken and put back. Drawing a frame is a short function over named stages. `EngineBuilder` and the UI pass each have their own file. State the UI notes keep out of the world on purpose stays out.
6. **Each piece of live state has one owner.** The display mode, the scale factor, vsync, the UI scale in effect (which a game can then read) and the debug switches are each kept once and read from there. `EngineConfig` is what the build resolved and is not changed afterwards; its unused `physics` field goes.
7. **A setting is declared once.** Every `EngineBuilder` setting is an override layered over `Ryo.toml` the same way (today `target_fps`, `fixed_hz`, `ui_scale` and others are not), and adding a setting is one line in the table plus its use.
8. **An engine resource a game removed is reported, not a bare panic.** The frame checks that the engine's own resources are present and, if one is gone, ends the run through part 1's path with an error naming it.

## Part 3: A public surface that is meant

1. **`ryo2d::core` is private.** Games use `ryo2d::prelude`, `ryo2d::testing`, `ryo2d::logging` and the macros; the CLI, the derive macro, the engine's own integration tests and benches use the doc-hidden `ryo2d::tooling`. No skill, example or optional crate names a `core` path.
2. **The prelude holds what a game spawns, queries, implements, stores or must name in a signature, and nothing else.** The engine's own loaders, system functions, the ECS modules the glob leaks, registration plumbing and statistics types leave. It stays one prelude: a game still needs only `use ryo2d::prelude::*`.
3. **What prelude signatures name is exported**: the clock types, `Playable`, the UI builder types, the scroll delta inside `InputEvent`, `PhysicsPaused`; and from `ryo2d::testing`, the image type its readbacks return and the audio log.
4. **A public name is the type's real name and shadows nothing a game file is likely to use.** The prelude has no `as` aliases (the skeleton's 40 are renamed at their definitions), and the engine's own `Path`, `Command`, `Trigger` and `Span` get names that do not collide with `std::path`, `std::process` and common crates. bevy_ecs's own names stay as they are.
5. **Networking is a cargo feature, `network`, off by default.** With it on, the prelude carries the networking names a game uses; the wire and dispatch internals leave the prelude either way. Moving it to its own crate belongs to the networking rethink.
6. **The layering is written down and held by a test.** `src/core/AGENTS.md` names the layers (foundation, platform, features, the scene and engine on top). `Color` and `Rect` move to the foundation, each module registers its own messages and asset types, and `PhysicsPaused` and `GpuError` live with what they describe. A test reads the modules' imports and fails on an upward dependency that is not in its list of named exceptions, each with its reason, so the cycle shrinks and cannot grow.
7. **Two lints hold the surface**: no `pub` item that cannot be reached (`unreachable_pub`), and a doc comment on every public item (`missing_docs`), both clean under `./dev lint`.
8. **Nothing unused is carried.** The `half` and `bitflags` dependencies go; `image` builds only the decoders the engine loads; the public items nothing references go, with the game-specific colours in `Color`.
9. **The `ryo-api` skill and the prelude agree in both directions.**

## Part 4: Files where you look for them

1. **A test module over about 500 lines lives in a sibling file**, a rule written in the notes and applied everywhere (22 files carry 1,500 or more inline test lines today). A `mod.rs` holds declarations, not a test suite.
2. **A feature's code is in one place.** `systems/` is dissolved: each system sits beside its component, and the juice components (tweens, squash and stretch, knockback, sprite animation) leave `ecs/` with them. `input_script.rs` moves into `input/`. `windows/` is named for what it holds, the developer windows. The private GPU tests in the public `testing/` folder get their own subfolder. `tests/skeleton.rs` and `tests/skeleton_reload.rs` join the end-to-end and integration suites. The integration tests that only repeat unit tests go.
3. **The line between `graphics/` and `render/` is restated and kept**: what crosses it the wrong way moves, the module docs say what is there, and draw order is documented once.
4. **No file holds more than about 2,000 lines of code unless its notes say why it is one thing.** `audio/engine.rs` is split first (the manager, voices, the mix, reloads, playing, music, the frame update), then `audio/mixer.rs`, `tilemap/stream.rs`, `graphics/atlas.rs`, `ui/immediate/context.rs`, `text/engine.rs` and the cell model in `physics/tiles.rs`.
5. **The last false lines are corrected**: the stale lines in the skills, the overview and the notes that the re-audit lists (its "Documentation truth" section); history and progress labels in notes move to the backlog records they came from; `build.sh`, `build.ps1` and the stale research list go; the root notes say what `docs/backlog/` holds.
6. **Demos share one layout**, and the `embedded()` helper six examples copy becomes one `MemorySource` constructor.

## Non-goals

- The networking rethink: only the feature gate and the prelude names change here.
- Triage of `docs/backlog/follow-ups.md` (about a third of its older items look fixed): it is the next item on the owner's list.
- Taking `Time` and `Input` out of the world for a scene callback stays, with its documented rule: it is what lets `ctx.input` and `ctx.world` be borrowed apart, 272 times in the examples.
- `on_enter` and `on_resume` returning a `SceneAction`.
- Removing every cycle between modules, or merging `graphics/` into `render/`.
- Fewer or merged demos, the `nigh_t` stub, the `attic/`.
- The scripted offscreen run's `process::exit` calls.
- New features of any kind.

## Anti-goals

- A behaviour change hidden in a move: in parts 2 to 4 the demo tour and the scripted games draw the same frames before and after.
- A failure that used to be logged and now panics.
- A prelude cut that breaks a bundled game, a demo or a skill example: every removed name is unused there or has a new home the skills name.
- Tests lost in a move: the number of tests is the same before and after each move.
- A slower frame: the foundation, UI and render benches stay within their noise across part 2.

## Constraints

- No new dependency.
- No `unwrap` in library code; British spelling; module notes name each rule's test; skills that change get one minor bump for each branch, with compiling examples; no stage, task or review labels in code or docs.
- Breaking changes are fine (the engine is an experiment); the bundled demos and games, the `init` template and the skills are updated with the engine.
- The one-shot input rule, the frame's order and every engine rule the notes name hold throughout; a note that a move makes false is corrected in the same commit.

## Left to the builder

- The exact shape of `EngineError`'s variants and of `GpuError`'s sources, given that the GPU fault is recorded from a callback on another thread.
- How a bounded `Animator` update is written.
- In parts 2 to 4: the views' names, the sub-structs' names, the layers' membership, the renamed types' new names and each split's files, each settled in that part's plan.
- Whether the prelude's agreement with `ryo-api` can be held by a cheap test; if not, it is checked by hand at the end of part 3.

## Part 2: details settled at planning

Settled on 2026-11-30 against main 96bd6096, after part 1 landed. The calls are mine.

**Two halves, each with its own plan and merge.** The first is what a game sees: the context's views, one owner for each piece of live state, and settings declared once (goals 1 to 4 and 6 to 8). The second is `Engine`'s own shape, which no game sees: its fields grouped into named parts, the GPU state in one `Option`, drawing a frame as named stages, and `EngineBuilder` and the UI pass in their own files (goal 5). The second half is a pure rearrangement and is the one that must hold the frame's speed, so it is planned and measured on its own.

### The context

- **`ctx.nodes()`** (`NodesView`) holds the seventeen UI-node methods without their `ui` affix: `spawn`, `spawn_file`, `template`, `spawn_in`, `update`, `id`, `focus`, `find`, `find_in`, `set`, `get`, `list_count`, `list_refresh`, `list_refresh_row`, `list_scroll_to`, `list_focus`, `list_index`, and `events` (the scene's UI events, today's `ui_events`). It is `nodes`, not `ui`: inside `Scene::ui(ui, ctx)` a `ctx.ui()` beside the `ui` parameter would name two different things.
- **`ctx.screen()`** (`ScreenView`): `size()` (one `Vec2`, in place of three readers), `scale_factor()`, `display_mode()`, `ui_scale()` (the scale in effect, in render pixels to a UI unit, the unit a request is made in; a game cannot read it today) and `set_ui_scale(Option<f32>)`. `ctx.window()` goes.
- **`ctx.cursor()`** (`CursorView`): `set`, `set_visible`, `set_confined`, `confinement_supported`, `set_locked`, `set_custom`, `set_custom_centered`. `show_cursor` and `hide_cursor` go.
- **No shorthands for what a field gives.** `resource`, `resource_mut`, `resource_or_default`, `insert_resource`, `spawn_child` and `skip_interpolation` go (`ctx.world` has each), `actions()` goes (`ctx.input.actions_mut()`), and `physics_mut()` goes (`physics()` gives the mutable handle, as `effects()` and `look()` do). The views and the resource accessors (`effects`, `look`, `lighting`, `ui_theme`, `fonts`, `debug_draw`, `render_pipeline`, `render_targets`, `physics`, `settings`) stay.
- **UI events.** `nodes().events()` gets a cursor of its own, so it and `messages::<UiEvent>()` each see every event; today whichever runs first takes them from the other. Both stay: one gives this scene's events, the other every scene's.
- **Fonts.** `ctx.fonts()` stays the context's one way to reach `Fonts`, and brings in fonts added as assets at once. `Fonts` otherwise follows the assets after the asset pump, at each UI pass and, new, before a frame's text is drawn; its rustdoc says so. A system, or a raw read of the resource, sees a font added earlier in the same frame from the next of those points, not at once: a resource cannot follow another when it is read. This is as far as goal 2's "whichever way `Fonts` is read" can go.
- **`UiHarness` keeps its own method names** (`spawn_ui`, `ui_set`, about 590 calls in tests): it is a test harness whose whole surface is UI, and renaming it buys a game nothing.
- **`WindowRequest` and `CursorRequest` stay public resources**, for systems; what is public in them is part 3's question.

### Live state

- **`WindowInfo` owns the live window facts**: the scale factor, the display mode, and now vsync and the UI scale in effect. `Engine` keeps no copy of any of them; `Input`'s and the screen mapping's scale factors are set from the one place that changes it. `Settings` stays what the player chose, and `AppliedSettings` what was last applied.
- **The debug switches live in one `DebugConfig` the engine owns**, begun from what the build resolved and the only copy read or changed while the game runs; the function keys, the console and the settings all change the FPS overlay through one function (today the console's `debug:fps` misses a copy, so it is applied twice).
- **`EngineConfig` cannot be changed after the build**: the engine holds it behind a wrapper that gives only shared access. Its `physics` field goes.

### Settings

- **The settings table gives a setting's default and its layering**, and the builder's overrides are a layer of the same type as the project file's, so the resolver's by-hand copies go.
- **The nine builder-only settings become project settings**: `system.target_fps`, `system.fixed_hz`, `system.resizable`, `system.ui_scale`, `system.ui_resolution`, `system.particle_budget`, `debug.ui_cache`, `debug.ui_fragments`, `debug.ui_retain`. A builder call still wins over `Ryo.toml`. `EngineConfig` holds the resolved settings and loses its copies of them. Three builder calls stay builder-only: `window_size` (the window's size is the player's, kept in their settings file, and the builder gives only its first value), and `hot_reload` and `asset_source` (code, not values).

### Scenes

- **`SceneManager::apply(action, world)`** is the one call that applies an action: it keeps the pauses in step and answers done, waiting (a transition is running) or quit. The UI pass, the scene's update and the console all use it.
- **A subsystem registers one scene scope** (a `SceneScope` of four functions: enter, leave, hold, release) in a `SceneScopes` resource; audio, particles, skeletons and the console's commands each register theirs, and the manager no longer names them. Entering and leaving a scene's scopes allocates nothing, since it happens for every scene callback.
- **The order of a builder's systems against a scene's inside the `Game` sets is today's order, made explicit**: the plan finds it with a test and pins it.
- **A missing engine resource** is found by one check at the start of a frame and ends the run with `EngineError::MissingResource`, naming it. A scene that removes one and reads it through the context in the same callback still panics there.

## Part 2, second half: details settled at planning

Settled on 2026-12-01 against main 9534769f, after the first half landed. The calls are mine. Three decisions of the first half changed while it was built, and the code and the module notes are their record: `EngineBuilder::ui_scale` takes the scale itself; inside the `Game` sets a scene's systems run before the builder's in both phases; and the engine checks for its own resources after each stage of the frame, not once a frame.

This half is goal 5: `Engine`'s own shape, which no game sees. It is a rearrangement. One behaviour changes, and it is named below.

### The parts

`Engine` has 106 fields today. It keeps four that every part reads (`config`, `debug`, `world`, `schedules`), and the rest move into parts, each a plain struct the engine owns:

- **`gpu: Option<GpuState>`**: the renderer, the sprite renderer, the batch, the UI renderer and the lighting renderer, made together when the GPU is ready. It is `None` before that and never half there.
- **`draw: DrawState`**: what drawing a frame keeps between frames (the drawers, the draw list, camera and light scratch, the asset-sync cursors).
- **`ui: UiPassState`**: the UI pass's state, and the text engine, the UI commands, the UI space and the prompts that the draw reads after it.
- **`window: WindowState`**, **`cursor: CursorState`**, **`dev_windows: DevWindows`** (only in a native build with the developer tools).
- **`diagnostics: Diagnostics`**: timings, statistics, the overlay mode, the slow-frame hold.
- **`pads: Pads`**, **`scripted: ScriptedRun`** (frame capture, the input script, the offscreen run), **`player_settings: PlayerSettingsState`** (what was last applied, a vsync change waiting for the window, the stores), **`run: RunState`** (the run's failure, its log, the game's name).

Rules:

- **A part is not a resource.** A resource is an entity in bevy_ecs 0.20, so one more of them shifts every later entity's id and the order a fresh query sees (the UI notes' rule 6; the first half's one changed frame came from exactly this). No resource, entity or archetype is added, removed or reordered by this work, and the demo tour is compared with main's byte for byte.
- **A field several parts read stays on `Engine`**; a field one concern owns moves into that concern's part. `debug` stays where the first half put it.
- **Borrow the part, do not take it.** The GPU state is borrowed for the draw; the five `take()`s and their put-back go, and with them the case where one missing renderer would drop the other four for good.
- **A stage is a function over the parts it needs**, never over the whole engine, so two parts can be borrowed at once. Where a borrow is held across other parts, fields are reached by path (`&mut self.ui.commands` beside `&mut self.world`), as they are today.
- **Code moves; it does not run at another time.** The order of statements in the engine's set-up, in the frame, in the UI pass and in the draw is kept, and so is where each timer starts and stops: the benches read those timers.

### Drawing a frame

`draw_frame` (661 lines) becomes a short function that names its stages in order: sync the GPU's copies of assets, let the scenes render, collect lights, plan the cameras, collect the world (particles, parallax, tiles, entities, world text), collect shadows, lines and debug shapes, build the UI, prepare the batches, finish the UI's frame, record statistics, render the pipeline, present. Each stage is a private function over `GpuState`, `DrawState`, the UI's parts and the world. What crosses from stage to stage is passed as values. Nothing a frame does allocates that did not before.

### The frame

- **One runner follows each stage with the resource check.** `frame_in_scope` stays the one place that states the frame's order; each stage runs through one function that checks for the engine's resources after it, so a stage added later cannot be without the check. A test per stage shows the next stage does not run.
- **A failed frame carries its error**, as a fatal GPU error does: `FrameOutcome::Failed(EngineError)`. The frame no longer keeps or logs it; whoever ends the run does, once.
- **The one behaviour change: a headless engine that failed has ended.** The step that fails returns the error, for a missing resource and a fatal GPU error alike, and every later step answers that the run has quit, as after a failed set-up. Today the three differ: a missing resource is checked and logged again on every later step, and a fatal GPU error is never kept at all. With it, the failure is logged when the run ends and not inside the frame, so a headless step logs nothing (its caller has the error) and an offscreen run logs it after that frame's capture report.

### Files

- `EngineBuilder` and the build's resolution (the resolved build, the settings file's read, the launch overrides) move to `engine/builder.rs`; `EngineConfig` to `engine/config.rs`, where its two first-window fields become `initial_window_size` and `initial_display_mode` so they do not read like the game's defaults in `settings`.
- The UI pass's functions and `UiPassState` move to `engine/ui_pass.rs`. Each part with behaviour sits with it: `GpuState` in `engine/gpu.rs`, `DrawState` with the draw, `WindowState`, `CursorState` and `DevWindows` with the window's code.
- Test modules stay where they are (part 4 moves them), and so do the files' names.

### Speed

The rearrangement must hold the frame's speed. Before the final review the benches that go through the frame (`foundation`, `text`, `ui_render`, `lighting`, `lines`, `particles`, `skeleton`, `tilemap`, `assets`, `dev_tools`, `saves`) are run on main and on the branch from binaries built once each, alternating, three times, on a quiet machine, and the medians compared; every guard in the benches must still be met. The allocation guards and the end-to-end suite pass unchanged throughout.

### Left for later

- The window loop, the offscreen run and the headless engine repeat the same after-frame, request, GPU-start and exit code; `Engine::new` is 326 lines and `draw_ui` 213. Each is a clean-up of its own.
- What is public in `Engine`, `EngineConfig` and `ResolvedSettings` is part 3's question.

## Part 3: details settled at planning

Settled on 2026-12-02 against main 39eabe3e. The calls are mine. Part 3 is built as two halves that merge one after the other, each with its own plan, as part 2 was:

- **The surface a game sees** (this section): goals 1 to 5 and 9, and from goal 8 the public items nothing references and the game colours.
- **What holds it** (settled when the first half has landed): goal 6's layering and its test, goal 7's two lints, and from goal 8 the dependencies. The lints' counts only mean something once `core` is private, which is why they come second.

Measured before planning: the prelude exports 717 names; 104 `ryo2d::core::` paths are named outside `src/`; making `core` private makes the compiler report 44 unused items and rustdoc 28 links to private items (3 today); and no module of the engine names the networking module.

### The crate's root

- **Public roots:** `ryo2d::prelude`, `ryo2d::testing` (native only), `ryo2d::logging`, the log and profiler macros, `ryo2d::project!`, `ryo2d::wgpu` (for a game's own render pass) and `ryo2d::DEV_TOOLS`. Hidden: `ryo2d::tooling`, and the `bevy_ecs` and `puffin` re-exports the derives and the profiler macros expand to.
- **`ryo2d::ecs` goes with `core`.** It is `core::ecs` under another name, engine systems included, and goal 1's list of roots does not have it. The ECS is presented through the prelude alone.
- **`ryo2d::tooling` holds what something outside `src/` names and nothing else**: what the `ryo2d` command uses today, and what the engine's own integration tests and benches, and one bundled demo's test that measures padded tilesets, reached through `core` (the asset pump, the audio engine and its system, the padded tilesets, the schedules and the functions that register the engine's systems and messages, the profiler's scope names, the capture readback, transform propagation, the loaders and networking internals that tests construct). It promises nothing and games do not use it.
- **`ryo2d::testing`'s hidden helpers stay where they are.** They belong to the harness they sit beside; giving them a file of their own is part 4's kind of move.
- **`ryo2d::project!()` expands to `::ryo2d::prelude::ProjectFile`**, a path that stays public.
- **Log targets and symbol names keep `ryo2d::core::..`**: a module's path does not change when the module stops being public, so `RYO_LOG` targets and the tests that read them are as they were.
- **Every item the compiler reports unused once `core` is private** is exported through `tooling` if something outside uses it, kept for tests only if unit tests of other things use it, kept behind its feature if only that feature's build uses it, and deleted otherwise, with the tests that tested only it. No `allow` is added. The engine's rustdoc builds without a warning.

### What the prelude loses and gains

- **Loses:** the engine's 16 asset loaders; `read_move_bindings`; the six modules the ECS glob leaks (`interpolate`, `kernel`, `pooling`, `propagate`, `transform`, `world_ext`), which become crate-private modules; and 15 networking wire and dispatch names (`ComponentBatchMessage`, `ComponentUpdateMessage`, `DespawnEntityMessage`, `FullStateSyncMessage`, `SpawnEntityMessage`, `ReplicationMessage`, `SerializedComponent`, `SerializedAction`, `ComponentRegistry`, `RpcRegistry`, `DirtyTracker`, `InputBuffer`, `InputProcessor`, `SequencedInput`, `apply_received_action`). None is used by a bundled game, a demo or a skill example.
- **Keeps, though goal 2's list reads otherwise:**
  - The statistics types `AssetStats`, `TypeStats` and `PoolStats` are what `ctx.assets().stats()` and `Pool::stats()` return, and the skills teach both, so goal 3 keeps them.
  - bevy_ecs's scheduling names (`IntoScheduleConfigs`, `ScheduleSystem`, `Mutable` and the rest of the kernel list) are named in the bounds of `add_systems` and of generic helpers, and some are traits that must be in scope for `.chain()` or `.is_changed()` to resolve.
  - `SerializedRpc` stays while both bundled networking games name it; what a networking game should have to name belongs to the networking rethink.
- **Gains what its signatures name:** `RealClock`, `GameClock`, `FixedClock`; `Playable`; winit's `MouseScrollDelta`; `PhysicsPaused`; `Engine` and `ProjectFile` (what `EngineBuilder` returns and takes); `DebugConfig` and `ReleaseConfig` (fields of `WorkspaceConfig`); `UiConsumed`, `CustomCursorData`, `TransitionRecord`; and the skeleton's key-frame alias under the name `SkeletonFrame`.
- **The UI's 19 builder types come as one module, `widgets`** (`widgets::Button`, `widgets::Slider`, ...), exported by the prelude as `steering` and `pass_ids` are. A helper's signature can name them, `use ryo2d::prelude::*` stays the only import, and `Button`, `List`, `Slot`, `Custom` and the rest do not land in every game file, which goal 4 would not allow. It also ends the clash between the progress bar's builder and the asset `Progress`.
- **`ryo2d::testing` gains** `RgbaImage` (what its readbacks return) and `AudioLogEntry` and `AudioLogKind` (what the audio log holds). The two log types and `HeadlessEngine::audio_log` stop being hidden, since the skills teach them. One function is new: `audio_log(&World)` reads the log of a world made by `audio_world`, which the audio skill's example did by naming the audio engine itself.
- **Signatures that named what no game can:** `GpuRenderContext::new` becomes crate-private (only the engine makes one); `IntGrid::names` becomes a `BTreeMap<i32, String>` (its hasher was a crate-private type); `WorkspaceConfig::env` becomes crate-private behind its `env_*` readers (it exposed `toml::Value`); `Time::frame_start` becomes crate-private (only the frame's pacing calls it, and it returned another crate's `Instant`). `WindowInfo` stops being `Clone` and `Copy`, so a stale copy cannot be written back.
- **Left as they are:** the networking signatures that name unexported types (`ReplicationStats`, `serde_json::Error` and others), for the networking rethink; and the fields of `WindowRequest` and `CursorRequest`, which stay public as the way a system, which has no `ctx`, asks for what `ctx.screen()` and `ctx.cursor()` ask for.

### Names

- **The 30 aliases go by renaming the types.** The 27 skeleton types take the names the prelude already gave them (`Animation` becomes `SkeletonClip`, `Timeline` `SkeletonTimeline`, `Space` `BoneSpace`, and so on), the particles' `Align` becomes `ParticleAlign` and the theme's `Look` becomes `UiLook`. No game, demo or skill changes, since those were already the public names. bevy_ecs's error is exported under its own name, `BevyError`, where it was `SystemError`.
- **Four renames a game sees:** the navigation `Path` is `NavPath`, the console's `Command` is `ConsoleCommand`, the gamepad's `Trigger` is `PadTrigger` and rich text's `Span` is `TextSpan`.
- **No file format changes.** A type's name is not written into `.skeleton.ron`, `.particles.ron`, a theme or the settings file (variants and fields are, and they keep their names), so every bundled file loads as it did.
- `Image`, `Rect`, `Color`, `Filter`, `Direction` and bevy's `Add`, `Insert`, `Remove` and `Event` stay: none shadows a standard name.

### Networking

- **`network` is a feature, off by default**, and `matchbox` turns it on. `renet` and `renet_netcode` are built only with it. The feature does nothing on the web, where the module has never been built.
- With it on, the prelude carries the 45 networking names left after the 15 above move to `tooling`.
- The networking demo and `leap-king` turn it on, and so do the skills' examples and the `./dev` commands that test the engine alone, so the same tests run as before.
- **A test keeps the gate cheap:** nothing in the engine outside the networking module, the module list and the prelude names networking, which is true today and is what lets one `cfg` switch it.

### What goes

- **The public items nothing references and no skill names:** `CursorHotspot`, five `Trail2D` setters, `right_stick_x`, `FULLSCREEN_QUAD`, the two effect texture views, `pixel_buffer_mut`, `SceneManager::transition_progress`, `top_mut` and `debug_stack`, `game_texture_view`, `clear_cache` and an unused console colour; and what the compiler reports once `core` is private, among it `time_block`, the effect pipeline's `apply_effects`, the frame timings' reserved `physics` field and the networking module's four debugging helpers, which nothing calls but their own eight tests.
- **About fifty public methods that a skill documents and nothing exercises stay**, and are listed in the backlog for its triage: each wants a test or a decision, which is more than a surface clean-up should take on.
- **The six game colours in `Color`** (`HEALTH_RED`, `MANA_BLUE`, `STAMINA_GREEN`, `XP_GOLD`, `PANEL_BG`, `PANEL_BORDER`). The demos that used the gold keep the same value as a constant of the demo kit, so their frames do not change.

### Held by tests

- **The prelude is read by a test** (the `pub use` lists in `src/lib.rs`, following its one glob), which checks: no export is an alias; none of the names `Path`, `Command`, `Trigger`, `Span` or a standard prelude name is exported; no export ends in `Loader`; every function and module the prelude exports is on a short named list, so one more is a deliberate line; and **every exported name appears in the `ryo-api` skill**.
- **The other direction of goal 9** is held by what already compiles every skill example against the prelude, by a test that no skill, example, crate, test, bench, template or architecture page names an engine module path (log targets are listed exceptions), and by one reading of the skill's signature lists at the end of this half.
- `ryo2d::core` and `ryo2d::ecs` failing to resolve are compile-fail examples in the crate's own docs.
- A test that only compiles shows each newly exported type can be written in a signature.

## Part 3, second half: details settled at planning

Settled on 2026-12-02 against main 55bfc432, after the first half landed. The calls are mine. Three decisions of the first half changed while it was built, and the code and the module notes are their record: the crate `rand` left the prelude and is the root `ryo2d::rand`; `right_stick_x` stays; and the file formats that nine loaders documented are on the asset types.

What is left of part 3 is built as two plans that merge one after the other:

- **The layers** (this section): goal 6.
- **The lints, the documentation and the dependencies** (settled when the layers have landed): goal 7's two lints, goal 8's dependencies, and the modules' overviews back in published rustdoc, each on its area's main type or in the crate docs, which the owner chose at the first half's merge.

Measured before planning: 295 imports between the 41 modules of `src/core`, one cycle of 35 modules, 42 pairs that import each other. No edge was added or removed by the first half.

### The layers

Four layers, lowest first. A module may name a module of its own layer or a lower one. Naming a higher one is an upward dependency, and needs a line in the list of named exceptions.

- **Foundation**: what every other layer is written with and that needs nothing above it: `hash`, `logging`, `profiler`, `error`, `time`, `schedule`, `state_machine`, `ecs`, `messages`, and two new small modules, `types` and `scene_scope`.
- **Platform**: what talks to the machine and holds what a frame is drawn with: `clipboard`, `config`, `window`, `windows`, `cursor`, `input`, `input_script`, `asset`, `audio`, `graphics`, `render`, `shaders`, `capture`.
- **Features**: what a game builds with: `text`, `ui`, `trail`, `lighting`, `particles`, `skeleton`, `tilemap`, `physics`, `navigation`, `gameplay`, `systems`, `saves`, `settings`, `diagnostics`, `network`.
- **The scene and the engine**: `scene`, `console`, `engine`, `testing`.

Rules:

- **Imports inside a layer are free.** Removing every cycle is a non-goal; `graphics` and `render` name each other 67 times and are one layer.
- **Test code may reach anywhere.** The rule is about what ships: a module's tests may build a whole engine.
- **The layers and the exceptions are written once, in `src/core/AGENTS.md`, and the test reads them from there.** A module in no layer, a module in two, an upward dependency not on the list, and a listed exception that no import needs any more each fail the test. So the list can only shrink, and a new module has to be given a layer.
- **Each exception says why it stands and what would remove it.** After this plan about two dozen remain, of three kinds: the renderer naming the features it draws (`render` to `ui`, `text`, `tilemap`, `trail`, `skeleton`, `lighting`); loaders and settings that live beside the platform and name a feature's types (`asset` to `skeleton`, `ui`, `particles`, `text`; `config` to `diagnostics`, `lighting`, `particles`, `ui`; `graphics` to `text` and `physics`; `windows` to `text`); and the drawable components that still live in `ecs` (`ecs` to `asset`, `graphics`, `render`, `shaders`, `particles`, `skeleton`). Part 4's moves (a loader beside its type, the juice components out of `ecs`) remove most of the last two kinds.

### What moves

- **`Color` and `Rect` are in `types`**, a foundation module, and no longer in the UI's. Ten modules named `ui` only for them. The prelude exports them as before.
- **Each module registers its own messages.** A module that owns message types has one function that registers them; the engine's set-up holds the one list that calls those functions. The `messages` module keeps the mechanism and the six messages of the tween, knockback and squash components, and stops naming ten other modules.
- **Each module registers its own asset types and loaders**, the same way: one function for each owner (`graphics`, `ecs`, `text`, `ui`, `audio`, `tilemap`, `particles`, `skeleton`), and the list that calls them, with the asset server, in the engine's set-up. The loaders' files stay where they are; moving each beside its type is part 4's.
- **`PhysicsPaused` is physics'**, where its one reader is.
- **What a module clears when a scene ends is registered through `scene_scope`**, a foundation module: `SceneScope`, `SceneScopes`, `SceneHolds` and `register_scene_scope` leave `scene`, which three lower modules named only for them. (Five modules already have a child called `scope`, so the new module is not called that.)
- **`EngineError` and `EngineResult` are the engine's.** The `error` module keeps `ErrorReport`, the one thing lower modules use, and stops naming `graphics` and `config`. `GpuError` stays with the GPU and `ProjectError` with the project file, which is where the design wanted them.
- **The developer console is in the top layer**: it runs scenes and reads the engine.

### Nothing is made in another order

A resource is an entity in bevy_ecs 0.20, so the order in which the engine's set-up inserts resources decides every later entity's id. Registering a message or an asset type inserts resources. So:

- **The lists keep today's order exactly**: the 31 message types in the order `register_engine_messages` has them (physics' six; the six of the tween, knockback and squash components; then particles, skeleton, gameplay, text, the UI, tile maps, saves, settings, input), and the sixteen asset types with their loaders in the order `insert_registry` has them. Each owner's types are already together in both lists, so giving each owner a function reorders nothing.
- **A type that moves is inserted where it was.** `PhysicsPaused`, `SceneScopes` and the rest are inserted by the same line of the set-up as before.
- **It is checked, not assumed**: a test lists the engine world's entities in the order they were made, each with the names of what it holds (from a table of the engine's own types, since bevy_ecs is built without its type names); the list is written out before and after each task that touches a registration, and must be the same list; and the demo tour is compared with main's at the end.

### Held by tests

- **One reader of source for the tests.** The surface's tests have two lexers with different rules for comments, strings and character literals. They become one, in a file the layering test shares, with the gaps the first half recorded closed.
- **The layering test** reads every non-test file of `src/core`, finds the modules it names (`use` trees over several lines, `crate::core::..` and `super::..` paths, `$crate::core::..` inside a macro), leaves out test-only code (a file declared under `cfg(test)`, and an item, field or statement that carries it), and checks the four things above against the notes. Its reader is tested on fixtures of its own.
