//! The public surface: what `ryo2d::prelude` exports, read from the source.
//!
//! `prelude_exports` reads the `pub use` lists of the prelude in `src/lib.rs`,
//! following its globs into the engine's modules, so the tests here can hold
//! rules about the names a game writes.

use std::path::Path;

/// One name the prelude exports
#[derive(Debug, Clone)]
struct Export {
  /// The name a game writes
  name: String,
  /// The name at the definition; differs from `name` only for an alias
  real: String,
  /// `Some("widgets")` for a name inside a module the prelude declares itself
  module: Option<String>,
}

/// A file of the repository, by its path from the root
fn repo_file(path: &str) -> String {
  let full = Path::new(env!("CARGO_MANIFEST_DIR")).join(path);
  std::fs::read_to_string(&full).unwrap_or_else(|e| panic!("reading {}: {e}", full.display()))
}

/// Every name `ryo2d::prelude` exports, read from the source
fn prelude_exports() -> Vec<Export> {
  let tokens = tokenize(&repo_file("src/lib.rs"));
  let start = tokens
    .windows(4)
    .position(|w| w == ["pub", "mod", "prelude", "{"])
    .expect("src/lib.rs has no `pub mod prelude {`");
  let mut reader = Reader {
    tokens: &tokens,
    at: start + 4,
  };
  let mut exports = Vec::new();
  read_items(&mut reader, Scope::Prelude, None, &mut exports);
  assert_eq!(
    reader.next().as_deref(),
    Some("}"),
    "the prelude's closing brace"
  );
  exports
}

/// Where the items being read are, which decides how a glob is followed
#[derive(Clone, Copy)]
enum Scope<'a> {
  /// The prelude in `src/lib.rs`
  Prelude,
  /// `src/core/<module>/mod.rs`
  ModuleRoot(&'a str),
  /// `src/core/<module>/<child>.rs`
  ModuleChild,
}

struct Reader<'a> {
  tokens: &'a [String],
  at: usize,
}

impl Reader<'_> {
  fn peek(&self) -> Option<&str> {
    self.tokens.get(self.at).map(String::as_str)
  }

  fn next(&mut self) -> Option<String> {
    let token = self.tokens.get(self.at).cloned();
    self.at += 1;
    token
  }

  fn expect(&mut self, wanted: &str) {
    let found = self.next();
    assert_eq!(found.as_deref(), Some(wanted), "reading the prelude");
  }

  /// Skips one bracketed group, the opening bracket next
  fn skip_group(&mut self) {
    let mut depth = 0usize;
    while let Some(token) = self.next() {
      match token.as_str() {
        "{" | "[" | "(" => depth += 1,
        "}" | "]" | ")" => {
          depth -= 1;
          if depth == 0 {
            return;
          }
        }
        _ => {}
      }
    }
  }

  /// Skips the rest of an item: to a `;` outside brackets, or the end of its
  /// block
  fn skip_item(&mut self) {
    let mut depth = 0usize;
    while let Some(token) = self.next() {
      match token.as_str() {
        ";" if depth == 0 => return,
        "{" | "[" | "(" => depth += 1,
        "}" | "]" | ")" => {
          depth -= 1;
          if depth == 0 && token == "}" {
            return;
          }
        }
        _ => {}
      }
    }
  }
}

/// Reads items up to the `}` that closes them (left unread) or the end
fn read_items(reader: &mut Reader, scope: Scope, module: Option<&str>, out: &mut Vec<Export>) {
  while let Some(token) = reader.peek() {
    match token {
      "}" => return,
      // An attribute: a name counts whatever its `cfg`
      "#" => {
        reader.next();
        if reader.peek() == Some("!") {
          reader.next();
        }
        reader.skip_group();
      }
      "pub" => {
        reader.next();
        if reader.peek() == Some("(") {
          // `pub(crate)` and the like: not exported
          reader.skip_item();
          continue;
        }
        match reader.peek() {
          Some("use") => {
            reader.next();
            read_use_tree(reader, &mut Vec::new(), scope, module, out);
            reader.expect(";");
          }
          Some("mod") => {
            reader.next();
            let name = reader.next().expect("a module's name");
            out.push(export(&name, &name, module));
            if reader.peek() == Some("{") {
              assert!(
                matches!(scope, Scope::Prelude) && module.is_none(),
                "a module inside a module of the prelude: {name}"
              );
              reader.next();
              read_items(reader, scope, Some(&name), out);
              reader.expect("}");
            } else {
              reader.expect(";");
            }
          }
          _ => reader.skip_item(),
        }
      }
      _ => reader.skip_item(),
    }
  }
}

