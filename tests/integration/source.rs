//! Reading the repository's source, for the tests that hold rules about it.
//!
//! One scanner splits Rust source into tokens, comments and literals, with
//! one set of rules for where each ends; `tokens` and `without_literals` are
//! two views of what it finds.

use std::path::Path;

/// One token of Rust source, with the line it starts on
pub struct Token {
  pub text: String,
  pub line: usize,
}

/// The tokens of `source`: identifiers, `::` and single punctuation, with
/// comments, string, byte-string, raw-string and character literals left out
///
/// A lifetime or label is one token with its quote (`'a`), and a raw
/// identifier one token as written (`r#type`).
pub fn tokens(source: &str) -> Vec<Token> {
  tokens_keeping(source, false)
}

/// The tokens of `source` as `tokens` gives them, and each string,
/// byte-string, raw-string and character literal as one token more, written
/// as in the source, prefix and quotes included
pub fn tokens_and_literals(source: &str) -> Vec<Token> {
  tokens_keeping(source, true)
}

fn tokens_keeping(source: &str, literals: bool) -> Vec<Token> {
  let chars: Vec<char> = source.chars().collect();
  let mut tokens = Vec::new();
  let mut line = 1;
  let mut counted = 0;
  for piece in scan(&chars) {
    if piece.kind == Kind::Token || (literals && piece.kind == Kind::Literal) {
      line += chars[counted..piece.start]
        .iter()
        .filter(|&&c| c == '\n')
        .count();
      counted = piece.start;
      tokens.push(Token {
        text: chars[piece.start..piece.end].iter().collect(),
        line,
      });
    }
  }
  tokens
}

/// `source` with its string and character literals blanked, prefix and quotes
/// included, comments and line breaks kept, so a line number means what it did
pub fn without_literals(source: &str) -> String {
  let chars: Vec<char> = source.chars().collect();
  let mut out = String::with_capacity(source.len());
  for piece in scan(&chars) {
    let text = &chars[piece.start..piece.end];
    if piece.kind == Kind::Literal {
      out.extend(text.iter().map(|&c| if c == '\n' { '\n' } else { ' ' }));
    } else {
      out.extend(text);
    }
  }
  out
}

/// A file of the repository, by its path from the root
pub fn repo_file(path: &str) -> String {
  let full = Path::new(env!("CARGO_MANIFEST_DIR")).join(path);
  std::fs::read_to_string(&full).unwrap_or_else(|e| panic!("reading {}: {e}", full.display()))
}

/// The folders of build output and saved data, which a walk of the
/// repository's games, crates and tests leaves out; under `src/core` a module
/// could have one of these names, so a walk there skips nothing
pub const BUILD_AND_SAVED: [&str; 3] = ["target", "dist", "data"];

/// Every file under `folder` (from the root) whose name ends in one of `endings`,
/// as paths from the root with `/` on every platform; folders with a name in
/// `skipped` are not entered
pub fn files_under(folder: &str, endings: &[&str], skipped: &[&str]) -> Vec<String> {
  let root = Path::new(env!("CARGO_MANIFEST_DIR"));
  let mut files = Vec::new();
  walk(root, &root.join(folder), endings, skipped, &mut files);
  files.sort();
  files
}

fn walk(root: &Path, dir: &Path, endings: &[&str], skipped: &[&str], out: &mut Vec<String>) {
  let entries = std::fs::read_dir(dir).unwrap_or_else(|e| panic!("reading {}: {e}", dir.display()));
  for entry in entries {
    let path = entry.expect("a directory entry").path();
    let name = path
      .file_name()
      .map(|n| n.to_string_lossy().into_owned())
      .unwrap_or_default();
    if path.is_dir() {
      if !skipped.contains(&name.as_str()) {
        walk(root, &path, endings, skipped, out);
      }
    } else if endings.iter().any(|ending| name.ends_with(ending)) {
      let relative = path
        .strip_prefix(root)
        .expect("a file under the repository");
      out.push(relative.to_string_lossy().replace('\\', "/"));
    }
  }
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
  /// An identifier, a lifetime, `::` or one punctuation character
  Token,
  /// Whitespace
  Space,
  /// A line or block comment
  Comment,
  /// A string, byte-string, raw-string or character literal, prefix and quotes
  /// included
  Literal,
}

/// A run of the source's characters, `start..end`, that is one thing
struct Piece {
  kind: Kind,
  start: usize,
  end: usize,
}

