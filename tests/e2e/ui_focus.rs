//! Focus across dialogs and scene changes, driven by the pad alone: where a
//! player expects it after a dialog closes, the top scene changes, or both

use std::sync::{Arc, Mutex};

use ryo2d::prelude::*;
use ryo2d::testing::HeadlessEngine;

/// The ids of a menu's two buttons, as last drawn
#[derive(Default)]
struct Ids {
  a: Option<UiId>,
  b: Option<UiId>,
}

/// A menu of A (the default) and B; Back pushes a confirm dialog scene, or a
/// plain scene with a scope of its own
struct Menu {
  ids: Arc<Mutex<Ids>>,
  with_modal: bool,
}

impl Scene for Menu {
  fn ui(&mut self, ui: &mut UiContext, _ctx: &mut SceneContext) -> SceneAction {
    let (mut a, mut b) = (None, None);
    ui.column().focus_scope().anchor(Anchor::Center).show(|ui| {
      a = Some(ui.button("A").default_focus().show().id);
      b = Some(ui.button("B").show().id);
    });
    if let Ok(mut ids) = self.ids.lock() {
      ids.a = a;
      ids.b = b;
    }
    if ui.back() {
      return if self.with_modal {
        SceneAction::Push(Box::new(Confirm))
      } else {
        SceneAction::Push(Box::new(Plain))
      };
    }
    SceneAction::Continue
  }
}

/// A transparent scene showing only a confirm dialog: No (or Back) pops it
struct Confirm;

impl Scene for Confirm {
  fn ui(&mut self, ui: &mut UiContext, _ctx: &mut SceneContext) -> SceneAction {
    match ui.confirm_with("Quit?", "", "YES", "NO") {
      Some(false) => SceneAction::Pop,
      _ => SceneAction::Continue,
    }
  }

  fn is_transparent(&self) -> bool {
    true
  }
}

/// A transparent scene with a scope of its own: Back pops it
struct Plain;

impl Scene for Plain {
  fn ui(&mut self, ui: &mut UiContext, _ctx: &mut SceneContext) -> SceneAction {
    ui.column().focus_scope().show(|ui| {
      ui.button("Close").show();
    });
    if ui.back() {
      return SceneAction::Pop;
    }
    SceneAction::Continue
  }

  fn is_transparent(&self) -> bool {
    true
  }
}

fn tap(engine: &mut HeadlessEngine, button: GamepadButton) {
  engine.tap_pad(button);
  engine.step_frames(3).unwrap();
}

/// Down to B, Back to push the other scene, Back there to pop it: the focus
/// before, while it shows, and after it popped, with B's id
fn push_and_pop(with_modal: bool) -> Option<[Option<UiId>; 4]> {
  let ids = Arc::new(Mutex::new(Ids::default()));
  let menu = Menu {
    ids: Arc::clone(&ids),
    with_modal,
  };
  let mut engine =
    HeadlessEngine::new_or_skip(EngineBuilder::new().resolution(800, 600).start_scene(menu))?;
  engine.step_frames(3).unwrap();
  tap(&mut engine, GamepadButton::DPadDown);
  let before = engine.ui_focused();
  tap(&mut engine, GamepadButton::East);
  let over = engine.ui_focused();
  tap(&mut engine, GamepadButton::East);
  let after = engine.ui_focused();
  let b = ids.lock().unwrap().b;
  Some([before, over, after, b])
}

#[test]
fn focus_comes_back_to_the_menu_when_a_pushed_scene_pops() {
  let Some([before, over, after, b]) = push_and_pop(false) else {
    return;
  };
  assert_eq!(before, b);
  assert!(
    over.is_some() && over != b,
    "the pushed scene has the focus"
  );
  assert_eq!(after, b, "the menu is back on B");
}

#[test]
fn focus_comes_back_to_the_menu_when_a_pushed_confirm_answers_no() {
  let Some([before, over, after, b]) = push_and_pop(true) else {
    return;
  };
  assert_eq!(before, b);
  assert!(over.is_some() && over != b, "the dialog has the focus");
  assert_eq!(
    after, b,
    "the menu is back on B, where the dialog came from"
  );
}

