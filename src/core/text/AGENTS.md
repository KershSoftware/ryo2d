# AGENTS.md - Text

Fonts, styles, rich text and markup, layout, glyph rasterization and world
text. GPU-free: the renderer draws the bitmaps this module makes.

- `parley` (layout), `swash` (raster glyphs, font tables) and `fdsm` (MSDF)
  are named only in this module. Everything else sees `FontId`, `TextStyle`,
  `TextLayout` and `GlyphImage`.
- `Fonts` is the registry (a resource, `ctx.fonts()`) of the faces of the
  font assets (`Font`, `BitmapFont`) the world holds. Built-in fonts come
  from `src/assets/fonts/` behind the `default-fonts` feature (on by
  default): Inter (UI and world), JetBrains Mono (console, overlays, dev
  windows), m5x7 (pixel, ASCII only), added to `Assets<Font>` at startup
  and held by `BuiltinFonts`. Sources, licences and the subset command are
  in `src/assets/fonts/README.md`.
- `Fonts` follows the font stores (`fonts_follow_assets`, by their change
  lists): right after the asset pump, at the start of each UI pass, at the
  start of drawing a frame (before the renderers are taken, so an engine
  with no GPU follows too, and before fonts are synced to the GPU and world
  text is laid out) and in `ctx.fonts()`, so a scene sees a font it has
  just added and a system's font is known before that frame's text is drawn
  (`a_font_added_after_the_ui_pass_is_known_before_the_frame_s_text_is_drawn`).
  A raw read of `Fonts` in a system sees a font added earlier in the same
  frame only from the next of those points. A freed font's
  face leaves; a changed one takes its new data in place (same `FontId`,
  new face serial). Faces register in the order their fonts arrive, the
  built-ins first. Roles hold their font's handle (`set_role`).
- Every real change to `Fonts` bumps `generation`; the text engine re-syncs
  and drops cached layouts when it changes. Registering is idempotent: two
  fonts of the same bytes and face index (a hash of the bytes, then a byte
  compare), or bitmap fonts of the same family, sheet, cell and characters,
  share one face, and a `set_role` or `set_render` to the current value
  bumps nothing, so a game calling them every frame costs no relayout. A
  font asset's registration changing without a face changing (one sharing
  a face, one freed) moves `slot_version`: the text engine copies the slot
  table again and drops its layouts, but keeps Parley's collection. The
  engine's own `generation()` (its epoch) moves with both, and is what
  cached layouts, the UI's caches and world text key on.
- `Fonts` has no public constructor (`new` is crate-internal, no
  `Default`): `FontId`s are registry indices, never reused, that the glyph
  atlas keys on. Its `Debug` (and `FaceSource`'s, and `Font`'s) leaves the
  font bytes out.
- The layout cache holds no font: its sources name `TextFont::Face` by an
  unheld handle (`TextStyle::unheld`), so a cached layout never keeps a font
  loaded.
- There is no file system on the web: games embed fonts with
  `ctx.assets().add(Font::from_bytes(include_bytes!(..).as_slice())?)`
  (`from_bytes` takes `impl Into<Arc<[u8]>>`, which a slice is and an
  array reference is not).

## Layout

- `TextEngine` (engine-owned, crate-internal) holds one Parley
  `FontContext` (no system fonts) and `LayoutContext`, rebuilt when
  `Fonts::generation` changes. Layouts are cached by text, style, options,
  scale and font generation, and dropped after 120 unused frames, so an
  immediate-mode call every frame costs a hash lookup.
- `TextKey` (`key.rs`) hashes a text's parts once each with the fast
  hasher (`core::hash`): the text, the style's shape (all but its
  colours), its colours and the layout options. `cache_key` folds them
  with the scale and the font generation; `seed`, the effect seed, leaves
  the colours out, so a hover that recolours a shaking text keeps its
  phase. `layout` and `measure` make the key themselves; `layout_keyed`
  and `measure_keyed` take one the caller made, which must be `TextKey::of`
  the same text, style and options. The UI makes one per text leaf
  (`TextLeaf`, `src/core/ui/tree.rs`) and passes it to every call on the
  leaf, so a leaf's text is hashed once a frame.
- A cache hit is confirmed against what the layout was made from
  (`Source::matches`: text, style, options and scale), so a hash collision
  is a miss, never another text's layout.
- `scale` is layout pixels per text unit (the UI's render scale; 1 for
  world text). Layouts are in layout pixels, y down; `measure` returns
  text units.
