//! Sprite animation system for Ryo2D
//!
//! This module provides a flexible animation API:
//! - [`Animation`] - A sequence of sprite frames with timing
//! - [`Animator`] - Simple ECS component for playing animations
//! - [`AnimationController`] - State machine for complex character animations
//!
//! # Simple Animation
//!
//! For basic looping animations (spinning coins, flickering flames):
//!
//! ```ignore
//! let spin = Animation::new("spin", vec![frame1.clone(), frame2, frame3], 0.1);
//!
//! ctx.world.spawn((
//!     Transform::from_xy(x, y),
//!     Renderable::image(frame1),
//!     Animator::new(spin),
//! ));
//! // Engine handles frame timing automatically
//! ```
//!
//! # State-Based Animation
//!
//! For characters with multiple animation states:
//!
//! ```ignore
//! let mut controller = AnimationController::new();
//! controller.add_animation("idle", idle_anim);
//! controller.add_animation("walk", walk_anim);
//! controller.add_animation("attack", attack_anim.with_loop_mode(LoopMode::Once));
//! controller.set_state("idle");
//!
//! ctx.world.spawn((Transform::from_xy(x, y), Renderable::image(idle_frame), controller));
//!
//! // In game logic, set the state on the entity's controller
//! if let Some(mut controller) = ctx.world.get_mut::<AnimationController>(player) {
//!     controller.set_state("walk");
//! }
//! ```

use crate::core::ecs::Component;
use std::collections::HashMap;

use super::Image;
use crate::core::asset::Handle;
use crate::core::state_machine::StateMachine;

/// The shortest a frame lasts, in seconds: a shorter duration, or one that
/// is not finite, is raised to it
pub(crate) const MIN_FRAME_DURATION: f32 = 0.001;

/// The fastest an animator plays: a faster speed, infinity too, is lowered
/// to it
pub(crate) const MAX_ANIMATION_SPEED: f32 = 1000.0;

/// A time within this fraction of a frame's duration of the frame's end
/// reaches it: one update by a time and many by its parts can differ by a
/// rounding (`update(0.5)` against five `update(0.1)`, as 0.1 has no exact
/// `f32`), and each must step the same frames
const STEP_TOLERANCE: f32 = 1e-5;

/// How an animation behaves when it reaches the end
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LoopMode {
  /// Play once and stop on the last frame
  Once,
  /// Loop forever
  #[default]
  Loop,
  /// Play forward, then backward, repeat
  PingPong,
  /// Loop a specific number of times
  Times(u32),
}

/// Whether `duration` is a frame duration as given: finite and at least
/// `MIN_FRAME_DURATION`
fn is_frame_duration(duration: f32) -> bool {
  duration.is_finite() && duration >= MIN_FRAME_DURATION
}

/// A sequence of sprite frames with timing
#[derive(Clone)]
pub struct Animation {
  frames: Vec<Handle<Image>>,
  frame_durations: Vec<f32>,
  loop_mode: LoopMode,
  name: String,
}

impl Animation {
  /// Create a new animation with uniform frame timing
  ///
  /// # Arguments
  /// * `name` - Name for identification/debugging
  /// * `frames` - The image of each frame
  /// * `frame_duration` - Duration of each frame in seconds; one below a
  ///   millisecond, or not finite, is a millisecond
  pub fn new(name: impl Into<String>, frames: Vec<Handle<Image>>, frame_duration: f32) -> Self {
    let frame_duration = if is_frame_duration(frame_duration) {
      frame_duration
    } else {
      crate::warn_once!(
        "Animation::new: a frame duration of {frame_duration} s is {MIN_FRAME_DURATION} s"
      );
      MIN_FRAME_DURATION
    };
    let count = frames.len();
    Animation {
      frames,
      frame_durations: vec![frame_duration; count],
      loop_mode: LoopMode::Loop,
      name: name.into(),
    }
  }

  /// Create animation with per-frame timing
  ///
  /// Useful when some frames need to linger longer than others. A duration
  /// below a millisecond, or not finite, is a millisecond. With fewer
  /// durations than frames the last one given repeats (a millisecond if
  /// none is given); with more, the extra ones are dropped.
  pub fn with_frame_durations(
    name: impl Into<String>,
    frames: Vec<Handle<Image>>,
    mut durations: Vec<f32>,
  ) -> Self {
    if durations.len() != frames.len() {
      crate::warn_once!(
        "Animation::with_frame_durations: {} durations for {} frames are fitted to the frames",
        durations.len(),
        frames.len()
      );
      let last = durations.last().copied().unwrap_or(MIN_FRAME_DURATION);
      durations.resize(frames.len(), last);
    }
    for duration in &mut durations {
      if !is_frame_duration(*duration) {
        crate::warn_once!(
          "Animation::with_frame_durations: a frame duration of {duration} s is {MIN_FRAME_DURATION} s"
        );
        *duration = MIN_FRAME_DURATION;
      }
    }
    Animation {
      frames,
      frame_durations: durations,
      loop_mode: LoopMode::Loop,
      name: name.into(),
    }
  }