/// One scene: page one with a dialog over it, opened by its Open button;
/// Yes shows page two, or switches to a menu
struct Pages {
  page: u8,
  dialog: bool,
  two: Arc<Mutex<Option<UiId>>>,
  switch_to_menu: bool,
}

impl Scene for Pages {
  fn ui(&mut self, ui: &mut UiContext, _ctx: &mut SceneContext) -> SceneAction {
    if self.page == 1 {
      ui.column().focus_scope().show(|ui| {
        if ui.button("Open").default_focus().clicked() {
          self.dialog = true;
        }
      });
    } else {
      ui.column().focus_scope().show(|ui| {
        let id = ui.button("Two").default_focus().show().id;
        if let Ok(mut two) = self.two.lock() {
          *two = Some(id);
        }
      });
    }
    if self.dialog {
      match ui.confirm_with("Go?", "", "YES", "NO") {
        Some(true) => {
          self.dialog = false;
          if self.switch_to_menu {
            return SceneAction::Switch(Box::new(Menu {
              ids: Arc::new(Mutex::new(Ids::default())),
              with_modal: false,
            }));
          }
          self.page = 2;
        }
        Some(false) => self.dialog = false,
        None => {}
      }
    }
    SceneAction::Continue
  }
}

/// A opens the dialog (on NO), Left reaches YES, A answers it: the focus
/// then, what the D-pad can reach, and page two's button
fn answer_yes(switch_to_menu: bool) -> Option<(Option<UiId>, Vec<UiId>, Option<UiId>)> {
  let two = Arc::new(Mutex::new(None));
  let pages = Pages {
    page: 1,
    dialog: false,
    two: Arc::clone(&two),
    switch_to_menu,
  };
  let mut engine =
    HeadlessEngine::new_or_skip(EngineBuilder::new().resolution(800, 600).start_scene(pages))?;
  engine.step_frames(3).unwrap();
  tap(&mut engine, GamepadButton::South);
  tap(&mut engine, GamepadButton::DPadLeft);
  tap(&mut engine, GamepadButton::South);
  engine.step_frames(1).unwrap();
  let focused = engine.ui_focused();
  let targets = engine.ui_focusables().into_iter().map(|(id, _)| id);
  let two = *two.lock().unwrap();
  Some((focused, targets.collect(), two))
}

#[test]
fn a_page_a_dialog_s_yes_shows_takes_its_default() {
  let Some((focused, _, two)) = answer_yes(false) else {
    return;
  };
  assert!(two.is_some(), "page two is shown");
  assert_eq!(focused, two, "page two's default has the focus");
}

#[test]
fn a_scene_a_dialog_s_yes_switches_to_takes_its_default() {
  let Some((focused, targets, _)) = answer_yes(true) else {
    return;
  };
  assert_eq!(targets.len(), 2, "the menu's A and B");
  assert_eq!(focused, targets.first().copied(), "the menu's default, A");
}

/// A pause menu whose Resume closes it; gameplay counts the frames each of
/// the first two players holds "jump" (South)
struct Paused {
  menu: bool,
  resumed: Arc<Mutex<u32>>,
  held: Arc<Mutex<[u32; 2]>>,
}

impl Scene for Paused {
  fn on_enter(&mut self, ctx: &mut SceneContext) {
    ctx
      .input
      .actions_mut()
      .bind("jump", [Binding::Pad(GamepadButton::South)]);
  }

  fn update(&mut self, ctx: &mut SceneContext, _dt: f32) -> SceneAction {
    if let Ok(mut held) = self.held.lock() {
      for (count, player) in held.iter_mut().zip([PlayerId(0), PlayerId(1)]) {
        if ctx.input.player(player).action_held("jump") {
          *count += 1;
        }
      }
    }
    SceneAction::Continue
  }

  fn ui(&mut self, ui: &mut UiContext, _ctx: &mut SceneContext) -> SceneAction {
    if self.menu {
      ui.column().focus_scope().anchor(Anchor::Center).show(|ui| {
        if ui.button("Resume").default_focus().show().clicked() {
          self.menu = false;
          if let Ok(mut resumed) = self.resumed.lock() {
            *resumed += 1;
          }
        }
      });
    }
    SceneAction::Continue
  }
}

