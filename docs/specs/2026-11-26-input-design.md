# Input for real games: players, axes and rebinding that reaches movement

The second of three sub-projects from the audit's remaining smaller items (the CLI, done; input; the engine's structure). The owner said "skip questions": the design follows what a professional engine's input system does (Unity's Input System, Godot's InputMap, Bevy's leafwing), and the calls below are mine.

A re-audit on 2026-11-18 found named actions, runtime rebinding, a rebind widget and saved bindings already in place, ahead of most engines. What a real game still cannot do:

- **Rebinding never reaches movement.** `MoveBindings` (`gameplay/intent.rs`) holds raw `KeyCode` lists and hard-wires the pad's South/West/D-pad/left stick, so a player's rebinds and saved bindings never move the platformer or top-down character. The bundled examples read raw keys 206 times against 5 action reads.
- **One gamepad.** `Input` tracks the first connected pad only, so local multiplayer is impossible.
- **No analogue actions.** A binding is digital; sticks and triggers are only raw reads, with no WASD-to-vector composite.
- **Fixed deadzones.** The stick deadzone is hard-coded at 0.15, with fixed 0.5/0.4 press thresholds; triggers have none; nothing is settable by the game or the player.
- **No rumble.** gilrs' force feedback is unused.
- **No buffering** beyond the next fixed step (the platformer has its own jump buffer).
- **Action names are unchecked strings:** a misspelt name silently has no bindings.
- **Only two groups** (`ui`, `game`) and no way to switch a set of actions off (driving against walking, a menu over play).
- `input/mod.rs` is 3,383 lines.

## Intent

A game made with Ryo2D can be played with whatever the player holds (keyboard, one pad, or four pads for four players on one screen), rebound in a settings menu, and the movement presets follow those bindings. Analogue sticks feel right (a radial deadzone the player can tune), and a pad can rumble. An agent writing a game reads actions, never raw keys, because the actions are as easy to read as the keys.

## Goals

1. **Every pad, each with its own state.** `Input` keeps every connected gamepad by a stable `PadId` (connection order, reused after a disconnect only when the same pad comes back). `Input::pads()` lists them. The existing `gamepad_*` reads keep working on the **primary pad** (the one last used, else the first connected), so single-player games and the UI are unchanged. `last_device()` names the pad.
2. **Players.** `PlayerId(u8)`, up to 4. Each player has its own action state over the devices assigned to it:
   - Player 0 owns the keyboard and mouse, and every pad not assigned to another player (so a one-player game needs no setup).
   - `Input::assign_pad(pad, player)` and `Input::unassign_pad(pad)`; `Input::join_on_press(players: u8)` turns on a lobby mode where the first press on an unassigned pad assigns it to the next free player and sends a `PlayerJoined { player, pad }` message.
   - A pad that disconnects sends `PlayerPadLost { player, pad }`; the same pad reconnecting goes back to its player.
   - Reads: `input.action_pressed("jump")` stays player 0's; `input.player(p).action_pressed("jump")`, `.action_held`, `.action_released`, `.axis`, `.vector`, and the same for the raw pad of that player.
   - One binding map for all players (the usual design: players differ by device, not by bindings). Per-player rebinding is a non-goal.
3. **Analogue actions.**
   - `Binding` gains `Axis(PadAxis)` (left/right stick x and y, left/right trigger) with a sign for half-axes, and the existing stick directions stay as digital bindings.
   - A 2D action is bound with `Actions::bind_vector(name, VectorBinding)`, where `VectorBinding` is a composite of four digital bindings (up, down, left, right: WASD, arrows, D-pad) and/or a stick. `input.action_vector(name) -> Vec2` returns the strongest source, clamped to length 1, digital diagonals normalised.
   - `input.action_value(name) -> f32` for a 1D action (a trigger, or two keys as −1/+1).
   - A digital read of an analogue action (`action_pressed("accelerate")` bound to a trigger) uses the press/release thresholds.
4. **Deadzones a game and a player can set.**
   - Sticks use a radial deadzone with rescaling (values inside the zone are 0; outside, rescaled so the edge of the zone is 0 and full tilt is 1), default 0.15; triggers a linear deadzone, default 0.05.
   - `Input::set_stick_deadzone`, `set_trigger_deadzone`; a per-action override in `VectorBinding` / the axis binding.
   - The player's own values live in the settings file (`system.json`, an `input` section beside the saved bindings), applied at start and saved like the other settings; the engine's defaults apply when unset.
   - The digital press/release thresholds (0.5/0.4) stay, measured after the deadzone.
