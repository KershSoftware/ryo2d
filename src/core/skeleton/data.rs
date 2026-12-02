//! The skeleton asset: bones, slots, regions, skins, animations and events,
//! immutable once built and checked.

use std::collections::HashMap;
use std::sync::Arc;

use super::animation::SkeletonClip;
use super::bounds::BoneReaches;
use super::builder::SkeletonDataBuilder;
use super::constrain::ConstraintBones;
use super::constraint::{SkeletonConstraint, SkeletonConstraintId};
use super::skin::SkeletonSkin;
use crate::core::asset::{Asset, AssetId, Handle};
use crate::core::graphics::Image;
use crate::core::types::Color;

/// A bone's index in [`SkeletonData::bones`]. A skeleton has at most 255
/// bones, so an index fits a `u8`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct BoneId(pub u8);

impl BoneId {
  /// The index as a `usize`, for indexing the bone list
  pub fn index(self) -> usize {
    usize::from(self.0)
  }
}

/// A set of a skeleton's bones, by index: a skeleton has at most 255
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct BoneSet([u64; 4]);

impl BoneSet {
  pub(crate) fn set(&mut self, bone: usize) {
    if let Some(word) = self.0.get_mut(bone / 64) {
      *word |= 1 << (bone % 64);
    }
  }

  pub(crate) fn has(&self, bone: usize) -> bool {
    self
      .0
      .get(bone / 64)
      .is_some_and(|word| word & (1 << (bone % 64)) != 0)
  }
}

/// A slot's index in [`SkeletonData::slots`] (its place in the setup draw
/// order). A skeleton has at most 255 slots, so an index fits a `u8`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SlotId(pub u8);

impl SlotId {
  /// The index as a `usize`, for indexing the slot list
  pub fn index(self) -> usize {
    usize::from(self.0)
  }
}

/// Which of its parent's transform a bone takes on (Spine's five modes)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum BoneInherit {
  /// The parent's full transform: translation, rotation, scale, shear and
  /// reflection
  #[default]
  Normal,
  /// Only the parent's translation
  OnlyTranslation,
  /// Everything but the parent's rotation and reflection
  NoRotationOrReflection,
  /// Everything but the parent's scale
  NoScale,
  /// Everything but the parent's scale and reflection
  NoScaleOrReflection,
}

/// One bone of a skeleton and its setup pose. Angles are radians, y down and
/// positive rotation clockwise, as in the rest of the engine
#[derive(Debug, Clone, PartialEq)]
pub struct BoneData {
  pub name: Arc<str>,
  /// The parent bone, always earlier in the list; `None` for a root
  pub parent: Option<BoneId>,
  /// The bone's length, for debug drawing and IK
  pub length: f32,
  pub x: f32,
  pub y: f32,
  /// Radians
  pub rotation: f32,
  pub scale_x: f32,
  pub scale_y: f32,
  /// Radians
  pub shear_x: f32,
  /// Radians
  pub shear_y: f32,
  pub inherit: BoneInherit,
}

/// How a slot's attachment blends with what is drawn under it
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum SlotBlend {
  #[default]
  Normal,
  Additive,
  Multiply,
  Screen,
}

/// One slot of a skeleton: a place on a bone where one attachment at a time
/// shows, with its setup colour and attachment. Slots are listed in setup
/// draw order
#[derive(Debug, Clone, PartialEq)]
pub struct SlotData {
  pub name: Arc<str>,
  pub bone: BoneId,
  /// The setup colour (sRGB with alpha), multiplied into the attachment's
  pub color: Color,
  /// The setup attachment's name, looked up in the skin, or none
  pub attachment: Option<Arc<str>>,
  pub blend: SlotBlend,
}

/// A named pixel rectangle of an image: one part of an atlas, or a whole
/// image for one part
#[derive(Debug, Clone, PartialEq)]
pub struct SkeletonRegion {
  pub name: Arc<str>,
  pub image: Handle<Image>,
  pub x: u32,
  pub y: u32,
  pub width: u32,
  pub height: u32,
}

