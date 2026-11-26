//! Players: pads join with a button press, each player moving its own
//! marker with its own `move` action

use std::fmt::Write;

use demo_kit::prelude::*;

/// Each player's marker colour, player 1 first
const COLOURS: [Color; 4] = [
  Color::rgb(80, 200, 255),
  Color::rgb(255, 120, 90),
  Color::rgb(120, 230, 110),
  Color::rgb(240, 200, 70),
];

/// How fast a marker crosses the arena, in arenas a second
const SPEED: f32 = 0.5;

/// The newest lines kept in the join log
const LOG_LINES: usize = 6;

pub struct PlayersPage {
  /// Each marker's place in the arena, 0 to 1 on each axis (+y down)
  positions: [Vec2; 4],
  /// Each player's pads, as text for the list
  pads: [String; 4],
  /// Whether each player has a connected pad
  has_pad: [bool; 4],
  /// Joins and lost pads, newest first
  log: Vec<String>,
}

impl Default for PlayersPage {
  fn default() -> Self {
    Self {
      positions: [
        Vec2::new(0.25, 0.3),
        Vec2::new(0.75, 0.3),
        Vec2::new(0.25, 0.7),
        Vec2::new(0.75, 0.7),
      ],
      pads: Default::default(),
      has_pad: [false; 4],
      log: Vec::new(),
    }
  }
}

impl PlayersPage {
  fn record(&mut self, line: String) {
    self.log.insert(0, line);
    self.log.truncate(LOG_LINES);
  }
}

impl DemoPage for PlayersPage {
  fn name(&self) -> &str {
    "Players"
  }

  fn description(&self) -> &str {
    "Up to four players: a pad's first button press joins it to the next free player, and each player moves its marker with its own move action.\n\
     Player 1 has the keyboard, the mouse and every pad that has not joined. With pads alone the first pad pressed is player 1's; \
     once a key has been pressed, pads join from player 2. Leaving the page gives every pad back to player 1. \
     The engine's move action also has the arrows, so they move player 1 too."
  }

  fn controls(&self) -> Vec<Control> {
    vec![
      Control::keys(
        "WASD",
        &[KeyCode::KeyW, KeyCode::KeyA, KeyCode::KeyS, KeyCode::KeyD],
        "Move player 1",
      ),
      Control::keys("Pad button", &[], "Join"),
      Control::keys("Pad stick / D-pad", &[], "Move that pad's player"),
    ]
  }

  fn enter(&mut self, ctx: &mut SceneContext) {
    ctx.input.join_on_press(PLAYERS);
  }

  fn exit(&mut self, ctx: &mut SceneContext) {
    ctx.input.stop_joining();
    let pads: Vec<PadId> = ctx.input.pads().collect();
    for pad in pads {
      ctx.input.unassign_pad(pad);
    }
  }

  fn update(&mut self, ctx: &mut SceneContext, dt: f32) {
    let joined: Vec<PlayerJoined> = ctx.messages::<PlayerJoined>().to_vec();
    for event in joined {
      let name = ctx
        .input
        .pad(event.pad)
        .map(|pad| pad.name().to_string())
        .unwrap_or_default();
      self.record(format!(
        "Player {} joined with pad {} ({name})",
        event.player.index() + 1,
        event.pad.index()
      ));
    }
    let lost: Vec<PlayerPadLost> = ctx.messages::<PlayerPadLost>().to_vec();
    for event in lost {
      self.record(format!(
        "Player {} lost pad {}",
        event.player.index() + 1,
        event.pad.index()
      ));
    }

    for (index, position) in self.positions.iter_mut().enumerate() {
      let player = ctx.input.player(PlayerId(index as u8));
      // +y is up on the action, down on the screen
      let movement = player.action_vector("move");
      *position += Vec2::new(movement.x, -movement.y) * SPEED * dt;
      *position = position.clamp(Vec2::ZERO, Vec2::ONE);

      let text = &mut self.pads[index];
      text.clear();
      for pad in player.pads() {
        if !text.is_empty() {
          text.push_str(", ");
        }
        let _ = write!(text, "{}", pad.index());
      }
      self.has_pad[index] = !text.is_empty();
    }
  }

  fn ui(&mut self, ui: &mut UiContext, _ctx: &mut SceneContext) {
    let area = content_area(ui);
    let arena = Rect::new(
      area.x + 16.0,
      area.y + 8.0,
      area.width * 0.55,
      area.height - 24.0,
    );
    ui.draw_rect(arena, Color::hex(0x1A1A24));
    ui.draw_rect_outline(arena, Color::hex(0x444455), 1.0);

    let size = 26.0;
    for (index, position) in self.positions.iter().enumerate() {
      // Player 1 is always in (the keyboard); the others once a pad joins
      if index > 0 && !self.has_pad[index] {
        continue;
      }
      let x = arena.x + size / 2.0 + position.x * (arena.width - size);
      let y = arena.y + size / 2.0 + position.y * (arena.height - size);
      ui.draw_rect(
        Rect::new(x - size / 2.0, y - size / 2.0, size, size),
        COLOURS[index],
      );
      ui.draw_text(
        &format!("P{}", index + 1),
        x - 8.0,
        y - 5.0,
        Color::hex(0x101018),
      );
    }

    let left = arena.x + arena.width + 20.0;
    let mut y = area.y + 8.0;
    ui.draw_text("Players", left, y, Color::WHITE);
    y += 24.0;
    for (index, colour) in COLOURS.iter().enumerate() {
      let line = match (index, self.has_pad[index]) {
        (0, true) => format!("P1: keyboard, mouse, pads {}", self.pads[0]),
        (0, false) => "P1: keyboard, mouse".to_string(),
        (_, true) => format!("P{}: pad {}", index + 1, self.pads[index]),
        (_, false) => format!("P{}: press a button on a pad", index + 1),
      };
      let colour = if index == 0 || self.has_pad[index] {
        *colour
      } else {
        Color::hex(0x777777)
      };
      ui.draw_text(&line, left, y, colour);
      y += 20.0;
    }

    y += 16.0;
    ui.draw_text("Log", left, y, Color::WHITE);
    y += 22.0;
    if self.log.is_empty() {
      ui.draw_text("No one has joined yet", left, y, Color::hex(0x777777));
    }
    for line in &self.log {
      ui.draw_text(line, left, y, Color::hex(0xAAAAAA));
      y += 18.0;
    }
  }
}
