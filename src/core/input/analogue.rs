//! The analogue reads of actions: `action_value` (1D) and `action_vector`
//! (2D), per player, with the deadzones.

use super::actions::Analogue;
use super::devices::{apply_deadzone, apply_trigger_deadzone};
use super::pads::Group;
use super::*;

impl Input {
  /// A 1D action's value on player 0's devices, -1 to 1 (`player` reads
  /// the others): a 1D action's positive side minus its negative side
  /// (`Actions::bind_axis`), the strongest of a plain action's bindings (a
  /// key or button 1 while held, an axis its value after the deadzone), a
  /// vector action's length. 0 for a name never bound (warned once) and
  /// while its group is off.
  pub fn action_value(&self, name: &str) -> f32 {
    self.action_value_in(name, Group::Player(0))
  }

  /// A 2D action's value on player 0's devices (`player` reads the
  /// others): the stronger of its directions (each the strongest of its
  /// bindings; diagonals normalised) and its stick (after the deadzone),
  /// clamped to length 1, +y up. A 1D or plain action reads as
  /// `(action_value, 0)`; a name never bound (warned once) zero.
  pub fn action_vector(&self, name: &str) -> Vec2 {
    self.action_vector_in(name, Group::Player(0))
  }

  pub(super) fn action_value_in(&self, name: &str, group: Group) -> f32 {
    match self.analogue(name) {
      None => 0.0,
      Some(Analogue::Plain(bindings)) => self.strongest(bindings, group, None),
      Some(Analogue::Axis {
        positive,
        negative,
        deadzone,
      }) => {
        let value =
          self.strongest(positive, group, deadzone) - self.strongest(negative, group, deadzone);
        value.clamp(-1.0, 1.0)
      }
      Some(vector @ Analogue::Vector { .. }) => self.vector_of(vector, group).length(),
    }
  }

  pub(super) fn action_vector_in(&self, name: &str, group: Group) -> Vec2 {
    match self.analogue(name) {
      None => Vec2::ZERO,
      Some(vector @ Analogue::Vector { .. }) => self.vector_of(vector, group),
      Some(_) => Vec2::new(self.action_value_in(name, group), 0.0),
    }
  }

