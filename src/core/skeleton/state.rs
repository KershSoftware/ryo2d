//! The animation state: tracks of entries, each track with a current entry
//! (mixing from the entries it replaced) and a queue, applied from the
//! lowest track up. The module notes give every rule.

use std::collections::VecDeque;
use std::sync::Arc;

use super::animation::{
  EMPTY_NAME, SkeletonClip, SkeletonEventValues, SkeletonTimeline, deform_width,
};
use super::apply::{
  CrossedKey, DeformStep, Layer, MAX_LOOPS, Misfit, MixDirection, SkeletonMixBlend, apply_deform,
  apply_layer, events_crossed,
};
use super::attachment::SkeletonAttachment;
use super::data::{AnimationCatalogue, SkeletonData, SlotId};
use super::pose::Pose;
use crate::core::ecs::Component;

/// The most entries a track holds in its chain: its current entry and the
/// fifteen it is mixing from. Past it the oldest ends. A chain fills only
/// when a new entry joins every few steps: with one every step at 60 Hz
/// the oldest then weighs under 1% for mixes up to half a second (about
/// 11% at a second), so little shows. The cap bounds a step's work, and a
/// chain whose mixes cannot finish (a stopped clock)
const MAX_CHAIN: usize = 16;

/// The most calls kept until the data lands: room for a `set_empty`, a
/// `set_animation` and two queued entries on every track
const MAX_KEPT: usize = 4 * SkeletonAnimation::MAX_TRACKS;

/// The most track events from calls kept until the next step
const MAX_TOLD: usize = 1024;

/// The most spare sets of per-timeline buffers a state keeps
const MAX_SPARE: usize = 16;

/// The most entries a track's queue holds. Past it `add_animation` is
/// refused, with one warning: a game that queues every step cannot grow
/// the queue without bound
const MAX_QUEUE: usize = 64;

/// The most names a state remembers having warned about. Past it, a name
/// the data lacks is ignored without a warning
const MAX_WARNED: usize = 64;

/// A track entry's handle, from [`SkeletonAnimation::set_animation`] and
/// [`SkeletonAnimation::add_animation`]. It finds the entry until the entry
/// is gone (its [`SkeletonTrackEventKind::Dispose`]).
///
/// It is unique within its own [`SkeletonAnimation`] only: every skeleton
/// numbers its entries from the same start, so two skeletons' handles can
/// be equal. To find an entry's
/// [`SkeletonTrackEvent`](super::SkeletonTrackEvent)s, match the event's
/// `entity` as well as its `entry`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct SkeletonTrackEntryId(u32);

/// What happened to a track entry
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SkeletonTrackEventKind {
  /// It became its track's current entry
  Start,
  /// Another entry replaced it as current; it may still be mixing out
  Interrupt,
  /// It will never be applied again: cleared, or replaced and its mix-out
  /// over
  End,
  /// It passed its duration while current: each loop when looping, once
  /// otherwise
  Complete,
  /// It is gone, and its handle no longer finds it. It comes after the
  /// entry's `End`, or alone for an entry that never started: one queued
  /// and dropped, or one from a call made before the skeleton's data
  /// landed, which a later call on its track dropped or whose name the data
  /// turned out to lack
  Dispose,
}

/// One animation on a track. Change its public fields through
/// [`SkeletonAnimation::entry_mut`]
#[derive(Debug, Clone)]
pub struct SkeletonTrackEntry {
  /// Multiplies the time the entry advances by (1). Use `reverse` to play
  /// backward: a negative or non-finite speed holds the entry still
  pub speed: f32,
  /// How much the entry applies over what is under it, 0 to 1 (1). On track
  /// 0 that is the setup pose; on a higher track, the tracks below
  pub alpha: f32,
  /// Seconds the entry takes to mix in from the entry it replaces: the
  /// data's mix for the pair, or its default mix, until changed
  pub mix_duration: f32,
  /// Replace (the default) moves the pose toward the animation; add adds
  /// the animation's change from the setup pose
  pub mix_blend: SkeletonMixBlend,
  /// While the entry is mixing out, its events fire until the mix of the
  /// entry replacing it reaches this fraction (0: none fire once replaced)
  pub event_threshold: f32,
  /// Plays the animation backward, from its end
  pub reverse: bool,
  /// While this entry mixes in, the entry it replaced holds its time
  /// instead of playing on
  pub hold_previous: bool,
  /// Whether the animation repeats; otherwise it holds its last frame
  pub looping: bool,
  /// For a queued entry: seconds of the previous entry's time after which
  /// it starts (on an empty track, seconds from the call)
  pub delay: f32,
  /// Seconds into the animation at which the entry starts (0): its first
  /// pose is the animation there, and its time moves on from there. The
  /// event keys at or before a start past 0 do not fire, as if they had
  /// passed; at 0 a key at 0 fires as the entry starts. Past the
  /// animation's end, a looping entry's start wraps round, and any other
  /// entry holds its last frame, complete, with no
  /// [`Complete`](SkeletonTrackEventKind::Complete) sent. A `reverse` entry's start
  /// is measured back from the animation's end. A negative or non-finite
  /// start counts as 0, with one warning per skeleton. It is read when the
  /// entry takes its first step, so set it before then (as the entry is
  /// set or queued, while it waits in the queue, or while it is kept until
  /// the data lands): setting it after that step does nothing. To restore
  /// a saved time, give it what [`track_time`](Self::track_time) gave;
  /// after a restore, read [`is_complete`](Self::is_complete) once the
  /// entry has stepped, since an entry restored at or past its end sends
  /// no `Complete`
  pub start: f32,
  id: SkeletonTrackEntryId,
  name: Arc<str>,
  /// The animation's index in the data; `None` for the empty animation (or
  /// before the data lands)
  animation: Option<usize>,
  duration: f32,
  empty: bool,
  /// Its start plus the seconds since it started, times its speed: the
  /// animation's unwrapped time. Read it through `time`: before the first
  /// step it is still 0, whatever the start
  track_time: f32,
  /// Whether it has advanced once: its first step puts it at its start,
  /// and that step's events span from there (from before 0 at a start of
  /// 0)
  advanced: bool,
  /// Whether it has been applied once
  applied: bool,
  /// Seconds since it started mixing in (not scaled by its speed)
  mix_time: f32,
  /// The track time at which another entry replaced it
  out_at: Option<f32>,
  /// Seconds a queued head on an empty track has waited
  waited: f32,
  /// The mix duration is still to come from the data (made before the data
  /// landed, or not yet placed on a track)
  mix_from_data: bool,
  /// Per timeline: the timeline of the entry replacing it that keys all the
  /// same properties (value timelines only)
  cover: Vec<Option<usize>>,
  covered: bool,
  /// Per timeline: the factor on its alpha while it mixes out
  fades: Vec<f32>,
  /// Per timeline: the turn each rotate timeline blended by last step,
  /// while the entry remembers it (in a mix, or applied at less than full
  /// strength)
  turns: Vec<f32>,
  // This step: the track time at the step's start (or at its start within
  // the step), that start as a fraction of the step, the track time one
  // whole step advances it by, and where its event span starts
  step_origin: f32,
  step_start: f32,
  step_rate: f32,
  span_start: f32,
}

impl SkeletonTrackEntry {
  /// The animation's name (`<empty>` for an entry from
  /// [`SkeletonAnimation::set_empty`])
  pub fn animation(&self) -> &str {
    &self.name
  }

  /// How far into its animation the entry is, in seconds, counting every
  /// loop: where it started (its `start`) plus the seconds since, times its
  /// speed. Before its first step it is where the entry will start: its
  /// `start`, wrapped or held within the animation once the skeleton's
  /// data is known
  pub fn track_time(&self) -> f32 {
    self.time()
  }

  /// Whether the entry's time has reached its animation's end at least
  /// once. An entry that has not started (queued, or kept until the data
  /// lands) has not. This reads the entry's time alone, so it also turns
  /// true for an entry that passes its end while mixing out, which sends no
  /// [`SkeletonTrackEventKind::Complete`]
  pub fn is_complete(&self) -> bool {
    self.advanced && self.track_time >= self.duration
  }

  fn new(id: SkeletonTrackEntryId, name: Arc<str>, looping: bool) -> Self {
    Self {
      speed: 1.0,
      alpha: 1.0,
      mix_duration: 0.0,
      mix_blend: SkeletonMixBlend::Replace,
      event_threshold: 0.0,
      reverse: false,
      hold_previous: false,
      looping,
      delay: 0.0,
      start: 0.0,
      id,
      name,
      animation: None,
      duration: 0.0,
      empty: false,
      track_time: 0.0,
      advanced: false,
      applied: false,
      mix_time: 0.0,
      out_at: None,
      waited: 0.0,
      mix_from_data: true,
      cover: Vec::new(),
      covered: false,
      fades: Vec::new(),
      turns: Vec::new(),
      step_origin: 0.0,
      step_start: 0.0,
      step_rate: 0.0,
      span_start: -1.0,
    }
  }

  /// Its track time: as its steps left it, or, before its first step,
  /// where it will start
  fn time(&self) -> f32 {
    if self.advanced {
      self.track_time
    } else {
      self.origin()
    }
  }

  /// The track time its first step starts from: its `start` (0 if negative
  /// or not finite), wrapped into the animation when looping and held at
  /// the animation's end otherwise. An entry kept until the data lands has
  /// no duration to wrap by yet, and gives its start as it is
  fn origin(&self) -> f32 {
    let start = non_negative(self.start);
    let duration = self.duration;
    if self.animation.is_none() && !self.empty {
      start
    } else if duration <= 0.0 {
      0.0
    } else if self.looping {
      start.rem_euclid(duration)
    } else {
      start.min(duration)
    }
  }

  /// Puts the entry at its start, for its first step. The step's event
  /// span begins before 0 at a start of 0, so that a key at 0 fires, and at
  /// the start otherwise, so that the keys at or before it do not: a start
  /// of whole loops wraps to 0 with the key at 0 passed. A start that is
  /// negative or not finite warns, once a skeleton (`warned`)
  fn begin(&mut self, warned: &mut bool) {
    if !(self.start.is_finite() && self.start >= 0.0) && !*warned {
      *warned = true;
      log::warn!(
        "skeleton animation {:?} has a start of {}, which is negative or not finite; it starts at 0",
        self.name,
        self.start
      );
    }
    let origin = self.origin();
    self.track_time = origin;
    self.span_start = if non_negative(self.start) > 0.0 {
      origin
    } else {
      -1.0
    };
  }

  /// The animation's time this step: wrapped when looping, held at the end
  /// otherwise, and mirrored when reversed
  fn animation_time(&self) -> f32 {
    let duration = self.duration;
    let track_time = self.time();
    let time = if duration <= 0.0 {
      0.0
    } else if self.looping {
      track_time.rem_euclid(duration)
    } else {
      track_time.min(duration)
    };
    if self.reverse { duration - time } else { time }
  }

  /// The track time at which its animation next ends: its duration, or for
  /// a looping entry the end of the loop it is in
  fn next_end(&self) -> f32 {
    let duration = self.duration;
    if self.looping && duration > 0.0 {
      finite_time(((self.time() / duration).floor() + 1.0) * duration)
    } else {
      duration
    }
  }

  fn speed(&self) -> f32 {
    non_negative(self.speed)
  }

  fn mix_duration(&self) -> f32 {
    non_negative(self.mix_duration)
  }

  fn alpha(&self) -> f32 {
    unit(self.alpha)
  }

  /// How far it has mixed in, 0 to 1 (1 with no mix)
  fn mix_fraction(&self) -> f32 {
    let duration = self.mix_duration();
    if duration <= 0.0 {
      1.0
    } else {
      (self.mix_time / duration).min(1.0)
    }
  }

  fn mix_done(&self) -> bool {
    self.mix_time >= self.mix_duration()
  }

  /// Forgets what it knew of the data's timelines and of its mix's turns
  fn forget_timelines(&mut self) {
    self.covered = false;
    self.cover.clear();
    self.fades.clear();
    self.turns.clear();
  }
}

/// An event key crossed in a step
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct FiredEvent {
  pub(crate) track: usize,
  pub(crate) animation: Arc<str>,
  /// Index into [`SkeletonData::events`]
  pub(crate) event: usize,
  pub(crate) values: SkeletonEventValues,
  /// The key's time in its animation
  pub(crate) time: f32,
  /// When in the step it was crossed, 0 to 1, for ordering
  moment: f32,
}

/// Something that happened to a track entry in a step
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct FiredTrackEvent {
  pub(crate) track: usize,
  pub(crate) entry: SkeletonTrackEntryId,
  pub(crate) animation: Arc<str>,
  pub(crate) kind: SkeletonTrackEventKind,
}

/// Where track events are told: a step's list, or the state's bounded list
/// of the events its calls cause
trait Tell {
  fn tell(&mut self, event: FiredTrackEvent);
}

impl Tell for Vec<FiredTrackEvent> {
  fn tell(&mut self, event: FiredTrackEvent) {
    self.push(event);
  }
}

/// The track events calls cause, kept for the next step: the newest
/// [`MAX_TOLD`]. Past that the oldest are dropped, with one warning
#[derive(Debug, Clone, Default)]
struct Told {
  events: VecDeque<FiredTrackEvent>,
  warned: bool,
}

impl Tell for Told {
  fn tell(&mut self, event: FiredTrackEvent) {
    if self.events.len() >= MAX_TOLD {
      self.events.pop_front();
      if !self.warned {
        self.warned = true;
        log::warn!(
          "skeleton has over {MAX_TOLD} track events waiting for its next step; the oldest are dropped"
        );
      }
    }
    self.events.push_back(event);
  }
}

/// An entry's per-timeline buffers. A finished entry leaves them with the
/// state for a later one, so that starting a mix allocates nothing
#[derive(Debug, Clone, Default)]
struct Buffers {
  cover: Vec<Option<usize>>,
  fades: Vec<f32>,
  turns: Vec<f32>,
}

/// One track: the current entry last, after the entries it is mixing from
/// (oldest first), and the entries queued after it
#[derive(Debug, Clone, Default)]
struct Track {
  chain: Vec<SkeletonTrackEntry>,
  queue: VecDeque<SkeletonTrackEntry>,
}

/// A call made before the data landed, kept to make when it lands
#[derive(Debug, Clone)]
enum Kept {
  Set(usize, SkeletonTrackEntry),
  Add(usize, SkeletonTrackEntry),
  Empty(usize, f32),
}

impl Kept {
  fn track(&self) -> usize {
    match self {
      Self::Set(track, _) | Self::Add(track, _) | Self::Empty(track, _) => *track,
    }
  }

  fn entry(&self) -> Option<&SkeletonTrackEntry> {
    match self {
      Self::Set(_, entry) | Self::Add(_, entry) => Some(entry),
      Self::Empty(..) => None,
    }
  }

  fn entry_mut(&mut self) -> Option<&mut SkeletonTrackEntry> {
    match self {
      Self::Set(_, entry) | Self::Add(_, entry) => Some(entry),
      Self::Empty(..) => None,
    }
  }
}

/// A skeleton's animation state: tracks numbered from 0, each playing a
/// current entry, mixing from the entries it replaced, with a queue after
/// it. Higher tracks apply over lower ones. Without one, a skeleton holds
/// its setup pose.
///
/// An animation's deform keys move the mesh their slot shows under their
/// attachment's name, mixed as its bone keys are, and do nothing while the
/// slot shows another attachment or none. Where the slot shows that name
/// and the attachment is not a mesh, or is a mesh holding another count of
/// positions than the keys (as another skin's may), the deform is skipped,
/// and the log is told once for that animation
#[derive(Component, Debug, Clone)]
pub struct SkeletonAnimation {
  /// Multiplies the time every track advances by (1). A negative or
  /// non-finite scale holds the skeleton still
  pub time_scale: f32,
  tracks: Vec<Track>,
  /// The data's animations, once a step has seen the data
  catalogue: Option<Arc<AnimationCatalogue>>,
  /// Calls made before the data landed, in order (at most [`MAX_KEPT`])
  kept: Vec<Kept>,
  /// Track events from calls, sent with the next step's
  told: Told,
  /// Buffers finished entries left, for the entries made next (at most
  /// [`MAX_SPARE`] sets)
  spare: Vec<Buffers>,
  /// Names already warned about (at most [`MAX_WARNED`])
  warned: Vec<Arc<str>>,
  /// The animations whose deform keys the log has been told do not fit
  /// what their slot shows (at most [`MAX_WARNED`]), in the data the state
  /// last took up: forgotten when new data comes
  warned_deform: Vec<Arc<str>>,
  warned_track: bool,
  warned_kept: bool,
  warned_queue: bool,
  warned_start: bool,
  next_id: u32,
  empty_name: Arc<str>,
  crossed: Vec<CrossedKey>,
  /// The deform timelines the last pose's entries apply, in the order
  /// applied, until [`apply_deforms`](Self::apply_deforms) takes them
  deforms: Vec<DeformStep>,
}

impl Default for SkeletonAnimation {
  fn default() -> Self {
    Self::new()
  }
}

impl SkeletonAnimation {
  /// The most tracks a skeleton has: tracks 0 to 63
  pub const MAX_TRACKS: usize = 64;

  /// The name of the empty animation that [`set_empty`](Self::set_empty)
  /// plays, as its track events carry it, for telling them apart. No
  /// animation in a skeleton's data can have this name, so it cannot be
  /// played by name: to fade a track out, call `set_empty`, not
  /// `set_animation(track, EMPTY, ..)`, which is an unknown name
  pub const EMPTY: &'static str = EMPTY_NAME;

  /// A state with no tracks playing
  pub fn new() -> Self {
    Self {
      time_scale: 1.0,
      tracks: Vec::new(),
      catalogue: None,
      kept: Vec::new(),
      told: Told::default(),
      spare: Vec::new(),
      warned: Vec::new(),
      warned_deform: Vec::new(),
      warned_track: false,
      warned_kept: false,
      warned_queue: false,
      warned_start: false,
      next_id: 0,
      empty_name: Arc::from(Self::EMPTY),
      crossed: Vec::new(),
      deforms: Vec::new(),
    }
  }

  /// Plays `name` on `track` now, replacing what plays there: the new entry
  /// mixes in over its `mix_duration`, the old one mixing out, and the
  /// track's queue is dropped. On an empty track there is nothing to mix
  /// from and the entry shows at once: to fade a layer in, call
  /// [`set_empty`](Self::set_empty) and queue the animation after it with
  /// [`add_animation`](Self::add_animation). A name the data lacks warns
  /// once per skeleton per name and returns `None`. Before the data lands
  /// the call is kept, and made when it lands (`None` if too many are kept
  /// already).
  /// The handle of a kept call can end with a
  /// [`Dispose`](SkeletonTrackEventKind::Dispose) alone, its entry never having
  /// started: when a later call on the track drops it before the data
  /// lands, or when the data lands without its name (which warns then)
  pub fn set_animation(
    &mut self,
    track: usize,
    name: &str,
    looping: bool,
  ) -> Option<SkeletonTrackEntryId> {
    if !self.track_ok(track) {
      return None;
    }
    let Some(catalogue) = self.catalogue.clone() else {
      self.drop_kept(track, true);
      if !self.can_keep() {
        return None;
      }
      let entry = self.make_entry(Arc::from(name), looping);
      let id = entry.id;
      self.kept.push(Kept::Set(track, entry));
      return Some(id);
    };
    let Some((index, name)) = catalogue.find(name) else {
      self.warn_unknown(name);
      return None;
    };
    let mut entry = self.make_entry(name.clone(), looping);
    entry.animation = Some(index);
    entry.duration = catalogue.duration(index);
    Some(self.install(track, entry, &catalogue))
  }

  /// Queues `name` on `track` after what is playing or queued there. It
  /// starts `delay` seconds into the previous entry, or, with `delay <= 0`,
  /// at the previous entry's end plus `delay` (the entry's `delay` field
  /// holds the result); a looping entry's end is the end of the loop it is
  /// in. On an empty track it starts after `delay` seconds, at once for
  /// `delay <= 0`. Unknown names and calls before the data lands are
  /// handled as [`set_animation`](Self::set_animation) handles them, so a
  /// kept call's handle can likewise end with a lone
  /// [`Dispose`](SkeletonTrackEventKind::Dispose).
  ///
  /// A track's queue holds at most 64 entries. A call it has no room for
  /// does nothing and returns `None`, with one warning per skeleton, so
  /// queue an animation once, not every step
  pub fn add_animation(
    &mut self,
    track: usize,
    name: &str,
    looping: bool,
    delay: f32,
  ) -> Option<SkeletonTrackEntryId> {
    if !self.track_ok(track) {
      return None;
    }
    let Some(catalogue) = self.catalogue.clone() else {
      if !self.can_keep() {
        return None;
      }
      let mut entry = self.make_entry(Arc::from(name), looping);
      entry.delay = delay;
      let id = entry.id;
      self.kept.push(Kept::Add(track, entry));
      return Some(id);
    };
    let Some((index, name)) = catalogue.find(name) else {
      self.warn_unknown(name);
      return None;
    };
    if !self.can_queue(track) {
      return None;
    }
    let mut entry = self.make_entry(name.clone(), looping);
    entry.animation = Some(index);
    entry.duration = catalogue.duration(index);
    Some(self.enqueue(track, entry, delay, &catalogue))
  }

  /// Mixes `track` out over `mix` seconds, to the setup pose on track 0 or
  /// to the tracks below on a higher one, then clears it. It plays the
  /// empty animation, so an entry queued after it mixes in from nothing (a
  /// layer fading in).
  ///
  /// While the track is already fading out (the empty animation is its
  /// current entry and nothing is queued after it), another call does
  /// nothing: the fade keeps the mix it started with, so a game may ask
  /// every step. To cut a fade short, call [`clear`](Self::clear)
  pub fn set_empty(&mut self, track: usize, mix: f32) {
    if !self.track_ok(track) {
      return;
    }
    let Some(catalogue) = self.catalogue.clone() else {
      self.drop_kept(track, false);
      if self.can_keep() {
        self.kept.push(Kept::Empty(track, mix));
      }
      return;
    };
    // Already fading out, with no queue to drop: another empty entry would
    // start the fade over, and one a step would never let it end
    let fading = self.tracks.get(track).is_some_and(|lane| {
      lane.queue.is_empty() && lane.chain.last().is_some_and(|current| current.empty)
    });
    if fading {
      return;
    }
    let mut entry = self.make_entry(self.empty_name.clone(), false);
    entry.empty = true;
    entry.mix_duration = non_negative(mix);
    entry.mix_from_data = false;
    self.install(track, entry, &catalogue);
  }

  /// Stops `track` at once: what plays there ends, and the queue is dropped
  pub fn clear(&mut self, track: usize) {
    if self.catalogue.is_none() {
      self.drop_kept(track, false);
      return;
    }
    let Some(lane) = self.tracks.get_mut(track) else {
      return;
    };
    for entry in lane.chain.drain(..).rev() {
      retire(entry, track, true, &mut self.told, &mut self.spare);
    }
    for entry in lane.queue.drain(..) {
      retire(entry, track, false, &mut self.told, &mut self.spare);
    }
  }

  /// Stops every track at once, as [`clear`](Self::clear) stops one, the
  /// lowest track first: the next animation set on a track has nothing to
  /// mix from and shows at once. For a skeleton taken from a pool, whose
  /// tracks are still its last life's
  pub fn clear_all(&mut self) {
    if self.catalogue.is_none() {
      for kept in self.kept.drain(..) {
        if let Some(entry) = kept.entry() {
          tell(
            &mut self.told,
            kept.track(),
            entry,
            SkeletonTrackEventKind::Dispose,
          );
        }
      }
      return;
    }
    for track in 0..self.tracks.len() {
      self.clear(track);
    }
  }

  /// The entry with this handle, playing, mixing out, queued or kept until
  /// the data lands
  pub fn entry(&self, id: SkeletonTrackEntryId) -> Option<&SkeletonTrackEntry> {
    self
      .tracks
      .iter()
      .flat_map(|track| track.chain.iter().chain(track.queue.iter()))
      .chain(self.kept.iter().filter_map(Kept::entry))
      .find(|entry| entry.id == id)
  }

