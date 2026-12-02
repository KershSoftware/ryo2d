//! Text on entities: `Text2d`, its laid-out bounds, and the typewriter reveal

use std::sync::Arc;

use glam::Vec2;

use crate::core::ecs::Anchor;
use crate::core::ecs::{Component, Entity, Message, MessageWriter, Query, Res, Transform};
use crate::core::render::batch::BlendMode;
use crate::core::text::RevealClock;
use crate::core::text::{RichText, TextLayout, TextLayoutOptions, TextStyle};
use crate::core::time::Time;

/// Text drawn in the world, sorted with sprites by `z_order`. Sizes and
/// wrap widths are world units; the entity's transform moves, turns and
/// scales it. Unlit by default, so labels stay readable in the dark.
///
/// ```ignore
/// ctx.world.spawn((
///   Transform::from_xy(100.0, 40.0),
///   Text2d::markup("[color=#ffd700]Gold[/color] x3").with_style(TextStyle::new().size(16.0)),
/// ));
/// ```
#[derive(Component, Debug, Clone, PartialEq)]
#[require(Transform, TextBounds)]
#[non_exhaustive]
pub struct Text2d {
  pub text: RichText,
  pub style: TextStyle,
  /// Wrap width, alignment, line limit and the anchor that sits on the
  /// entity's position (`Center` by default)
  pub layout: TextLayoutOptions,
  /// Darkened and coloured by the scene's lights, like sprites
  pub lit: bool,
  pub z_order: i32,
  pub blend: BlendMode,
  /// Fades the whole text, 0 (clear) to 1, when it is drawn: not part of
  /// the layout, so changing it every frame lays nothing out again. A
  /// `Tween` alpha target (`Tween::fade_out`, `to_alpha`) drives it.
  /// Clamped when drawn; a non-numeric value is opaque.
  pub opacity: f32,
}

impl Text2d {
  /// Plain or rich text, centred on the entity
  pub fn new(text: impl Into<RichText>) -> Self {
    Self {
      text: text.into(),
      style: TextStyle::default(),
      layout: TextLayoutOptions::default().anchor(Anchor::Center),
      lit: false,
      z_order: 0,
      blend: BlendMode::Alpha,
      opacity: 1.0,
    }
  }

  /// Text from markup (`[color=red]..[/color]`, `[b]`, `[wave]`, `[icon=name]`..)
  pub fn markup(source: &str) -> Self {
    Self::new(RichText::markup(source))
  }

  pub fn with_style(mut self, style: TextStyle) -> Self {
    self.style = style;
    self
  }

  pub fn with_layout(mut self, layout: TextLayoutOptions) -> Self {
    self.layout = layout;
    self
  }

  /// Lit text darkens and colours with the scene's lights, like sprites
  pub fn with_lighting(mut self, lit: bool) -> Self {
    self.lit = lit;
    self
  }

  pub fn with_z(mut self, z_order: i32) -> Self {
    self.z_order = z_order;
    self
  }

  pub fn with_blend(mut self, blend: BlendMode) -> Self {
    self.blend = blend;
    self
  }

  /// Fade the whole text, 0 (clear) to 1; clamped, and a non-numeric value
  /// is opaque
  pub fn with_opacity(mut self, opacity: f32) -> Self {
    self.opacity = clean_opacity(opacity);
    self
  }

  /// Replace the text (a reveal on the entity starts over)
  pub fn set_text(&mut self, text: impl Into<RichText>) {
    self.text = text.into();
  }
}

/// An opacity in 0..=1, opaque when it is not a number
pub(crate) fn clean_opacity(opacity: f32) -> f32 {
  if opacity.is_finite() {
    opacity.clamp(0.0, 1.0)
  } else {
    1.0
  }
}

/// The laid-out size of a `Text2d`, in world units before the entity's
/// scale and rotation; `offset` runs from the entity's position to the
/// block's top-left. Updated when the text is drawn.
#[derive(Component, Debug, Clone, Copy, Default, PartialEq)]
pub struct TextBounds {
  pub size: Vec2,
  pub offset: Vec2,
}

/// Reveal a `Text2d` a character cluster at a time, on game time. It starts
/// over when the text changes; `TextRevealed` says when it is done.
#[derive(Component, Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub struct TextReveal {
  /// Clusters per second
  pub per_second: f32,
  /// Seconds to hold after `. , ! ? ; :`
  pub punctuation_pause: f32,
  /// Seconds each character takes to fade in (0: appears at once)
  pub fade: f32,
  pub(crate) clock: RevealClock,
  /// Held where it is: `advance` makes no progress (`pause`)
  pub(crate) paused: bool,
}