- A block's width is its widest line, except that with a wrap width a
  block aligned `Center`, `End` or `Justify` is the wrap width wide: Parley
  aligns lines within the wrap width, so that is the frame the glyphs sit in
  and the anchor must place.
- Styled spans never overlap (`RichText` appends); Parley's brush is the
  span index, and `TextLayout::styles` resolves each to colour, outline,
  shadow, glow and effect.
- Fallback: a style's font, its fallbacks, then the UI font, then the mono font.
  A character no font has draws glyph 0 (the font's box) and is warned once
  per family, naming the first five such characters and how many more.
- Bitmap fonts (`BitmapFont` assets, reached by family) are laid out by a
  monospace grid layouter; a text uses bitmap or outline fonts, not both.
- Clusters: each glyph and icon carries its character cluster in logical
  order; reveal and per-glyph effects count clusters. An icon shares the
  cluster after it; an icon with no character after it gets a cluster of
  its own, so a reveal reaches it.
- `max_lines` keeps the first lines, and the block measures only those;
  `max_lines(0)` gives an empty block of size zero.
- Pixel faces (`FontRender::Pixel`, bitmap fonts included) lay out at a
  snapped size: the whole multiple of the design size, in layout pixels,
  nearest the size asked for (at least one), so a glyph's image (made at
  that size, `pixel_raster_px`) maps texel for texel onto its advance.
  `TextEngine::snapped` applies it to the style before layout, line height
  and the caret queries; `span_runs` to spans that set a size or a pixel
  font. The cache key keeps the size as asked.