  /// The entry with this handle, to change its speed, alpha, mix and so on
  pub fn entry_mut(&mut self, id: SkeletonTrackEntryId) -> Option<&mut SkeletonTrackEntry> {
    self
      .tracks
      .iter_mut()
      .flat_map(|track| track.chain.iter_mut().chain(track.queue.iter_mut()))
      .chain(self.kept.iter_mut().filter_map(Kept::entry_mut))
      .find(|entry| entry.id == id)
  }

  /// The entry playing on `track` (the one mixing in, during a mix). Before
  /// the data lands, the entry a kept call will play
  pub fn current(&self, track: usize) -> Option<SkeletonTrackEntryId> {
    self.current_entry(track).map(|entry| entry.id)
  }

  /// The name of the animation playing on `track`: its current entry's
  /// (the one mixing in, during a mix), as [`current`](Self::current) finds
  /// it. `None` for a track playing nothing, and for one that
  /// [`set_empty`](Self::set_empty) is fading out or has left empty: the
  /// empty animation does not read as a name. It is as of the skeleton's
  /// last step, with the calls made since: an animation set reads here at
  /// once, a queued one from the step that starts it. So a state machine
  /// can ask before it sets:
  /// `if state.animation(0) != Some("run") { state.set_animation(0, "run", true); }`
  pub fn animation(&self, track: usize) -> Option<&str> {
    self.current_entry(track).map(SkeletonTrackEntry::animation)
  }

  /// How far `track`'s current entry has mixed in from the entry it
  /// replaced, from 0 up to 1, as of the skeleton's last step; `None` when
  /// the track is not mixing (or plays nothing). A mix reads 0 from the call
  /// that starts it until the next step. A fade-out started by
  /// [`set_empty`](Self::set_empty) is a mix too, and reads here while
  /// [`animation`](Self::animation) gives `None`
  pub fn mix_progress(&self, track: usize) -> Option<f32> {
    let chain = &self.tracks.get(track)?.chain;
    let entry = chain.last()?;
    (chain.len() > 1 && !entry.mix_done()).then(|| entry.mix_fraction())
  }

  /// The entry [`current`](Self::current) reports
  fn current_entry(&self, track: usize) -> Option<&SkeletonTrackEntry> {
    if self.catalogue.is_none() {
      let mut kept = self.kept.iter().filter(|kept| kept.track() == track);
      return match kept.next()? {
        Kept::Set(_, entry) | Kept::Add(_, entry) => Some(entry),
        Kept::Empty(..) => kept.next().and_then(Kept::entry),
      };
    }
    let entry = self.tracks.get(track)?.chain.last()?;
    (!entry.empty).then_some(entry)
  }

  /// One step: advances every track by `dt` seconds times
  /// [`time_scale`](Self::time_scale), starts queued entries, ends finished
  /// mixes, pushes the event keys crossed (in time order) and the track
  /// events, then resets `pose` to the setup pose and applies the tracks
  /// from the lowest up. The first step to see `data` makes the calls kept
  /// until then; a step with new data (a reload) keeps each entry by its
  /// animation's name, and clears a track whose animation is gone, with one
  /// warning. The tracks' deform keys are kept for
  /// [`apply_deforms`](Self::apply_deforms)
  pub(crate) fn advance_and_apply(
    &mut self,
    data: &SkeletonData,
    pose: &mut Pose,
    dt: f32,
    events: &mut Vec<FiredEvent>,
    track_events: &mut Vec<FiredTrackEvent>,
  ) {
    self.see(data);
    track_events.extend(self.told.events.drain(..));
    let step = non_negative(non_negative(dt) * non_negative(self.time_scale));
    let first_event = events.len();
    let mut crossed = std::mem::take(&mut self.crossed);
    for (index, track) in self.tracks.iter_mut().enumerate() {
      advance(track, index, step, track_events, &mut self.warned_start);
      fire(track, index, data, events, &mut crossed);
      end_mixes(track, index, track_events, &mut self.spare);
    }
    self.crossed = crossed;
    // Each entry's keys are in time order; across entries and tracks,
    // order by when in the step each was crossed (stable, so ties keep
    // track order)
    let fired = &mut events[first_event..];
    for index in 1..fired.len() {
      let mut at = index;
      while at > 0 && fired[at - 1].moment > fired[at].moment {
        fired.swap(at - 1, at);
        at -= 1;
      }
    }
    self.apply_tracks(data, pose);
  }

  /// Poses without a step: takes up `data` as a step does (the calls kept
  /// until it landed are made, a reload keeps each entry by name), then
  /// resets `pose` to the setup pose and applies the tracks where they
  /// stand. Nothing advances and no event key fires, and the track events
  /// that calls caused stay for the next step, so an entry that has yet to
  /// start is shown at its first moment (its `start`) and its first step
  /// is still its first: its `Start` and the keys at its time 0 go out
  /// then, or with a start past 0 the keys after it. The tracks' deform
  /// keys are kept for [`apply_deforms`](Self::apply_deforms)
  pub(crate) fn apply_unadvanced(&mut self, data: &SkeletonData, pose: &mut Pose) {
    self.see(data);
    self.apply_tracks(data, pose);
  }

  /// Resets `pose` to the setup pose and applies the tracks from the
  /// lowest up, keeping the deform timelines they apply, then holds the
  /// constraints' keyed values in their ranges
  fn apply_tracks(&mut self, data: &SkeletonData, pose: &mut Pose) {
    pose.reset(data);
    self.deforms.clear();
    for track in &mut self.tracks {
      apply_track(track, data, pose, &mut self.deforms);
    }
    pose.clamp_constraints();
  }

  /// Applies the deform keys of the tracks as they were last posed
  /// ([`advance_and_apply`](Self::advance_and_apply) or
  /// [`apply_unadvanced`](Self::apply_unadvanced), with the same `data`
  /// and `pose`), in the order the tracks applied. It is called once
  /// `pose`'s slots show what the pose leaves them showing: every track's
  /// attachment keys applied, and whatever else sets a slot's attachment
  /// written over them. `worn` finds an attachment by slot and name in the
  /// skins the skeleton wears.
  ///
  /// A deform timeline moves the mesh its slot shows under its attachment
  /// name when that mesh holds as many positions as its keys. While the
  /// slot shows another name, or nothing, it does nothing and nothing is
  /// said. One whose slot shows its name, but not a mesh its keys fit, is
  /// skipped, and the log is told once for its animation (for the first
  /// [`MAX_WARNED`] animations)
  pub(crate) fn apply_deforms<'a>(
    &mut self,
    data: &SkeletonData,
    pose: &mut Pose,
    worn: impl Fn(SlotId, &str) -> Option<&'a SkeletonAttachment>,
  ) {
    for at in 0..self.deforms.len() {
      let Some(&step) = self.deforms.get(at) else {
        break;
      };
      let Some(animation) = data.animations().get(step.animation) else {
        continue;
      };
      if let Some(misfit) = apply_deform(animation, step, pose, &worn) {
        self.warn_misfit(data, animation, step.timeline, misfit);
      }
    }
    self.deforms.clear();
  }

  /// Tells the log that a deform timeline of `animation` does not fit the
  /// attachment its slot shows under its name, once per skeleton per
  /// animation for each version of its data, for the first [`MAX_WARNED`]
  /// animations
  fn warn_misfit(
    &mut self,
    data: &SkeletonData,
    animation: &SkeletonClip,
    timeline: usize,
    misfit: Misfit,
  ) {
    let told = |warned: &Arc<str>| **warned == *animation.name;
    if self.warned_deform.iter().any(told) || self.warned_deform.len() >= MAX_WARNED {
      return;
    }
    self.warned_deform.push(animation.name.clone());
    let Some(SkeletonTimeline::Deform {
      slot, attachment, ..
    }) = animation.timelines.get(timeline)
    else {
      return;
    };
    let slot_name = data.slots().get(slot.index()).map(|slot| &*slot.name);
    let why = match misfit {
      Misfit::NotAMesh => "that attachment is not a mesh".to_owned(),
      Misfit::Positions { keys, mesh } => {
        format!("its keys hold {keys} positions and the mesh has {mesh}")
      }
    };
    log::warn!(
      "skeleton animation {:?} keys a deform of {attachment:?} in slot {:?}, but {why}; the deform is skipped",
      animation.name,
      slot_name.unwrap_or_default()
    );
  }

  fn track_ok(&mut self, track: usize) -> bool {
    if track < Self::MAX_TRACKS {
      return true;
    }
    if !self.warned_track {
      self.warned_track = true;
      log::warn!(
        "skeleton track {track} is past the last ({}); ignored",
        Self::MAX_TRACKS - 1
      );
    }
    false
  }

  /// Warns that the data lacks `name`, once per skeleton per name, for the
  /// first [`MAX_WARNED`] names
  fn warn_unknown(&mut self, name: &str) {
    if self.warned.iter().any(|warned| &**warned == name) || self.warned.len() >= MAX_WARNED {
      return;
    }
    self.warned.push(Arc::from(name));
    log::warn!("skeleton animation {name:?} is not in the skeleton's data; ignored");
  }

  /// Drops the calls kept for `track`, which a new call replaces, and
  /// disposes their entries. With `keep_empty`, a `set_empty` stays if
  /// nothing but queued entries came after it: the empty animation stays on
  /// a track for the next entry to mix in from, and what was queued after
  /// it is dropped
  fn drop_kept(&mut self, track: usize, keep_empty: bool) {
    let stays = self
      .kept
      .iter()
      .rposition(|kept| kept.track() == track && !matches!(kept, Kept::Add(..)))
      .filter(|&at| keep_empty && matches!(self.kept.get(at), Some(Kept::Empty(..))));
    let told = &mut self.told;
    let mut at = 0;
    self.kept.retain(|kept| {
      let keep = kept.track() != track || stays == Some(at);
      at += 1;
      if !keep && let Some(entry) = kept.entry() {
        tell(told, track, entry, SkeletonTrackEventKind::Dispose);
      }
      keep
    });
  }

  /// Whether `track`'s queue has room for one more entry. Past
  /// [`MAX_QUEUE`] an entry is refused, with one warning
  fn can_queue(&mut self, track: usize) -> bool {
    let queued = self.tracks.get(track).map_or(0, |lane| lane.queue.len());
    if queued < MAX_QUEUE {
      return true;
    }
    if !self.warned_queue {
      self.warned_queue = true;
      log::warn!("skeleton track {track} has {MAX_QUEUE} animations queued; more are ignored");
    }
    false
  }

  /// Whether one more call can be kept until the data lands. Past
  /// [`MAX_KEPT`] a call is ignored, with one warning
  fn can_keep(&mut self) -> bool {
    if self.kept.len() < MAX_KEPT {
      return true;
    }
    if !self.warned_kept {
      self.warned_kept = true;
      log::warn!("skeleton has {MAX_KEPT} animation calls waiting for its data; more are ignored");
    }
    false
  }

  /// A new entry, with a finished entry's buffers if any are spare
  fn make_entry(&mut self, name: Arc<str>, looping: bool) -> SkeletonTrackEntry {
    let id = SkeletonTrackEntryId(self.next_id);
    self.next_id = self.next_id.wrapping_add(1);
    let mut entry = SkeletonTrackEntry::new(id, name, looping);
    if let Some(buffers) = self.spare.pop() {
      entry.cover = buffers.cover;
      entry.fades = buffers.fades;
      entry.turns = buffers.turns;
      entry.forget_timelines();
    }
    entry
  }

  /// Makes `entry` the track's current entry now, mixing from the current
  /// one, and drops the queue
  fn install(
    &mut self,
    track: usize,
    mut entry: SkeletonTrackEntry,
    catalogue: &AnimationCatalogue,
  ) -> SkeletonTrackEntryId {
    if self.tracks.len() <= track {
      self.tracks.resize_with(track + 1, Track::default);
    }
    let lane = &mut self.tracks[track];
    for queued in lane.queue.drain(..) {
      retire(queued, track, false, &mut self.told, &mut self.spare);
    }
    let mut dropped = None;
    if let Some(current) = lane.chain.last_mut() {
      tell(
        &mut self.told,
        track,
        current,
        SkeletonTrackEventKind::Interrupt,
      );
      current.out_at = Some(current.time());
      // An entry replaced before it was ever shown is dropped, not mixed
      // from; the empty animation stays, to mix in from nothing
      if !current.applied && !current.empty {
        dropped = lane.chain.pop();
      }
    }
    let id = entry.id;
    let from = lane.chain.last().and_then(|from| from.animation);
    mix_from_data(&mut entry, from, catalogue);
    tell(&mut self.told, track, &entry, SkeletonTrackEventKind::Start);
    if let Some(dropped) = dropped {
      retire(dropped, track, true, &mut self.told, &mut self.spare);
    }
    join_mix(
      &mut lane.chain,
      entry,
      track,
      &mut self.told,
      &mut self.spare,
    );
    id
  }

  /// Queues `entry` after the track's last entry
  fn enqueue(
    &mut self,
    track: usize,
    mut entry: SkeletonTrackEntry,
    delay: f32,
    catalogue: &AnimationCatalogue,
  ) -> SkeletonTrackEntryId {
    let delay = if delay.is_finite() { delay } else { 0.0 };
    let previous = self
      .tracks
      .get(track)
      .and_then(|lane| lane.queue.back().or(lane.chain.last()));
    let Some(previous) = previous else {
      if delay <= 0.0 {
        return self.install(track, entry, catalogue);
      }
      entry.delay = delay;
      mix_from_data(&mut entry, None, catalogue);
      let id = entry.id;
      if self.tracks.len() <= track {
        self.tracks.resize_with(track + 1, Track::default);
      }
      self.tracks[track].queue.push_back(entry);
      return id;
    };
    entry.delay = if delay <= 0.0 {
      (previous.next_end() + delay).max(0.0)
    } else {
      delay
    };
    mix_from_data(&mut entry, previous.animation, catalogue);
    let id = entry.id;
    self.tracks[track].queue.push_back(entry);
    id
  }

  /// Takes up `data`'s animations: makes the kept calls the first time, and
  /// keeps entries by name when the data changes
  fn see(&mut self, data: &SkeletonData) {
    let catalogue = data.catalogue();
    if self
      .catalogue
      .as_ref()
      .is_some_and(|seen| Arc::ptr_eq(seen, catalogue))
    {
      return;
    }
    let first = self.catalogue.is_none();
    self.catalogue = Some(catalogue.clone());
    if !first {
      self.rename(catalogue);
      // A deform that does not fit the new data is news: a mesh cut again
      // and saved is what a reload is for. The list keeps its room
      self.warned_deform.clear();
    }
    for kept in std::mem::take(&mut self.kept) {
      match kept {
        Kept::Set(track, entry) => {
          if let Some(entry) = self.resolve(track, entry, catalogue) {
            self.install(track, entry, catalogue);
          }
        }
        Kept::Add(track, entry) => {
          if let Some(entry) = self.resolve(track, entry, catalogue) {
            if self.can_queue(track) {
              let delay = entry.delay;
              self.enqueue(track, entry, delay, catalogue);
            } else {
              // No room in the queue: its handle ends with a Dispose
              retire(entry, track, false, &mut self.told, &mut self.spare);
            }
          }
        }
        Kept::Empty(track, mix) => self.set_empty(track, mix),
      }
    }
  }

  /// Finds a kept entry's animation now that the data has landed. A name
  /// the data lacks warns, and the entry is disposed
  fn resolve(
    &mut self,
    track: usize,
    mut entry: SkeletonTrackEntry,
    catalogue: &AnimationCatalogue,
  ) -> Option<SkeletonTrackEntry> {
    let Some((index, name)) = catalogue.find(&entry.name) else {
      self.warn_unknown(&entry.name);
      tell(
        &mut self.told,
        track,
        &entry,
        SkeletonTrackEventKind::Dispose,
      );
      return None;
    };
    entry.name = name.clone();
    entry.animation = Some(index);
    entry.duration = catalogue.duration(index);
    Some(entry)
  }

  /// After new data: each entry finds its animation by name. A track whose
  /// current animation is gone is cleared; another gone entry is dropped.
  /// Each gone name warns once
  fn rename(&mut self, catalogue: &AnimationCatalogue) {
    let gone = |entry: &SkeletonTrackEntry| !entry.empty && catalogue.index(&entry.name).is_none();
    for index in 0..self.tracks.len() {
      let lane = &self.tracks[index];
      let current_gone = lane.chain.last().is_some_and(gone);
      let names: Vec<Arc<str>> = lane
        .chain
        .iter()
        .chain(lane.queue.iter())
        .filter(|entry| gone(entry))
        .map(|entry| entry.name.clone())
        .collect();
      for name in &names {
        self.warn_unknown(name);
      }
      if current_gone {
        self.clear(index);
        continue;
      }
      let lane = &mut self.tracks[index];
      for at in (0..lane.chain.len()).rev() {
        if gone(&lane.chain[at]) {
          let entry = lane.chain.remove(at);
          retire(entry, index, true, &mut self.told, &mut self.spare);
        }
      }
      for at in (0..lane.queue.len()).rev() {
        if lane.queue.get(at).is_some_and(gone)
          && let Some(entry) = lane.queue.remove(at)
        {
          retire(entry, index, false, &mut self.told, &mut self.spare);
        }
      }
      for entry in lane.chain.iter_mut().chain(lane.queue.iter_mut()) {
        if !entry.empty
          && let Some((found, name)) = catalogue.find(&entry.name)
        {
          entry.name = name.clone();
          entry.animation = Some(found);
          entry.duration = catalogue.duration(found);
        }
        entry.forget_timelines();
      }
    }
  }
}

fn tell(
  told: &mut impl Tell,
  track: usize,
  entry: &SkeletonTrackEntry,
  kind: SkeletonTrackEventKind,
) {
  told.tell(FiredTrackEvent {
    track,
    entry: entry.id,
    animation: entry.name.clone(),
    kind,
  });
}

/// An entry is gone: tells its `End` (if it ever started) and its
/// `Dispose`, and keeps its buffers, if it has any, for a later entry
fn retire(
  mut entry: SkeletonTrackEntry,
  track: usize,
  started: bool,
  told: &mut impl Tell,
  spare: &mut Vec<Buffers>,
) {
  if started {
    tell(told, track, &entry, SkeletonTrackEventKind::End);
  }
  tell(told, track, &entry, SkeletonTrackEventKind::Dispose);
  let buffers = Buffers {
    cover: std::mem::take(&mut entry.cover),
    fades: std::mem::take(&mut entry.fades),
    turns: std::mem::take(&mut entry.turns),
  };
  let allocated = buffers.cover.capacity() + buffers.fades.capacity() + buffers.turns.capacity();
  if allocated > 0 && spare.len() < MAX_SPARE {
    spare.push(buffers);
  }
}

/// Gives an entry whose mix was not set the data's mix from the animation
/// `from` (or from nothing)
fn mix_from_data(
  entry: &mut SkeletonTrackEntry,
  from: Option<usize>,
  catalogue: &AnimationCatalogue,
) {
  if entry.mix_from_data && entry.mix_duration == 0.0 {
    entry.mix_duration = catalogue.mix(from, entry.animation);
  }
  entry.mix_from_data = false;
}

/// Puts `entry` at the end of the chain, mixing from what was current, for
/// a call. A chain past [`MAX_CHAIN`] ends its oldest entries at once
fn join_mix(
  chain: &mut Vec<SkeletonTrackEntry>,
  entry: SkeletonTrackEntry,
  track: usize,
  told: &mut impl Tell,
  spare: &mut Vec<Buffers>,
) {
  chain.push(entry);
  while chain.len() > MAX_CHAIN {
    retire(chain.remove(0), track, true, told, spare);
  }
}

/// Advances a track's entries by `step` seconds of skeleton time, starts
/// queued entries that are due, and tells the starts, interrupts and
/// completions. The chain can come out longer than [`MAX_CHAIN`]:
/// [`end_mixes`] cuts it, once the step's event keys have fired
fn advance(
  track: &mut Track,
  index: usize,
  step: f32,
  told: &mut Vec<FiredTrackEvent>,
  warned_start: &mut bool,
) {
  let count = track.chain.len();
  for position in 0..count {
    let held = track
      .chain
      .get(position + 1)
      .is_some_and(|next| next.hold_previous);
    let entry = &mut track.chain[position];
    let delta = if held {
      0.0
    } else {
      finite_time(step * entry.speed())
    };
    if entry.advanced {
      entry.span_start = entry.track_time;
    } else {
      entry.begin(warned_start);
    }
    entry.step_origin = entry.track_time;
    entry.step_start = 0.0;
    entry.step_rate = delta;
    entry.track_time = finite_time(entry.track_time + delta);
    entry.mix_time = finite_time(entry.mix_time + step);
    entry.advanced = true;
  }
  // Whether the current entry was current when the step began: an entry
  // mixing out completes no more
  let mut current_from = track.chain.last().map(|entry| entry.span_start);
  if track.chain.is_empty()
    && let Some(head) = track.queue.front_mut()
  {
    head.waited = finite_time(head.waited + step);
  }
  // Seconds of the step the current entry has had: the whole step, or what
  // was left of it when an entry started in this pass
  let mut left = step;
  while let Some(head) = track.queue.front() {
    let trigger = non_negative(head.delay);
    // Seconds of the step left after the head is due: no more than the
    // entry it follows had, so one due before that entry's start gets what
    // that entry got
    let over = match track.chain.last_mut() {
      Some(current) => {
        if current.track_time < trigger {
          break;
        }
        let speed = current.speed();
        let over = if speed > 0.0 && step > 0.0 {
          ((current.track_time - trigger) / speed).clamp(0.0, left)
        } else {
          0.0
        };
        if let Some(from) = current_from.take() {
          complete(current, index, from, trigger.min(current.track_time), told);
        }
        // Replaced where the head was due, or where it began this step if
        // that is later (a start past the head's delay): its event
        // threshold counts from a time it was at
        current.out_at = Some(trigger.max(current.step_origin));
        tell(told, index, current, SkeletonTrackEventKind::Interrupt);
        over
      }
      None => {
        if head.waited < trigger {
          break;
        }
        (head.waited - trigger).clamp(0.0, left)
      }
    };
    left = over;
    let Some(mut entry) = track.queue.pop_front() else {
      break;
    };
    let speed = entry.speed();
    entry.step_start = if step > 0.0 {
      (step - over) / step
    } else {
      0.0
    };
    entry.begin(warned_start);
    entry.step_origin = entry.track_time;
    entry.step_rate = finite_time(step * speed);
    entry.track_time = finite_time(entry.track_time + over * speed);
    entry.mix_time = over;
    entry.advanced = true;
    tell(told, index, &entry, SkeletonTrackEventKind::Start);
    current_from = Some(entry.span_start);
    // Past the cap for now: the oldest entries still fire this step's keys
    // before `end_mixes` ends them
    track.chain.push(entry);
  }
  if let (Some(from), Some(current)) = (current_from, track.chain.last()) {
    complete(current, index, from, current.track_time, told);
  }
}

/// Tells a `Complete` for each time the entry passed its duration in
/// (`last`, `until`] of its track time: each loop when looping (at most
/// [`MAX_LOOPS`] in one step), once otherwise and for a zero-length
/// animation
fn complete(entry: &SkeletonTrackEntry, index: usize, last: f32, until: f32, told: &mut impl Tell) {
  // The empty animation has nothing to complete
  if until <= last || entry.empty {
    return;
  }
  let duration = entry.duration;
  if !entry.looping || duration <= 0.0 {
    if last < duration && duration <= until {
      tell(told, index, entry, SkeletonTrackEventKind::Complete);
    }
    return;
  }
  // Loops end at k x duration, k from 1. Division can round the loop
  // holding `until` under a boundary, so the walk starts one loop above
  // what it gives, and goes down to the first end at or before `last`.
  // Every Complete is alike, so their order does not matter. The walk is
  // bounded whatever the arithmetic gives, and tells at most MAX_LOOPS
  let high = ((until / duration).floor() as i64).saturating_add(1);
  let mut completed = 0;
  for loops in (1..=high).rev().take(MAX_LOOPS as usize + 2) {
    let end = loops as f32 * duration;
    if end <= last {
      break;
    }
    if end <= until && completed < MAX_LOOPS {
      tell(told, index, entry, SkeletonTrackEventKind::Complete);
      completed += 1;
    }
  }
}