/// Reads one use tree after `pub use` (or inside a group), `path` holding the
/// segments before it
fn read_use_tree(
  reader: &mut Reader,
  path: &mut Vec<String>,
  scope: Scope,
  module: Option<&str>,
  out: &mut Vec<Export>,
) {
  let depth = path.len();
  loop {
    let token = reader.next().expect("a use tree");
    match token.as_str() {
      "*" => {
        follow_glob(path, scope, module, out);
        break;
      }
      "{" => {
        while reader.peek() != Some("}") {
          read_use_tree(reader, path, scope, module, out);
          if reader.peek() == Some(",") {
            reader.next();
          }
        }
        reader.expect("}");
        break;
      }
      segment => {
        if reader.peek() == Some("::") {
          reader.next();
          path.push(segment.to_string());
          continue;
        }
        let real = if segment == "self" {
          path.last().expect("`self` after a path").clone()
        } else {
          segment.to_string()
        };
        let name = if reader.peek() == Some("as") {
          reader.next();
          reader.next().expect("a name after `as`")
        } else {
          real.clone()
        };
        out.push(export(&name, &real, module));
        break;
      }
    }
  }
  path.truncate(depth);
}

/// Reads the exports of the file a glob names
fn follow_glob(path: &[String], scope: Scope, module: Option<&str>, out: &mut Vec<Export>) {
  let segments: Vec<&str> = path.iter().map(String::as_str).collect();
  let (file, inner) = match (scope, segments.as_slice()) {
    (Scope::Prelude, ["crate", "core", name]) => {
      (format!("src/core/{name}/mod.rs"), Scope::ModuleRoot(name))
    }
    (Scope::ModuleRoot(parent), [child]) => {
      (format!("src/core/{parent}/{child}.rs"), Scope::ModuleChild)
    }
    _ => panic!(
      "a glob the prelude reader cannot follow: {}::*",
      path.join("::")
    ),
  };
  let tokens = tokenize(&repo_file(&file));
  let mut reader = Reader {
    tokens: &tokens,
    at: 0,
  };
  while reader.peek().is_some() {
    read_items(&mut reader, inner, module, out);
    // A stray `}` at the top of a file cannot be an item; step past it
    reader.next();
  }
}

fn export(name: &str, real: &str, module: Option<&str>) -> Export {
  Export {
    name: name.to_string(),
    real: real.to_string(),
    module: module.map(str::to_string),
  }
}

/// Splits Rust source into identifiers, `::` and single punctuation, leaving
/// out comments and the contents of string and character literals
fn tokenize(source: &str) -> Vec<String> {
  let chars: Vec<char> = source.chars().collect();
  let mut tokens = Vec::new();
  let mut i = 0;
  while i < chars.len() {
    let c = chars[i];
    let next = chars.get(i + 1).copied();
    if c.is_whitespace() {
      i += 1;
    } else if c == '/' && next == Some('/') {
      while i < chars.len() && chars[i] != '\n' {
        i += 1;
      }
    } else if c == '/' && next == Some('*') {
      let mut depth = 0usize;
      while i < chars.len() {
        if chars[i] == '/' && chars.get(i + 1) == Some(&'*') {
          depth += 1;
          i += 2;
        } else if chars[i] == '*' && chars.get(i + 1) == Some(&'/') {
          depth -= 1;
          i += 2;
          if depth == 0 {
            break;
          }
        } else {
          i += 1;
        }
      }
    } else if let Some(end) = (c == 'r').then(|| raw_string_end(&chars, i)).flatten() {
      i = end;
      tokens.push("\"\"".to_string());
    } else if c == '"' {
      i += 1;
      while i < chars.len() && chars[i] != '"' {
        i += if chars[i] == '\\' { 2 } else { 1 };
      }
      i += 1;
      tokens.push("\"\"".to_string());
    } else if c == '\'' {
      // A character literal ('x', '\n', '\u{..}') or a lifetime ('a)
      if next == Some('\\') {
        i += 2;
        while i < chars.len() && chars[i] != '\'' {
          i += 1;
        }
        i += 1;
      } else if chars.get(i + 2) == Some(&'\'') {
        i += 3;
      } else {
        i += 1;
        while i < chars.len() && (chars[i].is_alphanumeric() || chars[i] == '_') {
          i += 1;
        }
      }
      tokens.push("'".to_string());
    } else if c.is_alphanumeric() || c == '_' {
      let start = i;
      while i < chars.len() && (chars[i].is_alphanumeric() || chars[i] == '_') {
        i += 1;
      }
      tokens.push(chars[start..i].iter().collect());
    } else if c == ':' && next == Some(':') {
      tokens.push("::".to_string());
      i += 2;
    } else {
      tokens.push(c.to_string());
      i += 1;
    }
  }
  tokens
}