#[test]
fn a_binding_the_ui_used_is_hidden_from_every_player() {
  let resumed = Arc::new(Mutex::new(0));
  let held = Arc::new(Mutex::new([0; 2]));
  let scene = Paused {
    menu: true,
    resumed: Arc::clone(&resumed),
    held: Arc::clone(&held),
  };
  let Some(mut engine) =
    HeadlessEngine::new_or_skip(EngineBuilder::new().resolution(800, 600).start_scene(scene))
  else {
    return;
  };
  engine.connect_pad_n(0);
  engine.connect_pad_n(1);
  engine.step_frames(3).unwrap();
  let pads: Vec<PadId> = engine.world().resource::<Input>().pads().collect();
  engine
    .world_mut()
    .resource_mut::<Input>()
    .assign_pad(pads[1], PlayerId(1));
  let counts = |held: &Arc<Mutex<[u32; 2]>>| *held.lock().unwrap();

  // Player 1's pad confirms Resume: the UI follows every pad
  engine.press_pad_n(1, GamepadButton::South);
  engine.step_frames(3).unwrap();
  assert_eq!(
    *resumed.lock().unwrap(),
    1,
    "player 1's South pressed Resume"
  );
  // Player 0's pad presses South too while player 1's still holds it
  engine.press_pad_n(0, GamepadButton::South);
  engine.step_frames(3).unwrap();
  assert_eq!(
    counts(&held),
    [0, 0],
    "the South the UI used is no player's while it is held"
  );

  engine.release_pad_n(0, GamepadButton::South);
  engine.release_pad_n(1, GamepadButton::South);
  engine.step_frames(1).unwrap();
  engine.press_pad_n(0, GamepadButton::South);
  engine.press_pad_n(1, GamepadButton::South);
  engine.step_frames(2).unwrap();
  let [zero, one] = counts(&held);
  assert!(zero > 0 && one > 0, "released, South is gameplay's again");
}

/// A lobby whose Start button has the focus while pads join; gameplay
/// counts the frames player 0 (`PlayerId(0)`) presses "jump" (South)
struct Lobby {
  started: Arc<Mutex<u32>>,
  jumps: Arc<Mutex<u32>>,
}

impl Scene for Lobby {
  fn on_enter(&mut self, ctx: &mut SceneContext) {
    ctx
      .input
      .actions_mut()
      .bind("jump", [Binding::Pad(GamepadButton::South)]);
    ctx.input.join_on_press(2);
  }

  fn update(&mut self, ctx: &mut SceneContext, _dt: f32) -> SceneAction {
    if ctx.input.action_pressed("jump")
      && let Ok(mut jumps) = self.jumps.lock()
    {
      *jumps += 1;
    }
    SceneAction::Continue
  }

  fn ui(&mut self, ui: &mut UiContext, _ctx: &mut SceneContext) -> SceneAction {
    ui.column().focus_scope().anchor(Anchor::Center).show(|ui| {
      if ui.button("Start").default_focus().show().clicked()
        && let Ok(mut started) = self.started.lock()
      {
        *started += 1;
      }
    });
    SceneAction::Continue
  }
}

#[test]
fn a_joining_press_neither_jumps_nor_confirms_a_focused_button() {
  let started = Arc::new(Mutex::new(0));
  let jumps = Arc::new(Mutex::new(0));
  let scene = Lobby {
    started: Arc::clone(&started),
    jumps: Arc::clone(&jumps),
  };
  let Some(mut engine) =
    HeadlessEngine::new_or_skip(EngineBuilder::new().resolution(800, 600).start_scene(scene))
  else {
    return;
  };
  engine.step_frames(3).unwrap();
  engine.press_pad_n(0, GamepadButton::South);
  engine.step_frames(3).unwrap();
  let pads: Vec<PadId> = engine.world().resource::<Input>().pads().collect();
  assert_eq!(
    engine.world().resource::<Input>().player_of(pads[0]),
    PlayerId(0),
    "the pad joined"
  );
  assert_eq!(*started.lock().unwrap(), 0, "joining confirms nothing");
  assert_eq!(*jumps.lock().unwrap(), 0, "joining jumps nothing");

  engine.release_pad_n(0, GamepadButton::South);
  engine.step_frames(1).unwrap();
  engine.press_pad_n(0, GamepadButton::South);
  engine.step_frames(3).unwrap();
  assert_eq!(*started.lock().unwrap(), 1, "pressed again, it confirms");
}
