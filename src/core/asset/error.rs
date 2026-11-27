use std::sync::Arc;

use super::AssetPath;
use crate::core::error::ErrorReport;

/// Why an asset did not load. Each error names the asset's path and keeps
/// what caused it as its `source()`
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum AssetError {
  /// The source has no file at the path
  #[error("no asset at \"{path}\"")]
  NotFound {
    /// The asset's path
    path: AssetPath,
  },
  /// The file is there but could not be read
  #[error("could not read \"{path}\"")]
  Io {
    /// The asset's path
    path: AssetPath,
    /// What the read failed with
    #[source]
    source: std::io::Error,
  },
  /// The loader could not make the asset from the file's bytes
  #[error("could not load \"{path}\"")]
  Decode {
    /// The asset's path
    path: AssetPath,
    /// What the loader failed with
    #[source]
    source: Box<dyn std::error::Error + Send + Sync>,
  },
  /// No registered loader takes the path's extension and makes the asked-for type
  #[error("no loader for \"{path}\" (extension \"{extension}\")")]
  NoLoader {
    /// The asset's path
    path: AssetPath,
    /// The path's longest extension, without the leading dot
    extension: String,
  },
  /// A dependency the loader asked for did not load
  #[error("\"{path}\" needs \"{dependency}\", which did not load")]
  Dependency {
    /// The asset's path
    path: AssetPath,
    /// The dependency's path
    dependency: AssetPath,
    /// Why the dependency did not load
    #[source]
    error: Arc<AssetError>,
  },
  /// Loading the asset needs the asset itself, through its dependencies
  #[error("\"{path}\" imports itself: {chain}")]
  Cycle {
    /// The asset that imports itself
    path: AssetPath,
    /// The imports from it back to it: `a.ui.ron → b.ui.ron → a.ui.ron`
    chain: String,
  },
  /// The path is absolute, leaves the asset root or names nothing
  #[error("\"{path}\" is not an asset path: {reason}")]
  InvalidPath {
    /// The path as given
    path: String,
    /// What is wrong with it
    reason: &'static str,
  },
}

impl AssetError {
  /// A `Decode` error from any error type
  pub fn decode(
    path: &AssetPath,
    error: impl Into<Box<dyn std::error::Error + Send + Sync>>,
  ) -> AssetError {
    AssetError::Decode {
      path: path.clone(),
      source: error.into(),
    }
  }

  /// A `Decode` error caused by another error, such as a dependency that
  /// did not load: `context` says where the file named it, and the cause
  /// stays the error's source, so [`AssetError::missing`] finds a file the
  /// cause did not find. Its report is `could not load "<path>": <context>:
  /// <the cause's report>`
  ///
  /// ```
  /// use ryo2d::prelude::*;
  ///
  /// let sound = AssetPath::parse("sfx/jump.sound.ron")?;
  /// let clip = AssetPath::parse("sfx/jump.wav")?;
  /// let error = AssetError::decode_caused(
  ///   &sound,
  ///   "the clip \"sfx/jump.wav\"",
  ///   AssetError::NotFound { path: clip.clone() },
  /// );
  /// assert_eq!(
  ///   error.report(),
  ///   "could not load \"sfx/jump.sound.ron\": the clip \"sfx/jump.wav\": no asset at \"sfx/jump.wav\""
  /// );
  /// assert_eq!(error.missing(), Some(&clip));
  /// # Ok::<(), AssetError>(())
  /// ```
  pub fn decode_caused(
    path: &AssetPath,
    context: impl Into<String>,
    cause: impl std::error::Error + Send + Sync + 'static,
  ) -> AssetError {
    AssetError::Decode {
      path: path.clone(),
      source: Box::new(Caused {
        context: context.into(),
        cause: Box::new(cause),
      }),
    }
  }

  /// The path of the file that was not found: this error's, or one of its
  /// causes' (a dependency that is not there, a file a loader read). `None`
  /// when nothing was missing
  ///
  /// ```
  /// use ryo2d::prelude::*;
  ///
  /// let sound = AssetPath::parse("sfx/jump.sound.ron")?;
  /// let error = AssetError::decode(&sound, "bad syntax");
  /// assert_eq!(error.missing(), None);
  /// # Ok::<(), AssetError>(())
  /// ```
  pub fn missing(&self) -> Option<&AssetPath> {
    let mut error: Option<&(dyn std::error::Error + 'static)> = Some(self);
    while let Some(current) = error {
      let asset = current
        .downcast_ref::<AssetError>()
        .or_else(|| current.downcast_ref::<Arc<AssetError>>().map(|a| &**a));
      if let Some(AssetError::NotFound { path }) = asset {
        return Some(path);
      }
      error = current.source();
    }
    None
  }

  /// The error and every cause under it on one line, each after a colon:
  /// what the engine's warnings print. `Display` gives only the first part
  /// (`could not load "level.ron"`), and the reason is in the causes
  ///
  /// ```
  /// use ryo2d::prelude::*;
  ///
  /// let path = AssetPath::parse("levels/one.level")?;
  /// let error = AssetError::decode(&path, "no name on the first line");
  /// assert_eq!(error.to_string(), "could not load \"levels/one.level\"");
  /// assert_eq!(
  ///   error.report(),
  ///   "could not load \"levels/one.level\": no name on the first line"
  /// );
  /// # Ok::<(), AssetError>(())
  /// ```
  pub fn report(&self) -> String {
    ErrorReport::report(self)
  }
}

/// What `AssetError::decode_caused` keeps: where the file named the cause,
/// shown as the message, and the cause as its source
#[derive(Debug)]
struct Caused {
  context: String,
  cause: Box<dyn std::error::Error + Send + Sync>,
}

impl std::fmt::Display for Caused {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    f.write_str(&self.context)
  }
}

impl std::error::Error for Caused {
  fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
    Some(&*self.cause)
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  fn path(text: &str) -> AssetPath {
    match AssetPath::parse(text) {
      Ok(path) => path,
      Err(error) => panic!("a valid path: {}", error.report()),
    }
  }

  #[test]
  fn a_caused_decode_error_reports_context_then_cause() {
    let (file, clip) = (path("a.sound.ron"), path("missing.ogg"));
    let cause = Arc::new(AssetError::NotFound { path: clip.clone() });
    let error = AssetError::decode_caused(&file, "line 3, the clip", cause);
    assert!(
      error
        .report()
        .starts_with("could not load \"a.sound.ron\": line 3, the clip: "),
      "{}",
      error.report()
    );
    assert_eq!(error.missing(), Some(&clip));
  }

  #[test]
  fn an_error_with_nothing_missing_names_no_file() {
    assert_eq!(
      AssetError::decode(&path("a.txt"), "bad byte").missing(),
      None
    );
  }

  #[test]
  fn a_report_follows_the_sources() {
    let path = AssetPath::parse("a.txt").map_err(|e| e.to_string());
    let Ok(path) = path else {
      panic!("a valid path: {path:?}");
    };
    let inner = Arc::new(AssetError::decode(&path, "bad byte"));
    let outer = AssetError::Dependency {
      path: path.clone(),
      dependency: path,
      error: inner,
    };
    assert_eq!(
      outer.report(),
      "\"a.txt\" needs \"a.txt\", which did not load: could not load \"a.txt\": bad byte"
    );
  }
}