/// Pushes the event keys each entry of the track crossed this step. An
/// entry mixing out fires only until the mix replacing it reaches the
/// entry's event threshold
fn fire(
  track: &Track,
  index: usize,
  data: &SkeletonData,
  events: &mut Vec<FiredEvent>,
  crossed: &mut Vec<CrossedKey>,
) {
  for (position, entry) in track.chain.iter().enumerate() {
    let Some(animation) = entry
      .animation
      .and_then(|found| data.animations().get(found))
    else {
      continue;
    };
    let until = match (entry.out_at, track.chain.get(position + 1)) {
      (Some(out_at), Some(next)) => {
        let threshold = unit(entry.event_threshold);
        let limit = finite_time(out_at + threshold * next.mix_duration() * entry.speed());
        entry.track_time.min(limit)
      }
      _ => entry.track_time,
    };
    crossed.clear();
    events_crossed(
      animation,
      entry.span_start,
      until,
      entry.looping,
      entry.reverse,
      crossed,
    );
    for (at, event, values, time) in crossed.drain(..) {
      let moment = if entry.step_rate > 0.0 {
        entry.step_start + (at - entry.step_origin) / entry.step_rate
      } else {
        entry.step_start
      };
      events.push(FiredEvent {
        track: index,
        animation: entry.name.clone(),
        event,
        values,
        time,
        moment: moment.clamp(0.0, 1.0),
      });
    }
  }
}

/// Ends the oldest entries of a chain that queued entries starting this
/// step took past [`MAX_CHAIN`], then the entries whose mix-out is over:
/// everything older than the newest entry that has finished mixing in.
/// Then an empty animation that has finished its mix, with nothing queued
/// after it, clears the track
fn end_mixes(
  track: &mut Track,
  index: usize,
  told: &mut Vec<FiredTrackEvent>,
  spare: &mut Vec<Buffers>,
) {
  let over = track.chain.len().saturating_sub(MAX_CHAIN);
  for entry in track.chain.drain(..over) {
    retire(entry, index, true, told, spare);
  }
  let done = (1..track.chain.len())
    .rev()
    .find(|&position| track.chain[position].mix_done());
  if let Some(done) = done {
    for entry in track.chain.drain(..done) {
      retire(entry, index, true, told, spare);
    }
  }
  let finished = track.chain.len() == 1
    && track.queue.is_empty()
    && track
      .chain
      .first()
      .is_some_and(|entry| entry.empty && entry.mix_done());
  if finished {
    for entry in track.chain.drain(..) {
      retire(entry, index, true, told, spare);
    }
  }
}

/// Whether a timeline keys values that blend by alpha (bone, colour,
/// deform and constraint timelines; an IK timeline's switches are stepped,
/// and follow its numbers' cover), as opposed to stepped keys and events
fn blends(timeline: &SkeletonTimeline) -> bool {
  !matches!(
    timeline,
    SkeletonTimeline::Attachment { .. }
      | SkeletonTimeline::DrawOrder { .. }
      | SkeletonTimeline::Event { .. }
  )
}

fn animation_of<'a>(
  entry: &SkeletonTrackEntry,
  data: &'a SkeletonData,
) -> Option<&'a SkeletonClip> {
  entry
    .animation
    .and_then(|found| data.animations().get(found))
}

/// Whether the animation's timeline has reached its first key at `time`.
/// Before that a timeline applies nothing
fn started(animation: Option<&SkeletonClip>, timeline: usize, time: f32) -> bool {
  animation
    .and_then(|animation| animation.timelines.get(timeline))
    .and_then(SkeletonTimeline::first_time)
    .is_some_and(|first| first <= time)
}

/// The alpha an entry applies at, before its timelines' fades: its own,
/// times how far it has mixed in (the oldest entry of a chain has nothing
/// left to mix in from)
fn applied_alpha(entry: &SkeletonTrackEntry, position: usize) -> f32 {
  let mix = if position == 0 {
    1.0
  } else {
    entry.mix_fraction()
  };
  entry.alpha() * mix
}

/// Whether `newer`, a timeline of the entry replacing another's, keys
/// every property `older` keys, and so replaces what `older` sets wherever
/// both apply. A constraint's timeline keys the constraint as one
/// property. A deform timeline's property is its slot's attachment by
/// name, and it covers only one whose keys are as long as its own (or
/// where either's are all empty, which fit any mesh): keys of another
/// length are for a mesh the other cannot move, and replace nothing of it
fn covers(newer: &SkeletonTimeline, older: &SkeletonTimeline) -> bool {
  let same = newer.target() == older.target()
    && older
      .properties()
      .iter()
      .all(|property| newer.properties().contains(property));
  same
    && match (newer, older) {
      (
        SkeletonTimeline::Deform { frames: newer, .. },
        SkeletonTimeline::Deform { frames: older, .. },
      ) => {
        let (newer, older) = (deform_width(newer), deform_width(older));
        newer == older || newer == 0 || older == 0
      }
      _ => true,
    }
}

/// Applies one track: the entries it is mixing from, oldest first, then
/// the current one. Each entry mixing out takes, per timeline, the alpha
/// that makes its weight in the result fall from its own to 0 in step with
/// the mix (the module notes give the rule). The deform timelines the
/// entries apply are pushed onto `deforms`
fn apply_track(
  track: &mut Track,
  data: &SkeletonData,
  pose: &mut Pose,
  deforms: &mut Vec<DeformStep>,
) {
  let count = track.chain.len();
  if count == 0 {
    return;
  }
  let mixing = count > 1;
  // Stepped keys belong to the newest entry with any weight: an entry
  // mixing out keeps them until the one replacing it has some
  let mut owner = None;
  for position in 0..count {
    let entry = &mut track.chain[position];
    let alpha = applied_alpha(entry, position);
    if alpha > 0.0 {
      owner = Some(position);
    }
    // An entry remembers which way its rotations turn while it is in a mix
    // or applies at less than full strength: at full strength alone, the
    // way round makes no difference to where the bone ends up. One that
    // stops remembering starts afresh the next time
    if mixing || alpha < 1.0 {
      let timelines = animation_of(entry, data).map_or(0, |animation| animation.timelines.len());
      if entry.turns.len() != timelines {
        entry.turns.clear();
        entry.turns.resize(timelines, f32::NAN);
      }
    } else {
      entry.turns.clear();
    }
  }
  // Fades, newest to oldest. `plain` is the product of (1 - mix) over the
  // entries newer than the one replacing this entry
  let mut plain = 1.0;
  for position in (0..count.saturating_sub(1)).rev() {
    let (older, newer) = track.chain.split_at_mut(position + 1);
    let entry = &mut older[position];
    let next = &newer[0];
    let next_is_current = position + 2 == count;
    if !entry.covered {
      entry.cover.clear();
      if let (Some(mine), theirs) = (animation_of(entry, data), animation_of(next, data)) {
        for timeline in &mine.timelines {
          let found = theirs.filter(|_| blends(timeline)).and_then(|theirs| {
            let mut covering = theirs.timelines.iter();
            covering.position(|other| covers(other, timeline))
          });
          entry.cover.push(found);
        }
      }
      entry.covered = true;
    }
    let next_mix = next.mix_fraction();
    let next_alpha = next.alpha() * next_mix;
    let next_animation = animation_of(next, data);
    let next_time = next.animation_time();
    entry.fades.clear();
    for timeline in 0..entry.cover.len() {
      // The newer entry's timeline replaces this one's values only if it
      // replaces at all
      let covering = entry
        .cover
        .get(timeline)
        .copied()
        .flatten()
        .filter(|_| next.mix_blend == SkeletonMixBlend::Replace);
      let (applied, beyond) = match covering {
        Some(theirs) => {
          let fade = if next_is_current {
            1.0
          } else {
            next.fades.get(theirs).copied().unwrap_or(plain)
          };
          // Before its first key the newer timeline applies nothing, so
          // nothing of this one is replaced yet; but what is beyond it
          // fades this one as it will fade the newer one's key, so this
          // one's weight is the same on both sides of that key
          if started(next_animation, theirs, next_time) {
            (next_alpha * fade, fade)
          } else {
            (0.0, fade)
          }
        }
        None => (0.0, plain),
      };
      let factor = if applied >= 1.0 - 1e-6 {
        1.0
      } else {
        (1.0 - next_mix) / (1.0 - applied)
      };
      entry.fades.push(factor * beyond);
    }
    plain *= 1.0 - next_mix;
  }
  for position in 0..count {
    let current = position + 1 == count;
    let entry = &mut track.chain[position];
    let (Some(place), Some(animation)) = (entry.animation, animation_of(entry, data)) else {
      entry.applied = true;
      continue;
    };
    let direction = if owner == Some(position) {
      MixDirection::In
    } else {
      MixDirection::Out
    };
    let layer = Layer {
      animation: place,
      time: entry.animation_time(),
      alpha: applied_alpha(entry, position),
      fades: if current { &[] } else { &entry.fades },
      blend: entry.mix_blend,
      direction,
    };
    apply_layer(animation, data, pose, layer, &mut entry.turns, deforms);
    entry.applied = true;
  }
}

/// A finite value, not negative: anything else is 0
fn non_negative(value: f32) -> f32 {
  if value.is_finite() && value > 0.0 {
    value
  } else {
    0.0
  }
}

/// A value in 0..=1 (NaN is 0)
fn unit(value: f32) -> f32 {
  if value.is_nan() {
    0.0
  } else {
    value.clamp(0.0, 1.0)
  }
}

/// A time kept finite: an overflow holds at the largest float, NaN is 0
fn finite_time(value: f32) -> f32 {
  if value.is_nan() {
    0.0
  } else {
    value.min(f32::MAX)
  }
}

#[cfg(test)]
mod tests {
  use crate::core::skeleton::IkBend;
  use std::sync::Arc;

  use super::*;
  use crate::core::ecs::Vec2;
  use crate::core::skeleton::{
    BoneId, BoneSetup, SkeletonClip, SkeletonCurve, SkeletonDataBuilder, SkeletonEventData,
    SkeletonTimeline, SlotId, SlotSetup,
  };
  use crate::testing::capture_log;

  const ROOT: BoneId = BoneId(0);

  fn rotate(degrees: f32) -> SkeletonTimeline {
    SkeletonTimeline::Rotate {
      bone: ROOT,
      frames: vec![(0.0, degrees.to_radians(), SkeletonCurve::Linear)],
    }
  }

  fn ticks(times: &[f32]) -> SkeletonTimeline {
    SkeletonTimeline::Event {
      frames: times
        .iter()
        .map(|&time| (time, 0, SkeletonEventValues::default()))
        .collect(),
    }
  }

  /// Timelines keying the body's attachment and the draw order from time 0
  fn stepped(attachment: &str, order: [u8; 3]) -> Vec<SkeletonTimeline> {
    vec![
      SkeletonTimeline::Attachment {
        slot: SlotId(0),
        frames: vec![(0.0, Some(Arc::from(attachment)))],
      },
      SkeletonTimeline::DrawOrder {
        frames: vec![(0.0, Some(order.map(SlotId).to_vec()))],
      },
    ]
  }

  fn clip(name: &str, duration: f32, timelines: Vec<SkeletonTimeline>) -> SkeletonClip {
    SkeletonClip {
      name: Arc::from(name),
      duration,
      timelines,
    }
  }

  /// One root bone, a slot "body" showing "torso" and two bare slots after
  /// it, an event "tick", and animations named for what they do. The
  /// default mix is 0.2 s; "slide" to "thirty" has its own, 0.5 s
  fn data() -> SkeletonData {
    let tenths: Vec<f32> = (0..10).map(|i| i as f32 * 0.1).collect();
    SkeletonData::builder()
      .bone("root", None, BoneSetup::default())
      .slot(
        "body",
        "root",
        SlotSetup {
          attachment: Some(Arc::from("torso")),
          ..SlotSetup::default()
        },
      )
      .slot("front", "root", SlotSetup::default())
      .slot("back", "root", SlotSetup::default())
      .event(SkeletonEventData::new("tick"))
      .animation(clip("zero", 1.0, vec![rotate(0.0)]))
      .animation(clip("ninety", 1.0, vec![rotate(90.0)]))
      .animation(clip("thirty", 1.0, vec![rotate(30.0)]))
      .animation(clip("half_turn", 1.0, vec![rotate(180.0)]))
      .animation(clip(
        "slide",
        1.0,
        vec![SkeletonTimeline::TranslateX {
          bone: ROOT,
          frames: vec![(0.0, 10.0, SkeletonCurve::Linear)],
        }],
      ))
      .animation(clip(
        "sweep",
        1.0,
        vec![SkeletonTimeline::Rotate {
          bone: ROOT,
          frames: vec![
            (0.0, (-30.0_f32).to_radians(), SkeletonCurve::Linear),
            (1.0, 30.0_f32.to_radians(), SkeletonCurve::Linear),
          ],
        }],
      ))
      .animation(clip("ticks", 1.0, vec![ticks(&tenths)]))
      .animation(clip("halves", 1.0, vec![ticks(&[0.0, 0.5])]))
      .animation(clip("short", 0.5, vec![rotate(0.0)]))
      .animation(clip(
        "swap",
        1.0,
        vec![SkeletonTimeline::Attachment {
          slot: SlotId(0),
          frames: vec![(0.0, Some(Arc::from("fist")))],
        }],
      ))
      .animation(clip("instant", 0.0, vec![rotate(45.0), ticks(&[0.0])]))
      .animation(clip(
        "shift",
        1.0,
        vec![SkeletonTimeline::Translate {
          bone: ROOT,
          frames: vec![(0.0, Vec2::new(10.0, 10.0), SkeletonCurve::Linear)],
        }],
      ))
      .animation(clip("grab", 1.0, stepped("fist", [2, 1, 0])))
      .animation(clip("wave", 1.0, stepped("palm", [1, 0, 2])))
      .animation(clip(
        "late",
        1.0,
        vec![SkeletonTimeline::Rotate {
          bone: ROOT,
          frames: vec![(0.5, 30.0_f32.to_radians(), SkeletonCurve::Linear)],
        }],
      ))
      .animation(clip("minus_sixty", 1.0, vec![rotate(-60.0)]))
      .mix("slide", "thirty", 0.5)
      .default_mix(0.2)
      .build()
      .expect("a valid skeleton")
  }

  struct Rig {
    data: SkeletonData,
    pose: Pose,
    state: SkeletonAnimation,
  }

  /// What one step fired
  #[derive(Default)]
  struct Fired {
    events: Vec<FiredEvent>,
    track: Vec<FiredTrackEvent>,
  }

  impl Fired {
    fn times(&self) -> Vec<f32> {
      self.events.iter().map(|event| event.time).collect()
    }

    fn kinds(&self) -> Vec<(&str, SkeletonTrackEventKind)> {
      self
        .track
        .iter()
        .map(|event| (&*event.animation, event.kind))
        .collect()
    }
  }

  impl Rig {
    fn new() -> Self {
      Self::of(data())
    }

    /// A rig of other data than [`data`]
    fn of(data: SkeletonData) -> Self {
      let pose = Pose::setup(&data);
      Self {
        data,
        pose,
        state: SkeletonAnimation::new(),
      }
    }

    /// New data, as a reload gives it, with the pose made anew for it as
    /// the skeleton's step makes it
    fn reload(&mut self, data: SkeletonData) {
      self.pose = Pose::setup(&data);
      self.data = data;
    }

    fn step(&mut self, dt: f32) -> Fired {
      let mut fired = Fired::default();
      self.state.advance_and_apply(
        &self.data,
        &mut self.pose,
        dt,
        &mut fired.events,
        &mut fired.track,
      );
      self.deform();
      fired
    }

    /// The posed tracks' deform keys, on the default skin's meshes: what a
    /// skeleton does once its slots show what the pose leaves them showing
    fn deform(&mut self) {
      let skin = self.data.default_skin();
      let worn = |slot, name: &str| skin.attachment(slot, name);
      self.state.apply_deforms(&self.data, &mut self.pose, worn);
    }

    fn set(&mut self, track: usize, name: &str, looping: bool) -> SkeletonTrackEntryId {
      self
        .state
        .set_animation(track, name, looping)
        .expect("a known animation")
    }

    fn add(&mut self, track: usize, name: &str, looping: bool, delay: f32) -> SkeletonTrackEntryId {
      self
        .state
        .add_animation(track, name, looping, delay)
        .expect("a known animation")
    }

    fn entry(&mut self, id: SkeletonTrackEntryId) -> &mut SkeletonTrackEntry {
      self.state.entry_mut(id).expect("a live entry")
    }

    /// Whether every value of the root bone's pose is finite
    fn finite(&self) -> bool {
      let bone = self.pose.bones[0];
      [
        bone.x,
        bone.y,
        bone.rotation,
        bone.scale_x,
        bone.scale_y,
        bone.shear_x,
        bone.shear_y,
      ]
      .into_iter()
      .all(f32::is_finite)
    }

    /// The body's attachment and the draw order, as slot indices
    fn shown(&self) -> (Option<&str>, Vec<u8>) {
      let order = self.pose.draw_order.iter().map(|slot| slot.0).collect();
      (self.pose.slot_attachments[0].as_deref(), order)
    }

    /// The root bone's rotation, in degrees
    fn degrees(&self) -> f32 {
      self.pose.bones[0].rotation.to_degrees()
    }
  }

  fn close(actual: f32, expected: f32) {
    assert!(
      (actual - expected).abs() < 1e-3,
      "expected {expected}, got {actual}"
    );
  }

  #[test]
  fn a_crossfade_is_half_way_at_half_its_mix() {
    let mut rig = Rig::new();
    rig.set(0, "zero", true);
    rig.step(0.05);
    close(rig.degrees(), 0.0);
    let ninety = rig.set(0, "ninety", true);
    // The data's default mix
    close(rig.entry(ninety).mix_duration, 0.2);
    // 0%, 50% and 100% of the mix
    rig.step(0.0);
    close(rig.degrees(), 0.0);
    rig.step(0.1);
    close(rig.degrees(), 45.0);
    rig.step(0.1);
    close(rig.degrees(), 90.0);
    rig.step(0.1);
    close(rig.degrees(), 90.0);
  }

  #[test]
  fn an_additive_track_adds_over_track_zero() {
    let mut rig = Rig::new();
    rig.set(0, "ninety", true);
    let add = rig.set(1, "thirty", true);
    rig.entry(add).mix_blend = SkeletonMixBlend::Add;
    rig.step(0.1);
    close(rig.degrees(), 120.0);
    rig.entry(add).alpha = 0.5;
    rig.step(0.1);
    close(rig.degrees(), 105.0);
  }

  #[test]
  fn a_higher_track_at_half_alpha_blends_half() {
    let mut rig = Rig::new();
    rig.set(0, "zero", true);
    let layer = rig.set(1, "ninety", true);
    rig.entry(layer).alpha = 0.5;
    rig.step(0.1);
    close(rig.degrees(), 45.0);
    // An alpha outside 0 to 1 is clamped
    rig.entry(layer).alpha = 3.0;
    rig.step(0.1);
    close(rig.degrees(), 90.0);
    rig.entry(layer).alpha = -1.0;
    rig.step(0.1);
    close(rig.degrees(), 0.0);
    // Track 0 replaces the setup pose: alone at half alpha it blends half
    // way from setup
    let mut rig = Rig::new();
    let base = rig.set(0, "ninety", true);
    rig.entry(base).alpha = 0.5;
    rig.step(0.1);
    close(rig.degrees(), 45.0);
  }

  #[test]
  fn set_empty_fades_a_layer_out_then_clears_it() {
    let mut rig = Rig::new();
    rig.set(0, "thirty", true);
    rig.set(1, "ninety", true);
    rig.step(0.1);
    close(rig.degrees(), 90.0);
    rig.state.set_empty(1, 0.2);
    let first = rig.step(0.1);
    // Half way back to what track 0 leaves; the empty animation playing
    // meanwhile is not reported as the track's current entry
    close(rig.degrees(), 60.0);
    assert_eq!(rig.state.current(1), None);
    let fired = rig.step(0.1);
    close(rig.degrees(), 30.0);
    assert_eq!(rig.state.current(1), None);
    // The empty animation's entry starts, ends and is disposed, and never
    // completes. Its events carry the public name
    let empty: Vec<SkeletonTrackEventKind> = first
      .track
      .iter()
      .chain(&fired.track)
      .filter(|event| &*event.animation == SkeletonAnimation::EMPTY)
      .map(|event| event.kind)
      .collect();
    assert_eq!(
      empty,
      vec![
        SkeletonTrackEventKind::Start,
        SkeletonTrackEventKind::End,
        SkeletonTrackEventKind::Dispose
      ]
    );
    // On track 0 it fades to the setup pose
    rig.state.set_empty(0, 0.2);
    rig.step(0.1);
    close(rig.degrees(), 15.0);
    rig.step(0.1);
    close(rig.degrees(), 0.0);
    assert_eq!(rig.state.current(0), None);
    // A zero mix clears at once
    rig.set(0, "ninety", true);
    rig.step(0.1);
    rig.state.set_empty(0, 0.0);
    rig.step(0.1);
    close(rig.degrees(), 0.0);
    assert_eq!(rig.state.current(0), None);
  }

  #[test]
  fn a_layer_fades_in_after_set_empty() {
    let mut rig = Rig::new();
    rig.set(0, "zero", true);
    // A first entry on an empty track shows at once, at its alpha
    rig.set(1, "ninety", true);
    rig.step(0.1);
    close(rig.degrees(), 90.0);
    rig.state.clear(1);
    rig.step(0.1);
    close(rig.degrees(), 0.0);
    // To fade in, set the track empty and queue the animation after it
    rig.state.set_empty(1, 0.0);
    let ninety = rig
      .state
      .add_animation(1, "ninety", true, 0.0)
      .expect("a known animation");
    close(rig.entry(ninety).mix_duration, 0.2);
    rig.step(0.1);
    close(rig.degrees(), 45.0);
    rig.step(0.1);
    close(rig.degrees(), 90.0);
  }

  #[test]
  fn a_queued_entry_starts_after_its_delay() {
    let mut rig = Rig::new();
    let zero = rig.set(0, "zero", false);
    let ninety = rig
      .state
      .add_animation(0, "ninety", false, 0.5)
      .expect("a known animation");
    rig.entry(ninety).mix_duration = 0.0;
    rig.step(0.25);
    assert_eq!(rig.state.current(0), Some(zero));
    close(rig.degrees(), 0.0);
    // The delay is from the previous entry's start; a step past it carries
    // the rest into the new entry
    rig.step(0.5);
    assert_eq!(rig.state.current(0), Some(ninety));
    close(rig.entry(ninety).track_time(), 0.25);
    close(rig.degrees(), 90.0);
    // A delay of 0 or less is measured from the previous entry's end (its
    // duration plus the delay); the field holds the result
    let thirty = rig
      .state
      .add_animation(0, "thirty", false, -0.25)
      .expect("a known animation");
    close(rig.entry(thirty).delay, 0.75);
    rig.entry(thirty).mix_duration = 0.0;
    rig.step(0.25);
    assert_eq!(rig.state.current(0), Some(ninety));
    rig.step(0.25);
    assert_eq!(rig.state.current(0), Some(thirty));
    close(rig.degrees(), 30.0);
    // On an empty track the delay counts from the call
    rig.state.clear(1);
    let layer = rig
      .state
      .add_animation(1, "ninety", true, 0.3)
      .expect("a known animation");
    rig.step(0.2);
    assert_eq!(rig.state.current(1), None);
    close(rig.degrees(), 30.0);
    rig.step(0.2);
    assert_eq!(rig.state.current(1), Some(layer));
    close(rig.degrees(), 90.0);
    // With no delay it is current at once, as if set
    let at_once = rig.add(2, "thirty", true, 0.0);
    assert_eq!(rig.state.current(2), Some(at_once));
    // A looping entry's end is the end of the loop it is in when the call
    // is made: 2.25 s into a 1 s loop that is at 3 s, so half a second
    // before it is at 2.5 s
    let mut rig = Rig::new();
    let zero = rig.set(0, "zero", true);
    rig.step(2.25);
    let after = rig.add(0, "ninety", false, -0.5);
    close(rig.entry(after).delay, 2.5);
    rig.step(0.125);
    assert_eq!(rig.state.current(0), Some(zero));
    rig.step(0.25);
    assert_eq!(rig.state.current(0), Some(after));
    close(rig.entry(after).track_time(), 0.125);
  }