/// Where a raw string starting at `start` (`r"..."` or `r#"..."#`) ends
fn raw_string_end(chars: &[char], start: usize) -> Option<usize> {
  let mut i = start + 1;
  let mut hashes = 0;
  while chars.get(i) == Some(&'#') {
    hashes += 1;
    i += 1;
  }
  if chars.get(i) != Some(&'"') {
    return None;
  }
  i += 1;
  while i < chars.len() {
    if chars[i] == '"' && (1..=hashes).all(|h| chars.get(i + h) == Some(&'#')) {
      return Some(i + 1 + hashes);
    }
    i += 1;
  }
  None
}

#[test]
fn the_prelude_reader_finds_what_the_prelude_exports() {
  let exports = prelude_exports();
  for known in [
    "Transform",
    "Entity",
    "SceneContext",
    "KeyCode",
    "Query",
    "Vec2",
    "steering",
  ] {
    assert!(
      exports.iter().any(|e| e.name == known),
      "{known} is missing"
    );
  }
  assert!(exports.len() > 600, "only {} names read", exports.len());
}

#[test]
fn the_prelude_exports_every_name_under_its_own_name() {
  let aliases: Vec<String> = prelude_exports()
    .into_iter()
    .filter(|e| e.name != e.real)
    .map(|e| match e.module {
      Some(module) => format!("{module}::{} is {}", e.name, e.real),
      None => format!("{} is {}", e.name, e.real),
    })
    .collect();
  assert!(aliases.is_empty(), "aliases in the prelude: {aliases:?}");
}

#[test]
fn the_prelude_shadows_no_name_a_game_file_is_likely_to_use() {
  const TAKEN: &[&str] = &[
    "Path", "Command", "Trigger", "Span", "Option", "Result", "Error", "Box", "Vec", "String",
    "Duration", "Instant", "Range",
  ];
  let clashes: Vec<String> = prelude_exports()
    .into_iter()
    .map(|e| e.name)
    .filter(|n| TAKEN.contains(&n.as_str()))
    .collect();
  assert!(clashes.is_empty(), "the prelude exports {clashes:?}");
}

/// Each type a prelude signature names can be written in a game's own signature
mod nameable {
  use ryo2d::prelude::*;