/// An event a skeleton's animations can fire, with its default values. An
/// event key can override them
#[derive(Debug, Clone, PartialEq)]
pub struct SkeletonEventData {
  pub name: Arc<str>,
  pub int: i32,
  pub float: f32,
  pub string: Arc<str>,
  /// A sound to play when the event fires: the engine plays it for a
  /// skeleton with a [`SkeletonSounds`](super::SkeletonSounds), and a game
  /// may play it itself from the `SkeletonEvent`
  pub audio: Option<SkeletonEventAudio>,
}

impl SkeletonEventData {
  /// An event with zero values, an empty string and no audio
  pub fn new(name: impl Into<Arc<str>>) -> Self {
    Self {
      name: name.into(),
      int: 0,
      float: 0.0,
      string: Arc::from(""),
      audio: None,
    }
  }
}

/// The sound an event names: a path (a string, not a loaded asset), with its
/// volume and stereo balance
#[derive(Debug, Clone, PartialEq)]
pub struct SkeletonEventAudio {
  pub path: Arc<str>,
  pub volume: f32,
  /// -1 (left) to 1 (right)
  pub balance: f32,
}

/// A skeleton: its bones, slots, image regions, skins, animations and
/// events. Built in code with [`SkeletonData::builder`] (or read from a
/// `.skeleton.ron` file, below), checked once, and shared by every skeleton entity that uses it
///
/// # The file
///
/// A `.skeleton.ron` file holds one skeleton. Every field may be left
/// out, taking the value in the comment; a file that names nothing is an empty
/// skeleton. Angles are degrees (y down, positive clockwise), lengths are in
/// the bones' units, times are seconds, and colours are written as the
/// particle files write them (`"#rrggbb"`, `"#rrggbbaa"` or `(r:, g:, b:, a:)`,
/// the `a` 255 when left out). An option is written without `Some(..)`:
///
/// ```ron
/// (
///   // Images by name: paths from the asset root, as every other asset file writes them
///   images: { "parts": "rigs/hero.png", "gear": "rigs/gear/extra.png" },
///   // Regions by name: an image and its pixel rectangle (x, y, width, height)
///   regions: {
///     "torso": (image: "parts", rect: (64, 0, 48, 80)),
///     "gear": (image: "gear", rect: (0, 0, 16, 16)),
///   },
///   // Bones, parents first
///   bones: [
///     (name: "root"),
///     (name: "torso", parent: "root", length: 40,             // no parent, 0
///      x: 0, y: -40, rotation: 90,                            // 0, 0, 0
///      scale_x: 1, scale_y: 1, shear_x: 0, shear_y: 0,        // 1, 1, 0, 0
///      inherit: Normal),                                      // Normal, OnlyTranslation,
///                                                             // NoRotationOrReflection,
///                                                             // NoScale, NoScaleOrReflection
///     (name: "arm", parent: "torso", length: 30),
///     (name: "aim", parent: "root"),                          // a target for the constraints
///   ],
///   // Slots in setup draw order, back to front
///   slots: [
///     (name: "torso", bone: "torso", attachment: "torso",     // no attachment
///      color: "#ffffff", blend: Normal),                      // white; Normal, Additive,
///                                                             // Multiply, Screen
///     (name: "gear", bone: "arm"),
///   ],
///   // Skins, each slot's attachments by name; "default" is always there
///   skins: {
///     "default": {
///       "torso": {
///         "torso": Region(region: "torso",
///                         x: 0, y: 0, rotation: 0,            // 0, 0, 0
///                         scale_x: 1, scale_y: 1,             // 1, 1
///                         width: 48, height: 80,              // the region's size
///                         // The pixel (from the region's top-left, y down) that x, y and
///                         // rotation place, and a second pixel: the image is turned so the
///                         // line from one to the other lies along the bone's x axis
///                         pivot: (24, 4),                     // default: the centre
///                         along: (24, 76),                    // default: no turn
///                         color: "#ffffff"),                  // white
///       },
///       "gear": {
///         "muzzle": Point(x: 3, y: 4, rotation: 90),
///         "hit": BoundingBox(vertices: [(0, 0), (10, 0), (10, 10)]),
///         // Hull is how many of the first vertices outline the mesh (0 for none).
///         // UVs run 0 to 1 across the region; triangles index the vertices
///         "cape": Mesh(
///           region: "torso",
///           uvs: [(0, 0), (1, 0), (1, 1), (0, 1)],
///           triangles: [0, 1, 2, 0, 2, 3],
///           hull: 4,                                          // 0
///           // A vertex is weighted over bones, each (bone, x, y, weight): x and y are
///           // where it sits in that bone's space, and a vertex's weights are scaled to
///           // sum to 1. Or unweighted: positions in the slot's bone
///           vertices: Weighted([
///             [("torso", -20, 0, 1)],
///             [("torso", 20, 0, 1)],
///             [("arm", 20, 0, 0.75), ("torso", 20, 60, 0.25)],
///             [("arm", -20, 0, 1)],
///           ]),
///           color: "#ffffff"),                                // white
///         "flag": Mesh(region: "torso", uvs: [(0, 0), (1, 0), (1, 1)], triangles: [0, 1, 2],
///                      vertices: Unweighted([(0, 0), (64, 0), (64, 40)])),
///       },
///     },
///     "red": { "gear": { "gear": Region(region: "gear") } },
///   },
///   // Constraints, in the order they apply: a bone's rule for where it ends up after
///   // animation. Each names its bones (an IK chain runs from parent to child), a target
///   // bone that is not one of them nor below one, and settings, each with its default
///   constraints: [
///     // IK turns one bone, two bones or a chain (up to 16) so the last one's tip reaches the
///     // target. The last bone needs a length, and so does a lone bone that stretches or compresses
///     Ik(name: "reach", bones: ["torso", "arm"], target: "aim",
///        mix: 1,                                             // 0 (animated) to 1 (solved)
///        softness: 0,                                        // two bones, a distance
///        bend: Positive,                                     // two bones: Positive or
///                                                            // Negative; a chain: those
///                                                            // or Pose (its default)
///        compress: false, stretch: false, uniform: false,    // compress: one bone; the
///                                                            // others: not a chain
///        max_stretch: 1.5),                                  // stretch up to this times the
///                                                            // reach (at least 1; left out:
///                                                            // no limit); not a chain
///     // A transform constraint copies the target's rotation, place, scale and shear by a
///     // mix each (0 leaves it, 1 copies it; outside 0 to 1 is allowed) plus an offset
///     Transform(name: "level", bones: ["arm"], target: "aim",
///               mix: (rotate: 1, x: 0, y: 0, scale_x: 0, scale_y: 0, shear_y: 0),   // all 0
///               offset: (rotation: 0, x: 0, y: 0, scale_x: 0, scale_y: 0, shear_y: 0), // all 0
///               local: false, relative: false),              // false, false
///     // A spring gives one bone secondary motion: it lags behind where animation puts the
///     // bone and swings back. It names a bone, no target; a strand lists parent before child
///     Spring(name: "sway", bone: "arm",
///            x: 0, y: 0, rotate: 1, scale_x: 0,              // what it moves, 0 to 1 each
///                                                            // (all 0; at least one above
///                                                            // 0; rotate and scale_x need
///                                                            // a length)
///            inertia: 0.5,                                   // 0.5; 0 to 1
///            strength: 100, damping: 5,                      // 100 (above 0), 5
///            wind: 0, gravity: 0,                            // 0, 0; units a second squared
///            limit: 5000,                                    // 5000; units a second
///            mix: 1),                                        // 1; 0 to 1
///   ],
///   // Events with default values, and a sound (played by the engine for a skeleton
///   // with SkeletonSounds, or by the game from its SkeletonEvent)
///   events: {
///     "step": (int: 1, float: 2.5, string: "left",            // 0, 0, ""
///              audio: (path: "audio/step.ogg",                // no audio
///                      volume: 0.8, balance: -0.5)),          // 1, 0
///     "hit": (),
///   },
///   animations: {
///     "walk": (
///       duration: 1.0,
///       bones: {
///         "torso": (
///           // A key is (time, value) or (time, value, curve), the curve
///           // easing to the next key: Linear (the default), Stepped, or
///           // Bezier(x1, y1, x2, y2) with x1 and x2 within 0 to 1
///           rotate: [(0.0, 0.0), (0.5, 20.0, Stepped), (1.0, 0.0, Bezier(0.25, 0.1, 0.75, 0.9))],
///           // Values are changes from the setup pose, but scale is a
///           // factor of it. Translate, scale and shear key both axes
///           translate: [(0.0, (0, 0)), (1.0, (4, -2))],
///           scale: [(0.0, (1, 1)), (1.0, (1.5, 1.5))],
///           shear: [(0.0, (0, 0)), (1.0, (10, -10))],
///         ),
///         "arm": (
///           // Or one axis at a time (not both on one bone)
///           translate_x: [(0.0, 0), (1.0, 3)],
///           translate_y: [(0.0, 0), (1.0, -3)],
///           scale_x: [(0.0, 1), (1.0, 2)],
///           scale_y: [(0.0, 1), (1.0, 0.5)],
///           shear_x: [(0.0, 0), (1.0, 20)],
///           shear_y: [(0.0, 0), (1.0, -20)],
///         ),
///       },
///       slots: { "gear": (
///         attachment: [(0.0, "gear"), (0.5, None)],           // None hides the slot
///         color: [(0.0, "#ffffff"), (1.0, "#ff000000", Stepped)],
///         // The shape of a mesh the slot shows, by its attachment's name. A key
///         // holds an offset from the setup shape, x then y, for each position
///         // of the mesh: a vertex each when unweighted (in the slot's bone), an
///         // influence each when weighted (in that influence's bone). [] is no
///         // offset, the setup shape
///         deform: { "flag": [(0.0, []), (0.5, [0, -6, 0, -6, 0, 6], Bezier(0.25, 0, 0.75, 1)), (1.0, [])] },
///       ) },
///       // Constraints by name: an IK constraint's `ik` keys (mix, softness, bend,
///       // compress, stretch), a transform constraint's `transform` keys (its six mixes)
///       // or a spring's `spring` keys (mix, wind, gravity). A value a key leaves out is
///       // the constraint's setup value. The numbers ease to the next key by its curve;
///       // the switches change at their key
///       constraints: {
///         "reach": (ik: [(0.0, (mix: 1)), (0.5, (mix: 0.5, softness: 4, bend: Negative), Stepped)]),
///         "level": (transform: [(0.0, (rotate: 1)), (1.0, (rotate: 0.5, x: 0.25))]),
///         "sway": (spring: [(0.0, (wind: 0)), (0.5, (mix: 0.5, wind: 40, gravity: 10))]),
///       },
///       // Every slot, back to front, or None for the setup order
///       draw_order: [(0.25, ["gear", "torso"]), (0.75, None)],
///       // (time, event) or (time, event, values) with any of
///       // int, float, string, volume and balance
///       events: [(0.5, "step"), (0.75, "step", (int: 9, volume: 0.3))],
///     ),
///     "run": (duration: 0.5),
///   },
///   // Seconds to mix between animations: the default, and by pair
///   mixes: { default: 0.1, pairs: [("walk", "run", 0.2)] },
/// )
/// ```
///
/// A region attachment's `width` and `height` are its region's size when left
/// out. Its `pivot` and `along` are pixels of its region (from its top-left,
/// y down), so they stay on the same pixels when it is drawn at another
/// size; an `along` at the pivot (the centre when `pivot` is left out), or
/// either not finite, fails to load. A mesh's `hull` is 0 when left out,
/// its positions are in pixels (no angles occur) and a vertex's weights are
/// normalised as it loads. A deform names an attachment some skin has in
/// its slot, and its keys are
/// each empty or one length, an x and a y for each position; that they fit
/// a mesh is found when the animation plays, since the skins worn decide
/// what a name shows, and a deform that does not fit the attachment of
/// its name is skipped with one warning. A draw-order key lists the slots
/// by name. A constraint's timeline keys a constraint of its own kind, and
/// a key sets no switch its constraint could not have (`compress` on two
/// bones, say), as a setup sets none. A bone
/// or slot of an animation, a region's image, an attachment's region, a
/// mesh influence's bone, a deform's attachment (in its slot, in some
/// skin), an animation's constraint and an event key's event are names the
/// file declares, and so are a constraint's bones and target and a spring's
/// bone. Unknown
/// fields are refused, so a misspelt one fails rather than doing nothing,
/// and so is a name written twice in one map.
///
/// The images are the skeleton's dependencies: it is ready once they are, one
/// that does not load fails it (`AssetError::Dependency`), and saving one
/// checks the skeleton again (a region's rectangle must lie within its
/// image). A mistake fails the load with `AssetError::Decode`: a RON error at
/// its line and column, or `SkeletonError`'s item and problem
/// (`bone "arm": ...`, `animation "walk" timeline 0 (rotate): ...`). A failed
/// reload keeps the last good skeleton. Every registry reads these files.
#[derive(Debug, Clone)]
pub struct SkeletonData {
  pub(super) bones: Vec<BoneData>,
  pub(super) slots: Vec<SlotData>,
  pub(super) regions: Vec<SkeletonRegion>,
  pub(super) constraints: Vec<SkeletonConstraint>,
  pub(super) animations: Vec<SkeletonClip>,
  pub(super) events: Vec<SkeletonEventData>,
  /// The names and the skins, shared with every skeleton entity that uses
  /// this data
  pub(super) index: Arc<SkeletonIndex>,
  /// The animations' names, durations and mixes, shared with every
  /// animation state that plays this data
  pub(super) catalogue: Arc<AnimationCatalogue>,
}