  /// Set the loop mode
  pub fn with_loop_mode(mut self, mode: LoopMode) -> Self {
    self.loop_mode = mode;
    self
  }

  /// Get the animation name
  pub fn name(&self) -> &str {
    &self.name
  }

  /// Get the total duration of one cycle
  pub fn duration(&self) -> f32 {
    self.frame_durations.iter().sum()
  }

  /// Get frame count
  pub fn frame_count(&self) -> usize {
    self.frames.len()
  }

  /// Get a frame by index
  pub fn frame(&self, index: usize) -> Option<&Handle<Image>> {
    self.frames.get(index)
  }

  /// Get frame duration by index
  pub fn frame_duration(&self, index: usize) -> f32 {
    self.frame_durations.get(index).copied().unwrap_or(0.0)
  }

  /// Get the loop mode
  pub fn loop_mode(&self) -> LoopMode {
    self.loop_mode
  }
}

/// Playback state for an animation
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PlaybackState {
  #[default]
  Playing,
  Paused,
  Stopped,
}

/// ECS component for playing animations on an entity
///
/// Attach this to any entity with a [`Renderable`](crate::core::ecs::Renderable).
/// The engine advances it each fixed step and puts the current frame on the
/// entity's `Renderable`.
#[derive(Component, Clone)]
pub struct Animator {
  animation: Animation,
  current_frame: usize,
  time_in_frame: f32,
  state: PlaybackState,
  speed: f32,
  forward: bool,
  loops_remaining: Option<u32>,
  just_finished: bool,
}

impl Animator {
  /// Create a new animator with the given animation
  pub fn new(animation: Animation) -> Self {
    let loops = match animation.loop_mode {
      LoopMode::Times(n) => Some(n),
      _ => None,
    };
    Animator {
      animation,
      current_frame: 0,
      time_in_frame: 0.0,
      state: PlaybackState::Playing,
      speed: 1.0,
      forward: true,
      loops_remaining: loops,
      just_finished: false,
    }
  }

  /// Set a new animation, resetting playback
  pub fn set_animation(&mut self, animation: Animation) {
    let loops = match animation.loop_mode {
      LoopMode::Times(n) => Some(n),
      _ => None,
    };
    self.animation = animation;
    self.current_frame = 0;
    self.time_in_frame = 0.0;
    self.forward = true;
    self.loops_remaining = loops;
    self.just_finished = false;
  }

  /// Play the animation
  pub fn play(&mut self) {
    self.state = PlaybackState::Playing;
  }

  /// Pause the animation
  pub fn pause(&mut self) {
    self.state = PlaybackState::Paused;
  }

  /// Stop and reset to first frame
  pub fn stop(&mut self) {
    self.state = PlaybackState::Stopped;
    self.current_frame = 0;
    self.time_in_frame = 0.0;
    self.forward = true;
  }

  /// Reset to first frame without changing playback state
  pub fn reset(&mut self) {
    self.current_frame = 0;
    self.time_in_frame = 0.0;
    self.forward = true;
  }

  /// Set playback speed (1.0 = normal, 2.0 = double speed). A speed below
  /// 0, or not a number, is 0 (paused); one above `1000` (infinity too)
  /// is `1000`
  pub fn set_speed(&mut self, speed: f32) {
    self.speed = if speed.is_nan() || speed < 0.0 {
      crate::warn_once!("Animator::set_speed: a speed of {speed} is 0");
      0.0
    } else if speed > MAX_ANIMATION_SPEED {
      crate::warn_once!("Animator::set_speed: a speed of {speed} is {MAX_ANIMATION_SPEED}");
      MAX_ANIMATION_SPEED
    } else {
      speed
    };
  }

  /// Get current playback speed
  pub fn speed(&self) -> f32 {
    self.speed
  }

  /// Check if currently playing
  pub fn is_playing(&self) -> bool {
    self.state == PlaybackState::Playing
  }

  /// Check if animation just finished (one-shot or limited loops)
  ///
  /// This flag is set for one update (one fixed step for engine-driven
  /// animators) when the animation completes.
  pub fn just_finished(&self) -> bool {
    self.just_finished
  }