  fn _clocks(time: &Time) -> (&RealClock, &GameClock, &FixedClock) {
    (&time.real, &time.game, &time.fixed)
  }
  fn _scroll(event: &InputEvent) -> Option<&MouseScrollDelta> {
    match event {
      InputEvent::Scroll(delta) => Some(delta),
      _ => None,
    }
  }
  fn _paused(world: &World) -> Option<&PhysicsPaused> {
    world.get_resource::<PhysicsPaused>()
  }
  fn _engine(builder: EngineBuilder) -> Engine {
    builder.build()
  }
  fn _project(builder: EngineBuilder, file: ProjectFile) -> EngineBuilder {
    builder.project(file)
  }
  fn _config(config: &WorkspaceConfig) -> (&DebugConfig, &ReleaseConfig) {
    (&config.debug, &config.release)
  }
  fn _playable(sound: &Handle<Sound>) -> Playable<'_> {
    sound.into()
  }
  fn _consumed(input: &UiInput) -> UiConsumed {
    input.consumed()
  }
  fn _cursor(request: &CursorRequest) -> Option<&CustomCursorData> {
    request.custom_cursor.as_ref()
  }
  fn _history(
    machine: &StateMachine<u8>,
  ) -> Option<&std::collections::VecDeque<TransitionRecord<u8>>> {
    machine.history()
  }
  fn _frames(frames: Vec<SkeletonFrame<f32>>) -> Vec<SkeletonFrame<f32>> {
    frames
  }
  fn _button<'u, 'a>(ui: &'u mut UiContext<'a>) -> widgets::Button<'u, 'a> {
    ui.button("Play")
  }
  fn _checkbox<'u, 'a>(ui: &'u mut UiContext<'a>, on: &'u mut bool) -> widgets::Checkbox<'u, 'a> {
    ui.checkbox(on, "Fullscreen")
  }
  fn _choice_list<'u, 'a>(
    ui: &'u mut UiContext<'a>,
    options: &'u [&'u str],
  ) -> widgets::ChoiceList<'u, 'a> {
    ui.choice_list(options)
  }
  fn _container<'u, 'a>(ui: &'u mut UiContext<'a>) -> widgets::Container<'u, 'a> {
    ui.column()
  }
  fn _custom<'u, 'a>(ui: &'u mut UiContext<'a>) -> widgets::Custom<'u, 'a> {
    ui.custom(16.0, 16.0)
  }
  fn _dropdown<'u, 'a>(
    ui: &'u mut UiContext<'a>,
    selected: &'u mut usize,
    options: &'u [&'u str],
  ) -> widgets::Dropdown<'u, 'a> {
    ui.dropdown(selected, options)
  }
  fn _image<'u, 'a>(
    ui: &'u mut UiContext<'a>,
    sprite: &Handle<Image>,
  ) -> widgets::ImageWidget<'u, 'a> {
    ui.image(sprite)
  }
  fn _list<'u, 'a>(ui: &'u mut UiContext<'a>) -> widgets::List<'u, 'a> {
    ui.list(3)
  }
  fn _modal<'u, 'a>(ui: &'u mut UiContext<'a>) -> widgets::Modal<'u, 'a> {
    ui.modal()
  }
  fn _progress<'u, 'a>(ui: &'u mut UiContext<'a>) -> widgets::Progress<'u, 'a> {
    ui.progress(0.5)
  }
  fn _prompt<'u, 'a>(ui: &'u mut UiContext<'a>) -> widgets::Prompt<'u, 'a> {
    ui.prompt("jump")
  }
  fn _radio<'u, 'a>(ui: &'u mut UiContext<'a>, size: &'u mut u8) -> widgets::Radio<'u, 'a, u8> {
    ui.radio(size, 2, "Medium")
  }
  fn _rebind<'u, 'a>(ui: &'u mut UiContext<'a>) -> widgets::Rebind<'u, 'a> {
    ui.rebind("jump")
  }
  fn _scroll_area<'u, 'a>(ui: &'u mut UiContext<'a>) -> widgets::Scroll<'u, 'a> {
    ui.scroll()
  }
  fn _slider<'u, 'a>(ui: &'u mut UiContext<'a>, value: &'u mut f32) -> widgets::Slider<'u, 'a> {
    ui.slider(value, 0.0..=1.0)
  }
  fn _slot<'u, 'a>(ui: &'u mut UiContext<'a>) -> widgets::Slot<'u, 'a> {
    ui.slot()
  }
  fn _tabs<'u, 'a>(
    ui: &'u mut UiContext<'a>,
    selected: &'u mut usize,
    labels: &'u [&'u str],
  ) -> widgets::Tabs<'u, 'a> {
    ui.tabs(selected, labels)
  }
  fn _text_input<'u, 'a>(
    ui: &'u mut UiContext<'a>,
    text: &'u mut String,
  ) -> widgets::TextInput<'u, 'a> {
    ui.text_input(text)
  }
  fn _toggle<'u, 'a>(ui: &'u mut UiContext<'a>, on: &'u mut bool) -> widgets::Toggle<'u, 'a> {
    ui.toggle(on, "Music")
  }
}

