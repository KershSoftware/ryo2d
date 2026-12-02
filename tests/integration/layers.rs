//! The engine's layers: which modules of `src/core` may name which.
//!
//! The layers and the named exceptions to them are written once, in the core's
//! module notes (`src/core/AGENTS.md`, "Layers" and "Upward dependencies"),
//! and read from there. The imports are read from source: `module_files`
//! finds the files the build compiles (those a `mod` declares or an `include!`
//! brings in), `imports_of` finds the modules a file names in code that ships,
//! and its tests (`reader`) are its specification.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;

use crate::source::{Token, files_under, repo_file, tokens, tokens_and_literals};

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

/// `imports_of` over every file of `src/core` that ships, each read as part
/// of its module
fn engine_imports() -> Vec<Import> {
  static IMPORTS: OnceLock<Vec<Import>> = OnceLock::new();
  IMPORTS
    .get_or_init(|| {
      let files = module_files(Reading::Shipping);
      assert!(
        files.len() > 300,
        "only {} files of src/core ship; is the module tree read right?",
        files.len()
      );
      let imports: Vec<Import> = files
        .iter()
        .flat_map(|file| {
          read_as(
            &file.path,
            &file.module,
            &repo_file(&file.path),
            Reading::Shipping,
          )
          .imports
        })
        .collect();
      let pairs: BTreeSet<(&str, &str)> = imports
        .iter()
        .map(|import| (import.from.as_str(), import.to.as_str()))
        .collect();
      assert!(
        pairs.len() > 250,
        "only {} pairs of modules name each other in src/core; is the reader finding the \
         imports?",
        pairs.len()
      );
      imports
    })
    .clone()
}

/// How a file is read
#[derive(Clone, Copy, PartialEq)]
enum Reading {
  /// The imports, module declarations and included files of the code that
  /// ships, test-only code left out
  Shipping,
  /// The module declarations and included files of all the code, test-only
  /// code too, and no imports
  Everything,
}

/// What one file holds that the layering reads
#[derive(Default)]
struct FileRead {
  imports: Vec<Import>,
  /// The files it declares with `mod name;`, each as the module path from
  /// the file's own module (inline modules, then the name)
  modules: Vec<Vec<String>>,
  /// The files it brings in with `include!`, each as its path from the root
  /// and the module the `include!` is in
  included: Vec<(String, Vec<String>)>,
}

/// A file of `src/core` the build compiles, and the module its code is part of
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct SourceFile {
  path: String,
  module: Vec<String>,
  /// Brought in by `include!`, not declared by `mod`
  included: bool,
}

/// The files of `src/core` the build compiles: `src/core/mod.rs`, the files
/// it declares with `mod` or brings in with `include!`, and theirs. Read for
/// what ships, a `mod` declaration under a test-only `cfg` is not followed.
fn module_files(reading: Reading) -> Vec<SourceFile> {
  let mut files = Vec::new();
  let mut pending = vec![SourceFile {
    path: "src/core/mod.rs".to_string(),
    module: Vec::new(),
    included: false,
  }];
  while let Some(file) = pending.pop() {
    let read = read_as(&file.path, &file.module, &repo_file(&file.path), reading);
    if file.included && !read.modules.is_empty() {
      panic!(
        "{} is brought in by `include!` and declares `mod {}`: the layering test cannot tell \
         which file that declaration opens; declare the module in a file of its own",
        file.path,
        read.modules[0].join("::")
      );
    }
    let folder = match file.path.strip_suffix("/mod.rs") {
      Some(folder) => folder.to_string(),
      None => file.path.trim_end_matches(".rs").to_string(),
    };
    for module in read.modules {
      let base = format!("{folder}/{}", module.join("/"));
      let candidates = [format!("{base}.rs"), format!("{base}/mod.rs")];
      let found = candidates
        .iter()
        .find(|candidate| is_repo_file(candidate))
        .unwrap_or_else(|| {
          panic!(
            "{} declares `mod {}`, but neither {} nor {} exists: a module the layering test \
             cannot find is a gap in its reader",
            file.path,
            module.join("::"),
            candidates[0],
            candidates[1]
          )
        });
      pending.push(SourceFile {
        path: found.clone(),
        module: module_path(found),
        included: false,
      });
    }
    for (path, module) in read.included {
      assert!(
        is_repo_file(&path),
        "{} brings in {path} with `include!`, and there is no such file",
        file.path
      );
      pending.push(SourceFile {
        path,
        module,
        included: true,
      });
    }
    files.push(file);
  }
  files.sort();
  files
}

