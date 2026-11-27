//! Theme files: RON in (read by the registry's `ThemeLoader`) and out

use std::path::{Path, PathBuf};

use ron::extensions::Extensions;

use super::Theme;

/// Why a theme could not be written
#[derive(Debug, thiserror::Error)]
pub enum ThemeError {
  /// The file could not be written
  #[error("could not write {}", path.display())]
  Io {
    /// The file that could not be written
    path: PathBuf,
    /// Why it could not be written
    #[source]
    source: std::io::Error,
  },
  /// The theme could not be turned into text
  #[error("the theme could not be written as RON")]
  Serialize(#[source] ron::Error),
}

impl Theme {
  /// Read a theme file's RON `text`. It is merged over the dark theme map by
  /// map (a struct, or the variants and skins), so it states only what it
  /// changes; a list or an option replaces whole, and an option can be
  /// written without `Some(..)`. A variant's `base`, a text role's `font`
  /// and a skin's `filter` are strings with the variant's name (`"Button"`,
  /// `"Pixel"`, `"Nearest"`); an unknown name is an error naming the type
  /// and the name. Skins are not given their images here
  pub(crate) fn parse(text: &str) -> Result<Theme, String> {
    // The file is read as plain data and merged over the dark theme's, map
    // by map, so it states only what it changes
    let changes: serde_json::Value = ron::Options::default()
      .with_default_extension(Extensions::IMPLICIT_SOME)
      .from_str(text)
      .map_err(|e| e.to_string())?;
    let mut merged = serde_json::to_value(Theme::dark()).map_err(|e| e.to_string())?;
    merge(&mut merged, changes);
    serde_json::from_value(merged).map_err(|e| e.to_string())
  }

  /// Save the theme to the RON file `path`, which the registry loads back
  /// when it is named `.theme.ron`.
  ///
  /// # Errors
  /// The theme cannot be written as RON, or the file cannot be written.
  pub fn save(&self, path: impl AsRef<Path>) -> Result<(), ThemeError> {
    let path = path.as_ref();
    let text = ron::ser::to_string_pretty(self, ron::ser::PrettyConfig::default())
      .map_err(ThemeError::Serialize)?;
    std::fs::write(path, text).map_err(|source| ThemeError::Io {
      path: path.to_path_buf(),
      source,
    })
  }
}

/// Lay `changes` over `base`: maps merge key by key, anything else replaces
fn merge(base: &mut serde_json::Value, changes: serde_json::Value) {
  match (base, changes) {
    (serde_json::Value::Object(base), serde_json::Value::Object(changes)) => {
      for (key, change) in changes {
        match base.get_mut(&key) {
          Some(slot) => merge(slot, change),
          None => {
            base.insert(key, change);
          }
        }
      }
    }
    (slot, change) => *slot = change,
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn a_theme_that_cannot_be_written_keeps_the_io_error() {
    // A file where a folder should be: no platform can write under it
    let file = tempfile::NamedTempFile::new().expect("a temporary file");
    let error = Theme::dark()
      .save(file.path().join("a.theme.ron"))
      .expect_err("writing under a file fails");
    assert!(matches!(error, ThemeError::Io { .. }), "{error:?}");
    assert!(std::error::Error::source(&error).is_some());
  }
}
