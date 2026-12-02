//! The UI pass: its state, kept between frames, and the functions that run
//! it (the scenes' `ui`, the overlays and the console, the pointer and the
//! focus, the theme's skins and sounds, the prompts)

use std::sync::Arc;
use web_time::Instant;

use glam::Vec2;
use winit::event::MouseButton;
use winit::keyboard::KeyCode;

use super::frame::with_host;
use super::{Engine, QuitRequested};
use crate::core::asset::AssetsView;
use crate::core::audio::AudioEngine;
#[cfg(dev_tools)]
use crate::core::console::Console;
use crate::core::diagnostics as overlays;
use crate::core::ecs::kernel::{DetectChanges, Tick};
use crate::core::input::{Binding, Input};
use crate::core::render::UiSpace;
use crate::core::render::ui_retain::UiRetain;
use crate::core::scene::{Applied, SceneAction};
use crate::core::text::{TextEngine, TextIcons};
use crate::core::time::Time;
use crate::core::ui::debug::RebuildsOverlay;
use crate::core::ui::image_sizes::ImageSizes;
use crate::core::ui::immediate::{PromptContext, UiCommands};
use crate::core::ui::interact::{
  PointerInput, PointerOutcome, apply_scroll_requests, resolve_pointer, route_wheel,
};
use crate::core::ui::layout::engine::LayoutEngine;
use crate::core::ui::memory::{UiMemory, UiSound};
use crate::core::ui::nav::{NavInput, resolve_focus};
use crate::core::ui::nodes::SourceQuery;
use crate::core::ui::theme::{Theme, load_skin, refresh_skins, use_followed};
use crate::core::ui::widgets::rebind::note_rebind;
use crate::core::ui::{ThemeSound, ThemeSoundSource, UiContext, UiInput, UiTheme};
use crate::core::window::WindowInfo;

/// The UI's direction actions: Up, Down, Left, Right
const NAV_DIRECTIONS: [&str; 4] = ["ui.up", "ui.down", "ui.left", "ui.right"];

/// What the frame's UI pass did besides drawing, kept for
/// `HeadlessEngine::ui_snapshot`: the input the last pass consumed, the
/// presses its rebinding rows captured, and the UI actions navigation used
#[cfg(not(target_arch = "wasm32"))]
#[derive(Default)]
pub(crate) struct UiPassLog {
  pub(crate) consumed: UiInput,
  pub(crate) rebinds: Vec<crate::core::ui::immediate::PendingRebind>,
  pub(crate) used: Vec<&'static str>,
}

/// The UI pass's state, and what the draw reads after it. Kept on the engine
/// and out of the world on purpose: a resource is an entity, so one would
/// shift the game's entity ids. Engine-owned, not a resource.
pub(super) struct UiPassState {
  /// Text layout, synced with `Fonts`
  pub(super) text: TextEngine,
  /// The frame's recorded draws
  pub(super) commands: UiCommands,
  /// What the UI sizes images by, brought in line with the world's store
  /// at the start of each UI pass
  pub(super) images: ImageSizes,
  /// The UI space; `set_ui_space` changes it
  pub(super) space: UiSpace,
  /// The UI scale the build (Ryo.toml or the builder) or a `WindowRequest`
  /// asked for (`None`: the automatic scale), which the UI space is
  /// computed at
  pub(super) requested_scale: Option<f32>,
  /// UI render retention: what the UI image holds
  pub(super) retain: UiRetain,
  /// Mouse buttons whose press the UI took: until released, their held
  /// state and release are the UI's too
  pub(super) mouse_capture: Vec<MouseButton>,
  /// Bindings of the UI actions the UI used (a direction, Confirm, Back,
  /// Tab, a tab switch): until released, gameplay never sees them
  pub(super) binding_capture: Vec<Binding>,
  /// What input prompts read (the last device, the bindings, the game's
  /// glyphs), refreshed before each UI pass and read by world text
  pub(super) prompts: Arc<PromptContext>,
  /// When `TextIcons` last changed as `prompts` copied it
  pub(super) prompt_icons: Option<Tick>,
  /// What the UI remembers between frames: records, widget state, focus
  pub(super) memory: UiMemory,
  /// The `debug:ui-rebuilds` overlay's outlines
  pub(super) rebuilds: RebuildsOverlay,
  /// Lays the UI's containers out, kept between frames
  pub(super) layout: LayoutEngine,
  /// The query `reload_trees` keeps over the trees built from UI files
  pub(super) sources: SourceQuery,
  /// The `UiTheme` generation whose skin images are loaded
  pub(super) theme_generation: Option<u64>,
  /// The `UiTheme` generation whose sounds are loaded
  pub(super) sounds_generation: Option<u64>,
  /// What the theme's UI sounds play, by event (`UiSound::ALL`'s order)
  pub(super) sounds: [Option<ThemeSoundSource>; 5],
  /// How many of this frame's UI sounds were played already (a rerun pass
  /// appends to the frame's list)
  pub(super) sounds_played: usize,
  /// UI passes run this frame (a scene switched from `ui` runs a second)
  pub(super) pass_index: u32,
  /// What the frame's UI pass did besides drawing, for headless snapshots
  #[cfg(not(target_arch = "wasm32"))]
  pub(super) pass_log: UiPassLog,
}