  #[test]
  fn events_fire_once_across_loops_large_steps_and_time_scales() {
    let mut rig = Rig::new();
    rig.set(0, "halves", true);
    let mut times = Vec::new();
    let mut fired_steps = Vec::new();
    // (dt, time scale): small steps, a stopped clock, triple speed, a step
    // of 2.5 durations, a pause; 4.1 s of animation in all
    let steps = [
      (0.1, 1.0),
      (0.1, 1.0),
      (0.1, 1.0),
      (0.2, 0.0),
      (0.1, 3.0),
      (2.5, 1.0),
      (0.0, 1.0),
      (0.15, 3.0),
      (0.15, 3.0),
      (0.1, 1.0),
    ];
    for (dt, scale) in steps {
      rig.state.time_scale = scale;
      let fired = rig.step(dt);
      fired_steps.push(fired.events.len());
      times.extend(fired.times());
    }
    // Keys at 0 and 0.5 each loop: 0, 0.5, ..., 4.0 is nine keys
    let expected: Vec<f32> = (0..9).map(|i| if i % 2 == 0 { 0.0 } else { 0.5 }).collect();
    assert_eq!(times, expected, "per step {fired_steps:?}");
    // The stopped clock and the pause fire nothing
    assert_eq!(fired_steps[3], 0);
    assert_eq!(fired_steps[6], 0);
    // The long step fires its five keys in time order
    assert_eq!(fired_steps[5], 5);
    // An entry's first step puts it at its time 0, so a key there fires
    // even while the clock is stopped, and only once
    let mut rig = Rig::new();
    rig.state.time_scale = 0.0;
    rig.set(0, "halves", true);
    assert_eq!(rig.step(0.1).times(), vec![0.0]);
    assert_eq!(rig.step(0.1).times(), Vec::<f32>::new());
    rig.state.time_scale = 1.0;
    assert_eq!(rig.step(0.6).times(), vec![0.5]);
  }

  #[test]
  fn events_from_several_tracks_come_in_time_order() {
    let mut rig = Rig::new();
    rig.set(0, "halves", true);
    let late = rig
      .state
      .add_animation(1, "ticks", true, 0.25)
      .expect("a known animation");
    let fired = rig.step(0.6);
    // Track 0 at 0 and 0.5; track 1 starts 0.25 in, its keys at 0.25 to
    // 0.55 of the step
    let order: Vec<(usize, f32)> = fired
      .events
      .iter()
      .map(|event| (event.track, event.time))
      .collect();
    let expected = [(0, 0.0), (1, 0.0), (1, 0.1), (1, 0.2), (0, 0.5), (1, 0.3)];
    assert_eq!(order.len(), expected.len(), "{order:?}");
    for ((track, time), (want_track, want_time)) in order.iter().zip(expected) {
      assert_eq!(*track, want_track, "{order:?}");
      close(*time, want_time);
    }
    assert!(rig.state.entry(late).is_some());
  }

  #[test]
  fn a_mixing_out_entry_stops_firing_past_its_event_threshold() {
    // Keys every 0.1 s; replaced 0.05 s in by a 0.4 s mix. A threshold of
    // 0.5 lets the old entry fire until the mix is half done, 0.2 s later
    for steps in [vec![0.1; 5], vec![0.5]] {
      let mut rig = Rig::new();
      let ticks = rig.set(0, "ticks", true);
      assert_eq!(rig.step(0.05).times(), vec![0.0]);
      let zero = rig.set(0, "zero", true);
      rig.entry(zero).mix_duration = 0.4;
      rig.entry(ticks).event_threshold = 0.5;
      let mut times = Vec::new();
      for dt in steps {
        times.extend(rig.step(dt).times());
      }
      assert_eq!(times.len(), 2, "{times:?}");
      close(times[0], 0.1);
      close(times[1], 0.2);
    }
    // At the default threshold, 0, nothing fires once it is replaced
    let mut rig = Rig::new();
    rig.set(0, "ticks", true);
    rig.step(0.05);
    rig.set(0, "zero", true);
    let mut count = 0;
    for _ in 0..5 {
      count += rig.step(0.1).events.len();
    }
    assert_eq!(count, 0);
    // Holding the previous entry freezes its time, so it fires nothing
    let mut rig = Rig::new();
    let ticks = rig.set(0, "ticks", true);
    rig.step(0.05);
    let zero = rig.set(0, "zero", true);
    rig.entry(zero).hold_previous = true;
    rig.entry(ticks).event_threshold = 1.0;
    let before = rig.state.entry(ticks).map(SkeletonTrackEntry::track_time);
    assert_eq!(rig.step(0.1).events.len(), 0);
    assert_eq!(
      rig.state.entry(ticks).map(SkeletonTrackEntry::track_time),
      before
    );
    // One exception at the default threshold: an entry a frame showed
    // (posed with no step) and replaced before its first step still takes
    // that step, mixing out. It starts there as any entry does, so its key
    // at 0 fires, and nothing after it
    let mut rig = Rig::new();
    rig.set(0, "halves", true);
    pose_unadvanced(&mut rig);
    rig.set(0, "zero", true);
    assert_eq!(rig.step(0.1).times(), vec![0.0]);
    assert_eq!(rig.step(0.5).times(), Vec::<f32>::new());
    // Replaced before any frame showed it, it is dropped and fires nothing
    let mut rig = Rig::new();
    rig.step(0.0);
    rig.set(0, "halves", true);
    rig.set(0, "zero", true);
    assert_eq!(rig.step(0.1).times(), Vec::<f32>::new());
  }

  #[test]
  fn track_events_follow_start_interrupt_end_complete_dispose() {
    use SkeletonTrackEventKind::*;
    let mut rig = Rig::new();
    let first = rig.set(0, "short", false);
    assert!(!rig.entry(first).is_complete());
    assert_eq!(rig.step(0.25).kinds(), vec![("short", Start)]);
    assert!(!rig.entry(first).is_complete());
    // Once for a non-looping entry
    assert_eq!(rig.step(0.3).kinds(), vec![("short", Complete)]);
    assert!(rig.entry(first).is_complete());
    assert_eq!(rig.step(0.3).kinds(), vec![]);
    rig.set(0, "ninety", true);
    assert_eq!(
      rig.step(0.1).kinds(),
      vec![("short", Interrupt), ("ninety", Start)]
    );
    // End and Dispose when the mix-out is over
    assert_eq!(
      rig.step(0.1).kinds(),
      vec![("short", End), ("short", Dispose)]
    );
    // Each loop of a looping entry, even several in one step
    assert_eq!(
      rig.step(2.0).kinds(),
      vec![("ninety", Complete), ("ninety", Complete)]
    );
    // And none again for the loops already passed
    assert_eq!(rig.step(0.3).kinds(), vec![]);
    // A queued entry that never starts is only disposed
    rig
      .state
      .add_animation(0, "zero", true, 5.0)
      .expect("a known animation");
    rig.state.clear(0);
    assert_eq!(
      rig.step(0.1).kinds(),
      vec![("ninety", End), ("ninety", Dispose), ("zero", Dispose)]
    );
    // A queued entry interrupts the one it replaces
    let short = rig.set(0, "short", false);
    let zero = rig
      .state
      .add_animation(0, "zero", true, 0.0)
      .expect("a known animation");
    rig.entry(zero).mix_duration = 0.0;
    assert_eq!(
      rig.step(0.6).kinds(),
      vec![
        ("short", Start),
        ("short", Complete),
        ("short", Interrupt),
        ("zero", Start),
        ("short", End),
        ("short", Dispose),
      ]
    );
    assert!(rig.state.entry(short).is_none());
    // A step over more loops than the cap completes the cap's worth
    let mut rig = Rig::new();
    rig.set(0, "ninety", true);
    rig.step(0.5);
    let fired = rig.step(5000.0);
    assert_eq!(fired.kinds().len(), 1000);
    assert!(
      fired
        .kinds()
        .iter()
        .all(|kind| *kind == ("ninety", Complete))
    );
  }

  #[test]
  fn zero_length_animations_and_zero_mixes_are_finite() {
    use SkeletonTrackEventKind::*;
    let mut rig = Rig::new();
    let instant = rig.set(0, "instant", true);
    let fired = rig.step(0.1);
    // A zero-length looping entry completes and fires its key once
    assert_eq!(
      fired.kinds(),
      vec![("instant", Start), ("instant", Complete)]
    );
    assert_eq!(fired.times(), vec![0.0]);
    close(rig.degrees(), 45.0);
    let fired = rig.step(0.1);
    assert_eq!(fired.kinds(), vec![]);
    assert_eq!(fired.times(), Vec::<f32>::new());
    assert!(
      rig
        .state
        .entry(instant)
        .is_some_and(SkeletonTrackEntry::is_complete)
    );
    // Set again, it completes and fires its key once more
    let again = rig.set(0, "instant", true);
    rig.entry(again).mix_duration = 0.0;
    let fired = rig.step(0.1);
    assert_eq!(
      fired.kinds(),
      vec![
        ("instant", Interrupt),
        ("instant", Start),
        ("instant", Complete),
        ("instant", End),
        ("instant", Dispose)
      ]
    );
    assert_eq!(fired.times(), vec![0.0]);
    assert_eq!(rig.step(0.1).times(), Vec::<f32>::new());
    // A zero mix switches in one step
    let zero = rig.set(0, "zero", true);
    rig.entry(zero).mix_duration = 0.0;
    assert_eq!(
      rig.step(0.1).kinds(),
      vec![
        ("instant", Interrupt),
        ("zero", Start),
        ("instant", End),
        ("instant", Dispose)
      ]
    );
    close(rig.degrees(), 0.0);
    // Non-finite and absurd inputs never reach a pose or a time
    let ninety = rig.set(0, "ninety", true);
    rig.entry(ninety).mix_duration = f32::NAN;
    rig.entry(ninety).alpha = f32::NAN;
    rig.entry(ninety).speed = f32::INFINITY;
    rig.entry(ninety).event_threshold = f32::NAN;
    rig.entry(ninety).delay = f32::NAN;
    rig.state.time_scale = f32::INFINITY;
    // The pose and the entry's time are finite after every such step
    let step = |rig: &mut Rig, dt: f32| {
      rig.step(dt);
      let time = rig.state.entry(ninety).map(SkeletonTrackEntry::track_time);
      assert!(rig.finite(), "{dt}: {:?}", rig.pose.bones[0]);
      assert!(time.is_some_and(f32::is_finite), "{dt}: {time:?}");
    };
    step(&mut rig, 0.1);
    rig.state.time_scale = 1.0;
    step(&mut rig, f32::NAN);
    // A non-finite speed holds the entry still
    step(&mut rig, 0.1);
    close(rig.entry(ninety).track_time(), 0.0);
    rig.entry(ninety).speed = 1.0;
    rig.entry(ninety).alpha = 1.0;
    // And so do a negative step and a negative time scale
    step(&mut rig, -1.0);
    rig.state.time_scale = -2.0;
    step(&mut rig, 0.1);
    close(rig.entry(ninety).track_time(), 0.0);
    rig.state.time_scale = 1.0;
    // Times that would overflow hold at the largest float: the second such
    // step would add past it, and a speed of 3 would multiply past it
    step(&mut rig, 1e30);
    step(&mut rig, f32::MAX);
    step(&mut rig, f32::MAX);
    close(rig.entry(ninety).track_time(), f32::MAX);
    rig.entry(ninety).speed = 3.0;
    step(&mut rig, f32::MAX);
    step(&mut rig, f32::INFINITY);
    close(rig.degrees(), 90.0);
  }

  #[test]
  fn a_zero_alpha_layer_does_not_force_its_attachments() {
    let mut rig = Rig::new();
    let swap = rig.set(1, "swap", true);
    rig.entry(swap).alpha = 0.0;
    rig.step(0.1);
    assert_eq!(rig.pose.slot_attachments[0].as_deref(), Some("torso"));
    // Any alpha above 0 sets them: a step cannot be part-applied
    rig.entry(swap).alpha = 0.25;
    rig.step(0.1);
    assert_eq!(rig.pose.slot_attachments[0].as_deref(), Some("fist"));
  }

  #[test]
  fn attachments_belong_to_the_entry_mixing_in() {
    // "swap" keys the body's attachment, "zero" does not: once the
    // incoming entry has weight, the slot shows what it (or the tracks
    // below, or the setup pose) gives it
    let mut rig = Rig::new();
    rig.set(0, "swap", true);
    rig.step(0.1);
    assert_eq!(rig.pose.slot_attachments[0].as_deref(), Some("fist"));
    rig.set(0, "zero", true);
    rig.step(0.0);
    // At 0% of the mix the incoming entry has no weight yet, so the
    // outgoing one still sets the slot
    assert_eq!(rig.pose.slot_attachments[0].as_deref(), Some("fist"));
    rig.step(0.1);
    assert_eq!(rig.pose.slot_attachments[0].as_deref(), Some("torso"));
    rig.step(0.2);
    assert_eq!(rig.pose.slot_attachments[0].as_deref(), Some("torso"));
    // Mixing into "swap", it sets the slot once it has any weight
    rig.set(0, "swap", true);
    rig.step(0.0);
    assert_eq!(rig.pose.slot_attachments[0].as_deref(), Some("torso"));
    rig.step(0.05);
    assert_eq!(rig.pose.slot_attachments[0].as_deref(), Some("fist"));
  }

  #[test]
  fn a_crossfade_keeps_each_bone_turning_one_way() {
    // "sweep" turns the bone from -30 to 30 degrees; "half_turn" holds 180.
    // Half way through, the short way from the sweep to 180 flips from
    // anticlockwise to clockwise; the mix keeps the way it started with
    let mut rig = Rig::new();
    rig.set(0, "sweep", true);
    rig.step(0.0001);
    let turn = rig.set(0, "half_turn", true);
    rig.entry(turn).mix_duration = 1.0;
    let mut last = rig.degrees();
    for _ in 0..20 {
      rig.step(0.05);
      let now = rig.degrees();
      let change = (now - last + 540.0).rem_euclid(360.0) - 180.0;
      assert!(change.abs() < 20.0, "{last} to {now}");
      last = now;
    }
    // At the end it rests at 180
    close((last + 360.0).rem_euclid(360.0), 180.0);
    // Alone at full strength it keeps no memory of the turn, so its next
    // mix starts afresh
    rig.step(0.05);
    assert_eq!(rig.state.tracks[0].chain.len(), 1);
    assert!(rig.entry(turn).turns.is_empty());
  }

  #[test]
  fn reverse_plays_backward_and_fires_events_backward() {
    let mut rig = Rig::new();
    let sweep = rig.set(0, "sweep", false);
    rig.entry(sweep).reverse = true;
    rig.step(0.25);
    // A quarter in, reversed: the animation's time is 0.75
    close(rig.degrees(), 15.0);
    let mut rig = Rig::new();
    let halves = rig.set(0, "halves", false);
    rig.entry(halves).reverse = true;
    let mut times = Vec::new();
    for _ in 0..6 {
      times.extend(rig.step(0.2).times());
    }
    // The key at 0.5 is crossed half way, the key at 0 at the end
    assert_eq!(times, vec![0.5, 0.0]);
    // Looping, each loop backward
    let mut rig = Rig::new();
    let ticks = rig.set(0, "halves", true);
    rig.entry(ticks).reverse = true;
    assert_eq!(rig.step(1.75).times(), vec![0.5, 0.0, 0.5]);
  }

  #[test]
  fn an_unknown_name_warns_once_and_does_nothing() {
    let capture = capture_log();
    let mut rig = Rig::new();
    rig.set(0, "ninety", true);
    rig.step(0.1);
    for _ in 0..3 {
      assert_eq!(rig.state.set_animation(0, "dance", true), None);
      assert_eq!(rig.state.add_animation(0, "dance", true, 0.0), None);
    }
    assert_eq!(capture.containing("dance"), 1);
    rig.step(0.1);
    close(rig.degrees(), 90.0);
    // Per skeleton: another skeleton warns again
    let mut other = Rig::new();
    other.step(0.1);
    assert_eq!(other.state.set_animation(0, "dance", true), None);
    assert_eq!(capture.containing("dance"), 2);
  }

  #[test]
  fn a_call_before_the_data_lands_is_kept() {
    let capture = capture_log();
    // A fresh state has seen no data, so it keeps the calls, and their
    // entries can be changed meanwhile
    let mut state = SkeletonAnimation::new();
    let layer = state
      .set_animation(1, "ninety", true)
      .expect("kept until the data lands");
    assert_eq!(state.current(1), Some(layer));
    if let Some(entry) = state.entry_mut(layer) {
      entry.alpha = 0.5;
    }
    let unknown = state.set_animation(2, "dance", true);
    assert!(unknown.is_some());
    // A kept entry has not started, so it is not complete
    assert!(state.entry(layer).is_some_and(|entry| !entry.is_complete()));
    let mut rig = Rig::new();
    rig.state = state;
    rig.set(0, "zero", true);
    let fired = rig.step(0.1);
    close(rig.degrees(), 45.0);
    assert_eq!(rig.state.current(1), Some(layer));
    assert!(
      fired
        .kinds()
        .contains(&("ninety", SkeletonTrackEventKind::Start))
    );
    // The unknown name warns when the data lands, and does nothing but
    // dispose its entry
    assert_eq!(rig.state.current(2), None);
    assert_eq!(capture.containing("dance"), 1);
    assert!(
      fired
        .kinds()
        .contains(&("dance", SkeletonTrackEventKind::Dispose))
    );
    assert!(unknown.is_some_and(|id| rig.state.entry(id).is_none()));
    // A kept entry's mix comes from the data when it lands, unless it was
    // set meanwhile
    let mut state = SkeletonAnimation::new();
    state.set_animation(0, "zero", true);
    let unset = state
      .add_animation(0, "ninety", true, 0.5)
      .expect("kept until the data lands");
    let set = state
      .add_animation(0, "thirty", true, 0.5)
      .expect("kept until the data lands");
    if let Some(entry) = state.entry_mut(set) {
      entry.mix_duration = 0.4;
    }
    let mut rig = Rig::new();
    rig.state = state;
    rig.step(0.1);
    close(rig.entry(unset).mix_duration, 0.2);
    close(rig.entry(set).mix_duration, 0.4);
  }

  #[test]
  fn new_data_keeps_tracks_by_animation_name() {
    use SkeletonTrackEventKind::*;
    // The same skeleton with its animations in another order, and without
    // "slide"
    let reloaded = |data: &SkeletonData| {
      let mut builder = SkeletonData::builder()
        .bone("root", None, BoneSetup::default())
        .slot("body", "root", SlotSetup::default());
      for name in ["thirty", "zero", "ninety"] {
        let animation = data.animation(name).expect("in the data").clone();
        builder = builder.animation(animation);
      }
      builder.build().expect("a valid skeleton")
    };
    let mut rig = Rig::new();
    rig.set(0, "ninety", true);
    rig.set(1, "slide", true);
    rig.step(0.3);
    rig.reload(reloaded(&rig.data));
    let capture = capture_log();
    let fired = rig.step(0.1);
    close(rig.degrees(), 90.0);
    close(rig.pose.bones[0].x, 0.0);
    assert_eq!(rig.state.current(1), None);
    assert_eq!(fired.kinds(), vec![("slide", End), ("slide", Dispose)]);
    assert_eq!(capture.containing("slide"), 1);
    let time = rig.state.current(0).and_then(|id| rig.state.entry(id));
    close(time.map_or(0.0, SkeletonTrackEntry::track_time), 0.4);
    // A gone animation that is only mixing out or queued is dropped, and
    // the track plays on
    let mut rig = Rig::new();
    rig.set(0, "slide", true);
    rig.step(0.1);
    let thirty = rig.set(0, "thirty", true);
    let queued = rig.add(0, "slide", true, 5.0);
    rig.step(0.1);
    rig.reload(reloaded(&rig.data));
    let fired = rig.step(0.1);
    assert_eq!(rig.state.current(0), Some(thirty));
    assert!(rig.state.entry(queued).is_none());
    assert_eq!(
      fired.kinds(),
      vec![("slide", End), ("slide", Dispose), ("slide", Dispose)]
    );
    close(rig.degrees(), 30.0);
    close(rig.entry(thirty).track_time(), 0.2);
    assert_eq!(capture.containing("slide"), 2);
    // A track whose current animation is gone is cleared whole: the entry
    // it was mixing from does not come back
    let mut rig = Rig::new();
    rig.set(0, "ninety", true);
    rig.step(0.1);
    rig.set(0, "slide", true);
    rig.step(0.1);
    rig.reload(reloaded(&rig.data));
    let fired = rig.step(0.1);
    assert_eq!(rig.state.current(0), None);
    assert_eq!(
      fired.kinds(),
      vec![
        ("slide", End),
        ("slide", Dispose),
        ("ninety", End),
        ("ninety", Dispose),
      ]
    );
    close(rig.degrees(), 0.0);
    // A reload leaves a started entry's time alone: its start is not
    // applied again. "ninety", started at 0.5 and stepped to 0.8, reads
    // 0.8 once the new data is taken up, goes on to 0.9, and is told no
    // second Start
    let mut rig = Rig::new();
    let ninety = rig.set(0, "ninety", true);
    rig.entry(ninety).start = 0.5;
    rig.step(0.3);
    close(rig.entry(ninety).track_time(), 0.8);
    rig.reload(reloaded(&rig.data));
    pose_unadvanced(&mut rig);
    close(rig.entry(ninety).track_time(), 0.8);
    let fired = rig.step(0.1);
    close(rig.entry(ninety).track_time(), 0.9);
    assert_eq!(fired.kinds(), vec![]);
    close(rig.degrees(), 90.0);
  }

  #[test]
  fn a_crossfade_does_not_dip_toward_what_is_under_it() {
    // Both animations key the bone's rotation, so the mix is a plain blend
    // of the two, with none of the setup pose (0 degrees) in it
    let mut rig = Rig::new();
    rig.set(0, "thirty", true);
    rig.step(0.1);
    rig.set(0, "ninety", true);
    rig.step(0.1);
    close(rig.degrees(), 60.0);
    // On a layer, each entry weighs its alpha times its share of the mix:
    // at half alpha and half the mix a quarter each, over track 0's 0
    let mut rig = Rig::new();
    rig.set(0, "zero", true);
    let from = rig.set(1, "ninety", true);
    rig.entry(from).alpha = 0.5;
    rig.step(0.1);
    close(rig.degrees(), 45.0);
    let to = rig.set(1, "thirty", true);
    rig.entry(to).alpha = 0.5;
    rig.step(0.1);
    close(rig.degrees(), 0.25 * 90.0 + 0.25 * 30.0);
    // A property the incoming animation does not key fades to what is
    // under the track, while what it does key fades in from there
    let mut rig = Rig::new();
    rig.set(0, "slide", true);
    rig.step(0.1);
    close(rig.pose.bones[0].x, 10.0);
    rig.set(0, "ninety", true);
    rig.step(0.1);
    close(rig.pose.bones[0].x, 5.0);
    close(rig.degrees(), 45.0);
    // An incoming entry that adds replaces nothing, so what the outgoing
    // one keys fades the same way while the addition fades in: half of 90
    // plus half of 30
    let mut rig = Rig::new();
    rig.set(0, "ninety", true);
    rig.step(0.1);
    let add = rig.set(0, "thirty", true);
    rig.entry(add).mix_blend = SkeletonMixBlend::Add;
    rig.step(0.1);
    close(rig.degrees(), 45.0 + 15.0);
    // Three in a chain, all keying the rotation: 90 to 30 a quarter done
    // is 75; then with that mix half done and a mix to 0 a quarter done,
    // the weights are 0.5 x 0.75, 0.5 x 0.75 and 0.25
    let mut rig = Rig::new();
    rig.set(0, "ninety", true);
    rig.step(0.1);
    let thirty = rig.set(0, "thirty", true);
    rig.entry(thirty).mix_duration = 0.4;
    rig.step(0.1);
    close(rig.degrees(), 75.0);
    let zero = rig.set(0, "zero", true);
    rig.entry(zero).mix_duration = 0.4;
    rig.step(0.1);
    close(rig.degrees(), 0.375 * 90.0 + 0.375 * 30.0);
    // The same chain ending in an animation that does not key the
    // rotation: the two older ones keep their shares of the 0.75 left, the
    // rest fading to the setup pose
    let mut rig = Rig::new();
    rig.set(0, "ninety", true);
    rig.step(0.1);
    let thirty = rig.set(0, "thirty", true);
    rig.entry(thirty).mix_duration = 0.4;
    rig.step(0.1);
    let slide = rig.set(0, "slide", true);
    rig.entry(slide).mix_duration = 0.4;
    rig.step(0.1);
    close(rig.degrees(), 0.375 * 90.0 + 0.375 * 30.0);
    close(rig.pose.bones[0].x, 2.5);
    // The two documented dips. A combined translate is not covered by a
    // translate x alone: its x fades from 10 to 5, and the incoming 10
    // blends half way back
    let mut rig = Rig::new();
    rig.set(0, "shift", true);
    rig.step(0.1);
    rig.set(0, "slide", true);
    rig.step(0.1);
    close(rig.pose.bones[0].x, 7.5);
    close(rig.pose.bones[0].y, 5.0);
    // And past a newer entry that does not key a property, an older one
    // fades as if nothing newer keyed it: "slide", "thirty" half mixed in,
    // then "slide" again a quarter in leave x at 10 x 0.5 x 0.75, blended
    // a quarter of the way to 10 (5.3125, where no dip would give 6.25)
    let mut rig = Rig::new();
    rig.set(0, "slide", true);
    rig.step(0.1);
    let thirty = rig.set(0, "thirty", true);
    rig.entry(thirty).mix_duration = 0.4;
    rig.step(0.1);
    let slide = rig.set(0, "slide", true);
    rig.entry(slide).mix_duration = 0.4;
    rig.step(0.1);
    close(rig.pose.bones[0].x, 3.75 + (10.0 - 3.75) * 0.25);
  }