  /// Get the current frame's sprite handle
  pub fn current_sprite(&self) -> Option<&Handle<Image>> {
    self.animation.frame(self.current_frame)
  }

  /// Get current frame index
  pub fn current_frame_index(&self) -> usize {
    self.current_frame
  }

  /// Get the animation name
  pub fn animation_name(&self) -> &str {
    self.animation.name()
  }

  /// Update the animation (called by the engine each fixed step). A `dt`
  /// that is negative or not finite advances nothing; however long `dt`
  /// is, one update's work is bounded by the frame count
  pub fn update(&mut self, dt: f32) {
    self.just_finished = false;

    if self.state != PlaybackState::Playing {
      return;
    }

    if self.animation.frames.is_empty() {
      return;
    }

    let advance = dt * self.speed;
    if dt.is_nan() || dt < 0.0 || !advance.is_finite() {
      crate::warn_once!("Animator::update: a dt of {dt} s advances nothing");
      return;
    }
    self.time_in_frame += advance;
    self.take_whole_passes();

    loop {
      let duration = self.animation.frame_duration(self.current_frame);
      if self.time_in_frame < duration * (1.0 - STEP_TOLERANCE) {
        break;
      }
      self.time_in_frame = (self.time_in_frame - duration).max(0.0);

      if !self.advance_frame() {
        self.just_finished = true;
        self.state = PlaybackState::Stopped;
        break;
      }
    }
  }

  /// Takes the whole passes of the animation out of the time, so the
  /// frames left to step through are fewer than a pass: a pass of time
  /// ends on the frame it started on, the loops left of a `Times` aside
  fn take_whole_passes(&mut self) {
    let durations = &self.animation.frame_durations;
    let pass = match self.animation.loop_mode {
      LoopMode::Once => return,
      LoopMode::Loop | LoopMode::Times(_) => self.animation.duration(),
      // Forward over every frame, then back over the inner ones
      LoopMode::PingPong => match durations.len() {
        0..=2 => self.animation.duration(),
        n => self.animation.duration() + durations[1..n - 1].iter().sum::<f32>(),
      },
    };
    if pass <= 0.0 {
      return;
    }
    let (time, pass) = (f64::from(self.time_in_frame), f64::from(pass));
    let mut whole = (time / pass).floor();
    let mut rest = time - whole * pass;
    // A rest within the tolerance of a pass is a pass (as in the frame loop)
    if pass - rest <= pass * f64::from(STEP_TOLERANCE) {
      whole += 1.0;
      rest = 0.0;
    }
    if whole < 1.0 {
      return;
    }
    if let LoopMode::Times(_) = self.animation.loop_mode {
      // Each pass ends a loop; the last loop is stepped through
      let remaining = self.loops_remaining.unwrap_or(1);
      let passes = whole.min(f64::from(remaining.saturating_sub(1)));
      self.loops_remaining = Some(remaining - passes as u32);
      if passes < whole {
        rest = time - passes * pass;
      }
    }
    self.time_in_frame = (rest as f32).max(0.0);
  }

  fn advance_frame(&mut self) -> bool {
    let frame_count = self.animation.frames.len();

    match self.animation.loop_mode {
      LoopMode::Once => {
        if self.current_frame + 1 >= frame_count {
          false
        } else {
          self.current_frame += 1;
          true
        }
      }
      LoopMode::Loop => {
        self.current_frame = (self.current_frame + 1) % frame_count;
        true
      }
      LoopMode::PingPong => {
        if self.forward {
          if self.current_frame + 1 >= frame_count {
            self.forward = false;
            self.current_frame = frame_count.saturating_sub(2);
          } else {
            self.current_frame += 1;
          }
        } else if self.current_frame == 0 {
          self.forward = true;
          self.current_frame = 1.min(frame_count - 1);
        } else {
          self.current_frame -= 1;
        }
        true
      }
      LoopMode::Times(_) => {
        if self.current_frame + 1 >= frame_count {
          match &mut self.loops_remaining {
            Some(n) if *n > 1 => {
              *n -= 1;
              self.current_frame = 0;
              true
            }
            _ => false,
          }
        } else {
          self.current_frame += 1;
          true
        }
      }
    }
  }
}

/// A named reference to an animation state
pub type AnimationId = &'static str;

