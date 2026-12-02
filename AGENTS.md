# AGENTS.md - Ryo2D Game Engine

## Project Vision

**Ryo2D** is an **agent-enabled 2D game development platform** built in Rust. The primary goal is to make professional game development accessible through AI agents while maintaining a clean, well-documented codebase that works equally well for traditional developers.

### Core Principles

1. **Agent-First Design** - Clean APIs, clear documentation, and predictable patterns that AI agents can work with effectively
2. **No Coding Required** - Games can be built entirely through agentic mode (Claude, Copilot, etc.)
3. **Traditional Dev Friendly** - The codebase remains clean Rust that developers can read, modify, and extend without agents
4. **Production Quality** - Real games with real performance, not a toy engine
5. **Agent Skills** - Should always be included to improve efficiency and pattern repetition for game development (and engine development if applicable)

The `ryo-api` skill is the canonical reference - other skills reference it for complete signatures.

---

## External Asset Resources

Suggested sources for game assets:

| Type | Resource | URL |
|------|----------|-----|
| Sound Effects | Sonniss | https://sonniss.com/category/sound-libraries/ |
| Background Music | Pixabay | https://pixabay.com/music/search/videogame/ |
| Pixel Art | Itch.io | https://itch.io/game-assets/free/tag-pixel-art |

---

## Workspace Layout

| Path | What |
|------|------|
| `src/` | The `ryo2d` crate: `src/core/` is the engine (private), `src/lib.rs` its roots, the public surface: `prelude`, `testing`, `logging`, the macros, and the hidden `tooling` for the CLI, tests and benches |
| `crates/ryo2d-cli` | The `ryo2d` command (package `ryo2d-cli`, binary `ryo2d`): depends on `ryo2d`, so games never compile it. Install with `./install.sh` or `./install.ps1` (which also install the engine source games point at), or `cargo install --path crates/ryo2d-cli` for the command alone; from a checkout `cargo run -p ryo2d-cli -- <command>` |
| `crates/ryo2d-derive` | The `#[derive(NetworkInput)]` macro, re-exported by `ryo2d` with the `network` feature |
| `crates/ryo2d-procgen` | Optional procedural generation; games add the crate and `use ryo2d_procgen::prelude::*` |
| `crates/ryo2d-inventory` | Optional items, inventories, equipment and loot; `use ryo2d_inventory::prelude::*` |
| `examples/demo-kit`, `examples/demos/*`, `examples/games/*` | The demo shell, feature demos and sample games (workspace members) |
| `tests/integration`, `tests/e2e` | Integration tests and headless GPU end-to-end tests; the other targets in `tests/` are each a binary of their own: the `*_alloc.rs` guards (a counting global allocator would slow any other test), `skeleton.rs` and `skeleton_reload.rs` (a headless engine with skeletons, and a saved skeleton file reloading), `no_tools.rs` (the build without tools: empty unless run with `--release`), `builder_log.rs` and `virtual_pad_warn.rs` (the log and `warn_once!` fire once per process, so nothing else may run first) |
| `tests/skill-examples` | Compiles every Rust example in the skills (a workspace member, so `cargo check` and `cargo test --workspace` build it) |
| `attic/` | Code parked outside the build (the raycaster and its demo); not compiled |
| `.claude/skills/` | Agent skills; the CLI embeds them straight from here (listed by `crates/ryo2d-cli/build.rs`) |

