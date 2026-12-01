//! The game's controls, as actions the player can rebind. Movement reads
//! the engine's `move` (WASD, the arrows, the D-pad and the left stick)
//! through the player's `MoveBindings`

use ryo2d::prelude::*;

/// Bind the game's actions. Every scene calls it as it enters, so each
/// works on its own (binding again is free)
pub fn bind_controls(ctx: &mut SceneContext) {
  use Binding::{Key, Pad};
  ctx
    .input
    .actions_mut()
    // W jumps as well as Space (and the pad's South)
    .bind(
      "jump",
      [
        Key(KeyCode::Space),
        Key(KeyCode::KeyW),
        Pad(GamepadButton::South),
      ],
    )
    .bind("pause", [Key(KeyCode::Escape), Pad(GamepadButton::Start)])
    // Start on a pad starts a run from the menus beside Confirm, and
    // resumes from the pause menu beside Back (Escape and B, the UI's own,
    // which the player rebinds on its own: a rebound pause key does not
    // also resume)
    .bind("start", [Pad(GamepadButton::Start)])
    // Escape on the title screen quits to the desktop
    .bind("quit", [Key(KeyCode::Escape)]);
}
