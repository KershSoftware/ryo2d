//! The engine's layers: which modules of `src/core` may name which.
//!
//! The layers and the named exceptions to them are written once, in the core's
//! module notes (`src/core/AGENTS.md`, "Layers" and "Upward dependencies"),
//! and read from there. The imports are read from source: `imports_of` finds
//! the modules a file names in code that ships, and its tests (`reader`) are
//! its specification.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;

use crate::source::{Token, files_under, repo_file, tokens};

/// The notes that hold the layers and the exceptions
const NOTES: &str = "src/core/AGENTS.md";
const LAYERS: &str = "Layers";
const EXCEPTIONS: &str = "Upward dependencies";

/// Roots of the crate that reach no module of `src/core`
const OUTSIDE_ROOTS: [&str; 5] = ["DEV_TOOLS", "bevy_ecs", "puffin", "rand", "wgpu"];

/// A module of `src/core` naming another, in code that ships
#[derive(Debug, Clone, PartialEq)]
struct Import {
  from: String,
  to: String,
  file: String,
  line: usize,
}

/// Every such naming in `source`, the text of the file at `path` under `src/core`
fn imports_of(path: &str, source: &str) -> Vec<Import> {
  read_file(path, source).imports
}

/// `imports_of` over every file of `src/core` that is not test-only
fn engine_imports() -> Vec<Import> {
  static IMPORTS: OnceLock<Vec<Import>> = OnceLock::new();
  IMPORTS
    .get_or_init(|| {
      let files = shipping_files();
      assert!(
        files.len() > 300,
        "only {} files of src/core ship; is the module tree read right?",
        files.len()
      );
      files
        .iter()
        .flat_map(|file| imports_of(file, &repo_file(file)))
        .collect()
    })
    .clone()
}

/// What one file holds that the layering reads
struct FileRead {
  imports: Vec<Import>,
  /// The files it declares with `mod name;` in code that ships, each as the
  /// module path from the file's own module (inline modules, then the name)
  modules: Vec<Vec<String>>,
}

/// The files of `src/core` that ship: those `src/core/mod.rs` declares, and
/// those they declare, with no test-only `cfg` on the way
fn shipping_files() -> Vec<String> {
  let mut files = Vec::new();
  let mut pending = vec!["src/core/mod.rs".to_string()];
  while let Some(file) = pending.pop() {
    let read = read_file(&file, &repo_file(&file));
    let folder = match file.strip_suffix("/mod.rs") {
      Some(folder) => folder.to_string(),
      None => file.trim_end_matches(".rs").to_string(),
    };
    for module in read.modules {
      let base = format!("{folder}/{}", module.join("/"));
      let candidates = [format!("{base}.rs"), format!("{base}/mod.rs")];
      let found = candidates
        .iter()
        .find(|candidate| {
          std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join(candidate)
            .is_file()
        })
        .unwrap_or_else(|| {
          panic!(
            "{file} declares `mod {}`, but neither {} nor {} exists: the layering test \
             reads no `#[path]`, so a module it cannot find is a gap in its reader",
            module.join("::"),
            candidates[0],
            candidates[1]
          )
        });
      pending.push(found.clone());
    }
    files.push(file);
  }
  files.sort();
  files
}

/// The module path of the file at `path` under `src/core`: `src/core/ui/widgets/button.rs`
/// is `ui::widgets::button`, `src/core/ui/mod.rs` is `ui`, and `src/core/mod.rs` none
fn module_path(path: &str) -> Vec<String> {
  let inside = path
    .strip_prefix("src/core/")
    .unwrap_or_else(|| panic!("{path} is not under src/core"));
  let inside = inside.strip_suffix(".rs").unwrap_or(inside);
  let mut segments: Vec<String> = inside.split('/').map(str::to_string).collect();
  if segments.last().is_some_and(|last| last == "mod") {
    segments.pop();
  }
  segments
}

/// The root's macros (`#[macro_export]`), each with the module that defines it
fn root_macros() -> &'static BTreeMap<String, String> {
  static MACROS: OnceLock<BTreeMap<String, String>> = OnceLock::new();
  MACROS.get_or_init(|| {
    let mut macros = BTreeMap::new();
    for file in files_under("src/core", &[".rs"]) {
      let read = tokens(&repo_file(&file));
      for (at, token) in read.iter().enumerate() {
        if token.text != "macro_export" {
          continue;
        }
        let name = read[at..]
          .windows(3)
          .find(|w| w[0].text == "macro_rules" && w[1].text == "!")
          .map(|w| w[2].text.clone())
          .unwrap_or_else(|| panic!("{file}:{}: `macro_export` on no `macro_rules!`", token.line));
        macros.insert(name, module_path(&file)[0].clone());
      }
    }
    assert!(
      macros.contains_key("warn") && macros.contains_key("profile_scope"),
      "the root's macros were not found: {macros:?}"
    );
    macros
  })
}

