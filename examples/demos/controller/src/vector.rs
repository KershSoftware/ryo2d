//! Vector and deadzone: a stick's raw value beside the deadzoned one and
//! a vector action, with the player's own deadzone on a slider

use demo_kit::prelude::*;

use crate::draw::{draw_circle_outline, draw_filled_circle, draw_line};

/// The page's vector action: I J K L and the right stick (the left stick
/// drives the settings panel)
const AIM: &str = "aim";

pub struct VectorPage {
  /// The slider: the player's deadzone
  deadzone: f32,
  /// What was last written to the player's settings
  applied: f32,
  /// Read the deadzone in use back into the slider after clearing the
  /// player's: the engine hands changed settings to the input at the end of
  /// the frame, so the next frame's UI pass reads the game's
  resync: bool,
  raw: (f32, f32),
  deadzoned: (f32, f32),
  aim: Vec2,
  in_use: f32,
  saved: Option<f32>,
}

impl Default for VectorPage {
  fn default() -> Self {
    Self {
      deadzone: DEFAULT_STICK_DEADZONE,
      applied: DEFAULT_STICK_DEADZONE,
      resync: false,
      raw: (0.0, 0.0),
      deadzoned: (0.0, 0.0),
      aim: Vec2::ZERO,
      in_use: DEFAULT_STICK_DEADZONE,
      saved: None,
    }
  }
}

impl DemoPage for VectorPage {
  fn name(&self) -> &str {
    "Vector and deadzone"
  }

  fn description(&self) -> &str {
    "The right stick raw (red) and after the radial deadzone (green), the aim vector action (yellow), and the deadzone circle.\n\
     Inside the deadzone the stick reads nothing; outside it the length is rescaled so the edge reads 0 and full tilt 1. \
     The slider is the player's own deadzone: it wins over the game's and is saved with the player's settings, so R keeps it and C clears it. \
     The aim action is I J K L and the right stick; the left stick drives the settings panel."
  }

  fn settings(&mut self, s: &mut Settings) {
    s.float(
      "Stick deadzone",
      &mut self.deadzone,
      0.0..=MAX_DEADZONE,
      0.05,
    );
  }

  fn controls(&self) -> Vec<Control> {
    vec![
      Control::keys(
        "IJKL",
        &[KeyCode::KeyI, KeyCode::KeyJ, KeyCode::KeyK, KeyCode::KeyL],
        "Aim",
      ),
      Control::keys("Right stick", &[], "Aim"),
      Control::key(KeyCode::KeyC, "Clear the player's deadzone"),
    ]
  }

  fn enter(&mut self, ctx: &mut SceneContext) {
    ctx.input.actions_mut().bind_vector(
      AIM,
      VectorBinding::keys(KeyCode::KeyI, KeyCode::KeyK, KeyCode::KeyJ, KeyCode::KeyL)
        .with_stick(Stick::Right),
    );
    // The slider starts at the deadzone in use: the player's saved one, else
    // the game's
    self.deadzone = ctx.input.stick_deadzone();
    self.applied = self.deadzone;
  }

  fn update(&mut self, ctx: &mut SceneContext, _dt: f32) {
    if self.resync {
      // Cleared this frame: wait for the UI pass to read the game's back
    } else if ctx.input.key_pressed(KeyCode::KeyC) {
      ctx.settings().set_stick_deadzone(None);
      self.resync = true;
    } else if (self.deadzone - self.applied).abs() > 1e-4 {
      ctx.settings().set_stick_deadzone(Some(self.deadzone));
      self.applied = self.deadzone;
    }

    self.raw = ctx.input.right_stick_raw();
    self.deadzoned = ctx.input.right_stick();
    self.aim = ctx.input.action_vector(AIM);
    self.in_use = ctx.input.stick_deadzone();
    self.saved = ctx.settings().stick_deadzone();
  }

  fn ui(&mut self, ui: &mut UiContext, ctx: &mut SceneContext) {
    if self.resync {
      self.resync = false;
      self.deadzone = ctx.input.stick_deadzone();
      self.applied = self.deadzone;
      self.in_use = self.deadzone;
    }
    let area = content_area(ui);
    let left = area.x + 16.0;
    let radius = 110.0;
    let cx = left + radius + 10.0;
    let cy = area.y + radius + 30.0;

    ui.draw_text("Right stick", left, area.y + 6.0, Color::WHITE);
    draw_circle_outline(ui, cx, cy, radius, Color::hex(0x444444));
    // The deadzone circle at the deadzone in use
    draw_circle_outline(ui, cx, cy, radius * self.in_use, Color::hex(0xAA5555));
    ui.draw_rect(
      Rect::new(cx - 1.0, cy - 8.0, 2.0, 16.0),
      Color::hex(0x666666),
    );
    ui.draw_rect(
      Rect::new(cx - 8.0, cy - 1.0, 16.0, 2.0),
      Color::hex(0x666666),
    );

    // Stick and action y are up; the screen's is down
    let aim = (cx + self.aim.x * radius, cy - self.aim.y * radius);
    draw_line(ui, cx, cy, aim.0, aim.1, Color::hex(0xFFDD44));
    draw_filled_circle(ui, aim.0, aim.1, 4.0, Color::hex(0xFFDD44));
    let raw = (cx + self.raw.0 * radius, cy - self.raw.1 * radius);
    draw_filled_circle(ui, raw.0, raw.1, 4.0, Color::hex(0xFF4444));
    let deadzoned = (
      cx + self.deadzoned.0 * radius,
      cy - self.deadzoned.1 * radius,
    );
    draw_filled_circle(ui, deadzoned.0, deadzoned.1, 6.0, Color::hex(0x44FF44));

    let length = |(x, y): (f32, f32)| (x * x + y * y).sqrt();
    let mut y = cy + radius + 24.0;
    let lines = [
      (
        format!(
          "Raw:        ({:+.2}, {:+.2})  length {:.2}",
          self.raw.0,
          self.raw.1,
          length(self.raw)
        ),
        Color::hex(0xFF6666),
      ),
      (
        format!(
          "Deadzoned:  ({:+.2}, {:+.2})  length {:.2}",
          self.deadzoned.0,
          self.deadzoned.1,
          length(self.deadzoned)
        ),
        Color::hex(0x66FF66),
      ),
      (
        format!(
          "aim action: ({:+.2}, {:+.2})  length {:.2}",
          self.aim.x,
          self.aim.y,
          self.aim.length()
        ),
        Color::hex(0xFFDD44),
      ),
      (
        match self.saved {
          Some(saved) => format!(
            "Deadzone in use {:.2}: the player's ({saved:.2})",
            self.in_use
          ),
          None => format!("Deadzone in use {:.2}: the game's", self.in_use),
        },
        Color::hex(0xAAAAAA),
      ),
    ];
    for (line, colour) in lines {
      ui.draw_text(&line, left, y, colour);
      y += 20.0;
    }
  }
}