/// A game's own `Button` and its own `widgets` module shadow the prelude's
mod shadowing {
  use ryo2d::prelude::*;

  struct Button;
  mod widgets {
    pub struct Mine;
  }
  fn _both(_: Button, _: widgets::Mine, _: Transform) {}
  // Made here so neither is unused
  const _: (Button, widgets::Mine) = (Button, widgets::Mine);
}

mod testing_names {
  use ryo2d::testing::{AudioLogEntry, AudioLogKind, HeadlessEngine, RgbaImage};

  fn _frame(engine: &HeadlessEngine) -> Option<RgbaImage> {
    engine.frame().ok()
  }
  fn _kind(entry: &AudioLogEntry) -> &AudioLogKind {
    &entry.kind
  }
}

#[test]
fn every_type_a_prelude_signature_names_can_be_named() {}

/// Outside the engine nothing names one of its modules: tools, tests, benches,
/// examples, skills and the architecture pages go through the public roots
#[test]
fn nothing_outside_the_engine_names_an_engine_module_path() {
  // Built from parts so this file holds neither
  let core_path = ["ryo2d", "::", "core", "::"].concat();
  let ecs_path = ["ryo2d", "::", "ecs"].concat();
  let root = Path::new(env!("CARGO_MANIFEST_DIR"));
  let mut files = Vec::new();
  for dir in [
    "examples",
    "crates",
    "tests",
    "benches",
    ".claude/skills",
    "docs/architecture",
  ] {
    collect_scanned_files(&root.join(dir), &mut files);
  }
  let this_file = root.join("tests/integration/surface.rs");
  files.retain(|file| *file != this_file);

  let mut hits = Vec::new();
  for file in &files {
    let relative = file
      .strip_prefix(root)
      .expect("a file under the repository")
      .to_string_lossy()
      .replace('\\', "/");
    let source =
      std::fs::read_to_string(file).unwrap_or_else(|e| panic!("reading {}: {e}", file.display()));
    let source = if relative.ends_with(".rs") {
      blank_string_literals(&source)
    } else {
      source
    };
    for (index, line) in source.lines().enumerate() {
      let names_core = line.contains(&core_path);
      let names_ecs = line.match_indices(&ecs_path).any(|(at, _)| {
        let rest = &line[at + ecs_path.len()..];
        rest.starts_with("::") || rest.starts_with(';')
      });
      if !(names_core || names_ecs) {
        continue;
      }
      let excepted = EXCEPTIONS
        .iter()
        .any(|(path, text, _)| *path == relative && line.contains(text));
      if !excepted {
        hits.push(format!("{relative}:{}: {}", index + 1, line.trim()));
      }
    }
  }
  assert!(
    files.len() > 300,
    "only {} files scanned: is the walk looking in the right places?",
    files.len()
  );
  assert!(
    hits.is_empty(),
    "{} lines name an engine module path; name the prelude, ryo2d::testing, \
     ryo2d::logging or (for the engine's own tools and tests) ryo2d::tooling:\n{}",
    hits.len(),
    hits.join("\n")
  );
}

/// (file, text on the line, why it stays)
const EXCEPTIONS: &[(&str, &str, &str)] = &[
  (
    ".claude/skills/ryo-profiler/SKILL.md",
    "windows::profiler_window",
    "a log target: the module's path, not an import",
  ),
  (
    "tests/dev_tools_alloc.rs",
    "::console` or `ryo2d::",
    "a comment on the symbol names the test finds in backtraces",
  ),
];