impl TextReveal {
  pub fn new(per_second: f32) -> Self {
    Self {
      per_second,
      punctuation_pause: 0.0,
      fade: 0.0,
      clock: RevealClock::default(),
      paused: false,
    }
  }

  pub fn with_punctuation_pause(mut self, seconds: f32) -> Self {
    self.punctuation_pause = seconds;
    self
  }

  pub fn with_fade(mut self, seconds: f32) -> Self {
    self.fade = seconds;
    self
  }

  /// Start the reveal over (a paused reveal stays paused)
  pub fn restart(&mut self) {
    self.clock = RevealClock::default();
  }

  /// Show the rest of the text at the next advance, and be done: a
  /// dialogue's Skip. A fade ends at once too, so every character shows
  /// at full opacity.
  pub fn finish(&mut self) {
    self.clock.finishing = true;
  }

  /// Hold the reveal where it is: the characters shown stay shown, and no
  /// more appear (or fade in) until [`resume`](Self::resume). A dialogue
  /// pauses its line under a question. [`finish`](Self::finish) still shows
  /// the rest while paused.
  pub fn pause(&mut self) {
    self.paused = true;
  }

  /// Carry on from where [`pause`](Self::pause) held the reveal
  pub fn resume(&mut self) {
    self.paused = false;
  }

  /// The reveal is held by [`pause`](Self::pause)
  pub fn is_paused(&self) -> bool {
    self.paused
  }

  /// Every character has started showing (`TextRevealed` was written); with
  /// a fade, the last ones finish fading in over the next moments
  pub fn is_done(&self) -> bool {
    self.clock.done
  }

  /// Character clusters shown so far (fractional while fading)
  pub fn shown(&self) -> f32 {
    self.clock.shown
  }

  /// The clusters to draw: [`shown`](Self::shown) plus the run-on past the
  /// end that lets the last characters finish fading in. Pass this (not
  /// `shown`) to a UI text's `reveal` so a faded reveal ends at full opacity.
  pub fn drawn_clusters(&self) -> f32 {
    self.clock.drawn()
  }

  /// The fade in clusters (0 without one)
  pub(crate) fn fade_clusters(&self) -> f32 {
    let clusters = self.fade * self.per_second;
    if self.fade > 0.0 && self.per_second > 0.0 && clusters.is_finite() {
      clusters
    } else {
      0.0
    }
  }

  /// Advance by `dt` game seconds over `layout`; true on the step every
  /// character has started showing. After that it runs on until the last
  /// characters have faded in. A paused reveal stays put, unless it was
  /// asked to finish.
  pub(crate) fn advance(&mut self, dt: f32, layout: &TextLayout) -> bool {
    let (per_second, pause) = (self.per_second, self.punctuation_pause);
    if std::mem::take(&mut self.clock.finishing) {
      let finished = !self.clock.done;
      self.clock = RevealClock {
        shown: layout.clusters as f32,
        done: true,
        started: true,
        tail: RevealClock::run_on_needed(self.fade_clusters()),
        ..RevealClock::default()
      };
      return finished;
    }
    if self.paused {
      return false;
    }
    if self.clock.done {
      let fade = self.fade_clusters();
      self.clock.run_on(dt, per_second, fade);
      return false;
    }
    self.clock.step(dt, per_second, pause, layout)
  }

  /// Every character shows at full opacity: nothing left to advance
  pub(crate) fn settled(&self) -> bool {
    self.clock.settled(self.fade_clusters())
  }

  /// An advance would change nothing: settled, or paused with no finish
  /// asked for
  pub(crate) fn idle(&self) -> bool {
    self.settled() || (self.paused && !self.clock.finishing)
  }

  /// The clusters to draw and the fade in clusters (`reveal_alpha`)
  pub(crate) fn drawn(&self) -> (f32, f32) {
    (self.clock.drawn(), self.fade_clusters())
  }
}

/// A `TextReveal` finished showing its text
#[derive(Message, Debug, Clone, Copy, PartialEq, Eq)]
pub struct TextRevealed {
  pub entity: Entity,
}

/// A `Text2d`'s current layout, the hash it was made for, and the hash of
/// its text alone (a reveal starts over when that changes)
#[derive(Component, Debug, Clone)]
pub(crate) struct TextLayoutState {
  pub(crate) layout: Arc<TextLayout>,
  pub(crate) key: u64,
  pub(crate) text: u64,
}

