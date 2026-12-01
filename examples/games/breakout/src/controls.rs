//! The game's controls, as actions the player can rebind. The paddle reads
//! the engine's `move` (WASD, the arrows, the D-pad and the left stick)

use ryo2d::prelude::*;

/// Bind the game's actions. The game and the pause menu call it as they
/// enter, so each works on its own (binding again is free)
pub fn bind_controls(ctx: &mut SceneContext) {
  use Binding::{Key, Mouse, Pad};
  ctx
    .input
    .actions_mut()
    .bind(
      "launch",
      [
        Key(KeyCode::Space),
        Key(KeyCode::Enter),
        Mouse(MouseButton::Left),
        Key(KeyCode::KeyW),
        Key(KeyCode::ArrowUp),
        Pad(GamepadButton::South),
      ],
    )
    // Back to the menu once the game is lost or won. Escape and Start are
    // pause's there: the game checks pause first
    .bind(
      "continue",
      [
        Key(KeyCode::Space),
        Key(KeyCode::Enter),
        Mouse(MouseButton::Left),
        Pad(GamepadButton::South),
        Pad(GamepadButton::East),
      ],
    )
    .bind("pause", [Key(KeyCode::Escape), Pad(GamepadButton::Start)])
    // The pause menu: Start resumes and Q goes back to the menu. Escape and
    // B resume as the UI's Back (`ui.back`), which the player rebinds on
    // its own: a rebound pause key does not also resume
    .bind("resume", [Pad(GamepadButton::Start)])
    .bind("quit_to_menu", [Key(KeyCode::KeyQ)]);
}