/// Reads the file at `path`: its imports in code that ships, sorted by line,
/// one for each module a line names, and its `mod` declarations
fn read_file(path: &str, source: &str) -> FileRead {
  let own = module_path(path);
  let mut read = FileRead {
    imports: Vec::new(),
    modules: Vec::new(),
  };
  // The module list belongs to no module
  if own.is_empty() {
    let mut reader = Reader::new(path, &[], source);
    reader.read(&mut read);
    read.imports.clear();
    return read;
  }
  let mut reader = Reader::new(path, &own, source);
  reader.read(&mut read);
  read.imports.retain(|import| import.to != import.from);
  read
    .imports
    .sort_by(|a, b| (a.line, &a.to).cmp(&(b.line, &b.to)));
  read
    .imports
    .dedup_by(|a, b| a.line == b.line && a.to == b.to);
  read
}

/// What a `cfg` predicate is in a build without tests, where nothing else is known
#[derive(Clone, Copy, PartialEq)]
enum Holds {
  Yes,
  No,
  Maybe,
}

/// Walks one file's tokens, leaving out test-only code
struct Reader<'a> {
  path: &'a str,
  own: &'a [String],
  tokens: Vec<Token>,
  /// One entry for each open `{`: the inline module it opens, if any
  braces: Vec<Option<String>>,
}

impl<'a> Reader<'a> {
  fn new(path: &'a str, own: &'a [String], source: &str) -> Self {
    Self {
      path,
      own,
      tokens: tokens(source),
      braces: Vec::new(),
    }
  }

  fn text(&self, at: usize) -> &str {
    self.tokens.get(at).map_or("", |t| t.text.as_str())
  }

  fn place(&self, at: usize) -> String {
    format!("{}:{}", self.path, self.tokens[at].line)
  }

  fn read(&mut self, out: &mut FileRead) {
    let mut at = 0;
    while at < self.tokens.len() {
      match self.text(at) {
        "#" => {
          if let Some(resume) = self.past_test_only(at) {
            at = resume;
            continue;
          }
        }
        "{" => {
          let opens =
            (at >= 2 && self.text(at - 2) == "mod").then(|| self.text(at - 1).to_string());
          self.braces.push(opens);
        }
        "}" => {
          self.braces.pop();
        }
        "mod" if self.text(at + 2) == ";" => {
          let mut module: Vec<String> = self.braces.iter().flatten().cloned().collect();
          module.push(self.text(at + 1).to_string());
          out.modules.push(module);
        }
        "crate" if self.text(at + 1) == "::" && !self.after_path(at) => {
          self.crate_path(at + 2, out);
        }
        "super" if self.text(at + 1) == "::" && !self.after_path(at) => {
          self.super_path(at, out);
        }
        _ => {}
      }
      at += 1;
    }
  }

  /// Whether the token at `at` continues a path (`a::crate`)
  fn after_path(&self, at: usize) -> bool {
    at > 0 && self.text(at - 1) == "::"
  }

  /// The module named by the token at `at`
  fn import(&self, at: usize, out: &mut FileRead) {
    self.import_of(self.text(at), at, out);
  }

  /// `module`, named on the line of the token at `at`
  fn import_of(&self, module: &str, at: usize, out: &mut FileRead) {
    if let Some(from) = self.own.first() {
      out.imports.push(Import {
        from: from.clone(),
        to: module.to_string(),
        file: self.path.to_string(),
        line: self.tokens[at].line,
      });
    }
  }

  /// The module path the code at the current brace is in: the file's, then
  /// its inline modules
  fn current_module(&self) -> Vec<String> {
    let mut module = self.own.to_vec();
    module.extend(self.braces.iter().flatten().cloned());
    module
  }

  /// A path from the crate's root, with `root` the index of the segment after `crate::`
  fn crate_path(&self, root: usize, out: &mut FileRead) {
    let name = self.text(root);
    match name {
      "core" => {
        if self.text(root + 1) == "::" {
          self.modules_at(root + 2, out);
        }
      }
      "{" => {
        for element in self.group_elements(root) {
          self.crate_path(element, out);
        }
      }
      "logging" | "testing" => self.import(root, out),
      "prelude" | "tooling" => panic!(
        "{}: `crate::{name}` in code that ships: the layering test cannot tell which module \
         it reaches; name the module by its `crate::core::` path",
        self.place(root)
      ),
      _ if OUTSIDE_ROOTS.contains(&name) => {}
      _ => match root_macros().get(name) {
        Some(module) => self.import_of(module, root, out),
        None => panic!(
          "{}: `crate::{name}` reaches a root of the crate the layering test does not know; \
           say where it leads in `crate_path` (tests/integration/layers.rs)",
          self.place(root)
        ),
      },
    }
  }

  /// A path starting with `super::` at `at`, resolved from the current module
  fn super_path(&self, at: usize, out: &mut FileRead) {
    let mut ups = 0;
    let mut next = at;
    while self.text(next) == "super" && self.text(next + 1) == "::" {
      ups += 1;
      next += 2;
    }
    let depth = self.current_module().len();
    if ups == depth {
      self.modules_at(next, out);
    } else if ups == depth + 1 {
      self.crate_path(next, out);
    } else if ups > depth + 1 {
      panic!(
        "{}: a `super::` path above the crate's root",
        self.place(at)
      );
    }
  }