impl Engine {
  /// The UI pass: the scenes' `ui` (visible scenes, bottom-up), then the
  /// debug overlays and the console, before any fixed step. What it consumes
  /// is hidden from gameplay for the frame, and the scene action it returns
  /// applies at once. When that action brings a new scene to the top, the UI
  /// is drawn again so the frame shows the new scene's UI, not none; once
  /// only, so a scene that switches on every call cannot loop.
  ///
  /// The UI memory and layout keep one frame per engine frame: they begin
  /// with the first pass and end after the last.
  pub(super) fn ui_pass(&mut self) {
    for _ in 0..2 {
      let Some(action) = self.draw_ui() else {
        break;
      };
      if matches!(action, SceneAction::Continue) {
        break;
      }
      let (applied, top_changed) = with_host(&mut self.world, |world, host| {
        let scenes = &mut host.scenes;
        let before = scenes.top_scope();
        let applied = scenes.apply(action, world);
        (applied, scenes.top_scope() != before)
      });
      if applied == Applied::Quit {
        self.world.insert_resource(QuitRequested);
        break;
      }
      if !top_changed {
        break;
      }
    }
    if self.ui.pass_index > 0 {
      self.ui.memory.end_frame();
      self.ui.layout.end_frame();
      // Node records not drawn this frame go, as widget state does
      crate::core::ui::nodes::end_frame(&mut self.world, &self.ui.memory);
    }
  }

  /// A trackpad's logical pixels in the console's units
  #[cfg(dev_tools)]
  pub(super) fn console_pixel_scale(&self) -> f32 {
    self.ui.space.mouse_scale * self.logical_to_screen()
  }

  /// Screen units per logical window pixel (1 without a renderer, where
  /// the pointer is not mapped either)
  fn logical_to_screen(&self) -> f32 {
    self.renderer().map_or(1.0, |renderer| {
      let scale = renderer.mapping().scale();
      if scale.is_finite() && scale > 0.0 {
        self.world.resource::<WindowInfo>().scale_factor() as f32 / scale
      } else {
        1.0
      }
    })
  }

