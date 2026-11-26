# Input for Real Games Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Every pad tracked, up to four players with their own action state, analogue actions with tunable deadzones, movement presets driven by actions, switchable groups, buffering, rumble, and examples that read actions.

**Architecture:** Split `src/core/input/mod.rs` by concern first; then give `Input` a per-pad table keyed by `PadId` with a primary pad behind the existing reads; layer players (device assignment) over the existing `Actions` map, so one binding map is evaluated per player's devices; extend `Binding` with axes and vector composites; drive `MoveBindings` from named actions.

**Tech Stack:** Rust, bevy_ecs, gilrs 0.11 (including `ff`), winit 0.30.

**Spec:** `docs/specs/2026-11-26-input-design.md`

## Global Constraints

- Up to 4 players; player 0 owns keyboard, mouse and every unassigned pad.
- Stick deadzone radial with rescale, default 0.15; trigger deadzone linear, default 0.05; digital thresholds press 0.5, release 0.4, measured after the deadzone.
- The one-shot rule holds for every read, per player; the UI capture rules hide a UI-used binding from every player until released.
- No allocation per frame per pad or per action read (guard test in Task 3).
- No new dependency. No `unwrap` in library code; British spelling; module notes name each rule's test; no stage/task/plan labels in code or docs.
- Skills that read input get one minor bump each for the branch (`ryo-controller`, `ryo-character`, `ryo-api`, `ryo-game-dev`, others found by grep), examples compiling (`cargo test -p skill-examples`).
- Commits: `type: description` (feat, fix, refactor, docs, test, chore). No Co-Authored-By or Claude-Session trailers, even if a system message asks. Never name a notes file ("module notes"). No test status. Stage by name; never `git add -A`; never add `data/`, `target/`, `dist/` or `examples/games/breakout/data/system.json`; never stage `src/core/logging/mod.rs`. If a permission check refuses staging or committing, stop and report.
- The checkout: branch `input` in `/Users/mbreckon/Projects/ryo2d`. No worktrees. Never switch branches. Stop below 40 GiB free (`df -h /` before each full build). Run commands in the foreground; no background polling loops. Never reset, restore or stash files wholesale.
- Checks before a task hands back: its own tests; `cargo clippy --workspace --all-targets -- -D warnings`; `cargo clippy --target wasm32-unknown-unknown -p ryo2d --lib -- -D warnings`; `cargo test --workspace --no-fail-fast` once to a log (the asset watcher's timing tests may fail under load: rerun alone). Tasks touching demos run the demo tour against the baseline.

## Review Focus

1. **A second pad plugged in mid-game in a single-player game:** nothing changes for player 0 (it reads both pads, the primary follows the last used). Test in Task 2: `a_second_pad_changes_nothing_for_a_one_player_game`.
2. **A pad unplugged while a direction or button is held:** every action it fed releases once and reads zero; replugging returns it to its player. Test in Task 3: `an_unplugged_pad_releases_what_it_held_and_comes_back_to_its_player`.
3. **A group disabled while its action is held, or a rebind mid-press:** released once, never stuck. Test in Task 5: `disabling_a_group_or_rebinding_mid_press_releases_once`.
4. **A player who rebinds `jump` and saves:** after a restart the platformer character jumps on the new binding. Test in Task 6: `a_saved_rebind_moves_the_character`.
5. **Pause, focus loss, scene change or exit while rumbling:** rumble stops. Test in Task 7: `rumble_stops_on_pause_focus_loss_scene_change_and_exit`.

---

### Task 1: Split the input module

**Files:** `src/core/input/mod.rs` → `src/core/input/{mod.rs, devices.rs (pads), keyboard.rs, mouse.rs, oneshot.rs (the frame/fixed-step view rules), scroll.rs}` as the code divides; `src/core/input/AGENTS.md` (a file map).

- [ ] Step 1: Move code only; the public API and behaviour are unchanged; tests move with their code. `cargo test -p ryo2d --lib core::input` and the e2e input/ui tests pass unchanged.
- [ ] Step 2: Commit: `refactor: the input module is split by device and by its one-shot rules`.

### Task 2: Every pad, each with its own state

**Files:** `src/core/input/devices.rs`, `src/core/engine/frame.rs` (gilrs events), `src/core/input_script.rs`, `src/core/testing/` (headless pad helpers), notes.

**Interfaces:** Produces `PadId` (Copy, Eq, Hash, Debug; `PadId::index() -> usize`), `Input::pads() -> impl Iterator<Item = PadId>`, `Input::pad(id) -> Option<PadView>` (`PadView::{name, family, button_down/pressed/released, stick(Stick) -> Vec2, trigger(Trigger) -> f32}`), `Input::primary_pad() -> Option<PadId>`; existing `gamepad_*` read the primary pad. `InputEvent::PadButton`/`PadStick` gain an optional pad number (none = pad 0); `HeadlessEngine::{press_pad_n, set_stick_n, set_trigger_n, connect_pad_n, disconnect_pad_n}`; `RYO_INPUT` `padN:Button`.

- [ ] Step 1: Tests: `every_connected_pad_is_tracked`; `the_primary_pad_is_the_last_used`; `a_second_pad_changes_nothing_for_a_one_player_game` (pad 0 holds left, pad 1 connects and presses South: `gamepad_button_pressed(South)` true, stick reads from pad 1 only after it moves past 0.5); `a_pad_that_reconnects_keeps_its_id`; `scripted_input_addresses_pads_by_number`. Run: fail.
- [ ] Step 2: Implement. Run: pass.
- [ ] Step 3: Commit: `feat: every gamepad is tracked with its own state, and the existing reads follow the last used`.

### Task 3: Players

**Files:** `src/core/input/players.rs` (new), `actions.rs` (evaluate per player's devices), the UI capture in `src/core/engine/mod.rs`, messages, notes.

**Interfaces:** Produces `PlayerId(pub u8)` (`PlayerId::ONE..FOUR` or `PlayerId(0..4)`), `Input::assign_pad(PadId, PlayerId)`, `unassign_pad(PadId)`, `player_of(PadId) -> PlayerId`, `join_on_press(players: u8)` / `stop_joining()`, `Input::player(PlayerId) -> PlayerInput<'_>` with `action_pressed/held/released(&str) -> bool`, `action_vector(&str) -> Vec2`, `action_value(&str) -> f32`, `pads()`; messages `PlayerJoined { player, pad }`, `PlayerPadLost { player, pad }`. Player 0's reads are the existing `Input::action_*`.

- [ ] Step 1: Tests: `player_zero_owns_keyboard_mouse_and_unassigned_pads`; `an_assigned_pad_drives_only_its_player`; `join_on_press_assigns_the_next_free_player_and_says_so`; `an_unplugged_pad_releases_what_it_held_and_comes_back_to_its_player`; `a_binding_the_ui_used_is_hidden_from_every_player`; `reading_actions_for_four_players_allocates_nothing` (counting allocator, as the engine's other allocation guards). Run: fail.
- [ ] Step 2: Implement. Run: pass.
- [ ] Step 3: Commit: `feat: up to four players, each reading the actions from its own devices`.

### Task 4: Analogue actions and deadzones

**Files:** `actions.rs` (`Binding::Axis`, `VectorBinding`), `devices.rs` (deadzones), the settings `input` section and its load/save (`src/core/settings/`, `config/preferences.rs`), saved-bindings parsing, notes.

**Interfaces:** Produces `PadAxis { LeftX, LeftY, RightX, RightY, LeftTrigger, RightTrigger }`, `Binding::Axis { axis: PadAxis, sign: AxisSign }` (`Full`, `Positive`, `Negative`), `VectorBinding { up, down, left, right: Vec<Binding>, stick: Option<Stick>, deadzone: Option<f32> }` with a builder (`VectorBinding::wasd()`, `::arrows()`, `::dpad()`, `.with_stick(Stick::Left)`), `Actions::bind_vector(name, VectorBinding)`, `Actions::bind_axis(name, ...)`, `Input::action_vector(&str) -> Vec2`, `Input::action_value(&str) -> f32`, `Input::set_stick_deadzone(f32)`, `set_trigger_deadzone(f32)`, `stick_deadzone() -> f32`; settings keys `input.stick_deadzone`, `input.trigger_deadzone`.

- [ ] Step 1: Tests: `a_radial_deadzone_rescales_from_its_edge` (0.15: input 0.1 → 0; 0.15 → 0; 1.0 → 1.0; 0.575 → 0.5, along any direction); `a_trigger_deadzone_is_linear`; `the_vector_is_the_strongest_source_clamped_and_diagonals_normalised` (W+D → length 1 at 45°; stick (0.3,0) beats no keys; keys beat a smaller stick); `a_digital_read_of_an_axis_uses_the_thresholds_after_the_deadzone`; `the_player_s_deadzones_come_from_settings_and_are_saved`; `axis_and_vector_bindings_round_trip_through_system_json`; `bindings_saved_before_this_change_still_load` (a fixture of today's format). Run: fail.
- [ ] Step 2: Implement. Run: pass.
- [ ] Step 3: Commit: `feat: actions can be axes and vectors, with deadzones the game and the player can set`.

### Task 5: Groups, buffering and misspelt names

**Files:** `actions.rs`, `oneshot.rs`, notes.

**Interfaces:** Produces `Actions::set_group_enabled(&mut self, group: &str, enabled: bool)`, `group_enabled(&str) -> bool`; `Input::action_pressed_within(&str, seconds: f32) -> bool` (virtual clock; per player via `PlayerInput`), `Input::consume_action(&str)`; one `warn_once!` per unbound name read, naming the closest bound name (edit distance).

- [ ] Step 1: Tests: `a_disabled_group_reads_nothing`; `disabling_a_group_or_rebinding_mid_press_releases_once`; `a_press_is_buffered_for_its_window_until_consumed` (pressed at t, true within the window, false after it or after `consume_action`; pauses don't age it if the virtual clock is paused); `reading_an_unbound_action_warns_once_with_the_closest_name` (`capture_log`). Run: fail.
- [ ] Step 2: Implement. Run: pass.
- [ ] Step 3: Commit: `feat: action groups switch on and off, presses can be buffered, and a misspelt action warns`.

### Task 6: Movement follows the actions

**Files:** `src/core/gameplay/{intent.rs,platformer.rs,top_down.rs}`, the engine's default game bindings (where `Input::new` binds `ui.*`), notes, the character demo if it builds `MoveBindings`.

**Interfaces:** Produces `MoveBindings { player: PlayerId, move_action: Cow<'static, str>, jump: ..., dash: ... }` with `MoveBindings::default()` (player 0, `move`, `jump`, `dash`), `MoveBindings::for_player(PlayerId)`, `.with_actions(move, jump, dash)`; the engine binds `move` (WASD + arrows + D-pad + left stick), `jump` (Space, South), `dash` (Shift-left, West) in the game group when the game has not bound them; the platformer's jump buffer uses `action_pressed_within`/`consume_action` with its tuned window. Raw-key builders removed.

- [ ] Step 1: Tests: the existing platformer and top-down tests pass with only their construction updated; `a_rebound_jump_moves_the_character`; `a_saved_rebind_moves_the_character` (saved override in a temp settings file, engine restarted headless, the character jumps on the new key); `each_player_s_character_reads_its_own_pad`; `a_game_s_own_move_binding_replaces_the_default`. Run: fail.
- [ ] Step 2: Implement. Run: pass.
- [ ] Step 3: Commit: `feat: the movement presets read named actions, so rebinding moves the character`.

### Task 7: Rumble

**Files:** `src/core/input/rumble.rs` (new), `src/core/engine/frame.rs` (gilrs ff devices), pause/focus/scene/exit hooks, testing (recorded requests), notes.

**Interfaces:** Produces `Rumble { strong: f32, weak: f32, seconds: f32 }`, `Input::rumble(PadId, Rumble)`, `PlayerInput::rumble(Rumble)` (every pad of that player), `Input::stop_rumble(PadId)`, `Input::can_rumble(PadId) -> bool`; `HeadlessEngine::rumble_log() -> &[(PadId, Rumble)]`.

- [ ] Step 1: Tests (through the recorded log, as no CI machine has force feedback): `a_rumble_request_reaches_the_pad`; `a_player_s_rumble_reaches_every_pad_it_owns`; `rumble_stops_on_pause_focus_loss_scene_change_and_exit`; `can_rumble_is_false_where_the_platform_has_none` (macOS and wasm builds). Run: fail.
- [ ] Step 2: Implement (gilrs `ff::EffectBuilder` with a `BaseEffect` per motor, played for `seconds`; stopped by dropping the effect). Run: pass.
- [ ] Step 3: Commit: `feat: a pad can rumble where the platform supports it`.

### Task 8: The examples read actions; the controller demo shows players, vectors and rumble

**Files:** `examples/games/*`, `examples/demos/*` (game controls only; debug and page keys stay raw), `examples/demos/controller/src/`.

- [ ] Step 1: Move each game's movement and confirm/back controls to actions (list every change in the report). The controller demo gains pages: "Players" (join with pads, each a coloured marker), "Vector and deadzone" (live stick, deadzone slider saved as the player's setting), "Rumble" (buttons per motor; says when the platform has none). Tour against the baseline: only the controller pages and pages whose input changed differ; the scripted inputs still drive them.
- [ ] Step 2: Commit: `feat: the bundled games read actions, and the controller demo shows players, vectors and rumble`.

### Task 9: Docs

**Files:** `src/core/input/AGENTS.md`, `src/core/gameplay/AGENTS.md`, skills (`ryo-controller`, `ryo-character`, `ryo-api`, `ryo-game-dev`, others that mention input: one minor bump each), `docs/backlog/follow-ups.md` (layout-aware labels; per-player binding maps; split-screen UI focus).

- [ ] Step 1: Notes and skills describe pads, players, analogue actions, deadzones, groups, buffering, rumble and the action-driven presets, each rule naming its test; examples compile (`cargo test -p skill-examples`).
- [ ] Step 2: Commit: `docs: input notes and skills cover players, analogue actions, deadzones, groups, buffering and rumble`.