- `TextFont::Face` lays out that exact font's face: Parley picks faces by
  family, weight and slant, so the face's own weight and slant are pushed.
  A font that is not registered falls back as an unknown family does:
  quietly while it is loading, once it failed (the server warned) or just
  after it was added (it registers at the next follow); warned once per font
  when the server does not know it (freed, another world's). The engine
  asks the world's `AssetServer` (`watch_loads`, at each sync). A word wider
  than the wrap width breaks inside it (`OverflowWrap::Anywhere`).
- `min_content_width` (UI layout's min-content measure) is the widest word
  or icon: Parley's content widths shaped with `OverflowWrap::Normal`, since
  `Anywhere` would make it the widest grapheme; on a bitmap grid, the widest
  run of cells between spaces. Not cached: layout caches its measures.

## Markup, icons, effects, reveal

- Markup: `[color=..]`, `[size=..]`, `[font=..]`, `[b]`, `[i]`,
  `[outline=width,color]`, `[icon=name]`, `[pause=seconds]`,
  `[prompt=action]`, `[[` for a bracket (`RichText::escape` doubles every
  `[`, for untrusted text). Any other tag is an effect (`[wave]`,
  `[sparkle=3]`). A prompt is a mark (`RichText::prompts`) the UI and world
  text resolve to a glyph or a label before layout (`src/core/ui/AGENTS.md`,
  Prompts and rebinding). Nested tags
  flatten into non-overlapping spans. Malformed markup (unclosed, unmatched,
  a bad value) is drawn as written and warned once per string; nothing
  panics.
- `TextIcons` maps names to sprites or regions; `TextEffects` maps names to
  `Fn(&GlyphContext) -> GlyphMod` (built in: wave, shake, rainbow). An
  unknown effect name is warned once when drawn and ignored.
- Reveal counts character clusters. `RevealClock` advances them, holding
  at `[pause]` (a leading one delays the first cluster) and after punctuation;
  effects and reveal never relayout.
  Pauses live in the `TextLayout` (and in `RichText::hash_into`), so a
  different pause is a different cached layout.

## Glyph images

- `GlyphKey` names one image: font, glyph id, size (1/64 px fixed point),
  a 4-bin subpixel position (raster fills and strokes only), kind (fill,
  stroke band, pixel, MSDF), variable-font coordinates, synthesized italic
  (a 14 degree skew) and bold.
- Raster glyphs are hinted up to 48 px, unhinted above; pixel glyphs are
  thresholded to on/off; strokes are a band centred on the outline (drawn
  under the fill). MSDF glyphs are made once per glyph at the font's base
  size (default 32 px, range 4 px) with error correction, about half a
  millisecond each: `Fonts::prewarm` builds known text ahead.
- Glyph images are capped (`render/text.rs`): raster and pixel images at
  256 render pixels for world text (`WORLD_GLYPH_PX`) and 512 for the UI
  (`UI_GLYPH_PX`), MSDF bases at 256 (`MSDF_MAX_BASE`). Larger raster text
  draws the capped image scaled up, off the pixel grid; a pixel glyph past
  the cap is made at the largest multiple of its design size within the
  cap that divides its own, drawn a whole number of render pixels per
  texel. A capped raster font and a capped MSDF base are warned once per
  font. The rasterizer itself refuses sizes above 1024 px. Bitmap fonts
  have no glyph images: the renderer draws their cells from the sprite
  sheet.
- Swash caches parsed fonts under `[face serial, face index]`: a serial is
  unique in the process and new when a face's data changes, so a changed
  font is parsed again. The engine owns one `GlyphRasterizer`.
- The built-in fonts are subset with `--notdef-outline`, so a character no
  font has draws a box (`hb-subset` empties `.notdef` by default).

## World text

- `Text2d` lays out (cached) when its text, style or options change or a
  font changes (`TextLayoutState::key`; the anchor is in it too, since it
  places the bounds); `TextBounds` holds the block's size and its top-left
  offset from the position (unscaled).
- A `Text2d` scaled to zero is skipped without a warning (pop-in tweens
  start there); a non-finite transform is warned once per entity.
- `Text2d::opacity` fades the whole block when it is drawn
  (`TextPlacement::opacity`, clamped by `clean_opacity`); it is not in the
  layout key, so a fade never lays out again. A `Tween` alpha target drives
  it (`systems/tween.rs`), as it drives a sprite's alpha.
- Glyphs are emitted per camera (`only_camera`): raster glyphs are made at
  the size that camera sees (snapped to `raster_size_step`) and land on
  whole pixels when nothing is rotated; MSDF glyphs scale. Sorted with
  sprites (`DrawKind::Text`, after entities at equal z); unlit by default.
  The emitter (`render/text.rs`) is shared with the UI.
- Shadows, outlines, fills are three passes over the block. Raster outlines
  are stroke bands (twice the width, centred); MSDF outline/shadow/glow are
  shader lanes, limited to half the font's range at its base size. Pixel
  and bitmap outlines are four copies a whole number of render pixels away.
- MSDF reach: the field and the image padding hold `range / 2` base pixels
  around the glyph. Outlines are clamped to that less half a render pixel,
  and a soft layer's spread and softness shrink together to fit, so an
  over-wide effect degrades instead of clipping at the quad's edge, and is
  warned once per font. A wider effect needs a bigger range
  (`FontRender::Msdf { range, .. }`).
- MSDF fonts have no synthesized italic or bold: glyph quads cannot shear,
  so MSDF keys leave skew and embolden out (one image per glyph) and the
  text draws upright and regular, warned once per font. Add the real
  italic or bold face to the registry.
- Effects run per glyph per frame with one `GlyphContext` per block (its
  `args` buffer reused, so a glyph allocates nothing); `TextEffects::apply`
  clamps alpha to 0..=1 and scale to 0..=8. An effect runs once per pass
  (shadow, outline, fill) and once per camera, so it must be a pure function
  of its `GlyphContext` (documented on `TextEffects::register`). An unknown
  name is looked up once per block, then skipped.
- `TextReveal` advances on game time (`PostUpdateSet::Extract`) from the
  previous frame's layout and writes `TextRevealed` once, when every
  character has started showing (`is_done`). With a fade, the clock then
  runs on (`RevealClock::run_on`) until the last character has faded in, so
  the end never pops; once settled the emitter draws without a reveal. It
  starts over when the text changes (not its style or a font).
  `TextReveal::finish` sets `RevealClock::finishing`: the next advance
  shows every cluster with the fade's run-on done (writing `TextRevealed`
  if it was not done yet). `TextReveal::pause` holds the clock (the run-on
  too) until `resume`; a pending `finish` still applies, and the world
  system skips a paused reveal so it is not marked changed.
- The glyph atlas remembers keys with no image (spaces) and keys whose
  image is bigger than a page, so they are not rasterized again every
  frame; the set is cleared past 4096 keys.
- Icon regions are inset half a texel on each side, so linear filtering
  never reads their neighbours on the sheet.

## CpuText

`CpuText` (`cpu.rs`) is the dev windows' text: monospace glyphs from the
built-in mono font, rasterized by swash into the window's CPU pixel buffer and
cached per character. The dev windows are separate OS windows with pixel
buffers of their own, so it owns a `Fonts` and a `GlyphRasterizer` apart from
the engine's registry. It never lays out or wraps: callers measure in
characters. Without `default-fonts` there is no mono font and nothing is
drawn (`CpuText::mono` is `None`). `src/core/windows/AGENTS.md` has the layout
constants.