  /// The modules of `src/core` named at `at`: a name, or a group of paths
  /// each starting with one (`self` in a group is `core` itself)
  fn modules_at(&self, at: usize, out: &mut FileRead) {
    if self.text(at) == "{" {
      for element in self.group_elements(at) {
        if self.text(element) != "self" {
          self.import(element, out);
        }
      }
    } else if self
      .text(at)
      .starts_with(|c: char| c.is_alphabetic() || c == '_')
    {
      self.import(at, out);
    }
  }

  /// The index of the first token of each path in the group opening at `open`
  fn group_elements(&self, open: usize) -> Vec<usize> {
    let mut elements = Vec::new();
    let mut depth = 0usize;
    let mut starts = false;
    for at in open..self.tokens.len() {
      let text = self.text(at);
      if depth == 1 && starts && text != "}" {
        elements.push(at);
      }
      starts = false;
      match text {
        "{" | "(" | "[" => {
          depth += 1;
          starts = depth == 1;
        }
        "}" | ")" | "]" => {
          depth -= 1;
          if depth == 0 {
            break;
          }
        }
        "," => starts = depth == 1,
        _ => {}
      }
    }
    elements
  }

  /// The end of the attribute opening at the `#` at `at`
  fn attribute_end(&self, at: usize) -> Option<usize> {
    let open = if self.text(at + 1) == "!" {
      at + 2
    } else {
      at + 1
    };
    if self.text(open) != "[" {
      return None;
    }
    Some(self.group_end(open))
  }

  /// The index past the bracket closing the one at `open`
  fn group_end(&self, open: usize) -> usize {
    let mut depth = 0usize;
    for at in open..self.tokens.len() {
      match self.text(at) {
        "(" | "[" | "{" => depth += 1,
        ")" | "]" | "}" => {
          depth -= 1;
          if depth == 0 {
            return at + 1;
          }
        }
        _ => {}
      }
    }
    self.tokens.len()
  }

  /// At the first `#` of a run of attributes: where reading resumes if one of
  /// them is a test-only `cfg`, past what it stands on; `None` if the code ships
  fn past_test_only(&self, start: usize) -> Option<usize> {
    let mut at = start;
    let mut hidden = None;
    while self.text(at) == "#" {
      let end = self.attribute_end(at)?;
      let inner = self.text(at + 1) == "!";
      let open = if inner { at + 2 } else { at + 1 };
      if self.text(open + 1) == "cfg" && self.text(open + 2) == "(" {
        let (holds, _) = self.cfg_holds(open + 3);
        if holds == Holds::No {
          hidden = Some(inner);
        }
      }
      at = end;
    }
    match hidden? {
      true => Some(self.enclosing_end(at)),
      false => Some(self.item_end(at)),
    }
  }

  /// Whether the `cfg` predicate at `at` holds in a build without tests, and
  /// the index past it
  fn cfg_holds(&self, at: usize) -> (Holds, usize) {
    let name = self.text(at);
    if self.text(at + 1) == "(" && matches!(name, "all" | "any" | "not") {
      let mut parts = Vec::new();
      let mut next = at + 2;
      while self.text(next) != ")" && next < self.tokens.len() {
        let (holds, past) = self.cfg_holds(next);
        parts.push(holds);
        next = if self.text(past) == "," {
          past + 1
        } else {
          past
        };
      }
      let holds = match name {
        "not" => match parts.first() {
          Some(Holds::Yes) => Holds::No,
          Some(Holds::No) => Holds::Yes,
          _ => Holds::Maybe,
        },
        "all" if parts.contains(&Holds::No) => Holds::No,
        "all" if parts.iter().all(|&p| p == Holds::Yes) => Holds::Yes,
        "any" if parts.contains(&Holds::Yes) => Holds::Yes,
        "any" if parts.iter().all(|&p| p == Holds::No) => Holds::No,
        _ => Holds::Maybe,
      };
      return (holds, next + 1);
    }
    let holds = if name == "test" {
      Holds::No
    } else {
      Holds::Maybe
    };
    // `feature = "x"`: the string is not a token
    let past = if self.text(at + 1) == "=" {
      at + 2
    } else {
      at + 1
    };
    (holds, past)
  }

  /// The index of the bracket closing the block the code at `at` is in
  fn enclosing_end(&self, mut at: usize) -> usize {
    while at < self.tokens.len() {
      match self.text(at) {
        "(" | "[" | "{" => at = self.group_end(at),
        ")" | "]" | "}" => return at,
        _ => at += 1,
      }
    }
    at
  }