/// What a skeleton entity needs of its data when a game asks it for a bone,
/// a point or a bounding box by name, or names a skin: the names, each
/// slot's bone, and the skins; and what its step needs to apply the
/// constraints, worked out once. Shared, so a skeleton keeps it without
/// borrowing the data, and a reload (new data) is a new index
#[derive(Debug)]
pub(crate) struct SkeletonIndex {
  pub(super) bone_names: HashMap<Arc<str>, BoneId>,
  pub(super) slot_names: HashMap<Arc<str>, SlotId>,
  pub(super) constraint_names: HashMap<Arc<str>, SkeletonConstraintId>,
  pub(super) skin_names: HashMap<Arc<str>, usize>,
  /// The default skin is always first
  pub(super) skins: Vec<SkeletonSkin>,
  /// Each slot's bone, by slot index
  pub(super) slot_bones: Vec<BoneId>,
  /// The bones each constraint moves, for a step's constraint pass
  pub(super) constraint_bones: ConstraintBones,
  /// How far each bone's attachments reach, by bone index, for the box a
  /// pose keeps
  pub(super) reaches: BoneReaches,
}

/// What an animation state needs to know of a skeleton's animations when a
/// call names one: each name's index and duration, and the mixes. Shared, so
/// a state keeps it without borrowing the data, and a reload (new data) is a
/// new catalogue
#[derive(Debug)]
pub(crate) struct AnimationCatalogue {
  pub(super) names: HashMap<Arc<str>, usize>,
  pub(super) durations: Vec<f32>,
  /// Mix durations by (from, to) animation index
  pub(super) mixes: HashMap<(usize, usize), f32>,
  pub(super) default_mix: f32,
}