/// Splits `chars` into pieces covering all of it, in order
fn scan(chars: &[char]) -> Vec<Piece> {
  let mut pieces = Vec::new();
  let mut i = 0;
  while i < chars.len() {
    let (kind, end) = piece_at(chars, i);
    pieces.push(Piece {
      kind,
      start: i,
      end,
    });
    i = end;
  }
  pieces
}

fn is_identifier(c: char) -> bool {
  c.is_alphanumeric() || c == '_'
}

/// What starts at `i` and where it ends
fn piece_at(chars: &[char], i: usize) -> (Kind, usize) {
  let at = |j: usize| chars.get(j).copied();
  let c = chars[i];
  if c.is_whitespace() {
    return (Kind::Space, i + 1);
  }
  if c == '/' && at(i + 1) == Some('/') {
    let end = (i..chars.len())
      .find(|&j| chars[j] == '\n')
      .unwrap_or(chars.len());
    return (Kind::Comment, end);
  }
  if c == '/' && at(i + 1) == Some('*') {
    return (Kind::Comment, block_comment_end(chars, i));
  }
  if c == '"' {
    return (Kind::Literal, string_end(chars, i));
  }
  if c == '\'' {
    return quote_at(chars, i);
  }
  if is_identifier(c) {
    let mut end = i;
    while at(end).is_some_and(is_identifier) {
      end += 1;
    }
    let word: String = chars[i..end].iter().collect();
    match (word.as_str(), at(end)) {
      ("r" | "br", Some('"' | '#')) => {
        if let Some(raw_end) = raw_string_end(chars, end) {
          return (Kind::Literal, raw_end);
        }
        // `r#name`: a raw identifier
        if word == "r" && at(end + 1).is_some_and(is_identifier) {
          let mut name_end = end + 1;
          while at(name_end).is_some_and(is_identifier) {
            name_end += 1;
          }
          return (Kind::Token, name_end);
        }
      }
      ("b", Some('"')) => return (Kind::Literal, string_end(chars, end)),
      ("b", Some('\'')) => {
        if let (Kind::Literal, literal_end) = quote_at(chars, end) {
          return (Kind::Literal, literal_end);
        }
      }
      _ => {}
    }
    return (Kind::Token, end);
  }
  if c == ':' && at(i + 1) == Some(':') {
    return (Kind::Token, i + 2);
  }
  (Kind::Token, i + 1)
}

/// The end of a block comment opening at `i`, comments nested in it included
fn block_comment_end(chars: &[char], i: usize) -> usize {
  let mut depth = 0usize;
  let mut j = i;
  while j < chars.len() {
    if chars[j] == '/' && chars.get(j + 1) == Some(&'*') {
      depth += 1;
      j += 2;
    } else if chars[j] == '*' && chars.get(j + 1) == Some(&'/') {
      depth -= 1;
      j += 2;
      if depth == 0 {
        return j;
      }
    } else {
      j += 1;
    }
  }
  chars.len()
}

/// The end of a string whose opening quote is at `i`: it closes at the first
/// quote that no backslash escapes, and ends past that quote
fn string_end(chars: &[char], i: usize) -> usize {
  let mut j = i + 1;
  while j < chars.len() && chars[j] != '"' {
    j += if chars[j] == '\\' { 2 } else { 1 };
  }
  (j + 1).min(chars.len())
}

/// Where a raw string whose `#`s or opening quote start at `i` ends (`"..."`
/// or `#"..."#` after the `r` or `br`), or `None` if none starts there
fn raw_string_end(chars: &[char], i: usize) -> Option<usize> {
  let mut j = i;
  let mut hashes = 0;
  while chars.get(j) == Some(&'#') {
    hashes += 1;
    j += 1;
  }
  if chars.get(j) != Some(&'"') {
    return None;
  }
  j += 1;
  while j < chars.len() {
    if chars[j] == '"' && (1..=hashes).all(|h| chars.get(j + h) == Some(&'#')) {
      return Some(j + 1 + hashes);
    }
    j += 1;
  }
  Some(chars.len())
}