  /// `name`'s bindings for the analogue reads: none for a name never bound
  /// (warned) or while its group is off
  fn analogue(&self, name: &str) -> Option<Analogue<'_>> {
    let index = self.entry(name)?;
    if !self.actions.enabled_at(index) {
      return None;
    }
    self.actions.analogue_at(index)
  }

  /// A 2D action read one axis at a time, +y up, for side-view movement:
  /// each axis is its directions' push or its stick's, whichever is
  /// further from zero, -1 to 1, so two keys make (1, 1) rather than a
  /// unit diagonal (up held while running keeps the run's full speed). A
  /// 1D or plain action reads as `(action_value, 0)`.
  pub(crate) fn action_axes_in(&self, name: &str, group: Group) -> Vec2 {
    match self.analogue(name) {
      None => Vec2::ZERO,
      Some(vector @ Analogue::Vector { .. }) => {
        let (digital, stick) = self.vector_sources(vector, group);
        let stronger = |a: f32, b: f32| if b.abs() > a.abs() { b } else { a };
        Vec2::new(stronger(digital.x, stick.x), stronger(digital.y, stick.y))
          .clamp(Vec2::NEG_ONE, Vec2::ONE)
      }
      Some(_) => Vec2::new(self.action_value_in(name, group), 0.0),
    }
  }

  /// A vector action's value: the stronger of its directions and its stick
  fn vector_of(&self, vector: Analogue<'_>, group: Group) -> Vec2 {
    let (digital, stick) = self.vector_sources(vector, group);
    // Two keys at once make a diagonal of length 1
    let digital = digital.clamp_length_max(1.0);
    let strongest = if stick.length_squared() > digital.length_squared() {
      stick
    } else {
      digital
    };
    strongest.clamp_length_max(1.0)
  }

  /// A vector action's directions (each the strongest of its bindings'
  /// push that way, unclamped) and its stick (after the deadzone)
  fn vector_sources(&self, vector: Analogue<'_>, group: Group) -> (Vec2, Vec2) {
    let Analogue::Vector {
      up,
      down,
      left,
      right,
      stick,
      deadzone,
    } = vector
    else {
      return (Vec2::ZERO, Vec2::ZERO);
    };
    // A direction reads its strongest binding's push that way
    let push = |bindings| self.strongest(bindings, group, deadzone).max(0.0);
    let digital = Vec2::new(push(right) - push(left), push(up) - push(down));
    let stick = stick.map_or(Vec2::ZERO, |stick| {
      Vec2::from(self.stick_with(group, stick, deadzone))
    });
    (digital, stick)
  }

  /// The binding of `bindings` pushed furthest (a key or button 1 while
  /// held, an axis its value), keeping its sign
  fn strongest(&self, bindings: &[Binding], group: Group, deadzone: Option<f32>) -> f32 {
    bindings
      .iter()
      .map(|binding| self.binding_value(binding, group, deadzone))
      .fold(0.0, |best: f32, value| {
        if value.abs() > best.abs() {
          value
        } else {
          best
        }
      })
  }

  /// A binding's value on the group's devices: an axis its value after the
  /// deadzone (a half read 0 to 1), anything else 1 while held
  fn binding_value(&self, binding: &Binding, group: Group, deadzone: Option<f32>) -> f32 {
    let Binding::Axis { axis, sign } = *binding else {
      return if self.binding_held_in(binding, group) {
        1.0
      } else {
        0.0
      };
    };
    let value = self.axis_value(group, axis, deadzone);
    match sign {
      AxisSign::Full => value,
      AxisSign::Positive => value.max(0.0),
      AxisSign::Negative => (-value).max(0.0),
    }
  }

  /// An axis of the group's followed pad, after `deadzone` (else the one in
  /// use): a stick's component of its radial deadzone, a trigger linear
  fn axis_value(&self, group: Group, axis: PadAxis, deadzone: Option<f32>) -> f32 {
    if let Some((stick, positive, _)) = axis.stick_halves() {
      let (x, y) = self.stick_with(group, stick, deadzone);
      return if matches!(positive, Direction::Up) {
        y
      } else {
        x
      };
    }
    let Some(trigger) = axis.trigger() else {
      return 0.0;
    };
    match own_deadzone(deadzone, self.deadzones.player_trigger) {
      None => self.trigger_in(group, trigger),
      Some(deadzone) => {
        if self.keys_blocked() {
          return 0.0;
        }
        self.pads.trigger_pad(group).map_or(0.0, |pad| {
          apply_trigger_deadzone(pad.raw_triggers[trigger.index()], deadzone)
        })
      }
    }
  }

  /// A stick of the group's followed pad, after `deadzone` (else the one in
  /// use)
  fn stick_with(&self, group: Group, stick: Stick, deadzone: Option<f32>) -> (f32, f32) {
    match own_deadzone(deadzone, self.deadzones.player_stick) {
      None => self.stick_in(group, stick, false),
      Some(deadzone) => {
        let (x, y) = self.stick_in(group, stick, true);
        apply_deadzone(x, y, deadzone)
      }
    }
  }
}

/// An action's own deadzone as its reads use it: never below the player's
/// (a player who needs a larger deadzone for a worn stick gets it on every
/// action); none when the action has none
fn own_deadzone(deadzone: Option<f32>, player: Option<f32>) -> Option<f32> {
  let own = deadzone.and_then(sanitise_deadzone)?;
  Some(player.map_or(own, |player| own.max(player)))
}

#[cfg(test)]
mod tests {
  use super::*;
  use crate::core::input::tests::frame;
  use winit::keyboard::KeyCode;

  fn key(key: KeyCode, pressed: bool) -> InputEvent {
    InputEvent::Key { key, pressed }
  }

  fn left_stick(pad: u8, x: f32, y: f32) -> InputEvent {
    InputEvent::VirtualPadStick {
      pad,
      stick: Stick::Left,
      x,
      y,
    }
  }

  fn trigger(pad: u8, trigger: PadTrigger, value: f32) -> InputEvent {
    InputEvent::VirtualPadTrigger {
      pad,
      trigger,
      value,
    }
  }

  fn close(value: Vec2, expected: Vec2) {
    assert!(
      (value - expected).length() < 1e-4,
      "{value} is not {expected}"
    );
  }