/// State machine for complex character animations
///
/// Use when you have multiple animation states (idle, walk, run, jump, attack)
/// that need to transition between each other.
#[derive(Component, Clone, Default)]
pub struct AnimationController {
  animations: HashMap<AnimationId, Animation>,
  current_state: Option<AnimationId>,
  animator: Option<Animator>,
  pending_transition: Option<AnimationId>,
}

impl AnimationController {
  /// Create a new empty animation controller
  pub fn new() -> Self {
    AnimationController {
      animations: HashMap::new(),
      current_state: None,
      animator: None,
      pending_transition: None,
    }
  }

  /// Add an animation to the controller
  pub fn add_animation(&mut self, id: AnimationId, animation: Animation) {
    self.animations.insert(id, animation);
  }

  /// Set the current animation state
  ///
  /// If already in this state, does nothing (preserves current frame).
  /// To force restart, call `reset()` first.
  pub fn set_state(&mut self, state: AnimationId) {
    if self.current_state == Some(state) {
      return;
    }

    self.pending_transition = None;

    if let Some(anim) = self.animations.get(state).cloned() {
      self.current_state = Some(state);
      self.animator = Some(Animator::new(anim));
    }
  }

  /// Transition to a state after the current animation finishes
  ///
  /// Useful for attack -> idle, jump -> fall transitions
  pub fn transition_after_finish(&mut self, state: AnimationId) {
    self.pending_transition = Some(state);
  }

  /// Get current state name
  pub fn current_state(&self) -> Option<AnimationId> {
    self.current_state
  }

  /// Check if the current animation just finished
  pub fn just_finished(&self) -> bool {
    self.animator.as_ref().is_some_and(|a| a.just_finished())
  }

  /// Get current sprite handle
  pub fn current_sprite(&self) -> Option<&Handle<Image>> {
    self.animator.as_ref().and_then(|a| a.current_sprite())
  }

  /// Reset current animation to start
  pub fn reset(&mut self) {
    if let Some(animator) = &mut self.animator {
      animator.reset();
    }
  }

  /// Pause animation
  pub fn pause(&mut self) {
    if let Some(animator) = &mut self.animator {
      animator.pause();
    }
  }

  /// Resume animation
  pub fn play(&mut self) {
    if let Some(animator) = &mut self.animator {
      animator.play();
    }
  }

  /// Set playback speed
  pub fn set_speed(&mut self, speed: f32) {
    if let Some(animator) = &mut self.animator {
      animator.set_speed(speed);
    }
  }

  /// Update the controller (called by the engine each fixed step)
  pub fn update(&mut self, dt: f32) {
    if let Some(animator) = &mut self.animator {
      animator.update(dt);

      if animator.just_finished()
        && let Some(next_state) = self.pending_transition.take()
      {
        self.set_state(next_state);
      }
    }
  }
}

/// Animation controller with validated state transitions.
///
/// Combines [`StateMachine`] validation with [`AnimationController`] playback.
/// Use this when you need to enforce rules about which animation states can
/// transition to which others (e.g., fighting games where attack recovery
/// must return to idle before another attack).
///
/// For simpler cases where any animation can transition to any other,
/// use [`AnimationController`] directly.
///
/// # Example
///
/// ```ignore
/// use ryo2d::prelude::*;
///
/// let mut anim = ValidatedAnimator::new(idle_anim, "idle")
///     .with_animation(walk_anim, "walk")
///     .with_animation(attack_anim, "attack")
///     .with_animation(hurt_anim, "hurt")
///     // Define allowed transitions
///     .with_transition("idle", "walk")
///     .with_transition("walk", "idle")
///     .with_transition("idle", "attack")
///     .with_transition("walk", "attack")
///     .with_transition("attack", "idle")
///     // Hurt can be entered from any state
///     .with_transition_from_any("hurt");
///
/// // In game logic
/// if input.attack_pressed {
///     anim.set_animation("attack");  // Only works from idle/walk
/// }
///
/// if took_damage {
///     anim.set_animation("hurt");  // Always allowed
/// }
/// ```
#[derive(Component, Clone)]
pub struct ValidatedAnimator {
  fsm: StateMachine<AnimationId>,
  controller: AnimationController,
}

impl ValidatedAnimator {
  /// Create a new validated animator with an initial animation.
  pub fn new(initial_anim: Animation, initial_id: AnimationId) -> Self {
    let mut controller = AnimationController::new();
    controller.add_animation(initial_id, initial_anim);
    controller.set_state(initial_id);

    Self {
      fsm: StateMachine::new(initial_id),
      controller,
    }
  }

  /// Add an animation to the controller.
  pub fn with_animation(mut self, anim: Animation, id: AnimationId) -> Self {
    self.controller.add_animation(id, anim);
    self
  }