/// A character literal (`'a'`, `'\''`, `'\u{..}'`) or a lifetime (`'a`) at the
/// quote at `i`
fn quote_at(chars: &[char], i: usize) -> (Kind, usize) {
  let at = |j: usize| chars.get(j).copied();
  if at(i + 1) == Some('\\') {
    // Past the quote, the backslash and the character it escapes
    let end = (i + 3..chars.len())
      .find(|&j| chars[j] == '\'')
      .map_or(chars.len(), |j| j + 1);
    return (Kind::Literal, end);
  }
  if at(i + 2) == Some('\'') {
    return (Kind::Literal, i + 3);
  }
  let mut end = i + 1;
  while at(end).is_some_and(is_identifier) {
    end += 1;
  }
  (Kind::Token, end)
}

mod tests {
  use super::*;

  const BEFORE: &str = "let a = ";
  const AFTER: &str = " ; after_it;";

  /// Asserts `skipped`, written between `BEFORE` and `after`, is read as one
  /// literal (`blanked`) or comment: nothing inside it is a token, the code
  /// after it is tokenised on the line it is on, and `without_literals` blanks
  /// a literal (line breaks kept) and keeps a comment as written
  fn assert_skipped(skipped: &str, after: &str, blanked: bool) {
    let source = format!("{BEFORE}{skipped}{after}");
    let read = tokens(&source);
    let texts: Vec<&str> = read.iter().map(|t| t.text.as_str()).collect();
    assert_eq!(
      texts,
      ["let", "a", "=", ";", "after_it", ";"],
      "the tokens of {source:?}"
    );
    let at = source.find("after_it").expect("the code after");
    let line = 1 + source[..at].matches('\n').count();
    assert_eq!(read[4].line, line, "the line of the code after {skipped:?}");
    let expected = if blanked {
      let blank: String = skipped
        .chars()
        .map(|c| if c == '\n' { '\n' } else { ' ' })
        .collect();
      format!("{BEFORE}{blank}{after}")
    } else {
      source.clone()
    };
    assert_eq!(
      without_literals(&source),
      expected,
      "{source:?} without its literals"
    );
  }

  fn assert_literal(literal: &str) {
    assert_skipped(literal, AFTER, true);
  }

  #[test]
  fn a_line_comment_ends_at_the_line_break() {
    assert_skipped(
      "// a \"quote, a 'tick and r#\" start nothing",
      "\n; after_it;",
      false,
    );
  }

  #[test]
  fn a_block_comment_ends_at_its_close() {
    assert_skipped("/* a \"quote\n and a 'tick */", AFTER, false);
  }

  #[test]
  fn a_nested_block_comment_holding_a_quote_ends_at_its_own_close() {
    assert_skipped(
      "/* outer /* inner \" */ still ' the comment */",
      AFTER,
      false,
    );
  }