5. **Movement follows the actions.** `MoveBindings` names actions instead of holding keys: default `move` (a vector action), `jump`, `dash`, with `MoveBindings::for_player(p)`. The engine binds these defaults in the game group (WASD and arrows, the D-pad and left stick for `move`; Space and the pad's South for `jump`; Shift and West for `dash`) unless the game has bound them, so a game's own bindings and the player's rebinds and saved overrides move the character. The raw-key builders (`with_left`, `keyboard_only`, …) are removed (breaking changes are fine); the presets' behaviour with the default bindings is unchanged (the existing platformer and top-down tests pass unmodified apart from construction).
6. **Groups that switch on and off.** Any action name's prefix before the first `.` is its group (`ui.confirm`, `driving.throttle`); unprefixed names are the `game` group. `Actions::set_group_enabled(group, bool)`: a disabled group's actions read as not pressed, zero and released-once on disable (no stuck held). Rebind collisions are checked inside a group, as today. The `ui` group keeps its rules.
7. **Buffering.** `input.action_pressed_within(name, seconds) -> bool` (a press in the last `seconds`, by the game's virtual clock, not yet consumed) and `input.consume_action(name)`. The platformer's jump buffer moves onto it with its tuned window.
8. **Rumble.** `input.rumble(pad, Rumble { strong, weak, seconds })` and `input.player(p).rumble(..)`; `Input::stop_rumble(pad)`. It goes through gilrs force feedback where the platform has it (Windows, Linux). On macOS (gilrs has none) and the web it does nothing; `Input::can_rumble(pad)` says which. Headless and scripted runs record rumble requests so tests can check them. Rumble stops when the game pauses or loses focus, and on exit.
9. **A misspelt action warns.** Reading an action that was never bound warns once per name (the engine's `warn_once!`), naming the closest bound action.
10. **Scripted and headless input knows pads and axes.** `RYO_INPUT` and `HeadlessEngine` address pads by number (`pad1:South`), set axes and triggers, and connect up to four virtual pads.
11. **Saved bindings cover the new bindings.** Axis and vector bindings round-trip through `system.json`; files written before this change still load.
12. **`input/mod.rs` is split** by concern (devices and pads, keyboard and mouse, one-shot rules, players, rumble), with no behaviour change beyond the goals.
13. **The examples read actions.** The bundled games and demos that read movement or confirm keys raw move to actions where it is the game's controls (not a debug key or a page key, which stay raw). The controller demo gains pages for players joining with pads, a vector action and its deadzone (with a live readout), and rumble.

## Non-goals

- Per-player binding maps, and split-screen UI focus per player (the UI follows player 0 and every device, as today).
- Touch, motion sensors, pressure-sensitive keys, steering wheels and other devices beyond gilrs gamepads, keyboard and mouse.
- Keyboard-layout-aware prompt labels (an AZERTY player sees the physical key's QWERTY name): recorded for later.
- Input recording and replay beyond the existing scripted input.
- Networked input changes (the networking rethink owns `NetworkInput`).

## Anti-goals

- Breaking a single-player game's input when a second pad is plugged in.
- A held action stuck on after its group is disabled, its pad is unplugged, the window loses focus or a rebind happens mid-press.
- An allocation per frame per pad or per action read.
- Rumble left running after a pause, focus loss, scene change or exit.

## Constraints

- No new dependency; gilrs 0.11 already provides force feedback.
- The one-shot rule (presses read in the frame view outside fixed steps, the first fixed step's view inside them) holds for every new read, per player.
- The UI's capture rules (`ui_binding_capture`, `binding_down_raw`) keep working with players: a binding the UI used is hidden from every player until released.
- No `unwrap` in library code; British spelling; module notes name each rule's test; skills (`ryo-controller`, `ryo-character`, `ryo-api`, `ryo-game-dev`, any that read input) get one minor bump each for the branch, with compiling examples.
- Breaking changes are fine (the engine is an experiment); bundled demos and games are updated with the engine.

## Left to the builder

- The internal layout of per-pad state and how `PadId`s are stored.
- The exact names of the new types beyond those above, keeping to the existing style.
- How `join_on_press` reports a full lobby (a message, a warning, or nothing).
