---
name: ryo-controller
description: Gamepad/controller input with gilrs - buttons, sticks, triggers, actions and stick directions, analogue actions (vectors, axes) and deadzones the game and the player set, pad families and button prompts, the last-used device, and scripted or headless pad input.
metadata:
  version: 2.5.0
---

# Ryo2D Gamepad/Controller Specialist

You help users implement gamepad and controller input in their Ryo2D games. This covers actions (one name for a key, a button and a stick direction), buttons, analog sticks, triggers, button prompts, menus played with the pad, and testing with a virtual pad.

**For complete API signatures, see the `ryo-api` skill.**

## Core Concept

Ryo2D uses the `gilrs` crate for cross-platform gamepad support:

- **Automatic detection** - Controllers are detected on plug/unplug
- **Every gamepad** - each connected pad has its own state by a `PadId`; the `gamepad_*` reads see every pad together, so a one-player game works with whichever pad is picked up (see [Every Pad](#every-pad))
- **Graceful fallback** - Games work without a controller (keyboard fallback)
- **Deadzones** - a radial 0.15 on sticks and a linear 0.05 on triggers, applied automatically; the game and the player can change them (see [Deadzones](#deadzones))
- **Analogue actions** - `action_vector("move")` and `action_value("throttle")` read keys, the D-pad, sticks and triggers under one name (see [Analogue Actions](#analogue-actions-vectors-and-values))

## GamepadButton Enum

Uses positional naming that works across controllers:

| Button | PlayStation | Xbox |
|--------|-------------|------|
| `South` | Cross (X) | A |
| `East` | Circle (O) | B |
| `West` | Square | X |
| `North` | Triangle | Y |
| `LeftBumper` | L1 | LB |
| `RightBumper` | R1 | RB |
| `LeftTrigger` | L2 (digital) | LT (digital) |
| `RightTrigger` | R2 (digital) | RT (digital) |
| `LeftStick` | L3 | LS |
| `RightStick` | R3 | RS |
| `Select` | Share | Back |
| `Start` | Options | Menu |
| `Guide` | PS Button | Xbox Button |
| `DPadUp/Down/Left/Right` | D-pad | D-pad |

## Actions: Keys, Buttons and Stick Directions Under One Name

Bind an action once and read it, instead of checking keys and buttons side by side. The player can rebind it (`ui.rebind` in a settings screen, see `ryo-ui`), and prompts show the binding for the device in use.

<!-- with: impl Example { fn jump(&self) {} } #[derive(Default)] struct PauseMenu; impl Scene for PauseMenu {} -->
<!-- self: on_ground: bool -->
```rust
fn on_enter(&mut self, ctx: &mut SceneContext) {
    use Binding::{Key, Pad};
    let stick = |direction| Binding::Stick(StickDirection { stick: Stick::Left, direction });
    ctx.input.actions_mut()
        .bind("jump", [Key(KeyCode::Space), Pad(GamepadButton::South)])
        .bind("left", [Key(KeyCode::KeyA), Pad(GamepadButton::DPadLeft), stick(Direction::Left)])
        .bind("right", [Key(KeyCode::KeyD), Pad(GamepadButton::DPadRight), stick(Direction::Right)])
        .bind("pause", [Key(KeyCode::Escape), Pad(GamepadButton::Start)]);
}

fn update(&mut self, ctx: &mut SceneContext, _dt: f32) -> SceneAction {
    if ctx.input.action_pressed("jump") && self.on_ground {
        self.jump();
    }
    if ctx.input.action_held("left") { /* walk left */ }
    if ctx.input.action_pressed("pause") {
        return SceneAction::Push(Box::new(PauseMenu::default()));
    }
    SceneAction::Continue
}
```

- `action_pressed` / `action_held` / `action_released` follow the one-shot rules of what they bind (seen by the first fixed step of a frame).
- **Stick directions** are digital: `StickDirection { stick: Stick::Left | Stick::Right, direction: Direction::Up | Down | Left | Right }` goes down past 0.5 and comes up below 0.4, measured after the deadzone (a raw 0.55 reads 0.47), so a stick flick is one press. Read one directly with `ctx.input.stick_direction_pressed(dir)` (`_down`, `_released`).
- **Rebinding:** `ctx.input.actions_mut().rebind("jump", 0, Binding::Pad(GamepadButton::North))` replaces slot 0 (past the end it adds one); if other actions of the same group (`ui.*`, the game's, or a group such as `driving.*`) had that binding, they lose it, and it returns a `Rebound` saying what moved. One of the losers takes the binding the slot held (`swapped_with`): the first action the game bound itself, else an engine default (`move/*`, `jump`, `dash`) the game never bound, and only one the old binding would not double up on. So a game's own `left` rebound to D swaps with its own `right`, never with `move/right`, and a game on the presets rebinding its `fire` to Space swaps with `jump`; but breakout's `launch` rebound from W to D only takes D from `move/right`, because W is still `move/up`'s and giving it to `move/right` would push the paddle diagonally. The other losers are `taken_from`, and actions of the game's left with no key (for a key or mouse rebind) or no pad input (for a pad rebind) are `left_without` and warned in the log. A key the action already has in another slot swaps slots with the rebound one and takes nothing from other actions, so an action never holds one key twice. `Rebound::note()` is what a `ui.rebind` row shows under itself for two seconds: "Swapped with launch", "Swapped with launch; also taken from continue, jump", "Taken from move/right", then "; launch has no key now" (or "no button now", "have" for several); nothing when nothing moved (past the end with no collision, or the key already there). `reset_defaults()` puts every action back. Rebinding a name that was never bound does nothing and warns once, naming the closest bound action (the engine binds `move`, `jump` and `dash` from the start, so those are always there). `Binding::to_config()` / `parse` are the saved text (`"Pad:South"`, `"Stick:LeftUp"`). With `EngineBuilder::with_user_preferences([UserPreference::Bindings])` the bindings that differ from the defaults are kept in `system.json`: written with the player's settings a second after they change, and loaded at startup (`ryo-config-save`).
- **The UI's actions** are pre-bound: `ui.up/down/left/right` (arrows, D-pad, left stick), `ui.confirm` (Enter, Space, South), `ui.back` (Escape, East), `ui.next` (Tab), `ui.tab_next` / `ui.tab_prev` (E / Q and the bumpers). Menus inside a focus scope are played with them; with no scope on screen the D-pad, the stick and A stay gameplay's (`ryo-ui`, Focus and Navigation).

## Analogue Actions: Vectors and Values

A 2D action (movement, aiming) is bound with `bind_vector` and read as a `Vec2`; a 1D action (a throttle, steering) with `bind_axis` or a plain `bind` of a pad axis, read as an `f32`:

<!-- with: const SPEED: f32 = 200.0; -->
<!-- self: player: Entity -->
```rust
fn on_enter(&mut self, ctx: &mut SceneContext) {
    ctx.input.actions_mut()
        .bind_vector(
            "move",
            VectorBinding::wasd()
                .and(VectorBinding::arrows())
                .and(VectorBinding::dpad())
                .with_stick(Stick::Left),
        )
        .bind("throttle", [Binding::axis(PadAxis::RightTrigger)])
        .bind_axis(
            "steer",
            AxisBinding::keys(KeyCode::KeyA, KeyCode::KeyD).and(AxisBinding::axis(PadAxis::LeftX)),
        );
}

fn update(&mut self, ctx: &mut SceneContext, _dt: f32) -> SceneAction {
    let movement = ctx.input.action_vector("move"); // length 0 to 1, +y up
    if let Some(mut velocity) = ctx.world.get_mut::<Velocity>(self.player) {
        velocity.dx = movement.x * SPEED;
        velocity.dy = -movement.y * SPEED; // screen y grows downward
    }
    let _throttle = ctx.input.action_value("throttle"); // 0 to 1
    let _steer = ctx.input.action_value("steer"); // -1 to 1
    SceneAction::Continue
}
```

- **`action_vector`** is the stronger of the directions (W and D make a diagonal of length 1, never 1.41) and the stick (after its deadzone), clamped to length 1. A gentle stick beats no keys; a held key beats a gentle stick.
- **`action_value`**: a 1D action's positive side minus its negative (two keys read -1, 0 or 1; a whole axis its value), a plain action's strongest binding (a key 1, an axis its value), a vector action's length. A plain or 1D action's `action_vector` is `(value, 0)`; an unknown name reads 0.
- **`Binding::Axis { axis: PadAxis, sign: AxisSign }`**: `PadAxis::LeftX`, `LeftY`, `RightX`, `RightY` (stick y +up), `LeftTrigger`, `RightTrigger`; `AxisSign::Full` (`Binding::axis(..)`), `Positive` or `Negative` for a half (read 0 to 1). Its saved text is `"Axis:LeftX"`, `"Axis:LeftX+"`, `"Axis:LeftX-"`.
- **Digital reads of analogue bindings** use the thresholds after the deadzone: `action_pressed("throttle")` presses when the trigger passes 0.5 and releases below 0.4; a stick axis half is its stick direction. The digital reads of a vector or 1D action are any of its parts' bindings.
- **Each part is an action**: `bind_vector("move", ..)` makes `move/up`, `move/down`, `move/left` and `move/right`; `bind_axis("steer", ..)` makes `steer/positive` and `steer/negative`. The player rebinds a direction with a `ui.rebind("move/up")` row (one row per direction) or `ctx.input.actions_mut().rebind("move/up", 0, ..)`, and each is saved under its own name. The stick and the deadzone stay the game's; `rebind("move", ..)` does nothing, and a `ui.rebind("move")` row captures nothing and warns, naming the parts. `names()` lists the composite and its parts: a settings screen built from it skips `actions.is_composite(name)`. `ui.prompt("move")` shows one binding per part on the device in use (`[W/A/S/D]`, or the four glyphs when the game registered them).
- **A whole stick axis in a direction** is kept as that direction's half: `VectorBinding { left: vec![Binding::axis(PadAxis::LeftX)], .. }` (or a rebind of `move/left` to it) becomes `Axis:LeftX-`, so pushing right neither moves nor presses `move/left`.
- **Players**: `ctx.input.player(p).action_vector("move")` / `.action_value(..)` read that player's pads (player 0's include the keyboard).

## Groups, Buffered Presses and Misspelt Names

<!-- self: on_ground: bool, driving: bool -->
```rust
fn update(&mut self, ctx: &mut SceneContext, _dt: f32) -> SceneAction {
    // A jump pressed up to 0.1 s of game time before landing still jumps, once
    if self.on_ground && ctx.input.action_pressed_within("jump", 0.1) {
        ctx.input.consume_action("jump");
    }
    // In the car the on-foot actions go quiet and the driving ones read
    ctx.input.actions_mut().set_group_enabled("game", !self.driving);
    ctx.input.actions_mut().set_group_enabled("driving", self.driving);
    SceneAction::Continue
}
```

- **Groups:** an action's group is its name before the first `.` (`driving.throttle` is `"driving"`, `ui.confirm` `"ui"`), else `"game"`; a vector's parts are in their parent's group (`move/up` is `"game"`). `Actions::group(name)` says which. `set_group_enabled(group, false)` makes its actions read as never pressed, held or released, and zero; one held as the group goes off reads released once (no stuck hold), and buffered presses are forgotten. Back on, a key still held reads held without a press, even in the frame its press switched the group on: the press is taken for the group's actions and every player, so E entering the car (`interact`) never also reads `driving.exit` that frame. `group_enabled(group)` reads it. The `ui` group stays on (the menus read it): switching it off warns and does nothing. Rebind swaps happen inside a group.
- **A release made inside a fixed step** (the group switched off, or a rebind, from `update`) is seen by the next fixed step, or the next frame's first, and by the next frame's per-frame code: once each.
- **A rebind mid-press** releases the action once too: rebinding `jump` from Space to J while Space is held reads `action_released("jump")` that frame, and Space's later release is no longer jump's.
- **Buffered presses:** `action_pressed_within(name, seconds)` is true if the action was pressed in the last `seconds` of the game clock (`ctx.time.game`) and not consumed since. This frame's press counts in every fixed step; a paused game clock does not age a press, and a press made while it is paused is not kept. `consume_action(name)` takes it: the action reads not pressed for the rest of the frame (nor in the fixed step that carries it), and its buffered press is gone; its hold stays, so a consumed jump is still held in the frame's later steps. A scene change forgets every buffered press, and while `block_all` is on (the console, a modal) it reads false, the press kept for the unblock. It is per player: `ctx.input.player(p).action_pressed_within(..)` and `ctx.input.player_mut(p).consume_action(..)`, and player 0's consume never takes player 1's press. Other actions sharing a binding, the analogue reads and the raw key reads are left alone (`consume_key` hides a key from everything). `consume_action_and_bindings(name)` takes the press and also hides the keys and buttons it was pressed with from every action for the rest of the frame: a pause key that opens a menu whose `ui.back` is the same key.
- **A misspelt name warns:** reading an action that was never bound (`action_pressed("jmup")`) reads nothing and warns once per name, naming the closest bound action (`"jump"`). A vector action and its parts (`move`, `move/up`) are bound.

## Deadzones

Sticks use a **radial** deadzone with rescaling: inside it the stick reads (0, 0); outside, its length is rescaled so the edge of the zone is 0 and full tilt 1 (capped at 1), keeping the direction. Default 0.15: a stick pushed 0.575 reads 0.5. Triggers use a **linear** deadzone, default 0.05.

```rust
// The game's default, at any time (0 to 0.9)
ctx.input.set_stick_deadzone(0.2);
ctx.input.set_trigger_deadzone(0.1);
// The player's own, from a settings slider: wins over the game's and is saved
ctx.settings().set_stick_deadzone(Some(0.25));
ctx.settings().set_stick_deadzone(None); // back to the game's
let _in_use = ctx.input.stick_deadzone(); // the one the reads use
```

- **Precedence:** the player's (`Settings`, kept in `system.json`'s `input` section with `UserPreference::Deadzones`, applied at start and when changed) > the game's (`Input::set_stick_deadzone` / `set_trigger_deadzone`) > the engine's (`DEFAULT_STICK_DEADZONE` 0.15, `DEFAULT_TRIGGER_DEADZONE` 0.05). Each is clamped to 0 to `MAX_DEADZONE` (0.9); NaN clears the game's.
- **One action's own:** `VectorBinding::with_deadzone(0.3)` / `AxisBinding::with_deadzone(..)` wins over the game's and the engine's for that action's analogue reads (a precise aim stick beside a loose movement one), but never goes below the player's saved deadzone: a player who set 0.25 for a worn stick reads that action with 0.25 if its own is smaller.
- The digital thresholds (0.5 press, 0.4 release) are measured after the deadzone, for stick directions and trigger pulls alike. A deadzone change takes them at once: a held stick the new deadzone takes below 0.4 is released, one it takes past 0.5 is pressed.
- `left_stick_raw()`, `PadView::stick_raw` and `PadView::trigger_raw` read the values before the deadzone.

## Prompts and Pad Families

<!-- given: ui: &mut UiContext -->
```rust
ui.prompt("jump");                                        // a chip or glyph for the action on the last device
ui.text(RichText::markup("Press [prompt=jump] to jump")); // the same inside text (world text too)
```

- `ctx.input.last_device()` is the device the player used last (`InputDevice::Keyboard`, `Mouse` or `Gamepad`): a key press, a mouse press, wheel or motion, or a pad press or stick past 0.5. Prompts follow it, and so does the UI's focus ring (shown for the keyboard and the pad only).
- `ctx.input.pad_family()` is `PadFamily::Xbox` (the default), `PlayStation` or `Nintendo`, from the pad's name (`PadFamily::from_name`: "dualsense", "dualshock", "playstation", "sony", "ps4", "ps5"; "nintendo", "switch", "pro controller", "joy-con"). `Binding::label(family)` is what a prompt shows: South is "A" on Xbox, "×" on PlayStation, "B" on Nintendo; a stick direction (or axis half) is "L↑", a whole stick axis "L↔" or "L↕", a trigger axis its button ("LT", "L2", "ZL").
- **Glyphs:** register an image per button in `TextIcons` (it holds the image) under `prompt.pad.<xbox|playstation|nintendo>.<GamepadButton>` (`prompt.pad.xbox.South`), `prompt.key.<KeyCode>` (`prompt.key.Space`) or `prompt.stick.<Stick><Direction>` (`prompt.stick.LeftUp`), and prompts draw it instead of the text label.

```rust
if let Ok(a_button) = ctx.assets().load_now::<Image>("prompts/xbox_a.png") { // assets/prompts/xbox_a.png
    ctx.world.resource_mut::<TextIcons>().insert("prompt.pad.xbox.South", a_button);
}
```

## Basic Usage

### Checking Connection

```rust
if ctx.input.gamepad_connected() {
    let name = ctx.input.gamepad_name();
    println!("Controller: {}", name);
}
```

### Button Input

Same pattern as keyboard - `down`, `pressed`, `released`:

<!-- with: impl Example { fn jump(&self) {} fn release_charge_attack(&self) {} } -->
<!-- self: ready: bool -->
```rust
// Button held down (continuous)
if ctx.input.gamepad_button_down(GamepadButton::South) {
    // Jump button held
}

// Button just pressed this frame (one-shot)
if ctx.input.gamepad_button_pressed(GamepadButton::South) {
    self.jump();
}

// Button just released this frame
if ctx.input.gamepad_button_released(GamepadButton::East) {
    self.release_charge_attack();
}
```

### Analog Sticks

Values range from -1.0 to 1.0 with deadzone applied. Stick Y is positive when pushed **up**, the opposite of screen Y (which grows downward):

```rust
// Get both axes as tuple
let (x, y) = ctx.input.left_stick();

// Or individual axes
let move_x = ctx.input.left_stick_x();
let move_y = ctx.input.left_stick_y();

// Right stick (for camera, aiming, etc.)
let (aim_x, aim_y) = ctx.input.right_stick();
```

### Triggers

Values range from 0.0 (released) to 1.0 (fully pressed), after the trigger's deadzone:

<!-- given: mut player_speed: f32, base_speed: f32, boost_speed: f32 -->
```rust
let left = ctx.input.left_trigger();   // 0.0 to 1.0
let right = ctx.input.right_trigger(); // 0.0 to 1.0

// Example: accelerate based on trigger pressure
player_speed = base_speed + (ctx.input.right_trigger() * boost_speed);
```

### Every Pad

`Input` tracks every connected pad. `PadId` numbers pads from 0 in the order they connect, and a pad that disconnects and comes back gets its old id (matched by gilrs' id for it, else by its UUID, for macOS, where a reconnect gets a new gilrs id). A UUID names a model, not a pad, so on every platform a pad of the same model plugged in while one of its model is gone takes that gone pad's id, and two identical pads swapped while unplugged can trade ids.

- The `gamepad_*` reads see every pad together (player 0's pads, once players are assigned; Players, below): a button is down while any pad holds it, pressed when the first pad presses it, released when the last lets go; stick directions the same. The sticks read the pad whose stick was last pushed past half (or one moved gently while that pad's sticks rest), the triggers the pad whose trigger was last pulled past half (else the primary pad's). So a second pad plugged into a one-player game changes nothing until it is used.
- `ctx.input.primary_pad()` is the last used pad (a press or a stick past half), else the first connected; `gamepad_name()` and `pad_family()` are its, and when `last_device()` is `Gamepad`, it is the pad.
- `ctx.input.pads()` lists the connected pads; `ctx.input.pad(id)` is one pad's view (`PadView`: `name()`, `family()`, `connected()`, `button_down/pressed/released`, `stick_direction_down/pressed/released`, `stick(Stick) -> Vec2`, `stick_raw(Stick)`, `trigger(PadTrigger) -> f32`, `trigger_raw(PadTrigger)`), read through the same one-shot, consume and block rules.
- A pad that disconnects releases what it held once (its view still reads the releases that frame, with `connected()` false), then reads nothing.

```rust
for id in ctx.input.pads() {
    if let Some(pad) = ctx.input.pad(id) {
        if pad.button_pressed(GamepadButton::Start) {
            println!("{} (pad {}) pressed Start", pad.name(), id.index());
        }
        let _aim = pad.stick(Stick::Right);
        let _throttle = pad.trigger(PadTrigger::Right);
    }
}
```

### Players

Up to four local players, player 0 to player 3 (`PlayerId(0)` to `PlayerId(3)`; a screen labelling them "Player 1" to "Player 4" adds one to `index()`), each reading the one binding map from its own devices. Player 0 has the keyboard, the mouse and every pad not assigned to another player, so a one-player game needs no setup: `ctx.input.action_pressed("jump")` is player 0's.

- `ctx.input.assign_pad(pad, player)` gives a pad to a player, `unassign_pad(pad)` gives it back to player 0, and `player_of(pad)` says whose it is. A pad assigned to players 1 to 3 is left out of player 0's reads (`action_*` and `gamepad_*`).
- `ctx.input.join_on_press(n)` lets players join: the first button press on an unassigned pad gives it to the next free player of the first `n` and sends `PlayerJoined { player, pad }`. A free player has no pad; player 0 is free until a key or mouse button is pressed while joining (a key held from before, auto-repeating, does not count), so with pads alone the first pad pressed is player 0's, and once the keyboard has been used pads join from player 1. `join_on_press_from(PlayerId(1), n)` keeps player 0 for the keyboard from the start. The joining press presses nothing: the new player's actions and the UI see it held, never pressed, so joining neither jumps nor clicks a focused button. Once each player is taken, another pad's press joins no one and the pad stays player 0's, with no message. Sticks and triggers never join. `stop_joining()` ends it.
- A pad that disconnects sends `PlayerPadLost { player, pad }` and releases what it held once for its player; the same pad reconnecting goes back to that player. The gone pad keeps that player's seat, and `pads()` lists connected pads only, so a player who picks up a different pad joins as a new player: to give them their seat back, keep the `pad` from `PlayerPadLost` and `unassign_pad` it (or `assign_pad` the new pad to that player).
- `ctx.input.player(p)` reads one player: `action_pressed/held/released`, `action_pressed_within`, `action_vector`, `action_value`, `pads()`, `button_down/pressed/released`, `stick(Stick)`, `stick_direction_down/pressed/released`, `trigger(PadTrigger)`, with the same one-shot rule per player. `ctx.input.player_mut(p)` has the action reads too, beside `consume_action` and `rumble`, so code that reads a press and takes it needs one borrow.
- The UI reads every device, whoever has it, and hides a binding it used from every player until it is released.

```rust
fn update(&mut self, ctx: &mut SceneContext, _dt: f32) -> SceneAction {
    for joined in ctx.messages::<PlayerJoined>() {
        println!("player {} joined with pad {}", joined.player.index(), joined.pad.index());
    }
    for player in (0..PLAYERS).map(PlayerId) {
        if ctx.input.player(player).action_pressed("jump") {
            println!("player {} jumps", player.index());
        }
    }
    SceneAction::Continue
}
```

### Rumble

`ctx.input.rumble(pad, Rumble::new(strong, weak, seconds))` runs a pad's two motors: `strong` the heavy low-frequency one, `weak` the light high-frequency one, each 0 to 1, for `seconds`. `ctx.input.player_mut(p).rumble(..)` rumbles every connected pad assigned to that player; player 0 with no pad assigned rumbles its last used pad, so a second pad lying on the desk in a one-player game stays still; and `ctx.input.stop_rumble(pad)` stops one.

- Strengths are clamped to 0..=1 and seconds to 0..=`MAX_RUMBLE_SECONDS` (10): ask again to keep a pad rumbling longer. A value that is not finite (NaN, infinity) makes the request do nothing (warned once). A new request replaces the one playing on the pad. A strength under 0.05 is not felt (gilrs drops it).
- Rumble is for moments: a hit, a landing, an engine starting. Ask once with a duration rather than every frame; for a held rumble (standing in lava), ask for a second or two and again as it runs out, or when the strength changes. Asking every frame stays bounded (each pad's motors are made once and reused, and only a pad's last request in a frame plays), but it restarts the rumble every frame.
- It goes through gilrs' force feedback on Windows and Linux. macOS (gilrs has none) and the web do nothing: `ctx.input.can_rumble(pad)` is false there, for a pad whose driver has no force feedback, and for a virtual pad. Request it anyway; a game need not check first.
- The engine stops every pad's rumble when the game pauses (`ctx.time.game.pause()`), when the window loses focus, on a scene change (entering a scene, or popping back to the one below) and on exit, and a pad's when it disconnects. While the game is paused or the window unfocused a request plays nothing (it is dropped, not kept for the resume), so a pause menu does not rumble.
- Headless engines record every request: `HeadlessEngine::rumble_log()` lists `(PadId, Rumble)` in order, each as clamped, with a stop as `Rumble::STOP`, virtual pads included (Testing and Scripting Pad Input, below). It keeps the newest 4096 at least. Scripted runs log each request at debug level (`RYO_LOG=debug`).

```rust
// A heavy hit: both motors, a quarter of a second, on every pad of player 1
ctx.input.player_mut(PlayerId(1)).rumble(Rumble::new(0.9, 0.4, 0.25));

// A light tick on the pad last used
if let Some(pad) = ctx.input.primary_pad() {
    ctx.input.rumble(pad, Rumble::new(0.0, 0.3, 0.05));
}
```

### Raw Stick Values (Debug)

For visualization/debugging, get raw values without deadzone:

```rust
let (raw_x, raw_y) = ctx.input.left_stick_raw();
let (raw_rx, raw_ry) = ctx.input.right_stick_raw();
```

## Common Patterns

### Combined Keyboard + Gamepad Movement

For a character, `MoveBindings` does this for you: it reads a player's `move`, `jump` and `dash` actions into a `MoveIntent` the movement presets read, so rebinds and saved overrides move the character (the engine binds those three from the start, and a game's own binding replaces them; see `ryo-character`). For anything else, a vector action (above) is the whole job: `ctx.input.action_vector("move")` combines the keys, the D-pad and the stick, normalises diagonals and follows the player's rebinds.

### Jump and Pause

Use actions (above): `ctx.input.action_pressed("jump")` covers Space and A, and `action_pressed("pause")` covers Escape and Start, with the player's own bindings.

### Analog Aim Direction

<!-- self: aim_direction: f32 -->
```rust
// Get aim direction from right stick
let (aim_x, aim_y) = ctx.input.right_stick();

// Only aim if stick is moved
if aim_x.abs() > 0.1 || aim_y.abs() > 0.1 {
    let angle = (-aim_y).atan2(aim_x);  // negate: stick Y is up-positive
    self.aim_direction = angle;
}
```

### Trigger-Based Actions

<!-- with: const BASE_SPEED: f32 = 200.0; const BOOST_SPEED: f32 = 100.0; impl Example { fn fire_weapon(&self) {} } -->
<!-- self: was_firing: bool -->
```rust
// Gradual speed based on trigger
let speed = BASE_SPEED + ctx.input.right_trigger() * BOOST_SPEED;

// Fire weapon when trigger crosses threshold
if ctx.input.right_trigger() > 0.8 && !self.was_firing {
    self.fire_weapon();
    self.was_firing = true;
} else if ctx.input.right_trigger() < 0.2 {
    self.was_firing = false;
}
```

## Hot-Plugging

Controllers can be connected/disconnected during gameplay:

<!-- with: impl Example { fn show_notification(&self, _message: &str) {} } struct ReconnectPrompt; impl ReconnectPrompt { fn new() -> Self { Self } } impl Scene for ReconnectPrompt {} -->
<!-- self: was_using_gamepad: bool -->
```rust
fn update(&mut self, ctx: &mut SceneContext, _dt: f32) -> SceneAction {
    // Check whether a controller is connected (poll each frame; it is state, not an event)
    if ctx.input.gamepad_connected() {
        // Show "Controller connected" message
        self.show_notification(&format!("Controller: {}", ctx.input.gamepad_name()));
    }

    // If controller disconnected, pause and show message
    if !ctx.input.gamepad_connected() && self.was_using_gamepad {
        return SceneAction::Push(Box::new(ReconnectPrompt::new()));
    }
    SceneAction::Continue
}
```

## Testing and Scripting Pad Input

Headless tests and scripted runs drive up to four numbered **virtual pads** (0 to 3, named "Virtual pad", "Virtual pad 1", ...), each connected on first use, beside any real pad. `InputEvent::PadButton` and `PadStick` are pad 0; `VirtualPadButton`, `VirtualPadStick` and `VirtualPadTrigger` take a pad number, and `VirtualPadConnected(n)` / `VirtualPadDisconnected(n)` plug and unplug one (it keeps its `PadId`).

<!-- given: builder: EngineBuilder -->
```rust
use ryo2d::testing::HeadlessEngine;

let Some(mut engine) = HeadlessEngine::new_or_skip(builder) else { return };
engine.step_frames(3).unwrap();
engine.tap_pad(GamepadButton::DPadDown);    // pressed for the next step only
engine.step_frames(2).unwrap();
engine.press_pad(GamepadButton::South);     // held until release_pad
engine.set_stick(Stick::Left, 0.0, 1.0);    // held at (x, y), +y up, until set again
engine.step_frames(2).unwrap();
assert!(engine.ui_focused().is_some());     // the UI's focus after the last step

// Numbered pads: press_pad_n, release_pad_n, tap_pad_n, set_stick_n,
// set_trigger_n, connect_pad_n and disconnect_pad_n
engine.press_pad_n(1, GamepadButton::Start);
engine.set_trigger_n(1, PadTrigger::Right, 0.8);
engine.step().unwrap();
engine.disconnect_pad_n(1);                 // what pad 1 held is released
engine.step().unwrap();
```

- `rumble_log()` is every rumble request the game made, `(PadId, Rumble)` in order (a stop is `Rumble::STOP`), so a test can check that a hit rumbled player 1's pad and that a pause stopped it.

- `ui_focusables()` lists what the D-pad can reach now and `focus_ui(id)` moves the focus, so a test can walk every widget of a menu with the pad (`ryo-ui`, Testing UI).
- `RYO_INPUT` scripts the pad in dev runs (`ryo-cli`): `N:PadSouth` taps a button (`Pad` + a `GamepadButton` name), `A-B:PadDPadDown` holds one, `A-B:LeftStick@0x-1` / `A-B:RightStick@XxY` hold a stick and centre it before frame B, `A-B:RightTrigger@0.8` / `A-B:LeftTrigger@V` hold a trigger pulled to V (0 to 1) and let it go before frame B. `padN:` in front addresses virtual pad N (`60:pad1:South`, `60-90:pad2:LeftStick@1x0`, `60-90:pad1:RightTrigger@1`); without it, pad 0.

```bash
RYO_HEADLESS=1 RYO_INPUT="60:PadDPadDown 90:PadSouth 120-180:LeftStick@0x-1" \
  RYO_CAPTURE_FRAMES=100,200 RYO_CAPTURE_EXIT=1 ryo2d dev
```

## Controller Demo

The engine includes a controller demo for testing:

```bash
cd examples/demos/controller
cargo run
```

Its pages:
- **Gamepad**: every button (highlighted when down), the sticks raw and after the deadzone, the triggers as bars, and the press history
- **Players**: `join_on_press(4)`; each pad's first button press joins a player, and each player moves a coloured marker with its own `move` (player 1 has the keyboard)
- **Vector and deadzone**: the right stick raw beside the deadzoned value and an `aim` vector action (I J K L and the right stick), with the deadzone circle at the deadzone in use; the slider is the player's own deadzone (`ctx.settings().set_stick_deadzone`, saved with `UserPreference::Deadzones`), C clears it
- **Rumble**: Strong, Weak and Both buttons for each pad (and 1, 2, 3 for every pad), saying which pads cannot rumble (macOS, the web, virtual pads)

Scripted, with numbered virtual pads: `RYO_DEMO_PAGE=2 RYO_HEADLESS=1 RYO_INPUT="20:pad1:South 30-90:pad1:LeftStick@1x0" RYO_CAPTURE_FRAMES=100 RYO_CAPTURE_EXIT=1 cargo run -p controller`.

## Supported Controllers

Tested and working:
- PS5 DualSense (USB and Bluetooth)
- PS4 DualShock 4
- Xbox One/Series controllers
- Generic XInput gamepads

The gilrs crate handles controller mapping automatically via the SDL gamepad database.