  /// Resolve the frame's pointer (`input`, in UI units) against last
  /// frame's records of the top scene, the console blocking it while shown
  fn resolve_pointer(&mut self, input: &UiInput, theme: &Theme) -> PointerOutcome {
    let buttons = [MouseButton::Left, MouseButton::Right];
    let (x, y) = input.mouse_position();
    let pointer = PointerInput {
      position: Vec2::new(x, y),
      pressed: buttons.map(|b| input.mouse_pressed(b)),
      released: buttons.map(|b| input.mouse_released(b)),
      down: buttons.map(|b| input.mouse_down(b)),
      time: f64::from(self.world.resource::<Time>().real.elapsed()),
      double_click: f64::from(theme.metrics.double_click),
    };
    let top = with_host(&mut self.world, |_, host| host.scenes.top_scope());
    let console = self.console_rect();
    let outcome = resolve_pointer(
      &mut self.ui.memory,
      &pointer,
      top,
      console.as_slice(),
      theme.metrics.drag_threshold,
    );
    // Then the wheel: the scroll areas under the pointer take it, never
    // under the console. The wheel over the UI is consumed whether or not
    // an area moved (`outcome.consume_wheel`), as a press over it is.
    apply_scroll_requests(&mut self.ui.memory);
    let (wheel_x, wheel_y) = input.scroll_wheel_lines();
    // A trackpad moves content as far as the pointer would move: logical
    // pixels to screen units to UI units, the pointer's scales with no offset
    let (pixel_x, pixel_y) = input.scroll_pixels();
    let to_ui = self.ui.space.mouse_scale * self.logical_to_screen();
    let pixels = Vec2::new(pixel_x, pixel_y) * to_ui;
    let shift = input.key_down(KeyCode::ShiftLeft) || input.key_down(KeyCode::ShiftRight);
    let blocked = console.iter().any(|c| c.contains(x, y));
    let taken = !blocked
      && route_wheel(
        &mut self.ui.memory,
        pointer.position,
        Vec2::new(wheel_x, wheel_y),
        pixels,
        shift,
        top,
        theme.metrics.scroll_line,
      );
    PointerOutcome {
      consume_wheel: outcome.consume_wheel || taken,
      ..outcome
    }
  }

  /// Where the open console is, which takes the pointer from the UI
  #[cfg(dev_tools)]
  fn console_rect(&self) -> Option<crate::core::ui::Rect> {
    self
      .world
      .get_resource::<Console>()
      .filter(|console| console.visible)
      .map(Console::window_rect)
  }

  /// No console: a build without tools
  #[cfg(not(dev_tools))]
  fn console_rect(&self) -> Option<crate::core::ui::Rect> {
    None
  }

  /// The console's cursor over the game's this frame (`None`: no opinion)
  #[cfg(dev_tools)]
  pub(super) fn console_cursor(&self) -> Option<crate::core::cursor::CursorStyle> {
    self.cursor.console
  }

  /// No console: a build without tools
  #[cfg(not(dev_tools))]
  pub(super) fn console_cursor(&self) -> Option<crate::core::cursor::CursorStyle> {
    None
  }

  /// Resolve the keyboard and gamepad focus from the UI actions, after the
  /// pointer, and hide the actions it used from gameplay
  fn resolve_navigation(&mut self, theme: &Theme) {
    let top = with_host(&mut self.world, |_, host| host.scenes.top_scope());
    let dt = self.world.resource::<Time>().real.delta();
    let input = self.world.resource::<Input>();
    let nav = NavInput {
      pressed: NAV_DIRECTIONS.map(|action| input.ui_action_pressed(action)),
      held: NAV_DIRECTIONS.map(|action| input.ui_action_held(action)),
      confirm: input.ui_action_pressed("ui.confirm"),
      back: input.ui_action_pressed("ui.back"),
      next: input.ui_action_pressed("ui.next"),
      shift: input.key_down(KeyCode::ShiftLeft) || input.key_down(KeyCode::ShiftRight),
      tab_next: input.ui_action_pressed("ui.tab_next"),
      tab_prev: input.ui_action_pressed("ui.tab_prev"),
      right_stick: Vec2::from(input.ui_right_stick()),
      device: input.last_device(),
      dt,
      repeat_delay: theme.metrics.repeat_delay,
      repeat_rate: theme.metrics.repeat_rate,
    };
    let pointer = &self.ui.memory.interact;
    let moved = pointer.pointer != pointer.prev_pointer;
    let outcome = resolve_focus(&mut self.ui.memory, &nav, top, moved);
    take_actions(
      &mut self.world.resource_mut::<Input>(),
      &outcome.used,
      &mut self.ui.binding_capture,
    );
    #[cfg(not(target_arch = "wasm32"))]
    {
      self.ui.pass_log.used = outcome.used;
    }
  }

