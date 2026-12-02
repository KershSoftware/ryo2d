//! Core engine modules

// Foundation
pub mod ecs;
pub mod error;
pub(crate) mod hash;
pub mod messages;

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
            if !code.starts_with("//") && names.iter().any(|name| code.contains(name)) {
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
}
