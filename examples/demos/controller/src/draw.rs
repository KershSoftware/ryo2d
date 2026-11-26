//! Circles and lines drawn from small rectangles, shared by the pages

use demo_kit::prelude::*;

/// A circle's outline, as 24 line segments
pub fn draw_circle_outline(ui: &mut UiContext, cx: f32, cy: f32, radius: f32, color: Color) {
  let segments = 24;
  for i in 0..segments {
    let angle1 = (i as f32 / segments as f32) * std::f32::consts::TAU;
    let angle2 = ((i + 1) as f32 / segments as f32) * std::f32::consts::TAU;

    let x1 = cx + angle1.cos() * radius;
    let y1 = cy + angle1.sin() * radius;
    let x2 = cx + angle2.cos() * radius;
    let y2 = cy + angle2.sin() * radius;

    draw_line(ui, x1, y1, x2, y2, color);
  }
}

/// A filled circle, as one-pixel rows
pub fn draw_filled_circle(ui: &mut UiContext, cx: f32, cy: f32, radius: f32, color: Color) {
  let steps = (radius * 2.0) as i32;
  for dy in -steps..=steps {
    let y = cy + dy as f32 / 2.0;
    let half_width = (radius * radius - (dy as f32 / 2.0).powi(2)).sqrt();
    if half_width > 0.0 {
      ui.draw_rect(
        Rect::new(cx - half_width, y - 0.5, half_width * 2.0, 1.0),
        color,
      );
    }
  }
}

/// A line, as small squares along it
pub fn draw_line(ui: &mut UiContext, x1: f32, y1: f32, x2: f32, y2: f32, color: Color) {
  let dx = x2 - x1;
  let dy = y2 - y1;
  let length = (dx * dx + dy * dy).sqrt();
  if length < 0.01 {
    return;
  }

  let angle = dy.atan2(dx);
  let thickness = 1.5;

  // The perpendicular offset for the thickness
  let perp_x = -angle.sin() * thickness / 2.0;
  let perp_y = angle.cos() * thickness / 2.0;

  let steps = (length / 2.0).ceil() as i32;
  for i in 0..steps {
    let t = i as f32 / steps as f32;
    let x = x1 + dx * t;
    let y = y1 + dy * t;
    ui.draw_rect(Rect::new(x + perp_x, y + perp_y, 2.0, 2.0), color);
  }
}
