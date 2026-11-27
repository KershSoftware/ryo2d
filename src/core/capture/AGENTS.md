# AGENTS.md - Frame Capture

Saves the final composed frame (scene + UI, before the bars) as a PNG at the render size: the pixel-art target, or the window's physical size. Spec: `docs/specs/2026-10-10-frame-capture-design.md`.

## Split

- `CaptureState` (engine) decides *when* and *where*: presented-frame counter, `RYO_CAPTURE_*` schedule, F12/console requests, background PNG writes, exit.
- `WgpuRenderer` only knows one pending path: `request_capture(path)` before a render call, `take_capture_result()` after. The `capture` pass reuses `Compositor::draw` with the identity uniform (no letterbox).
- Keep scheduling out of the renderer so a headless harness can drive the same API.

## Gotchas

- `CaptureError` (`capture/error.rs`) keeps its cause as its source and does not repeat it in its message; a failure is reported with `.report()`, which prints the cause once (`a_capture_error_prints_its_cause_once`). `Readback` holds wgpu's error, or a plain reason (`CaptureError::readback`).
- `read_texture_rgba` blocks (`Maintain::Wait`) and needs `COPY_SRC` plus an 8-bit RGBA/BGRA format; anything else is `CaptureError::UnsupportedFormat`.
- The capture texture uses the **surface** format (the final-composite pipelines target it), so readback must handle BGRA.
- "Frame N" counts presented frames only; a frame the surface skipped (timeout, occluded, outdated, lost) is retried with the same number.
- There is one present path, `Engine::present_frame` (`engine/extract.rs`), for window and headless runs: it calls `path_for_next_frame` before rendering and `on_frame_presented` only when the frame was presented. Keep it that way if you add another.
- In-flight writes are joined in `ApplicationHandler::exiting` (`engine/window.rs`; not after `run_app`: on macOS, Cmd+Q exits the process without returning). Scheduled frames never presented are reported as failures there; with `RYO_CAPTURE_EXIT=1` any scheduled failure exits with code 1.

## Scripted runs

- `RYO_INPUT` (`src/core/input_script.rs`) taps or holds keys and mouse buttons, and moves the mouse (game coordinates), at presented frames, counted by `CaptureState::presented_frames`. `Engine::frame` queues the frame's input (`before_frame`) before `First` publishes it, and releases a tap (`after_frame`) once a fixed update has seen its press.
- `RYO_HEADLESS` (`capture/config.rs`) makes `EngineBuilder::build` build like `HeadlessEngine` (sound on kira's silent mock backend; no gamepads, preferences, wall-clock overlays) but keep `RYO_CAPTURE_*` and `RYO_INPUT`; `Engine::run` then steps offscreen at the fixed timestep until the scene quits or `RYO_CAPTURE_EXIT` is met. Any invalid `RYO_*` value makes `run` exit with code 2 first: a scripted run with a typo would otherwise capture the wrong thing or never end.
- `RYO_HEADLESS_HZ` (`parse_headless_hz`, read by `build` for headless runs only) paces that loop: each step takes at least its share of a second of wall time, a step that finishes early sleeping out the rest (`Engine::offscreen_pace`, `run_offscreen_frames`). The game clock still advances by the fixed timestep each step (`frame(Some(dt))`, never the wall time), so pacing changes only how much work off the main thread (map landings, padded tilesets, `load`ed assets) is done by a given frame; a run that waits on nothing captures the same pixels, save what a page draws from wall-clock measurements. The demo tour paces at 60 so its frame 90 is a second and a half of wall time.
- They are read in dev builds only (`cfg!(debug_assertions)`); release builds warn and ignore them. `HeadlessEngine` tests ignore all of these and drive input with `tap_key`.