  /// The index past the item, field, statement or expression starting at
  /// `start`: at its `;` or `,`, before the bracket closing what holds it, or
  /// after the block that ends it (and an `if`'s `else` blocks)
  fn item_end(&self, start: usize) -> usize {
    let mut first = start;
    if self.text(first) == "pub" {
      first += 1;
      if self.text(first) == "(" {
        first = self.group_end(first);
      }
    }
    let ends_in_block = match self.text(first) {
      "fn" | "struct" | "enum" | "union" | "mod" | "impl" | "trait" | "macro_rules" | "if"
      | "match" | "loop" | "while" | "for" | "unsafe" | "async" | "extern" | "{" => true,
      "const" | "static" => matches!(self.text(first + 1), "fn" | "unsafe" | "async"),
      _ => self.text(first + 1) == "!",
    };
    // Angle brackets of generics, so a comma inside them ends nothing
    let mut angles = 0usize;
    let mut at = start;
    while at < self.tokens.len() {
      match self.text(at) {
        "<" => {
          angles += 1;
          at += 1;
        }
        ">" if !matches!(self.text(at.saturating_sub(1)), "-" | "=") => {
          angles = angles.saturating_sub(1);
          at += 1;
        }
        "," if angles > 0 => at += 1,
        ";" | "," => return at + 1,
        ")" | "]" | "}" => return at,
        "{" => {
          at = self.group_end(at);
          if ends_in_block {
            if self.text(at) == "else" {
              continue;
            }
            return at;
          }
        }
        "(" | "[" => at = self.group_end(at),
        _ => at += 1,
      }
    }
    at
  }
}

/// (layer, its modules), lowest layer first, read from the notes
fn layers() -> Vec<(String, Vec<String>)> {
  layers_in(&repo_file(NOTES))
}

/// (from, to, reason) read from the notes
fn exceptions() -> Vec<(String, String, String)> {
  exceptions_in(&repo_file(NOTES))
}

/// The layers under "Layers" in `notes`; a list line that is not
/// ``- **layer**: `module`, `module` `` panics, naming it
fn layers_in(notes: &str) -> Vec<(String, Vec<String>)> {
  list_lines(notes, LAYERS)
    .into_iter()
    .map(|(number, line)| {
      parse_layer(line).unwrap_or_else(|| {
        panic!(
          "{NOTES}:{number}: a list line under \"## {LAYERS}\" reads \
           - **layer**: `module`, `module`, ... and this one does not: {line}"
        )
      })
    })
    .collect()
}

/// The exceptions under "Upward dependencies" in `notes`; a list line that is
/// not ``- `from` -> `to`: reason`` panics, naming it
fn exceptions_in(notes: &str) -> Vec<(String, String, String)> {
  list_lines(notes, EXCEPTIONS)
    .into_iter()
    .map(|(number, line)| {
      parse_exception(line).unwrap_or_else(|| {
        panic!(
          "{NOTES}:{number}: a list line under \"## {EXCEPTIONS}\" reads \
           - `from` -> `to`: the reason, all on one line, and this one does not: {line}"
        )
      })
    })
    .collect()
}

/// The list lines under the heading `## {heading}` of `notes`, with their
/// numbers: those starting with `-`, `*`, `+` or a space; the other lines are
/// prose and not read
fn list_lines<'a>(notes: &'a str, heading: &str) -> Vec<(usize, &'a str)> {
  let title = format!("## {heading}");
  let start = notes
    .lines()
    .position(|line| line == title)
    .unwrap_or_else(|| {
      panic!(
        "{NOTES} has no `{title}` heading: the layering test (tests/integration/layers.rs) \
         reads the layers and the upward dependencies from it"
      )
    });
  notes
    .lines()
    .enumerate()
    .skip(start + 1)
    .take_while(|(_, line)| !line.starts_with("## ") && !line.starts_with("# "))
    .filter(|(_, line)| line.starts_with(['-', '*', '+', ' ', '\t']))
    .map(|(index, line)| (index + 1, line))
    .collect()
}

fn parse_layer(line: &str) -> Option<(String, Vec<String>)> {
  let (name, modules) = line.strip_prefix("- **")?.split_once("**: ")?;
  if name.is_empty() || !name.chars().all(|c| c.is_ascii_lowercase() || c == ' ') {
    return None;
  }
  let modules = modules
    .split(", ")
    .map(module_name)
    .collect::<Option<Vec<_>>>()?;
  Some((name.to_string(), modules))
}

fn parse_exception(line: &str) -> Option<(String, String, String)> {
  let (from, rest) = line.strip_prefix("- ")?.split_once(" -> ")?;
  let (to, reason) = rest.split_once(": ")?;
  let reason = reason.trim();
  if reason.is_empty() {
    return None;
  }
  Some((module_name(from)?, module_name(to)?, reason.to_string()))
}

/// The module in `` `name` ``
fn module_name(quoted: &str) -> Option<String> {
  let name = quoted.strip_prefix('`')?.strip_suffix('`')?;
  let valid = !name.is_empty()
    && name
      .chars()
      .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_');
  valid.then(|| name.to_string())
}