  /// The theme for this UI pass: a followed theme asset that changed is
  /// used, and the images of new skins are loaded
  fn refresh_ui_theme(&mut self) -> Arc<Theme> {
    let loaded = &mut self.ui.theme_generation;
    self
      .world
      .resource_scope(|world, mut theme: crate::core::ecs::Mut<UiTheme>| {
        use_followed(&mut theme, world);
        let mut assets = AssetsView::new(world);
        refresh_skins(&mut theme, loaded, |source| load_skin(&mut assets, source));
        theme.shared()
      })
  }

  /// What the theme's UI sounds play, found again when its generation
  /// changes (so a starting theme's on the first pass): what a theme file's
  /// loader gave, or the file a theme made in code names, loaded through
  /// the registry, which warns once about one that does not load (that
  /// sound stays silent)
  fn load_ui_sounds(&mut self, theme: &Theme) {
    let generation = self.world.resource::<UiTheme>().generation();
    if self.ui.sounds_generation == Some(generation) {
      return;
    }
    self.ui.sounds_generation = Some(generation);
    let assets = AssetsView::new(&mut self.world);
    for (slot, event) in self.ui.sounds.iter_mut().zip(UiSound::ALL) {
      let sound = theme.sounds.get(event);
      *slot = match (&sound.sound, sound.path.as_deref()) {
        (Some(source), _) => Some(source.clone()),
        (None, Some(path)) if ThemeSound::is_definition(path) => {
          Some(ThemeSoundSource::Sound(assets.load(path)))
        }
        (None, Some(path)) => Some(ThemeSoundSource::Clip(assets.load(path))),
        (None, None) => None,
      };
    }
  }

  /// Play the theme's sound for each event this frame's UI raised, through
  /// the audio engine on the `ui` bus at the theme's volume. One still
  /// loading is refused (logged), with no warning
  fn play_ui_sounds(&mut self, theme: &Theme) {
    let raised = &self.ui.memory.interact.sounds;
    let from = self.ui.sounds_played.min(raised.len());
    let fresh = &raised[from..];
    self.ui.sounds_played = raised.len();
    let Some(volume_db) = theme.sounds.gain() else {
      return;
    };
    if fresh.is_empty() {
      return;
    }
    let sounds = &self.ui.sounds;
    self
      .world
      .try_resource_scope(|world, mut engine: crate::core::ecs::Mut<AudioEngine>| {
        for &event in fresh {
          let source = UiSound::ALL
            .iter()
            .zip(sounds)
            .find_map(|(kind, source)| (*kind == event).then_some(source.as_ref()))
            .flatten();
          if let Some(source) = source {
            engine.play_ui(world, source.playable(), volume_db);
          }
        }
      });
  }

  /// Bring what prompts read up to date: the last device and pad family,
  /// every action's bindings (copied again only when they changed) and the
  /// game's glyphs (when `TextIcons` changed)
  fn refresh_prompts(&mut self) {
    let input = self.world.resource::<Input>();
    let prompts = Arc::make_mut(&mut self.ui.prompts);
    prompts.sync_input(input.last_device(), input.pad_family(), input.actions());
    match self.world.get_resource_ref::<TextIcons>() {
      Some(icons) if self.ui.prompt_icons != Some(icons.last_changed()) => {
        prompts.icons = TextIcons::clone(&icons);
        prompts.generation += 1;
        self.ui.prompt_icons = Some(icons.last_changed());
      }
      Some(_) => {}
      None => {
        if self.ui.prompt_icons.is_some() {
          prompts.generation += 1;
        }
        prompts.icons = TextIcons::default();
        self.ui.prompt_icons = None;
      }
    }
  }

