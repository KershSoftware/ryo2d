//! Shared shell for the Ryo2D feature demos.
//!
//! Every demo gets the same controls (`[ ]` pages, arrows for settings, `R`
//! reset, `H` help, `Esc` quit), the same layout and a settings panel. See
//! `examples/demos/AGENTS.md`.

mod chrome;
mod controls;
mod demo;
mod page;
mod scene;
mod settings;
mod start;

pub use chrome::{content_area, settings_panel_height};
pub use controls::Control;
pub use demo::Demo;
pub use page::DemoPage;
pub use scene::page_command;
pub use settings::Settings;

use ryo2d::prelude::Color;

/// The demos' accent colour for what is current, changed or loading
pub const GOLD: Color = Color::rgb(255, 200, 50);

/// Everything a demo needs: ryo2d's prelude plus the kit
pub mod prelude {
  pub use crate::{
    Control, Demo, DemoPage, GOLD, Settings, content_area, page_command, settings_panel_height,
  };
  pub use ryo2d::prelude::*;
}