/// `PostUpdateSet::Extract`: advance every `TextReveal` by the game delta,
/// over the layout the last frame drew; write `TextRevealed` once
pub(crate) fn advance_text_reveal(
  time: Res<Time>,
  mut reveals: Query<(Entity, &mut TextReveal, &TextLayoutState)>,
  mut finished: MessageWriter<TextRevealed>,
) {
  let dt = time.game.delta();
  for (entity, mut reveal, state) in &mut reveals {
    // Checked first, so a settled or paused reveal is not marked changed
    if reveal.idle() {
      continue;
    }
    if reveal.advance(dt, &state.layout) {
      finished.write(TextRevealed { entity });
    }
  }
}

#[cfg(test)]
mod opacity_tests {
  use super::*;

  #[test]
  fn text_opacity_is_clamped_and_a_non_number_is_opaque() {
    let opacity = |value: f32| Text2d::new("a").with_opacity(value).opacity;
    assert_eq!(Text2d::new("a").opacity, 1.0);
    assert_eq!(opacity(0.25), 0.25);
    assert_eq!(opacity(2.0), 1.0);
    assert_eq!(opacity(-1.0), 0.0);
    assert_eq!(opacity(f32::NAN), 1.0);
    assert_eq!(opacity(f32::INFINITY), 1.0);
  }
}

#[cfg(all(test, feature = "default-fonts"))]
mod tests {
  use super::*;
  use crate::core::ecs::{Transform, World};
  use crate::core::text::{FontRole, Fonts, TextEngine};

  #[test]
  fn text_bounds_report_the_block() {
    let mut world = World::new();
    world.insert_resource(Fonts::with_builtins());
    let mut engine = TextEngine::new();
    let e = world
      .spawn((
        Transform::default(),
        Text2d::new("Hello").with_style(crate::core::text::TextStyle::new().size(20.0)),
      ))
      .id();
    crate::core::render::text::layout_world_text(&mut world, &mut engine, &Default::default());
    let bounds = world.get::<TextBounds>(e).unwrap();
    assert!(bounds.size.x > 30.0 && bounds.size.y > 20.0);
    assert!(
      (bounds.offset + bounds.size / 2.0).length() < 0.01,
      "centred by default"
    );
  }

  #[test]
  fn world_text_relays_out_when_its_font_arrives() {
    let mut world = World::new();
    world.insert_resource(Fonts::with_builtins());
    let mut engine = TextEngine::new();
    let e = world
      .spawn((Transform::default(), Text2d::new("iiii")))
      .id();
    crate::core::render::text::layout_world_text(&mut world, &mut engine, &Default::default());
    let before = world.get::<TextBounds>(e).unwrap().size.x;
    let mono = world
      .resource::<Fonts>()
      .role_font(FontRole::Mono)
      .cloned()
      .unwrap();
    world.resource_mut::<Fonts>().set_role(FontRole::Ui, mono);
    crate::core::render::text::layout_world_text(&mut world, &mut engine, &Default::default());
    let after = world.get::<TextBounds>(e).unwrap().size.x;
    assert!(
      after > before + 5.0,
      "monospace i is wider: {before} then {after}"
    );
  }

  #[test]
  fn world_text_prompts_follow_the_device() {
    use crate::core::input::{Binding, GamepadButton, InputDevice};
    use crate::core::ui::test_util::prompts_with;
    use winit::keyboard::KeyCode;
    let mut world = World::new();
    world.insert_resource(Fonts::with_builtins());
    let mut engine = TextEngine::new();
    let e = world
      .spawn((Transform::default(), Text2d::markup("Press [prompt=jump]")))
      .id();
    let jump = (
      "jump",
      vec![
        Binding::Key(KeyCode::Space),
        Binding::Pad(GamepadButton::South),
      ],
    );
    let mut prompts = prompts_with(InputDevice::Keyboard, &[jump]);
    crate::core::render::text::layout_world_text(&mut world, &mut engine, &prompts);
    let text = |world: &World| {
      let state = world.get::<TextLayoutState>(e).unwrap();
      state.layout.text().to_string()
    };
    assert_eq!(text(&world), "Press [Space]");
    prompts.device = InputDevice::Gamepad;
    crate::core::render::text::layout_world_text(&mut world, &mut engine, &prompts);
    assert_eq!(text(&world), "Press [A]", "laid out again for the pad");
  }

