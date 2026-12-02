# The Layers Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** The engine's modules are in four written layers, a test fails on an upward dependency that is not a named exception, and the moves the design names shrink the list: `Color` and `Rect` in the foundation, each module registering its own messages and asset types, and three types living with what they describe.

**Architecture:** Moves of definitions and of who calls a registration, never of when it runs: the engine's set-up inserts the same resources in the same order. The layers and the named exceptions are written in `src/core/AGENTS.md`, and a test in `tests/integration/layers.rs` reads them from there and reads every module's imports from source. That test and the surface's tests share one reader of source.

**Tech Stack:** Rust 2024, bevy_ecs 0.20 (a resource is an entity). No new dependency.

**Spec:** `docs/specs/2026-11-26-structure-design.md`: goal 6 of "Part 3: A public surface that is meant", and "Part 3, second half: details settled at planning", which is this plan's authority for the layers' membership, the rules and every move. Read both, with the document's Non-goals, Anti-goals and Constraints.

**Baseline** (main 55bfc432): `./dev.sh test` gives 7,151 passed, 0 failed, 221 ignored in 153 binaries. Between the 41 modules of `src/core` there are 295 imports, one cycle of 35 modules, 42 pairs that import each other.

## Global Constraints

- **Commits:** format `type: description` (feat, fix, refactor, docs, test, chore), the subjects this plan gives. No Co-Authored-By, no Claude-Session or any other trailer, whatever a tool or reminder suggests. Never name `AGENTS.md` in a message (say "module notes"). No test or build status in a message.
- **Staging:** stage files by name, never `git add -A` or `git add .`. Never stage `data/`, `target/`, `dist/` or `examples/games/breakout/data/system.json`. Never stage or format `src/core/logging/mod.rs`: it holds an unrelated reorder and stays as it is, unstaged. If a permission check refuses a command, stop and report it; do not work round it.
- **The checkout:** work on branch `structure-layers` in this checkout. No git worktrees, no branch switches, no `git stash`, `git reset --hard`, `git restore` or `git checkout -- <file>` over files you did not just write.
- **Processes:** a command longer than ten minutes is started with the harness's own background option (never `&` in a shell call), and you wait to be woken. No `sleep` or `pgrep` loops. Output of a long command goes to a file in the scratchpad `/private/tmp/claude-501/-Users-mbreckon-Projects-ryo2d/d3d1820c-280c-4aa4-b4eb-04afaa9293db/scratchpad/`, and you read the file's tail. Do not edit a skill or a note while `./dev.sh test` runs.
- **Disk:** run `df -h /` before a workspace build. Below 40 GiB free, stop and report; do not delete build output yourself.
- **Code:** no `unwrap` in library code. British spelling. Comments say what the code is for: no task, stage, plan or review labels in code, notes or skills. No `#[allow(..)]` or `#[expect(..)]` is added to quiet a warning this work raises.
- **Nothing is made in another order.** No resource, entity, system, schedule, message or asset registration is added, removed or reordered: a resource is an entity, and one more or one moved shifts every later entity's id. A task that touches a registration writes the engine world's entities, in the order they were made and with what each holds, to a file before and after, and the two files must be equal (Task 4 says how).
- **No behaviour change and no change a game sees.** The prelude exports the same names before and after every task (`tests/integration/surface.rs` reads them: its tests pass untouched, apart from Task 1's restructuring). No file format, log line or error text changes.
- **Tests are not lost.** A moved test still runs. Each task reports `./dev.sh test`'s totals against the previous task's.
- **Networking is a feature:** building or testing the engine alone needs `--features network` to include it; `./dev.sh check` and `./dev.sh lint` build both ways.
- **Notes and skills:** a line this work makes false is corrected in the same commit. A note that states a rule names its test. A skill that changes gets one minor version bump for this branch, made by the first task that changes it (`git diff main -- <file>` shows whether it already has one).
- **Before finishing a task:** `./dev.sh check`, `./dev.sh lint` (no warning) and `./dev.sh test`, each to a log in the scratchpad, with the totals in the report.

## Review Focus

1. **The order the engine's world is made in.** Each of Tasks 4, 5 and 6 changes who calls a registration or where a resource's type lives; none may change the order. The before-and-after lists are the evidence, and the demo tour at the end.
2. **A world that is not the engine's.** `ryo2d::testing`'s `asset_world`, `audio_world` and `UiHarness`, the test helper `init_world_resources_for_tests`, and the unit-test helpers of five modules each register messages or asset types in their own order. They must register exactly what they did, in the order they did.
3. **`ryo2d check-ui`**, which registers two asset types on its own (`src/core/ui/file/check.rs`), and a game's own types (`EngineBuilder::add_message`, `AssetsView::add`): untouched, and still working.
4. **The web build and the build without networking:** a module's new registration function is compiled under the same conditions as the types it registers (`network` registers nothing with the engine; `testing` is native only).
5. **A new upward import after this plan** fails the layering test with a message that names the file, the line, the two modules and their layers, and says what to do (move the item, or add an exception with its reason).

---

### Task 1: One reader of source for the tests

**Files:**
- Create: `tests/integration/source.rs`; Modify: `tests/integration.rs` (declare it as the others are)
- Modify: `tests/integration/surface.rs`

**Interfaces:**
- Produces, in `tests/integration/source.rs`, for `surface.rs` and for Task 2:

```rust
/// One token of Rust source, with the line it starts on
pub struct Token { pub text: String, pub line: usize }

/// The tokens of `source`: identifiers, `::` and single punctuation, with
/// comments, string, byte-string, raw-string and character literals left out
pub fn tokens(source: &str) -> Vec<Token>;

/// `source` with the contents of its string and character literals blanked,
/// comments and line breaks kept, so a line number means what it did
pub fn without_literals(source: &str) -> String;

/// A file of the repository, by its path from the root
pub fn repo_file(path: &str) -> String;

/// Every file under `folder` (from the root) whose name ends in one of `endings`,
/// as paths from the root with `/` on every platform; folders called `target`,
/// `dist` or `data` are not entered
pub fn files_under(folder: &str, endings: &[&str]) -> Vec<String>;
```

- `tokens` and `without_literals` are built on one scanner of comments (line, nested block), strings (`"..."` with escapes, `b"..."`, `r"..."`, `r#"..."#`, `br"..."`), character literals (`'a'`, `'\''`, `'\\'`, `b'a'`) and lifetimes (`'a`): one set of rules, used by both.
- `surface.rs` keeps every test it has, with the same names, and takes these from `source.rs` in place of its own `tokenize`, `blank_string_literals`, `repo_file` and file walker. Its `Reader` reads `Token`s, and its messages say `file:line` (so the line is used, and a failure can be found).

- [ ] **Step 1: Write the scanner's tests first**, in `source.rs`: one test for each kind of literal and comment above, each asserting both functions end the literal where Rust does (the code after it survives in `without_literals`, and its tokens follow in `tokens`); the cases `surface.rs`'s test `the_scanners_end_byte_strings_and_escaped_quotes_where_rust_does` has, moved here; and three the old lexers got wrong or did not cover: `br"a\"` is a raw string that ends at the first quote; a lifetime `'a` followed later by a character literal on the same line; a nested block comment holding a quote; a raw identifier (`r#type` is one identifier, not the start of a raw string). And one for the surface's reader: an item defined in a followed file behind `unsafe`, `async`, `extern "C"` or `static mut` is read under its own name.

- [ ] **Step 2: Run them.** `cargo test -p ryo2d --test integration -- source`. Expected: FAIL (the functions do not exist).

- [ ] **Step 3: Write the scanner and the two functions; move `repo_file` and the file walker.** Then make `surface.rs` use them and delete its two lexers. In the surface's reader, an item defined in a followed file is recognised behind `unsafe`, `async`, `extern "C"` and `static mut` too (it reads `pub static mut X` as `mut` today).

- [ ] **Step 4: Run** `cargo test -p ryo2d --test integration --features network -- source surface`. Expected: PASS, every surface test under its old name. Show two of the surface's guards still bite, by a temporary edit taken out again: an alias added to the prelude fails `the_prelude_exports_every_name_under_its_own_name`; a `use ryo2d::core::x;` added to a file under `tests/` fails `nothing_outside_the_engine_names_an_engine_module_path`; a `pub use x as y;` added to a file of `src/core` fails `no_module_of_the_engine_re_exports_a_name_publicly_under_another` (it has no other check that its reading still sees a `pub use`).

- [ ] **Step 5: Run the task's closing checks.** Report the totals: the baseline, plus the scanner's new tests, less `the_scanners_end_byte_strings_and_escaped_quotes_where_rust_does` if its cases all moved (name every test added or removed).

- [ ] **Step 6: Commit**

```bash
git commit -m "test: the tests that read source share one reader"
```

---

### Task 2: The layers are written down and held by a test

**Files:**
- Create: `tests/integration/layers.rs`; Modify: `tests/integration.rs`
- Modify: `src/core/AGENTS.md` (two new sections: "Layers" and "Upward dependencies")

**Interfaces:**
- Consumes: `tokens`, `repo_file`, `files_under` (Task 1).
- Produces, in `src/core/AGENTS.md`, in a form the test reads and a person can too:

```markdown
## Layers

- **foundation**: `hash`, `logging`, `profiler`, `error`, `time`, `schedule`, `state_machine`, `ecs`, `messages`
- **platform**: `clipboard`, `config`, `window`, `windows`, `cursor`, `input`, `input_script`, `asset`, `audio`, `graphics`, `render`, `shaders`, `capture`
- **features**: `text`, `ui`, `trail`, `lighting`, `particles`, `skeleton`, `tilemap`, `physics`, `navigation`, `gameplay`, `systems`, `saves`, `settings`, `diagnostics`, `network`
- **scene and engine**: `scene`, `console`, `engine`, `testing`

## Upward dependencies

- `render` -> `ui`: the renderer draws the UI's commands. Stays: a renderer names what it draws.
```

  with the rules of the design's "The layers" above the first list, and one line for every upward dependency that exists when this task is done. (`types` and `scene_scope` join the foundation in Tasks 3 and 6, which create them.)
- Produces, in `tests/integration/layers.rs`:

```rust
/// A module of `src/core` naming another, in code that ships
struct Import { from: String, to: String, file: String, line: usize }

/// Every such naming in `source`, the text of the file at `path` under `src/core`
fn imports_of(path: &str, source: &str) -> Vec<Import>;

/// `imports_of` over every file of `src/core` that is not test-only
fn engine_imports() -> Vec<Import>;

/// (layer, its modules), lowest layer first, read from the notes
fn layers() -> Vec<(String, Vec<String>)>;

/// (from, to, reason) read from the notes
fn exceptions() -> Vec<(String, String, String)>;
```

- What `imports_of` sees: `use crate::core::a::..;` with nested groups over several lines; `crate::core::a::Name` and `$crate::core::a::Name` in an expression, a type or a macro body; `super::` and `self::` paths, resolved from the file's own module path, where they reach another module of `src/core`; `pub use` and `pub(crate) use` the same as `use`. Also read: a path inside an attribute (`#[derive(crate::core::ecs::Resource)]`); `crate::prelude::X` and `crate::testing::X` (resolve the first through the prelude's source to its module, or fail on one met in code that ships: today all are in tests); `crate::logging` and the root's log and profiler macros (`crate::warn!`, `crate::profile_scope!`: `logging` and `profiler`). What it leaves out: a file declared by a `mod` that carries `#[cfg(test)]` or `#[cfg(all(.., test, ..))]`; any item, field of a struct, field of a struct expression, statement, `if` or macro call that carries one (a field ends at its comma or at the closing bracket); comments and literals. `#[cfg(any(test, ..))]` and `#[cfg(not(test))]` ship and are read. `super::` inside an inline `mod x { .. }` is resolved from that module. `src/core/mod.rs` belongs to no module and is not read for imports. The module a file belongs to is the first path segment under `src/core/` (`src/core/time.rs` is `time`; `src/core/ui/widgets/button.rs` is `ui`). A module naming itself is not an import.

