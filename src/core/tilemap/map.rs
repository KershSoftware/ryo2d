//! The map: layers of tiles, objects or an image over a list of tilesets.

use std::collections::BTreeMap;
use std::sync::Arc;

use glam::{IVec2, UVec2, Vec2};

use super::grid::TileGrid;
use super::grid_shape::{GridShape, MapGrid};
use super::property::Properties;
use super::tile::Tile;
use super::tileset::Tileset;
use crate::core::asset::{Asset, Handle};
use crate::core::ecs::Component;
use crate::core::graphics::Image;
use crate::core::physics::CellRect;
use crate::core::render::batch::{BlendMode, Filter};
use crate::core::types::Color;

/// Where a tileset of a map comes from
#[derive(Clone, Debug)]
pub enum TilesetSource {
  /// A tileset asset, shared with other maps
  Asset(Handle<Tileset>),
  /// A tileset the map owns
  Embedded(Arc<Tileset>),
}

/// Values painted on an integer layer: 0 is empty
#[derive(Clone, Debug, Default, PartialEq)]
pub struct IntGrid {
  pub size: UVec2,
  pub values: Vec<i32>,
  /// What each value is called
  pub names: BTreeMap<i32, String>,
}

impl IntGrid {
  /// The value at `cell`; `None` if empty or outside
  pub fn get(&self, cell: IVec2) -> Option<i32> {
    if cell.x < 0 || cell.y < 0 || cell.x as u32 >= self.size.x || cell.y as u32 >= self.size.y {
      return None;
    }
    let v = *self
      .values
      .get(cell.y as usize * self.size.x as usize + cell.x as usize)?;
    (v != 0).then_some(v)
  }
}

/// What every kind of layer has. A spawned map's layer entities carry it
/// as a component (their `Transform` carries the offset, less the floor's
/// height on a floor above the ground: [`MapFloors`](super::MapFloors))
#[derive(Component, Clone, Debug, PartialEq)]
pub struct LayerInfo {
  pub id: u32,
  pub name: String,
  pub class: Option<String>,
  /// Shift in pixels
  pub offset: Vec2,
  /// The storey it is on: 0 is the ground floor (Tiled's reserved `floor`
  /// property, which a group passes to its layers). On a higher floor the
  /// layer stands in ground space, its offset less its floor's height
  /// ([`MapFloors`](super::MapFloors)), so what it holds sits where
  /// characters stand. Read as the map lands
  pub floor: u8,
  pub opacity: f32,
  pub tint: Color,
  /// How much of the camera's motion the layer follows; one is fixed to the
  /// world
  pub parallax: Vec2,
  pub visible: bool,
  pub blend: BlendMode,
  /// How a tile or object layer's tiles are sampled drawn at another size
  /// (`Filter::Default`: nearest on the pixel-art target, smooth otherwise;
  /// Tiled's `filter` property); image layers draw with the default
  pub filter: Filter,
  /// Whether its tiles' shapes collide
  pub collides: bool,
  /// Whether its tiles' shapes block light; `None` means as `collides`
  pub occludes: Option<bool>,
  /// Whether the shadows it casts shadow their own area: each wall's
  /// faces toward a light cast, so a wall's top stays dark beyond its near
  /// face (Tiled's reserved `self_shadow` property; off by default). Layers
  /// that occlude together shadow themselves if any of them does
  pub self_shadow: bool,
  /// Whether its tiles sort among the entities by their y
  pub y_sorted: bool,
  /// Whether lights shade it
  pub lit: bool,
  /// For an LDtk sub-layer, the editor id of the layer it is part of
  /// (`None` for every other layer). An LDtk layer whose tiles stack in a
  /// cell, sit off the grid or fade keeps those tiles in sub-layers named
  /// after it (`Ground#1`, `Ground#2`...), listed after the editor's layers.
  /// A sub-layer draws with the settings of the layer it is part of, as
  /// they are now (`visible`, `y_sorted`, `lit`, `parallax`, `blend`,
  /// `tint`, its entity's `RenderLayers` and `Disabled`), at its z and just
  /// after it; its own `offset` and `opacity` lie over that layer's. Edits
  /// by that layer clear the cells they touch in its sub-layers
  pub part_of: Option<u32>,
  pub properties: Properties,
}

