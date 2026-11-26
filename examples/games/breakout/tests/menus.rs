use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use breakout::scenes::{GameScene, PauseScene};
use ryo2d::prelude::*;
use ryo2d::testing::HeadlessEngine;

/// The game under the pause menu, so popping the menu (Resume) comes back
/// here instead of emptying the stack, which would quit too
struct Under {
  pushed: bool,
}

impl Scene for Under {
  fn update(&mut self, _ctx: &mut SceneContext, _dt: f32) -> SceneAction {
    if self.pushed {
      return SceneAction::Continue;
    }
    self.pushed = true;
    SceneAction::Push(Box::new(PauseScene::new(0, 0)))
  }
}

#[test]
fn the_hud_shows_the_score_through_its_bindings() {
  let Some(mut engine) = HeadlessEngine::new_or_skip(
    EngineBuilder::new()
      .resolution(800, 600)
      .start_scene(GameScene::new(0)),
  ) else {
    return;
  };
  engine.step_frames(5).unwrap();
  let world = engine.world_mut();
  let mut labels = world.query::<&UiLabel>();
  let hud: Vec<String> = labels
    .iter(world)
    .map(|label| label.0.clone())
    .filter(|text| text.starts_with("Score:"))
    .collect();
  assert_eq!(hud, ["Score: 0"]);
}

/// What the web build reads its assets from: no folder at all, so every
/// read is `Unsupported`
struct NoFolder;

impl AssetSource for NoFolder {
  fn read(&self, path: &AssetPath) -> Result<Vec<u8>, AssetError> {
    Err(AssetError::Io {
      path: path.clone(),
      source: std::io::ErrorKind::Unsupported.into(),
    })
  }
}

#[test]
fn the_hud_shows_where_there_is_no_folder_to_read_as_on_the_web() {
  let log = ryo2d::testing::capture_log();
  let Some(mut engine) = HeadlessEngine::new_or_skip(
    EngineBuilder::new()
      .resolution(800, 600)
      .asset_source(NoFolder)
      .start_scene(GameScene::new(0)),
  ) else {
    return;
  };
  engine.step_frames(5).unwrap();
  let world = engine.world_mut();
  let mut labels = world.query::<&UiLabel>();
  let hud = labels
    .iter(world)
    .filter(|label| label.0.starts_with("Score:"))
    .count();
  assert_eq!(hud, 1, "the embedded HUD");
  // The web has no files: a read it refuses is no warning, as the embedded
  // copy is used
  let warned: Vec<String> = log
    .warnings_and_errors()
    .into_iter()
    .filter(|message| message.contains("could not read"))
    .collect();
  assert!(warned.is_empty(), "{warned:#?}");
}

#[test]
fn the_pause_menu_is_navigable_by_pad() {
  let Some(mut engine) = HeadlessEngine::new_or_skip(
    EngineBuilder::new()
      .resolution(800, 600)
      .start_scene(Under { pushed: false }),
  ) else {
    return;
  };
  engine.step_frames(3).unwrap();
  // Resume is the default; down twice reaches Quit to Desktop
  for _ in 0..2 {
    engine.tap_pad(GamepadButton::DPadDown);
    engine.step_frames(2).unwrap();
  }
  engine.tap_pad(GamepadButton::South);
  let outcome = engine.step_frames(3).unwrap();
  assert_eq!(outcome, ryo2d::testing::StepOutcome::Quit);
}

/// A game playing a loop on `sfx`, under the pause menu it pushes on its
/// first update
struct LoopUnder {
  sound: Option<Handle<Sound>>,
  pushed: bool,
}

impl Scene for LoopUnder {
  fn on_enter(&mut self, ctx: &mut SceneContext) {
    let clip = AudioClip::from_frames(48_000, &vec![[0.1, 0.1]; 48_000]).unwrap();
    let clip = ctx.assets().add(clip);
    let sound = ctx.assets().add(Sound {
      clips: vec![SoundClip::new(clip)],
      looping: true,
      ..Default::default()
    });
    ctx.audio().play(&sound);
    self.sound = Some(sound);
  }