  /// Record one UI pass into the frame's UI commands (replacing any earlier
  /// pass's) and apply what it consumed; `None` before the GPU is up.
  fn draw_ui(&mut self) -> Option<SceneAction> {
    self.renderer()?;
    let started = Instant::now();
    self.ui.commands.clear();
    // Fonts added since the pump (a scene's `on_enter`) are laid out with
    crate::core::text::fonts_follow_assets(&mut self.world);
    self
      .ui
      .text
      .watch_loads(self.world.get_resource::<crate::core::asset::AssetServer>());
    if let Some(fonts) = self.world.get_resource::<crate::core::text::Fonts>() {
      self.ui.text.sync(fonts);
    }
    // Scenes that exited leave nothing behind in the UI's memory
    for scope in with_host(&mut self.world, |_, host| host.scenes.take_exited()) {
      self.ui.memory.forget_scene(scope);
      crate::core::ui::nodes::despawn_scene_roots(&mut self.world, scope);
    }
    // Trees whose UI file changed are brought in line before they are drawn
    crate::core::ui::nodes::reload_trees(&mut self.world, &mut self.ui.sources);
    // The node trees replay their clean subtrees unless caching is off, and
    // copy those they kept unless fragments are off
    crate::core::ui::nodes::set_cache_enabled(&mut self.world, self.debug.ui_cache);
    crate::core::ui::nodes::set_fragments_enabled(&mut self.world, self.debug.ui_fragments);
    let theme = self.refresh_ui_theme();
    let theme_generation = self.world.resource::<UiTheme>().generation();
    self.load_ui_sounds(&theme);
    self.refresh_prompts();
    let space = self.ui.space;
    let mut snapshot =
      UiInput::snapshot(self.world.resource::<Input>()).with_mouse_scale(space.mouse_scale);
    // A rerun pass replaces the first pass's records; the pointer is
    // resolved once a frame, against last frame's records
    let first_pass = self.ui.pass_index == 0;
    if first_pass {
      self.ui.sounds_played = 0;
      self.ui.memory.begin_frame();
      self.ui.layout.begin_frame();
      let outcome = self.resolve_pointer(&snapshot, &theme);
      for (button, consume) in [MouseButton::Left, MouseButton::Right]
        .into_iter()
        .zip(outcome.consume_press)
      {
        if consume {
          snapshot.consume_mouse(button);
        }
      }
      if outcome.consume_wheel {
        snapshot.consume_scroll();
      }
      self.resolve_navigation(&theme);
      // A node list's thumb drag is followed before its pool is chosen; its
      // `show` follows it again
      crate::core::ui::widgets::scroll::drag_ahead(
        &mut self.ui.memory,
        theme.metrics.sizes.scrollbar,
      );
      // List pools follow this frame's scrolling before any tree is drawn
      let frame = self.ui.memory.frame();
      crate::core::ui::nodes::update_lists(&mut self.world, &mut self.ui.memory, frame, space.size);
    } else {
      self.ui.memory.restart_pass();
    }
    self.ui.pass_index += 1;
    // A press on the console is the console's, whatever the button:
    // neither the scenes' widgets nor gameplay see it, and it stays hidden
    // through its holds and release (`ui.mouse_capture`). A drag begun in
    // the game keeps its holds and release over the console
    #[cfg(dev_tools)]
    if let Some(console) = self.world.get_resource::<Console>()
      && console.visible
    {
      let (mouse_x, mouse_y) = snapshot.mouse_position();
      if console.window_rect().contains(mouse_x, mouse_y) {
        snapshot.consume_mouse_presses();
      }
    }
    let real_dt = self.world.resource::<Time>().real.delta();
    // Overlays and the console still lay out in whole UI units
    let height = space.size.y.ceil() as u32;
    // The UI sizes images as the store holds them now
    self.ui.images.refresh(&mut self.world);
    let (action, consumed, rebinds) = {
      let mut ui = UiContext::new(
        &mut self.ui.commands,
        &mut self.ui.text,
        &mut self.ui.memory,
        &mut self.ui.layout,
        space,
        snapshot,
        Arc::clone(&theme),
        theme_generation,
        &self.ui.images,
      );
      ui.set_dt(real_dt);
      ui.set_prompts(Arc::clone(&self.ui.prompts));
      let action = with_host(&mut self.world, |world, host| {
        host.scenes.ui_pass(world, &mut ui)
      });

      // Overlays draw over game UI, its open lists included: stats (top),
      // FPS, frame timing (bottom). They are the engine's, scene 0.
      ui.begin_scene(0, false);
      ui.set_layer(crate::core::ui::immediate::OVERLAY_LAYER);
      let debug = &self.debug;
      if debug.show_stats {
        overlays::render_stats(&mut ui, &self.diagnostics.smoothed_stats, height);
      }
      if debug.show_fps {
        overlays::render_fps_counter(
          &mut ui,
          self.diagnostics.smoothed_timings.fps as u64,
          height,
          debug.show_frame_timing,
        );
      }
      if debug.show_frame_timing {
        overlays::render_frame_timing(&mut ui, &self.diagnostics.smoothed_timings, height);
      }
      if debug.show_ui_debug {
        crate::core::ui::debug::draw_debug_overlay(&mut ui);
      }
      if debug.show_ui_rebuilds {
        let dt = if self.ui.pass_index == 1 {
          real_dt
        } else {
          0.0
        };
        let top = overlays::overlay_stack_top(
          &ui,
          (debug.show_stats, debug.show_fps, debug.show_frame_timing),
          height,
        );
        self
          .ui
          .rebuilds
          .draw(&mut ui, &self.world, dt, self.ui.retain.stats, top);
      }
      // The console over everything
      #[cfg(dev_tools)]
      if self
        .world
        .get_resource::<Console>()
        .is_some_and(|c| c.visible)
        && let Some(mut console) = self.world.get_resource_mut::<Console>()
      {
        console.render(&mut ui, space.size.x.ceil() as u32, height);
      }
      ui.end_scene();
      let rebinds = ui.take_rebinds();
      (action, ui.into_input(), rebinds)
    };
    self.ui.commands.end_pass();
    // A rerun pass adds to the frame's first
    if first_pass {
      self.diagnostics.ui_pass_time = started.elapsed();
    } else {
      self.diagnostics.ui_pass_time += started.elapsed();
    }

    let mut input = self.world.resource_mut::<Input>();
    consumed.apply_consumed(&mut input);
    // Back a scene took with `ui.back()`, and the tab keys a tabs widget took
    let interact = &self.ui.memory.interact;
    let capture = &mut self.ui.binding_capture;
    if interact.back_taken {
      take_actions(&mut input, &["ui.back"], capture);
    }
    if interact.tab_taken {
      take_actions(&mut input, &["ui.tab_next", "ui.tab_prev"], capture);
    }
    // The presses rebinding rows captured are bound now (and saved, through
    // the bindings' dirty flag); each stays the UI's until it is released,
    // and a row whose binding came from another action says what moved
    let now = interact.now;
    for rebind in &rebinds {
      let rebound = input
        .actions_mut()
        .rebind(&rebind.action, rebind.slot, rebind.binding);
      input.consume_binding(&rebind.binding);
      if input.binding_down_raw(&rebind.binding) && !capture.contains(&rebind.binding) {
        capture.push(rebind.binding);
      }
      if let Some(note) = rebound.note() {
        note_rebind(&mut self.ui.memory, rebind, note, now);
      }
    }
    // A binding of an action the UI used stays the UI's until it is
    // released, even once the UI that used it is gone (a Confirm held after
    // Resume closed the menu)
    for binding in capture.iter() {
      input.consume_binding(binding);
    }
    capture.retain(|binding| input.binding_down_raw(binding));
    // A press the UI took stays the UI's until the button is released: its
    // held frames and the release are hidden from gameplay as well
    for button in consumed.mouse_presses_taken() {
      if !self.ui.mouse_capture.contains(&button) {
        self.ui.mouse_capture.push(button);
      }
    }
    for &button in &self.ui.mouse_capture {
      input.consume_mouse(button);
    }
    self
      .ui
      .mouse_capture
      .retain(|&button| consumed.mouse_held_raw(button));
    self.play_ui_sounds(&theme);
    #[cfg(not(target_arch = "wasm32"))]
    {
      self.ui.pass_log.consumed = consumed;
      self.ui.pass_log.rebinds = rebinds;
    }
    Some(action)
  }
}

/// Hide every binding of the `actions` from the rest of the frame, and add
/// each one that is down to `capture`, which hides it until its release
fn take_actions(input: &mut Input, actions: &[&str], capture: &mut Vec<Binding>) {
  for action in actions {
    let bindings = input.actions().bindings(action).to_vec();
    for binding in &bindings {
      input.consume_binding(binding);
      if input.binding_down_raw(binding) && !capture.contains(binding) {
        capture.push(*binding);
      }
    }
  }
}