/// The `.rs`, `.md`, `.tmpl` and `.toml` files under `dir`, leaving out build
/// output and saved data
fn collect_scanned_files(dir: &Path, out: &mut Vec<std::path::PathBuf>) {
  let entries = std::fs::read_dir(dir).unwrap_or_else(|e| panic!("reading {}: {e}", dir.display()));
  for entry in entries {
    let path = entry.expect("a directory entry").path();
    let name = path
      .file_name()
      .map(|n| n.to_string_lossy().into_owned())
      .unwrap_or_default();
    if path.is_dir() {
      if !matches!(name.as_str(), "target" | "dist" | "data") {
        collect_scanned_files(&path, out);
      }
    } else if [".rs", ".md", ".tmpl", ".toml"]
      .iter()
      .any(|ext| name.ends_with(ext))
    {
      out.push(path);
    }
  }
}

/// Rust source with the contents of its string literals blanked, lines kept:
/// a log target or a symbol's name is a module's path, not a use of it
fn blank_string_literals(source: &str) -> String {
  let chars: Vec<char> = source.chars().collect();
  let mut out = String::with_capacity(source.len());
  let blank = |c: char| if c == '\n' { '\n' } else { ' ' };
  let mut i = 0;
  while i < chars.len() {
    let c = chars[i];
    let next = chars.get(i + 1).copied();
    if c == '/' && next == Some('/') {
      // Comments are kept as written
      while i < chars.len() && chars[i] != '\n' {
        out.push(chars[i]);
        i += 1;
      }
    } else if c == '/' && next == Some('*') {
      let mut depth = 0usize;
      while i < chars.len() {
        if chars[i] == '/' && chars.get(i + 1) == Some(&'*') {
          depth += 1;
          out.push_str("/*");
          i += 2;
        } else if chars[i] == '*' && chars.get(i + 1) == Some(&'/') {
          depth -= 1;
          out.push_str("*/");
          i += 2;
          if depth == 0 {
            break;
          }
        } else {
          out.push(chars[i]);
          i += 1;
        }
      }
    } else if let Some(end) = (c == 'r' || c == 'b')
      .then(|| {
        raw_string_end(
          &chars,
          if c == 'b' && next == Some('r') {
            i + 1
          } else {
            i
          },
        )
      })
      .flatten()
    {
      out.extend(chars[i..end].iter().map(|&c| blank(c)));
      i = end;
    } else if c == '"' {
      out.push(' ');
      i += 1;
      while i < chars.len() && chars[i] != '"' {
        let step = if chars[i] == '\\' { 2 } else { 1 };
        out.extend(
          chars[i..(i + step).min(chars.len())]
            .iter()
            .map(|&c| blank(c)),
        );
        i += step;
      }
      out.push(' ');
      i += 1;
    } else if c == '\'' {
      // A character literal ('"', '\n') or a lifetime ('a): only a literal is
      // blanked, so a quote inside one starts no string
      let end = if next == Some('\\') {
        let mut j = i + 2;
        while j < chars.len() && chars[j] != '\'' {
          j += 1;
        }
        j + 1
      } else if chars.get(i + 2) == Some(&'\'') {
        i + 3
      } else {
        i + 1
      };
      out.extend(chars[i..end.min(chars.len())].iter().map(|&c| blank(c)));
      i = end;
    } else if c.is_alphanumeric() || c == '_' {
      // A whole identifier, so the `r` or `b` ending one starts no raw string
      while i < chars.len() && (chars[i].is_alphanumeric() || chars[i] == '_') {
        out.push(chars[i]);
        i += 1;
      }
    } else {
      out.push(c);
      i += 1;
    }
  }
  out
}

#[test]
fn the_prelude_exports_none_of_the_engines_loaders() {
  let loaders: Vec<String> = prelude_exports()
    .into_iter()
    .map(|e| e.name)
    .filter(|n| n.ends_with("Loader") && n != "AssetLoader")
    .collect();
  assert!(
    loaders.is_empty(),
    "the prelude exports the engine's loaders {loaders:?}; a game writes its own \
     with AssetLoader and never names the engine's"
  );
}

