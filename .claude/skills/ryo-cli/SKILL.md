---
name: ryo-cli
description: Using the ryo2d CLI for building, running and developing games - init, dev (and -p for the profiler), build (a release without developer tools; --dev-tools keeps them), run, export, check-ui, sheet (a skeleton's animations as a contact sheet PNG), netplay, the release bundle, RYO_LOG, frame capture and scripted headless runs (RYO_CAPTURE_*, RYO_INPUT, RYO_HEADLESS).
metadata:
  version: 1.9.0
---

# Ryo2D CLI Specialist

You help users use the `ryo2d` CLI for managing game projects.

## Installing

`./install.sh` (macOS, Linux) or `./install.ps1` (Windows), run from the engine's repository, install the `ryo2d` command and the engine source that games point at. `cargo install --path crates/ryo2d-cli` installs the command alone. The command is its own crate, `ryo2d-cli`, on top of the engine, so a game never compiles it. From a checkout, `cargo run -p ryo2d-cli -- <command>` runs it.

## Commands

Run from a game project directory (containing `Ryo.toml`):

```bash
ryo2d init <name>      # Create new project (--skills claude|copilot|both|none installs the skills)
ryo2d build            # Production build (cargo build --release), without developer tools
ryo2d build --dev-tools  # The same, keeping the developer tools (for testing, not for players)
ryo2d run              # Run production build
ryo2d dev              # Development mode (debug build, asset hot reload)
ryo2d export           # Package release into distributable zip
ryo2d install-skills   # Add Agent Skills to existing project (--skills claude|copilot|both|none)
ryo2d check-ui [files] # Check UI files (*.ui.ron) without running the game
ryo2d sheet <file>     # Draw a skeleton's animations as a contact sheet PNG
ryo2d netplay          # Tools for testing multiplayer with friends
```

## Prompts

`ryo2d` changes or installs nothing without a person saying yes. With no terminal on stdin (a pipe, CI, an agent's shell) it asks nothing, answers "no" and says which flag would do it; end of input is "no" too. So `ryo2d init my-game --skills claude` installs the skills with no questions, `ryo2d init my-game` with no terminal installs none, and `ryo2d init` with no name and no terminal fails asking for one. `install-skills` installs for Claude Code (`.claude/skills/`), Copilot (`.github/skills/`) or both, all skills each time, and with no terminal needs `--skills`.

## Checking UI files

```bash
ryo2d check-ui                          # every *.ui.ron under the project's assets directory
ryo2d check-ui assets/ui/menu.ui.ron    # just these files
```

It loads each file through the asset registry, as the game does: syntax, node kinds and options, templates, imports and sibling keys, plus whether the images the file names load. Each problem prints as `path:line:column: message` (paths relative to the assets directory, with a suggestion for a misspelt name), a file's images after its other problems, and the command exits non-zero when any file has one. Paths inside UI files are asset paths too: `ui/common.ui.ron` is `assets/ui/common.ui.ron`. The files given must be under the assets directory. Run it before `ryo2d dev` or in CI; see `ryo-ui` section 15, Files.

## Contact sheets of skeletons

```bash
ryo2d sheet assets/rigs/hero.skeleton.ron                        # every animation, 8 moments each
ryo2d sheet assets/rigs/hero.skeleton.ron --animations walk,run --moments 6 --bones
ryo2d sheet assets/rigs/hero.skeleton.ron --animations jump --once jump --skins ranger
```

It draws a skeleton's animations headlessly as a grid and writes a PNG: one row an animation, one column a moment, each cell labelled with the animation's name and the time. The moments are `k × length / N` for `k` from 0, so a loop does not repeat its first frame. Each moment is reached by stepping the animation from its start at the engine's default 60 steps a second unless `--hz`, after one loop round, so springs and constraints show as they would in play. Every cell has one scale and the skeleton's origin at one place, on a faint ground line, so root motion reads. A skeleton with no animations shows its setup pose. Run it after writing or changing an animation, and look at the image (`ryo-skeleton`, Authoring).

| Option | What |
|--------|------|
| `--animations a,b` | The animations, a row each, in that order (default: every one, in the file's order) |
| `--moments N` | The moments of each, a column each (default: 8) |
| `--skins x,y` | The skins to put on, in order, over the default |
| `--once a,b` | Animations played once, not looped: no loop round first, and one more cell at their length, so a landing or a recovery shows. Give every one-shot (a jump, an attack) here |
| `--bones` | Draws the bones overlay over the art, as `debug:skeletons` draws it (bones, joints, outlines, the constraints' marks); it works in a build without the developer tools |
| `--cell WxH` | Each cell's size in pixels, its label strip included (default: sized to fit the poses of the whole sheet) |
| `--hz N` | The fixed rate to step at, 1 to 1000 steps a second: give a game's own fixed rate (its `[system] fixed_hz` or `EngineBuilder::fixed_hz`; the sheet takes no settings from the project) so its springs show as in that game (default: 60) |
| `--out PATH` | Where to write the PNG, its folder made if missing (default: `NAME.sheet.png` in the current folder, not beside the file, so nothing generated lands in the assets a release ships; a path inside the assets folder is written with a warning) |

- **The file must be in a project's assets folder**: its images are asset paths from there. A file outside it is refused with a message, before anything is drawn.
- It draws with the GPU: a machine with none gets a message, not a crash.
- An unknown animation or skin is an error that lists the ones the skeleton has; an unknown option, a `--moments` or `--hz` that is not a whole number and a `--cell` not written `WxH` are errors naming the trouble. A sheet past 256 megapixels is refused before anything is drawn.
- An IK target a game moves stays at its setup place: the sheet has no game to move it.
- The same sheet is a library function for a skeleton built in code, `ryo2d::testing::skeleton_sheet` (`ryo-api`, Testing).

## Project Structure

```
my_game/
├── Ryo.toml           # Project configuration
├── Cargo.toml         # Rust dependencies
├── main.rs            # Game entry point
├── build.rs           # Build script (Windows icon embedding)
├── src/               # Additional modules (optional)
├── data/              # Saves and system.json in dev builds (written at runtime; don't commit)
└── assets/            # Game assets (sprites, sounds, music, ...)
```

## Ryo.toml

```toml
[project]
name = "my_game"
title = "My Game"
version = "0.1.0"

[system]
resolution = "1280x720"   # the game's canvas, scaled to fit the window (with pixel_art, the target)
# pixel_art = true         # render into the resolution, scaled by a whole number with bars

[debug]
show_colliders = false

[release]
# logo = "assets/icon.png"
# portable = false
# save_folder = "MyStudio/MyGame"
```

## Release bundle

`ryo2d build` writes `release/` with the game binary, `assets/`, `levels/`, `icon.png` and `licenses/` (plus `data/` when `[release] portable = true`; a rebuild replaces everything in `release/`, but keeps `data/` for a portable game, so its saves survive; a game that is not portable has `data/` removed. `ryo2d export` never zips `release/data/`: a portable game's zip gets an empty `data/`, any other none). The game runs from that folder wherever it's launched from, and saves to the OS user data folder unless portable - see the `ryo-config-save` skill.

- **`licenses/` holds the licences of the fonts the engine builds into every game** (feature `default-fonts`): Inter and JetBrains Mono (SIL Open Font License 1.1, which asks that every copy of the fonts carries its notice and licence) and m5x7 (CC0), with a README naming them. Ship the folder with the game; `ryo2d export` always puts it in the zip. The zip is named `NAME-vVERSION-YYYYMMDD.zip` with today's UTC date, and keeps the game executable's run permission (0o755) for Mac and Linux. Add your own fonts' and assets' licences beside it.
- **A release has no developer tools**: no console, no logger or profiler window, no debug keys (F1-F4, F9, F10, F12 and the backquote key reach the game; F5's borderless toggle stays) and no debug overlays, whatever Ryo.toml's `[debug]` section says; a plain build ignores those settings without a word. The FPS counter stays, as the player's setting. `ryo2d::DEV_TOOLS` is `false` in it.
- **`ryo2d build --dev-tools`** keeps the tools (it builds with `--features ryo2d/dev-tools`), to test a release build with the console and the dev windows. It prints `this build includes developer tools: do not ship it`.
- `ryo2d build` takes no other argument: an unknown one (a misspelt `--dev-tool`) is an error naming it (and a close match, if there is one), and nothing is built.
- Every command reads its arguments the same way: an unknown flag or command is one error line naming it, with exit code 2, and `ryo2d <command> --help` lists a command's flags. Exit codes: 0 success, 1 the command failed, 2 arguments it could not read; `ryo2d run` and `ryo2d dev` exit with the game's own code when it is not 0 (and say `the game exited with code N`; a Unix signal is 128 plus its number). `dev` builds with cargo (a debug build, `--features ryo2d/profiler` for `-p`) and then runs the executable cargo reports from the project folder; the target folder is wherever cargo says (`CARGO_TARGET_DIR`, `.cargo/config.toml`, a workspace), which the command never sets. A bare `ryo2d` prints the help and exits 2; `ryo2d --version` shows the version (there is no `version` word).
- The `ryo2d` command has no web build: a game you build for the web yourself must ship the same licence files (copy `release/licenses/` from a `ryo2d build`), and hands the engine its Ryo.toml with `EngineBuilder::project(ryo2d::project!())`, since the browser has none to read (`ryo-config-save`).

## Development Workflow

```bash
cd my_game
ryo2d dev          # Fast iteration (debug build, asset hot reload)

# With profiler window for performance analysis
ryo2d dev --profiler
# or shorthand:
ryo2d dev -p

# When ready for release testing
ryo2d build
ryo2d run
```

## Profiler Flag

`ryo2d dev --profiler` (or `-p`) enables the built-in profiler:

1. Compiles with the engine's profiler feature (`--features ryo2d/profiler`), so the game needs no feature of its own
2. Sets `RYO_PROFILER_AUTO_OPEN=1` so the profiler window opens at startup
3. Shows a second window with real-time flamegraphs

It names the engine's package, `ryo2d`: a game that renames its `ryo2d` dependency in `Cargo.toml` cannot use `-p` (run `cargo run --features <its name>/profiler` instead). `[debug] enable_profiler = true` makes plain `ryo2d dev` build with the feature too, with the window closed until F10. See `ryo-profiler`.

Add `profile_function!()` to your update/render to see data:

```rust
fn update(&mut self, ctx: &mut SceneContext, dt: f32) -> SceneAction {
    profile_function!();
    // ... your code
    SceneAction::Continue
}
```

The profiler window shows:
- FPS and frame work time
- Color-coded scope bars (hover for details)
- Setup hints if no scopes detected

## Engine Development

When working ON the engine (not a game), use root scripts:

```powershell
# Windows (from repo root)
./dev              # Interactive example selection
./dev breakout     # Run specific example
./dev check        # Fast cargo check
./dev lint         # Clippy
./dev test         # Run tests
```

```bash
# Unix/macOS
./dev.sh breakout
./dev.sh test
./dev.sh web lighting   # serve a demo in the browser (WebGPU) with trunk
```

`./dev web <demo>` builds the demo for `wasm32-unknown-unknown` and serves it with trunk (`cargo install trunk --locked`), opening the browser; trunk rebuilds on engine and demo edits. Only demos with an `index.html` and `Trunk.toml` run on the web (`audio`, `character`, `lighting`, `look`, `physics`, `saves`, `text`, `tilemap`); each compiles its Ryo.toml in with `ryo2d::project!()`. `check` and `lint` also build the engine for wasm32. The `ryo2d` command has no web build yet.

| Context | Tool |
|---------|------|
| Making a game | `ryo2d build/run/dev` |
| Working on engine | `./dev` scripts or `cargo` |
| Testing with examples | `./dev <example>` |

## Configuration Priority

Startup settings resolve in one order, each layer overriding only what it sets: engine defaults -> `Ryo.toml` (dev), the values `ryo2d build` embedded from it (release) or the Ryo.toml compiled in with `ryo2d::project!()` (the web) -> `EngineBuilder` calls -> the player's settings in `system.json` (only those `with_user_preferences` keeps). The file holds only what the player changed, so a later change to `Ryo.toml` or the builder reaches every setting the player never touched; `ryo2d dev` and `cargo run` keep it in `data/`.

## Dev Build Performance

For playable performance in dev builds, ensure `Cargo.toml` includes:

```toml
# Optimize dependencies in dev builds for playable performance
[profile.dev.package."*"]
opt-level = 2
```

This optimizes **dependencies** (physics, rendering) while keeping game code unoptimized for fast compilation. Without it, dev builds run extremely slowly.

- New projects (`ryo2d init`) include this automatically
- `ryo2d dev` warns and asks before adding it if missing; with no terminal it only says what to add
- First build after adding is slower (recompiling deps), then fast

## The Log: `RYO_LOG`

`RYO_LOG` sets the log's levels for a run, in every build (`ryo2d dev`, `ryo2d run`, `cargo run`: the game inherits the environment):

```bash
RYO_LOG=debug ryo2d dev                        # everything at debug
RYO_LOG=game=debug ryo2d dev                   # the game's debug! lines too
RYO_LOG=warn,game::my_game::ai=trace ryo2d dev # warnings only, but every line of the game's ai module
```

- Comma-separated entries, each a level (`off`, `error`, `warn`, `info`, `debug`, `trace`, in any case), which sets all three defaults, or `target=level`. `game`, `engine` and `library` name the defaults: the game's lines (logged with the prelude's `info!` and the rest, under `game::` and the module path), the engine's, and every other crate's. Any other target covers the targets under it (`game::my_game::ai` covers `game::my_game::ai::path`), and the nearest one set wins. The order of the entries does not matter: a bare level applies first.
- Unset, the game and the engine log at `info` and other crates at `warn`.
- A bad entry is reported once on stderr (`ryo2d: RYO_LOG: ...`) and skipped; the rest applies.
- Where the lines go: the terminal in a development build (and in every headless run), and the log file, `logs/latest.log` in the save folder (`data/logs/` during development; the last run's is `previous.log`), for every windowed run, shipped games included. A shipped game writes nothing to the terminal, unless it has no log file (no save folder, or one that cannot be written: then its log goes to the terminal, what it logged before first) or was started with a scripting variable (`RYO_CAPTURE_*`, `RYO_INPUT`, `RYO_HEADLESS`), so `ryo2d run` with `RYO_CAPTURE_FRAMES` says what it wrote. The `ryo2d` command itself shows the engine's warnings (Ryo.toml's) on the terminal. A second copy of a game started while the first runs leaves `latest.log` alone and writes `logs/latest-<pid>.log`.
- The console's `log:level` changes the levels while the game runs (`ryo-console`). Logging from game code is in `ryo-game-dev`.

## Netplay Testing

Test multiplayer with friends over the internet without manual server setup:

```bash
ryo2d netplay start             # Start temp signaling server
ryo2d netplay ip                # Show your LAN and WAN IPs
```

`netplay start` does the following:
1. Installs `matchbox_server` (if needed, asks first)
2. Installs `cloudflared` (if needed, asks first)
3. Starts local matchbox signaling server
4. Creates Cloudflare Tunnel for internet access
5. Displays connection info and code snippet

The tunnel URL is **temporary** - it changes each run and stops when you Ctrl+C.

For production games, deploy your own signaling server (see `docs/architecture/matchbox-server.md` in the engine repo).

## Tips

- Run CLI from project root (where `Ryo.toml` is)
- Use `ryo2d dev` for fast iteration
- Asset hot reload works in dev mode (no recompile needed)
- For engine dev, use `./dev` scripts from repo root
- Use `ryo2d netplay` for quick multiplayer testing

## Frame Capture

Save frames as PNGs to check rendering without watching the window. Works with `ryo2d dev`, `ryo2d run`, `./dev` and `cargo run` (the game inherits the environment):

| Variable | Meaning |
|----------|---------|
| `RYO_CAPTURE_FRAMES=60,120` | Presented-frame numbers to capture |
| `RYO_CAPTURE_DIR=captures` | Output directory (default `captures/`) |
| `RYO_CAPTURE_EXIT=1` | Quit after the last capture; exit code 1 if one failed |
| `RYO_INPUT="60:Digit2 200-260:ArrowUp 300:Click@320x180"` | Dev builds: tap a key on a frame (`N:Key`), hold it from frame A until just before B (`A-B:Key`), move or click the mouse, turn the wheel, press pad buttons and hold sticks |
| `RYO_HEADLESS=1` | Dev builds: no window; render offscreen one fixed timestep per frame, as fast as possible rather than paced to the clock, with sound played silently on kira's mock backend (picks seeded, so runs repeat), and no real gamepads (`RYO_INPUT`'s pad entries drive virtual ones), saved preferences, debug keys (F1, F9, F10, F12) or timing overlays |
| `RYO_HEADLESS_HZ=60` | With `RYO_HEADLESS`: each step takes at least its share of a second of wall time (a step that finishes early sleeps out the rest), so work off the main thread (a big map's landing, an asset loaded with `load`) gets the wall time a window would give it by the same frame. The game still advances one fixed timestep a step, so a run that waits on nothing captures the same frames; unset, empty or `0` runs as fast as it can. Any number from 1 to 10000 (`59.94` too); a smaller one is refused. The demo tour runs at 60 |

Files are named `frame-000060.png` at game resolution (no letterboxing). In dev builds, F12 or the console command `debug:capture [path]` saves the next frame.

`RYO_INPUT` keys use winit `KeyCode` names in any case (`KeyA`, `Digit1`, `ArrowLeft`, `Space`, `Enter`, `Escape`, `Tab`, `F1`), separated by spaces or commas. A tap stays down until a game update has seen it; pressing a key the script still holds waits until it is up, without delaying other entries. Scripted keys send no typed text, so they cannot type into UI text fields. `N:Mouse@XxY` moves the mouse to game coordinates; `Click` and `RightClick` work like keys, optionally at `@XxY`, and a range (`A-B:Click@XxY`) holds the button so `Mouse` entries inside it drag. An invalid entry disables the whole script with one warning.

| Entry | Does |
|-------|------|
| `N:Wheel@DXxDY` | turns the mouse wheel by `DX`, `DY` lines on frame `N` (+y up: `Wheel@0x-3` scrolls down) |
| `N:PadSouth`, `A-B:PadDPadDown` | taps or holds a gamepad button: `Pad` followed by a `GamepadButton` name (`PadSouth`, `PadEast`, `PadStart`, `PadLeftBumper`, `PadDPadUp`, ...) |
| `A-B:LeftStick@XxY`, `A-B:RightStick@XxY` | holds a stick at `X`, `Y` (-1..1, +y up) from frame `A`, centred again before frame `B` |
| `A-B:LeftTrigger@V`, `A-B:RightTrigger@V` | holds a trigger pulled to `V` (0 to 1) from frame `A`, let go before frame `B`; `N:` pulls it until an update has run |
| `N:pad1:South`, `A-B:pad2:LeftStick@1x0`, `A-B:pad1:RightTrigger@1` | `padN:` (N 0 to 3) in front of a pad button, a stick or a trigger addresses virtual pad `N`; without it, pad 0 |

Pad entries drive virtual pads ("Virtual pad", "Virtual pad 1", ...), each connected on first use beside any real pad, so a menu can be played and captured with the D-pad and A alone:

```bash
# Down twice through a pad menu, open the third item, hold the left stick down, turn the wheel
RYO_HEADLESS=1 RYO_INPUT="60:PadDPadDown 80:PadDPadDown 100:PadSouth 140-200:LeftStick@0x-1 220:Wheel@0x-2" \
  RYO_CAPTURE_FRAMES=90,130,230 RYO_CAPTURE_EXIT=1 ryo2d dev
```

```bash
RYO_CAPTURE_FRAMES=120 RYO_CAPTURE_EXIT=1 ryo2d dev

# Open a demo's second and third pages and capture them, without a window
RYO_HEADLESS=1 RYO_INPUT="60:BracketRight 120:BracketRight" \
  RYO_CAPTURE_FRAMES=90,150 RYO_CAPTURE_EXIT=1 ryo2d dev
```

Without `RYO_CAPTURE_EXIT`, a headless run lasts until the scene quits. An invalid `RYO_CAPTURE_*`, `RYO_INPUT` or `RYO_HEADLESS_HZ` value (or `RYO_CAPTURE_EXIT=1` with no frames) stops a headless run before it starts, with exit code 2.

A headless run steps far faster than a window: frame 90 can come in 30 ms of wall time, before a map whose tilesets are still being padded off the main thread has landed. Capture such a page with `RYO_HEADLESS_HZ=60`, or at a later frame.

In a window, `RYO_INPUT` only advances while the window has focus; prefer `RYO_HEADLESS=1` for scripted runs.