- [ ] **Step 1: Write the reader's tests first**, on source given as text in the test: a `use` over three lines with a nested group names each module once per line it is on; `super::super::ui::Color` from `text/layout.rs`-like path resolves to `ui`; `$crate::core::asset::Handle` inside a `macro_rules!` body is seen; a `#[cfg(test)] mod tests { use crate::core::engine::Engine; }` is not; a `#[cfg(test)]` on a single `use` or `fn` is not; a name inside a string or a comment is not; `crate::core::ui` named from a file of `ui` is not an import; a struct field and a field of a struct expression under `#[cfg(test)]` are left out without losing the fields after them; a `use` under `#[cfg(any(test, feature = "x"))]` is read and one under `#[cfg(all(test, feature = "x"))]` is not; `super::x` inside an inline `mod inner { .. }` resolves from `inner`.

- [ ] **Step 2: Run them.** Expected: FAIL (no `imports_of`).

- [ ] **Step 3: Write `imports_of` and `engine_imports`.** `engine_imports` finds test-only files by reading each `mod` declaration's attributes, starting from `src/core/mod.rs`.

- [ ] **Step 4: Check the reader against a count made another way.** A mapping of main 55bfc432 made with a separate script found 295 distinct (from, to) pairs in code that ships (it read paths inside attributes too). Print the reader's pairs once; the report gives its count and explains any pair it has that is not in the scratchpad's `s3b/edges.md`, or lacks.