impl LayerInfo {
  /// A visible, opaque, lit layer
  pub fn new(id: u32, name: impl Into<String>) -> LayerInfo {
    LayerInfo {
      id,
      name: name.into(),
      class: None,
      offset: Vec2::ZERO,
      floor: 0,
      opacity: 1.0,
      tint: Color::WHITE,
      parallax: Vec2::ONE,
      visible: true,
      blend: BlendMode::default(),
      filter: Filter::Default,
      collides: true,
      occludes: None,
      self_shadow: false,
      y_sorted: false,
      lit: true,
      part_of: None,
      properties: Properties::default(),
    }
  }
}

/// The shape of a map object
#[derive(Clone, Debug, PartialEq)]
pub enum ObjectShape {
  Rect,
  Ellipse,
  Point,
  Capsule,
  Polygon(Vec<Vec2>),
  Polyline(Vec<Vec2>),
  Text(String),
}

/// An object placed on an object layer
#[derive(Clone, Debug, PartialEq)]
pub struct MapObjectData {
  /// Unique in the map, as the file wrote it
  pub id: String,
  pub name: String,
  pub class: Option<String>,
  /// The top-left corner of the object's rectangle in map pixels (the origin
  /// of the points, for a polygon or polyline). A tile object loaded from
  /// Tiled, whose own position is its alignment point, is moved here.
  ///
  /// On isometric and oblique maps, whose objects Tiled stores in a space
  /// of the grid's own, an object loaded from Tiled is at its projected
  /// position: its rectangle, ellipse or capsule loads as a
  /// [`Polygon`](ObjectShape::Polygon) of its projected outline, and a
  /// polygon's or polyline's points are projected, each point a step from
  /// this position (a point, text or tile object keeps its box)
  pub position: Vec2,
  /// The width and height of the object's rectangle in pixels: zero for a
  /// shape loaded as projected points on an isometric or oblique map
  pub size: Vec2,
  /// Radians, positive clockwise on screen (y down), turning the object about
  /// `position`
  pub rotation: f32,
  pub shape: ObjectShape,
  /// The tile drawn, for a tile object
  pub tile: Option<Tile>,
  pub visible: bool,
  pub properties: Properties,
}

/// A picture laid across the map. A spawned map's image layer entities
/// carry it as a component
#[derive(Component, Clone, Debug, PartialEq)]
pub struct ImageLayer {
  /// The picture; `None` for a layer given none (Tiled makes a new image
  /// layer so), which draws nothing
  pub image: Option<Handle<Image>>,
  pub repeat_x: bool,
  pub repeat_y: bool,
  /// The colour the picture draws clear where it holds it (Tiled's
  /// transparent colour; its alpha is not compared)
  pub transparent: Option<Color>,
}

/// What a layer holds
#[derive(Clone, Debug)]
pub enum LayerKind {
  Tiles {
    tiles: TileGrid,
    intgrid: Option<IntGrid>,
    /// Where the layer's cells are in its pixels: the map's grid
    /// ([`TileMap::grid`]) unless the file gave the layer a grid of its own
    /// (LDtk does, a square one of its own cell size). The tiles and the
    /// int grid then count cells of this grid
    grid: MapGrid,
  },
  Objects(Vec<MapObjectData>),
  Image(ImageLayer),
}

/// A layer: what every layer has, and what it holds
#[derive(Clone, Debug)]
pub struct MapLayer {
  pub info: LayerInfo,
  pub kind: LayerKind,
}

/// The smallest rectangle holding every cell with a tile in `grids`
/// (empty when none has one): an infinite map's bounds, which a world
/// file's level rectangle is worked out with too
pub(crate) fn tiles_bounds<'a>(grids: impl IntoIterator<Item = &'a TileGrid>) -> CellRect {
  grids
    .into_iter()
    .map(TileGrid::tile_extent)
    .fold(CellRect::default(), CellRect::union)
}