/// The modules of `src/core`: each folder with a `mod.rs`, and each file but
/// `mod.rs`
fn engine_modules() -> BTreeSet<String> {
  files_under("src/core", &[".rs"])
    .iter()
    .filter_map(|file| {
      let inside = file.strip_prefix("src/core/")?;
      match inside.split_once('/') {
        Some((folder, "mod.rs")) => Some(folder.to_string()),
        Some(_) => None,
        None if inside == "mod.rs" => None,
        None => inside.strip_suffix(".rs").map(str::to_string),
      }
    })
    .collect()
}

/// Each module with its layer's place (0 the lowest) and name
fn layer_of() -> BTreeMap<String, (usize, String)> {
  let mut places = BTreeMap::new();
  for (place, (layer, modules)) in layers().into_iter().enumerate() {
    for module in modules {
      places.insert(module, (place, layer.clone()));
    }
  }
  places
}

#[test]
fn every_module_of_the_engine_is_in_one_layer() {
  let found = engine_modules();
  assert!(found.len() > 30, "only {found:?} found under src/core");
  let mut listed: BTreeMap<String, Vec<String>> = BTreeMap::new();
  for (layer, modules) in layers() {
    for module in modules {
      listed.entry(module).or_default().push(layer.clone());
    }
  }
  let mut problems = Vec::new();
  for module in found.iter().filter(|m| !listed.contains_key(*m)) {
    problems.push(format!(
      "  `{module}` is in no layer: add it to the line of the lowest layer whose modules \
       are all it names (a module may name its own layer and lower ones)"
    ));
  }
  for module in listed.keys().filter(|m| !found.contains(*m)) {
    problems.push(format!(
      "  `{module}` is listed but is no module of src/core (no `{module}.rs`, no \
       `{module}/mod.rs`): take it out of its layer's line"
    ));
  }
  for (module, places) in listed.iter().filter(|(_, places)| places.len() > 1) {
    problems.push(format!(
      "  `{module}` is listed {} times ({}): keep it in one layer",
      places.len(),
      places.join(", ")
    ));
  }
  assert!(
    problems.is_empty(),
    "the modules under src/core and the layers under \"## {LAYERS}\" in {NOTES} disagree:\n{}",
    problems.join("\n")
  );
}

#[test]
fn no_module_names_a_higher_layer_without_a_named_exception() {
  let places = layer_of();
  let named: BTreeSet<(String, String)> = exceptions()
    .into_iter()
    .map(|(from, to, _)| (from, to))
    .collect();
  let mut unplaced = BTreeSet::new();
  let mut upward = Vec::new();
  for import in engine_imports() {
    let (Some(from), Some(to)) = (places.get(&import.from), places.get(&import.to)) else {
      unplaced.insert(if places.contains_key(&import.from) {
        import.to
      } else {
        import.from
      });
      continue;
    };
    if to.0 > from.0 && !named.contains(&(import.from.clone(), import.to.clone())) {
      upward.push(format!(
        "  {}:{}: `{}` ({}) names `{}` ({})",
        import.file, import.line, import.from, from.1, import.to, to.1
      ));
    }
  }
  assert!(
    unplaced.is_empty(),
    "modules in no layer: {unplaced:?}; give each a layer under \"## {LAYERS}\" in {NOTES}"
  );
  assert!(
    upward.is_empty(),
    "code that ships names a module of a higher layer, with no line for the pair under \
     \"## {EXCEPTIONS}\" in {NOTES}:\n{}\n\
     A module may name modules of its own layer and lower ones (\"## {LAYERS}\" in the same \
     notes). Move the item down, or add a line under {EXCEPTIONS} in {NOTES} saying why it \
     stands and what would remove it: - `from` -> `to`: the reason",
    upward.join("\n")
  );
}

#[test]
fn every_named_exception_is_still_needed() {
  let places = layer_of();
  let imported: BTreeSet<(String, String)> = engine_imports()
    .into_iter()
    .map(|import| (import.from, import.to))
    .collect();
  let mut seen = BTreeSet::new();
  let mut problems = Vec::new();
  for (from, to, reason) in exceptions() {
    let pair = format!("`{from}` -> `{to}`");
    if !seen.insert((from.clone(), to.clone())) {
      problems.push(format!("  {pair} is listed twice: keep one line"));
    }
    match (places.get(&from), places.get(&to)) {
      (Some(lower), Some(higher)) if higher.0 <= lower.0 => problems.push(format!(
        "  {pair} is no upward dependency (`{from}` is in {}, `{to}` in {}): take the line out",
        lower.1, higher.1
      )),
      (Some(_), Some(_)) => {}
      _ => problems.push(format!(
        "  {pair} names a module in no layer: give it a layer under \"## {LAYERS}\", or take \
         the line out"
      )),
    }
    if !imported.contains(&(from.clone(), to.clone())) {
      problems.push(format!(
        "  {pair}: no code that ships in `{from}` names `{to}` any more: take the line out"
      ));
    }
    if reason.split_whitespace().count() < 6 {
      problems.push(format!(
        "  {pair}: \"{reason}\" is too short a reason: say what crosses and why it stands, \
         and what would remove it or that it stays"
      ));
    }
  }
  assert!(
    problems.is_empty(),
    "lines under \"## {EXCEPTIONS}\" in {NOTES} that no longer hold:\n{}",
    problems.join("\n")
  );
}