- [ ] **Step 5: Write the four tests**, each with a message a person can act on:

```rust
#[test]
fn every_module_of_the_engine_is_in_one_layer() {
  // The modules found under src/core (a folder with mod.rs, or a file) and the
  // modules the notes list are the same set, and none is listed twice.
}

#[test]
fn no_module_names_a_higher_layer_without_a_named_exception() {
  // For each import whose `to` is in a higher layer than its `from`: the pair is in
  // exceptions(). On failure print file:line, the two modules and their layers, and:
  // "move the item down, or add a line under Upward dependencies in
  // src/core/AGENTS.md saying why it stands and what would remove it".
}

#[test]
fn every_named_exception_is_still_needed() {
  // Each (from, to) in exceptions() has at least one import; a line nothing needs
  // any more is taken out. Each has a reason of at least a few words.
}

#[test]
fn the_notes_layers_and_exceptions_read_as_written() {
  // layers() gives four layers in order with the names in the notes; a malformed
  // line under either heading panics naming it.
}
```

- [ ] **Step 6: Write the notes.** Run the second test with an empty list to get every upward dependency (a check of this plan found 43, over 132 lines), and write a line for each under "Upward dependencies", grouped as the design groups them. Reasons by kind:
  - `messages` naming ten modules: "the engine's messages are registered in one list here" (Task 4 removes them);
  - `asset` naming the owners of asset types: "the asset types are registered in one list here" for `tilemap` (Task 5 removes it), and "the loader of this type lives in `asset/loaders/`" for `skeleton`, `ui`, `particles`, `text` (they stay: part 4 moves a loader beside its type; `asset` to `ui` has a second reason until Task 3: the particle loader takes the colour parser `parse_hex` from `ui/file/build.rs`);
  - an edge that carries only `Color`, `Rect` or `Anchor` (`ecs`, `graphics`, `shaders` to `ui`): Task 3 removes them;
  - `error` naming `graphics` and `config`, `physics`, `audio`, `particles` and `skeleton` naming `scene`: Task 6 removes them;
  - `render` naming `ui`, `text`, `tilemap`, `trail`, `skeleton`, `lighting`: "the renderer draws this feature"; they stay;
  - `ecs` naming `asset`, `graphics`, `render`, `shaders`, `particles`, `skeleton`: "the drawable components live in `ecs`"; they stay until part 4;
  - `config` naming `diagnostics`, `lighting`, `particles`, `ui`; `graphics` naming `text` and `physics`; `windows` naming `text`: say for each what item crosses (read it from the import) and why.

  A line whose task removes it says so in its reason ("until each module registers its own messages").