impl AnimationCatalogue {
  /// The animation called `name`, as an index
  pub(crate) fn index(&self, name: &str) -> Option<usize> {
    self.names.get(name).copied()
  }

  /// The animation called `name`: its index, and the data's own copy of
  /// the name, to share
  pub(crate) fn find(&self, name: &str) -> Option<(usize, &Arc<str>)> {
    self
      .names
      .get_key_value(name)
      .map(|(name, &index)| (index, name))
  }

  /// The animation's duration (0 for an index out of range)
  pub(crate) fn duration(&self, index: usize) -> f32 {
    self.durations.get(index).copied().unwrap_or(0.0)
  }

  /// The mix from one animation to another by index: the pair's own, else
  /// the default. `None` (no animation, or the empty animation) takes the
  /// default
  pub(crate) fn mix(&self, from: Option<usize>, to: Option<usize>) -> f32 {
    from
      .zip(to)
      .and_then(|pair| self.mixes.get(&pair).copied())
      .unwrap_or(self.default_mix)
  }
}

impl Asset for SkeletonData {}

/// One version of a skeleton's data in the store: its id and the store's
/// version of it. A reload keeps the id and moves the version on, so what
/// is made from the data is made again when this changes
pub(crate) type DataVersion = (AssetId<SkeletonData>, u64);