  #[test]
  fn an_entry_s_speed_scales_its_time_but_not_its_mix() {
    let mut rig = Rig::new();
    let sweep = rig.set(0, "sweep", false);
    rig.entry(sweep).speed = 2.0;
    rig.step(0.25);
    // Half way through at double speed: the sweep from -30 to 30 degrees
    // is at 0
    close(rig.entry(sweep).track_time(), 0.5);
    close(rig.degrees(), 0.0);
    // The skeleton's time scale multiplies it
    rig.state.time_scale = 0.5;
    rig.step(0.25);
    close(rig.entry(sweep).track_time(), 0.75);
    close(rig.degrees(), 15.0);
    // A mix runs on the skeleton's time, whatever the entry's speed
    let mut rig = Rig::new();
    rig.set(0, "zero", true);
    rig.step(0.1);
    let ninety = rig.set(0, "ninety", true);
    rig.entry(ninety).speed = 4.0;
    rig.step(0.1);
    close(rig.entry(ninety).track_time(), 0.4);
    close(rig.degrees(), 45.0);
    rig.state.time_scale = 0.5;
    rig.step(0.1);
    close(rig.degrees(), 67.5);
  }

  #[test]
  fn an_entry_mixes_in_over_the_data_s_mix_for_its_pair() {
    let mut rig = Rig::new();
    rig.set(0, "slide", true);
    rig.step(0.1);
    // "slide" to "thirty" has a mix of its own; the way back takes the
    // default
    let thirty = rig.set(0, "thirty", true);
    close(rig.entry(thirty).mix_duration, 0.5);
    rig.step(0.1);
    let slide = rig.set(0, "slide", true);
    close(rig.entry(slide).mix_duration, 0.2);
    // A queued entry takes the mix from the entry queued before it
    let mut rig = Rig::new();
    rig.set(0, "slide", true);
    rig.step(0.1);
    let thirty = rig.add(0, "thirty", true, 0.0);
    let slide = rig.add(0, "slide", true, 0.0);
    close(rig.entry(thirty).mix_duration, 0.5);
    close(rig.entry(slide).mix_duration, 0.2);
  }

  #[test]
  fn an_entry_replaced_before_it_shows_is_dropped() {
    use SkeletonTrackEventKind::*;
    let mut rig = Rig::new();
    rig.set(0, "zero", true);
    rig.step(0.1);
    // Two calls in one frame: the first never showed, so the second mixes
    // from the entry that did
    let unseen = rig.set(0, "half_turn", true);
    rig.set(0, "ninety", true);
    assert!(rig.state.entry(unseen).is_none());
    let fired = rig.step(0.1);
    close(rig.degrees(), 45.0);
    assert_eq!(
      fired.kinds(),
      vec![
        ("zero", Interrupt),
        ("half_turn", Start),
        ("half_turn", Interrupt),
        ("ninety", Start),
        ("half_turn", End),
        ("half_turn", Dispose),
      ]
    );
    // The empty animation stays, so an entry set in the same frame as
    // set_empty mixes in from nothing: once the data is known and before,
    // and whether or not something was queued after the empty animation
    // (which the set drops)
    for (landed, queue) in [(true, false), (true, true), (false, false), (false, true)] {
      let mut rig = Rig::new();
      if landed {
        rig.step(0.1);
      }
      rig.state.set_empty(1, 0.0);
      let queued = queue.then(|| rig.add(1, "thirty", true, 5.0));
      let ninety = rig.set(1, "ninety", true);
      assert_eq!(rig.state.current(1), Some(ninety));
      assert!(queued.is_none_or(|id| rig.state.entry(id).is_none()));
      rig.step(0.1);
      close(rig.degrees(), 45.0);
      rig.step(0.1);
      close(rig.degrees(), 90.0);
    }
  }

  #[test]
  fn an_entry_mixing_out_completes_no_more() {
    use SkeletonTrackEventKind::*;
    let mut rig = Rig::new();
    rig.set(0, "short", true);
    assert_eq!(rig.step(0.4).kinds(), vec![("short", Start)]);
    let zero = rig.set(0, "zero", true);
    rig.entry(zero).mix_duration = 1.0;
    // "short" passes the end of its 0.5 s loop twice while it mixes out
    assert_eq!(
      rig.step(0.9).kinds(),
      vec![("short", Interrupt), ("zero", Start)]
    );
  }

  #[test]
  fn set_animation_and_clear_drop_what_is_queued() {
    use SkeletonTrackEventKind::*;
    let mut rig = Rig::new();
    rig.set(0, "zero", true);
    let queued = rig.add(0, "thirty", true, 5.0);
    rig.step(0.1);
    // Setting an animation disposes the queue, which never started
    rig.set(0, "ninety", true);
    assert!(rig.state.entry(queued).is_none());
    assert_eq!(
      rig.step(0.1).kinds(),
      vec![("thirty", Dispose), ("zero", Interrupt), ("ninety", Start)]
    );
    // Clearing during the mix ends both entries at once, the newest first,
    // and disposes the queue
    rig.add(0, "thirty", true, 5.0);
    rig.state.clear(0);
    assert_eq!(
      rig.step(0.1).kinds(),
      vec![
        ("ninety", End),
        ("ninety", Dispose),
        ("zero", End),
        ("zero", Dispose),
        ("thirty", Dispose),
      ]
    );
    assert_eq!(rig.state.current(0), None);
    close(rig.degrees(), 0.0);
  }

  #[test]
  fn several_queued_entries_can_start_in_one_step() {
    use SkeletonTrackEventKind::*;
    let mut rig = Rig::new();
    rig.set(0, "short", false);
    // "ninety" at the end of "short" (0.5 s), "thirty" 0.25 s into it
    let ninety = rig.add(0, "ninety", false, 0.0);
    let thirty = rig.add(0, "thirty", false, 0.25);
    for id in [ninety, thirty] {
      rig.entry(id).mix_duration = 0.0;
    }
    let fired = rig.step(1.0);
    assert_eq!(rig.state.current(0), Some(thirty));
    close(rig.entry(thirty).track_time(), 0.25);
    close(rig.degrees(), 30.0);
    assert_eq!(
      fired.kinds(),
      vec![
        ("short", Start),
        ("short", Complete),
        ("short", Interrupt),
        ("ninety", Start),
        ("ninety", Interrupt),
        ("thirty", Start),
        ("short", End),
        ("short", Dispose),
        ("ninety", End),
        ("ninety", Dispose),
      ]
    );
    // An entry that starts in a step has what was left of the step, and
    // one that starts behind it in the same step has no more than that.
    // "ninety", started 0.75 into itself, takes over from "short" with
    // 0.02 s of a 0.12 s step left, and "thirty", due 0.5 s into "ninety",
    // is due at once: it gets those 0.02 s, not the step
    let mut rig = Rig::new();
    rig.set(0, "short", false);
    let ninety = rig.add(0, "ninety", false, 0.0);
    rig.entry(ninety).start = 0.75;
    let thirty = rig.add(0, "thirty", false, 0.5);
    rig.step(0.4);
    rig.step(0.12);
    assert_eq!(rig.state.current(0), Some(thirty));
    close(rig.entry(ninety).track_time(), 0.77);
    close(rig.entry(thirty).track_time(), 0.02);
    // Its mix has run as long: a tenth of the data's 0.2 s
    close(rig.state.mix_progress(0).unwrap_or(f32::NAN), 0.1);
  }

  #[test]
  fn a_later_call_drops_the_calls_kept_for_its_track() {
    use SkeletonTrackEventKind::*;
    let kept = "kept until the data lands";
    let mut state = SkeletonAnimation::new();
    // set_animation, over a kept animation and what was queued after it
    let first = state.set_animation(0, "ninety", true).expect(kept);
    let queued = state.add_animation(0, "zero", true, 0.0).expect(kept);
    let second = state.set_animation(0, "thirty", true).expect(kept);
    assert!(state.entry(first).is_none());
    assert!(state.entry(queued).is_none());
    assert_eq!(state.current(0), Some(second));
    // set_empty
    let faded = state.set_animation(1, "ninety", true).expect(kept);
    state.set_empty(1, 0.0);
    assert!(state.entry(faded).is_none());
    assert_eq!(state.current(1), None);
    // clear
    let cleared = state.set_animation(2, "ninety", true).expect(kept);
    state.clear(2);
    assert!(state.entry(cleared).is_none());
    assert_eq!(state.current(2), None);
    // Each dropped entry is disposed, in the order dropped, and only what
    // is left is made when the data lands
    let mut rig = Rig::new();
    rig.state = state;
    let fired = rig.step(0.1);
    close(rig.degrees(), 30.0);
    assert_eq!(
      fired.kinds(),
      vec![
        ("ninety", Dispose),
        ("zero", Dispose),
        ("ninety", Dispose),
        ("ninety", Dispose),
        ("thirty", Start),
        ("<empty>", Start),
        ("<empty>", End),
        ("<empty>", Dispose),
      ]
    );
    let disposed: Vec<SkeletonTrackEntryId> = fired
      .track
      .iter()
      .filter(|event| event.kind == Dispose)
      .map(|event| event.entry)
      .take(4)
      .collect();
    assert_eq!(disposed, vec![first, queued, faded, cleared]);
  }

  #[test]
  fn a_track_past_the_last_warns_once_and_does_nothing() {
    let capture = capture_log();
    let past = SkeletonAnimation::MAX_TRACKS;
    // Before the data lands, and after
    let mut rig = Rig::new();
    assert_eq!(rig.state.set_animation(past, "ninety", true), None);
    rig.step(0.1);
    assert_eq!(rig.state.set_animation(past, "ninety", true), None);
    assert_eq!(
      rig.state.add_animation(usize::MAX, "ninety", true, 0.0),
      None
    );
    rig.state.set_empty(usize::MAX, 0.2);
    rig.state.clear(usize::MAX);
    assert_eq!(rig.state.current(past), None);
    rig.step(0.1);
    close(rig.degrees(), 0.0);
    assert_eq!(capture.containing("past the last"), 1);
    // The last track plays
    assert!(rig.state.set_animation(past - 1, "ninety", true).is_some());
    rig.step(0.1);
    close(rig.degrees(), 90.0);
  }

  #[test]
  fn stepped_keys_stay_with_the_outgoing_entry_until_the_incoming_has_weight() {
    // "grab" and "wave" both key the body's attachment and the draw order.
    // A queued entry that starts exactly on its delay has mixed in 0%: on
    // that step the outgoing entry still sets them, and from the next the
    // incoming one does
    let mut rig = Rig::new();
    rig.set(0, "grab", false);
    let wave = rig.add(0, "wave", false, 0.5);
    rig.step(0.25);
    assert_eq!(rig.shown(), (Some("fist"), vec![2, 1, 0]));
    rig.step(0.25);
    assert_eq!(rig.state.current(0), Some(wave));
    assert_eq!(rig.entry(wave).mix_time, 0.0);
    assert_eq!(rig.shown(), (Some("fist"), vec![2, 1, 0]));
    rig.step(0.05);
    assert_eq!(rig.shown(), (Some("palm"), vec![1, 0, 2]));
    // The same while the skeleton's clock is stopped after a set_animation,
    // for as long as it is
    let mut rig = Rig::new();
    rig.set(0, "grab", true);
    rig.step(0.1);
    rig.state.time_scale = 0.0;
    rig.set(0, "wave", true);
    for _ in 0..3 {
      rig.step(0.1);
      assert_eq!(rig.shown(), (Some("fist"), vec![2, 1, 0]));
    }
    rig.state.time_scale = 1.0;
    rig.step(0.05);
    assert_eq!(rig.shown(), (Some("palm"), vec![1, 0, 2]));
    // An incoming entry whose own alpha is 0 never has weight: the outgoing
    // one sets them while it lasts, and then nothing does
    let mut rig = Rig::new();
    rig.set(0, "grab", true);
    rig.step(0.1);
    let wave = rig.set(0, "wave", true);
    rig.entry(wave).alpha = 0.0;
    rig.step(0.1);
    assert_eq!(rig.shown(), (Some("fist"), vec![2, 1, 0]));
    rig.step(0.1);
    assert_eq!(rig.state.tracks[0].chain.len(), 1);
    assert_eq!(rig.shown(), (Some("torso"), vec![0, 1, 2]));
  }

  #[test]
  fn a_timeline_before_its_first_key_does_not_hold_the_outgoing_entry_up() {
    // "late" keys the rotation from 0.5 s only. Mixing into it over 0.2 s,
    // nothing replaces the outgoing 90 degrees, so it fades to the setup
    // pose in step with the mix (90, 45, 0) and nothing pops when the mix
    // ends
    let mut rig = Rig::new();
    rig.set(0, "ninety", true);
    rig.step(0.1);
    rig.set(0, "late", false);
    rig.step(0.0);
    close(rig.degrees(), 90.0);
    rig.step(0.1);
    close(rig.degrees(), 45.0);
    rig.step(0.1);
    close(rig.degrees(), 0.0);
    rig.step(0.1);
    close(rig.degrees(), 0.0);
    // The key itself, 0.55 s in
    rig.step(0.25);
    close(rig.degrees(), 30.0);
    // Reached mid-mix: over a 1 s mix the key at 0.5 s comes at half the
    // mix. The step before, the outgoing entry is fading alone (90 x 0.75);
    // on it, the key's 30 degrees takes the incoming entry's share (90 x
    // 0.5 + 30 x 0.5), the animation's own step weighted by the mix
    let mut rig = Rig::new();
    rig.set(0, "ninety", true);
    rig.step(0.1);
    let late = rig.set(0, "late", false);
    rig.entry(late).mix_duration = 1.0;
    rig.step(0.25);
    close(rig.degrees(), 67.5);
    rig.step(0.25);
    close(rig.degrees(), 60.0);
    rig.step(0.25);
    close(rig.degrees(), 45.0);
    rig.step(0.25);
    close(rig.degrees(), 30.0);
  }

  #[test]
  fn a_track_mixes_from_at_most_fifteen_entries() {
    use SkeletonTrackEventKind::*;
    // With the clock stopped no mix finishes, so every set_animation adds
    // to the chain
    let names = ["zero", "ninety", "thirty", "half_turn"];
    let mut rig = Rig::new();
    rig.state.time_scale = 0.0;
    let mut ids = Vec::new();
    for round in 0..MAX_CHAIN {
      ids.push(rig.set(0, names[round % names.len()], true));
      rig.step(0.1);
    }
    assert_eq!(rig.state.tracks[0].chain.len(), MAX_CHAIN);
    // One more, and the oldest ends
    rig.set(0, "slide", true);
    let fired = rig.step(0.1);
    assert_eq!(rig.state.tracks[0].chain.len(), MAX_CHAIN);
    assert!(rig.state.entry(ids[0]).is_none());
    assert!(rig.state.entry(ids[1]).is_some());
    assert_eq!(
      fired.kinds(),
      vec![
        ("half_turn", Interrupt),
        ("slide", Start),
        ("zero", End),
        ("zero", Dispose),
      ]
    );
    // However many more
    let mut last = None;
    for round in 0..40 {
      last = Some(rig.set(0, names[round % names.len()], true));
      rig.step(0.1);
      assert_eq!(rig.state.tracks[0].chain.len(), MAX_CHAIN);
    }
    assert_eq!(rig.state.current(0), last);
  }

  /// The weight the oldest entry of a full chain has on the last step it is
  /// applied, when a new entry joins every step of `dt` with a mix of `mix`
  /// seconds: the root's rotation with the oldest at 90 degrees, less the
  /// same with it at 0, over 90
  fn weight_the_cap_ends(mix: f32, dt: f32) -> f32 {
    let run = |oldest: &str| {
      let mut rig = Rig::new();
      for round in 0..MAX_CHAIN {
        let name = if round == 0 { oldest } else { "thirty" };
        let id = rig.set(0, name, true);
        rig.entry(id).mix_duration = mix;
        rig.step(dt);
      }
      assert_eq!(rig.state.tracks[0].chain.len(), MAX_CHAIN);
      rig.degrees()
    };
    (run("ninety") - run("zero")) / 90.0
  }

  #[test]
  fn the_entry_the_cap_ends_has_little_weight_left() {
    // The worst ordinary case: a state machine that flickers, setting a new
    // animation every step at 60 Hz. The oldest of a full chain then has 15
    // newer entries, 1 to 15 steps into their mixes, and weighs the product
    // of what each has left to mix
    let dt = 1.0 / 60.0;
    let expected = |mix: f32| -> f32 {
      (1..MAX_CHAIN)
        .map(|steps| 1.0 - steps as f32 * dt / mix)
        .product()
    };
    // Under 1% for mixes up to half a second (a mix shorter than a quarter
    // second is over before the chain fills)
    let half_second = weight_the_cap_ends(0.5, dt);
    assert!((half_second - expected(0.5)).abs() < 1e-4, "{half_second}");
    assert!(half_second < 0.01, "{half_second}");
    assert!(weight_the_cap_ends(0.3, dt) < half_second);
    // And about 11% at a second
    let second = weight_the_cap_ends(1.0, dt);
    assert!((second - expected(1.0)).abs() < 1e-4, "{second}");
    assert!((0.10..0.12).contains(&second), "{second}");
  }

  #[test]
  fn an_entry_the_cap_ends_in_a_step_still_fires_that_step_s_keys() {
    use SkeletonTrackEventKind::*;
    // "ticks" keys an event every 0.1 s, and fires through its whole
    // mix-out (threshold 1). Fifteen entries replace it, 0.012 s apart, with
    // mixes too long to finish; then a queued entry starts inside a step
    let dt = 0.012;
    let mut rig = Rig::new();
    let ticks = rig.set(0, "ticks", true);
    rig.entry(ticks).event_threshold = 1.0;
    let mut times = rig.step(dt).times();
    for _ in 1..MAX_CHAIN {
      let zero = rig.set(0, "zero", true);
      rig.entry(zero).mix_duration = 100.0;
      times.extend(rig.step(dt).times());
    }
    assert_eq!(rig.state.tracks[0].chain.len(), MAX_CHAIN);
    // 16 steps: 0.192 s, past the keys at 0 and 0.1
    assert_eq!(times.len(), 2, "{times:?}");
    let queued = rig.add(0, "ninety", true, 0.0);
    rig.entry(queued).delay = 0.018;
    rig.entry(queued).mix_duration = 100.0;
    // This step takes "ticks" from 0.192 s to 0.204 s, over its key at
    // 0.2 s, and starts the queued entry, which ends "ticks" as the
    // seventeenth of the chain: the key still fires
    let fired = rig.step(dt);
    assert_eq!(rig.state.current(0), Some(queued));
    assert_eq!(rig.state.tracks[0].chain.len(), MAX_CHAIN);
    assert!(rig.state.entry(ticks).is_none());
    assert_eq!(fired.events.len(), 1, "{:?}", fired.events);
    assert_eq!(&*fired.events[0].animation, "ticks");
    close(fired.events[0].time, 0.2);
    assert_eq!(
      fired.kinds(),
      vec![
        ("zero", Interrupt),
        ("ninety", Start),
        ("ticks", End),
        ("ticks", Dispose),
      ]
    );
  }

  #[test]
  fn an_outgoing_weight_holds_when_a_middle_entry_reaches_its_first_key() {
    // A chain of three, all keying the root's rotation: the oldest (90 or 0
    // degrees), "late" (30 degrees, from its key at 0.5 s only) and -60
    // degrees, each mix held at half. Returns the rotation before "late"
    // reaches its key, and after
    let run = |oldest: &str| {
      let mut rig = Rig::new();
      rig.set(0, oldest, true);
      rig.step(0.1);
      let late = rig.set(0, "late", false);
      rig.entry(late).mix_duration = 0.4;
      rig.step(0.1);
      let newest = rig.set(0, "minus_sixty", true);
      rig.entry(newest).mix_duration = 0.2;
      rig.step(0.1);
      // "late" is 0.2 s in, before its key, and both mixes are half done
      let before = rig.degrees();
      // Four times the speed takes "late" to 0.6 s, past its key, while
      // longer mixes hold both at half
      rig.entry(late).speed = 4.0;
      rig.entry(late).mix_duration = 0.6;
      rig.entry(newest).mix_duration = 0.4;
      rig.step(0.1);
      assert_eq!(rig.state.tracks[0].chain.len(), 3);
      close(rig.entry(late).track_time(), 0.6);
      (before, rig.degrees())
    };
    let (before, after) = run("ninety");
    let (before_without, after_without) = run("zero");
    // The oldest weighs (1 - 0.5) x (1 - 0.5) on both sides of the key: it
    // does not step up when the entry that replaced it starts to key
    close((before - before_without) / 90.0, 0.25);
    close((after - after_without) / 90.0, 0.25);
    // Before: 0.25 x 90 + 0.5 x -60. After, "late" has its share too:
    // 0.25 x 90 + 0.25 x 30 + 0.5 x -60. The pose moves by the key's own
    // 30 degrees at that share, and nothing else
    close(before, -7.5);
    close(after, 0.0);
  }

  #[test]
  fn kept_calls_are_capped_with_one_warning() {
    let capture = capture_log();
    let mut state = SkeletonAnimation::new();
    let mut made = 0;
    for _ in 0..MAX_KEPT + 50 {
      if state.add_animation(0, "ninety", true, 0.0).is_some() {
        made += 1;
      }
    }
    assert_eq!(made, MAX_KEPT);
    assert_eq!(state.kept.len(), MAX_KEPT);
    assert_eq!(capture.containing("waiting for its data"), 1);
    // A call on another track is refused too; one that replaces its track's
    // kept calls makes room for itself
    assert_eq!(state.set_animation(1, "ninety", true), None);
    state.set_empty(1, 0.0);
    assert_eq!(state.kept.len(), MAX_KEPT);
    assert!(state.set_animation(0, "ninety", true).is_some());
    assert_eq!(state.kept.len(), 1);
    assert_eq!(capture.containing("waiting for its data"), 1);
  }

  /// How many of `fired`'s track events are of `kind`
  fn told(fired: &Fired, kind: SkeletonTrackEventKind) -> usize {
    fired
      .track
      .iter()
      .filter(|event| event.kind == kind)
      .count()
  }

