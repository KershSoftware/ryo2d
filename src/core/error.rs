//! [`ErrorReport`], to print any error with its causes.
//!
//! Each error lives beside what it describes: the engine's own,
//! `engine::EngineError`, with the engine; `config::ProjectError` (a
//! Ryo.toml that could not be used), `graphics::GpuError`,
//! `graphics::ImageError`, `capture::CaptureError`,
//! `testing::HeadlessError`, `ui::ThemeError`, and the registry's
//! `asset::AssetError` for assets (audio among them) that do not load.
//! Each keeps the error that caused it as its `source`.

/// Prints an error with its causes, for a log line or a message the player
/// reads. `Display` gives only the error's own message; the reason is
/// usually in its causes. The message and each cause are joined with
/// `": "`; a cause whose own text runs over several lines keeps them (a
/// `Ryo.toml` parse error's cause is the TOML parser's message with a
/// snippet of the file).
///
/// ```
/// use ryo2d::prelude::*;
///
/// let error = AssetError::decode(&AssetPath::parse("a.ron")?, "bad syntax");
/// assert_eq!(error.report(), "could not load \"a.ron\": bad syntax");
/// # Ok::<(), AssetError>(())
/// ```
pub trait ErrorReport {
  /// The error's message and each cause's, joined with ": "
  fn report(&self) -> String;
}

impl<E: std::error::Error + ?Sized> ErrorReport for E {
  fn report(&self) -> String {
    let mut text = self.to_string();
    let mut cause = self.source();
    while let Some(error) = cause {
      text.push_str(": ");
      text.push_str(&error.to_string());
      cause = error.source();
    }
    text
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[derive(Debug, thiserror::Error)]
  #[error("outer")]
  struct Outer(#[source] Inner);
  #[derive(Debug, thiserror::Error)]
  #[error("inner")]
  struct Inner(#[source] std::io::Error);

  fn nested(text: &'static str) -> Outer {
    Outer(Inner(std::io::Error::other(text)))
  }

  #[test]
  fn a_report_joins_an_error_and_its_causes() {
    assert_eq!(nested("innermost").report(), "outer: inner: innermost");
  }

  #[test]
  fn an_error_with_no_cause_reports_its_own_text() {
    assert_eq!(std::io::Error::other("alone").report(), "alone");
  }

  #[test]
  fn a_report_reads_through_a_box_and_an_arc() {
    let boxed: Box<dyn std::error::Error + Send + Sync> = Box::new(nested("x"));
    assert_eq!(boxed.report(), "outer: inner: x");
    assert_eq!(std::sync::Arc::new(nested("x")).report(), "outer: inner: x");
  }
}