impl SkeletonData {
  /// The name of the skin every skeleton has, which attachments go into
  /// unless they name another
  pub const DEFAULT_SKIN: &'static str = "default";

  /// Starts building a skeleton in code
  pub fn builder() -> SkeletonDataBuilder {
    SkeletonDataBuilder::new()
  }

  /// The bones, parents before children
  pub fn bones(&self) -> &[BoneData] {
    &self.bones
  }

  /// The slots, in setup draw order
  pub fn slots(&self) -> &[SlotData] {
    &self.slots
  }

  /// The image regions, which region attachments index
  pub fn regions(&self) -> &[SkeletonRegion] {
    &self.regions
  }

  /// Every skin, the default skin first
  pub fn skins(&self) -> &[SkeletonSkin] {
    &self.index.skins
  }

  /// The skin named [`SkeletonData::DEFAULT_SKIN`], which every skeleton has
  /// (it may be empty)
  pub fn default_skin(&self) -> &SkeletonSkin {
    &self.index.skins[0]
  }

  /// The skin called `name`
  pub fn skin(&self, name: &str) -> Option<&SkeletonSkin> {
    let index = &self.index;
    index.skin_names.get(name).map(|&skin| &index.skins[skin])
  }

  /// The constraints, in the order they apply
  pub fn constraints(&self) -> &[SkeletonConstraint] {
    &self.constraints
  }