  #[test]
  fn a_track_queues_at_most_sixty_four_entries() {
    use SkeletonTrackEventKind::*;
    let capture = capture_log();
    let mut rig = Rig::new();
    rig.step(0.0);
    rig.set(0, "zero", false);
    // A game that queues the same animation every step, 1,000 steps at
    // 60 Hz: each entry is due at the end of the one before it, a second
    // on, so they start far slower than they are asked for. The queue
    // fills, and a call it has no room for is refused and tells nothing
    let (mut made, mut refused, mut started, mut told_in_all) = (0, 0, 0, 0);
    for _ in 0..1000 {
      match rig.state.add_animation(0, "ninety", false, 0.0) {
        Some(_) => made += 1,
        None => refused += 1,
      }
      let lane = &rig.state.tracks[0];
      assert!(lane.queue.len() <= MAX_QUEUE, "queued {}", lane.queue.len());
      let fired = rig.step(1.0 / 60.0);
      assert!(rig.state.tracks[0].chain.len() <= 2);
      started += told(&fired, Start);
      told_in_all += fired.track.len();
    }
    assert_eq!(rig.state.tracks[0].queue.len(), MAX_QUEUE);
    // One a second started, sixteen in all, and each start made room for
    // one more
    assert_eq!(made, MAX_QUEUE + 16);
    assert_eq!(refused, 1000 - made);
    assert_eq!(capture.containing("queued"), 1);
    // When the calls stop the queue plays out, and every entry that was
    // taken starts once: nothing is told for a call that was refused
    for _ in 0..70 {
      let fired = rig.step(1.0);
      started += told(&fired, Start);
      told_in_all += fired.track.len();
    }
    assert!(rig.state.tracks[0].queue.is_empty());
    assert_eq!(rig.state.tracks[0].chain.len(), 1);
    assert_eq!(started, made + 1);
    // Start, Complete, Interrupt, End and Dispose for each but the last
    assert_eq!(told_in_all, 5 * made + 2);
    // Calls kept until the data lands fill the queue the same way: of 100
    // on one track the first is current at once, 64 are queued, and the
    // rest are disposed, each handle with it
    let mut state = SkeletonAnimation::new();
    let kept: Vec<SkeletonTrackEntryId> = (0..100)
      .filter_map(|_| state.add_animation(0, "ninety", false, 0.0))
      .collect();
    assert_eq!(kept.len(), 100);
    let mut rig = Rig::new();
    rig.state = state;
    let fired = rig.step(0.1);
    assert_eq!(rig.state.current(0), Some(kept[0]));
    assert_eq!(rig.state.tracks[0].queue.len(), MAX_QUEUE);
    assert_eq!(told(&fired, Dispose), 35);
    assert!(kept[65..].iter().all(|id| rig.state.entry(*id).is_none()));
    assert!(kept[..65].iter().all(|id| rig.state.entry(*id).is_some()));
    assert_eq!(capture.containing("queued"), 2);
  }

  #[test]
  fn set_empty_again_while_a_track_fades_out_changes_nothing() {
    use SkeletonTrackEventKind::*;
    let mut rig = Rig::new();
    rig.set(0, "ninety", true);
    rig.step(0.1);
    // The second call finds the empty animation current with nothing
    // queued behind it, and changes nothing: the fade the first started
    // ends when it would have, and no second empty entry joins the chain
    rig.state.set_empty(0, 0.2);
    let first = rig.step(0.1);
    close(rig.degrees(), 45.0);
    rig.state.set_empty(0, 5.0);
    assert_eq!(rig.state.tracks[0].chain.len(), 2);
    let second = rig.step(0.1);
    close(rig.degrees(), 0.0);
    assert!(rig.state.tracks[0].chain.is_empty());
    let empty = SkeletonAnimation::EMPTY;
    assert_eq!(first.kinds(), vec![("ninety", Interrupt), (empty, Start)]);
    assert_eq!(
      second.kinds(),
      vec![
        ("ninety", End),
        ("ninety", Dispose),
        (empty, End),
        (empty, Dispose),
      ]
    );
    // A game that asks every step, 1,000 steps at 60 Hz: the fade keeps
    // its timing (half way after 0.1 s), the chain never holds more than
    // the entry fading out and the empty one, and nothing is queued
    let mut rig = Rig::new();
    rig.set(0, "ninety", true);
    rig.step(0.1);
    let mut busy = 0;
    for step in 0..1000 {
      rig.state.set_empty(0, 0.2);
      let fired = rig.step(1.0 / 60.0);
      let lane = &rig.state.tracks[0];
      assert!(lane.chain.len() <= 2, "a chain of {}", lane.chain.len());
      assert!(lane.queue.is_empty());
      if step == 5 {
        close(rig.degrees(), 45.0);
      }
      if step >= 12 {
        close(rig.degrees(), 0.0);
      }
      if !fired.track.is_empty() {
        busy += 1;
      }
    }
    // Once the fade is over the track is clear, and the next call starts
    // an empty entry afresh, which lasts its mix: track events come once a
    // fade (a Start, then an End and a Dispose 0.2 s on), not once a step
    assert!(
      busy <= 2 * (1000 / 12 + 1),
      "{busy} steps told track events"
    );
    // When the calls stop, the track clears within one mix
    for _ in 0..13 {
      rig.step(1.0 / 60.0);
    }
    assert!(rig.state.tracks[0].chain.is_empty());
    assert_eq!(rig.state.mix_progress(0), None);
    // With an entry queued behind the empty one the call is made as ever:
    // it drops the queue, and the new empty entry mixes in from the old
    let mut rig = Rig::new();
    rig.step(0.0);
    rig.state.set_empty(0, 0.2);
    let queued = rig.add(0, "ninety", true, 0.5);
    rig.state.set_empty(0, 0.2);
    assert!(rig.state.entry(queued).is_none());
    assert_eq!(rig.state.tracks[0].chain.len(), 2);
    rig.state.set_empty(0, 0.2);
    assert_eq!(rig.state.tracks[0].chain.len(), 2);
  }

  #[test]
  fn unknown_names_warn_up_to_a_bound() {
    let capture = capture_log();
    let mut rig = Rig::new();
    rig.step(0.1);
    // A game that makes names up without end is warned about the first 64
    // only, and the state remembers no more
    for made_up in 0..200 {
      let name = format!("dance {made_up}");
      assert_eq!(rig.state.set_animation(0, &name, true), None);
      assert_eq!(rig.state.add_animation(0, &name, true, 0.0), None);
    }
    assert_eq!(rig.state.warned.len(), MAX_WARNED);
    assert_eq!(capture.containing("dance"), MAX_WARNED);
  }

  #[test]
  fn an_entry_s_handle_is_unique_within_its_own_state_only() {
    // Each state numbers its entries from 0: two skeletons' first entries
    // have the same handle, and one state's never repeat
    let (mut one, mut other) = (Rig::new(), Rig::new());
    let first = one.set(0, "zero", true);
    assert_eq!(other.set(0, "ninety", true), first);
    assert_ne!(one.set(0, "ninety", true), first);
    assert_ne!(one.add(0, "thirty", true, 0.0), first);
  }

  #[test]
  fn clear_all_stops_every_track_at_once() {
    use SkeletonTrackEventKind::*;
    let mut rig = Rig::new();
    rig.set(0, "zero", true);
    rig.step(0.1);
    rig.set(0, "thirty", true);
    rig.add(0, "slide", true, 5.0);
    rig.set(3, "ninety", true);
    rig.step(0.1);
    close(rig.degrees(), 90.0);
    // Every track ends as `clear` ends it, the lowest first, and the pose
    // is the setup pose from the next step: nothing fades
    rig.state.clear_all();
    assert_eq!(rig.state.animation(0), None);
    assert_eq!(rig.state.animation(3), None);
    let fired = rig.step(0.1);
    assert_eq!(
      fired.kinds(),
      vec![
        ("thirty", End),
        ("thirty", Dispose),
        ("zero", End),
        ("zero", Dispose),
        ("slide", Dispose),
        ("ninety", End),
        ("ninety", Dispose),
      ]
    );
    close(rig.degrees(), 0.0);
    // An animation set next has nothing to mix from: it shows at once
    rig.set(0, "ninety", true);
    assert_eq!(rig.state.mix_progress(0), None);
    rig.step(0.0);
    close(rig.degrees(), 90.0);
    // Before the data lands it drops every kept call, each entry disposed
    let mut state = SkeletonAnimation::new();
    let kept = [
      state.set_animation(0, "zero", true),
      state.add_animation(0, "thirty", true, 0.0),
      state.set_animation(2, "ninety", true),
    ];
    state.set_empty(1, 0.2);
    state.clear_all();
    assert!(state.kept.is_empty());
    let mut rig = Rig::new();
    rig.state = state;
    let fired = rig.step(0.1);
    assert_eq!(
      fired.kinds(),
      vec![("zero", Dispose), ("thirty", Dispose), ("ninety", Dispose)]
    );
    assert!(
      kept
        .iter()
        .flatten()
        .all(|id| rig.state.entry(*id).is_none())
    );
    close(rig.degrees(), 0.0);
  }

  #[test]
  fn track_events_from_calls_are_bounded_between_steps() {
    let capture = capture_log();
    let mut rig = Rig::new();
    rig.set(0, "zero", true);
    rig.step(0.1);
    // Not stepped, each set_animation tells an Interrupt and a Start, and
    // an End and a Dispose for the entry it dropped: far more than are kept
    let mut last = None;
    for _ in 0..MAX_TOLD {
      last = Some(rig.set(0, "ninety", true));
    }
    let fired = rig.step(0.1);
    assert_eq!(fired.track.len(), MAX_TOLD);
    assert_eq!(capture.containing("track events"), 1);
    // The newest are the ones kept
    assert!(
      fired
        .track
        .iter()
        .any(|event| Some(event.entry) == last && event.kind == SkeletonTrackEventKind::Start)
    );
    close(rig.degrees(), 45.0);
  }

  #[test]
  fn a_layer_at_partial_alpha_keeps_turning_one_way_after_its_mix() {
    // Track 0 sweeps from -30 to 30 degrees; a layer at half alpha mixes
    // from 0 to 180 degrees over 0.2 s, starting at 0.4 s. The short way
    // from under the layer to 180 flips at 0.5 s; the layer keeps the way
    // it started through the mix and after it ends at 0.6 s
    let mut rig = Rig::new();
    rig.set(0, "sweep", false);
    let zero = rig.set(1, "zero", true);
    rig.entry(zero).alpha = 0.5;
    rig.step(0.4);
    let turn = rig.set(1, "half_turn", true);
    rig.entry(turn).alpha = 0.5;
    let mut last = rig.degrees();
    let mut seen = Vec::new();
    for _ in 0..8 {
      rig.step(0.05);
      let now = rig.degrees();
      let change = (now - last + 540.0).rem_euclid(360.0) - 180.0;
      assert!(change.abs() < 30.0, "{last} to {now}");
      seen.push(now);
      last = now;
    }
    assert_eq!(rig.state.tracks[1].chain.len(), 1);
    // The values worked by hand: the mix's four steps, then the layer alone
    for (now, expected) in seen.iter().zip([-24.0, -45.0, -66.0, -87.0, -85.5]) {
      close(*now, expected);
    }
  }

  #[test]
  fn a_call_after_the_data_lands_takes_the_data_s_name_and_spare_buffers() {
    let mut rig = Rig::new();
    rig.step(0.1);
    // The entry's name is the data's own string, not a copy
    let zero = rig.set(0, "zero", true);
    let name = rig
      .data
      .catalogue()
      .names
      .get_key_value("zero")
      .map(|(name, _)| name.clone())
      .expect("in the data");
    assert!(Arc::ptr_eq(&rig.entry(zero).name, &name));
    // After a few crossfades, each new entry starts with the per-timeline
    // buffers a finished one left, so starting a mix allocates nothing
    for name in ["ninety", "zero", "ninety", "zero"] {
      rig.set(0, name, true);
      for _ in 0..3 {
        rig.step(0.1);
      }
    }
    for name in ["ninety", "zero", "ninety", "zero", "ninety", "zero"] {
      let id = rig.set(0, name, true);
      let entry = rig.entry(id);
      let spare = [
        entry.cover.capacity(),
        entry.fades.capacity(),
        entry.turns.capacity(),
      ];
      assert!(spare.iter().all(|&capacity| capacity > 0), "{spare:?}");
      for _ in 0..3 {
        rig.step(0.1);
      }
    }
  }

  #[test]
  fn spare_buffers_are_bounded() {
    // Three tracks' full chains (48 entries, each with buffers from its
    // mix) ended at once leave more sets than the state keeps
    let names = ["zero", "ninety", "thirty", "half_turn"];
    let mut rig = Rig::new();
    rig.state.time_scale = 0.0;
    for round in 0..MAX_CHAIN {
      for track in 0..3 {
        rig.set(track, names[round % names.len()], true);
      }
      rig.step(0.1);
    }
    for track in 0..3 {
      rig.state.clear(track);
    }
    assert_eq!(rig.state.spare.len(), MAX_SPARE);
    // The next entry made takes a set
    rig.set(0, "zero", true);
    assert_eq!(rig.state.spare.len(), MAX_SPARE - 1);
  }

  #[test]
  fn complete_tells_at_most_a_thousand_whatever_the_rounding() {
    // A loop boundary that division rounds under: k x 0.9 / 0.9 floors to
    // k - 1, so the search starts one loop further up than division gives
    let k = (1100..4000_i64)
      .find(|&k| ((k as f32 * 0.9) / 0.9).floor() as i64 == k - 1)
      .expect("a boundary that rounds under");
    let mut entry = SkeletonTrackEntry::new(SkeletonTrackEntryId(0), Arc::from("loop"), true);
    entry.duration = 0.9;
    let mut told = Vec::new();
    complete(&entry, 0, 0.5, k as f32 * 0.9, &mut told);
    assert_eq!(told.len(), 1000);
    // And none at all for a span that passes no loop's end
    told.clear();
    complete(&entry, 0, 0.95, 1.7, &mut told);
    assert_eq!(told.len(), 0);
    complete(&entry, 0, 0.95, 1.8, &mut told);
    assert_eq!(told.len(), 1);
  }

  #[test]
  fn a_looping_entry_s_time_steps_coarser_after_days() {
    // The limit the notes record. Track time is an f32 counting every loop
    let mut rig = Rig::new();
    let zero = rig.set(0, "zero", true);
    rig.step(0.0);
    let step = 1.0 / 60.0;
    // From 2^18 s (three days) it moves in steps of 1/32 s, and a 60 Hz
    // step rounds up to one
    rig.entry(zero).track_time = 262_144.0;
    rig.step(step);
    assert_eq!(rig.entry(zero).track_time(), 262_144.0 + 1.0 / 32.0);
    // From 2^19 s (six days) a 60 Hz step is under half of the 1/16 s it
    // moves in, and the entry stops
    rig.entry(zero).track_time = 524_288.0;
    rig.step(step);
    assert_eq!(rig.entry(zero).track_time(), 524_288.0);
  }

  /// Poses the rig without a step, as the frame a skeleton appears in does
  fn pose_unadvanced(rig: &mut Rig) {
    rig.state.apply_unadvanced(&rig.data, &mut rig.pose);
  }

  #[test]
  fn an_entry_starts_at_its_start() {
    // Posed before its first step, it shows the animation at its start:
    // the sweep from -30 to 30 degrees is at 0 half way
    let mut rig = Rig::new();
    let sweep = rig.set(0, "sweep", false);
    rig.entry(sweep).start = 0.5;
    pose_unadvanced(&mut rig);
    close(rig.degrees(), 0.0);
    close(rig.entry(sweep).track_time(), 0.5);
    // Until its first step the start can still be changed
    rig.entry(sweep).start = 0.75;
    pose_unadvanced(&mut rig);
    close(rig.degrees(), 15.0);
    // Its first step moves on from there
    let fired = rig.step(0.125);
    close(rig.entry(sweep).track_time(), 0.875);
    close(rig.degrees(), 22.5);
    assert_eq!(
      fired.kinds(),
      vec![("sweep", SkeletonTrackEventKind::Start)]
    );
    // A first step of no length (a stopped clock) leaves it at its start
    let mut rig = Rig::new();
    rig.state.time_scale = 0.0;
    let sweep = rig.set(0, "sweep", true);
    rig.entry(sweep).start = 0.25;
    rig.step(0.1);
    close(rig.degrees(), -15.0);
    close(rig.entry(sweep).track_time(), 0.25);
    // A queued entry starts at its start too, and the rest of the step
    // that starts it carries on from there
    let mut rig = Rig::new();
    rig.step(0.0);
    rig.set(0, "zero", false);
    let queued = rig.add(0, "sweep", false, 0.5);
    rig.entry(queued).start = 0.25;
    rig.entry(queued).mix_duration = 0.0;
    close(rig.entry(queued).track_time(), 0.25);
    rig.step(0.625);
    close(rig.entry(queued).track_time(), 0.375);
    close(rig.degrees(), -7.5);
    // An entry mixing in starts there as any other
    let mut rig = Rig::new();
    rig.set(0, "zero", true);
    rig.step(0.1);
    let sweep = rig.set(0, "sweep", false);
    rig.entry(sweep).start = 1.0;
    rig.step(0.1);
    close(rig.degrees(), 15.0);
    rig.step(0.1);
    close(rig.degrees(), 30.0);
  }

  #[test]
  fn an_entry_started_part_way_fires_only_the_keys_after_its_start() {
    use SkeletonTrackEventKind::*;
    // Keys at 0 and 0.5. Started at 0.25 the key at 0 has passed: the first
    // loop fires the key at 0.5 alone, and each later loop both, whatever
    // the steps
    for steps in [vec![0.25; 8], vec![2.0], vec![0.1; 20]] {
      let mut rig = Rig::new();
      let halves = rig.set(0, "halves", true);
      rig.entry(halves).start = 0.25;
      let mut times = Vec::new();
      for &dt in &steps {
        times.extend(rig.step(dt).times());
      }
      assert_eq!(times, vec![0.5, 0.0, 0.5, 0.0], "steps {steps:?}");
    }
    // A key at the start itself has passed too
    let mut rig = Rig::new();
    let halves = rig.set(0, "halves", true);
    rig.entry(halves).start = 0.5;
    assert_eq!(rig.step(0.25).times(), Vec::<f32>::new());
    assert_eq!(rig.step(0.5).times(), vec![0.0]);
    assert_eq!(rig.step(0.5).times(), vec![0.5]);
    // Not looping, the keys after the start fire once and no more
    let mut rig = Rig::new();
    let halves = rig.set(0, "halves", false);
    rig.entry(halves).start = 0.25;
    let mut times = Vec::new();
    for _ in 0..8 {
      times.extend(rig.step(0.25).times());
    }
    assert_eq!(times, vec![0.5]);
    // At a start of 0 nothing changes: the key at 0 fires with the entry's
    // Start, even on a stopped clock
    let mut rig = Rig::new();
    rig.state.time_scale = 0.0;
    let halves = rig.set(0, "halves", true);
    rig.entry(halves).start = 0.0;
    let fired = rig.step(0.1);
    assert_eq!(fired.times(), vec![0.0]);
    assert_eq!(fired.kinds(), vec![("halves", Start)]);
    // Past 0 that key is behind it: a stopped clock fires nothing
    let mut rig = Rig::new();
    rig.state.time_scale = 0.0;
    let halves = rig.set(0, "halves", true);
    rig.entry(halves).start = 0.25;
    let fired = rig.step(0.1);
    assert_eq!(fired.times(), Vec::<f32>::new());
    assert_eq!(fired.kinds(), vec![("halves", Start)]);
    rig.state.time_scale = 1.0;
    assert_eq!(rig.step(0.5).times(), vec![0.5]);
    // A queued entry's keys at or before its start do not fire as it
    // starts
    let mut rig = Rig::new();
    rig.set(0, "zero", false);
    let queued = rig.add(0, "halves", true, 0.5);
    rig.entry(queued).start = 0.25;
    assert_eq!(rig.step(0.625).times(), Vec::<f32>::new());
    assert_eq!(rig.step(0.25).times(), vec![0.5]);
    // An entry posed and then replaced before its first step takes that
    // step mixing out: it fires from its start up to its event threshold,
    // here (0.45, 0.65]
    let mut rig = Rig::new();
    let ticks = rig.set(0, "ticks", true);
    rig.entry(ticks).start = 0.45;
    rig.entry(ticks).event_threshold = 1.0;
    pose_unadvanced(&mut rig);
    rig.set(0, "zero", true);
    let mut times = Vec::new();
    for _ in 0..5 {
      times.extend(rig.step(0.1).times());
    }
    assert_eq!(times.len(), 2, "{times:?}");
    close(times[0], 0.5);
    close(times[1], 0.6);
    // So does an entry whose follower was due before its start: "ticks"
    // started at 0.75, with "zero" queued 0.5 s into it, is replaced where
    // it starts, and its event threshold counts from there. At a threshold
    // of 1 it fires through the 0.2 s mix, (0.75, 0.95]
    let mut rig = Rig::new();
    let ticks = rig.set(0, "ticks", true);
    rig.entry(ticks).start = 0.75;
    rig.entry(ticks).event_threshold = 1.0;
    rig.add(0, "zero", true, 0.5);
    let mut times = Vec::new();
    for _ in 0..5 {
      times.extend(rig.step(0.1).times());
    }
    assert_eq!(times.len(), 2, "{times:?}");
    close(times[0], 0.8);
    close(times[1], 0.9);
  }

  #[test]
  fn a_started_entry_completes_when_its_animation_ends() {
    use SkeletonTrackEventKind::*;
    // A looping entry started three quarters in completes a quarter of its
    // duration later, and every duration after that
    let mut rig = Rig::new();
    let ninety = rig.set(0, "ninety", true);
    rig.entry(ninety).start = 0.75;
    assert_eq!(rig.step(0.125).kinds(), vec![("ninety", Start)]);
    assert!(!rig.entry(ninety).is_complete());
    assert_eq!(rig.step(0.25).kinds(), vec![("ninety", Complete)]);
    assert!(rig.entry(ninety).is_complete());
    assert_eq!(rig.step(0.5).kinds(), vec![]);
    assert_eq!(rig.step(0.5).kinds(), vec![("ninety", Complete)]);
    // The queue counts the entry's time from its start: "short" (0.5 s)
    // started at 0.25 ends a quarter of a second on, and the entry queued
    // at its end starts then
    let mut rig = Rig::new();
    let short = rig.set(0, "short", false);
    rig.entry(short).start = 0.25;
    let next = rig.add(0, "ninety", false, 0.0);
    rig.entry(next).mix_duration = 0.0;
    rig.step(0.125);
    assert_eq!(rig.state.current(0), Some(short));
    let fired = rig.step(0.25);
    assert_eq!(rig.state.current(0), Some(next));
    close(rig.entry(next).track_time(), 0.125);
    assert!(fired.kinds().contains(&("short", Complete)));
  }

