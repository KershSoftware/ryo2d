//! Core engine modules

// The groups below are by subject, not by layer: the layers, and which
// modules each may name, are in this folder's module notes (Layers)

// The ECS, errors, hashing, messages, scene scopes and shared types
pub mod ecs;
pub mod error;
pub(crate) mod hash;
pub mod messages;
pub(crate) mod scene_scope;
pub mod types;

// Core systems
pub mod asset;
pub mod audio;
pub(crate) mod clipboard;
pub mod cursor;
pub mod input;
pub(crate) mod input_script;
#[cfg(all(feature = "network", not(target_arch = "wasm32")))]
pub mod network;

// Graphics & rendering
pub mod graphics;
pub mod lighting;
pub mod particles;
pub mod render;
pub mod shaders;
pub mod skeleton;
pub mod text;
pub mod tilemap;
pub mod trail;
pub mod ui;
pub mod window;

// Physics
pub mod physics;

// Gameplay on top of physics
pub mod gameplay;

// Navigation & Pathfinding
pub mod navigation;

// State Machines
pub mod state_machine;

// Configuration & persistence
pub mod config;
pub mod diagnostics;
pub mod saves;
pub mod settings;

// Profiling instrumentation
pub mod profiler;

// Development tools - logging, dev windows, and console
pub mod capture;
pub mod console;
pub mod logging;
#[cfg(all(dev_tools, not(target_arch = "wasm32")))]
pub mod windows;

// Frame structure, clocks and test support
pub mod schedule;
pub mod systems;
#[cfg(not(target_arch = "wasm32"))]
pub mod testing;
pub mod time;

// Engine orchestration
pub mod engine;
pub mod scene;

#[cfg(test)]
mod tests {
  /// One `cfg` switches networking off because nothing else in the engine names it
  #[test]
  fn networking_is_named_only_in_its_module_the_module_list_and_the_prelude() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let allowed = [root.join("core/mod.rs"), root.join("lib.rs")];
    let names = [
      "core::network",
      "renet::",
      "renet_netcode",
      "matchbox_socket",
    ];
    let mut offenders = Vec::new();
    let mut stack = vec![root.clone()];
    let mut scanned = 0;
    while let Some(dir) = stack.pop() {
      for entry in std::fs::read_dir(&dir).unwrap().flatten() {
        let path = entry.path();
        if path.is_dir() {
          if path != root.join("core/network") {
            stack.push(path);
          }
        } else if path.extension().is_some_and(|e| e == "rs") && !allowed.contains(&path) {
          scanned += 1;
          let source = std::fs::read_to_string(&path).unwrap();
          for (number, line) in source.lines().enumerate() {
            let code = line.trim_start();
            if !code.starts_with("//")
              && (names.iter().any(|name| code.contains(name)) || names_the_module(code))
            {
              offenders.push(format!("{}:{}", path.display(), number + 1));
            }
          }
        }
      }
    }
    assert!(
      scanned > 20,
      "scanned only {scanned} files; is the root right?"
    );
    assert!(
      offenders.is_empty(),
      "networking named outside its module: {offenders:#?}"
    );
  }

  /// Whether a line names the module `network` in a path, however it is
  /// reached: `super::network::X`, `crate::core::{network, ..}`, or a line of a
  /// group split over lines (`network::X,`)
  fn names_the_module(code: &str) -> bool {
    let is_word = |c: char| c.is_alphanumeric() || c == '_';
    code.match_indices("network").any(|(at, word)| {
      let before = &code[..at];
      let rest = &code[at + word.len()..];
      let after = rest.trim_start();
      let whole = !before.ends_with(is_word) && !rest.starts_with(is_word);
      whole
        && (before.trim_end().ends_with("::")
          || before.trim_end().ends_with('{')
          || ["::", ",", "}", ";"]
            .iter()
            .any(|next| after.starts_with(next)))
    })
  }

  #[test]
  fn a_path_through_the_networking_module_is_seen_however_it_is_written() {
    for named in [
      "use super::network::NetworkClient;",
      "use crate::core::{audio, network};",
      "use crate::core::{network, audio};",
      "use crate::core::{network::rpc::Rpc, audio};",
      "  network::NetworkClient,",
      "let client = super::super::network::NetworkClient::new();",
    ] {
      assert!(names_the_module(named), "not seen: {named}");
    }
    for unnamed in [
      "let networked = true;",
      "info!(\"the network is down\");",
      "fn network_time() {}",
    ] {
      assert!(!names_the_module(unnamed), "seen: {unnamed}");
    }
  }
}
