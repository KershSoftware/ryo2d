//! Rumble: each pad's two motors, one at a time or together

use demo_kit::prelude::*;

/// How long each button rumbles, in seconds
const SECONDS: f32 = 0.5;

/// The three buttons of each pad's row
const KINDS: [(&str, Rumble); 3] = [
  (
    "Strong",
    Rumble {
      strong: 1.0,
      weak: 0.0,
      seconds: SECONDS,
    },
  ),
  (
    "Weak",
    Rumble {
      strong: 0.0,
      weak: 1.0,
      seconds: SECONDS,
    },
  ),
  (
    "Both",
    Rumble {
      strong: 1.0,
      weak: 1.0,
      seconds: SECONDS,
    },
  ),
];

/// The most pads the page lists
const MAX_PADS: usize = 8;

/// One connected pad, as the page shows it
struct PadRow {
  id: PadId,
  name: String,
  can_rumble: bool,
  /// The last button asked for on this pad, as text
  asked: Option<&'static str>,
}

#[derive(Default)]
pub struct RumblePage {
  pads: Vec<PadRow>,
}

impl RumblePage {
  fn asked(&mut self, pad: PadId, kind: &'static str) {
    if let Some(row) = self.pads.iter_mut().find(|row| row.id == pad) {
      row.asked = Some(kind);
    }
  }

  /// Ask every listed pad for one of the kinds
  fn ask_all(&mut self, ctx: &mut SceneContext, kind: usize) {
    let (name, rumble) = KINDS[kind];
    for row in &mut self.pads {
      ctx.input.rumble(row.id, rumble);
      row.asked = Some(name);
    }
  }
}

impl DemoPage for RumblePage {
  fn name(&self) -> &str {
    "Rumble"
  }

  fn description(&self) -> &str {
    "Each pad's two motors: Strong is the heavy low-frequency one, Weak the light high-frequency one, for half a second.\n\
     Rumble goes through force feedback on Windows and Linux. macOS and the web have none, nor do virtual pads or a pad whose driver lacks it: \
     the request is made and does nothing, and the page says so for each pad."
  }

  fn controls(&self) -> Vec<Control> {
    vec![
      Control::key(KeyCode::Digit1, "Strong, every pad"),
      Control::key(KeyCode::Digit2, "Weak, every pad"),
      Control::key(KeyCode::Digit3, "Both, every pad"),
      Control::keys("Pad D-pad / A", &[], "Pick and press a button"),
    ]
  }

  fn update(&mut self, ctx: &mut SceneContext, _dt: f32) {
    // Keep the rows in step with the connected pads, keeping what each was
    // last asked
    self
      .pads
      .retain(|row| ctx.input.pad(row.id).is_some_and(|pad| pad.connected()));
    for id in ctx.input.pads().take(MAX_PADS) {
      if !self.pads.iter().any(|row| row.id == id) {
        let name = ctx
          .input
          .pad(id)
          .map(|pad| pad.name().to_string())
          .unwrap_or_default();
        self.pads.push(PadRow {
          id,
          name,
          can_rumble: false,
          asked: None,
        });
      }
    }
    self.pads.sort_by_key(|row| row.id.index());
    for row in &mut self.pads {
      row.can_rumble = ctx.input.can_rumble(row.id);
    }

    let keys = [KeyCode::Digit1, KeyCode::Digit2, KeyCode::Digit3];
    for (kind, key) in keys.into_iter().enumerate() {
      if ctx.input.key_pressed(key) {
        self.ask_all(ctx, kind);
      }
    }
  }

  fn ui(&mut self, ui: &mut UiContext, ctx: &mut SceneContext) {
    let area = content_area(ui);
    let left = area.x + 16.0;
    let mut y = area.y + 8.0;

    if self.pads.is_empty() {
      ui.draw_text("No pad connected", left, y, Color::hex(0xFF6666));
      ui.draw_text(
        "Connect a gamepad to rumble it",
        left,
        y + 20.0,
        Color::hex(0xAAAAAA),
      );
      return;
    }

    if self.pads.iter().all(|row| !row.can_rumble) {
      ui.draw_text(
        "No connected pad can rumble here: the buttons ask, and nothing is felt.",
        left,
        y,
        Color::hex(0xFFAA55),
      );
      ui.draw_text(
        "(macOS and the web have no force feedback, nor do virtual pads.)",
        left,
        y + 18.0,
        Color::hex(0xAAAAAA),
      );
    }
    y += 50.0;

    let mut pressed = None;
    let pads = &self.pads;
    ui.column().focus_scope().show(|ui| {
      for (index, row) in pads.iter().enumerate() {
        let row_y = y + index as f32 * 64.0;
        let status = if row.can_rumble {
          "can rumble"
        } else {
          "cannot rumble"
        };
        ui.draw_text(
          &format!("Pad {}: {} ({status})", row.id.index(), row.name),
          left,
          row_y,
          if row.can_rumble {
            Color::WHITE
          } else {
            Color::hex(0xAAAAAA)
          },
        );
        for (kind, (label, _)) in KINDS.iter().enumerate() {
          let rect = Rect::new(left + kind as f32 * 110.0, row_y + 20.0, 100.0, 30.0);
          let mut button = ui.button(*label).id((row.id.index(), kind)).at(rect);
          if index == 0 && kind == 0 {
            button = button.default_focus();
          }
          if button.clicked() {
            pressed = Some((row.id, kind));
          }
        }
        if let Some(asked) = row.asked {
          ui.draw_text(
            &format!("Asked: {asked}"),
            left + 340.0,
            row_y + 28.0,
            Color::hex(0x88CCFF),
          );
        }
      }
    });
    if let Some((pad, kind)) = pressed {
      let (label, rumble) = KINDS[kind];
      ctx.input.rumble(pad, rumble);
      self.asked(pad, label);
    }
  }
}