/// A map of layers over tilesets, from a file or built in code
#[derive(Clone, Debug)]
pub struct TileMap {
  /// A bounded map's size in cells; zero for an infinite map (use
  /// [`bounds`](Self::bounds))
  pub size: UVec2,
  /// A cell's size in pixels
  pub tile_size: UVec2,
  /// How its cells are laid out: Tiled's orientation, orthogonal unless
  /// set ([`with_shape`](Self::with_shape)). A tile layer copies the map's
  /// grid ([`grid`](Self::grid)) as it is added, so setting this field
  /// moves none of the layers already there; `with_shape` does
  pub shape: GridShape,
  /// Whether its tile layers hold any cell, negative ones included (a
  /// Tiled infinite map): its layers' grids are unbounded and its `size`
  /// is zero
  pub infinite: bool,
  /// The tilesets; a [`Tile`]'s `tileset` indexes this
  pub tilesets: Vec<TilesetSource>,
  /// Bottom first
  pub layers: Vec<MapLayer>,
  pub class: Option<String>,
  pub background: Option<Color>,
  /// Where parallax is measured from, in map pixels: a camera centred here
  /// shows every layer where it would be without parallax (Tiled's Parallax
  /// Origin; the map's top-left corner, zero, unless the file moves it)
  pub parallax_origin: Vec2,
  pub properties: Properties,
  /// For each tile layer, the highest tile id it used of each tileset, as
  /// loaded: the loader's check measures them against the tilesets once those
  /// are in. A layer index, a tileset index and an id
  pub(crate) used_ids: Vec<(usize, u16, u32)>,
  /// Where the file names each of its dependencies
  pub(crate) dependency_places: super::tiled::build::DependencyPlaces,
  /// For a Tiled infinite map, the engine chunks its file's chunks touch,
  /// any tile layer's, by row (empty for every other map): a stream leaves
  /// them to the file, the parts Tiled left empty included
  pub(crate) file_chunks: Vec<IVec2>,
}

impl Asset for TileMap {}

impl TileMap {
  /// An empty map of `size` cells of `tile_size` pixels. Spawned, each of
  /// its tile layers has every chunk of its size (`CHUNK_SIZE` cells a
  /// side), each kept by its collision, shadows and change tracking, so a
  /// huge map built this way is slow to land and costly to keep however few
  /// tiles it holds; [`infinite`](Self::infinite) costs nothing until a
  /// tile is written
  pub fn new(size: UVec2, tile_size: UVec2) -> TileMap {
    TileMap {
      size,
      tile_size,
      shape: GridShape::Orthogonal,
      infinite: false,
      tilesets: Vec::new(),
      layers: Vec::new(),
      class: None,
      background: None,
      parallax_origin: Vec2::ZERO,
      properties: Properties::default(),
      used_ids: Vec::new(),
      dependency_places: Default::default(),
      file_chunks: Vec::new(),
    }
  }

  /// An empty infinite map of cells of `tile_size` pixels: its tile layers
  /// ([`add_tile_layer`](Self::add_tile_layer)) are unbounded and grow
  /// wherever a tile is written, negative cells included
  pub fn infinite(tile_size: UVec2) -> TileMap {
    TileMap {
      infinite: true,
      ..TileMap::new(UVec2::ZERO, tile_size)
    }
  }