  /// Allow a transition from one animation state to another.
  pub fn with_transition(mut self, from: AnimationId, to: AnimationId) -> Self {
    self.fsm = self.fsm.with_transition(from, to);
    self
  }

  /// Allow bidirectional transitions between two animation states.
  pub fn with_bidirectional(mut self, a: AnimationId, b: AnimationId) -> Self {
    self.fsm = self.fsm.with_bidirectional(a, b);
    self
  }

  /// Allow a state to be entered from any other state.
  ///
  /// Useful for states like "hurt" or "death" that can interrupt anything.
  pub fn with_transition_from_any(mut self, to: AnimationId) -> Self {
    self.fsm = self.fsm.with_transition_from_any(to);
    self
  }

  /// Attempt to transition to a new animation state.
  ///
  /// Returns `true` if the transition was allowed and executed,
  /// `false` if the transition is not permitted by the defined rules.
  pub fn set_animation(&mut self, id: AnimationId) -> bool {
    if self.fsm.transition_to(id).is_ok() {
      self.controller.set_state(id);
      true
    } else {
      false
    }
  }

  /// Force a transition to an animation state, bypassing validation.
  ///
  /// Useful for reset/respawn scenarios where normal rules don't apply.
  pub fn force_animation(&mut self, id: AnimationId) {
    let _ = self.fsm.force_transition(id);
    self.controller.set_state(id);
  }

  /// Queue a transition to occur when the current animation finishes.
  ///
  /// Returns `true` if the transition is allowed, `false` otherwise.
  /// The actual state change happens when the animation completes.
  pub fn transition_after_finish(&mut self, id: AnimationId) -> bool {
    if self.fsm.can_transition_to(&id) {
      self.controller.transition_after_finish(id);
      true
    } else {
      false
    }
  }

  /// Get the current animation state.
  pub fn current(&self) -> AnimationId {
    self.fsm.current()
  }

  /// Get the current sprite handle for rendering.
  pub fn current_sprite(&self) -> Option<&Handle<Image>> {
    self.controller.current_sprite()
  }

  /// Check if the FSM just entered the current state this frame.
  pub fn just_entered(&self) -> bool {
    self.fsm.just_entered
  }

  /// Check if the current animation just finished this frame.
  pub fn just_finished(&self) -> bool {
    self.controller.just_finished()
  }

  /// Check if a transition to a state is allowed.
  pub fn can_transition_to(&self, id: AnimationId) -> bool {
    self.fsm.can_transition_to(&id)
  }

  /// Get time spent in the current animation state (seconds).
  pub fn time_in_state(&self) -> f32 {
    self.fsm.time_in_state()
  }

  /// Pause the animation playback.
  pub fn pause(&mut self) {
    self.controller.pause();
  }

  /// Resume the animation playback.
  pub fn play(&mut self) {
    self.controller.play();
  }

  /// Set playback speed (1.0 = normal, 2.0 = double speed).
  pub fn set_speed(&mut self, speed: f32) {
    self.controller.set_speed(speed);
  }

  /// Reset the current animation to its first frame.
  pub fn reset(&mut self) {
    self.controller.reset();
  }