  #[test]
  fn a_string_ends_at_its_first_unescaped_quote() {
    assert_literal(r#""an \" escaped quote and a \\""#);
    assert_literal("\"over\ntwo lines\"");
  }

  #[test]
  fn a_byte_string_ends_where_a_string_does() {
    assert_literal(r#"b"\"""#);
    assert_literal(r#"b"a \\""#);
  }

  #[test]
  fn a_raw_string_ends_at_its_first_quote_escapes_or_not() {
    assert_literal(r#"r"a\""#);
    assert_literal("r\"over\ntwo lines\"");
  }

  #[test]
  fn a_raw_string_with_hashes_ends_at_a_quote_with_as_many() {
    assert_literal(r###"r#"a "quoted" word"#"###);
    assert_literal(r###"r##"a "# inside"##"###);
  }

  #[test]
  fn a_raw_byte_string_ends_at_its_first_quote() {
    assert_literal(r#"br"a\""#);
    assert_literal(r###"br#"a "quoted" word"#"###);
  }

  #[test]
  fn a_character_literal_ends_after_its_character() {
    for literal in [
      "'a'",
      "'\"'",
      r"'\''",
      r"'\\'",
      r"'\n'",
      r"'\u{1F600}'",
      "'é'",
    ] {
      assert_literal(literal);
    }
  }

  #[test]
  fn a_byte_character_ends_after_its_character() {
    assert_literal("b'a'");
    assert_literal(r"b'\''");
  }

  #[test]
  fn a_lifetime_is_one_token_and_no_literal() {
    let source = "fn f<'a>(x: &'a str) -> char { 'outer: loop {} }";
    let texts: Vec<String> = tokens(source).into_iter().map(|t| t.text).collect();
    assert_eq!(
      texts,
      [
        "fn", "f", "<", "'a", ">", "(", "x", ":", "&", "'a", "str", ")", "-", ">", "char", "{",
        "'outer", ":", "loop", "{", "}", "}"
      ]
    );
    assert_eq!(without_literals(source), source);
  }

  #[test]
  fn static_anonymous_and_mutable_lifetimes_are_one_token_each() {
    let source = "impl<'a> T<'a> { fn f(x: &'a mut u8, y: &'static str, z: Ref<'_>) {} }";
    let texts: Vec<String> = tokens(source).into_iter().map(|t| t.text).collect();
    assert_eq!(
      texts,
      [
        "impl", "<", "'a", ">", "T", "<", "'a", ">", "{", "fn", "f", "(", "x", ":", "&", "'a",
        "mut", "u8", ",", "y", ":", "&", "'static", "str", ",", "z", ":", "Ref", "<", "'_", ">",
        ")", "{", "}", "}"
      ]
    );
    assert_eq!(without_literals(source), source);
  }

  #[test]
  fn doc_comments_are_comments() {
    assert_skipped("/// a \"quote and a 'tick", "\n; after_it;", false);
    assert_skipped("//! a \"quote and a 'tick", "\n; after_it;", false);
    assert_skipped("/** a \"quote\n and a 'tick */", AFTER, false);
  }

  #[test]
  fn a_lifetime_and_then_a_character_literal_on_one_line_are_each_read() {
    let source = "fn f<'a>(x: &'a u8) -> char { '\"' } after_it";
    let texts: Vec<String> = tokens(source).into_iter().map(|t| t.text).collect();
    assert_eq!(texts.iter().filter(|t| *t == "'a").count(), 2, "{texts:?}");
    assert_eq!(
      texts.last().map(String::as_str),
      Some("after_it"),
      "{texts:?}"
    );
    assert_eq!(
      without_literals(source),
      "fn f<'a>(x: &'a u8) -> char {     } after_it"
    );
  }

  #[test]
  fn a_raw_identifier_is_one_identifier() {
    let source = "let r#type = 1; r#match\nafter_it";
    let texts: Vec<String> = tokens(source).into_iter().map(|t| t.text).collect();
    assert_eq!(
      texts,
      ["let", "r#type", "=", "1", ";", "r#match", "after_it"]
    );
    assert_eq!(without_literals(source), source);
  }

  /// The cases the surface's scanners once got wrong: a byte string's escape,
  /// and an escaped quote in a character literal next to a quote in another
  #[test]
  fn the_code_after_a_byte_string_or_escaped_quote_is_still_code() {
    for source in [
      "let a = b\"\\\"\";\nuse after::it;\nlet s = \"\";",
      "let q = ['\\'','\"'];\nuse after::it;\nlet s = \"\";",
    ] {
      let blanked = without_literals(source);
      assert!(
        blanked
          .lines()
          .nth(1)
          .is_some_and(|line| line.contains("after::it")),
        "the code after the literal was blanked: {source:?} became {blanked:?}"
      );
      assert!(
        tokens(source)
          .iter()
          .any(|t| t.text == "after" && t.line == 2),
        "the code after the literal was lost: {source:?}"
      );
    }
  }

  #[test]
  fn tokens_are_identifiers_paths_and_punctuation_with_their_lines() {
    let read: Vec<(String, usize)> = tokens("pub use a::{b, c};\n\nfn d() {}")
      .into_iter()
      .map(|t| (t.text, t.line))
      .collect();
    let expected = [
      ("pub", 1),
      ("use", 1),
      ("a", 1),
      ("::", 1),
      ("{", 1),
      ("b", 1),
      (",", 1),
      ("c", 1),
      ("}", 1),
      (";", 1),
      ("fn", 3),
      ("d", 3),
      ("(", 3),
      (")", 3),
      ("{", 3),
      ("}", 3),
    ]
    .map(|(text, line)| (text.to_string(), line));
    assert_eq!(read, expected);
  }

  #[test]
  fn files_under_a_folder_are_paths_from_the_root() {
    let files = files_under("tests/integration", &[".rs"], &[]);
    assert!(
      files.iter().any(|f| f == "tests/integration/source.rs"),
      "{files:?}"
    );
    assert!(
      files
        .iter()
        .all(|f| f.starts_with("tests/integration/") && f.ends_with(".rs"))
    );
    let crates = files_under("crates", &[".toml"], &BUILD_AND_SAVED);
    assert!(!crates.is_empty());
    assert!(crates.iter().all(|f| !f.contains("/target/")), "{crates:?}");
  }
}