#[test]
fn the_notes_layers_and_exceptions_read_as_written() {
  let layers = layers();
  let names: Vec<&str> = layers.iter().map(|(name, _)| name.as_str()).collect();
  assert_eq!(
    names,
    ["foundation", "platform", "features", "scene and engine"],
    "the layers under \"## {LAYERS}\" in {NOTES}, lowest first"
  );
  assert!(
    layers.iter().all(|(_, modules)| !modules.is_empty()),
    "a layer with no modules: {layers:?}"
  );
  // Each line parses, or this panics naming it
  exceptions();
}

/// The most lines under "Upward dependencies": a new exception takes its line
/// and a raise of this number, two deliberate edits; removing one takes only
/// its line
const MOST_EXCEPTIONS: usize = 23;

#[test]
fn the_engine_has_no_more_upward_dependencies_than_it_is_known_to() {
  let listed = exceptions().len();
  assert!(
    listed <= MOST_EXCEPTIONS,
    "{listed} lines under \"## {EXCEPTIONS}\" in {NOTES}, and at most {MOST_EXCEPTIONS} are \
     allowed: an upward dependency is added deliberately, by its line in the notes and by \
     raising MOST_EXCEPTIONS in tests/integration/layers.rs. Better, move the item down to \
     the lower module's layer, and no line is needed (a line removed takes no change here)"
  );
}

/// The notes' form, on text given here
mod notes {
  use super::{exceptions_in, layers_in};

  const WELL_FORMED: &str = "# Notes\n\n\
                             ## Layers\n\n\
                             A paragraph of rules, not read.\n\n\
                             - **foundation**: `hash`, `ecs`\n\
                             - **scene and engine**: `engine`\n\n\
                             ## Upward dependencies\n\n\
                             A test reads this list.\n\n\
                             - `ecs` -> `engine`: the reason, in a few words or more.\n\n\
                             ## Next\n\n\
                             - not read\n";

  #[test]
  fn the_layers_and_exceptions_are_read_from_their_headings() {
    assert_eq!(
      layers_in(WELL_FORMED),
      [
        (
          "foundation".to_string(),
          vec!["hash".to_string(), "ecs".to_string()]
        ),
        ("scene and engine".to_string(), vec!["engine".to_string()]),
      ]
    );
    assert_eq!(
      exceptions_in(WELL_FORMED),
      [(
        "ecs".to_string(),
        "engine".to_string(),
        "the reason, in a few words or more.".to_string()
      )]
    );
  }

  #[test]
  #[should_panic(expected = "src/core/AGENTS.md:7: a list line under \"## Layers\"")]
  fn a_layer_line_out_of_form_panics_naming_it() {
    layers_in(&WELL_FORMED.replace("`hash`, `ecs`", "hash, ecs"));
  }

  #[test]
  #[should_panic(expected = "src/core/AGENTS.md:14: a list line under \"## Upward dependencies\"")]
  fn an_exception_line_out_of_form_panics_naming_it() {
    exceptions_in(&WELL_FORMED.replace("`ecs` -> `engine`:", "`ecs` to `engine`:"));
  }

  #[test]
  #[should_panic(expected = "src/core/AGENTS.md:15: a list line under \"## Upward dependencies\"")]
  fn an_exception_wrapped_onto_a_second_line_panics_naming_it() {
    exceptions_in(&WELL_FORMED.replace("words or more.\n", "words\n  or more.\n"));
  }
}

/// The reader's specification, on source given as text
mod reader {
  use super::imports_of;

  /// The modules `source` names from the file at `path`, each with its line
  fn named(path: &str, source: &str) -> Vec<(String, usize)> {
    imports_of(path, source)
      .into_iter()
      .map(|import| {
        assert_eq!(import.file, path);
        (import.to, import.line)
      })
      .collect()
  }

  fn pairs(expected: &[(&str, usize)]) -> Vec<(String, usize)> {
    expected
      .iter()
      .map(|&(module, line)| (module.to_string(), line))
      .collect()
  }

  /// The line every fixture of hidden code ends with: code after the hidden
  /// part is still read
  const AFTER: &str = "use crate::core::asset::After;\n";

  /// Asserts `hidden`, followed by `AFTER`, names nothing but `asset` on the
  /// line after it
  fn assert_hidden(hidden: &str) {
    let source = format!("{hidden}\n{AFTER}");
    let line = source.lines().count();
    assert_eq!(
      named("src/core/time.rs", &source),
      pairs(&[("asset", line)]),
      "in {source}"
    );
  }