  #[test]
  fn a_start_past_the_end_wraps_when_looping_and_holds_at_the_end_otherwise() {
    use SkeletonTrackEventKind::*;
    // Looping, 2.25 s into a 1 s sweep is a quarter in
    let mut rig = Rig::new();
    let sweep = rig.set(0, "sweep", true);
    rig.entry(sweep).start = 2.25;
    pose_unadvanced(&mut rig);
    close(rig.degrees(), -15.0);
    close(rig.entry(sweep).track_time(), 0.25);
    let fired = rig.step(0.0);
    close(rig.degrees(), -15.0);
    close(rig.entry(sweep).track_time(), 0.25);
    // The loops it skipped are not completed: its next Complete is at the
    // end of the loop it is in
    assert_eq!(fired.kinds(), vec![("sweep", Start)]);
    assert_eq!(rig.step(0.5).kinds(), vec![]);
    assert_eq!(rig.step(0.5).kinds(), vec![("sweep", Complete)]);
    // Nor are their keys fired: only those after a quarter in
    let mut rig = Rig::new();
    let halves = rig.set(0, "halves", true);
    rig.entry(halves).start = 2.25;
    assert_eq!(rig.step(1.0).times(), vec![0.5, 0.0]);
    // A start on a loop's end shows the animation at 0 with the key at 0
    // passed, as the keys at or before any start past 0 are
    let mut rig = Rig::new();
    let halves = rig.set(0, "halves", true);
    rig.entry(halves).start = 3.0;
    assert_eq!(rig.step(0.25).times(), Vec::<f32>::new());
    close(rig.entry(halves).track_time(), 0.25);
    assert_eq!(rig.step(0.5).times(), vec![0.5]);
    assert_eq!(rig.step(0.5).times(), vec![0.0]);
    // Not looping, it holds at the end: the last frame, complete from its
    // first step, with nothing fired and no Complete, since its end has
    // passed
    let mut rig = Rig::new();
    let sweep = rig.set(0, "sweep", false);
    rig.entry(sweep).start = 5.0;
    pose_unadvanced(&mut rig);
    close(rig.degrees(), 30.0);
    close(rig.entry(sweep).track_time(), 1.0);
    assert!(!rig.entry(sweep).is_complete());
    let fired = rig.step(0.25);
    close(rig.degrees(), 30.0);
    close(rig.entry(sweep).track_time(), 1.25);
    assert_eq!(fired.kinds(), vec![("sweep", Start)]);
    assert!(rig.entry(sweep).is_complete());
    assert_eq!(rig.step(0.25).kinds(), vec![]);
    // The same for a queued entry, in the step that starts it
    let mut rig = Rig::new();
    rig.set(0, "short", false);
    let queued = rig.add(0, "sweep", false, 0.25);
    rig.entry(queued).start = 5.0;
    let fired = rig.step(0.5);
    assert_eq!(rig.state.current(0), Some(queued));
    assert!(
      !fired.kinds().contains(&("sweep", Complete)),
      "{:?}",
      fired.kinds()
    );
    assert!(rig.entry(queued).is_complete());
    let mut rig = Rig::new();
    let halves = rig.set(0, "halves", false);
    rig.entry(halves).start = 5.0;
    assert_eq!(rig.step(0.25).times(), Vec::<f32>::new());
    assert_eq!(rig.step(0.25).times(), Vec::<f32>::new());
    // A start exactly at the end is the end too
    let mut rig = Rig::new();
    let sweep = rig.set(0, "sweep", false);
    rig.entry(sweep).start = 1.0;
    assert_eq!(rig.step(0.25).kinds(), vec![("sweep", Start)]);
    close(rig.degrees(), 30.0);
    // A zero-length animation is all at 0: started past it, its key and its
    // end have passed
    for looping in [false, true] {
      let mut rig = Rig::new();
      let instant = rig.set(0, "instant", looping);
      rig.entry(instant).start = 2.0;
      let fired = rig.step(0.1);
      assert_eq!(fired.times(), Vec::<f32>::new());
      assert_eq!(fired.kinds(), vec![("instant", Start)]);
      close(rig.degrees(), 45.0);
      assert!(rig.entry(instant).is_complete());
    }
  }

  #[test]
  fn a_start_that_is_negative_or_not_finite_counts_as_zero_with_one_warning() {
    let capture = capture_log();
    let mut rig = Rig::new();
    let bad = [f32::NAN, -0.5, f32::INFINITY, f32::NEG_INFINITY];
    let mut entries = Vec::new();
    for (track, start) in bad.into_iter().enumerate() {
      let entry = rig.set(track, "halves", true);
      rig.entry(entry).start = start;
      entries.push(entry);
    }
    // Posed before its first step, each is at 0, and nothing is said until
    // an entry takes its first step
    pose_unadvanced(&mut rig);
    for &entry in &entries {
      assert_eq!(rig.entry(entry).track_time(), 0.0);
    }
    assert_eq!(capture.containing("has a start of"), 0);
    // Each starts at 0: its key at 0 fires and its time is the step's
    let fired = rig.step(0.25);
    assert_eq!(fired.times(), vec![0.0; 4]);
    for &entry in &entries {
      close(rig.entry(entry).track_time(), 0.25);
    }
    // One warning a skeleton, however many entries
    assert_eq!(
      capture.containing("has a start of"),
      1,
      "{:?}",
      capture.warnings()
    );
    let again = rig.set(0, "halves", true);
    rig.entry(again).start = f32::NAN;
    rig.step(0.25);
    assert_eq!(capture.containing("has a start of"), 1);
    // Another skeleton warns again, and its pose is the animation's at 0
    let mut other = Rig::new();
    let sweep = other.set(0, "sweep", false);
    other.entry(sweep).start = f32::NAN;
    other.step(0.25);
    close(other.degrees(), -15.0);
    assert_eq!(capture.containing("has a start of"), 2);
    // A good start says nothing
    let mut quiet = Rig::new();
    let sweep = quiet.set(0, "sweep", false);
    quiet.entry(sweep).start = 0.5;
    quiet.step(0.25);
    assert_eq!(capture.containing("has a start of"), 2);
  }

  #[test]
  fn a_start_set_after_the_first_step_does_nothing() {
    let mut rig = Rig::new();
    let halves = rig.set(0, "halves", true);
    assert_eq!(rig.step(0.125).times(), vec![0.0]);
    // Its time carries on from where it is, and no key is skipped or fired
    // again
    rig.entry(halves).start = 0.75;
    assert_eq!(rig.step(0.125).times(), Vec::<f32>::new());
    close(rig.entry(halves).track_time(), 0.25);
    assert_eq!(rig.step(0.5).times(), vec![0.5]);
    assert_eq!(rig.step(0.5).times(), vec![0.0]);
    // The pose too
    let mut rig = Rig::new();
    let sweep = rig.set(0, "sweep", false);
    rig.step(0.25);
    rig.entry(sweep).start = 0.75;
    rig.step(0.25);
    close(rig.degrees(), 0.0);
    // An entry mixing out is past its first step as well
    let other = rig.set(0, "zero", true);
    rig.entry(other).mix_duration = 1.0;
    rig.entry(sweep).start = 0.0;
    rig.step(0.25);
    close(rig.entry(sweep).track_time(), 0.75);
  }

  #[test]
  fn a_reverse_entry_s_start_is_measured_from_the_animation_s_end() {
    // A reverse entry plays from its animation's end, and its start is how
    // far into that it begins: a quarter in is the animation's 0.75
    let mut rig = Rig::new();
    let sweep = rig.set(0, "sweep", false);
    rig.entry(sweep).reverse = true;
    rig.entry(sweep).start = 0.25;
    pose_unadvanced(&mut rig);
    close(rig.degrees(), 15.0);
    close(rig.entry(sweep).track_time(), 0.25);
    rig.step(0.25);
    close(rig.degrees(), 0.0);
    // Its keys are crossed backward: the key at 0.5 half way in, the key at
    // 0 at the end. Started a quarter in, both are still to come
    let crossed = |start: f32, looping: bool, steps: usize| {
      let mut rig = Rig::new();
      let halves = rig.set(0, "halves", looping);
      rig.entry(halves).reverse = true;
      rig.entry(halves).start = start;
      let mut times = Vec::new();
      for _ in 0..steps {
        times.extend(rig.step(0.125).times());
      }
      times
    };
    assert_eq!(crossed(0.25, false, 8), vec![0.5, 0.0]);
    // Started half way in, the key at 0.5 is the one at the start: passed
    assert_eq!(crossed(0.5, false, 8), vec![0.0]);
    assert_eq!(crossed(0.75, false, 8), vec![0.0]);
    // Looping, the first loop fires what is left of it, and later loops
    // every key: from 0.75 for a second and a half, the keys crossed at
    // 1.0 (0), 1.5 (0.5) and 2.0 (0)
    assert_eq!(crossed(0.75, true, 12), vec![0.0, 0.5, 0.0]);
    // Past the end it wraps as a forward entry's does
    assert_eq!(crossed(2.75, true, 12), vec![0.0, 0.5, 0.0]);
  }

  #[test]
  fn a_start_set_before_the_data_lands_is_honoured_when_it_lands() {
    // A fresh state has seen no data: its calls are kept, and a kept
    // entry's start with them
    let mut state = SkeletonAnimation::new();
    let sweep = state
      .set_animation(0, "sweep", true)
      .expect("kept until the data lands");
    let halves = state
      .set_animation(1, "halves", true)
      .expect("kept until the data lands");
    let queued = state
      .add_animation(1, "halves", true, 0.5)
      .expect("kept until the data lands");
    for (entry, start) in [(sweep, 2.5), (halves, 0.25), (queued, 0.75)] {
      state.entry_mut(entry).expect("a kept entry").start = start;
    }
    // Until the data lands the animation's length is not known, so the
    // entry's time reads as the start given
    assert_eq!(
      state.entry(sweep).map(SkeletonTrackEntry::track_time),
      Some(2.5)
    );
    let mut rig = Rig::new();
    rig.state = state;
    // The data lands: posed before a step, the sweep is at its start,
    // wrapped into its second and a half
    pose_unadvanced(&mut rig);
    close(rig.degrees(), 0.0);
    close(rig.entry(sweep).track_time(), 0.5);
    // And the first step fires only what is after each start: the key at
    // 0.5 of the entry started at 0.25, and nothing yet of the queued one,
    // which starts 0.5 s into that entry's time (a quarter second on) at
    // 0.75
    let fired = rig.step(0.375);
    close(rig.degrees(), 22.5);
    assert_eq!(fired.times(), vec![0.5]);
    assert_eq!(rig.state.current(1), Some(queued));
    close(rig.entry(queued).track_time(), 0.875);
    assert_eq!(rig.step(0.25).times(), vec![0.0]);
  }

  #[test]
  fn two_skeletons_started_half_a_cycle_apart_stay_half_a_cycle_apart() {
    // A crowd: the same looping animation on two skeletons, one started at
    // 0 and one half way through. Stepped together they stay half a cycle
    // apart, and each fires its keys in its own phase
    let mut first = Rig::new();
    let mut second = Rig::new();
    let lead = first.set(0, "sweep", true);
    let follow = second.set(0, "sweep", true);
    second.entry(follow).start = 0.5;
    first.set(1, "halves", true);
    let halves = second.set(1, "halves", true);
    second.entry(halves).start = 0.5;
    // The sweep runs -30 to 30 degrees over its second, so the angle gives
    // the time within the loop
    let phase = |rig: &Rig| (rig.degrees() + 30.0) / 60.0;
    // Each key fired, with the step it fired in
    let (mut ahead, mut behind) = (Vec::new(), Vec::new());
    let step = 1.0 / 60.0;
    // Not quite ten loops, so neither ends on a key
    for index in 0..590_i32 {
      let times = first.step(step).times();
      ahead.extend(times.into_iter().map(|time| (index, time)));
      let times = second.step(step).times();
      behind.extend(times.into_iter().map(|time| (index, time)));
      let apart = (phase(&second) - phase(&first)).rem_euclid(1.0);
      close(apart, 0.5);
      let times = second.entry(follow).track_time() - first.entry(lead).track_time();
      close(times, 0.5);
    }
    // The first fires its key at 0 as it starts, then twenty keys in ten
    // loops. The second's key at 0.5 had passed as it started; from then
    // on, whenever the first crosses one key the second crosses the other,
    // in the same step (or the next, where rounding parts them)
    assert_eq!(ahead.len(), 20, "{ahead:?}");
    assert_eq!(behind.len(), 19, "{behind:?}");
    assert_eq!(ahead[0], (0, 0.0));
    for (&(at, key), &(other_at, other_key)) in ahead[1..].iter().zip(&behind) {
      assert_eq!(key + other_key, 0.5, "{ahead:?} {behind:?}");
      assert!((at - other_at).abs() <= 1, "{ahead:?} {behind:?}");
    }
  }

  #[test]
  fn a_state_says_what_each_track_plays_and_how_far_it_has_mixed() {
    // Before the data lands: nothing set, nothing playing, and a track
    // past the last is no different
    let mut state = SkeletonAnimation::new();
    assert_eq!(state.animation(0), None);
    assert_eq!(state.mix_progress(0), None);
    assert_eq!(state.animation(SkeletonAnimation::MAX_TRACKS + 5), None);
    assert_eq!(state.mix_progress(SkeletonAnimation::MAX_TRACKS + 5), None);
    // A call kept until the data lands reads back at once, as `current`
    // does; nothing mixes before a step
    state.set_animation(0, "zero", true);
    assert_eq!(state.animation(0), Some("zero"));
    assert_eq!(state.mix_progress(0), None);
    let mut rig = Rig::new();
    rig.state = state;
    rig.step(0.1);
    assert_eq!(rig.state.animation(0), Some("zero"));
    assert_eq!(rig.state.animation(1), None);
    // A first entry on an empty track has nothing to mix from
    assert_eq!(rig.state.mix_progress(0), None);
    // An animation set is the track's at once, and its mix runs from 0 with
    // each step (the default mix is 0.2 s)
    rig.set(0, "ninety", true);
    assert_eq!(rig.state.animation(0), Some("ninety"));
    assert_eq!(rig.state.mix_progress(0), Some(0.0));
    rig.step(0.05);
    close(rig.state.mix_progress(0).expect("a mix"), 0.25);
    rig.step(0.1);
    close(rig.state.mix_progress(0).expect("a mix"), 0.75);
    rig.step(0.1);
    assert_eq!(rig.state.mix_progress(0), None);
    assert_eq!(rig.state.animation(0), Some("ninety"));
    // A queued entry is the track's from the step that starts it: half a
    // second into "ninety", which is a quarter second in
    rig.add(0, "thirty", true, 0.5);
    rig.step(0.2);
    assert_eq!(rig.state.animation(0), Some("ninety"));
    assert_eq!(rig.state.mix_progress(0), None);
    rig.step(0.1);
    assert_eq!(rig.state.animation(0), Some("thirty"));
    close(rig.state.mix_progress(0).expect("a mix"), 0.25);
    // The empty animation reads as nothing playing, and its fade as a mix
    rig.state.set_empty(0, 0.2);
    assert_eq!(rig.state.animation(0), None);
    assert_eq!(rig.state.mix_progress(0), Some(0.0));
    rig.step(0.1);
    assert_eq!(rig.state.animation(0), None);
    close(rig.state.mix_progress(0).expect("a fade"), 0.5);
    rig.step(0.1);
    assert_eq!(rig.state.animation(0), None);
    assert_eq!(rig.state.mix_progress(0), None);
    // A mix of no length is never part-way, even before its step
    rig.set(0, "zero", true);
    rig.step(0.1);
    let cut = rig.set(0, "ninety", true);
    rig.entry(cut).mix_duration = 0.0;
    assert_eq!(rig.state.mix_progress(0), None);
    assert_eq!(rig.state.animation(0), Some("ninety"));
    // A cleared track plays nothing
    rig.state.clear(0);
    assert_eq!(rig.state.animation(0), None);
    assert_eq!(rig.state.mix_progress(0), None);
    // The name is always that of the entry `current` reports
    rig.set(2, "thirty", true);
    let current = rig.state.current(2).and_then(|id| rig.state.entry(id));
    assert_eq!(
      rig.state.animation(2),
      current.map(SkeletonTrackEntry::animation)
    );
  }

  const WAVE: [f32; 6] = [2.0, -4.0, 6.0, 8.0, -10.0, 12.0];
  const RIPPLE: [f32; 6] = [10.0, 10.0, 0.0, 0.0, -20.0, 4.0];

  /// A deform of `attachment` in the banner's slot, keyed at `time`
  fn deform(attachment: &str, time: f32, offsets: &[f32]) -> SkeletonTimeline {
    SkeletonTimeline::Deform {
      slot: SlotId(0),
      attachment: Arc::from(attachment),
      frames: vec![(time, offsets.to_vec(), SkeletonCurve::Linear)],
    }
  }

  /// A key that sets the banner slot's attachment from time 0
  fn show(attachment: Option<&str>) -> SkeletonTimeline {
    SkeletonTimeline::Attachment {
      slot: SlotId(0),
      frames: vec![(0.0, attachment.map(Arc::from))],
    }
  }

  /// A mesh of `corners` unweighted vertices of region 0: as many positions
  fn mesh(corners: usize) -> SkeletonAttachment {
    use crate::core::skeleton::{MeshAttachment, MeshVertices};
    let at: Vec<Vec2> = (0..corners)
      .map(|corner| Vec2::new(corner as f32, (corner * corner) as f32))
      .collect();
    let triangles = (1..corners as u16 - 1)
      .flat_map(|corner| [0, corner, corner + 1])
      .collect();
    SkeletonAttachment::Mesh(MeshAttachment::new(
      0,
      MeshVertices::Unweighted(at.clone()),
      at,
      triangles,
    ))
  }

  /// A root bone and a slot "banner" that shows "flag", which is `flag` in
  /// the default skin; the slot can also show "pennant" (a mesh of four
  /// positions) and "badge" (a region). The animations are named for what
  /// they do; the default mix is 0.2 s, and `more` adds to them
  fn banner_with(
    flag: SkeletonAttachment,
    more: impl FnOnce(SkeletonDataBuilder) -> SkeletonDataBuilder,
  ) -> SkeletonData {
    use crate::core::skeleton::{RegionAttachment, SkeletonRegion};
    let skin = SkeletonData::DEFAULT_SKIN;
    let builder = SkeletonData::builder()
      .bone("root", None, BoneSetup::default())
      .slot(
        "banner",
        "root",
        SlotSetup {
          attachment: Some(Arc::from("flag")),
          ..SlotSetup::default()
        },
      )
      .region(SkeletonRegion {
        name: Arc::from("cloth"),
        image: crate::core::asset::Handle::detached(),
        x: 0,
        y: 0,
        width: 4,
        height: 4,
      })
      .attachment(skin, "banner", "flag", flag)
      .attachment(skin, "banner", "pennant", mesh(4))
      .attachment(
        skin,
        "banner",
        "badge",
        SkeletonAttachment::Region(RegionAttachment::new(0, 4.0, 4.0)),
      )
      // Deforms of the flag, of three positions
      .animation(clip("wave", 1.0, vec![deform("flag", 0.0, &WAVE)]))
      .animation(clip("ripple", 1.0, vec![deform("flag", 0.0, &RIPPLE)]))
      .animation(clip("late", 1.0, vec![deform("flag", 0.5, &RIPPLE)]))
      // One of two positions, which the flag is not
      .animation(clip("stale", 1.0, vec![deform("flag", 0.0, &[1.0; 4])]))
      // One of the pennant's four
      .animation(clip("furl", 1.0, vec![deform("pennant", 0.0, &[3.0; 8])]))
      // One for each of the two, for whichever the slot shows
      .animation(clip(
        "either",
        1.0,
        vec![
          deform("flag", 0.0, &WAVE),
          deform("pennant", 0.0, &[3.0; 8]),
        ],
      ))
      // The pennant shown, and held in its shape
      .animation(clip(
        "fly",
        1.0,
        vec![show(Some("pennant")), deform("pennant", 0.0, &[3.0; 8])],
      ))
      // No deform
      .animation(clip("still", 1.0, vec![rotate(0.0)]))
      // What the slot shows
      .animation(clip("to_pennant", 1.0, vec![show(Some("pennant"))]))
      .animation(clip("to_badge", 1.0, vec![show(Some("badge"))]))
      .animation(clip("to_nothing", 1.0, vec![show(None)]))
      .animation(clip("to_no_such", 1.0, vec![show(Some("no such"))]))
      .default_mix(0.2);
    more(builder).build().expect("a valid skeleton")
  }

  /// [`banner_with`] a flag of three positions
  fn banner() -> SkeletonData {
    banner_with(mesh(3), |builder| builder)
  }

  /// The banner slot's offsets in the rig's pose, all 0 while its list is
  /// empty: `count` of them
  fn moved<const N: usize>(rig: &Rig) -> [f32; N] {
    let list = rig
      .pose
      .deforms
      .first()
      .map_or(&[][..], |deform| &deform.offsets);
    if list.is_empty() {
      return [0.0; N];
    }
    <[f32; N]>::try_from(list).expect("an x and a y for each position")
  }

  /// The banner slot's list of offsets as it is, empty for none
  fn list(rig: &Rig) -> &[f32] {
    rig
      .pose
      .deforms
      .first()
      .map_or(&[][..], |deform| &deform.offsets)
  }

  fn close_all<const N: usize>(actual: [f32; N], expected: [f32; N]) {
    for (index, (got, want)) in actual.iter().zip(expected).enumerate() {
      assert!(
        (got - want).abs() < 1e-4,
        "offset {index}: expected {expected:?}, got {actual:?}"
      );
    }
  }

  /// `a` times `x` plus `b` times `y`
  fn weighed(a: [f32; 6], x: f32, b: [f32; 6], y: f32) -> [f32; 6] {
    std::array::from_fn(|index| a[index] * x + b[index] * y)
  }

  #[test]
  fn an_add_deform_adds_to_the_layer_below() {
    // Track 0 shapes the flag; track 1 adds its own key's offsets to that,
    // times its alpha
    let mut rig = Rig::of(banner());
    rig.set(0, "wave", true);
    let ripple = rig.set(1, "ripple", true);
    rig.entry(ripple).mix_blend = SkeletonMixBlend::Add;
    rig.step(0.1);
    close_all(moved(&rig), weighed(WAVE, 1.0, RIPPLE, 1.0));
    rig.entry(ripple).alpha = 0.25;
    rig.step(0.1);
    close_all(moved(&rig), weighed(WAVE, 1.0, RIPPLE, 0.25));
    // Where a replacing layer of that alpha moves a quarter of the way
    // from the layer below to its own key
    rig.entry(ripple).mix_blend = SkeletonMixBlend::Replace;
    rig.step(0.1);
    close_all(moved(&rig), weighed(WAVE, 0.75, RIPPLE, 0.25));
    // With nothing below, an add adds to the setup shape
    rig.state.clear(0);
    rig.entry(ripple).mix_blend = SkeletonMixBlend::Add;
    rig.step(0.1);
    close_all(moved(&rig), weighed(WAVE, 0.0, RIPPLE, 0.25));
  }

  #[test]
  fn a_crossfade_blends_two_deforms_without_a_dip() {
    // Both animations key the flag's deform, so the mix is a plain blend
    // of the two keys, with none of the setup shape in it: at 0%, 25%,
    // 50%, 75% and 100% of the 0.2 s mix (a dip toward the setup shape
    // would leave less of the outgoing key than its share)
    let mut rig = Rig::of(banner());
    rig.set(0, "wave", true);
    rig.step(0.05);
    close_all(moved(&rig), WAVE);
    rig.set(0, "ripple", true);
    rig.step(0.0);
    close_all(moved(&rig), WAVE);
    for (step, mix) in [
      (0.05, 0.25),
      (0.05, 0.5),
      (0.05, 0.75),
      (0.05, 1.0),
      (0.05, 1.0),
    ] {
      rig.step(step);
      close_all(moved(&rig), weighed(WAVE, 1.0 - mix, RIPPLE, mix));
    }
    // On a layer at half alpha each key weighs half its share of the mix,
    // over what track 0 leaves: here the setup shape
    let mut rig = Rig::of(banner());
    rig.set(0, "still", true);
    let from = rig.set(1, "wave", true);
    rig.entry(from).alpha = 0.5;
    rig.step(0.1);
    close_all(moved(&rig), weighed(WAVE, 0.5, RIPPLE, 0.0));
    let to = rig.set(1, "ripple", true);
    rig.entry(to).alpha = 0.5;
    rig.step(0.1);
    close_all(moved(&rig), weighed(WAVE, 0.25, RIPPLE, 0.25));
    // Three in a chain that all key it: the weights are the products of
    // the mixes, as a bone's are
    let mut rig = Rig::of(banner());
    rig.set(0, "wave", true);
    rig.step(0.1);
    let second = rig.set(0, "ripple", true);
    rig.entry(second).mix_duration = 0.4;
    rig.step(0.1);
    close_all(moved(&rig), weighed(WAVE, 0.75, RIPPLE, 0.25));
    let third = rig.set(0, "wave", true);
    rig.entry(third).mix_duration = 0.4;
    rig.step(0.1);
    close_all(moved(&rig), weighed(WAVE, 0.375 + 0.25, RIPPLE, 0.375));
    // Before the incoming deform's first key nothing replaces the outgoing
    // one, which fades toward the setup shape; from that key on the two
    // blend
    let mut rig = Rig::of(banner());
    rig.set(0, "wave", true);
    rig.step(0.1);
    let late = rig.set(0, "late", true);
    rig.entry(late).mix_duration = 0.8;
    rig.step(0.2);
    close_all(moved(&rig), weighed(WAVE, 0.75, RIPPLE, 0.0));
    rig.step(0.4);
    close_all(moved(&rig), weighed(WAVE, 0.25, RIPPLE, 0.75));
  }