  /// Advance the animator by `dt`. The engine calls this once per fixed
  /// step for a `ValidatedAnimator` on an entity (and shows its frame on the
  /// entity's `Renderable`); call it yourself only for one you keep outside
  /// the world.
  pub fn update(&mut self, dt: f32) {
    self.fsm.update(dt);

    // Check if controller will transition after finish
    let prev_state = self.controller.current_state();
    self.controller.update(dt);
    let new_state = self.controller.current_state();

    // Sync FSM if controller transitioned (from transition_after_finish)
    if prev_state != new_state
      && let Some(new_id) = new_state
    {
      let _ = self.fsm.force_transition(new_id);
    }
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  fn mock_sprite_handle() -> Handle<Image> {
    crate::core::asset::Assets::<Image>::new().add(Image::solid_rect(1, 1, 255, 0, 0, 255))
  }

  fn frames(n: usize) -> Vec<Handle<Image>> {
    (0..n).map(|_| mock_sprite_handle()).collect()
  }

  #[test]
  fn a_zero_frame_duration_does_not_hang() {
    let mut animator = Animator::new(Animation::new("z", frames(3), 0.0));
    animator.update(1.0);
    assert!(animator.current_frame_index() < 3);
  }

  #[test]
  fn an_infinite_speed_does_not_hang() {
    let mut animator = Animator::new(Animation::new("s", frames(3), 0.1));
    animator.set_speed(f32::INFINITY);
    assert_eq!(animator.speed(), MAX_ANIMATION_SPEED);
    animator.update(0.016);
    assert!(animator.current_frame_index() < 3);
  }

  #[test]
  fn a_speed_that_is_not_a_number_pauses() {
    let mut animator = Animator::new(Animation::new("n", frames(3), 0.1));
    animator.set_speed(f32::NAN);
    assert_eq!(animator.speed(), 0.0);
  }

  #[test]
  fn a_billion_seconds_takes_bounded_work() {
    // 1e9 s of 0.25 s frames is 4e9 steps: a loop over them would take seconds
    let mut animator = Animator::new(Animation::new("b", frames(3), 0.25));
    let started = std::time::Instant::now();
    animator.update(1.0e9);
    assert!(started.elapsed() < std::time::Duration::from_secs(1));
    // 4e9 steps from frame 0 of 3 lands on frame 1
    assert_eq!(animator.current_frame_index(), 1);
  }

  #[test]
  fn time_that_is_not_a_number_or_runs_backwards_advances_nothing() {
    let mut animator = Animator::new(Animation::new("t", frames(3), 0.1));
    for dt in [f32::NAN, f32::INFINITY, -1.0] {
      animator.update(dt);
      assert_eq!(animator.current_frame_index(), 0, "{dt}");
    }
    animator.update(0.1);
    assert_eq!(animator.current_frame_index(), 1);
  }

  /// What can be seen of `animator`: its frame, the loops left, whether it
  /// plays, and the frames the next `2 * frame_count` steps of `step` show
  fn seen(mut animator: Animator, step: f32) -> (usize, Option<u32>, bool, Vec<usize>) {
    let now = (
      animator.current_frame_index(),
      animator.loops_remaining,
      animator.is_playing(),
    );
    let next = (0..2 * animator.animation.frame_count())
      .map(|_| {
        animator.update(step);
        animator.current_frame_index()
      })
      .collect();
    (now.0, now.1, now.2, next)
  }

  /// One update by `steps * step` leaves `animation` as `steps` updates of
  /// `step` do, and finishes it if they finish it
  fn one_big_update_equals_single_steps(animation: Animation, step: f32, steps: u32) {
    let mut big = Animator::new(animation.clone());
    big.update(step * steps as f32);
    let mut stepped = Animator::new(animation);
    let mut finished = false;
    for _ in 0..steps {
      stepped.update(step);
      finished |= stepped.just_finished();
    }
    assert_eq!(big.just_finished(), finished, "{steps} steps of {step} s");
    assert_eq!(
      seen(big, step),
      seen(stepped, step),
      "{steps} steps of {step} s"
    );
  }

  #[test]
  fn a_long_update_of_a_counted_loop_equals_its_single_steps() {
    let three = Animation::new("t", frames(2), 0.1).with_loop_mode(LoopMode::Times(3));
    one_big_update_equals_single_steps(three, 0.1, 100);
    let two = Animation::new("t", frames(2), 0.1).with_loop_mode(LoopMode::Times(2));
    one_big_update_equals_single_steps(two.clone(), 0.1, 2);
    let mut after_two = Animator::new(two);
    after_two.update(0.2);
    assert!(after_two.is_playing());
    assert_eq!(after_two.current_frame_index(), 0);
  }

  #[test]
  fn a_long_update_of_a_ping_pong_equals_its_single_steps() {
    let ping = Animation::new("p", frames(3), 0.1).with_loop_mode(LoopMode::PingPong);
    one_big_update_equals_single_steps(ping.clone(), 0.1, 5);
    one_big_update_equals_single_steps(ping, 0.1, 1000);
  }

  #[test]
  fn durations_of_another_length_are_fitted_to_the_frames() {
    let short = Animation::with_frame_durations("m", frames(3), vec![0.5]);
    assert_eq!(short.duration(), 1.5);
    let long = Animation::with_frame_durations("m", frames(1), vec![0.5, 9.0]);
    assert_eq!(long.duration(), 0.5);
  }

  #[test]
  fn animation_creation() {
    let frames = vec![mock_sprite_handle(), mock_sprite_handle()];
    let anim = Animation::new("test", frames, 0.1);
    assert_eq!(anim.name(), "test");
    assert_eq!(anim.frame_count(), 2);
    assert_eq!(anim.duration(), 0.2);
  }

  #[test]
  fn animator_advances_frames() {
    let frames = vec![
      mock_sprite_handle(),
      mock_sprite_handle(),
      mock_sprite_handle(),
    ];
    let anim = Animation::new("test", frames, 0.1);
    let mut animator = Animator::new(anim);

    assert_eq!(animator.current_frame_index(), 0);
    animator.update(0.1);
    assert_eq!(animator.current_frame_index(), 1);
    animator.update(0.1);
    assert_eq!(animator.current_frame_index(), 2);
    animator.update(0.1);
    assert_eq!(animator.current_frame_index(), 0); // Looped
  }

  #[test]
  fn animator_once_stops() {
    let frames = vec![mock_sprite_handle(), mock_sprite_handle()];
    let anim = Animation::new("test", frames, 0.1).with_loop_mode(LoopMode::Once);
    let mut animator = Animator::new(anim);

    animator.update(0.1);
    assert_eq!(animator.current_frame_index(), 1);
    assert!(!animator.just_finished());

    animator.update(0.1);
    assert!(animator.just_finished());
    assert_eq!(animator.state, PlaybackState::Stopped);
  }

  #[test]
  fn controller_state_changes() {
    let mut controller = AnimationController::new();
    controller.add_animation(
      "idle",
      Animation::new("idle", vec![mock_sprite_handle()], 1.0),
    );
    controller.add_animation(
      "walk",
      Animation::new("walk", vec![mock_sprite_handle()], 1.0),
    );

    controller.set_state("idle");
    assert_eq!(controller.current_state(), Some("idle"));

    controller.set_state("walk");
    assert_eq!(controller.current_state(), Some("walk"));
  }

  #[test]
  fn animation_builder() {
    let frames = vec![mock_sprite_handle(), mock_sprite_handle()];
    let anim = Animation::new("test", frames, 0.5).with_loop_mode(LoopMode::PingPong);

    assert_eq!(anim.name(), "test");
    assert!(matches!(anim.loop_mode, LoopMode::PingPong));
  }

  #[test]
  fn animator_pause_play() {
    let frames = vec![mock_sprite_handle(), mock_sprite_handle()];
    let anim = Animation::new("test", frames, 0.1);
    let mut animator = Animator::new(anim);

    animator.update(0.05);
    assert!(animator.is_playing());

    animator.pause();
    let frame_before = animator.current_frame_index();
    animator.update(0.5); // Time shouldn't advance when paused
    assert_eq!(animator.current_frame_index(), frame_before);

    animator.play();
    assert!(animator.is_playing());
  }

  #[test]
  fn animator_speed_control() {
    let frames = vec![mock_sprite_handle(), mock_sprite_handle()];
    let anim = Animation::new("test", frames, 1.0);
    let mut animator = Animator::new(anim);

    animator.set_speed(2.0);
    assert_eq!(animator.speed(), 2.0);

    animator.update(0.5); // Effective time: 0.5 * 2.0 = 1.0
    assert_eq!(animator.current_frame_index(), 1);
  }

  #[test]
  fn animator_reset() {
    let frames = vec![
      mock_sprite_handle(),
      mock_sprite_handle(),
      mock_sprite_handle(),
    ];
    let anim = Animation::new("test", frames, 0.1);
    let mut animator = Animator::new(anim);

    animator.update(0.25); // Advance past frame 0
    assert_ne!(animator.current_frame_index(), 0);

    animator.reset();
    assert_eq!(animator.current_frame_index(), 0);
  }

  #[test]
  fn loop_mode_pingpong() {
    let frames = vec![
      mock_sprite_handle(),
      mock_sprite_handle(),
      mock_sprite_handle(),
    ];
    let anim = Animation::new("test", frames, 0.1).with_loop_mode(LoopMode::PingPong);
    let mut animator = Animator::new(anim);

    // Forward: 0 -> 1 -> 2
    animator.update(0.1);
    assert_eq!(animator.current_frame_index(), 1);
    animator.update(0.1);
    assert_eq!(animator.current_frame_index(), 2);

    // Reverse: 2 -> 1 -> 0
    animator.update(0.1);
    assert_eq!(animator.current_frame_index(), 1);
    animator.update(0.1);
    assert_eq!(animator.current_frame_index(), 0);

    // Forward again
    animator.update(0.1);
    assert_eq!(animator.current_frame_index(), 1);
  }

  #[test]
  fn loop_mode_times() {
    let frames = vec![mock_sprite_handle(), mock_sprite_handle()];
    let anim = Animation::new("test", frames, 0.1).with_loop_mode(LoopMode::Times(2));
    let mut animator = Animator::new(anim);

    // First loop
    animator.update(0.1);
    assert_eq!(animator.current_frame_index(), 1);
    animator.update(0.1);
    assert_eq!(animator.current_frame_index(), 0); // Loop back

    // Second loop
    animator.update(0.1);
    assert_eq!(animator.current_frame_index(), 1);
    animator.update(0.1);
    assert!(animator.just_finished()); // Should stop after 2 loops
  }

  #[test]
  fn controller_default() {
    let controller = AnimationController::default();
    assert_eq!(controller.current_state(), None);
  }

  #[test]
  fn controller_clone() {
    let mut controller = AnimationController::new();
    controller.add_animation(
      "idle",
      Animation::new("idle", vec![mock_sprite_handle()], 1.0),
    );
    controller.set_state("idle");

    let cloned = controller.clone();
    assert_eq!(cloned.current_state(), Some("idle"));
  }

  #[test]
  fn validated_animator_allows_valid_transitions() {
    let idle = Animation::new("idle", vec![mock_sprite_handle()], 1.0);
    let walk = Animation::new("walk", vec![mock_sprite_handle()], 1.0);

    let mut anim = ValidatedAnimator::new(idle, "idle")
      .with_animation(walk, "walk")
      .with_transition("idle", "walk")
      .with_transition("walk", "idle");

    assert_eq!(anim.current(), "idle");
    assert!(anim.set_animation("walk"));
    assert_eq!(anim.current(), "walk");
    assert!(anim.set_animation("idle"));
    assert_eq!(anim.current(), "idle");
  }

  #[test]
  fn validated_animator_blocks_invalid_transitions() {
    let idle = Animation::new("idle", vec![mock_sprite_handle()], 1.0);
    let walk = Animation::new("walk", vec![mock_sprite_handle()], 1.0);
    let attack = Animation::new("attack", vec![mock_sprite_handle()], 1.0);

    let mut anim = ValidatedAnimator::new(idle, "idle")
      .with_animation(walk, "walk")
      .with_animation(attack, "attack")
      .with_transition("idle", "walk")
      .with_transition("idle", "attack")
      .with_transition("attack", "idle"); // attack must return to idle

    // Go to attack
    assert!(anim.set_animation("attack"));
    assert_eq!(anim.current(), "attack");

    // Can't go attack -> walk (not allowed)
    assert!(!anim.set_animation("walk"));
    assert_eq!(anim.current(), "attack"); // Still in attack

    // Can go attack -> idle
    assert!(anim.set_animation("idle"));
    assert_eq!(anim.current(), "idle");
  }

  #[test]
  fn validated_animator_transition_from_any() {
    let idle = Animation::new("idle", vec![mock_sprite_handle()], 1.0);
    let walk = Animation::new("walk", vec![mock_sprite_handle()], 1.0);
    let hurt = Animation::new("hurt", vec![mock_sprite_handle()], 1.0);

    let mut anim = ValidatedAnimator::new(idle, "idle")
      .with_animation(walk, "walk")
      .with_animation(hurt, "hurt")
      .with_transition("idle", "walk")
      .with_transition_from_any("hurt"); // hurt from anywhere

    // Start walking
    anim.set_animation("walk");
    assert_eq!(anim.current(), "walk");

    // Can be hurt from walk (no explicit walk->hurt transition needed)
    assert!(anim.set_animation("hurt"));
    assert_eq!(anim.current(), "hurt");
  }

  #[test]
  fn validated_animator_force_bypasses_rules() {
    let idle = Animation::new("idle", vec![mock_sprite_handle()], 1.0);
    let walk = Animation::new("walk", vec![mock_sprite_handle()], 1.0);

    let mut anim = ValidatedAnimator::new(idle, "idle").with_animation(walk, "walk");
    // No transitions defined

    // Normal transition fails
    assert!(!anim.set_animation("walk"));
    assert_eq!(anim.current(), "idle");

    // Force works
    anim.force_animation("walk");
    assert_eq!(anim.current(), "walk");
  }

  #[test]
  fn validated_animator_can_transition_to() {
    let idle = Animation::new("idle", vec![mock_sprite_handle()], 1.0);
    let walk = Animation::new("walk", vec![mock_sprite_handle()], 1.0);
    let run = Animation::new("run", vec![mock_sprite_handle()], 1.0);

    let anim = ValidatedAnimator::new(idle, "idle")
      .with_animation(walk, "walk")
      .with_animation(run, "run")
      .with_transition("idle", "walk");

    assert!(anim.can_transition_to("walk"));
    assert!(!anim.can_transition_to("run"));
    assert!(!anim.can_transition_to("idle")); // Already in idle
  }
}