  fn update(&mut self, _ctx: &mut SceneContext, _dt: f32) -> SceneAction {
    if self.pushed {
      return SceneAction::Continue;
    }
    self.pushed = true;
    SceneAction::Push(Box::new(PauseScene::new(0, 0)))
  }
}

/// The pause menu holds the game's sounds as it freezes the game, with no
/// code of its own for it, and Resume lets them go
#[test]
fn the_pause_menu_holds_the_game_s_sounds() {
  use ryo2d::core::audio::AudioLogKind;
  let Some(mut engine) = HeadlessEngine::new_or_skip(
    EngineBuilder::new()
      .resolution(800, 600)
      .start_scene(LoopUnder {
        sound: None,
        pushed: false,
      }),
  ) else {
    return;
  };
  let held = |engine: &HeadlessEngine, kind: AudioLogKind| {
    engine
      .audio_log()
      .iter()
      .filter(|entry| entry.voice != 0 && entry.bus == "sfx" && entry.kind == kind)
      .count()
  };
  engine.step_frames(3).unwrap();
  assert_eq!(held(&engine, AudioLogKind::Pause), 1, "held under the menu");
  // Resume is the default
  engine.tap_pad(GamepadButton::South);
  engine.step_frames(3).unwrap();
  assert_eq!(held(&engine, AudioLogKind::Resume), 1, "let go as it pops");
}

/// A game under the pause menu, counting its comebacks (Resume) and whether
/// it went (back to the main menu)
struct Watched {
  pushed: bool,
  resumed: Arc<AtomicU32>,
  exited: Arc<AtomicBool>,
}

impl Watched {
  fn new() -> (Self, Arc<AtomicU32>, Arc<AtomicBool>) {
    let resumed = Arc::new(AtomicU32::new(0));
    let exited = Arc::new(AtomicBool::new(false));
    let scene = Watched {
      pushed: false,
      resumed: resumed.clone(),
      exited: exited.clone(),
    };
    (scene, resumed, exited)
  }
}

impl Scene for Watched {
  fn on_resume(&mut self, _ctx: &mut SceneContext, _returned: Option<Box<dyn std::any::Any>>) {
    self.resumed.fetch_add(1, Ordering::SeqCst);
  }

  fn on_exit(&mut self, _ctx: &mut SceneContext) {
    self.exited.store(true, Ordering::SeqCst);
  }

  fn update(&mut self, _ctx: &mut SceneContext, _dt: f32) -> SceneAction {
    if self.pushed {
      return SceneAction::Continue;
    }
    self.pushed = true;
    SceneAction::Push(Box::new(PauseScene::new(0, 0)))
  }
}

/// The pause menu binds the actions it reads, so pushed by a scene other
/// than the game its pad Start resumes and Q goes back to the menu, and no
/// read warns of an unbound action
#[test]
fn the_pause_menu_s_start_and_q_work_when_it_is_pushed_alone() {
  let log = ryo2d::testing::capture_log();
  let engine_under = |scene: Watched| {
    HeadlessEngine::new_or_skip(EngineBuilder::new().resolution(800, 600).start_scene(scene))
  };

  let (scene, resumed, _) = Watched::new();
  let Some(mut engine) = engine_under(scene) else {
    return;
  };
  engine.step_frames(3).unwrap();
  engine.tap_pad(GamepadButton::Start);
  engine.step_frames(3).unwrap();
  assert_eq!(resumed.load(Ordering::SeqCst), 1, "pad Start resumes");

  let (scene, _, exited) = Watched::new();
  let Some(mut engine) = engine_under(scene) else {
    return;
  };
  engine.step_frames(3).unwrap();
  engine.tap_key(KeyCode::KeyQ);
  engine.step_frames(60).unwrap();
  assert!(exited.load(Ordering::SeqCst), "Q goes back to the menu");

  let unbound: Vec<String> = log
    .warnings_and_errors()
    .into_iter()
    .filter(|message| message.contains("was never bound"))
    .collect();
  assert!(unbound.is_empty(), "{unbound:#?}");
}