  /// The map with its cells laid out as `shape` (isometric, staggered,
  /// hexagonal or oblique, as Tiled's maps are), its tile layers moved onto
  /// the new grid where they had the map's.
  ///
  /// ```
  /// use ryo2d::prelude::*;
  ///
  /// let mut map = TileMap::new(UVec2::new(10, 10), UVec2::new(64, 32))
  ///   .with_shape(GridShape::Isometric);
  /// let ground = map.add_tile_layer("ground");
  /// // Cell (0, 0) is the top diamond, its top vertex half the map across
  /// assert_eq!(map.grid().cell_center(IVec2::ZERO), Vec2::new(320.0, 16.0));
  /// assert!(matches!(
  ///   &map.layers[ground].kind,
  ///   LayerKind::Tiles { grid, .. } if *grid == map.grid()
  /// ));
  /// ```
  pub fn with_shape(mut self, shape: GridShape) -> TileMap {
    let was = self.grid();
    self.shape = shape;
    let grid = self.grid();
    for layer in &mut self.layers {
      if let LayerKind::Tiles { grid: held, .. } = &mut layer.kind
        && *held == was
      {
        *held = grid;
      }
    }
    self
  }

  /// Where the map's cells are in its pixels: its shape and cell size,
  /// with Tiled's origin for its size (on a bounded isometric map, cell
  /// (0, 0)'s top vertex lies the map's height in half cells across; see
  /// [`MapGrid::for_map`]). Each tile layer added copies it
  pub fn grid(&self) -> MapGrid {
    MapGrid::for_map(self.shape, self.tile_size, self.size, self.infinite)
  }

  /// The cells the map covers: a bounded map's from (0, 0) to its size;
  /// an infinite map's the smallest rectangle holding every cell of its
  /// tile layers with a tile (empty when it has none). An asset's: a
  /// spawned map's edits change its layers' copies, which
  /// `MapsView::bounds` reads
  pub fn bounds(&self) -> CellRect {
    if !self.infinite {
      return CellRect::from_size(self.size);
    }
    tiles_bounds(self.layers.iter().filter_map(|layer| match &layer.kind {
      LayerKind::Tiles { tiles, .. } => Some(tiles),
      _ => None,
    }))
  }

  /// Adds a tileset and returns the index tiles name it by. A map holds at
  /// most 256
  pub fn add_tileset(&mut self, source: TilesetSource) -> u16 {
    self.tilesets.push(source);
    (self.tilesets.len() - 1) as u16
  }

  fn next_layer_id(&self) -> u32 {
    self
      .layers
      .iter()
      .map(|l| l.info.id.saturating_add(1))
      .max()
      .unwrap_or(1)
  }

  /// Adds an empty tile layer on top and returns its index: of the map's
  /// size, or holding any cell on an infinite map, on the map's grid,
  /// colliding (`collides`) on every grid
  pub fn add_tile_layer(&mut self, name: &str) -> usize {
    let info = LayerInfo::new(self.next_layer_id(), name);
    let tiles = if self.infinite {
      TileGrid::unbounded()
    } else {
      TileGrid::new(self.size)
    };
    self.layers.push(MapLayer {
      info,
      kind: LayerKind::Tiles {
        tiles,
        intgrid: None,
        grid: self.grid(),
      },
    });
    self.layers.len() - 1
  }

  /// Adds an empty object layer on top and returns its index
  pub fn add_object_layer(&mut self, name: &str) -> usize {
    let mut info = LayerInfo::new(self.next_layer_id(), name);
    info.collides = false;
    self.layers.push(MapLayer {
      info,
      kind: LayerKind::Objects(Vec::new()),
    });
    self.layers.len() - 1
  }

  /// The index of the first layer called `name`
  pub fn layer_index(&self, name: &str) -> Option<usize> {
    self.layers.iter().position(|l| l.info.name == name)
  }

  /// The tiles of layer `layer`, if it is a tile layer
  pub fn tiles(&self, layer: usize) -> Option<&TileGrid> {
    match &self.layers.get(layer)?.kind {
      LayerKind::Tiles { tiles, .. } => Some(tiles),
      _ => None,
    }
  }