  fn with_move() -> Input {
    let mut input = Input::new();
    input.actions_mut().bind_vector(
      "move",
      VectorBinding::wasd()
        .and(VectorBinding::dpad())
        .with_stick(Stick::Left),
    );
    input
  }

  #[test]
  fn the_vector_is_the_strongest_source_clamped_and_diagonals_normalised() {
    let mut input = with_move();
    assert_eq!(input.action_vector("move"), Vec2::ZERO);

    // W and D: length 1 at 45 degrees
    frame(
      &mut input,
      vec![key(KeyCode::KeyW, true), key(KeyCode::KeyD, true)],
    );
    let diagonal = std::f32::consts::FRAC_1_SQRT_2;
    close(input.action_vector("move"), Vec2::new(diagonal, diagonal));
    frame(
      &mut input,
      vec![key(KeyCode::KeyW, false), key(KeyCode::KeyD, false)],
    );

    // A gentle stick beats no keys: (0.3, 0) after the deadzone
    frame(&mut input, vec![left_stick(0, 0.3, 0.0)]);
    let gentle = (0.3 - DEFAULT_STICK_DEADZONE) / (1.0 - DEFAULT_STICK_DEADZONE);
    close(input.action_vector("move"), Vec2::new(gentle, 0.0));

    // Keys beat a smaller stick
    frame(&mut input, vec![key(KeyCode::KeyW, true)]);
    close(input.action_vector("move"), Vec2::new(0.0, 1.0));
    frame(&mut input, vec![key(KeyCode::KeyW, false)]);

    // A stick past full tilt is clamped to length 1
    frame(&mut input, vec![left_stick(0, 1.0, 1.0)]);
    let full = input.action_vector("move");
    assert!((full.length() - 1.0).abs() < 1e-4, "{full}");

    // Opposite keys cancel; the D-pad is a source like the keys
    frame(
      &mut input,
      vec![
        left_stick(0, 0.0, 0.0),
        key(KeyCode::KeyA, true),
        key(KeyCode::KeyD, true),
      ],
    );
    close(input.action_vector("move"), Vec2::ZERO);
    frame(
      &mut input,
      vec![
        key(KeyCode::KeyA, false),
        key(KeyCode::KeyD, false),
        InputEvent::PadButton {
          button: GamepadButton::DPadDown,
          pressed: true,
        },
      ],
    );
    close(input.action_vector("move"), Vec2::new(0.0, -1.0));
    assert!(
      input.action_held("move"),
      "its digital reads are its parts'"
    );
    assert_eq!(
      input.action_value("move"),
      1.0,
      "a vector's value is its length"
    );
  }

  #[test]
  fn a_vector_action_s_own_deadzone_wins() {
    let mut input = Input::new();
    input.actions_mut().bind_vector(
      "aim",
      VectorBinding::new()
        .with_stick(Stick::Left)
        .with_deadzone(0.4),
    );
    frame(&mut input, vec![left_stick(0, 0.3, 0.0)]);
    assert_eq!(input.action_vector("aim"), Vec2::ZERO, "inside its 0.4");
    assert!(input.left_stick_x() > 0.0, "outside the stick's 0.15");
    frame(&mut input, vec![left_stick(0, 0.7, 0.0)]);
    close(input.action_vector("aim"), Vec2::new(0.5, 0.0));
  }