  #[test]
  fn a_use_over_three_lines_names_each_module_once_per_line_it_is_on() {
    let source = "use crate::core::{\n  \
                  asset::{Assets, Handle}, ecs::World, ecs::Entity,\n  \
                  ui::{Color, Rect},\n  \
                  ui::Anchor,\n\
                  };\n";
    assert_eq!(
      named("src/core/text/layout.rs", source),
      pairs(&[("asset", 2), ("ecs", 2), ("ui", 3), ("ui", 4)])
    );
  }

  #[test]
  fn a_path_names_the_module_in_an_expression_a_type_or_an_attribute() {
    let source = "#[derive(crate::core::ecs::Resource)]\n\
                  struct Kept(crate::core::graphics::Image);\n\
                  fn f() { let a = crate::core::audio::Voice::new(); }\n\
                  pub use crate::core::input::Input;\n\
                  pub(crate) use crate::core::render::Filter;\n\
                  pub(in crate::core::time) fn g() {}\n";
    assert_eq!(
      named("src/core/time.rs", source),
      pairs(&[
        ("ecs", 1),
        ("graphics", 2),
        ("audio", 3),
        ("input", 4),
        ("render", 5)
      ])
    );
  }

  #[test]
  fn a_super_path_resolves_from_the_file_s_own_module() {
    assert_eq!(
      named(
        "src/core/text/layout.rs",
        "use super::super::ui::Color;\nuse super::glyphs::Glyph;\n"
      ),
      pairs(&[("ui", 1)])
    );
    assert_eq!(
      named(
        "src/core/text/mod.rs",
        "use super::ui::Color;\nuse self::layout::A;\n"
      ),
      pairs(&[("ui", 1)])
    );
    assert_eq!(
      named("src/core/time.rs", "use super::{ecs::World, graphics};\n"),
      pairs(&[("ecs", 1), ("graphics", 1)])
    );
    assert_eq!(
      named(
        "src/core/render/ui_renderer/build.rs",
        "use super::super::super::{\n  text::Fonts,\n  ui::UiDraw,\n};\nfn f() { super::super::batch::x(); }\n"
      ),
      pairs(&[("text", 2), ("ui", 3)])
    );
  }

  #[test]
  fn a_super_path_inside_an_inline_module_resolves_from_that_module() {
    let source = "mod inner {\n  \
                  use super::super::ui::Color;\n  \
                  use super::super::super::render::Filter;\n\
                  }\n\
                  use super::super::ui::Color;\n";
    assert_eq!(
      named("src/core/ecs/tween.rs", source),
      pairs(&[("render", 3), ("ui", 5)])
    );
  }

  #[test]
  fn a_path_through_crate_in_a_macro_body_is_seen() {
    let source = "macro_rules! widget {\n  \
                  ($name:ident) => {\n    \
                  let handle: $crate::core::asset::Handle<$crate::core::graphics::Image> = $name;\n  \
                  };\n\
                  }\n";
    assert_eq!(
      named("src/core/ui/widgets/common.rs", source),
      pairs(&[("asset", 3), ("graphics", 3)])
    );
  }

  #[test]
  fn the_root_s_log_and_profiler_macros_and_logging_name_their_modules() {
    let source = "crate::warn!(\"a\");\n\
                  crate::profile_scope!(\"b\");\n\
                  use crate::{info, profile_function};\n\
                  crate::logging::ensure();\n\
                  macro_rules! m { () => { $crate::logging::log!() } }\n\
                  let shown = crate::DEV_TOOLS;\n\
                  use crate::testing::asset_world;\n";
    assert_eq!(
      named("src/core/time.rs", source),
      pairs(&[
        ("logging", 1),
        ("profiler", 2),
        ("logging", 3),
        ("profiler", 3),
        ("logging", 4),
        ("logging", 5),
        ("testing", 7)
      ])
    );
  }

  #[test]
  #[should_panic(expected = "src/core/time.rs:2: `crate::prelude`")]
  fn the_prelude_named_in_code_that_ships_is_a_failure() {
    named("src/core/time.rs", "\nuse crate::prelude::Color;\n");
  }

  #[test]
  #[should_panic(expected = "src/core/time.rs:1: `crate::somewhere`")]
  fn a_root_the_reader_does_not_know_is_a_failure() {
    named("src/core/time.rs", "use crate::somewhere::Thing;\n");
  }

  #[test]
  fn a_module_naming_itself_is_not_an_import() {
    assert_eq!(
      named(
        "src/core/ui/widgets/button.rs",
        "use crate::core::ui::Color;\nuse super::super::Theme;\nuse super::common::X;\n"
      ),
      pairs(&[])
    );
  }

  #[test]
  fn the_module_list_is_not_read() {
    assert_eq!(
      named(
        "src/core/mod.rs",
        "pub fn f() { crate::core::ui::Color::WHITE; }\n"
      ),
      pairs(&[])
    );
  }