  pub fn animations(&self) -> &[SkeletonClip] {
    &self.animations
  }

  /// The events the animations fire, which event keys index
  pub fn events(&self) -> &[SkeletonEventData] {
    &self.events
  }

  /// The bone called `name`
  pub fn bone(&self, name: &str) -> Option<BoneId> {
    self.index.bone_names.get(name).copied()
  }

  /// The slot called `name`
  pub fn slot(&self, name: &str) -> Option<SlotId> {
    self.index.slot_names.get(name).copied()
  }

  /// The constraint called `name`
  pub fn constraint(&self, name: &str) -> Option<SkeletonConstraintId> {
    self.index.constraint_names.get(name).copied()
  }

  /// The animation called `name`
  pub fn animation(&self, name: &str) -> Option<&SkeletonClip> {
    self
      .catalogue
      .index(name)
      .and_then(|index| self.animations.get(index))
  }

  /// The mix duration, in seconds, from animation `from` to `to`: the pair's
  /// own, else the default mix
  pub fn mix(&self, from: &str, to: &str) -> f32 {
    let catalogue = &self.catalogue;
    match (catalogue.index(from), catalogue.index(to)) {
      (Some(from), Some(to)) => catalogue.mix(Some(from), Some(to)),
      _ => catalogue.default_mix,
    }
  }

  /// The mix used between animations with no mix of their own
  pub fn default_mix(&self) -> f32 {
    self.catalogue.default_mix
  }

  /// The animations' names, durations and mixes, shared
  pub(crate) fn catalogue(&self) -> &Arc<AnimationCatalogue> {
    &self.catalogue
  }

  /// The names and the skins, shared
  pub(crate) fn index(&self) -> &Arc<SkeletonIndex> {
    &self.index
  }
}
