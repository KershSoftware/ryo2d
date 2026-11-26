---
name: ryo-controller
description: Gamepad/controller input with gilrs - buttons, sticks, triggers, actions and stick directions, pad families and button prompts, the last-used device, and scripted or headless pad input.
metadata:
  version: 2.3.0
---

# Ryo2D Gamepad/Controller Specialist

You help users implement gamepad and controller input in their Ryo2D games. This covers actions (one name for a key, a button and a stick direction), buttons, analog sticks, triggers, button prompts, menus played with the pad, and testing with a virtual pad.

**For complete API signatures, see the `ryo-api` skill.**

## Core Concept

Ryo2D uses the `gilrs` crate for cross-platform gamepad support:

- **Automatic detection** - Controllers are detected on plug/unplug
- **Every gamepad** - each connected pad has its own state by a `PadId`; the `gamepad_*` reads see every pad together, so a one-player game works with whichever pad is picked up (see [Every Pad](#every-pad))
- **Graceful fallback** - Games work without a controller (keyboard fallback)
- **Radial deadzone** - 15% deadzone on analog sticks, automatically applied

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
    ctx.actions()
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
- **Stick directions** are digital: `StickDirection { stick: Stick::Left | Stick::Right, direction: Direction::Up | Down | Left | Right }` goes down past 0.5 deflection and comes up below 0.4, so a stick flick is one press. Read one directly with `ctx.input.stick_direction_pressed(dir)` (`_down`, `_released`).
- **Rebinding:** `ctx.actions().rebind("jump", 0, Binding::Pad(GamepadButton::North))` replaces slot 0 (past the end it adds one); if another action of the same group (`ui.*` or the game's) had that binding, the two swap and the other's name is returned. `reset_defaults()` puts every action back. `Binding::to_config()` / `parse` are the saved text (`"Pad:South"`, `"Stick:LeftUp"`). With `EngineBuilder::with_user_preferences([UserPreference::Bindings])` the bindings that differ from the defaults are kept in `system.json`: written with the player's settings a second after they change, and loaded at startup (`ryo-config-save`).
- **The UI's actions** are pre-bound: `ui.up/down/left/right` (arrows, D-pad, left stick), `ui.confirm` (Enter, Space, South), `ui.back` (Escape, East), `ui.next` (Tab), `ui.tab_next` / `ui.tab_prev` (E / Q and the bumpers). Menus inside a focus scope are played with them; with no scope on screen the D-pad, the stick and A stay gameplay's (`ryo-ui`, Focus and Navigation).

## Prompts and Pad Families

<!-- given: ui: &mut UiContext -->
```rust
ui.prompt("jump");                                        // a chip or glyph for the action on the last device
ui.text(RichText::markup("Press [prompt=jump] to jump")); // the same inside text (world text too)
```

- `ctx.input.last_device()` is the device the player used last (`InputDevice::Keyboard`, `Mouse` or `Gamepad`): a key press, a mouse press, wheel or motion, or a pad press or stick past 0.5. Prompts follow it, and so does the UI's focus ring (shown for the keyboard and the pad only).
- `ctx.input.pad_family()` is `PadFamily::Xbox` (the default), `PlayStation` or `Nintendo`, from the pad's name (`PadFamily::from_name`: "dualsense", "dualshock", "playstation", "sony", "ps4", "ps5"; "nintendo", "switch", "pro controller", "joy-con"). `Binding::label(family)` is what a prompt shows: South is "A" on Xbox, "×" on PlayStation, "B" on Nintendo; a stick direction is "L↑".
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

Values range from 0.0 (released) to 1.0 (fully pressed):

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
- `ctx.input.pads()` lists the connected pads; `ctx.input.pad(id)` is one pad's view (`PadView`: `name()`, `family()`, `connected()`, `button_down/pressed/released`, `stick_direction_down/pressed/released`, `stick(Stick) -> Vec2`, `stick_raw(Stick)`, `trigger(Trigger) -> f32`), read through the same one-shot, consume and block rules.
- A pad that disconnects releases what it held once (its view still reads the releases that frame, with `connected()` false), then reads nothing.

```rust
for id in ctx.input.pads() {
    if let Some(pad) = ctx.input.pad(id) {
        if pad.button_pressed(GamepadButton::Start) {
            println!("{} (pad {}) pressed Start", pad.name(), id.index());
        }
        let _aim = pad.stick(Stick::Right);
        let _throttle = pad.trigger(Trigger::Right);
    }
}
```

### Players

Up to four local players, player 0 to player 3 (`PlayerId(0)` to `PlayerId(3)`; the constants `PlayerId::ONE` to `FOUR` are the same four, `ONE` being player 0), each reading the one binding map from its own devices. Player 0 has the keyboard, the mouse and every pad not assigned to another player, so a one-player game needs no setup: `ctx.input.action_pressed("jump")` is player 0's.

- `ctx.input.assign_pad(pad, player)` gives a pad to a player, `unassign_pad(pad)` gives it back to player 0, and `player_of(pad)` says whose it is. A pad assigned to players 1 to 3 is left out of player 0's reads (`action_*` and `gamepad_*`).
- `ctx.input.join_on_press(n)` lets players join: the first button press on an unassigned pad gives it to the next free player of the first `n` and sends `PlayerJoined { player, pad }`. A free player has no pad; player 0 is free until a key or mouse button is pressed while joining, so with pads alone the first pad pressed is player 0's, and once the keyboard has been used pads join from player 1. `join_on_press_from(PlayerId(1), n)` keeps player 0 for the keyboard from the start. The joining press presses nothing: the new player's actions and the UI see it held, never pressed, so joining neither jumps nor clicks a focused button. Once each player is taken, another pad's press joins no one and the pad stays player 0's, with no message. Sticks and triggers never join. `stop_joining()` ends it.
- A pad that disconnects sends `PlayerPadLost { player, pad }` and releases what it held once for its player; the same pad reconnecting goes back to that player.
- `ctx.input.player(p)` reads one player: `action_pressed/held/released`, `pads()`, `button_down/pressed/released`, `stick(Stick)`, `trigger(Trigger)`, with the same one-shot rule per player.
- The UI reads every device, whoever has it, and hides a binding it used from every player until it is released.

```rust
fn update(&mut self, ctx: &mut SceneContext, _dt: f32) -> SceneAction {
    for joined in ctx.messages::<PlayerJoined>() {
        println!("player {} joined with pad {}", joined.player.index(), joined.pad.index());
    }
    for player in [PlayerId::ONE, PlayerId::TWO, PlayerId::THREE, PlayerId::FOUR] {
        if ctx.input.player(player).action_pressed("jump") {
            println!("player {} jumps", player.index());
        }
    }
    SceneAction::Continue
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

For a character, `MoveBindings` does this for you (keys, the left stick and the d-pad into a `MoveIntent` the movement presets read; see `ryo-character`). By hand:

<!-- with: const PLAYER_SPEED: f32 = 200.0; -->
<!-- self: player: Entity -->
```rust
fn update(&mut self, ctx: &mut SceneContext, dt: f32) -> SceneAction {
    let mut move_x = 0.0;
    let mut move_y = 0.0;

    // Keyboard input
    if ctx.input.key_down(KeyCode::KeyA) { move_x -= 1.0; }
    if ctx.input.key_down(KeyCode::KeyD) { move_x += 1.0; }
    if ctx.input.key_down(KeyCode::KeyW) { move_y -= 1.0; }
    if ctx.input.key_down(KeyCode::KeyS) { move_y += 1.0; }

    // Gamepad stick (additive; stick Y is up-positive, so negate it)
    move_x += ctx.input.left_stick_x();
    move_y -= ctx.input.left_stick_y();

    // Gamepad D-pad (additive)
    if ctx.input.gamepad_button_down(GamepadButton::DPadLeft) { move_x -= 1.0; }
    if ctx.input.gamepad_button_down(GamepadButton::DPadRight) { move_x += 1.0; }
    if ctx.input.gamepad_button_down(GamepadButton::DPadUp) { move_y -= 1.0; }
    if ctx.input.gamepad_button_down(GamepadButton::DPadDown) { move_y += 1.0; }

    // Clamp to unit circle to prevent diagonal speed boost
    let len = (move_x * move_x + move_y * move_y).sqrt();
    if len > 1.0 {
        move_x /= len;
        move_y /= len;
    }

    // Apply movement
    if let Some(mut vel) = ctx.world.get_mut::<Velocity>(self.player) {
        vel.dx = move_x * PLAYER_SPEED;
        vel.dy = move_y * PLAYER_SPEED;
    }

    SceneAction::Continue
}
```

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

## Deadzone Explained

The 15% radial deadzone prevents stick drift:

```
         1.0
          |
    ------+------
   /      |      \
  /   deadzone    \
 |    (0 output)   |
  \       |       /
   \      |      /
    ------+------
          |
        -1.0

- Inside deadzone (magnitude < 0.15): outputs (0, 0)
- Outside deadzone: rescaled to use full 0.0-1.0 range
```

The deadzone is applied radially (to the combined x,y magnitude), not per-axis, which feels more natural for circular stick movement.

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
engine.set_trigger_n(1, Trigger::Right, 0.8);
engine.step().unwrap();
engine.disconnect_pad_n(1);                 // what pad 1 held is released
engine.step().unwrap();
```

- `ui_focusables()` lists what the D-pad can reach now and `focus_ui(id)` moves the focus, so a test can walk every widget of a menu with the pad (`ryo-ui`, Testing UI).
- `RYO_INPUT` scripts the pad in dev runs (`ryo-cli`): `N:PadSouth` taps a button (`Pad` + a `GamepadButton` name), `A-B:PadDPadDown` holds one, `A-B:LeftStick@0x-1` / `A-B:RightStick@XxY` hold a stick and centre it before frame B. `padN:` in front addresses virtual pad N (`60:pad1:South`, `60-90:pad2:LeftStick@1x0`); without it, pad 0.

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

This visualizes:
- All button states (highlighted when pressed)
- Stick positions (raw vs deadzone-applied)
- Trigger values as progress bars
- Button press history

## Supported Controllers

Tested and working:
- PS5 DualSense (USB and Bluetooth)
- PS4 DualShock 4
- Xbox One/Series controllers
- Generic XInput gamepads

The gilrs crate handles controller mapping automatically via the SDL gamepad database.