Dependencies point toward the core: the optional crates and the CLI depend on `ryo2d`, never the reverse (the core's only dependency in `crates/` is the `ryo2d-derive` proc macro), and the `ryo2d` prelude exports the core only.

---

## Engine Development

**For contributors working on the engine itself** (not game developers using it):

### Root Dev Scripts (`./dev.ps1` / `./dev.sh`)

**For Engine Development:** The root scripts are for working on the engine codebase itself:

```powershell
./dev              # Interactive example selection menu
./dev <example>    # Run specific example (e.g., ./dev breakout)
./dev check        # Compilation check (engine + all examples)
./dev lint         # Run clippy (engine + all examples)
./dev test         # Run every test in the workspace
./dev test:all     # Every test in the workspace, then the release build without tools (tests/no_tools.rs)
./dev coverage     # Generate code coverage report
./dev help         # Show available commands
```

The scripts are `./dev.sh` here and `./dev.ps1` on Windows. The ignored tests are hand-run timings and clipboard tests, and no `./dev` command runs them; run one by name: `cargo test -p ryo2d --lib --release -- --ignored <name>`.

**Example Workflow:**
1. When working on game projects → use `ryo2d build/run/dev` from the project directory
2. When working on the engine and validating with example projects → use `./dev <project>` scripts from the repository root (this will build and run the built game)
OR
2. Simply run `cargo <cmd>` at root of the project if checking the engine codebase without example projects

---

## Nested AGENTS.md Files

Subdirectories carry their own AGENTS.md with module-specific conventions and design decisions - read the nearest one when working in that area.

---

## Specs and Plans

Designs and implementation plans from the superpowers skills live here, not in the skills' default `docs/superpowers/`:

- **Specs** (`superpowers:brainstorming`): `docs/specs/YYYY-MM-DD-<topic>-design.md`. A spec records a design's decisions and why; nested AGENTS.md files may point to it. Keep specs after the work lands. When later work changes a decision, the code and AGENTS.md files are the current truth.
- **Plans** (`superpowers:writing-plans`): `docs/plans/YYYY-MM-DD-<topic>-plan.md`, with a `**Spec:**` line naming its spec. A plan is a task checklist: delete it once it has been executed and reviewed. The code and git history are its record.
- **Other docs:** `docs/architecture/` holds the engine overview (`overview.md`) and the network architecture (`network.md`), `docs/backlog/` ideas for later, `docs/research/` background notes.

---

## Development Philosophy

**Production-grade code with clear documentation.**

- **Code quality:** Idiomatic Rust, proper error handling, no unwrap in library code
- **Performance:** Cache-friendly data structures, minimize allocations in hot paths
- **API design:** Ergonomic, hard to misuse, well-documented
- **Testing:** Unit tests for core logic, integration tests for systems, e2e for complex-but-worth-know-shouldn't-break
- **Documentation:** Rustdoc for API; the skills (`.claude/skills/`, which the CLI embeds as they are) for using the engine, whose Rust examples must compile (`tests/skill-examples`: its notes give the `<!-- given: -->`, `<!-- self: -->` and `<!-- with: -->` comments for a fragment's inputs, and the `rust,ignore` fence for signature lists); nested AGENTS.md for module conventions and decisions; `docs/architecture/` for the big picture. There is no separate guide book

**Code comments should be normal/minimal** - explain intent and non-obvious logic. Complex algorithms get thorough documentation.

We progress systematically, validating each change with tests and benchmarks where appropriate.

Unless explicitly told so, always confirm committing and the commit message with me before advancing.

## Notes for AI Agents

- **Progress incrementally** - don't jump ahead in the task list
- **Before finishing** - run `cargo check`, `cargo clippy` and `./dev test` (every test in the workspace) and verify no regressions
- **Line endings** - LF everywhere on every platform, enforced by `.gitattributes`, `.editorconfig` and `rustfmt.toml`; edit files normally
- **No git worktrees** - work in this checkout, on a branch, unless the owner explicitly asks for a worktree. This holds even when a skill or workflow says to create one. Each worktree builds its own `target/`, which grows to hundreds of GB. If other work in progress in the checkout would conflict with yours, ask the owner before starting.

### Commit Message Guidelines

- **Be concise** - focus on what changed and why
- **No test/build status** - don't include "tests passing" or "docs build successfully"
- **No unnecessary details** - avoid implementation minutiae unless critical to understanding
- **No AGENTS.md references** - these files are for AI context only, don't mention them in commits
- **No co-author lines** - never add "Co-Authored-By" or similar attribution lines
- **Format:** `type: brief description` followed by bullet points if needed
  - Types: `feat`, `fix`, `refactor`, `docs`, `test`, `chore`