  #[test]
  fn names_in_comments_and_literals_are_not_imports() {
    assert_hidden(
      "// use crate::core::engine::Engine;\n\
       /* super::ui::Color */\n\
       /// See [`Engine`](crate::core::engine::Engine)\n\
       #[serde(default = \"crate::core::ui::defaults\")]\n\
       let path = \"crate::core::engine::Engine\";\n\
       let raw = r#\"super::engine\"#;",
    );
  }

  #[test]
  fn a_test_module_is_not_read() {
    assert_hidden("#[cfg(test)]\nmod tests {\n  use crate::core::engine::Engine;\n  fn f() {}\n}");
  }

  #[test]
  fn a_test_only_use_or_fn_is_not_read() {
    assert_hidden("#[cfg(test)]\nuse crate::core::engine::Engine;");
    assert_hidden(
      "#[cfg(test)]\npub(crate) fn probe() -> crate::core::engine::Engine {\n  crate::core::scene::x()\n}",
    );
    assert_hidden(
      "#[derive(crate::core::ecs::Resource)]\n#[cfg(test)]\nstruct Probe(crate::core::engine::Engine);",
    );
    assert_hidden("#[cfg(test)]\nimpl crate::core::engine::Engine where T: X {\n  fn f() {}\n}");
  }

  #[test]
  fn a_test_only_file_attribute_hides_the_rest_of_its_block() {
    assert_eq!(
      named(
        "src/core/time.rs",
        "mod probe {\n  #![cfg(test)]\n  use crate::core::engine::Engine;\n}\nuse crate::core::asset::After;\n"
      ),
      pairs(&[("asset", 5)])
    );
  }

  #[test]
  fn a_test_only_field_is_left_out_and_the_fields_after_it_are_read() {
    let declared = "struct S {\n  \
                    #[cfg(test)]\n  \
                    probe: crate::core::engine::Probe<A, B>,\n  \
                    kept: crate::core::graphics::Image,\n  \
                    #[cfg(test)]\n  \
                    last: crate::core::engine::Last\n\
                    }\n\
                    use crate::core::asset::After;\n";
    assert_eq!(
      named("src/core/time.rs", declared),
      pairs(&[("graphics", 4), ("asset", 8)])
    );
    let built = "fn f() -> S {\n  \
                 S {\n    \
                 #[cfg(test)]\n    \
                 probe: |world| { crate::core::engine::remove(world); },\n    \
                 kept: crate::core::graphics::Image::new(),\n    \
                 #[cfg(test)]\n    \
                 last: crate::core::engine::Last { a: 1 }\n  \
                 }\n\
                 }\n\
                 use crate::core::asset::After;\n";
    assert_eq!(
      named("src/core/time.rs", built),
      pairs(&[("graphics", 5), ("asset", 10)])
    );
  }

  #[test]
  fn a_test_only_statement_if_or_macro_call_is_left_out() {
    assert_hidden("fn f() {\n  #[cfg(test)]\n  crate::core::engine::count();\n}");
    assert_hidden(
      "fn f() {\n  #[cfg(test)]\n  if crate::core::engine::probe() {\n    return;\n  } else if x {\n  } else {\n    crate::core::scene::y();\n  }\n}",
    );
    assert_hidden(
      "#[cfg(test)]\nthread_local! {\n  static FAKE: crate::core::engine::Fake = crate::core::engine::Fake::new();\n}",
    );
    assert_hidden(
      "fn f() {\n  #[cfg(test)]\n  let probe = crate::core::engine::Probe { a: 1 };\n}",
    );
  }

  #[test]
  fn a_cfg_that_holds_outside_tests_ships_and_one_that_needs_tests_does_not() {
    let source = "#[cfg(any(test, feature = \"x\"))]\n\
                  use crate::core::graphics::Shipped;\n\
                  #[cfg(not(test))]\n\
                  use crate::core::render::Shipped;\n\
                  #[cfg(all(test, feature = \"x\"))]\n\
                  use crate::core::engine::Hidden;\n\
                  #[cfg(all(feature = \"x\", not(target_arch = \"wasm32\"), test))]\n\
                  use crate::core::scene::Hidden;\n\
                  #[cfg(not(any(not(test), feature = \"y\")))]\n\
                  use crate::core::console::Hidden;\n\
                  #[cfg(dev_tools)]\n\
                  use crate::core::input::Shipped;\n\
                  use crate::core::asset::After;\n";
    assert_eq!(
      named("src/core/time.rs", source),
      pairs(&[("graphics", 2), ("render", 4), ("input", 12), ("asset", 13)])
    );
  }

  #[test]
  fn a_test_only_mod_declaration_hides_its_file() {
    let read = super::read_file(
      "src/core/asset/mod.rs",
      "#[cfg(test)]\nmod tests;\n#[cfg(feature = \"x\")]\npub mod loaders;\nmod server;\nmod inline {\n  mod nested;\n}\n",
    );
    assert_eq!(
      read.modules,
      [vec!["loaders"], vec!["server"], vec!["inline", "nested"]]
        .map(|path| path.iter().map(|s| s.to_string()).collect::<Vec<_>>())
    );
  }
}