  #[test]
  fn a_digital_read_of_an_axis_uses_the_thresholds_after_the_deadzone() {
    let mut input = Input::new();
    input
      .actions_mut()
      .bind(
        "accelerate",
        [Binding::Axis {
          axis: PadAxis::RightTrigger,
          sign: AxisSign::Positive,
        }],
      )
      .bind(
        "steer_right",
        [Binding::Axis {
          axis: PadAxis::LeftX,
          sign: AxisSign::Positive,
        }],
      );
    // The trigger: 0.52 reads 0.49 after the 0.05 deadzone, so not yet down
    frame(&mut input, vec![trigger(0, PadTrigger::Right, 0.52)]);
    assert!(!input.action_held("accelerate"));
    frame(&mut input, vec![trigger(0, PadTrigger::Right, 0.6)]);
    assert!(input.action_pressed("accelerate") && input.action_held("accelerate"));
    input.set_fixed_step(0);
    assert!(
      input.action_pressed("accelerate"),
      "the one-shot rule holds"
    );
    input.end_fixed_steps(true);
    // 0.45 reads 0.42: still down above 0.4
    frame(&mut input, vec![trigger(0, PadTrigger::Right, 0.45)]);
    assert!(input.action_held("accelerate") && !input.action_pressed("accelerate"));
    // 0.42 reads 0.39: up
    frame(&mut input, vec![trigger(0, PadTrigger::Right, 0.42)]);
    assert!(input.action_released("accelerate") && !input.action_held("accelerate"));

    // A stick half: 0.55 reads 0.47 after the 0.15 deadzone
    frame(&mut input, vec![left_stick(0, 0.55, 0.0)]);
    assert!(!input.action_held("steer_right"));
    frame(&mut input, vec![left_stick(0, 0.6, 0.0)]);
    assert!(input.action_pressed("steer_right"));
    frame(&mut input, vec![left_stick(0, -0.9, 0.0)]);
    assert!(
      input.action_released("steer_right"),
      "the other way is not its half"
    );
  }

  #[test]
  fn a_1d_action_is_its_positive_side_minus_its_negative() {
    let mut input = Input::new();
    input
      .actions_mut()
      .bind_axis(
        "turn",
        AxisBinding::keys(KeyCode::KeyA, KeyCode::KeyD).and(AxisBinding::axis(PadAxis::LeftX)),
      )
      .bind("throttle", [Binding::axis(PadAxis::RightTrigger)]);
    frame(&mut input, vec![key(KeyCode::KeyA, true)]);
    assert_eq!(input.action_value("turn"), -1.0);
    frame(&mut input, vec![key(KeyCode::KeyD, true)]);
    assert_eq!(input.action_value("turn"), 0.0, "both sides cancel");
    frame(
      &mut input,
      vec![
        key(KeyCode::KeyA, false),
        key(KeyCode::KeyD, false),
        left_stick(0, -0.575, 0.0),
      ],
    );
    assert!((input.action_value("turn") + 0.5).abs() < 1e-4);
    assert!(
      !input.action_held("turn"),
      "0.5 is not past the press threshold"
    );
    frame(&mut input, vec![left_stick(0, -0.8, 0.0)]);
    assert!(input.action_held("turn"), "a side's digital read");
    close(
      input.action_vector("turn"),
      Vec2::new(input.action_value("turn"), 0.0),
    );

    frame(&mut input, vec![trigger(0, PadTrigger::Right, 0.525)]);
    assert!((input.action_value("throttle") - 0.5).abs() < 1e-4);
    assert_eq!(input.action_value("nothing"), 0.0);
    assert_eq!(input.action_vector("nothing"), Vec2::ZERO);
  }

  #[test]
  fn each_player_reads_its_own_vector() {
    let mut input = with_move();
    frame(
      &mut input,
      vec![
        InputEvent::VirtualPadConnected(0),
        InputEvent::VirtualPadConnected(1),
      ],
    );
    let pads: Vec<PadId> = input.pads().collect();
    input.assign_pad(pads[1], PlayerId(1));
    frame(
      &mut input,
      vec![
        key(KeyCode::KeyD, true),
        left_stick(1, 0.0, -1.0),
        trigger(1, PadTrigger::Left, 1.0),
      ],
    );
    close(input.action_vector("move"), Vec2::new(1.0, 0.0));
    close(
      input.player(PlayerId(0)).action_vector("move"),
      Vec2::new(1.0, 0.0),
    );
    close(
      input.player(PlayerId(1)).action_vector("move"),
      Vec2::new(0.0, -1.0),
    );
    assert_eq!(input.player(PlayerId(2)).action_vector("move"), Vec2::ZERO);
    input
      .actions_mut()
      .bind("brake", [Binding::axis(PadAxis::LeftTrigger)]);
    assert_eq!(input.action_value("brake"), 0.0, "player 1's trigger");
    assert_eq!(input.player(PlayerId(1)).action_value("brake"), 1.0);
    assert_eq!(input.player(PlayerId(9)).action_value("brake"), 0.0);
  }

