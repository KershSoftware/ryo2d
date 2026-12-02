# The Surface a Game Sees Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A game reaches the engine through `ryo2d::prelude`, `ryo2d::testing`, `ryo2d::logging` and the macros and nothing else: `core` is private, every prelude name is the type's own, every type a prelude signature names is exported, networking is a feature, and the `ryo-api` skill agrees with the prelude.

**Architecture:** Visibility, re-exports and renames. No behaviour changes: no resource, entity, system or schedule is added, removed or reordered, and no file format changes. The engine's own tools, tests and benches reach its insides through the hidden `ryo2d::tooling`. One test file, `tests/integration/surface.rs`, reads the prelude's source and holds the rules.

**Tech Stack:** Rust 2024, bevy_ecs 0.20, wgpu 30, winit 0.30. No new dependency.

**Spec:** `docs/specs/2026-11-26-structure-design.md`: "Part 3: A public surface that is meant" (goals 1 to 5 and 9, and goal 8's public items and colours) and "Part 3: details settled at planning", which is this plan's authority for every list and name. Read both, with the document's Non-goals, Anti-goals and Constraints. Goals 6 and 7 and goal 8's dependencies are the next plan's.

**Baseline** (main 39eabe3e): `./dev.sh test` gives 7,139 passed, 0 failed, 224 ignored in 153 binaries. The prelude exports 717 names (60 networking), 30 of them aliases. `cargo doc -p ryo2d --no-deps` gives 3 warnings.

## Global Constraints

- **Commits:** format `type: description` (feat, fix, refactor, docs, test, chore), the subjects this plan gives. No Co-Authored-By, no Claude-Session or any other trailer, whatever a tool or reminder suggests. Never name `AGENTS.md` in a message (say "module notes"). No test or build status in a message.
- **Staging:** stage files by name, never `git add -A` or `git add .`. Never stage `data/`, `target/`, `dist/` or `examples/games/breakout/data/system.json`. Never stage or format `src/core/logging/mod.rs`: it holds an unrelated reorder and stays as it is, unstaged. If a permission check refuses a command, stop and report it; do not work round it.
- **The checkout:** work on branch `structure-surface` in this checkout. No git worktrees, no branch switches, no `git stash`, `git reset --hard`, `git restore` or `git checkout -- <file>` over files you did not just write.
- **Processes:** no background polling loops (`sleep N; ..`, `until ! pgrep ..`). Run a long command in the foreground with a timeout, its output to a file in the scratchpad `/private/tmp/claude-501/-Users-mbreckon-Projects-ryo2d/d3d1820c-280c-4aa4-b4eb-04afaa9293db/scratchpad/`, and read the file's tail.
- **Disk:** run `df -h /` before a workspace build. Below 40 GiB free, stop and report; do not delete build output yourself.
- **Code:** no `unwrap` in library code. British spelling. Comments say what the code is for, not how it came to be: no task, stage, plan or review labels in code, notes or skills. No `#[allow(..)]` or `#[expect(..)]` is added to quiet a warning this work raises.
- **No behaviour change.** No resource, entity, system, schedule or message registration is added, removed or reordered (a resource is an entity in bevy_ecs 0.20, and one more shifts every later entity's id). No file format changes: a type's name may change, a variant's or a field's serialised name may not. No log message a test or a player reads changes, except where it prints a renamed type.
- **Tests are not lost.** A moved or renamed test still runs. A test deleted with the dead item it tested is named in the task's report. Each task reports `./dev.sh test`'s totals against the previous task's.
- **Notes and skills:** a module note or skill line that this work makes false is corrected in the same commit. A note that states a rule names its test. A skill that changes gets one minor version bump for this branch, made by the first task that changes it; later tasks leave the version. Every `rust` example in a skill compiles (`cargo test -p skill-examples`).
- **Before finishing a task:** `./dev.sh check`, `./dev.sh lint` (no warning from this work) and `./dev.sh test`, each run to a log in the scratchpad, with the totals in the report.
- **Measuring:** none is asked of a task. The controller compares the demo tour with main's at the end.

## Review Focus

1. **A build for the web with the `network` feature on, and a native build without it.** Both compile; the second builds no `renet`. Task 1's steps run both.
2. **The release build without developer tools and the `profiler` feature build**, once `core` is private: items only those builds use must not be reported unused or deleted. Task 6's steps run both.
3. **A file written before a rename.** The bundled `.skeleton.ron`, `.particles.ron` and theme files, and a settings file holding a trigger binding, load as before. No renamed type's name is written to a file (the skeleton loader reads file types of its own; bindings are saved as text from name tables, `input/actions.rs:390-440`), so the existing tests of the loaders and of the saved binding text hold this. Tasks 2 and 3 name those tests in their reports and change none of their expected text.
4. **`ryo2d::project!()` in a file that imports nothing from the engine.** The macro's output must resolve by absolute path. Task 5 adds the test.
5. **A game with its own `Button` type and its own `widgets` module.** A local name shadows a glob import, so both compile beside `use ryo2d::prelude::*`. Task 4 adds the test.

---

### Task 1: Networking is the `network` feature

**Files:**
- Modify: `Cargo.toml` (`[features]`; `renet` and `renet_netcode` at lines 76-77 become optional)
- Modify: `src/core/mod.rs:16-17`, `src/lib.rs:322-367` (the seven networking `pub use` blocks)
- Modify: `tests/integration.rs` (modules `network`, `network_input`, `network_action`, `input_handler`, `prediction`), `tests/e2e.rs:31` (module `network`)
- Modify: `tests/skill-examples/Cargo.toml`, `examples/demos/networking/Cargo.toml` (`features = ["network"]`); `examples/games/leap-king/Cargo.toml` keeps `matchbox`
- Modify: `dev.sh`, `dev.ps1` (the commands that test or cover the engine alone)
- Modify: `src/core/network/AGENTS.md`, `docs/architecture/network.md`, `docs/architecture/overview.md:13`, root `AGENTS.md` (the `ryo2d-derive` row), `.claude/skills/ryo-network/SKILL.md`, `.claude/skills/ryo-api/SKILL.md` (the Networking section's opening), `.claude/skills/ryo-engine-dev/SKILL.md:174` (the last three say the `NetworkInput` derive is re-exported by `ryo2d`: with the feature)
- Test: `src/core/mod.rs` (a `#[cfg(test)] mod tests`)

**Interfaces:**
- Produces: the feature `network = ["dep:renet", "dep:renet_netcode"]` and `matchbox = ["network", "matchbox_socket"]`. The condition for everything networking is `#[cfg(all(feature = "network", not(target_arch = "wasm32")))]`; the two WebRTC names keep `#[cfg(all(feature = "matchbox", not(target_arch = "wasm32")))]`.
- Produces: with the feature on the prelude exports the same 60 networking names as today (Task 7 trims them).

- [ ] **Step 1: Record the starting point.** `cargo tree -p ryo2d -e normal | grep -c renet` prints a number above 0. Keep it for the report.

- [ ] **Step 2: Write the test that keeps the gate one `cfg`**, in `src/core/mod.rs`, in the shape of `taffy_is_named_only_in_the_layout_module` (`src/core/ui/layout/mod.rs:427-457`):

```rust
/// One `cfg` switches networking off because nothing else in the engine names it
#[test]
fn networking_is_named_only_in_its_module_the_module_list_and_the_prelude() {
  // Walk every `.rs` file under `src/`. Skip `src/core/network/`, `src/core/mod.rs`
  // and `src/lib.rs`. In the rest, a line that is not a comment must not contain
  // `core::network`, `renet::`, `renet_netcode` or `matchbox_socket`.
  // Collect `file:line` of each offender and assert the list is empty.
  // Assert more than 20 files were scanned.
}
```

Run: `cargo test -p ryo2d --lib -- networking_is_named_only`. Expected: PASS (it is true today; the test pins it). Confirm it can fail: add `use crate::core::network;` to any other module, see it FAIL naming that line, and take the line out.

- [ ] **Step 3: Add the feature and the conditions.** `Cargo.toml` as in Interfaces. `src/core/mod.rs` and each of the seven prelude blocks take the condition. The five integration modules and the e2e module take `#[cfg(feature = "network")]`. The skill examples and the networking demo turn the feature on.

- [ ] **Step 4: Check each build.**

```bash
cargo check -p ryo2d --lib                                             # no feature
cargo tree -p ryo2d -e normal | grep -c renet                          # prints 0
cargo check -p ryo2d --lib --features network
cargo check -p ryo2d --lib --features matchbox
cargo check -p ryo2d --lib --target wasm32-unknown-unknown --features network
cargo test -p ryo2d --lib --features network -- core::network          # the module's unit tests run
cargo test -p ryo2d --lib -- core::network                             # 0 tests: the module is not built
```

Expected: each compiles without a warning; the counts as noted.

- [ ] **Step 5: Keep the same tests running from the dev scripts.** In `dev.sh` and `dev.ps1`, every command that tests or measures coverage of the engine package alone (`test:unit`, `test:integration`, `test:e2e`, the three coverage commands, and the test that `watch` runs) gains `--features network`. The workspace commands need nothing: `leap-king` and the networking demo turn the feature on for the whole build. `./dev.sh lint`'s two engine-only lines (the web target and `--release`) are the builds without networking; say so in a comment beside them.

- [ ] **Step 6: Say it where a game developer reads.** The networking notes, `docs/architecture/network.md`, `ryo-network`'s opening and `ryo-api`'s Networking section each say: networking is the `network` feature (`ryo2d = { .., features = ["network"] }`), off by default, `matchbox` turns it on, and it is not built for the web. The prelude's networking comment in `src/lib.rs` says the same in one line, so a game that names `NetworkClient` without the feature finds the reason in the rustdoc.

- [ ] **Step 7: Run the task's closing checks** (Global Constraints). Expected totals: 7,140 passed (the baseline and the new test), 0 failed, 224 ignored.

- [ ] **Step 8: Commit**

```bash
git commit -m "feat: networking is a cargo feature, off by default"
```

---

### Task 2: Every prelude name is the type's own name

**Files:**
- Create: `tests/integration/surface.rs`; Modify: `tests/integration.rs` (declare it as the others are)
- Modify: `src/core/skeleton/*.rs` and every user of the 27 types the compiler names (the skeleton loader in `src/core/asset/loaders/skeleton.rs`, `src/core/render/`, `src/core/testing/sheet.rs`, `src/core/diagnostics/` and others)
- Modify: `src/core/particles/effect.rs:189` and its users; `src/core/ui/theme/look.rs:71` and its users
- Modify: `src/core/ecs/kernel.rs:21`, `src/core/engine/mod.rs:373`, `src/core/skeleton/animation.rs:19`
- Modify: `src/lib.rs` (the prelude's skeleton, particles and UI lists)
- Modify: the notes under `src/core/skeleton/`, `src/core/particles/` and `src/core/ui/` where they use an old name; and where `SystemError` is named: `src/core/ecs/AGENTS.md:39`, `docs/architecture/overview.md:106`, `.claude/skills/ryo-api/SKILL.md:47`, `ryo-game-dev/SKILL.md:228`, `ryo-ecs-internals/SKILL.md:145`

**Interfaces:**
- Produces, in `tests/integration/surface.rs`, for every later task:

```rust
/// One name the prelude exports
struct Export {
  /// The name a game writes
  name: String,
  /// The name at the definition; differs from `name` only for an alias
  real: String,
  /// `Some("widgets")` for a name inside a module the prelude declares itself
  module: Option<String>,
}

/// Every name `ryo2d::prelude` exports, read from the source
fn prelude_exports() -> Vec<Export>;

/// A file of the repository, by its path from the root
fn repo_file(path: &str) -> String;
```

- `prelude_exports` reads `src/lib.rs` between `pub mod prelude {` and its closing brace. It takes `pub use a::b::Name;`, `pub use a::b::{A, B as C, d::{E}};` (nested groups too) and attributes on them (a name counts whatever its `cfg`). For `pub use crate::core::<m>::*;` it follows into `src/core/<m>/mod.rs`, and for `pub use <child>::*;` there into `src/core/<m>/<child>.rs`, taking `pub use` items (never `pub(crate) use`) and `pub mod <name>;` declarations as names. It panics on a glob it cannot follow. A `pub mod <name> { .. }` written inside the prelude gives `<name>` and each inner export with `module: Some(<name>)`.
- Produces the names: the 27 skeleton types below, `ParticleAlign`, `UiLook`, `BevyError`, `SkeletonFrame`.

The renames, each made at the definition (old name, new name):

| Old | New | Old | New |
|---|---|---|---|
| `Animation` | `SkeletonClip` | `Skin` | `SkeletonSkin` |
| `Attachment` | `SkeletonAttachment` | `Space` | `BoneSpace` |
| `Constraint` | `SkeletonConstraint` | `SpringOverride` | `SpringConstraintOverride` |
| `ConstraintId` | `SkeletonConstraintId` | `SpringSetup` | `SpringConstraintSetup` |
| `ConstraintOverride` | `SkeletonConstraintOverride` | `SpringValues` | `SpringConstraintValues` |
| `Curve` | `SkeletonCurve` | `Timeline` | `SkeletonTimeline` |
| `EventAudio` | `SkeletonEventAudio` | `TrackEntry` | `SkeletonTrackEntry` |
| `EventData` | `SkeletonEventData` | `TrackEntryId` | `SkeletonTrackEntryId` |
| `EventValues` | `SkeletonEventValues` | `TrackEventKind` | `SkeletonTrackEventKind` |
| `IkOverride` | `IkConstraintOverride` | `TransformMix` | `TransformConstraintMix` |
| `Influence` | `SkeletonInfluence` | `TransformMixOverride` | `TransformConstraintOverride` |
| `Inherit` | `BoneInherit` | `TransformOffset` | `TransformConstraintOffset` |
| `MixBlend` | `SkeletonMixBlend` | `TransformSetup` | `TransformConstraintSetup` |
| `Region` | `SkeletonRegion` | | |

All 27 are in `src/core/skeleton/`. Also: particles' `Align` becomes `ParticleAlign`; the theme's `Look` becomes `UiLook`; the skeleton's alias `Frame<T>` becomes `SkeletonFrame<T>` and joins the prelude's skeleton list; `kernel.rs` exports `bevy_ecs::error::BevyError` under that name, and `SystemError` goes.

Names that share an old name and do **not** change: sprites' `Animation` (`graphics/animation.rs`), particles' `Curve` and `Space`, the UI's `Skin` and `Align`, render's `Look`, the test-local `struct Frame;` at `skeleton/system.rs:560`, and any variant or field called by one of these words.

- [ ] **Step 1: Write the reader and two tests** in `tests/integration/surface.rs`:

```rust
#[test]
fn the_prelude_reader_finds_what_the_prelude_exports() {
  let exports = prelude_exports();
  for known in ["Transform", "Entity", "SceneContext", "KeyCode", "Query", "Vec2", "steering"] {
    assert!(exports.iter().any(|e| e.name == known), "{known} is missing");
  }
  assert!(exports.len() > 600, "only {} names read", exports.len());
}

#[test]
fn the_prelude_exports_every_name_under_its_own_name() {
  let aliases: Vec<String> = prelude_exports()
    .into_iter()
    .filter(|e| e.name != e.real)
    .map(|e| format!("{} is {}", e.name, e.real))
    .collect();
  assert!(aliases.is_empty(), "aliases in the prelude: {aliases:?}");
}
```

- [ ] **Step 2: Run them.** `cargo test -p ryo2d --test integration -- surface`. Expected: the first PASSES; the second FAILS listing 30 aliases (27 skeleton, `ParticleAlign`, `UiLook`, `SystemError`).

- [ ] **Step 3: Rename each type at its definition** and follow the compiler. Rename one type, build, fix what it names, then the next: a search and replace across the tree would catch the names that must not change. The build is `cargo check -p ryo2d --all-targets --features network`: test code names these types too (`render/entities/cull_tests.rs`, `testing/gpu_world.rs`, `testing/mesh_gpu.rs`, the loader's tests in `asset/loaders/skeleton.rs`), and a build of the library alone would not see it. The prelude's lists lose every `as`.

- [ ] **Step 4: Run the tests.** Expected: both PASS. Then `cargo test -p ryo2d --lib -- core::skeleton core::particles core::ui::theme` and `cargo test -p ryo2d --test integration`: PASS, with expected strings updated only where a test prints a renamed type through `Debug`. The loaders' tests reading the bundled `.skeleton.ron`, `.particles.ron` and theme files pass unchanged; name them in the report.

- [ ] **Step 5: Correct the notes** that use an old name, and any skill line that names `SystemError`.

- [ ] **Step 6: Run the task's closing checks.** Expected totals: Task 1's and 2 more.

- [ ] **Step 7: Commit**

```bash
git commit -m "refactor: every prelude name is the type's own name"
```

---

### Task 3: Four names that shadowed common ones

**Files:**
- Modify: `src/core/navigation/path.rs:63` and `navigation/{pathfinder,mod,agent}.rs` (two doc examples in `pathfinder.rs`, at 329 and 385), `src/core/tilemap/view.rs:591,601` (a doc example that returns the path)
- Modify: `src/core/console/command.rs:85` and `console/{dispatch,builtins,registry,scope,mod}.rs`, `src/core/engine/builder.rs`, `src/core/engine/tests.rs`
- Modify: `src/core/input/devices.rs:183` and `input/{actions,oneshot,pads,analogue,labels,mod,players}.rs`, `src/core/input_script.rs`, `src/core/testing/headless.rs`
- Modify: `src/core/text/rich.rs:17` and `text/{markup,mod,engine}.rs`, `src/core/ui/widgets/prompt.rs`
- Modify: `src/lib.rs` (the prelude's four entries)
- Modify: `examples/demos/tile-grids/src/walker.rs`, `examples/demo-kit/src/scene.rs`, `tests/integration/navigation.rs`, `tests/integration/console.rs`, `tests/input_players_alloc.rs`, `tests/e2e/headless_engine.rs`
- Modify: the notes under `src/core/navigation/`, `console/`, `input/` and `text/`; the skills `ryo-api`, `ryo-console`, `ryo-controller`, `ryo-text`, `ryo-tilemap` (line 506, a compiled example's note), `ryo-engine-dev` (line 159) and any other that names one of the four
- Test: `tests/integration/surface.rs`

**Interfaces:**
- Consumes: `prelude_exports()` (Task 2).
- Produces: `NavPath` (was `navigation::Path`), `ConsoleCommand<'a>` (was `console::Command`), `PadTrigger` (was `input::Trigger`), `TextSpan` (was `text::Span`).

Not renamed: `std::path::Path` (14 files of `src/` import it), `std::process::Command`, the CLI's own `Command` enum, the private `Trigger` in `particles/sub.rs`, the private `Span`s in `audio/`, `particles/grid.rs:81` and `tilemap/stream.rs:735`, and variants called `Path` (`ui/theme/mod.rs:415`, `capture/mod.rs:39`, `asset/server.rs:113`).

No file holds one of the four names: a binding to a trigger is saved as text from a name table (`"Pad:LeftTrigger"`, `"Axis:LeftTrigger+"`; `input/actions.rs:390-440`), and the input script matches the same words. The existing tests of that text must pass with their strings untouched; name them in the report.

- [ ] **Step 1: Write the test** in `tests/integration/surface.rs`:

```rust
#[test]
fn the_prelude_shadows_no_name_a_game_file_is_likely_to_use() {
  const TAKEN: &[&str] = &[
    "Path", "Command", "Trigger", "Span", "Option", "Result", "Error", "Box", "Vec", "String",
    "Duration", "Instant", "Range",
  ];
  let clashes: Vec<String> =
    prelude_exports().into_iter().map(|e| e.name).filter(|n| TAKEN.contains(&n.as_str())).collect();
  assert!(clashes.is_empty(), "the prelude exports {clashes:?}");
}
```

Run: FAIL naming `Path`, `Command`, `Trigger`, `Span`.

- [ ] **Step 2: Rename the four**, each at its definition, following the compiler (`cargo check --workspace --all-targets`), then the doc examples, the examples, the tests, the notes and the skills.

- [ ] **Step 3: Run** `cargo test -p ryo2d --test integration -- surface navigation console`, `cargo test -p ryo2d --lib --features network -- core::input core::text core::console core::navigation`, `cargo test -p ryo2d --doc --features network` and `cargo test -p skill-examples`. Expected: PASS.

- [ ] **Step 4: Run the task's closing checks.** Expected totals: Task 2's and 1 more.

- [ ] **Step 5: Commit**

```bash
git commit -m "refactor: the navigation path, console command, pad trigger and text span have names of their own"
```

---

### Task 4: What a prelude signature names is exported

**Files:**
- Modify: `src/lib.rs` (the prelude)
- Modify: `src/core/testing/mod.rs` (three re-exports and one function), `src/core/audio/log.rs:13,59-62` and `src/core/testing/headless.rs:667` (the audio log's two types and `HeadlessEngine::audio_log` lose `#[doc(hidden)]`), `src/core/state_machine/mod.rs:107` (re-export `TransitionRecord`, which sits in the private `fsm` module)
- Modify: `src/core/graphics/gpu_context.rs:41`, `src/core/tilemap/map.rs:35` with `tilemap/kinds.rs:798` and the loaders that fill the names, `src/core/config/workspace.rs:178`, `crates/ryo2d-cli/src/commands/build.rs:343`, `src/core/time.rs:274`, `src/core/window.rs:55`
- Modify (they named these through `core`): `examples/games/bullet-hell/tests/headless.rs`, `examples/games/breakout/tests/menus.rs`, `examples/games/leap-king/tests/rain.rs`, `examples/games/leap-king/tests/headless.rs`, `examples/games/leap-king/src/scenes/game.rs:3472`, `examples/demos/skeleton/tests/pages.rs`, `examples/demos/audio/tests/pages.rs`, `tests/tilemap_alloc.rs:42`, `tests/skeleton.rs:12`, `tests/e2e/audio.rs:6`, `tests/integration/support.rs:5`
- Modify: `.claude/skills/ryo-api/SKILL.md` (lines about the clocks, `Time::frame_start` at 320, `Playable`, the UI builders, the scroll delta, `PhysicsPaused`, the audio log, the readback image, `ProjectFile`, `WorkspaceConfig`, `IntGrid`), `ryo-audio/SKILL.md:481-510` (its testing section and the compiled example at 487, which names the audio engine), `ryo-ui/SKILL.md` (the builders' module), and the notes of the modules touched
- Test: `tests/integration/surface.rs`

**Interfaces:**
- Consumes: `SkeletonFrame` (Task 2).
- Produces, in the prelude: `RealClock`, `GameClock`, `FixedClock`; `Playable`; `MouseScrollDelta` (winit's, beside `MouseButton`); `PhysicsPaused`; `Engine`; `ProjectFile`; `DebugConfig`; `ReleaseConfig`; `UiConsumed`; `CustomCursorData`; `TransitionRecord`.
- Produces, in the prelude, a module written there:

```rust
/// The builder each of `UiContext`'s widget methods returns, for a helper's signature
pub mod widgets {
  pub use crate::core::ui::{
    Button, Checkbox, ChoiceList, Container, Custom, Dropdown, ImageWidget, List, Modal,
    Progress, Prompt, Radio, Rebind, Scroll, Slider, Slot, Tabs, TextInput, Toggle,
  };
}
```

- Produces, in `ryo2d::testing`: `RgbaImage` (`image::RgbaImage`), `AudioLogEntry`, `AudioLogKind`, all documented, and one new function beside `audio_world` and `audio_step`:

```rust
/// What the audio engine of a world made by [`audio_world`] did with each voice
/// and bus, oldest first: what [`HeadlessEngine::audio_log`] gives for an engine
pub fn audio_log(world: &World) -> Vec<AudioLogEntry>;
```

  It returns an empty list for a world with no audio engine.
- Changes: `GpuRenderContext::new` is `pub(crate)`. `IntGrid::names` is `std::collections::BTreeMap<i32, String>`. `WorkspaceConfig::env` is `pub(crate)` (its readers `env_str`, `env_bool`, `env_int`, `env_float` and `has_env` stay public). `Time::frame_start` is `pub(crate)` (the frame's pacing calls it, `engine/frame.rs:716`). `WindowInfo` no longer derives `Clone` or `Copy`.

- [ ] **Step 1: Write the tests** in `tests/integration/surface.rs`. They are compile checks: the test passes when the file compiles.

```rust
/// Each type a prelude signature names can be written in a game's own signature
mod nameable {
  use ryo2d::prelude::*;

  fn _clocks(time: &Time) -> (&RealClock, &GameClock, &FixedClock) {
    (&time.real, &time.game, &time.fixed)
  }
  fn _scroll(event: &InputEvent) -> Option<&MouseScrollDelta> {
    match event {
      InputEvent::Scroll(delta) => Some(delta),
      _ => None,
    }
  }
  fn _paused(world: &World) -> Option<&PhysicsPaused> {
    world.get_resource::<PhysicsPaused>()
  }
  fn _engine(builder: EngineBuilder) -> Engine {
    builder.build()
  }
  fn _project(builder: EngineBuilder, file: ProjectFile) -> EngineBuilder {
    builder.project(file)
  }
  fn _config(config: &WorkspaceConfig) -> (&DebugConfig, &ReleaseConfig) {
    (&config.debug, &config.release)
  }
  // One function for each of: Playable, UiConsumed, CustomCursorData, TransitionRecord,
  // SkeletonFrame, and the 19 builders (`fn _button<'u, 'a>(ui: &'u mut UiContext<'a>) ->
  // widgets::Button<'u, 'a>`, with each builder's own lifetimes and arguments).
}

/// A game's own `Button` and its own `widgets` module shadow the prelude's
mod shadowing {
  use ryo2d::prelude::*;

  struct Button;
  mod widgets {
    pub struct Mine;
  }
  fn _both(_: Button, _: widgets::Mine, _: Transform) {}
}

mod testing_names {
  use ryo2d::testing::{AudioLogEntry, AudioLogKind, HeadlessEngine, RgbaImage};

  fn _frame(engine: &HeadlessEngine) -> Option<RgbaImage> {
    engine.frame().ok()
  }
  fn _kind(entry: &AudioLogEntry) -> &AudioLogKind {
    &entry.kind
  }
}

#[test]
fn every_type_a_prelude_signature_names_can_be_named() {}
```

Write each function against the real signature (the bodies above show the intent; adjust a body to the method's real shape, never the list of names).

And beside the tests of `audio_world` (where `src/core/testing/` keeps them), `the_audio_log_of_a_world_lists_what_its_engine_did`: make an `audio_world`, play a clip made with `AudioClip::from_frames`, step it with `audio_step`, and assert `audio_log(&world)` holds an entry of kind `AudioLogKind::Start`; and assert `audio_log(&World::new())` is empty.

- [ ] **Step 2: Build it.** `cargo test -p ryo2d --test integration --no-run`. Expected: FAILS to compile, naming the types not found.

- [ ] **Step 3: Export the names** as Interfaces lists them, write `audio_log`, and make the five changes to signatures. `IntGrid`'s names are built at `tilemap/ldtk/build.rs:825`, and `intgrid_table` takes the new map type; nothing reads the names in an order (the two places that print them sort them first), and the tilemap tests pass unchanged. The CLI's test at `build.rs:343` builds its config as the tests below it do (`WorkspaceConfig::default()`, then the field): a struct with a private field cannot be built by a literal outside its crate.

- [ ] **Step 4: Move the eleven files** from `ryo2d::core::audio::..` to `ryo2d::testing::..` and from `ryo2d::core::scene::PhysicsPaused` to the prelude.

- [ ] **Step 5: Run** `cargo test -p ryo2d --test integration -- surface`, `cargo test -p ryo2d --lib -- core::tilemap core::config core::time core::window`, `cargo test -p ryo2d-cli` and `cargo test -p skill-examples`. Expected: PASS.

- [ ] **Step 6: Correct the skills and notes** listed under Files: each names the type where a game gets it (`widgets::Button`, `ryo2d::testing::RgbaImage`), and no line sends a reader to a `core` path for one of these. `ryo-audio`'s example reads the log with `audio_log(&world)` and imports nothing from `core`; its text and `ryo-api`'s stop calling the audio log hidden. `ryo-api:320` drops `frame_start`.

- [ ] **Step 7: Run the task's closing checks.** Expected totals: Task 3's and 2 more. In the report, list any signature of a prelude type that still names a type the prelude lacks. Expected and left: the networking ones, and `EngineBuilder::memory_saves`, whose `MemorySaves` is `ryo2d::testing`'s.

- [ ] **Step 8: Commit**

```bash
git commit -m "feat: the prelude exports every type its signatures name"
```

---

### Task 5: Tools, tests and skills name the engine through its public roots

`core` stays public in this task; Task 6 closes it.

**Files:**
- Modify: `src/lib.rs` (`tooling`; the crate docs' links at lines 36, 45 and 72)
- Modify: `crates/ryo2d-derive/src/lib.rs:393,436,441`
- Modify: `crates/ryo2d-cli/src/commands/{export,build,mod,dev,sheet,init}.rs`, `crates/ryo2d-cli/src/args.rs:6`, `crates/ryo2d-cli/AGENTS.md:16`
- Modify: `crates/ryo2d-procgen/src/config.rs:162-163`, `crates/ryo2d-procgen/src/grid.rs:6`
- Modify: `examples/games/leap-king/src/network.rs`, `examples/games/leap-king/src/scenes/game.rs`, `examples/demos/networking/src/scenes/game.rs`, `examples/demos/tile-grids/tests/pages.rs` (the one example test that takes from `tooling`: it measures padded tilesets)
- Modify: `src/core/config/AGENTS.md:61` (what `project!()` expands to)
- Modify: `tests/{audio_alloc,asset_pump_alloc,skeleton_reload,tilemap_alloc,particles_alloc}.rs`, `tests/integration/{support,console,project_file,network_input,network_action,input_handler,prediction,profiler,audio_files,ui_file_validity,transform}.rs`, `tests/e2e/{capture_readback,headless_engine,custom_shaders}.rs`
- Modify: `benches/{audio,tilemap,assets,particles,foundation}.rs`
- Modify: the doc examples at `src/core/network/replication/networked_value.rs:63,141,183,215` and `src/core/saves/versions.rs:39`
- Modify: `.claude/skills/ryo-api/SKILL.md` (lines 132, 537, 660, 1381-1382, 1459, 1803-1804), `ryo-audio`, `ryo-profiler/SKILL.md:59`, and any other skill or `docs/architecture/` page the test names
- Test: `tests/integration/surface.rs`, `tests/integration/project_file.rs`

**Interfaces:**
- Consumes: `repo_file` (Task 2); the exports of Task 4.
- Produces `ryo2d::tooling`, which keeps what it has and gains exactly these:

```rust
pub use crate::core::asset::pump;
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
```

  each under the `cfg` its item has. A name a file reached through `ryo2d::core::..` or `ryo2d::ecs::..` that the prelude, `ryo2d::testing` or `ryo2d::logging` exports is taken from there instead, never from `tooling`: the CLI's `Workspace` and `WorkspaceConfig` are the prelude's. If a file needs an engine item that is on none of these, add it to `tooling` and name it in the report.
- Produces: `ryo2d::project!()` expands to `::ryo2d::prelude::ProjectFile::from_toml(..)` and `::ryo2d::prelude::ProjectFile::none()`.

- [ ] **Step 1: Write the test** in `tests/integration/surface.rs`:

```rust
/// Outside the engine nothing names one of its modules
#[test]
fn nothing_outside_the_engine_names_an_engine_module_path() {
  // Walk `examples/`, `crates/`, `tests/`, `benches/`, `.claude/skills/` and
  // `docs/architecture/`, taking `.rs`, `.md`, `.tmpl` and `.toml` files and skipping
  // any `target/`, `dist/` or `data/` folder and this file.
  // A hit is `ryo2d::core::` or `ryo2d::ecs` followed by `::` or `;` (build the two
  // patterns from parts so this file holds neither).
  // Not a hit: in a `.rs` file, one inside a string literal (a log target or a symbol's
  // name is the module's path, which privacy does not change); and a line on EXCEPTIONS.
  // Assert no hit, printing `file:line: text` for each, and that more than 300 files
  // were scanned.
}

/// (file, text on the line, why it stays)
const EXCEPTIONS: &[(&str, &str, &str)] = &[
  (
    ".claude/skills/ryo-profiler/SKILL.md",
    "windows::profiler_window",
    "a log target: the module's path, not an import",
  ),
  (
    "tests/dev_tools_alloc.rs",
    "console",
    "a comment on the symbol names the test finds in backtraces",
  ),
];
```

and in `tests/integration/project_file.rs`, a test in a module that imports nothing:

```rust
mod no_imports {
  #[test]
  fn the_project_macro_needs_no_import() {
    let _file = ryo2d::project!();
  }
}
```

(use the form of the call the file's other tests use, with the fixture they use).

- [ ] **Step 2: Run them.** `cargo test -p ryo2d --test integration -- surface no_imports`. Expected: the first FAILS with about a hundred hits; the second passes or fails by how the macro's path resolves today, and must pass after Step 3.

- [ ] **Step 3: Grow `tooling`, change the macro's path, and move every file** under Files to the prelude, `ryo2d::testing`, `ryo2d::logging` or `ryo2d::tooling`. In the skills, a line that named a `core` path names the public one (Task 4 exported what they pointed at); `ryo-api:132` says the engine's systems are not a game's to call and gives no path; `ryo-api:537` drops `EngineConfig` and `ResolvedSettings`, which no game can obtain; `ryo-profiler:59` describes the raw measurement without a path.

- [ ] **Step 4: Run** the two tests, `cargo test -p ryo2d --doc --features network` (the four networking doc examples are built only with the feature), `cargo check --workspace --all-targets` and `cargo test -p ryo2d-cli`. Expected: PASS.

- [ ] **Step 5: Run the task's closing checks.** Expected totals: Task 4's and 2 more.

- [ ] **Step 6: Commit**

```bash
git commit -m "refactor: tools, tests and skills name the engine through its public roots"
```

---

### Task 6: The engine's modules are private

**Files:**
- Modify: `src/lib.rs` (line 50; line 67; the crate docs)
- Modify: each file the compiler and rustdoc name once `core` is private
- Modify: `src/core/AGENTS.md` (lines 8 and 12 and the surface's rules), `src/core/ecs/AGENTS.md`, `src/core/ecs/kernel.rs` and `src/core/ecs/mod.rs` (their module docs), `docs/architecture/overview.md` (lines 9, 17, 33), root `AGENTS.md` (the `src/` row), `.claude/skills/ryo-engine-dev/SKILL.md` (line 172 and its public API section), `.claude/skills/ryo-ecs-internals/SKILL.md` (its description and where it says `ryo2d::ecs`)

**Interfaces:**
- Consumes: Task 5's `tooling`.
- Produces: `mod core;` (private) and no `pub use core::ecs`. The crate's public roots are `prelude`, `testing`, `logging`, the macros, `project!`, `wgpu`, `DEV_TOOLS`, and hidden `tooling`, `bevy_ecs` and (with `profiler`) `puffin`.

- [ ] **Step 1: Write the failing examples** in the crate docs of `src/lib.rs`, under a short heading that says what a game may name:

```rust
//! ```compile_fail,E0603
//! use ryo2d::core::scene::Scene;
//! ```
//!
//! ```compile_fail,E0432
//! use ryo2d::ecs::World;
//! ```
```

(The stable toolchain does not check the error code, only that the example fails to compile; the codes say which failure is meant.)

Run: `cargo test -p ryo2d --doc`. Expected: both FAIL ("test compiled successfully").

- [ ] **Step 2: Make `core` private and remove the `ecs` root.** `cargo test -p ryo2d --doc`: both PASS.

- [ ] **Step 3: Settle everything the compiler now reports.** Before this task the engine builds without a warning. A first trial with `core` private, on main and in the native development build alone, reported 44; the tasks before this one have already answered some. The rule for each, with what the trial found:
  - **Something outside `src/` uses it:** it is exported already, and does not warn. From the trial: `AudioLogKind`, the UI builders and `ReleaseConfig` (Task 4); `edit_schedules`, `PaddedSize`, `padded_sizes` with `art_bytes`, `gpu_bytes` and `PaddedSize::name`, and `ScopeCategory`, `from_scope_name`, `strip_scope_prefix` (Task 5). If another such item warns, export it through `tooling` and say so in the report.
  - **Unit tests of other things use it:** it becomes `#[cfg(test)]`. From the trial: `WgpuRenderer::new_offscreen`, `new_offscreen_with_format` and `surface_format` (`graphics/renderer.rs:346,363,602`); `SceneManager::len`, `top` and `scene_names` (`scene/manager.rs:714,719,757`).
  - **Only one feature's build uses it:** it is conditioned on that feature, never deleted. From the trial: `DevWindowRenderer::draw_tooltip` (`windows/dev_window.rs:498`), which only the `profiler` feature's window calls, takes `#[cfg(feature = "profiler")]`; `CpuText::line_height` and its field (`text/cpu.rs:18,62`), which `draw_tooltip` and one test use, take `#[cfg(any(test, feature = "profiler"))]`.
  - **Nothing uses it, or only its own tests do:** delete it, with those tests, and name them in the report. From the trial:
    - `CursorHotspot`; `FULLSCREEN_QUAD`; `ShaderPipeline::apply_effects`, `texture_a_view` and `texture_b_view` (a doc link at `shaders/pipeline.rs:754` goes with the first); `pixel_buffer_mut` and `draw_text_shadowed`; `game_texture_view`; `get_sprite_effect`; `SceneManager::top_mut` and `debug_stack`; `time_block` (`diagnostics/timing.rs:209`); the overlay colour `ERROR` (`diagnostics/overlays.rs:156`); the field `FrameTimings::physics` (`timing.rs:19`), which `ryo-profiler:59` must stop listing.
    - `SceneManager::transition_progress`: its one caller is the last assertion of `a_fade_of_the_longest_duration_does_not_panic` (`scene/manager.rs:3228-3231`). Take that assertion out and keep the test, which checks more.
    - `SpriteGpuRenderer::clear_cache` (`graphics/sprite_gpu.rs:1105`), unreachable since Task 4.
    - The four functions of `network/debug.rs` (`warn_if_not_dirty`, `warn_default_input_field`, `warn_if_not_connected`, `debug_assert_role`), seen with the feature on: nothing calls them but their own eight tests. The functions, the tests and the then-empty module go.
  - **A re-export line nothing uses:** take the names out of the `pub use`. From the trial: `BusReport`; `MAX_IN_FLIGHT_BATCHES`, `PendingComponent`, `MAX_BATCH_BYTES`, `MAX_REFRESH_BYTES`, `AckMessage`; `MAX_TARGET_SIDE`; `EffectParams`, `GodRaysParams`; `MAX_IK_BONES`; `MAX_TRAIL_POINTS`; the UI's `Ease` and `Lerp`; `PathfindingState`; `CONFIG_FILENAME`; `config`'s `Resolution` and `parse_resolution` (the prelude takes them from `config::preferences`); `DEFAULT_CAPTURE_DIR`, `default_file_name`, `write_png`; the line at `windows/mod.rs:80`.

  Run each build and settle its warnings by the same rule. The trial was one build; the web build does not compile `testing` and the release build has no developer tools, so each will report items the trial did not, and how many is not known:

```bash
cargo check -p ryo2d --lib
cargo check -p ryo2d --lib --features network
cargo check -p ryo2d --lib --features profiler
cargo check -p ryo2d --lib --release
cargo check -p ryo2d --lib --target wasm32-unknown-unknown
cargo check -p ryo2d --release --test no_tools
cargo check --workspace --all-targets
```

  An item one of these builds uses and another does not is conditioned on what uses it. Expected at the end: no warning from any of the seven.

- [ ] **Step 4: Clear rustdoc.** `cargo doc -p ryo2d --no-deps --features network`. The trial reported 28 links from public documentation to private items; the 21 under `src/core/ui/` and the one in `error.rs` point at what Task 4 has since exported. Expected to remain: `MAX_BATCH_BYTES` and `MAX_REFRESH_BYTES` (`network/replication/manager.rs:337,443`), `MAX_TARGET_SIDE` (`graphics/render_targets.rs:38`), `MAX_IK_BONES` (`skeleton/constraint.rs:70`), `SceneManager` (`scene/mod.rs:245`), `config/project.rs:357`, and `tilemap/padded.rs:6,815`. Each link points at a public name, or becomes plain code text where the item is not public. Expected: no warning.

- [ ] **Step 5: Correct the notes and skills** under Files. `src/core/AGENTS.md` states the rules and names their tests: the roots a game uses; `tooling` holds what something outside `src/` names and nothing else; the two compile-fail examples; `nothing_outside_the_engine_names_an_engine_module_path`. Where a note or skill says the ECS is exposed from `ryo2d::ecs`, it says the prelude.

- [ ] **Step 6: Run the task's closing checks**, with `cargo test -p ryo2d --doc --features network` and `cargo test -p ryo2d --release --test no_tools`. Expected totals: Task 5's and 2 more (the doc examples), less the tests named as deleted (the eight of `network/debug.rs` are expected).

- [ ] **Step 7: Commit**

```bash
git commit -m "refactor: the engine's modules are private"
```

---

### Task 7: The prelude holds what a game uses

**Files:**
- Modify: `src/lib.rs` (the prelude's asset, tilemap, gameplay and networking lists; `tooling`)
- Modify: `src/core/ecs/mod.rs:9-14`
- Modify: the tests and benches that took a removed name from the prelude (the seven loaders tests use; the networking tests)
- Modify: `.claude/skills/ryo-api/SKILL.md`, `ryo-assets/SKILL.md`, `ryo-network/SKILL.md`, `ryo-engine-dev/SKILL.md:183`, and the notes that list the prelude's contents
- Test: `tests/integration/surface.rs`

**Interfaces:**
- Consumes: `prelude_exports()`; `tooling`.
- Produces: the prelude no longer exports
  - the loaders `AudioClipLoader`, `MixerLoader`, `MusicLoader`, `SoundLoader`, `BitmapFontLoader`, `FontLoader`, `ImageLoader`, `ParticleEffectLoader`, `ShaderLoader`, `SkeletonLoader`, `ThemeLoader`, `UiFileLoader`, `LdtkLoader`, `TileWorldLoader`, `TiledMapLoader`, `TiledTilesetLoader`;
  - `read_move_bindings`;
  - the modules `interpolate`, `kernel`, `pooling`, `propagate`, `transform`, `world_ext` (each becomes `pub(crate) mod` in `ecs/mod.rs`);
  - the networking names `ComponentBatchMessage`, `ComponentUpdateMessage`, `DespawnEntityMessage`, `FullStateSyncMessage`, `SpawnEntityMessage`, `ReplicationMessage`, `SerializedComponent`, `SerializedAction`, `ComponentRegistry`, `RpcRegistry`, `DirtyTracker`, `InputBuffer`, `InputProcessor`, `SequencedInput`, `apply_received_action`.
- Produces: `tooling` gains the loaders that a test or bench names, and a module `tooling::network` (with the feature) holding those of the 15 that a test names. A name nothing outside `src/` uses is not added.
- Kept on purpose (do not remove): `AssetLoader` and the other asset traits, the settings types (`ImageSettings`, `FontSettings`, `AudioClipSettings`), `AssetStats`, `TypeStats`, `PoolStats`, every bevy_ecs name in `kernel.rs`, `SerializedRpc`, and the other 44 networking names.

- [ ] **Step 1: Write the tests** in `tests/integration/surface.rs`:

```rust
#[test]
fn the_prelude_exports_none_of_the_engines_loaders() {
  let loaders: Vec<String> = prelude_exports()
    .into_iter()
    .map(|e| e.name)
    .filter(|n| n.ends_with("Loader") && n != "AssetLoader")
    .collect();
  assert!(loaders.is_empty(), "{loaders:?}");
}

/// Every function, module, macro and crate the prelude exports, by what it is.
/// One more is a line here, written on purpose.
const LOWER_CASE: &[(&str, &str)] = &[
  ("debug", "macro"), ("error", "macro"), ("info", "macro"), ("trace", "macro"),
  ("warn", "macro"), ("warn_once", "macro"),
  ("profile_function", "macro"), ("profile_scope", "macro"),
  ("bevy_ecs", "the crate the derives expand to"), ("rand", "crate"),
  ("steering", "module of steering functions"), ("pass_ids", "module of pass names"),
  ("widgets", "module of the UI's builder types"),
  ("downcast_return", "function"), ("falloff_gain_db", "function"), ("pan_for", "function"),
  ("volume_to_db", "function"), ("parse_resolution", "function"),
  ("execute_action", "function"), ("execute_action_broadcast", "function"),
  ("execute_action_server", "function"), ("try_execute_action", "function"),
];

#[test]
fn every_function_and_module_in_the_prelude_is_listed() {
  // Every export outside a module whose name starts with a lower-case letter is in
  // LOWER_CASE, and every LOWER_CASE name is exported.
}

#[test]
fn the_prelude_carries_no_networking_wire_or_dispatch_name() {
  // None of the 15 names in Interfaces is exported.
}
```

- [ ] **Step 2: Run them.** Expected: all three FAIL (16 loaders; `read_move_bindings` and six modules unlisted, `apply_received_action` unlisted; 15 names).

- [ ] **Step 3: Trim the prelude**, make the six modules crate-private, and give `tooling` what the tests and benches name. `cargo check --workspace --all-targets` must compile with no change to any file under `examples/` or to any skill's `rust` example: a bundled game, demo or skill example that used a removed name is a finding to report, not a file to edit.

- [ ] **Step 4: Run** `cargo test -p ryo2d --test integration -- surface`, `cargo check --workspace --all-targets`, `cargo test -p skill-examples`. Expected: PASS.

- [ ] **Step 5: Correct the skills and notes.** `ryo-api` no longer lists the removed names as the prelude's; `ryo-assets` says a game writes its own loader with `AssetLoader` and never names the engine's; `ryo-engine-dev:183` says what belongs in the prelude (what a game spawns, queries, implements, stores or must name in a signature) and that loaders, systems and wire types do not; `src/core/AGENTS.md` names the three tests.

- [ ] **Step 6: Run the task's closing checks.** Expected totals: Task 6's and 3 more.

- [ ] **Step 7: Commit**

```bash
git commit -m "refactor: the prelude holds what a game uses and nothing else"
```

---

### Task 8: Nothing unused on the surface

**Files:**
- Modify: `src/core/trail/trail.rs:711-815`, `src/core/input/devices.rs:367`, `src/core/console/mod.rs:194`
- Modify: `src/core/ui/types.rs:78-84`, `src/core/ui/immediate/mod.rs:22`
- Modify: `examples/demo-kit/src/lib.rs`; `examples/demos/{asset-loading/src/loading.rs,asset-loading/src/hot_reload.rs,saves/src/shared.rs,audio/src/shared.rs,tilemap/src/shared.rs,console/src/shared.rs,tile-grids/src/shared.rs}`; `tests/integration/ui_tween.rs`
- Modify: `.claude/skills/ryo-api/SKILL.md`, `.claude/skills/ryo-ui/SKILL.md` (where they name a removed colour)

**Interfaces:**
- Produces: `demo_kit::GOLD: Color = Color::rgb(255, 200, 50)`, exported by `demo_kit::prelude`, the value `Color::XP_GOLD` had.
- Removes: `Trail2D::set_lifetime`, `set_fade_distance`, `set_texture`, `set_texture_mode`, `set_tile_length`; `right_stick_x`; `_SCROLLBAR_THUMB_HOVER`; and `Color::HEALTH_RED`, `MANA_BLUE`, `STAMINA_GREEN`, `XP_GOLD`, `PANEL_BG`, `PANEL_BORDER`. These are methods and constants of exported types, which the compiler cannot report as Task 6's were.

- [ ] **Step 1: Confirm each item is unused before deleting it.** For each name: `grep -rnw <name> src examples tests benches crates .claude/skills --include='*.rs' --include='*.md'`. Expected: its definition only (for the colours, the files listed above). An item with another user stays, and the report says which.

- [ ] **Step 2: Delete the items.** The seven demo files take `GOLD` from the demo kit; `tests/integration/ui_tween.rs` writes the two colours it used as `Color::rgb(220, 50, 50)` and `Color::rgb(50, 180, 80)`; the doc example and the two skills use a colour that exists.

- [ ] **Step 3: List what stays for the backlog.** Write to the task's report the public functions that occur only at their definition across the `.rs` files of `src/`, `examples/`, `tests/`, `benches/` and `crates/` (every `pub fn <name>` in non-test code under `src/core` whose name is found once as a whole word), each with its file and whether a skill names it. These stay: a method a skill documents wants a test or a decision, which the backlog's triage takes.

- [ ] **Step 4: Run** `cargo check --workspace --all-targets`, `cargo test -p skill-examples`, `cargo test -p ryo2d --test integration -- ui_tween`. Expected: PASS. There is no new test: these are deletions, and the demo tour at the end shows the demos' frames unchanged.

- [ ] **Step 5: Run the task's closing checks.** Expected totals: Task 7's.

- [ ] **Step 6: Commit**

```bash
git commit -m "refactor: public items nothing uses and the game colours are gone"
```

---

### Task 9: The API skill and the notes state the surface as the code has it

**Files:**
- Modify: `.claude/skills/ryo-api/SKILL.md`
- Modify: `.claude/skills/ryo-engine-dev/SKILL.md`, `.claude/skills/ryo-game-dev/SKILL.md` and any other skill found stale by Step 3
- Modify: `src/core/AGENTS.md`, `docs/architecture/overview.md`
- Test: `tests/integration/surface.rs`

**Interfaces:**
- Consumes: `prelude_exports()`, `repo_file`.

- [ ] **Step 1: Write the test:**

```rust
/// The skill that documents the prelude names everything in it
#[test]
fn the_api_skill_names_every_prelude_export() {
  // Read `.claude/skills/ryo-api/SKILL.md`. Collect every identifier that appears inside
  // a backtick span or a fenced block. Every export (those inside `widgets` too) must be
  // among them, except the hidden `bevy_ecs`. Assert the missing list is empty.
}
```

- [ ] **Step 2: Run it.** Expected: FAIL or PASS by what the earlier tasks left; whatever it lists is documented in the skill, in the section its area has, with its signature or fields as the other entries of that section have them. Then PASS.

- [ ] **Step 3: Read the other direction.** List every capitalised identifier in the skill's backtick spans and fences that is not a prelude export, not an export of `ryo2d::testing` or `ryo2d::logging`, and not a standard or external type the skill names as such. For each: a variant, field or section word is fine; a type presented as the prelude's that is not is corrected (exported if a prelude signature names it, removed from the skill if no game can obtain it). Then read each `rust,ignore` signature list in a section this branch touched (ECS, time, input, audio, assets, UI, tile maps, skeletons, navigation, the console, project and saves, networking, testing) against the code. Put the list and what was done with each entry in the report.

- [ ] **Step 4: State the rules once.** `ryo-engine-dev`'s public API section and `src/core/AGENTS.md` say the same thing: the public roots; what belongs in the prelude; a public name is the type's own and shadows no common name; what a prelude signature names is exported; `tooling` is for the engine's own tools and tests; networking is a feature. Each rule names its test in `tests/integration/surface.rs` or the crate docs. `docs/architecture/overview.md` says in a few lines what a game can name and where tools reach in. No line of a note or skill describes the old surface (`ryo2d::core`, `ryo2d::ecs`, loaders in the prelude).

- [ ] **Step 5: Run** `cargo test -p ryo2d --test integration -- surface` and `cargo test -p skill-examples`, then the task's closing checks. Expected totals: Task 8's and 1 more.

- [ ] **Step 6: Commit**

```bash
git commit -m "docs: the API skill and the notes state the surface as the code has it"
```