  /// "Hello there" laid out with the default style
  fn hello_layout() -> Arc<TextLayout> {
    let fonts = Fonts::with_builtins();
    let mut engine = TextEngine::new();
    engine.sync(&fonts);
    engine
      .layout(
        &RichText::new("Hello there"),
        &TextStyle::default(),
        &TextLayoutOptions::default(),
        1.0,
      )
      .unwrap()
  }

  #[test]
  fn a_paused_reveal_does_not_advance() {
    let layout = hello_layout();
    let mut reveal = TextReveal::new(10.0);
    reveal.advance(0.2, &layout);
    let shown = reveal.shown();
    assert!((shown - 2.0).abs() < 1e-5, "two clusters: {shown}");
    reveal.pause();
    assert!(reveal.is_paused());
    for _ in 0..10 {
      assert!(!reveal.advance(0.5, &layout));
    }
    assert_eq!(reveal.shown(), shown, "held where it was");
    assert!(!reveal.is_done());
  }

  #[test]
  fn a_resumed_reveal_continues_from_where_it_paused() {
    let layout = hello_layout();
    let mut reveal = TextReveal::new(10.0);
    reveal.advance(0.2, &layout);
    reveal.pause();
    reveal.advance(1.0, &layout);
    reveal.resume();
    assert!(!reveal.is_paused());
    reveal.advance(0.1, &layout);
    assert!(
      (reveal.shown() - 3.0).abs() < 1e-4,
      "one more cluster: {}",
      reveal.shown()
    );
  }

  #[test]
  fn finish_applies_while_paused() {
    let layout = hello_layout();
    let mut reveal = TextReveal::new(10.0).with_fade(0.3);
    reveal.advance(0.2, &layout);
    reveal.pause();
    reveal.finish();
    assert!(reveal.advance(0.0, &layout), "finished on this advance");
    assert!(reveal.is_done() && reveal.settled());
    assert_eq!(reveal.shown(), layout.clusters as f32);
  }

  #[test]
  fn a_paused_world_reveal_holds_and_is_not_marked_changed() {
    use std::time::Duration;

    use crate::core::ecs::kernel::{DetectChanges, Schedule, ScheduleLabel};
    use crate::core::messages::register_message;

    #[derive(ScheduleLabel, Debug, Clone, Copy, PartialEq, Eq, Hash)]
    struct Step;

    let mut world = World::new();
    world.insert_resource(Fonts::with_builtins());
    world.insert_resource(Time::new(60));
    register_message::<TextRevealed>(&mut world);
    let mut engine = TextEngine::new();
    let e = world
      .spawn((
        Transform::default(),
        Text2d::new("Hello there"),
        TextReveal::new(10.0),
      ))
      .id();
    crate::core::render::text::layout_world_text(&mut world, &mut engine, &Default::default());
    let mut schedule = Schedule::new(Step);
    schedule.add_systems(advance_text_reveal);
    let mut frame = |world: &mut World| {
      world
        .resource_mut::<Time>()
        .advance(Duration::from_millis(100));
      world.clear_trackers();
      schedule.run(world);
    };
    frame(&mut world);
    let shown = world.get::<TextReveal>(e).unwrap().shown();
    assert!(shown > 0.0, "advanced: {shown}");
    world.get_mut::<TextReveal>(e).unwrap().pause();
    frame(&mut world);
    let reveal = world.entity(e).get_ref::<TextReveal>().unwrap();
    assert_eq!(reveal.shown(), shown, "held");
    assert!(!reveal.is_changed(), "a paused reveal is left alone");
    world.get_mut::<TextReveal>(e).unwrap().resume();
    frame(&mut world);
    assert!(
      world.get::<TextReveal>(e).unwrap().shown() > shown,
      "resumed"
    );
  }

  #[test]
  fn a_new_opacity_keeps_the_layout() {
    let mut world = World::new();
    world.insert_resource(Fonts::with_builtins());
    let mut engine = TextEngine::new();
    let e = world
      .spawn((Transform::default(), Text2d::new("Fading")))
      .id();
    crate::core::render::text::layout_world_text(&mut world, &mut engine, &Default::default());
    let before = Arc::clone(&world.get::<TextLayoutState>(e).unwrap().layout);
    world.get_mut::<Text2d>(e).unwrap().opacity = 0.3;
    crate::core::render::text::layout_world_text(&mut world, &mut engine, &Default::default());
    let after = &world.get::<TextLayoutState>(e).unwrap().layout;
    assert!(Arc::ptr_eq(&before, after), "no relayout for an opacity");
  }
}