/// Every function, module, macro and crate the prelude exports, by what it is.
/// One more is a line here, written on purpose.
const LOWER_CASE: &[(&str, &str)] = &[
  ("debug", "macro"),
  ("error", "macro"),
  ("info", "macro"),
  ("trace", "macro"),
  ("warn", "macro"),
  ("warn_once", "macro"),
  ("profile_function", "macro"),
  ("profile_scope", "macro"),
  ("bevy_ecs", "the crate the derives expand to"),
  ("rand", "crate"),
  ("steering", "module of steering functions"),
  ("pass_ids", "module of pass names"),
  ("widgets", "module of the UI's builder types"),
  ("downcast_return", "function"),
  ("falloff_gain_db", "function"),
  ("pan_for", "function"),
  ("volume_to_db", "function"),
  ("parse_resolution", "function"),
  ("execute_action", "function"),
  ("execute_action_broadcast", "function"),
  ("execute_action_server", "function"),
  ("try_execute_action", "function"),
];

#[test]
fn every_function_and_module_in_the_prelude_is_listed() {
  let exported: Vec<String> = prelude_exports()
    .into_iter()
    .filter(|e| e.module.is_none())
    .map(|e| e.name)
    .filter(|n| n.starts_with(|c: char| c.is_ascii_lowercase()))
    .collect();
  let unlisted: Vec<&String> = exported
    .iter()
    .filter(|n| !LOWER_CASE.iter().any(|(listed, _)| listed == n))
    .collect();
  let missing: Vec<&str> = LOWER_CASE
    .iter()
    .map(|(listed, _)| *listed)
    .filter(|listed| !exported.iter().any(|n| n == listed))
    .collect();
  assert!(
    unlisted.is_empty(),
    "the prelude exports {unlisted:?}, which LOWER_CASE does not list: a system, a \
     loader's helper or an engine module is not a game's to name"
  );
  assert!(
    missing.is_empty(),
    "LOWER_CASE lists {missing:?}, which the prelude does not export"
  );
}

#[test]
fn the_prelude_carries_no_networking_wire_or_dispatch_name() {
  // What the transport and replication send and how they dispatch it: the
  // engine's, not a game's
  const WIRE_AND_DISPATCH: &[&str] = &[
    "ComponentBatchMessage",
    "ComponentUpdateMessage",
    "DespawnEntityMessage",
    "FullStateSyncMessage",
    "SpawnEntityMessage",
    "ReplicationMessage",
    "SerializedComponent",
    "SerializedAction",
    "ComponentRegistry",
    "RpcRegistry",
    "DirtyTracker",
    "InputBuffer",
    "InputProcessor",
    "SequencedInput",
    "apply_received_action",
  ];
  let exported: Vec<String> = prelude_exports()
    .into_iter()
    .map(|e| e.name)
    .filter(|n| WIRE_AND_DISPATCH.contains(&n.as_str()))
    .collect();
  assert!(
    exported.is_empty(),
    "the prelude exports the networking's wire and dispatch names {exported:?}"
  );
}

/// Every identifier written inside a backtick span or a fenced block of a skill
fn code_identifiers(skill: &str) -> std::collections::HashSet<String> {
  let mut code = String::new();
  let mut in_fence = false;
  for line in skill.lines() {
    if line.trim_start().starts_with("```") {
      in_fence = !in_fence;
      continue;
    }
    if in_fence {
      code.push_str(line);
      code.push('\n');
      continue;
    }
    // Odd pieces between backticks are code spans
    for (i, piece) in line.split('`').enumerate() {
      if i % 2 == 1 {
        code.push_str(piece);
        code.push('\n');
      }
    }
  }
  code
    .split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
    .filter(|word| !word.is_empty())
    .map(str::to_owned)
    .collect()
}

/// The skill that documents the prelude names everything in it
#[test]
fn the_api_skill_names_every_prelude_export() {
  let named = code_identifiers(&repo_file(".claude/skills/ryo-api/SKILL.md"));
  let mut missing: Vec<String> = prelude_exports()
    .into_iter()
    // The crate the derives expand to, hidden from games
    .filter(|e| e.name != "bevy_ecs")
    .filter(|e| !named.contains(&e.name))
    .map(|e| match e.module {
      Some(module) => format!("{module}::{}", e.name),
      None => e.name,
    })
    .collect();
  missing.sort();
  missing.dedup();
  assert!(
    missing.is_empty(),
    "the ryo-api skill names none of {missing:?} in code: document each in its area"
  );
}