/// Whether `path`, from the root, is a file
fn is_repo_file(path: &str) -> bool {
  std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
    .join(path)
    .is_file()
}

/// The path from the root of `relative`, written in the file at `path`
/// (`include!` reads a path from the folder of the file it is in)
fn beside(path: &str, relative: &str) -> String {
  let mut parts: Vec<&str> = path.split('/').collect();
  parts.pop();
  for part in relative.split('/') {
    match part {
      "." | "" => {}
      ".." => {
        parts.pop();
      }
      _ => parts.push(part),
    }
  }
  parts.join("/")
}

/// What the string literal `literal` holds, for a plain or raw string
/// (`"a"`, `r#"a"#`); `None` for any other token
fn string_contents(literal: &str) -> Option<&str> {
  if let Some(inner) = literal.strip_prefix('"') {
    return inner.strip_suffix('"');
  }
  let raw = literal.strip_prefix('r')?;
  let hashes = &raw[..raw.len() - raw.trim_start_matches('#').len()];
  raw[hashes.len()..]
    .strip_prefix('"')?
    .strip_suffix(hashes)?
    .strip_suffix('"')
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
    for file in files_under("src/core", &[".rs"], &[]) {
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

/// Reads the file at `path` for what ships: its imports, sorted by line, one
/// for each module a line names, its `mod` declarations and its included files
fn read_file(path: &str, source: &str) -> FileRead {
  read_as(path, &module_path(path), source, Reading::Shipping)
}

/// Reads the file at `path` as part of the module `own`: its own module, or,
/// for a file brought in by `include!`, the module of the `include!`
fn read_as(path: &str, own: &[String], source: &str, reading: Reading) -> FileRead {
  let mut read = FileRead::default();
  let mut reader = Reader::new(path, own, source, reading);
  reader.read(&mut read);
  // The module list belongs to no module
  if own.is_empty() {
    read.imports.clear();
  }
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
  reading: Reading,
  /// The file's tokens, its string and character literals among them
  tokens: Vec<Token>,
  /// One entry for each open `{`: the inline module it opens, if any
  braces: Vec<Option<String>>,
}

impl<'a> Reader<'a> {
  fn new(path: &'a str, own: &'a [String], source: &str, reading: Reading) -> Self {
    Self {
      path,
      own,
      reading,
      tokens: tokens_and_literals(source),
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
    let shipping = self.reading == Reading::Shipping;
    let mut at = 0;
    while at < self.tokens.len() {
      match self.text(at) {
        "#" => {
          self.refuse_path_attribute(at);
          if shipping && let Some(resume) = self.past_test_only(at) {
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
        "include" if self.text(at + 1) == "!" && !self.after_path(at) => self.include(at, out),
        "crate" if shipping && self.text(at + 1) == "::" && !self.after_path(at) => {
          self.crate_path(at + 2, out);
        }
        "super" if shipping && self.text(at + 1) == "::" && !self.after_path(at) => {
          self.super_path(at, out);
        }
        // `self::super::..` is `super::..`
        "self"
          if shipping
            && self.text(at + 1) == "::"
            && self.text(at + 2) == "super"
            && !self.after_path(at) =>
        {
          self.super_path(at + 2, out);
        }
        "serde" if shipping && self.text(at + 1) == "(" => self.serde_paths(at + 1, out),
        _ => {}
      }
      at += 1;
    }
  }

  /// Whether the token at `at` continues a path (`a::crate`)
  fn after_path(&self, at: usize) -> bool {
    at > 0 && self.text(at - 1) == "::"
  }

  /// Panics on a `#[path = ..]` attribute at the `#` at `at`: the walk opens
  /// `name.rs` or `name/mod.rs` for a `mod name;`, which would be the wrong file
  fn refuse_path_attribute(&self, at: usize) {
    let open = if self.text(at + 1) == "!" {
      at + 2
    } else {
      at + 1
    };
    if self.text(open) == "[" && self.text(open + 1) == "path" && self.text(open + 2) == "=" {
      panic!(
        "{}: a `#[path]` attribute: the layering test follows `mod name;` to `name.rs` or \
         `name/mod.rs` and would read another file than the build; declare the module \
         without `path`",
        self.place(at)
      );
    }
  }

  /// The `include!` at `at`: the file its one string names, from the folder
  /// of this file, is read as part of the module the `include!` is in
  fn include(&self, at: usize, out: &mut FileRead) {
    let contents = string_contents(self.text(at + 3)).filter(|_| {
      matches!(self.text(at + 2), "(" | "[" | "{") && matches!(self.text(at + 4), ")" | "]" | "}")
    });
    let Some(relative) = contents else {
      panic!(
        "{}: an `include!` whose argument is not one string: the layering test cannot tell \
         which file it brings in, and would not read it",
        self.place(at)
      );
    };
    out
      .included
      .push((beside(self.path, relative), self.current_module()));
  }

  /// The paths in the strings of the `serde(..)` attribute whose group opens
  /// at `open`: `default`, `with`, `serialize_with` and the rest compile to a
  /// call of the path the string holds
  fn serde_paths(&self, open: usize, out: &mut FileRead) {
    for at in open..self.group_end(open) {
      let Some(path) = string_contents(self.text(at)) else {
        continue;
      };
      if path.starts_with("crate::") || path.starts_with("super::") {
        let module = self.current_module();
        let mut inner = Reader::new(self.path, &module, path, Reading::Shipping);
        let line = self.tokens[at].line;
        for token in &mut inner.tokens {
          token.line = line;
        }
        inner.read(out);
      }
    }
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
      "core" => match self.text(root + 1) {
        "::" => self.modules_at(root + 2, out),
        // `pub(in crate::core)`
        ")" => {}
        _ => self.refuse_core_binding(root),
      },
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

  /// Panics on the core's root bound to a name (`use crate::core;`, `as c`,
  /// `{self, ..}`), at the token at `at`
  fn refuse_core_binding(&self, at: usize) -> ! {
    panic!(
      "{}: the core's root bound to a name in code that ships: after it `core::engine::X` is \
       a path the layering test does not see; name each module by its `crate::core::` path",
      self.place(at)
    )
  }

  /// A path starting with `super::` at `at`, resolved from the current module
  fn super_path(&self, at: usize, out: &mut FileRead) {
    let mut ups = 0;
    let mut next = at;
    while self.text(next) == "super" && self.text(next + 1) == "::" {
      ups += 1;
      next += 2;
    }
    if self.text(next) == "{"
      && (next..self.group_end(next)).any(|inside| self.text(inside) == "super")
    {
      panic!(
        "{}: a `super` inside a group under `super::`: the layering test resolves a `super::` \
         path from where it starts; write each such path on its own",
        self.place(at)
      );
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
  /// each starting with one
  fn modules_at(&self, at: usize, out: &mut FileRead) {
    if self.text(at) == "{" {
      for element in self.group_elements(at) {
        self.module_at(element, out);
      }
    } else {
      self.module_at(at, out);
    }
  }

  /// The module of `src/core` named by the first segment of a path, at `at`
  fn module_at(&self, at: usize, out: &mut FileRead) {
    match self.text(at) {
      "{" => self.modules_at(at, out),
      "*" => panic!(
        "{}: a glob of the core's root in code that ships: the layering test cannot tell which \
         modules it brings in; name each module by its path",
        self.place(at)
      ),
      "self" => self.refuse_core_binding(at),
      "$" => panic!(
        "{}: a module's name built by a macro (`$`): the layering test cannot tell which module \
         the path reaches; write the module's name in the path",
        self.place(at)
      ),
      name if name.starts_with(|c: char| c.is_alphabetic() || c == '_') => self.import(at, out),
      _ => {}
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
    // `feature = "x"`: past the string
    let past = if self.text(at + 1) == "=" {
      at + 3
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

  /// The index past the item, field, statement, match arm or expression
  /// starting at `start`: at its `;` or `,`, before the bracket closing what
  /// holds it, or after the block that ends it (and an `if`'s `else` blocks,
  /// or a match arm's comma)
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
    // A header's generics, or a statement's type, may hold a comma inside
    // angle brackets; a field, an argument or an expression ends at its first
    // comma outside brackets, where a `<` may be a comparison or a shift
    let generics = ends_in_block || matches!(self.text(first), "let" | "const" | "static" | "type");
    let mut angles = 0usize;
    let mut at = start;
    while at < self.tokens.len() {
      match self.text(at) {
        // A match arm: one with a block for its body ends after the block
        "=" if self.text(at + 1) == ">" => {
          if self.text(at + 2) == "{" {
            let end = self.group_end(at + 2);
            return if self.text(end) == "," { end + 1 } else { end };
          }
          at += 2;
        }
        "<" => {
          angles += 1;
          at += 1;
        }
        ">" if !matches!(self.text(at.saturating_sub(1)), "-" | "=") => {
          angles = angles.saturating_sub(1);
          at += 1;
        }
        "," if generics && angles > 0 => at += 1,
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
  files_under("src/core", &[".rs"], &[])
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
      "  `{module}` is in no layer: add it to the line of the layer its role puts it in \
       (the layers' descriptions in the same notes say what each is for); what it names \
       bounds that from below, since it may name its own layer and lower ones only"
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
     notes). Three fixes: move the item named down to the importing module's layer; move the \
     importing module up, if it sits in too low a layer for what it is for (free when nothing \
     below its new layer names it); or, when neither is right, add a line under {EXCEPTIONS} \
     in {NOTES} saying why it stands and what would remove it (- `from` -> `to`: the reason), \
     and raise EXCEPTION_LINES and UPWARD_IMPORTS in tests/integration/layers.rs to match",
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

/// Every file of `src/core` is read by the layering test as code that ships,
/// or is test-only: none is compiled without the test seeing it
#[test]
fn every_file_of_the_engine_is_read_or_is_test_only() {
  let shipping = module_files(Reading::Shipping);
  assert!(
    shipping.contains(&SourceFile {
      path: "src/core/config/project_table.rs".to_string(),
      module: vec!["config".to_string(), "project".to_string()],
      included: true,
    }),
    "the settings table `config/project.rs` brings in with `include!` is not read as part of \
     `config::project`"
  );
  let compiled: BTreeSet<String> = module_files(Reading::Everything)
    .into_iter()
    .map(|file| file.path)
    .collect();
  let shipped: BTreeSet<&str> = shipping.iter().map(|file| file.path.as_str()).collect();
  assert!(
    shipped.iter().all(|path| compiled.contains(*path)),
    "a file read as code that ships is not among the files the build compiles"
  );
  let unread: Vec<String> = files_under("src/core", &[".rs"], &[])
    .into_iter()
    .filter(|file| !compiled.contains(file))
    .collect();
  assert!(
    unread.is_empty(),
    "files under src/core that no plain `mod name;` and no `include!` reaches, so the layering \
     test reads none of them: {unread:?}. A module declared by a macro (`mod $name;`) or under \
     a `#[path]` attribute is not followed: declare it with `mod name;` in its parent module, \
     or delete the file if nothing builds it"
  );
}

/// The number of lines under "Upward dependencies"
const EXCEPTION_LINES: usize = 19;

#[test]
fn the_list_of_upward_dependencies_has_as_many_lines_as_written_here() {
  let listed = exceptions().len();
  assert!(
    listed <= EXCEPTION_LINES,
    "{listed} lines under \"## {EXCEPTIONS}\" in {NOTES}, and EXCEPTION_LINES in \
     tests/integration/layers.rs says {EXCEPTION_LINES}: a line was added. An upward dependency \
     is added deliberately, by its line in the notes and by raising EXCEPTION_LINES to \
     {listed}. Better, move the item down to the importing module's layer, or the importing \
     module up to a layer no lower module names it from, and no line is needed"
  );
  assert!(
    listed >= EXCEPTION_LINES,
    "{listed} lines under \"## {EXCEPTIONS}\" in {NOTES}, and EXCEPTION_LINES in \
     tests/integration/layers.rs says {EXCEPTION_LINES}: a line was taken out. Lower \
     EXCEPTION_LINES to {listed}, so the number holds the list where it now is"
  );
}

/// The upward imports in code that ships: one for each line of `src/core`
/// that names a module of a higher layer, and one more for each further such
/// module the line names
const UPWARD_IMPORTS: usize = 40;

#[test]
fn the_engine_names_a_higher_layer_as_often_as_written_here() {
  let places = layer_of();
  let upward: Vec<String> = engine_imports()
    .into_iter()
    .filter(|import| {
      matches!(
        (places.get(&import.from), places.get(&import.to)),
        (Some(from), Some(to)) if to.0 > from.0
      )
    })
    .map(|import| {
      format!(
        "  {}:{}: `{}` -> `{}`",
        import.file, import.line, import.from, import.to
      )
    })
    .collect();
  let found = upward.len();
  assert!(
    found <= UPWARD_IMPORTS,
    "{found} upward imports in code that ships, and UPWARD_IMPORTS in \
     tests/integration/layers.rs says {UPWARD_IMPORTS}: an import across a pair listed under \
     \"## {EXCEPTIONS}\" in {NOTES} was added. Move the item it names down to the importing \
     module's layer if it can be; if it cannot, raise UPWARD_IMPORTS to {found} and make sure \
     the pair's line still says what crosses. The upward imports:\n{}",
    upward.join("\n")
  );
  assert!(
    found >= UPWARD_IMPORTS,
    "{found} upward imports in code that ships, and UPWARD_IMPORTS in \
     tests/integration/layers.rs says {UPWARD_IMPORTS}: an import across a pair listed under \
     \"## {EXCEPTIONS}\" in {NOTES} was taken out. Lower UPWARD_IMPORTS to {found}, and take \
     out of the pair's line any item that no longer crosses. The upward imports:\n{}",
    upward.join("\n")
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

  /// The message `source` read from the file at `path` panics with
  fn panic_of(path: &str, source: &str) -> String {
    let caught = std::panic::catch_unwind(|| imports_of(path, source))
      .expect_err(&format!("reading {source:?} did not panic"));
    caught
      .downcast_ref::<String>()
      .cloned()
      .or_else(|| caught.downcast_ref::<&str>().map(|s| s.to_string()))
      .unwrap_or_default()
  }

  /// Asserts each of `sources`, read from the file at `path`, panics with a
  /// message holding `expected`
  fn assert_panics(path: &str, sources: &[&str], expected: &str) {
    for source in sources {
      let message = panic_of(path, source);
      assert!(
        message.contains(expected),
        "reading {source:?} panicked with {message:?}, not {expected:?}"
      );
    }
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

  #[test]
  fn an_included_file_is_read_as_part_of_the_module_that_includes_it() {
    let read = super::read_file(
      "src/core/config/project.rs",
      "include!(\"project_table.rs\");\nmod inner {\n  include!(\"../other/table.rs\");\n}\nuse crate::core::asset::After;\n",
    );
    assert_eq!(
      read.included,
      [
        (
          "src/core/config/project_table.rs",
          vec!["config", "project"]
        ),
        (
          "src/core/other/table.rs",
          vec!["config", "project", "inner"]
        ),
      ]
      .map(|(path, module)| (
        path.to_string(),
        module.iter().map(|s| s.to_string()).collect::<Vec<_>>()
      ))
    );
    assert_eq!(
      read
        .imports
        .iter()
        .map(|import| (import.to.as_str(), import.line))
        .collect::<Vec<_>>(),
      [("asset", 5)]
    );
    let own = ["config".to_string(), "project".to_string()];
    let included = super::read_as(
      "src/core/config/project_table.rs",
      &own,
      "use super::super::ui::Theme;\nfn f() { crate::core::engine::x(); }\nuse super::workspace::W;\n",
      super::Reading::Shipping,
    );
    assert_eq!(
      included
        .imports
        .iter()
        .map(|import| (import.from.as_str(), import.to.as_str(), import.line))
        .collect::<Vec<_>>(),
      [("config", "ui", 1), ("config", "engine", 2)]
    );
  }

  #[test]
  fn an_include_of_anything_but_one_string_is_a_failure() {
    assert_panics(
      "src/core/config/project.rs",
      &[
        "\ninclude!(concat!(\"a\", \".rs\"));\n",
        "\nmacro_rules! m { ($f:expr) => { include!($f); } }\n",
      ],
      "src/core/config/project.rs:2: an `include!`",
    );
  }

  #[test]
  #[should_panic(expected = "src/core/time.rs:2: a `#[path]` attribute")]
  fn a_path_attribute_on_a_module_is_a_failure() {
    super::read_file(
      "src/core/time.rs",
      "\n#[path = \"elsewhere.rs\"]\nmod other;\n",
    );
  }

  #[test]
  fn a_serde_path_string_names_its_module_and_other_strings_do_not() {
    let source = "#[derive(Deserialize)]\n\
                  struct S {\n  \
                  #[serde(default = \"crate::core::ui::defaults\")]\n  \
                  a: u8,\n  \
                  #[serde(with = \"super::render\", deserialize_with = r#\"crate::core::audio::read\"#)]\n  \
                  b: u8,\n  \
                  #[serde(rename = \"kind\", default = \"local\")]\n  \
                  c: u8,\n\
                  }\n\
                  const NOTE: &str = \"crate::core::scene::Scene\";\n";
    assert_eq!(
      named("src/core/time.rs", source),
      pairs(&[("ui", 3), ("audio", 5), ("render", 5)])
    );
  }

  #[test]
  fn a_glob_of_the_core_s_root_is_a_failure() {
    assert_panics(
      "src/core/time.rs",
      &[
        "\nuse super::*;\n",
        "\nuse crate::core::*;\n",
        "\nuse crate::core::{ecs::World, *};\n",
      ],
      "src/core/time.rs:2: a glob of the core's root",
    );
  }

  #[test]
  fn the_core_s_root_bound_to_a_name_is_a_failure() {
    assert_panics(
      "src/core/time.rs",
      &[
        "\nuse crate::core;\n",
        "\nuse crate::core as c;\n",
        "\nuse crate::core::{self, ecs};\n",
        "\nuse crate::{core, logging};\n",
        "\nuse super::{self, ecs};\n",
      ],
      "src/core/time.rs:2: the core's root bound to a name",
    );
  }

  #[test]
  fn a_self_before_super_is_read_as_the_super_path() {
    assert_eq!(
      named(
        "src/core/text/mod.rs",
        "use self::super::ui::Color;\nuse self::layout::A;\n"
      ),
      pairs(&[("ui", 1)])
    );
    assert_eq!(
      named(
        "src/core/text/layout.rs",
        "use self::super::super::engine::Engine;\nuse self::super::glyphs::G;\n"
      ),
      pairs(&[("engine", 1)])
    );
  }

  #[test]
  #[should_panic(expected = "src/core/text/layout.rs:1: a `super` inside a group under `super::`")]
  fn a_super_inside_a_group_under_super_is_a_failure() {
    named(
      "src/core/text/layout.rs",
      "use super::{glyphs::G, super::engine::Engine};\n",
    );
  }

  #[test]
  fn a_module_name_built_by_a_macro_is_a_failure() {
    assert_panics(
      "src/core/ui/widgets/common.rs",
      &[
        "macro_rules! m {\n  ($module:ident) => { $crate::core::$module::X };\n}\n",
        "macro_rules! m {\n  ($module:ident) => { use $crate::core::{ecs::World, $module}; };\n}\n",
      ],
      "src/core/ui/widgets/common.rs:2: a module's name built by a macro",
    );
  }

  #[test]
  fn a_test_only_match_arm_with_a_block_hides_only_itself() {
    let source = "fn f(u: U) -> u8 {\n  \
                  match u {\n    \
                  #[cfg(test)]\n    \
                  U::Mock => {\n      \
                  crate::core::engine::mock()\n    \
                  }\n    \
                  U::Real => crate::core::graphics::real(),\n    \
                  #[cfg(test)]\n    \
                  U::Probe => { crate::core::scene::probe() },\n    \
                  U::Last => crate::core::render::last(),\n  \
                  }\n\
                  }\n\
                  use crate::core::asset::After;\n";
    assert_eq!(
      named("src/core/time.rs", source),
      pairs(&[("graphics", 7), ("render", 10), ("asset", 13)])
    );
  }

  #[test]
  fn a_comparison_in_a_test_only_field_hides_only_that_field() {
    let source = "fn f(a: u8, b: u8) -> S {\n  \
                  S {\n    \
                  #[cfg(test)]\n    \
                  less: a < b,\n    \
                  kept: crate::core::graphics::Image::new(),\n    \
                  #[cfg(test)]\n    \
                  shifted: a << 2,\n    \
                  also: crate::core::render::Filter::Linear,\n    \
                  #[cfg(test)]\n    \
                  most: a <= b,\n    \
                  last: crate::core::audio::Voice::new(),\n  \
                  }\n\
                  }\n\
                  use crate::core::asset::After;\n";
    assert_eq!(
      named("src/core/time.rs", source),
      pairs(&[("graphics", 5), ("render", 8), ("audio", 11), ("asset", 14)])
    );
  }

  #[test]
  #[should_panic(expected = "src/core/time.rs:2: `crate::tooling`")]
  fn the_engine_s_tooling_named_in_code_that_ships_is_a_failure() {
    named(
      "src/core/time.rs",
      "\nuse crate::tooling::register_engine_messages;\n",
    );
  }

  #[test]
  fn a_core_path_inside_a_group_from_the_crate_s_root_is_seen() {
    assert_eq!(
      named(
        "src/core/time.rs",
        "use crate::{core::ui::Color, logging::Level, warn};\nuse crate::{\n  core::{ecs::World, render},\n};\n"
      ),
      pairs(&[("logging", 1), ("ui", 1), ("ecs", 3), ("render", 3)])
    );
  }

  #[test]
  fn a_super_chain_to_the_crate_s_root_is_read_from_there() {
    assert_eq!(
      named(
        "src/core/text/layout.rs",
        "use super::super::super::core::ui::Color;\nsuper::super::super::warn!(\"x\");\n"
      ),
      pairs(&[("ui", 1), ("logging", 2)])
    );
  }
}