  /// The tiles of layer `layer`, editable
  pub fn tiles_mut(&mut self, layer: usize) -> Option<&mut TileGrid> {
    match &mut self.layers.get_mut(layer)?.kind {
      LayerKind::Tiles { tiles, .. } => Some(tiles),
      _ => None,
    }
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  use crate::core::tilemap::Tile;
  use glam::{IVec2, UVec2};

  #[test]
  fn a_map_built_in_code_holds_its_layers() {
    let mut map = TileMap::new(UVec2::new(8, 6), UVec2::splat(16));
    let ground = map.add_tile_layer("ground");
    let things = map.add_object_layer("things");
    assert_eq!((ground, things), (0, 1));
    assert_eq!(map.layer_index("things"), Some(1));
    assert_eq!(map.layer_index("nope"), None);
    assert!(map.tiles(things).is_none());
    assert!(map.tiles(9).is_none());
    let grid = map.tiles_mut(ground).expect("tile layer");
    assert_eq!(
      grid.bounds(),
      Some(crate::core::physics::CellRect::from_size(UVec2::new(8, 6)))
    );
    grid.set(IVec2::new(1, 1), Some(Tile::new(0, 4)));
    assert_eq!(
      map.tiles(ground).and_then(|g| g.get(IVec2::new(1, 1))),
      Some(Tile::new(0, 4))
    );
    assert!(matches!(
      map.layers[ground].kind,
      LayerKind::Tiles { grid, .. } if grid == MapGrid::new(GridShape::Orthogonal, UVec2::splat(16))
    ));
    let info = &map.layers[ground].info;
    assert!(info.collides && info.lit && info.visible && !info.y_sorted);
    assert_eq!(info.occludes, None);
    assert_eq!(info.opacity, 1.0);
    assert!(!map.layers[things].info.collides);
    assert_ne!(map.layers[0].info.id, map.layers[1].info.id);
  }

  #[test]
  fn an_infinite_map_s_bounds_hold_its_tiles_exactly() {
    use crate::core::physics::CellRect;
    let mut map = TileMap::infinite(UVec2::splat(16));
    let ground = map.add_tile_layer("ground");
    let decor = map.add_tile_layer("decor");
    assert!(map.bounds().is_empty(), "no tile yet");
    // Tiles inside their chunks, never on a chunk's edge, on two layers
    for (layer, cell) in [
      (ground, IVec2::new(-5, 3)),
      (ground, IVec2::new(40, 9)),
      (decor, IVec2::new(7, -70)),
      (decor, IVec2::new(2, 100)),
    ] {
      if let Some(grid) = map.tiles_mut(layer) {
        grid.set(cell, Some(Tile::new(0, 1)));
      }
    }
    assert_eq!(
      map.bounds(),
      CellRect::new(IVec2::new(-5, -70), IVec2::new(41, 101))
    );
    // A chunk emptied of its tiles holds none, though it stays
    if let Some(grid) = map.tiles_mut(decor) {
      grid.set(IVec2::new(2, 100), None);
    }
    assert_eq!(
      map.bounds(),
      CellRect::new(IVec2::new(-5, -70), IVec2::new(41, 10))
    );
    // A bounded map's are its size, tiles or not
    let bounded = TileMap::new(UVec2::new(8, 6), UVec2::splat(16));
    assert_eq!(bounded.bounds(), CellRect::from_size(UVec2::new(8, 6)));
  }

  #[test]
  fn tilesets_get_consecutive_indices() {
    use crate::core::tilemap::{Tileset, TilesetImage};
    use std::sync::Arc;
    let mut map = TileMap::new(UVec2::ONE, UVec2::splat(8));
    let ts = || Arc::new(Tileset::new("t", UVec2::splat(8), TilesetImage::Collection));
    assert_eq!(map.add_tileset(TilesetSource::Embedded(ts())), 0);
    assert_eq!(map.add_tileset(TilesetSource::Embedded(ts())), 1);
  }

  #[test]
  fn an_int_grid_treats_zero_as_empty() {
    let g = IntGrid {
      size: UVec2::new(2, 2),
      values: vec![0, 3, 0, 0],
      names: Default::default(),
    };
    assert_eq!(g.get(IVec2::new(1, 0)), Some(3));
    assert_eq!(g.get(IVec2::new(0, 0)), None);
    assert_eq!(g.get(IVec2::new(2, 0)), None);
    assert_eq!(g.get(IVec2::new(0, -1)), None);
  }
}