  #[test]
  fn a_whole_axis_in_a_vector_direction_reads_that_direction_s_half() {
    let mut input = Input::new();
    input.actions_mut().bind_vector(
      "move",
      VectorBinding {
        left: vec![Binding::axis(PadAxis::LeftX)],
        ..VectorBinding::new()
      },
    );
    let left_half = Binding::Axis {
      axis: PadAxis::LeftX,
      sign: AxisSign::Negative,
    };
    assert_eq!(input.actions().bindings("move/left"), &[left_half]);
    input
      .actions_mut()
      .rebind("move/up", 0, Binding::axis(PadAxis::LeftY));
    assert_eq!(
      input.actions().bindings("move/up"),
      &[Binding::Axis {
        axis: PadAxis::LeftY,
        sign: AxisSign::Positive,
      }],
      "a rebind takes the direction's half too"
    );
    // Right on the stick pushes nothing left, and does not press it
    frame(&mut input, vec![left_stick(0, 1.0, 0.0)]);
    assert_eq!(input.action_vector("move"), Vec2::ZERO);
    assert!(!input.action_held("move/left"));
    frame(&mut input, vec![left_stick(0, -1.0, 0.0)]);
    close(input.action_vector("move"), Vec2::new(-1.0, 0.0));
    assert!(input.action_held("move/left"));
  }

  #[test]
  fn an_action_s_deadzone_never_goes_below_the_player_s() {
    let mut input = Input::new();
    input
      .actions_mut()
      .bind_vector(
        "aim",
        VectorBinding::new()
          .with_stick(Stick::Left)
          .with_deadzone(0.1),
      )
      .bind_vector(
        "look",
        VectorBinding::new()
          .with_stick(Stick::Left)
          .with_deadzone(0.4),
      )
      .bind_axis(
        "throttle",
        AxisBinding::axis(PadAxis::RightTrigger).with_deadzone(0.0),
      );
    input.set_player_deadzones(Some(0.3), Some(0.2));
    frame(
      &mut input,
      vec![
        left_stick(0, 0.25, 0.0),
        trigger(0, PadTrigger::Right, 0.15),
      ],
    );
    assert_eq!(
      input.action_vector("aim"),
      Vec2::ZERO,
      "inside the player's 0.3"
    );
    assert_eq!(
      input.action_value("throttle"),
      0.0,
      "inside the player's 0.2"
    );
    frame(
      &mut input,
      vec![left_stick(0, 0.65, 0.0), trigger(0, PadTrigger::Right, 0.6)],
    );
    close(input.action_vector("aim"), Vec2::new(0.5, 0.0));
    assert!((input.action_value("throttle") - 0.5).abs() < 1e-4);
    close(input.action_vector("look"), Vec2::new(0.25 / 0.6, 0.0));
    // Without the player's own value the action's wins over the game's
    input.set_player_deadzones(None, None);
    input.set_stick_deadzone(0.3);
    let gentle = (0.65 - 0.1) / 0.9;
    close(input.action_vector("aim"), Vec2::new(gentle, 0.0));
  }

  #[test]
  fn a_vector_read_by_axes_keeps_two_keys_full_and_takes_the_stronger_source() {
    let mut input = Input::new();
    input
      .actions_mut()
      .bind_vector("walk", VectorBinding::wasd().with_stick(Stick::Left));
    frame(
      &mut input,
      vec![key(KeyCode::KeyD, true), key(KeyCode::KeyW, true)],
    );
    let axes = |input: &Input| input.action_axes_in("walk", Group::Player(0));
    assert_eq!(axes(&input), Vec2::new(1.0, 1.0), "two keys stay full");
    close(input.action_vector("walk"), Vec2::new(1.0, 1.0).normalize());
    // D against a gentle stick right: the key; the stick's hard push down
    // against no key: the stick
    frame(
      &mut input,
      vec![key(KeyCode::KeyW, false), left_stick(0, 0.3, -0.9)],
    );
    let read = axes(&input);
    assert_eq!(read.x, 1.0);
    assert!(read.y < -0.5 && read.y >= -1.0, "{read}");
    // A plain action reads as its value on x
    input
      .actions_mut()
      .bind("walk", [Binding::Key(KeyCode::KeyD)]);
    assert_eq!(axes(&input), Vec2::new(1.0, 0.0));
  }
}