  #[test]
  fn a_crossfade_from_a_deform_to_none_returns_to_setup_with_no_jump() {
    // The incoming animation keys no deform, so the outgoing one's weight
    // falls with the mix and the shape returns to the setup shape: all of
    // the key at 0% of the 0.2 s mix, none at 100%, and no jump at either
    // end or when the outgoing entry ends
    let mut rig = Rig::of(banner());
    rig.set(0, "wave", true);
    rig.step(0.05);
    rig.set(0, "still", true);
    rig.step(0.0);
    close_all(moved(&rig), WAVE);
    for hundredth in 1..=20 {
      rig.step(0.01);
      let left = 1.0 - hundredth as f32 / 20.0;
      close_all(moved(&rig), weighed(WAVE, left, RIPPLE, 0.0));
    }
    // The mix is over and the deform's entry gone: nothing is left to move
    // the flag, and its list holds nothing
    rig.step(0.01);
    assert_eq!(rig.state.tracks[0].chain.len(), 1);
    assert!(list(&rig).is_empty(), "{:?}", list(&rig));
    // The other way, the deform fades in from the setup shape
    rig.set(0, "wave", true);
    rig.step(0.05);
    close_all(moved(&rig), weighed(WAVE, 0.25, RIPPLE, 0.0));
    // And an empty animation fades it out the same way
    rig.step(0.15);
    rig.state.set_empty(0, 0.2);
    rig.step(0.1);
    close_all(moved(&rig), weighed(WAVE, 0.5, RIPPLE, 0.0));
  }

  /// How many warnings of a deform that does not fit name `animation`
  fn misfits(log: &crate::testing::LogCapture, animation: &str) -> usize {
    log.containing_all(&[&format!("{animation:?}"), "the deform is skipped"])
  }

  #[test]
  fn a_deform_that_does_not_fit_is_skipped_with_one_warning() {
    let log = capture_log();
    // A flag of four positions under keys for three. The deform is
    // skipped, step after step and loop after loop, with one warning for
    // the animation and no more room taken to remember it
    let mut rig = Rig::of(banner_with(mesh(4), |builder| builder));
    rig.set(0, "wave", true);
    rig.step(0.1);
    let remembered = |rig: &Rig| {
      let names = &rig.state.warned_deform;
      (names.as_ptr(), names.capacity(), names.len())
    };
    let room = remembered(&rig);
    for _ in 0..30 {
      rig.step(0.1);
      assert!(list(&rig).is_empty(), "{:?}", list(&rig));
    }
    assert_eq!(remembered(&rig), room);
    assert_eq!(room.2, 1);
    assert_eq!(misfits(&log, "wave"), 1, "{:?}", log.warnings());
    let told = log.warnings().join("\n");
    for part in [
      "\"flag\"",
      "slot \"banner\"",
      "3 positions",
      "the mesh has 4",
    ] {
      assert!(told.contains(part), "{part} in {told}");
    }
    // Another animation of the same skeleton is told of once too, however
    // often the two take turns
    for _ in 0..3 {
      rig.set(0, "ripple", true);
      rig.step(0.3);
      rig.set(0, "wave", true);
      rig.step(0.3);
      assert!(list(&rig).is_empty());
    }
    assert_eq!(misfits(&log, "wave"), 1, "{:?}", log.warnings());
    assert_eq!(misfits(&log, "ripple"), 1, "{:?}", log.warnings());
    // Another skeleton is told of its own
    let mut other = Rig::of(banner_with(mesh(4), |builder| builder));
    other.set(0, "wave", true);
    other.step(0.1);
    assert_eq!(misfits(&log, "wave"), 2, "{:?}", log.warnings());
    // The other way round: keys for two positions under a flag of three
    let mut rig = Rig::of(banner());
    rig.set(0, "stale", true);
    rig.step(0.1);
    assert!(list(&rig).is_empty());
    assert_eq!(misfits(&log, "stale"), 1, "{:?}", log.warnings());
    let told = log.warnings().join("\n");
    assert!(told.contains("2 positions"), "{told}");
    assert!(told.contains("the mesh has 3"), "{told}");

    // The attachment under the deform's own name is not a mesh: data where
    // "flag" is a region
    let log = capture_log();
    use crate::core::skeleton::RegionAttachment;
    let region = SkeletonAttachment::Region(RegionAttachment::new(0, 4.0, 4.0));
    let mut rig = Rig::of(banner_with(region, |builder| builder));
    rig.set(0, "wave", true);
    for _ in 0..5 {
      rig.step(0.1);
      assert!(list(&rig).is_empty());
    }
    assert_eq!(misfits(&log, "wave"), 1, "{:?}", log.warnings());
    assert_eq!(log.containing("is not a mesh"), 1, "{:?}", log.warnings());

    // A slot that shows nothing has nothing to move, and nothing is said:
    // one a key hides, and one showing a name no skin has
    let log = capture_log();
    for hidden in ["to_nothing", "to_no_such"] {
      let mut rig = Rig::of(banner());
      rig.set(0, "wave", true);
      rig.set(1, hidden, true);
      rig.step(0.1);
      assert!(list(&rig).is_empty(), "{hidden}");
    }
    let mut rig = Rig::of(banner());
    rig.set(0, "wave", true);
    let mut fired = Fired::default();
    let (data, pose) = (&rig.data, &mut rig.pose);
    rig
      .state
      .advance_and_apply(data, pose, 0.1, &mut fired.events, &mut fired.track);
    rig.state.apply_deforms(data, pose, |_, _| None);
    assert!(list(&rig).is_empty());
    // Nor is a deform with no weight told of, fit or not: a layer at no
    // alpha moves nothing
    let mut rig = Rig::of(banner());
    let stale = rig.set(0, "stale", true);
    rig.entry(stale).alpha = 0.0;
    rig.step(0.1);
    assert!(list(&rig).is_empty());
    assert_eq!(log.count(log::Level::Warn), 0, "{:?}", log.warnings());
  }

  #[test]
  fn a_deform_whose_slot_shows_another_attachment_is_skipped_in_silence() {
    // Showing another attachment than a deform's is ordinary play, and
    // nothing is said of it, however long it lasts
    let log = capture_log();
    // An attachment key of a higher track shows the pennant, or the badge
    // (a region), after the deform's own track has applied: the deform is
    // judged by what the slot shows in the end, and the flag's is skipped
    for shown in ["to_pennant", "to_badge"] {
      let mut rig = Rig::of(banner());
      rig.set(0, "wave", true);
      rig.step(0.1);
      close_all(moved::<6>(&rig), WAVE);
      rig.set(1, shown, true);
      for _ in 0..30 {
        rig.step(0.1);
        assert!(list(&rig).is_empty(), "{shown}: {:?}", list(&rig));
      }
      // With the flag shown again, its deform moves it again
      rig.state.clear(1);
      rig.step(0.1);
      close_all(moved::<6>(&rig), WAVE);
    }
    // An animation that keys a deform for each of two names of one slot:
    // the one for the name shown applies, and the other waits its turn
    let mut rig = Rig::of(banner());
    rig.set(0, "either", true);
    rig.step(0.1);
    close_all(moved::<6>(&rig), WAVE);
    rig.set(1, "to_pennant", true);
    for _ in 0..12 {
      rig.step(0.1);
      close_all(moved::<8>(&rig), [3.0; 8]);
    }
    // A crossfade from an animation that deforms the flag to one that
    // shows the pennant and deforms that. From the step the incoming one
    // has weight the slot shows the pennant: the flag's deform is skipped
    // for the rest of the mix, and the pennant's grows in with it
    let mut rig = Rig::of(banner());
    rig.set(0, "wave", true);
    rig.step(0.1);
    rig.set(0, "fly", true);
    rig.step(0.0);
    close_all(moved::<6>(&rig), WAVE);
    for (step, mix) in [(0.05, 0.25), (0.05, 0.5), (0.05, 0.75), (0.05, 1.0)] {
      rig.step(step);
      assert_eq!(rig.shown().0, Some("pennant"));
      close_all(moved::<8>(&rig), [3.0 * mix; 8]);
    }
    // And a deform of an attachment the slot never shows: skipped for as
    // long as it plays
    let mut rig = Rig::of(banner());
    rig.set(0, "furl", true);
    for _ in 0..12 {
      rig.step(0.1);
      assert!(list(&rig).is_empty());
    }
    assert_eq!(log.count(log::Level::Warn), 0, "{:?}", log.warnings());
  }

  #[test]
  fn deforms_that_do_not_fit_warn_up_to_a_bound() {
    // A skeleton with more animations whose deforms do not fit than the
    // state remembers, each keying four positions for a flag of three:
    // the log is told of the first 64, and the list grows no further
    // however long they play
    let log = capture_log();
    let many = |mut builder: SkeletonDataBuilder| {
      for number in 0..80 {
        let name = format!("miss {number}");
        builder = builder.animation(clip(&name, 1.0, vec![deform("flag", 0.0, &[1.0; 8])]));
      }
      builder
    };
    let mut rig = Rig::of(banner_with(mesh(3), many));
    for round in 0..3 {
      for number in 0..80 {
        rig.set(0, &format!("miss {number}"), true);
        rig.step(0.3);
      }
      assert_eq!(rig.state.warned_deform.len(), MAX_WARNED, "round {round}");
      assert_eq!(log.containing("the deform is skipped"), MAX_WARNED);
    }
    // The bound is one version of the data's: new data is told of afresh,
    // of 64 more and no more than that
    rig.reload(banner_with(mesh(3), many));
    for round in 0..2 {
      for number in 0..80 {
        rig.set(0, &format!("miss {number}"), true);
        rig.step(0.3);
      }
      assert_eq!(rig.state.warned_deform.len(), MAX_WARNED, "round {round}");
      assert_eq!(log.containing("the deform is skipped"), 2 * MAX_WARNED);
    }
  }

  #[test]
  fn new_data_is_told_again_of_a_deform_that_does_not_fit() {
    let log = capture_log();
    // A flag of four positions under keys for three: told of once
    let mut rig = Rig::of(banner_with(mesh(4), |builder| builder));
    rig.set(0, "wave", true);
    for _ in 0..10 {
      rig.step(0.1);
    }
    assert_eq!(misfits(&log, "wave"), 1, "{:?}", log.warnings());
    // The data comes again with the flag cut to five, so the deform still
    // does not fit: told of once more, with the new count, and not once a
    // step
    rig.reload(banner_with(mesh(5), |builder| builder));
    for _ in 0..10 {
      rig.step(0.1);
      assert!(list(&rig).is_empty(), "{:?}", list(&rig));
    }
    assert_eq!(misfits(&log, "wave"), 2, "{:?}", log.warnings());
    let told = log.warnings().join("\n");
    assert!(told.contains("the mesh has 5"), "{told}");
    // It comes again fitting: nothing is said, and the deform moves the flag
    rig.reload(banner());
    for _ in 0..10 {
      rig.step(0.1);
      assert!(!list(&rig).is_empty());
    }
    assert_eq!(misfits(&log, "wave"), 2, "{:?}", log.warnings());
    // And a misfit after a fit is news again
    rig.reload(banner_with(mesh(4), |builder| builder));
    for _ in 0..10 {
      rig.step(0.1);
    }
    assert_eq!(misfits(&log, "wave"), 3, "{:?}", log.warnings());
  }

  #[test]
  fn a_deform_of_another_length_replaces_nothing_of_the_one_it_mixes_from() {
    // "stale" keys the flag's deform too, but for two positions where the
    // flag has three, so it is skipped. It replaces nothing of the
    // outgoing deform, which therefore fades with the mix as under an
    // animation that keys no deform: it is not held at full strength to
    // the mix's end
    let log = capture_log();
    let mut rig = Rig::of(banner());
    rig.set(0, "wave", true);
    rig.step(0.1);
    rig.set(0, "stale", true);
    for (step, left) in [
      (0.0, 1.0),
      (0.05, 0.75),
      (0.05, 0.5),
      (0.05, 0.25),
      (0.05, 0.0),
    ] {
      rig.step(step);
      close_all(moved(&rig), weighed(WAVE, left, RIPPLE, 0.0));
    }
    assert_eq!(misfits(&log, "stale"), 1, "{:?}", log.warnings());
    // Keys that are all empty fit any mesh, and replace as any deform of
    // the flag does: the outgoing key keeps its share, with no dip
    let still = |builder: SkeletonDataBuilder| {
      builder.animation(clip("flat", 1.0, vec![deform("flag", 0.0, &[])]))
    };
    let mut rig = Rig::of(banner_with(mesh(3), still));
    rig.set(0, "still", true);
    let wave = rig.set(1, "wave", true);
    rig.entry(wave).alpha = 0.5;
    rig.step(0.1);
    let flat = rig.set(1, "flat", true);
    rig.entry(flat).alpha = 0.5;
    rig.step(0.1);
    close_all(moved(&rig), weighed(WAVE, 0.25, RIPPLE, 0.0));
  }

  #[test]
  fn the_deform_steps_of_a_pose_keep_their_room() {
    // A steady step keeps the list of the deform timelines it applies, and
    // a pose made twice applies them once
    let mut rig = Rig::of(banner());
    rig.set(0, "wave", true);
    rig.set(1, "ripple", true);
    rig.step(0.1);
    let room = (rig.state.deforms.as_ptr(), rig.state.deforms.capacity());
    for _ in 0..20 {
      rig.step(0.1);
      assert_eq!(
        (rig.state.deforms.as_ptr(), rig.state.deforms.capacity()),
        room
      );
      assert!(rig.state.deforms.is_empty(), "taken as they are applied");
    }
    // Posed without their deforms taken, the tracks' deform keys are the
    // last pose's alone
    pose_unadvanced(&mut rig);
    pose_unadvanced(&mut rig);
    assert_eq!(rig.state.deforms.len(), 2);
    rig.deform();
    close_all(moved(&rig), RIPPLE);
  }

  /// A leg of two bones whose IK constraint "leg" (setup: mix 0, softness
  /// 2, bend positive, not stretching) reaches for "foot", and a "pelvis"
  /// whose transform constraint "level" (setup: every mix 0) copies the
  /// foot. The animations key them as named; "free" keys nothing. The
  /// default mix is 0.2 s
  fn constrained() -> SkeletonData {
    use crate::core::skeleton::{
      IkSetup, IkValues, SkeletonConstraintId, TransformConstraintMix, TransformConstraintSetup,
    };
    let leg = SkeletonConstraintId(0);
    let level = SkeletonConstraintId(1);
    let long = |x: f32| BoneSetup {
      x,
      length: 10.0,
      ..BoneSetup::default()
    };
    let ik = |mix: f32, softness: f32, positive: bool, stretch: bool| IkValues {
      mix,
      softness,
      bend: if positive {
        IkBend::Positive
      } else {
        IkBend::Negative
      },
      compress: false,
      stretch,
      max_stretch: None,
    };
    let ik_keys = |keys: Vec<(f32, IkValues)>| SkeletonTimeline::Ik {
      constraint: leg,
      frames: keys
        .into_iter()
        .map(|(time, key)| (time, key, SkeletonCurve::Linear))
        .collect(),
    };
    let lean = |rotate: f32, x: f32| SkeletonTimeline::TransformMix {
      constraint: level,
      frames: vec![(
        0.0,
        TransformConstraintMix {
          rotate,
          x,
          ..TransformConstraintMix::default()
        },
        SkeletonCurve::Linear,
      )],
    };
    SkeletonData::builder()
      .bone("root", None, BoneSetup::default())
      .bone("thigh", Some("root"), long(0.0))
      .bone("shin", Some("thigh"), long(10.0))
      .bone("foot", Some("root"), BoneSetup::default())
      .bone("pelvis", Some("root"), BoneSetup::default())
      .ik(
        "leg",
        &["thigh", "shin"],
        "foot",
        IkSetup {
          mix: 0.0,
          softness: 2.0,
          ..IkSetup::default()
        },
      )
      .transform_constraint(
        "level",
        &["pelvis"],
        "foot",
        TransformConstraintSetup::default(),
      )
      .animation(clip(
        "bend",
        1.0,
        vec![ik_keys(vec![
          (0.0, ik(1.0, 2.0, true, false)),
          (0.5, ik(1.0, 2.0, false, true)),
        ])],
      ))
      .animation(clip(
        "bent",
        1.0,
        vec![ik_keys(vec![(0.0, ik(1.0, 2.0, false, true))])],
      ))
      .animation(clip("free", 1.0, Vec::new()))
      .animation(clip(
        "strong",
        1.0,
        vec![
          ik_keys(vec![(0.0, ik(1.0, 2.0, true, false))]),
          lean(1.0, 1.0),
        ],
      ))
      .animation(clip(
        "weak",
        1.0,
        vec![
          ik_keys(vec![(0.0, ik(0.6, 2.0, true, false))]),
          lean(0.5, -1.0),
        ],
      ))
      .animation(clip(
        "over",
        1.0,
        vec![
          ik_keys(vec![(0.0, ik(1.0, 0.0, true, false))]),
          lean(1.0, 0.0),
        ],
      ))
      .default_mix(0.2)
      .build()
      .expect("a valid skeleton")
  }

  fn leg(rig: &Rig) -> crate::core::skeleton::IkValues {
    match rig.pose.constraints[0] {
      crate::core::skeleton::pose::ConstraintValues::Ik(values) => values,
      other => panic!("{other:?}"),
    }
  }

  fn level(rig: &Rig) -> crate::core::skeleton::TransformConstraintMix {
    match rig.pose.constraints[1] {
      crate::core::skeleton::pose::ConstraintValues::Transform(mix) => mix,
      other => panic!("{other:?}"),
    }
  }

  /// The leg's switches: bent the positive way, stretching
  fn switches(rig: &Rig) -> (bool, bool) {
    let values = leg(rig);
    (values.bend == IkBend::Positive, values.stretch)
  }

  #[test]
  fn a_constraint_s_switches_change_at_their_key_and_follow_the_attachment_rule_in_a_crossfade() {
    // They change at their key, whatever the curve between the keys
    let mut rig = Rig::of(constrained());
    rig.set(0, "bend", true);
    rig.step(0.25);
    assert_eq!(switches(&rig), (true, false));
    rig.step(0.24);
    assert_eq!(switches(&rig), (true, false));
    rig.step(0.01);
    assert_eq!(switches(&rig), (false, true));

    // A crossfade to an animation that keys none: at 0% of the mix the
    // outgoing entry's switches show; from the first step the incoming
    // entry has weight, the setup's do, though the outgoing entry still
    // weighs nine tenths
    let mut rig = Rig::of(constrained());
    rig.set(0, "bent", true);
    rig.step(0.1);
    assert_eq!(switches(&rig), (false, true));
    rig.set(0, "free", true);
    rig.step(0.0);
    assert_eq!(switches(&rig), (false, true));
    close(leg(&rig).mix, 1.0);
    rig.step(0.02);
    assert_eq!(switches(&rig), (true, false));
    close(leg(&rig).mix, 0.9);
    rig.step(0.3);
    assert_eq!(switches(&rig), (true, false));

    // The other way, the incoming entry's switches show from its first
    // step with weight
    let mut rig = Rig::of(constrained());
    rig.set(0, "free", true);
    rig.step(0.1);
    rig.set(0, "bent", true);
    rig.step(0.0);
    assert_eq!(switches(&rig), (true, false));
    rig.step(0.02);
    assert_eq!(switches(&rig), (false, true));
    close(leg(&rig).mix, 0.1);

    // A layer whose entry keys none leaves the track below its switches
    let mut rig = Rig::of(constrained());
    rig.set(0, "bent", true);
    rig.set(1, "free", true);
    rig.step(0.1);
    assert_eq!(switches(&rig), (false, true));
  }

  #[test]
  fn a_crossfade_between_two_keyed_mixes_has_no_dip() {
    // From "strong" (an IK mix of 1, rotate and x mixes of 1) to "weak"
    // (0.6; 0.5 and -1), over setup values of 0: each mix moves in a
    // straight line from one key to the other, never toward the setup's
    let mut rig = Rig::of(constrained());
    rig.set(0, "strong", true);
    rig.step(0.1);
    rig.set(0, "weak", true);
    rig.step(0.0);
    for step in 0..=5 {
      let m = (step as f32 * 0.25).min(1.0);
      close(leg(&rig).mix, 1.0 - 0.4 * m);
      close(level(&rig).rotate, 1.0 - 0.5 * m);
      close(level(&rig).x, 1.0 - 2.0 * m);
      rig.step(0.05);
    }
    // On a layer at half alpha over a track keying the setup's values, the
    // same, halved
    let mut rig = Rig::of(constrained());
    rig.set(0, "free", true);
    let first = rig.set(1, "strong", true);
    rig.entry(first).alpha = 0.5;
    rig.step(0.1);
    let second = rig.set(1, "weak", true);
    rig.entry(second).alpha = 0.5;
    rig.step(0.1);
    close(leg(&rig).mix, 0.5 * (1.0 - 0.4 * 0.5));
    close(level(&rig).rotate, 0.5 * (1.0 - 0.5 * 0.5));
  }

  #[test]
  fn an_ik_mix_is_clamped_after_the_tracks() {
    // Track 0 keys an IK mix of 1 and a softness of 0; track 1 adds the
    // same again (mix 1 over a setup of 0, softness 0 under a setup of 2),
    // to 2 and -2; track 2 replaces half way toward "weak"'s mix of 0.6
    let mut rig = Rig::of(constrained());
    rig.set(0, "over", true);
    let add = rig.set(1, "over", true);
    rig.entry(add).mix_blend = SkeletonMixBlend::Add;
    let half = rig.set(2, "weak", true);
    rig.entry(half).alpha = 0.5;
    rig.step(0.1);
    // Clamped after the last track (2 + (0.6 - 2) / 2 = 1.3, to 1), not
    // after each (1 + (0.6 - 1) / 2 = 0.8)
    close(leg(&rig).mix, 1.0);
    // Transform mixes are not clamped: 1 + 1, then half way to 0.5
    close(level(&rig).rotate, 1.25);
    // Without the third track the softness comes to -2, held at 0
    rig.state.clear(2);
    rig.step(0.1);
    close(leg(&rig).mix, 1.0);
    close(leg(&rig).softness, 0.0);
    close(level(&rig).rotate, 2.0);
  }

  #[test]
  fn a_spring_mix_is_clamped_after_the_tracks() {
    use crate::core::skeleton::pose::ConstraintValues;
    use crate::core::skeleton::{
      SkeletonConstraintId, SpringConstraintSetup, SpringConstraintValues,
    };
    // A spring of setup mix 0.5 and wind 0; "full" keys a mix of 1 and a
    // wind of 5, "none" a mix of 0
    let keys = |mix: f32, wind: f32| SkeletonTimeline::Spring {
      constraint: SkeletonConstraintId(0),
      frames: vec![(
        0.0,
        SpringConstraintValues {
          mix,
          wind,
          gravity: 0.0,
        },
        SkeletonCurve::Linear,
      )],
    };
    let data = SkeletonData::builder()
      .bone("root", None, BoneSetup::default())
      .bone(
        "hair",
        Some("root"),
        BoneSetup {
          length: 10.0,
          ..BoneSetup::default()
        },
      )
      .spring(
        "sway",
        "hair",
        SpringConstraintSetup {
          rotate: 1.0,
          mix: 0.5,
          ..SpringConstraintSetup::default()
        },
      )
      .animation(clip("full", 1.0, vec![keys(1.0, 5.0)]))
      .animation(clip("none", 1.0, vec![keys(0.0, 0.0)]))
      .build()
      .expect("a valid skeleton");
    let sway = |rig: &Rig| match rig.pose.constraints[0] {
      ConstraintValues::Spring(values) => values,
      other => panic!("{other:?}"),
    };
    // Added over itself the mix comes to 1.5, held at 1; the wind, which
    // has no range, comes to 10
    let mut rig = Rig::of(data.clone());
    rig.set(0, "full", true);
    let add = rig.set(1, "full", true);
    rig.entry(add).mix_blend = SkeletonMixBlend::Add;
    rig.step(0.1);
    close(sway(&rig).mix, 1.0);
    close(sway(&rig).wind, 10.0);
    // "none" added over itself comes to -0.5, held at 0
    let mut rig = Rig::of(data);
    rig.set(0, "none", true);
    let add = rig.set(1, "none", true);
    rig.entry(add).mix_blend = SkeletonMixBlend::Add;
    rig.step(0.1);
    close(sway(&rig).mix, 0.0);
  }
}