- [ ] **Step 7: Run** `cargo test -p ryo2d --test integration -- layers`. Expected: PASS. Show each of the first three tests fails when it should, by a temporary edit taken out again: a module removed from its layer's line; `use crate::core::engine::Engine;` added to a non-test line of `src/core/time.rs`; an exception line added for a pair with no import.

- [ ] **Step 8: Run the task's closing checks.** Report the totals and the list of upward dependencies with their line counts.

- [ ] **Step 9: Commit**

```bash
git commit -m "test: the engine's layers are written down and a test holds them"
```

---

### Task 3: `Color` and `Rect` are in the foundation

**Files:**
- Create: `src/core/types.rs`; Modify: `src/core/mod.rs`
- Modify: `src/core/ui/types.rs`, `src/core/ui/mod.rs:78`, `src/core/ecs/lerp.rs`, and every file outside `ui` that takes `Color`, `Rect` or `Anchor` from it (about 100, test files included)
- Modify: `src/lib.rs` (the prelude's line near 340: `Color` and `Rect` come from `types`, and `Anchor` leaves the line, since the `ecs` glob already exports it), `src/core/AGENTS.md` (the layers, the exceptions), and a row for `types.rs` in the module tables of `.claude/skills/ryo-engine-dev/SKILL.md` (near 143-166) and `docs/architecture/overview.md` (near 497-527)

**Interfaces:**
- Produces: `crate::core::types::{Color, Rect}`, the two types exactly as they are, with their `impl`s and their unit tests. `types` is a foundation module and imports nothing of the engine.
- `Anchor` is `ecs`'s (`src/core/ecs/transform.rs`); the files that took it through `ui` take it from `ecs`. `src/core/ui/types.rs` goes if nothing is left in it; `ui` does not re-export the three for other modules to take. Inside `ui`, a private `use crate::core::types::{Color, Rect};` in `ui/mod.rs` keeps its children's `super::Color` working (`ui/immediate/context.rs` and `ui/memory.rs` name the file that goes and change). The colour parser `parse_hex` (`ui/file/build.rs`, near 677) moves beside `Color` if it needs nothing of `ui`; if it does, it stays and `asset` to `ui` keeps it as a reason.

- [ ] **Step 1: See the test fail for the right reason.** Add `types` to the foundation's line in the notes; `every_module_of_the_engine_is_in_one_layer` FAILS (no such module).

- [ ] **Step 2: Move the two types** with their tests, and follow the compiler (`cargo check -p ryo2d --all-targets --features network`). The build includes test code, which names these types through `ui` in many files.

- [ ] **Step 3: Take out the exceptions the move removes.** `every_named_exception_is_still_needed` names them: the edges into `ui` that carried only these types (`ecs`, `graphics`, `shaders`). Check the same-layer edges into `ui` that the mapping listed as carrying only these (`lighting`, `particles`, `physics`, `skeleton`, `systems`, `text`, `trail`) are gone or smaller, and give the before and after counts in the report.

- [ ] **Step 4: Run** `cargo test -p ryo2d --test integration --features network -- layers surface` and `cargo test -p ryo2d --lib --features network -- core::types core::ui`. Expected: PASS; the prelude's exports are unchanged (the surface tests pass untouched); `cargo doc -p ryo2d --no-deps --features network` has no warning.

- [ ] **Step 5: Run the task's closing checks.** Totals: Task 2's.

- [ ] **Step 6: Commit**

```bash
git commit -m "refactor: Color and Rect are foundation types, not the UI's"
```

---

### Task 4: Each module registers its own messages

**Files:**
- Modify: `src/core/messages/mod.rs` (lines 19 and 100-132), `src/core/engine/mod.rs` (line 436 and a new home for the list), `src/core/scene/mod.rs` (the test helper, near 582), `src/lib.rs` (`tooling`)
- Modify: `src/core/physics/mod.rs`, `particles/mod.rs`, `skeleton/mod.rs`, `gameplay/mod.rs`, `text/mod.rs`, `ui/mod.rs`, `tilemap/mod.rs`, `saves/mod.rs`, `settings/mod.rs`, `input/mod.rs` (one function each)
- Modify: the unit-test helpers that call the list (`particles/testing.rs`, `physics/test_util.rs`, `systems/mod.rs`, `input/players.rs`, `ui/nodes/events.rs`); the test `engine_messages_register` (`messages/mod.rs` near 191) moves beside the engine's set-up tests with the list it tests
- Modify: `src/core/AGENTS.md`, `src/core/messages/AGENTS.md` if there is one, `.claude/skills/ryo-ecs-internals/SKILL.md` (near 46 and 171, where it says where the engine's message types are)

**Interfaces:**
- Produces, in each of the ten owners: `pub(crate) fn register_messages(world: &mut World)`, registering that module's types in the order the list has them today. In `messages`: `pub(crate) fn register_juice_messages(world: &mut World)` for the six of the tween, knockback and squash components (`messages/builtin.rs`).
- Produces: `pub fn register_engine_messages(world: &mut World)` in `src/core/engine/` (re-exported by `tooling` from there), which calls, in this order and no other: `physics`, `messages::register_juice_messages`, `particles`, `skeleton`, `gameplay`, `text`, `ui`, `tilemap`, `saves`, `settings`, `input`.
- The 31 types in today's order, which the new list must reproduce: `CollisionStarted`, `CollisionStopped`, `TriggerEntered`, `TriggerExited`, `ContactForce`, `JointBroken`; `TweenStarted`, `TweenCompleted`, `KnockbackStarted`, `KnockbackFinished`, `SquashStretchStarted`, `SquashStretchFinished`; `ParticleCollision`, `EmitterFinished`; `SkeletonEvent`, `SkeletonTrackEvent`; `MovementEvent`, `PickedUp`, `Killed`, `CheckpointReached`; `TextRevealed`; `UiEvent`, `UiReloaded`, `UiListBind`; `MapEvent`, `FloorChanged`, `ChunkEvent`; `SaveFinished`; `SettingsSaveFailed`; `PlayerJoined`, `PlayerPadLost`.

- [ ] **Step 1: Write the order down before changing anything.** bevy_ecs is built here without its `debug` feature, so it cannot name a component's type (every name reads as a placeholder), and turning the feature on would change `Cargo.lock`. So the test names types itself. Add a test beside the engine's set-up tests, `the_engines_world_lists_what_it_holds_in_the_order_it_was_made`, kept in the tree:
  - It builds a windowless engine as the engine's tests do (`Engine::new(EngineBuilder::new().start_scene(EmptyScene).resolve_in(None, true), true)`, `engine/tests.rs` near 367-381).
  - It lists every entity of the world in order of its index, and for each the names of its components, from a table the test builds: one `(TypeId::of::<T>(), type_name::<T>())` for each type the set-up inserts (the resources of `init_world_resources` and of `Engine::new`, a `Messages<T>` for each of the 31 messages, an `Assets<T>` and a `Messages<AssetEvent<T>>` for each of the 16 asset types, `MessageUpdaters`, `SceneScopes`, the camera's components). A macro over the type list keeps the table short.
  - A name is written without its module path (`Messages<AssetEvent<Image>>`, `PhysicsPaused`), so a type that moves between modules reads the same.
  - It asserts the list is not empty and that no component is missing from the table (so a resource added later must be given a line), and writes the list to the path in the environment variable `RYO_WORLD_ORDER` when that is set.

  Run it with the variable pointing at `order-before.txt` in the scratchpad.

- [ ] **Step 2: Give each owner its function and move the list** to the engine's set-up. The modules' own late registrations (`ui/nodes/events.rs`, `tilemap/spawn.rs` and the rest, which register a type as they first write it in a world that lacks it) stay as they are.

- [ ] **Step 3: Compare.** Run the test again to `order-after.txt`; `diff order-before.txt order-after.txt` prints nothing. Do the same for two worlds that are not the engine's, with the same listing function in a scratch test you do not commit: `init_world_resources_for_tests` (`scene/mod.rs`) and `ryo2d::testing::audio_world()`, each before and after.

- [ ] **Step 4: Take out the exceptions.** `every_named_exception_is_still_needed` names the ten `messages` lines. `messages` now names only `ecs`.

- [ ] **Step 5: Run** `cargo test -p ryo2d --lib --features network -- core::messages core::engine` and `cargo test -p ryo2d --test integration --features network`. Expected: PASS.

- [ ] **Step 6: Correct the notes and skills**: an engine message is registered by its module's `register_messages`, which the engine's set-up calls from one list in a fixed order; a new one is added to its module's function, and a new owner to the end of the list.

- [ ] **Step 7: Run the task's closing checks.** Totals: Task 3's and 1 more.

- [ ] **Step 8: Commit**

```bash
git commit -m "refactor: each module registers its own messages"
```

---

### Task 5: Each module registers its own asset types

**Files:**
- Modify: `src/core/asset/mod.rs` (lines 60-109), `src/core/engine/mod.rs` (line 397 and the list's new home), `src/core/testing/mod.rs` (near 258 and 312), `src/core/testing/ui.rs` (near 152, 212, 1090)
- Modify (test code only, 30 call sites in 26 files, each import changes): `asset/loaders/{image,shader,font,bitmap_font,ui_file,theme,audio_clip,sound,music,mixer,particles,skeleton}.rs`, `asset/watch.rs`, `ui/file/{build,document}.rs`, `ui/nodes/oracle_tests.rs`, `ui/theme/mod.rs`, `text/engine.rs`, `render/passes/tonemap.rs`, `particles/tests/reload.rs`, `scene/{mod,manager}.rs`, `tilemap/{test_util,tiled/mod,tiled/xml,ldtk/mod}.rs` (a module's tests naming `engine` is allowed: test code may reach anywhere)
- Modify: `src/core/graphics/mod.rs`, `ecs/mod.rs`, `text/mod.rs`, `ui/mod.rs`, `audio/mod.rs`, `tilemap/mod.rs`, `particles/mod.rs`, `skeleton/mod.rs` (one function each)
- Modify: `src/core/AGENTS.md`, `src/core/asset/AGENTS.md` (near 23, the list of types, and near 90, how to add one), `.claude/skills/ryo-engine-dev/SKILL.md` (near 195)

**Interfaces:**
- Consumes: the order test of Task 4.
- Produces, in each of the eight owners: `pub(crate) fn register_assets(world: &mut World, server: &AssetServer)`, making the calls `insert_registry` makes for that owner today, in the same order (a type, then its loader, as today; tile maps: `TileMap`, `Tileset`, the two Tiled loaders, `TileWorld` and its loader, `LdtkProject` and its loader).
- Produces: `pub(crate) fn insert_registry(world: &mut World, server: AssetServer)` in `src/core/engine/`, which calls, in this order and no other, `graphics`, `ecs`, `text`, `ui`, `audio`, `tilemap`, `particles`, `skeleton`, and then inserts the server. Its doc comment keeps what the old one said (what is registered, and that a game's loaders come after).
- The loaders stay in `src/core/asset/loaders/` and in `tilemap/`; an owner's function names its loader there.

- [ ] **Step 1: Write the order down**: Task 4's test to `order-before.txt` again (a fresh file), and the same lists for `asset_world()`, `audio_world()` and a `UiHarness` world.

- [ ] **Step 2: Give each owner its function and move the list.** `src/core/ui/file/check.rs`, which registers two types for `ryo2d check-ui`, is untouched.

- [ ] **Step 3: Compare** each list with its "before": no difference.

- [ ] **Step 4: Take out the exception** the move removes (`asset` to `tilemap`), and check `asset`'s lines to `skeleton`, `ui`, `particles` and `text` now stand for the loaders alone. `ecs` to `asset` gains two names (`AssetServer` and the shader's loader, in `ecs::register_assets`): its reason says so ("the drawable components live in `ecs`, which registers `Shader`").

- [ ] **Step 5: Run** `cargo test -p ryo2d --lib --features network -- core::asset core::testing core::engine`, `cargo test -p ryo2d --test integration --features network`, `cargo test -p ryo2d --test e2e --features network -- asset` and `cargo test -p ryo2d-cli` (`check-ui`). Expected: PASS.

- [ ] **Step 6: Correct the notes and skills**: an engine asset type is registered with its loader by its module's `register_assets`, which the engine's set-up calls from one list in a fixed order.

- [ ] **Step 7: Run the task's closing checks.** Totals: Task 4's.

- [ ] **Step 8: Commit**

```bash
git commit -m "refactor: each module registers its own asset types"
```

---

### Task 6: Three things live with what they describe

**Files:**
- Modify: `src/core/scene/mod.rs` (lines 443-448 and 460-528), `src/core/physics/` (a home for `PhysicsPaused`, beside `sync.rs`'s run condition), and the users of each: `scene/manager.rs`, `engine/mod.rs`, `engine/frame.rs`, `physics/sync.rs`, the tests
- Create: `src/core/scene_scope.rs`; Modify: `src/core/mod.rs`, `src/core/scene/manager.rs` (near 18-19 and 749), and the four that register a scope (`audio/engine.rs` near 5701, `particles/scope.rs`, `skeleton/scope.rs`, `console/registry.rs`)
- Create: `src/core/engine/error.rs`; Modify: `src/core/error.rs`, `src/core/engine/mod.rs`, `src/core/testing/` (its three uses), `src/lib.rs` (the prelude's `EngineError`, `EngineResult`, `PhysicsPaused` entries)
- Modify: `src/core/AGENTS.md` (the layers, the exceptions, and near 54 and 102, where it says where scene scopes and `EngineError` live), the module doc of `src/core/error.rs`, rows for `scene_scope.rs` and `error.rs` in the module tables of `.claude/skills/ryo-engine-dev/SKILL.md` (near 143-166) and `docs/architecture/overview.md` (near 497-527); the test users of `PhysicsPaused` (`gameplay/mod.rs`, `gameplay/zones.rs`, `physics/test_util.rs`, `physics/sync.rs`)

**Interfaces:**
- Produces: `crate::core::physics::PhysicsPaused` (the same type, the same derives). The engine's set-up inserts it on the same line as today.
- Produces: `crate::core::scene_scope::{SceneScope, SceneScopes, SceneHolds, register_scene_scope}` and the constant that bounds them (`MAX_SCENE_SCOPES`), as they are; `scene_scope` is a foundation module that names only `ecs`. `scene` uses them from there. (`SceneHolds` is the type of the `hold` field's argument, so it comes too; its doc line that links `Scene::holds_audio_below` gives the full path.)
- Produces: `crate::core::engine::{EngineError, EngineResult}` in `src/core/engine/error.rs`, as they are; `src/core/error.rs` keeps `ErrorReport` and its blanket `impl`, and names no other module of the engine. `GpuError` is not moved: it already lives with the GPU (`graphics/gpu_error.rs`), and what the design wanted gone is `error` naming `graphics`, which this does.
- The prelude exports the same names.

- [ ] **Step 1: Write the order down** (Task 4's test, to a fresh `order-before.txt`).

- [ ] **Step 2: See the layering test ask for the module.** Add `scene_scope` to the foundation's line: `every_module_of_the_engine_is_in_one_layer` FAILS.

- [ ] **Step 3: Make the three moves**, each followed by `cargo check -p ryo2d --all-targets --features network`.

- [ ] **Step 4: Compare** the order with "before": no difference.

- [ ] **Step 5: Take out the exceptions** the moves remove: `physics`, `audio`, `particles` and `skeleton` to `scene`; `error` to `graphics` and to `config`.

- [ ] **Step 6: Run** `cargo test -p ryo2d --lib --features network -- core::scene core::physics core::engine`, the integration tests, and `cargo doc -p ryo2d --no-deps --features network` (no warning: links that named the old homes point at the new ones). Expected: PASS; the surface tests untouched.

- [ ] **Step 7: Run the task's closing checks.** Totals: Task 5's.

- [ ] **Step 8: Commit**

```bash
git commit -m "refactor: the physics pause, the scene scopes and the engine's error live with what they describe"
```

---

### Task 7: The notes say what the layers are and what is left

**Files:**
- Modify: `src/core/AGENTS.md`, `docs/architecture/overview.md`, `.claude/skills/ryo-engine-dev/SKILL.md`
- Modify: `tests/integration/layers.rs`

**Interfaces:**
- Consumes: `engine_imports`, `layers`, `exceptions`.

- [ ] **Step 1: Pin the count.** Add `the_engine_has_no_more_upward_dependencies_than_it_is_known_to`: the number of lines under "Upward dependencies" is at most the number left now (write the number in the test), so adding one is a second deliberate edit. Run it: PASS; raise the list by a temporary line and see it FAIL.

- [ ] **Step 2: Read the list that is left** (about two dozen lines) against the imports each stands for (`engine_imports` filtered to the pair): each reason names what crosses and why, and says what would remove it or that it stays. Correct any that Tasks 3 to 6 made imprecise.

- [ ] **Step 3: State the layers where an engine developer reads.** `src/core/AGENTS.md` has the layers, the rules and the list, and names the five tests. `ryo-engine-dev` says, in a few lines of its own and pointing at the notes for the lists: the four layers and what each is for, that a module names its own layer or a lower one, where a new module goes, and what to do when the layering test fails. `docs/architecture/overview.md` gets the same in a short section, with the number of imports between modules and of upward dependencies as the reader gives them now, replacing whatever it says of the modules' dependencies today.

- [ ] **Step 4: Run** `cargo test -p ryo2d --test integration --features network -- layers surface` and `cargo test -p skill-examples`, then the task's closing checks. Totals: Task 6's and 1 more.

- [ ] **Step 5: Commit**

```bash
git commit -m "docs: the notes and the engine skill state the layers and what still crosses them"
```
