//! Device edges are latched between renders and sampled once per fixed update.
use crate::input::{ArteRoster, PhysicalState};
use bevy::prelude::*;
use resonance_battle::ControllerPort;
use resonance_battle::{Actor, ActorId, ButtonInput as BattleButton, Control, ControlInput, Side};
use resonance_content::input::{Keymap, PhysicalInput, StandardAction};
use resonance_events::input::Button;
use resonance_game::battle::command::Input as CommandInput;
use resonance_game::battle::lifecycle::QuickOrder;
use resonance_game::menu::{Input as SharedMenuInput, MenuAction};
use std::collections::{BTreeMap, BTreeSet};

// Battle movement uses signed controller units; navigation reads the same range.
const STICK_RANGE: f32 = 70.;
// Each axis reaches the full range at this tilt, leaving room to combine directions.
const STICK_SATURATION: f32 = 0.7;
const STICK_CENTER_TOLERANCE: i8 = 16;
const NAVIGATION: NavigationPolicy = NavigationPolicy {
    dead_zone: 40,
    initial_delay: 24,
    repeat_interval: 6,
};
struct NavigationPolicy {
    dead_zone: i8,
    initial_delay: u8,
    repeat_interval: u8,
}

#[derive(Clone, Copy, Default)]
struct DirectionRepeat {
    held: i8,
    pressed: i8,
    remaining: u8,
}
#[derive(Clone, Copy, Default, Debug, PartialEq)]
struct Direction {
    held: i8,
    pressed: i8,
    step: i8,
}
impl DirectionRepeat {
    fn gather(&mut self, held: i8) {
        if held != self.held {
            if held != 0 {
                self.pressed = held;
                self.remaining = NAVIGATION.initial_delay;
            }
            self.held = held;
        }
    }

    fn clear(&mut self) {
        self.pressed = 0;
    }

    fn sample(&mut self, held: i8) -> Direction {
        self.gather(held);
        let pressed = std::mem::take(&mut self.pressed);
        let mut step = pressed;
        if pressed == 0 && held != 0 {
            self.remaining = self.remaining.saturating_sub(1);
            if self.remaining == 0 {
                step = held;
                self.remaining = NAVIGATION.repeat_interval;
            }
        }
        Direction {
            held,
            pressed,
            step,
        }
    }
}
fn direction(value: i8) -> i8 {
    if value.abs() > NAVIGATION.dead_zone {
        value.signum()
    } else {
        0
    }
}

#[derive(Clone, Default)]
struct LocalControls {
    buttons: [BattleButton; 7],
    // D-pad left/right/down/up and Start are independent of battle remapping.
    extra: [BattleButton; 5],
    stick: [i8; 2],
    c_stick: [i8; 2],
    navigation: [DirectionRepeat; 6],
    consumed_cast_edges: [i8; 2],
}
impl LocalControls {
    fn clear(&mut self) {
        for button in self.buttons.iter_mut().chain(&mut self.extra) {
            button.pressed = false;
            button.released = false;
        }
        for direction in &mut self.navigation {
            direction.clear();
        }
        self.consumed_cast_edges = [0; 2];
    }

    fn held_directions(&self) -> [i8; 6] {
        let [x, y] = self.stick.map(direction);
        let [cx, cy] = self.c_stick.map(direction);
        let [left, right, down, up, _] = self.extra.map(|b| i8::from(b.held));
        // Battle reads sticks only; shared menu navigation also accepts the D-pad.
        [
            x,
            y,
            cx,
            cy,
            (x + right - left).signum(),
            (y + up - down).signum(),
        ]
    }

    fn directions(&mut self) -> [Direction; 6] {
        let held = self.held_directions();
        std::array::from_fn(|axis| self.navigation[axis].sample(held[axis]))
    }

    fn sample(&mut self) -> ControllerSample {
        let directions = self.directions();
        let [attack, cancel, guard, open, delay_spell, target, unison] = self.buttons;
        let sample = ControllerSample {
            directions,
            attack,
            cancel,
            guard,
            open,
            delay_spell,
            target,
            unison,
            order: [
                (1, QuickOrder::RightPreset),
                (0, QuickOrder::LeftPreset),
                (3, QuickOrder::UpperPreset),
                (2, QuickOrder::Cancel),
            ]
            .into_iter()
            .find_map(|(button, order)| self.extra[button].pressed.then_some(order)),
            start: self.extra[4],
            menu: menu_input(&self.buttons, &self.extra, directions),
            stick: self.stick,
            cast_target_step: [directions[0].pressed, directions[2].pressed]
                .into_iter()
                .zip(self.consumed_cast_edges)
                .filter_map(|(edge, consumed)| (edge != consumed).then_some(edge))
                .sum::<i8>()
                .signum(),
        };
        self.clear();
        sample
    }

    fn discard(&mut self) {
        self.directions();
        self.clear();
    }

    fn disconnected(&mut self, keyboard: Option<&Self>) {
        let previous = self.buttons;
        let previous_extra = self.extra;
        *self = keyboard.cloned().unwrap_or_default();
        for (button, previous) in self.buttons.iter_mut().zip(previous) {
            button.released |= previous.held && !button.held;
        }
        for (button, previous) in self.extra.iter_mut().zip(previous_extra) {
            button.released |= previous.held && !button.held;
        }
    }

    fn gather(&mut self, sample: Sample) {
        for (button, (down, pressed)) in self
            .buttons
            .iter_mut()
            .zip(sample.held.into_iter().zip(sample.pressed))
            .chain(
                self.extra
                    .iter_mut()
                    .zip(sample.extra_held.into_iter().zip(sample.extra_pressed)),
            )
        {
            button.pressed |= down && !button.held || pressed;
            button.released |= !down && button.held;
            button.held = down;
        }
        self.stick = quantize(sample.stick);
        self.c_stick = quantize(sample.c_stick);
        let held = self.held_directions();
        for (direction, held) in self.navigation.iter_mut().zip(held) {
            direction.gather(held);
        }
    }
}

/// Resolve latched edges and repeated directions into one shared menu action.
fn menu_input(
    buttons: &[BattleButton; 7],
    extra: &[BattleButton; 5],
    directions: [Direction; 6],
) -> SharedMenuInput {
    use MenuAction::*;
    let [confirm, cancel, secondary, menu, prev, next, _] = buttons.map(|b| b.pressed);
    let [_, _, position, scroll, x, y] = directions.map(|axis| axis.step);
    // Cancel wins; battle Details has priority over confirmation and navigation.
    [
        (cancel, Cancel),
        (extra[4].pressed, Details),
        (confirm, Confirm),
        (secondary, Alternate),
        (menu, Menu),
        (prev, PreviousTab),
        (next, NextTab),
        (position < 0, PreviousPosition),
        (position > 0, NextPosition),
        (scroll > 0, PageUp),
        (scroll < 0, PageDown),
        (y > 0, Up),
        (y < 0, Down),
        (x < 0, Left),
        (x > 0, Right),
    ]
    .into_iter()
    .find_map(|(active, action)| active.then_some(action))
}

#[derive(Clone, Copy, Default, Debug, PartialEq)]
struct ControllerSample {
    directions: [Direction; 6],
    attack: BattleButton,
    cancel: BattleButton,
    guard: BattleButton,
    open: BattleButton,
    delay_spell: BattleButton,
    target: BattleButton,
    unison: BattleButton,
    order: Option<QuickOrder>,
    start: BattleButton,
    menu: SharedMenuInput,
    stick: [i8; 2],
    cast_target_step: i8,
}
impl ControllerSample {
    /// Keep battle's priority and repeat clock, including stick position changes.
    /// Never merge another controller's buttons into a script's held state.
    fn raw_menu(&self) -> resonance_game::field::FieldInput {
        let pressed = [
            (Button::Accept, self.attack),
            (Button::Cancel, self.cancel),
            (Button::Ring, self.guard),
            (Button::Menu, self.open),
            (Button::PreviousPage, self.delay_spell),
            (Button::NextPage, self.target),
            (Button::Start, self.start),
        ];
        let [_, _, position, scroll, x, y] = self.directions;
        resonance_game::field::FieldInput {
            held_buttons: pressed
                .into_iter()
                .filter_map(|(button, state)| state.held.then_some(button))
                .collect(),
            pressed_buttons: pressed
                .into_iter()
                .filter_map(|(button, state)| state.pressed.then_some(button))
                .chain((x.pressed > 0).then_some(Button::Right))
                .chain((x.pressed < 0).then_some(Button::Left))
                .chain((y.pressed > 0).then_some(Button::Up))
                .chain((y.pressed < 0).then_some(Button::Down))
                .collect(),
            direction: [x.held.into(), y.held.into()],
            preview_direction: [position.held.into(), scroll.held.into()],
            position_pressed: [position.pressed < 0, position.pressed > 0],
            scroll_direction: scroll.held,
            scroll_pressed: [scroll.pressed > 0, scroll.pressed < 0],
            ..Default::default()
        }
    }

    fn selection(&self) -> [BattleButton; 4] {
        [self.attack, self.cancel, self.guard, self.open]
    }

    fn actor_input(
        &self,
        id: ActorId,
        actor: &Actor,
        activity: resonance_battle::Activity,
    ) -> Option<ControlInput> {
        if actor.side != Side::Party || actor.control == Control::Enemy {
            return None;
        }
        if actor.control != Control::Auto {
            return Some(ControlInput {
                stick: self.stick,
                horizontal_pressed: self.directions[0].pressed,
                vertical_pressed: self.directions[1].pressed,
                attack: self.attack,
                // Casting delay and finishers still use the held button.
                // All technique edges have already been resolved as bindings.
                technique: BattleButton {
                    held: self.cancel.held,
                    ..Default::default()
                },
                delay_spell: self.delay_spell,
                // Taunt is the same command when its EX skill is equipped and
                // the gauge is not full; the core applies those conditions.
                taunt: self.unison,
                guard: self.guard,
                target: self.target,
                target_step: self.directions[0].step,
                cast_target_step: self.cast_target_step,
                ..ControlInput::neutral(id)
            });
        }
        let rhythm = actor.equipment.casting.rhythm
            && matches!(activity, resonance_battle::Activity::Casting { .. });
        let charge = actor.equipment.control_ex.charge;
        let jump = actor.equipment.control_ex.double_jump
            && activity == resonance_battle::Activity::Jumping
            && self.directions[1].pressed > 0;
        if self.delay_spell == BattleButton::default()
            && !(rhythm && self.attack.pressed || charge || jump)
        {
            return None;
        }
        let mut input = ControlInput::neutral(id);
        input.delay_spell = self.delay_spell;
        input.attack.pressed = rhythm && self.attack.pressed;
        input.attack.held = charge && self.attack.held;
        if jump {
            input.vertical_pressed = self.directions[1].pressed;
        }
        Some(input)
    }
}

#[derive(Debug, Clone, PartialEq)]
struct Assignment {
    issuer: ActorId,
    caster: ActorId,
    technique: resonance_content::arte::document::Key,
}

/// One immutable sample is shared by command, results and actor readers.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Frame {
    slots: [ControllerSample; 4],
    connected: [bool; 4],
    assigned_artes: Vec<Assignment>,
}
impl Frame {
    pub fn unison_input(
        &self,
        actors: &[Actor],
        frame: Option<&resonance_battle::UnisonFrame>,
    ) -> Option<resonance_battle::UnisonInput> {
        if let Some(frame) = frame {
            let owner = actors.get(frame.initiator.index())?;
            let sample = &self.slots[owner.control_slot.index()];
            let pressed_slots = sample
                .selection()
                .iter()
                .enumerate()
                .fold(0, |bits, (slot, button)| {
                    bits | (u8::from(button.pressed) << slot)
                });
            return (pressed_slots != 0)
                .then_some(resonance_battle::UnisonInput::Select { pressed_slots });
        }
        actors.iter().enumerate().find_map(|(index, actor)| {
            (actor.side == Side::Party
                && matches!(actor.control, Control::Manual | Control::SemiAuto)
                && self.slots[actor.control_slot.index()].unison.pressed)
                .then(|| {
                    resonance_battle::UnisonInput::Activate(ActorId::from_index(index).unwrap())
                })
        })
    }

    pub fn confirm(&self) -> bool {
        self.slots[0].attack.pressed
    }

    pub fn cook(&self) -> bool {
        self.slots[0].guard.pressed
    }

    pub fn order(&self) -> Option<QuickOrder> {
        self.slots.iter().find_map(|sample| sample.order)
    }

    pub fn command_input(&self, owner: Option<ControllerPort>, actors: &[Actor]) -> CommandInput {
        let controller = owner.or_else(|| {
            actors.iter().find_map(|actor| {
                let slot = actor.control_slot;
                (actor.side == Side::Party
                    && (matches!(actor.control, Control::Manual | Control::SemiAuto)
                        || slot == ControllerPort::One)
                    && self.slots[slot.index()].open.pressed)
                    .then_some(slot)
            })
        });
        let Some(controller) = controller else {
            return CommandInput {
                connected: self.connected,
                ..Default::default()
            };
        };
        let sample = self.slots[controller.index()];
        let step = sample.directions[0].step;
        CommandInput {
            controller,
            connected: self.connected,
            open: sample.open,
            confirm_a: sample.attack,
            cancel_b: sample.cancel,
            cancel_y: sample.open,
            control_mode: sample.start.pressed,
            change_character: sample.unison.pressed,
            formation: sample.delay_spell.pressed || sample.target.pressed,
            picker_directions: match step {
                -1 => 1,
                1 => 2,
                _ => 0,
            },
            raw_menu: sample.raw_menu(),
            shared_menu: sample.menu,
            step,
        }
    }

    pub fn actor_inputs<'a>(
        &self,
        actors: impl IntoIterator<Item = (ActorId, &'a Actor, resonance_battle::Activity)>,
        resolve: impl Fn(
            &resonance_content::arte::document::Key,
        ) -> anyhow::Result<resonance_battle::TechniqueId>,
    ) -> anyhow::Result<Vec<ControlInput>> {
        let mut inputs = Vec::new();
        for (id, actor, activity) in actors {
            let mut input = self.slots[actor.control_slot.index()].actor_input(id, actor, activity);
            if let Some(input) = &mut input
                && matches!(actor.control, Control::Manual | Control::SemiAuto)
                && let Some(assignment) = self.assigned_artes.iter().find(|a| a.issuer == id)
            {
                let technique = resolve(&assignment.technique)?;
                if assignment.caster == id {
                    input.assigned_arte = Some(technique);
                } else {
                    input.assigned_assist = Some((assignment.caster, technique));
                }
            }
            inputs.extend(input);
        }
        Ok(inputs)
    }
}

/// Gamepads claim slots on controller input, then retain them through query
/// reordering and other pads disconnecting. Consumer HID devices can be exposed
/// as idle gamepads and must not reserve the leader's port.
/// Keyboard always shares the first controller slot.
#[derive(Resource, Default, Clone)]
pub(super) struct Controls {
    slots: [LocalControls; 4],
    pads: [Option<Entity>; 4],
    keyboard: LocalControls,
    assigned_artes: Vec<Assignment>,
    held_bindings: crate::input::HeldBindings,
    consumed_inputs: [BTreeSet<PhysicalInput>; 4],
    keyboard_presses: BTreeMap<PhysicalInput, bool>,
    pad_presses: BTreeMap<Entity, BTreeMap<PhysicalInput, bool>>,
}
impl Controls {
    pub(super) fn devices(&self) -> [Option<Entity>; 4] {
        self.pads
    }

    pub fn clear(&mut self) {
        self.keyboard.clear();
        for slot in &mut self.slots {
            slot.clear();
        }
    }

    pub fn reset(&mut self) {
        for slot in self
            .slots
            .iter_mut()
            .chain(std::iter::once(&mut self.keyboard))
        {
            slot.navigation = [DirectionRepeat::default(); 6];
            slot.discard();
        }
    }

    pub fn discard(&mut self) {
        self.assigned_artes.clear();
        self.keyboard.discard();
        for slot in &mut self.slots {
            slot.discard();
        }
    }

    pub fn sample(&mut self) -> Frame {
        self.keyboard.discard();
        Frame {
            slots: self.slots.each_mut().map(LocalControls::sample),
            connected: self.pads.map(|pad| pad.is_some()),
            assigned_artes: std::mem::take(&mut self.assigned_artes),
        }
    }

    /// Bound inputs take priority only in ordinary combat. Keep their held
    /// components consumed until release, so finishing a chord cannot synthesize
    /// an attack, menu press or guard from its remaining keys. Movement modifiers
    /// retain their normal values, and a context switch does not create fresh presses.
    fn route_artes(
        &mut self,
        port: usize,
        physical: PhysicalState,
        map: &Keymap,
        resolution: crate::input::ArteResolution<'_>,
        accepting: bool,
    ) -> PhysicalState {
        if !accepting {
            self.assigned_artes.clear();
        }
        let consumed = &mut self.consumed_inputs[port];
        physical.retain_held(consumed);
        if accepting {
            consumed.extend(resolution.consumed);
        }
        if accepting
            && let Some(selected) = resolution.selected
            && !self
                .assigned_artes
                .iter()
                .any(|a| a.issuer == selected.actor || a.caster == selected.caster)
        {
            self.assigned_artes.push(Assignment {
                issuer: selected.actor,
                caster: selected.caster,
                technique: selected.binding.technique.clone(),
            });
        }
        // Arte chords use the dominant direction of each stick. A diagonal
        // that triggers an Up shortcut also claims that stick's sideways tilt.
        use resonance_content::input::AxisDirection::*;
        let mut cast_consumed = consumed.clone();
        for axes in [
            [LeftLeft, LeftRight, LeftDown, LeftUp],
            [RightLeft, RightRight, RightDown, RightUp],
        ] {
            let axes = axes.map(PhysicalInput::Axis);
            if axes.iter().any(|axis| consumed.contains(axis)) {
                cast_consumed.extend(axes);
            }
        }
        let mut filtered = physical.without(&cast_consumed);
        let slot = &mut self.slots[port];
        if !consumed.is_empty() || slot.consumed_cast_edges != [0; 2] {
            let horizontal =
                |state: &PhysicalState| Vec2::new(state.movement(map).x, state.camera(map).x);
            let held = horizontal(&physical);
            let unbound = horizontal(&filtered);
            // The inputs claimed by the chord still own a latched edge when the
            // stick relaxes below the navigation threshold before combat steps.
            let claimed = held - unbound;
            let held = quantize(held).map(direction);
            let unbound = quantize(unbound).map(direction);
            for (stick, axis) in [0, 2].into_iter().enumerate() {
                let sign = claimed[stick].signum() as i8;
                if claimed[stick] != 0. && unbound[stick] != sign {
                    slot.consumed_cast_edges[stick] = sign;
                } else if held[stick] != 0 && held[stick] != slot.navigation[axis].held {
                    slot.consumed_cast_edges[stick] = 0;
                }
            }
        }
        for axis in cast_consumed.difference(consumed) {
            filtered.restore_input(&physical, axis);
        }
        for action in [
            StandardAction::MoveLeft,
            StandardAction::MoveRight,
            StandardAction::MoveDown,
            StandardAction::MoveUp,
        ] {
            for input in map.get(action) {
                filtered.restore_input(&physical, input);
            }
        }
        // An earlier render can have latched a normal-action edge before the
        // complete chord arrived. Cancel that pending edge too.
        let buttons = slot.buttons.iter_mut().zip(StandardAction::BATTLE);
        for (button, action) in buttons.chain(slot.extra.iter_mut().zip(EXTRA_ACTIONS)) {
            if map.get(action).iter().any(|i| consumed.contains(i))
                && !filtered.down(map, action)
                && !filtered.edge(map, action)
            {
                button.pressed = false;
            }
        }
        filtered
    }

    fn menu_inputs(&self, port: usize) -> impl Iterator<Item = &PhysicalInput> + Clone {
        (port == 0)
            .then_some(&self.keyboard_presses)
            .into_iter()
            .chain(self.pads[port].and_then(|pad| self.pad_presses.get(&pad)))
            .flatten()
            .filter_map(|(input, menu)| menu.then_some(input))
    }

    fn assign_pads(&mut self, connected: &[Entity]) {
        for (index, pad) in self.pads.iter_mut().enumerate() {
            if pad.is_some_and(|entity| !connected.contains(&entity)) {
                *pad = None;
                self.slots[index].disconnected((index == 0).then_some(&self.keyboard));
            }
        }
        let mut incoming = connected.to_vec();
        incoming.sort_unstable_by_key(|entity| entity.to_bits());
        for entity in incoming {
            if self.pads.contains(&Some(entity)) {
                continue;
            }
            if let Some(slot) = self.pads.iter_mut().find(|slot| slot.is_none()) {
                *slot = Some(entity);
            }
        }
    }
}

const EXTRA_ACTIONS: [StandardAction; 5] = [
    StandardAction::OrderLeft,
    StandardAction::OrderRight,
    StandardAction::OrderCancel,
    StandardAction::OrderUp,
    StandardAction::Start,
];

#[derive(Clone, Copy, Default)]
struct Sample {
    held: [bool; 7],
    pressed: [bool; 7],
    extra_held: [bool; 5],
    extra_pressed: [bool; 5],
    stick: Vec2,
    c_stick: Vec2,
}
impl Sample {
    fn physical(physical: &PhysicalState, map: &Keymap) -> Self {
        Sample {
            held: StandardAction::BATTLE.map(|a| physical.down(map, a)),
            pressed: StandardAction::BATTLE.map(|a| physical.edge(map, a)),
            extra_held: EXTRA_ACTIONS.map(|a| physical.down(map, a)),
            extra_pressed: EXTRA_ACTIONS.map(|a| physical.edge(map, a)),
            stick: physical.movement(map),
            c_stick: physical.camera(map),
        }
    }
}
fn quantize(stick: Vec2) -> [i8; 2] {
    (stick / STICK_SATURATION)
        .clamp(Vec2::NEG_ONE, Vec2::ONE)
        .to_array()
        .map(|value| {
            let value = (value * STICK_RANGE).round() as i8;
            if value.abs() < STICK_CENTER_TOLERANCE {
                0
            } else {
                value
            }
        })
}

/// Name the controls in the same signed units used by movement and menu
/// navigation. Vertical movement wins diagonals as on the original controller.
pub(crate) fn arte_actions(
    physical: &PhysicalState,
    map: &Keymap,
) -> [Option<resonance_content::input::ArteAction>; 3] {
    use resonance_content::{characters::Direction, input::ArteAction::*};
    let movement = match Direction::from_input(quantize(physical.movement(map))) {
        Direction::Neutral => None,
        Direction::Up => Some(MoveUp),
        Direction::Down => Some(MoveDown),
        Direction::Side => Some(MoveHorizontal),
    };
    let camera = match direction(quantize(physical.camera(map))[1]) {
        1 => Some(CameraUp),
        -1 => Some(CameraDown),
        _ => None,
    };
    let tech =
        physical.down(map, StandardAction::Cancel) || physical.edge(map, StandardAction::Cancel);
    [tech.then_some(Tech), movement, camera]
}

pub(super) fn gather(
    keys: Res<ButtonInput<KeyCode>>,
    pads: Query<(Entity, &Gamepad)>,
    mut controls: ResMut<Controls>,
    session: Option<Res<crate::new_game::Session>>,
    preferences: Option<Res<crate::config::Preferences>>,
    mut owner: Option<ResMut<super::Owner>>,
) {
    let settings = crate::input::settings(session.as_deref(), preferences.as_deref());
    let map = &settings.keymap;
    let keyboard_physical = PhysicalState::keyboard(&keys);
    controls
        .keyboard
        .gather(Sample::physical(&keyboard_physical, map));
    let connected: Vec<_> = pads
        .iter()
        .filter(|(entity, pad)| {
            controls.pads.contains(&Some(*entity))
                || pad
                    .get_pressed()
                    .any(|button| !matches!(button, GamepadButton::Other(_)))
                || pad.left_stick().abs().max_element() > 0.3
                || pad.right_stick().abs().max_element() > 0.3
        })
        .map(|(entity, _)| entity)
        .collect();
    controls.assign_pads(&connected);
    let menu_port = owner
        .as_ref()
        .and_then(|o| {
            if let super::Phase::Scene(scene) = &o.phase {
                scene.lifecycle.command_controller()
            } else {
                None
            }
        })
        .map(|port| port.index());
    let mut physical_ports: [_; 4] = std::array::from_fn(|_| PhysicalState::default());
    keyboard_physical.track_menu_presses(&mut controls.keyboard_presses, menu_port.is_some());
    physical_ports[0] = keyboard_physical;
    // A pad can begin a partial tilt before its first button press claims a
    // port. Track every device even while the Tech recorder owns the menu.
    controls.pad_presses.retain(|pad, _| pads.contains(*pad));
    for (entity, pad) in &pads {
        let physical = PhysicalState::gamepad(pad);
        physical.track_menu_presses(
            controls.pad_presses.entry(entity).or_default(),
            menu_port.is_some(),
        );
        if let Some(port) = controls.pads.iter().position(|pad| *pad == Some(entity)) {
            physical_ports[port].merge(&physical);
        }
    }
    if let Some(owner) = &mut owner
        && let super::Phase::Scene(scene) = &mut owner.phase
        && let Some(candidate) = &mut scene.candidate
        && candidate.capturing_arte_binding()
        && candidate
            .capture_arte_binding(&physical_ports[menu_port.unwrap_or(0)].capture_inputs(map))
    {
        controls.discard();
        // Discard recorder buttons as well as their pending edges.
        for slot in &mut controls.slots {
            *slot = LocalControls::default();
        }
        scene.published_tick = None;
        return;
    }
    let mut held_bindings = BTreeSet::new();
    for (index, mut physical) in physical_ports.into_iter().enumerate() {
        if let Some(owner) = &owner
            && let super::Phase::Scene(scene) = &owner.phase
            && let Some(candidate) = &scene.candidate
        {
            let party = candidate.persistent_party();
            let member = |id: ActorId| party.member(scene.characters.get(id.index())?);
            let mut resolution = crate::input::resolve_arte_bindings(
                index,
                &physical,
                controls.menu_inputs(index),
                &controls.held_bindings,
                map,
                ArteRoster {
                    actors: scene.core.actors(),
                    characters: &scene.characters,
                },
                |id| {
                    let owner = member(id)?;
                    Some(owner.active_bindings().filter(move |binding| {
                        party.active_binding_caster(owner, binding).is_some()
                    }))
                },
            );
            // A movement remap can make two recordings match. Keep the
            // inputs latched, but never choose a command by insertion order.
            resolution.selected = resolution.selected.filter(|cast| {
                let chord = &cast.binding.chord;
                chord.is_logical()
                    || member(cast.actor)
                        .is_some_and(|owner| owner.recording_for_chord(chord, map).is_ok())
            });
            held_bindings.append(&mut resolution.active);
            let accepting = menu_port.is_none()
                && scene.lifecycle.event().is_none()
                && scene.state == super::SceneState::Active
                && scene.core.phase() == resonance_battle::BattlePhase::Combat
                && !scene.core.is_paused()
                && scene
                    .frame
                    .as_ref()
                    .is_none_or(|frame| frame.unison.is_none());
            physical = controls.route_artes(index, physical, map, resolution, accepting);
        }
        controls.slots[index].gather(Sample::physical(&physical, map));
    }
    controls.held_bindings = held_bindings;
}

#[cfg(test)]
mod tests {
    use super::*;
    use resonance_content::input::{ArteBinding, InputChord};

    fn input_app() -> App {
        let mut app = App::new();
        app.init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<Controls>()
            .add_systems(Update, gather);
        app
    }

    fn key_frame(app: &mut App, keys: &[KeyCode]) -> Frame {
        let mut input = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        input.reset_all();
        for &key in keys {
            input.press(key);
        }
        app.update();
        app.world_mut().resource_mut::<Controls>().sample()
    }

    #[test]
    fn consumer_hid_does_not_reserve_a_battle_controller_port() {
        let mut app = input_app();
        let hid = app.world_mut().spawn(Gamepad::default()).id();
        let controller = app.world_mut().spawn(Gamepad::default()).id();
        app.update();
        assert_eq!(app.world().resource::<Controls>().devices(), [None; 4]);
        let mut idle_pad = app.world_mut().get_mut::<Gamepad>(hid).unwrap();
        idle_pad.digital_mut().press(GamepadButton::Other(123));
        idle_pad.analog_mut().set(GamepadAxis::LeftStickX, 0.25);
        app.update();
        let controls = app.world().resource::<Controls>();
        assert_eq!(controls.devices(), [None; 4]);
        // This tilt is large enough for an arte but too small to claim a port.
        let right = PhysicalInput::Axis(resonance_content::input::AxisDirection::LeftRight);
        assert!(controls.pad_presses[&hid].contains_key(&right));

        let mut pad = app.world_mut().get_mut::<Gamepad>(controller).unwrap();
        pad.analog_mut().set(GamepadAxis::LeftStickX, 1.);
        pad.digital_mut().press(GamepadButton::South);
        app.update();
        let controls = &mut app.world_mut().resource_mut::<Controls>();
        assert_eq!(controls.devices(), [Some(controller), None, None, None]);
        let frame = controls.sample();
        let leader = actor(ControllerPort::One, Control::Manual);
        let inputs = inputs(&frame, &[leader]);
        assert_eq!(inputs[0].stick, [70, 0]);
        assert!(inputs[0].attack.pressed);

        let mut pad = app.world_mut().get_mut::<Gamepad>(controller).unwrap();
        pad.analog_mut().set(GamepadAxis::LeftStickX, 0.);
        pad.digital_mut().reset_all();
        app.update();
        assert_eq!(
            app.world().resource::<Controls>().devices()[0],
            Some(controller)
        );
        let second = app.world_mut().spawn(Gamepad::default()).id();
        app.world_mut()
            .get_mut::<Gamepad>(second)
            .unwrap()
            .digital_mut()
            .press(GamepadButton::East);
        app.update();
        assert_eq!(
            app.world().resource::<Controls>().devices(),
            [Some(controller), Some(second), None, None]
        );
    }

    fn actor(slot: ControllerPort, control: Control) -> Actor {
        let mut actor = crate::test_support::actor(Side::Party, 100, 20);
        actor.control = control;
        actor.control_slot = slot;
        actor
    }

    fn inputs(frame: &Frame, actors: &[Actor]) -> Vec<ControlInput> {
        frame
            .actor_inputs(
                actors.iter().enumerate().map(|(index, actor)| {
                    (
                        ActorId::from_index(index).unwrap(),
                        actor,
                        resonance_battle::Activity::Idle,
                    )
                }),
                resolve_arte,
            )
            .unwrap()
    }

    fn resolve_arte(
        key: &resonance_content::arte::document::Key,
    ) -> anyhow::Result<resonance_battle::TechniqueId> {
        anyhow::ensure!(
            key.as_str() == "battle/artes/assigned",
            "unknown fixture arte"
        );
        Ok(resonance_battle::TechniqueId(0))
    }

    fn routed_frame(
        controls: &mut Controls,
        keys: &mut ButtonInput<KeyCode>,
        bindings: &[ArteBinding],
        accepting: bool,
    ) -> Frame {
        let physical = PhysicalState::keyboard(keys);
        keys.clear();
        routed_sample(
            controls,
            physical,
            &Default::default(),
            bindings,
            !accepting,
            accepting,
        )
    }

    fn routed_sample(
        controls: &mut Controls,
        physical: PhysicalState,
        map: &Keymap,
        bindings: &[ArteBinding],
        menu_open: bool,
        accepting: bool,
    ) -> Frame {
        let actor = actor(ControllerPort::One, Control::Manual);
        gather_routed_sample(
            controls,
            physical,
            map,
            (std::slice::from_ref(&actor), bindings),
            &[],
            menu_open,
            accepting,
        );
        controls.sample()
    }

    fn gather_routed_sample(
        controls: &mut Controls,
        physical: PhysicalState,
        map: &Keymap,
        (actors, bindings): (&[Actor], &[ArteBinding]),
        roster: &[resonance_content::characters::Key],
        menu_open: bool,
        accepting: bool,
    ) {
        physical.track_menu_presses(&mut controls.keyboard_presses, menu_open);
        let resolution = crate::input::resolve_arte_bindings(
            0,
            &physical,
            controls.menu_inputs(0),
            &controls.held_bindings,
            map,
            ArteRoster {
                actors,
                characters: roster,
            },
            |_| Some(bindings),
        );
        let active = resolution.active.clone();
        let filtered = controls.route_artes(0, physical, map, resolution, accepting);
        controls.slots[0].gather(Sample::physical(&filtered, map));
        controls.held_bindings = active;
    }
    fn binding(keys: &[&str]) -> ArteBinding {
        ArteBinding {
            caster: None,
            technique: resonance_content::arte::document::Key::new("battle/artes/assigned")
                .unwrap(),
            chord: InputChord(
                keys.iter()
                    .map(|key| PhysicalInput::Key((*key).into()))
                    .collect(),
            ),
        }
    }
    #[test]
    fn unbound_directions_do_not_fire_neutral_artes_even_when_released() {
        let mut controls = Controls::default();
        let mut keys = ButtonInput::default();
        let bindings = [binding(&["F11"])];
        keys.press(KeyCode::F11);
        keys.press(KeyCode::ArrowRight);
        assert!(
            routed_frame(&mut controls, &mut keys, &bindings, true)
                .assigned_artes
                .is_empty()
        );
        keys.release(KeyCode::ArrowRight);
        assert!(
            routed_frame(&mut controls, &mut keys, &bindings, true)
                .assigned_artes
                .is_empty()
        );
        keys.release(KeyCode::F11);
        routed_frame(&mut controls, &mut keys, &bindings, true);
        keys.press(KeyCode::F11);
        assert_eq!(
            routed_frame(&mut controls, &mut keys, &bindings, true)
                .assigned_artes
                .len(),
            1
        );
    }
    #[test]
    fn cancel_is_an_arte_in_combat_and_cancel_in_menus() {
        let mut controls = Controls::default();
        let mut keys = ButtonInput::default();
        let bindings = [binding(&["Escape"])];
        keys.press(KeyCode::Escape);
        let combat = routed_frame(&mut controls, &mut keys, &bindings, true);
        assert_eq!(combat.assigned_artes.len(), 1);
        assert!(!combat.slots[0].cancel.pressed);

        let held = routed_frame(&mut controls, &mut keys, &bindings, false);
        assert!(!held.slots[0].cancel.pressed && !held.slots[0].selection()[1].pressed);
        // The release and re-press both arrive on the render that closes the menu.
        keys.release(KeyCode::Escape);
        keys.press(KeyCode::Escape);
        let menu = routed_frame(&mut controls, &mut keys, &bindings, false);
        assert_eq!(menu.slots[0].menu, Some(MenuAction::Cancel));
        assert!(menu.slots[0].selection()[1].pressed);
        assert!(menu.assigned_artes.is_empty());

        let resumed = routed_frame(&mut controls, &mut keys, &bindings, true);
        assert!(resumed.assigned_artes.is_empty());
        keys.release(KeyCode::Escape);
        keys.press(KeyCode::Escape);
        keys.release(KeyCode::Escape);
        let fresh = routed_frame(&mut controls, &mut keys, &bindings, true);
        assert_eq!(fresh.assigned_artes.len(), 1);
    }
    #[test]
    fn a_menu_chord_needs_a_fresh_combat_input() {
        let bindings = [binding(&["Escape", "KeyD"])];
        let mut controls = Controls::default();
        let mut keys = ButtonInput::default();
        keys.press(KeyCode::Escape);
        keys.press(KeyCode::KeyD);
        let closing = routed_frame(&mut controls, &mut keys, &bindings, false);
        assert_eq!(closing.slots[0].menu, Some(MenuAction::Cancel));
        keys.press(KeyCode::ArrowRight);
        let resumed = routed_frame(&mut controls, &mut keys, &bindings, true);
        assert!(resumed.assigned_artes.is_empty());
        assert!(resumed.slots[0].stick[0] > 0);
        keys.release(KeyCode::ArrowRight);
        keys.release(KeyCode::Escape);
        keys.press(KeyCode::Escape);
        let fresh = routed_frame(&mut controls, &mut keys, &bindings, true);
        assert_eq!(fresh.assigned_artes.len(), 1);

        // Switching to an eligible alias cannot repeat the arte while Escape stays held.
        routed_frame(&mut controls, &mut keys, &bindings, true);
        keys.press(KeyCode::ArrowRight);
        let held = routed_frame(&mut controls, &mut keys, &bindings, true);
        assert!(held.assigned_artes.is_empty());

        // Escape now comes from combat. A fresh alias for the menu direction
        // can finish the chord even while the original movement key stays held.
        keys.release(KeyCode::ArrowRight);
        keys.release(KeyCode::KeyD);
        routed_frame(&mut controls, &mut keys, &bindings, true);
        keys.press(KeyCode::KeyD);
        routed_frame(&mut controls, &mut keys, &bindings, false);
        let resumed = routed_frame(&mut controls, &mut keys, &bindings, true);
        assert!(resumed.assigned_artes.is_empty());
        keys.press(KeyCode::ArrowRight);
        let fresh = routed_frame(&mut controls, &mut keys, &bindings, true);
        assert_eq!(fresh.assigned_artes.len(), 1);
    }

    #[test]
    fn a_fresh_arte_button_uses_a_stick_held_across_menu_close() {
        use resonance_content::input::AxisDirection;

        let map = Keymap::default();
        let right = PhysicalInput::Axis(AxisDirection::LeftRight);
        let button = PhysicalInput::Button("East".into());
        let bindings =
            [(66, vec![button.clone()]), (67, vec![button, right])].map(|(technique, inputs)| {
                ArteBinding {
                    caster: None,
                    technique: resonance_content::arte::document::Key::new(format!(
                        "battle/artes/test-{technique}"
                    ))
                    .unwrap(),
                    chord: InputChord(inputs),
                }
            });
        let mut controls = Controls::default();
        let mut pad = Gamepad::default();
        for (tilt, owns_menu, button_down, expected) in [
            // A tilt that began in combat remains available after the menu.
            (0.9, false, false, None),
            (0.9, true, false, None),
            (0.9, false, true, Some(67)),
            (0., false, false, None),
            // The first B closes the menu. Only the second B uses the held tilt.
            (0.4, true, true, None),
            (0.4, false, true, None),
            (0.4, false, false, None),
            (0.4, false, true, Some(67)),
            (0.9, false, true, None),
            (0., false, false, None),
            (0., false, true, Some(66)),
            (0.4, false, true, Some(67)),
        ] {
            pad.analog_mut().set(GamepadAxis::LeftStickX, tilt);
            pad.digital_mut().clear();
            if button_down {
                pad.digital_mut().press(GamepadButton::East);
            } else {
                pad.digital_mut().release(GamepadButton::East);
            }
            let physical = PhysicalState::gamepad(&pad);
            let frame = routed_sample(
                &mut controls,
                physical,
                &map,
                &bindings,
                owns_menu,
                !owns_menu,
            );
            if owns_menu && button_down {
                assert!(
                    frame
                        .command_input(Some(ControllerPort::One), &[])
                        .cancel_b
                        .pressed
                );
            }
            assert_eq!(
                frame.assigned_artes.first().map(|a| a.technique.clone()),
                expected.map(|id| resonance_content::arte::document::Key::new(format!(
                    "battle/artes/test-{id}"
                ))
                .unwrap()),
                "tilt {tilt}"
            );
        }
    }

    #[test]
    fn protected_single_inputs_keep_their_normal_combat_actions() {
        for (key, name, action) in [
            (KeyCode::Space, "Space", StandardAction::Confirm),
            (KeyCode::KeyX, "KeyX", StandardAction::Alternate),
            (KeyCode::Tab, "Tab", StandardAction::Menu),
            (KeyCode::KeyQ, "KeyQ", StandardAction::Previous),
            (KeyCode::KeyE, "KeyE", StandardAction::Next),
            (KeyCode::KeyZ, "KeyZ", StandardAction::Skit),
            (KeyCode::Home, "Home", StandardAction::Start),
            (KeyCode::KeyD, "KeyD", StandardAction::MoveRight),
            (KeyCode::KeyW, "KeyW", StandardAction::MoveUp),
            (KeyCode::Digit1, "Digit1", StandardAction::OrderLeft),
            (KeyCode::Digit3, "Digit3", StandardAction::OrderRight),
            (KeyCode::Digit0, "Digit0", StandardAction::OrderCancel),
            (KeyCode::Digit2, "Digit2", StandardAction::OrderUp),
        ] {
            let mut keys = ButtonInput::default();
            let mut controls = Controls::default();
            keys.press(key);
            let frame = routed_frame(&mut controls, &mut keys, &[binding(&[name])], true);
            assert!(
                frame.assigned_artes.is_empty(),
                "{action:?} must not be stolen by an invalid binding"
            );
            let sample = frame.slots[0];
            assert!(
                match action {
                    StandardAction::Confirm => sample.attack.pressed,
                    StandardAction::Alternate => sample.guard.pressed,
                    StandardAction::Menu => sample.open.pressed,
                    StandardAction::Previous => sample.delay_spell.pressed,
                    StandardAction::Next => sample.target.pressed,
                    StandardAction::Skit => sample.unison.pressed,
                    StandardAction::Start => sample.menu == Some(MenuAction::Details),
                    StandardAction::MoveRight => sample.stick[0] > 0,
                    StandardAction::MoveUp => sample.stick[1] > 0,
                    _ => sample.order.is_some(),
                },
                "{action:?} lost its normal behavior"
            );
        }
    }
    #[test]
    fn combos_keep_movement_and_unrelated_actions_without_retriggering_on_release() {
        let mut controls = Controls::default();
        let mut keys = ButtonInput::default();
        let bindings = [binding(&["Space", "KeyD"])];
        let mut map = Keymap::default();
        map.assign(StandardAction::MoveRight, PhysicalInput::Key("KeyD".into()));
        map.assign(
            StandardAction::Alternate,
            PhysicalInput::Key("ArrowRight".into()),
        );
        map.validate().unwrap();
        let route = |controls: &mut Controls, keys: &mut ButtonInput<KeyCode>, accepting: bool| {
            let physical = PhysicalState::keyboard(keys);
            keys.clear();
            routed_sample(controls, physical, &map, &bindings, !accepting, accepting)
        };

        keys.press(KeyCode::Escape);
        keys.press(KeyCode::KeyD);
        route(&mut controls, &mut keys, false);
        keys.press(KeyCode::Space);
        // Simulate multiple renders before a fixed update: Attack is already latched.
        controls.slots[0].gather(Sample::physical(&PhysicalState::keyboard(&keys), &map));
        keys.clear();
        // D is still held from the menu. A supplies the horizontal direction.
        keys.press(KeyCode::KeyA);
        keys.press(KeyCode::ArrowRight);
        let combo = route(&mut controls, &mut keys, true);
        assert_eq!(combo.assigned_artes.len(), 1);
        assert!(!combo.slots[0].attack.pressed && !combo.slots[0].attack.held);
        assert!(
            combo.slots[0].guard.pressed,
            "unrelated Guard remains usable"
        );
        keys.release(KeyCode::KeyD);
        let moving = route(&mut controls, &mut keys, true);
        assert!(moving.slots[0].stick[0] < 0 && moving.slots[0].guard.held);
        keys.release(KeyCode::ArrowRight);
        keys.release(KeyCode::KeyA);
        let released_modifier = route(&mut controls, &mut keys, true);
        assert!(
            !released_modifier.slots[0].attack.pressed && !released_modifier.slots[0].attack.held
        );
        keys.release(KeyCode::Space);
        route(&mut controls, &mut keys, true);
        keys.press(KeyCode::Space);
        assert!(
            route(&mut controls, &mut keys, true).slots[0]
                .attack
                .pressed
        );
        keys.press(KeyCode::KeyD);
        keys.press(KeyCode::Enter);
        let alternate = route(&mut controls, &mut keys, true);
        assert!(
            alternate.slots[0].attack.pressed,
            "a different Attack binding still works"
        );
    }

    #[test]
    fn a_bound_stick_orders_an_arte_without_moving_the_cast_cursor() {
        use GamepadAxis::{LeftStickX, LeftStickY, RightStickX, RightStickY};
        use resonance_content::input::AxisDirection::*;

        let map = Default::default();
        let party = [
            actor(ControllerPort::One, Control::Manual),
            actor(ControllerPort::Two, Control::Auto),
        ];
        let names = ["lloyd", "genis"].map(|name| {
            resonance_content::characters::Key::new(format!("characters/{name}")).unwrap()
        });
        for (axis, vertical, direction, final_tilt, other_tap) in [
            (LeftStickX, None, LeftRight, 0.75, 0),
            (RightStickX, None, RightRight, 0.75, 0),
            (LeftStickX, Some(LeftStickY), LeftUp, 0.75, 0),
            (RightStickX, Some(RightStickY), RightUp, 0.75, 0),
            // The bound tilt can relax before the button press. A tap of the other stick still counts.
            (LeftStickX, None, LeftRight, 0.4, 0),
            (RightStickX, None, RightRight, 0.4, -1),
        ] {
            let bindings = [ArteBinding {
                caster: Some(names[1].clone()),
                technique: resonance_content::arte::document::Key::new("battle/artes/assigned")
                    .unwrap(),
                chord: InputChord(vec![
                    PhysicalInput::Button("East".into()),
                    PhysicalInput::Axis(direction),
                ]),
            }];
            let mut controls = Controls::default();
            let mut pad = Gamepad::default();
            if let Some(vertical) = vertical {
                pad.analog_mut().set(vertical, 1.);
            }
            // Order the other party member while continuing the player's own chant.
            let other = if axis == LeftStickX {
                RightStickX
            } else {
                LeftStickX
            };
            for (tilt, tap, button) in [(0.75, other_tap, false), (final_tilt, 0, true)] {
                pad.analog_mut().set(axis, tilt);
                pad.analog_mut().set(other, f32::from(tap));
                if button {
                    pad.digital_mut().press(GamepadButton::East);
                }
                gather_routed_sample(
                    &mut controls,
                    PhysicalState::gamepad(&pad),
                    &map,
                    (&party, &bindings),
                    &names,
                    false,
                    true,
                );
            }
            let frame = controls.sample();
            let inputs = inputs(&frame, &party);
            assert_eq!(
                inputs[0].assigned_assist,
                Some((
                    ActorId::from_index(1).unwrap(),
                    resonance_battle::TechniqueId(0)
                ))
            );
            assert_eq!(
                inputs[0].cast_target_step, other_tap,
                "{direction:?} at {final_tilt}"
            );
            if axis == LeftStickX {
                assert!(inputs[0].stick[0] > 0);
            }
        }
    }
    #[test]
    fn contextual_controls_never_execute_arte_bindings_or_consume_their_buttons() {
        let mut controls = Controls::default();
        let mut keys = ButtonInput::default();
        keys.press(KeyCode::Space);
        keys.press(KeyCode::KeyD);
        // Unison uses the face buttons even when a combat chord matches.
        let menu_open = false;
        let accepting = false;
        let frame = routed_sample(
            &mut controls,
            PhysicalState::keyboard(&keys),
            &Default::default(),
            &[binding(&["Space", "KeyD"])],
            menu_open,
            accepting,
        );
        assert!(
            controls
                .held_bindings
                .contains(&(0, binding(&["Space", "KeyD"]).chord.0))
        );
        assert!(frame.assigned_artes.is_empty());
        assert!(frame.slots[0].attack.pressed);
        assert!(frame.slots[0].selection()[0].pressed);
        assert!(frame.slots[0].stick[0] > 0);
    }

    #[test]
    fn battle_direction_taps_survive_until_fixed_update() {
        for (stick, c_stick, left, expected) in [
            (Vec2::NEG_X, Vec2::ZERO, false, MenuAction::Left),
            (Vec2::Y, Vec2::ZERO, false, MenuAction::Up),
            (Vec2::ZERO, Vec2::X, false, MenuAction::NextPosition),
            (Vec2::ZERO, Vec2::NEG_Y, false, MenuAction::PageDown),
            (Vec2::ZERO, Vec2::ZERO, true, MenuAction::Left),
        ] {
            let mut sample = Sample {
                stick,
                c_stick,
                ..default()
            };
            sample.extra_held[0] = left;
            let mut controls = LocalControls::default();
            controls.gather(sample);
            let predicted = controls.clone().sample();
            assert_eq!(predicted.menu, Some(expected));
            for _ in 0..60 {
                controls.gather(Sample::default());
                assert_eq!(controls.clone().sample().menu, Some(expected));
            }
            let actual = controls.sample();
            assert_eq!(actual.menu, predicted.menu);
            assert_eq!(
                actual.directions.map(|d| d.pressed),
                predicted.directions.map(|d| d.pressed)
            );
            for _ in 0..60 {
                assert_eq!(controls.sample().menu, None);
            }
            controls.gather(sample);
            controls.discard();
            controls.gather(Sample::default());
            assert_eq!(controls.sample().menu, None);
        }
    }

    #[test]
    fn position_taps_survive_higher_priority_actions_but_do_not_repeat() {
        for (stick, action, pressed) in [
            (Vec2::NEG_X, MenuAction::PreviousPosition, [true, false]),
            (Vec2::X, MenuAction::NextPosition, [false, true]),
        ] {
            let mut controls = LocalControls::default();
            controls.gather(Sample {
                c_stick: stick,
                ..Default::default()
            });
            let mut tap = controls.clone();
            tap.gather(Sample::default());
            tap.buttons[0].pressed = true;
            let first = tap.sample();
            assert_eq!(first.menu, Some(MenuAction::Confirm));
            assert_eq!(first.raw_menu().position_pressed, pressed);
            assert_eq!(tap.sample().raw_menu().position_pressed, [false; 2]);

            assert_eq!(controls.sample().raw_menu().position_pressed, pressed);
            for _ in 1..NAVIGATION.initial_delay {
                controls.sample();
            }
            let repeat = controls.sample();
            assert_eq!(repeat.menu, Some(action));
            assert_eq!(repeat.raw_menu().position_pressed, [false; 2]);
        }
    }

    #[test]
    fn shift_tab_does_not_open_battle_commands() {
        let mut app = input_app();
        let shifted = key_frame(&mut app, &[KeyCode::ShiftLeft, KeyCode::Tab]);
        assert!(!shifted.slots[0].open.pressed);
        assert!(key_frame(&mut app, &[KeyCode::Tab]).slots[0].open.pressed);
    }

    #[test]
    fn actions_latch_short_presses_once_and_share_result_buttons() {
        for (physical, action) in StandardAction::BATTLE.into_iter().enumerate() {
            let mut controls = Controls::default();
            let mut device = Sample::default();
            device.held[physical] = true;
            controls.slots[0].gather(device);
            controls.slots[0].gather(Sample::default());
            let frame = controls.sample();
            let sample = frame.slots[0];
            let actions = [
                sample.attack,
                sample.cancel,
                sample.guard,
                sample.open,
                sample.delay_spell,
                sample.target,
                sample.unison,
            ];
            for (logical, button) in actions.iter().enumerate() {
                assert_eq!(button.pressed, logical == physical);
                assert_eq!(button.released, button.pressed);
                assert!(!button.held);
            }
            assert_eq!(frame.confirm(), physical == 0);
            assert_eq!(frame.cook(), physical == 2);
            assert_eq!(
                frame.unison_input(&[actor(ControllerPort::One, Control::Manual)], None),
                (action == StandardAction::Skit).then_some(
                    resonance_battle::UnisonInput::Activate(ActorId::from_index(0).unwrap())
                )
            );
            for (slot, button) in sample.selection().iter().enumerate() {
                assert_eq!(button.pressed, slot == physical);
            }
            let next = controls.sample().slots[0];
            assert!(
                [
                    next.attack,
                    next.cancel,
                    next.guard,
                    next.open,
                    next.delay_spell,
                    next.target,
                    next.unison
                ]
                .iter()
                .all(|b| *b == BattleButton::default())
            );
        }
    }

    #[test]
    fn actor_and_command_readers_share_immutable_controller_samples() {
        let mut controls = Controls::default();
        let actors = [
            actor(ControllerPort::Four, Control::Manual),
            actor(ControllerPort::One, Control::SemiAuto),
            actor(ControllerPort::Three, Control::Manual),
            actor(ControllerPort::Two, Control::SemiAuto),
        ];
        for (slot, controls) in controls.slots.iter_mut().enumerate() {
            let mut device = Sample {
                stick: Vec2::new(if slot.is_multiple_of(2) { 1. } else { -1. }, 0.),
                ..Default::default()
            };
            device.held[0] = true;
            device.held[3] = true;
            controls.gather(device);
        }
        let frame = controls.sample();
        assert_eq!(
            frame.command_input(None, &actors).controller,
            ControllerPort::Four
        );
        assert_eq!(
            frame
                .command_input(Some(ControllerPort::Two), &actors)
                .controller,
            ControllerPort::Two
        );
        for _ in 0..2 {
            let inputs = inputs(&frame, &actors);
            assert_eq!(inputs.len(), 4);
            for (input, actor) in inputs.iter().zip(&actors) {
                let sign = if actor.control_slot.index().is_multiple_of(2) {
                    1
                } else {
                    -1
                };
                assert_eq!(input.horizontal_pressed, sign);
                assert_eq!(input.target_step, sign);
                assert_eq!(input.cast_target_step, sign);
                assert!(input.attack.held && input.attack.pressed);
            }
        }
        let next = controls.sample();
        assert!(
            inputs(&next, &actors)
                .iter()
                .all(|input| input.attack.held && !input.attack.pressed)
        );
        let mut changed = actors;
        changed[0].control = Control::Auto;
        changed[2].side = Side::Enemy;
        assert_eq!(inputs(&next, &changed).len(), 2);
    }

    #[test]
    fn direction_repeat_keeps_battle_sticks_separate_from_shared_menu_dpad() {
        let mut analog = LocalControls::default();
        let mut digital = LocalControls::default();
        analog.stick[0] = STICK_RANGE as i8;
        digital.extra[1].held = true;
        assert_eq!(analog.sample().directions[0].step, 1);
        let first = digital.sample();
        assert_eq!(first.directions[0].step, 0);
        assert_eq!(first.menu, Some(MenuAction::Right));
        let events: Vec<_> = (0..60)
            .map(|_| {
                let a = analog.sample();
                let b = digital.sample();
                assert_eq!(a.directions[0].step == 1, b.menu == Some(MenuAction::Right));
                assert_eq!(b.directions[0].step, 0);
                assert_eq!([a.directions[0].pressed, a.directions[1].pressed], [0; 2]);
                a.directions[0].step
            })
            .collect();
        assert!(events.contains(&0));
        assert!(events.contains(&1));
        analog.c_stick[0] = -(STICK_RANGE as i8);
        assert_eq!(analog.sample().cast_target_step, -1);
        assert_eq!(analog.sample().cast_target_step, 0);
        assert_eq!(first.cast_target_step, 0);
        analog.extra[0].held = true;
        assert_eq!(analog.sample().menu, None);
        analog.stick[0] = 0;
        let digital_only = analog.sample();
        assert_eq!(digital_only.directions[0].step, 0);
        assert_eq!(digital_only.menu, Some(MenuAction::Left));
    }

    #[test]
    fn quick_orders_latch_once_without_battle_navigation_or_hold_repeat() {
        let mut app = input_app();
        for (key, order) in [
            (KeyCode::Digit1, QuickOrder::LeftPreset),
            (KeyCode::Digit2, QuickOrder::UpperPreset),
            (KeyCode::Digit3, QuickOrder::RightPreset),
            (KeyCode::Digit0, QuickOrder::Cancel),
        ] {
            key_frame(&mut app, &[]);
            let frame = key_frame(&mut app, &[key]);
            assert_eq!(frame.order(), Some(order));
            let actor_input = inputs(&frame, &[actor(ControllerPort::One, Control::Manual)])[0];
            assert_eq!(actor_input.stick, [0; 2]);
            assert_eq!(actor_input.horizontal_pressed, 0);
            assert_eq!(actor_input.vertical_pressed, 0);
            assert_eq!(actor_input.target_step, 0);
            assert_eq!(frame.command_input(Some(ControllerPort::One), &[]).step, 0);
            for _ in 0..60 {
                assert_eq!(
                    app.world_mut().resource_mut::<Controls>().sample().order(),
                    None
                );
            }
        }
        let mut controls = Controls::default();
        controls.slots[3].gather(Sample {
            extra_held: [false, false, false, true, false],
            ..Default::default()
        });
        controls.slots[3].gather(Sample::default());
        assert_eq!(controls.sample().order(), Some(QuickOrder::UpperPreset));
        assert_eq!(controls.sample().order(), None);
    }

    #[test]
    fn directional_assignments_follow_the_keymap_and_only_fire_on_a_fresh_press() {
        let mut map = Keymap::default();
        map.assign(StandardAction::Cancel, PhysicalInput::Key("KeyT".into()));
        let mut choices = (0..6)
            .map(|slot| {
                let mut b = binding(&[]);
                b.chord = InputChord::shortcut(slot).unwrap();
                b.technique = resonance_content::arte::document::Key::new(format!(
                    "battle/artes/slot-{slot}"
                ))
                .unwrap();
                b
            })
            .collect::<Vec<_>>();
        choices.push(binding(&["F11"]));
        for (movement, button, slot) in [
            (None, KeyCode::KeyT, 0),
            (Some(KeyCode::KeyW), KeyCode::KeyT, 1),
            (Some(KeyCode::KeyS), KeyCode::KeyT, 2),
            (Some(KeyCode::ArrowRight), KeyCode::KeyT, 3),
            (Some(KeyCode::KeyA), KeyCode::KeyT, 3),
            (Some(KeyCode::KeyA), KeyCode::PageUp, 4),
            (Some(KeyCode::KeyW), KeyCode::PageDown, 5),
            (None, KeyCode::F11, 6),
        ] {
            let mut controls = Controls::default();
            let mut keys = ButtonInput::default();
            if let Some(direction) = movement {
                keys.press(direction);
            }
            keys.press(button);
            let mut sample = |keys: &mut ButtonInput<KeyCode>| {
                let physical = PhysicalState::keyboard(keys);
                keys.clear();
                routed_sample(&mut controls, physical, &map, &choices, false, true)
            };
            let frame = sample(&mut keys);
            assert_eq!(frame.assigned_artes.len(), 1);
            assert_eq!(frame.assigned_artes[0].technique, choices[slot].technique);
            assert_eq!(frame.slots[0].cancel.held, button == KeyCode::KeyT);
            assert!(sample(&mut keys).assigned_artes.is_empty());
            if let Some(direction) = movement {
                keys.release(direction);
            }
            assert!(sample(&mut keys).assigned_artes.is_empty());
        }
    }

    #[test]
    fn the_same_pad_button_can_cast_or_order_an_ally_on_different_players() {
        use resonance_content::characters::Key;
        let names = ["lloyd", "colette", "genis"]
            .map(|name| Key::new(format!("characters/{name}")).unwrap());
        // The players have swapped places since battle preparation.
        let party = [
            actor(ControllerPort::Two, Control::SemiAuto),
            actor(ControllerPort::One, Control::Manual),
            actor(ControllerPort::Three, Control::Auto),
        ];
        let mut direct = binding(&[]);
        direct.chord = InputChord(vec![PhysicalInput::Button("East".into())]);
        let mut order = direct.clone();
        order.caster = Some(names[2].clone());
        let bindings = [[direct], [order]];
        let map = Keymap::default();
        let mut controls = Controls::default();
        let mut pad = Gamepad::default();
        pad.digital_mut().press(GamepadButton::East);
        for (port, issuer) in [Some(1), Some(0), None].into_iter().enumerate() {
            let physical = PhysicalState::gamepad(&pad);
            let resolution = crate::input::resolve_arte_bindings(
                port,
                &physical,
                std::iter::empty(),
                &controls.held_bindings,
                &map,
                ArteRoster {
                    actors: &party,
                    characters: &names,
                },
                |id| bindings.get(id.index()),
            );
            assert_eq!(
                resolution.selected.as_ref().map(|m| m.actor.index()),
                issuer
            );
            controls
                .held_bindings
                .extend(resolution.active.iter().cloned());
            let filtered = controls.route_artes(port, physical, &map, resolution, true);
            controls.slots[port].gather(Sample::physical(&filtered, &map));
        }
        let frame = controls.sample();
        assert!(!frame.slots[0].cancel.pressed && !frame.slots[1].cancel.pressed);
        assert!(frame.slots[2].cancel.pressed);
        let inputs = inputs(&frame, &party);
        assert_eq!(inputs.len(), 2);
        let arte = resonance_battle::TechniqueId(0);
        assert_eq!(inputs[0].assigned_arte, Some(arte));
        assert_eq!(inputs[0].assigned_assist, None);
        assert_eq!(inputs[1].assigned_arte, None);
        assert_eq!(
            inputs[1].assigned_assist,
            Some((ActorId::from_index(2).unwrap(), arte))
        );
    }

    #[test]
    fn an_unavailable_or_player_controlled_ally_cannot_consume_a_recorded_button() {
        use resonance_battle::ActorAvailability::{Absent, Active, Dead, Petrified};
        use resonance_content::characters::Key;
        let names = ["lloyd", "genis"].map(|name| Key::new(format!("characters/{name}")).unwrap());
        let mut order = binding(&["Escape"]);
        order.caster = Some(names[1].clone());
        let mut keys = ButtonInput::default();
        keys.press(KeyCode::Escape);
        for (mode, availability) in [
            (Control::Manual, Active),
            (Control::SemiAuto, Active),
            (Control::Auto, Absent),
            (Control::Auto, Dead),
            (Control::Auto, Petrified),
        ] {
            let mut ally = actor(ControllerPort::Two, mode);
            ally.availability = availability;
            let party = [actor(ControllerPort::One, Control::Manual), ally];
            let mut controls = Controls::default();
            gather_routed_sample(
                &mut controls,
                PhysicalState::keyboard(&keys),
                &Keymap::default(),
                (&party, std::slice::from_ref(&order)),
                &names,
                false,
                true,
            );
            let frame = controls.sample();
            assert!(frame.assigned_artes.is_empty());
            assert!(frame.slots[0].cancel.pressed);
        }
    }

    #[test]
    fn camera_assists_resolve_the_current_roster_even_while_a_tech_is_held() {
        use resonance_content::characters::Key;
        let names = ["lloyd", "genis"].map(|name| Key::new(format!("characters/{name}")).unwrap());
        let party = [
            actor(ControllerPort::One, Control::Manual),
            actor(ControllerPort::Two, Control::Auto),
        ];
        let mut map = Keymap::default();
        map.assign(StandardAction::CameraUp, PhysicalInput::Key("KeyV".into()));
        let mut tech = binding(&[]);
        tech.chord = InputChord::shortcut(1).unwrap();
        let mut assist = binding(&[]);
        assist.chord = InputChord::shortcut(4).unwrap();
        let id = resonance_battle::TechniqueId(0);
        for (roster, target, direct, ally) in [
            (
                &names[..],
                1,
                None,
                Some((ActorId::from_index(1).unwrap(), id)),
            ),
            (&names[..], 0, Some(id), None),
            (&names[..1], 1, None, None),
        ] {
            assist.caster = Some(names[target].clone());
            let bindings = [tech.clone(), assist.clone()];
            let mut controls = Controls::default();
            let mut sample = |keys: &mut ButtonInput<KeyCode>| {
                let physical = PhysicalState::keyboard(keys);
                keys.clear();
                gather_routed_sample(
                    &mut controls,
                    physical,
                    &map,
                    (&party, &bindings),
                    roster,
                    false,
                    true,
                );
                inputs(&controls.sample(), &party)[0]
            };
            let mut keys = ButtonInput::default();
            if ally.is_some() {
                keys.press(KeyCode::ArrowUp);
                keys.press(KeyCode::Escape);
                assert_eq!(sample(&mut keys).assigned_arte, Some(id));
            }
            keys.press(KeyCode::KeyV);
            let input = sample(&mut keys);
            assert_eq!(input.assigned_arte, direct);
            assert_eq!(input.assigned_assist, ally);
            if ally.is_some() {
                assert!(input.technique.held);
            }
            let held = sample(&mut keys);
            assert!(held.assigned_arte.is_none() && held.assigned_assist.is_none());
        }
    }

    #[test]
    fn removing_an_earlier_assignment_cannot_repeat_a_held_command() {
        let mut controls = Controls::default();
        let mut keys = ButtonInput::default();
        let choices = [binding(&["F12"]), binding(&["F11"])];
        keys.press(KeyCode::F11);
        let sample = routed_frame(&mut controls, &mut keys, &choices, true);
        assert_eq!(sample.assigned_artes.len(), 1);
        let next = routed_frame(&mut controls, &mut keys, &choices[1..], true);
        assert!(next.assigned_artes.is_empty());
    }

    #[test]
    fn recorded_chord_and_shortcut_compete_for_one_command() {
        let mut controls = Controls::default();
        let mut keys = ButtonInput::default();
        let mut shortcut = binding(&[]);
        shortcut.chord = InputChord::shortcut(1).unwrap();
        let mut recorded = binding(&["Escape", "ArrowUp"]);
        recorded.technique =
            resonance_content::arte::document::Key::new("battle/artes/override").unwrap();
        let choices = [shortcut, recorded];
        keys.press(KeyCode::ArrowUp);
        keys.press(KeyCode::Escape);
        let frame = routed_frame(&mut controls, &mut keys, &choices, true);
        assert_eq!(frame.assigned_artes.len(), 1);
        assert_eq!(frame.assigned_artes[0].technique, choices[1].technique);
        keys.release(KeyCode::ArrowUp);
        assert!(
            routed_frame(&mut controls, &mut keys, &choices, true)
                .assigned_artes
                .is_empty()
        );
    }

    #[test]
    fn loading_and_auto_control_do_not_retrigger_held_directions() {
        let mut controls = Controls::default();
        controls.slots[2].gather(Sample {
            stick: Vec2::ONE,
            c_stick: Vec2::Y,
            ..Default::default()
        });
        controls.discard();
        let frame = controls.sample();
        let mut actors = [actor(ControllerPort::Three, Control::Auto)];
        assert!(inputs(&frame, &actors).is_empty());
        actors[0].control = Control::Manual;
        let manual = inputs(&frame, &actors)[0];
        assert_eq!([manual.horizontal_pressed, manual.vertical_pressed], [0; 2]);
        assert!(manual.assigned_assist.is_none());
    }

    #[test]
    fn menus_use_the_owner_and_do_not_mix_direction_or_other_pad_buttons() {
        let mut controls = Controls::default();
        controls.slots[2].gather(Sample {
            held: [true, false, false, false, false, false, false],
            stick: Vec2::ONE,
            ..Default::default()
        });
        controls.slots[0].buttons[1].pressed = true;
        let frame = controls.sample();
        let input = frame.command_input(Some(ControllerPort::Three), &[]);
        assert_eq!(input.shared_menu, Some(MenuAction::Confirm));
        assert!(input.confirm_a.pressed && !input.cancel_b.pressed);
        let held = input.raw_menu;
        assert_eq!(held.direction, [1., 1.]);
        assert!(held.pressed(Button::Up));
        assert!(held.pressed(Button::Right));
        assert!(held.held_buttons.contains(Button::Accept));
        assert!(!held.pressed(Button::Cancel));
        // Simultaneous actions have a deterministic priority instead of an invalid combination.
        controls.slots[2].buttons[0].pressed = true;
        controls.slots[2].buttons[1].pressed = true;
        controls.slots[2].extra[4].pressed = true;
        let frame = controls.sample();
        assert_eq!(frame.slots[2].menu, Some(MenuAction::Cancel));
        let strip = frame.command_input(Some(ControllerPort::Three), &[]);
        assert!(strip.control_mode && strip.cancel_b.pressed);
        assert_eq!(strip.shared_menu, Some(MenuAction::Cancel));
        controls.slots[2].buttons[0].pressed = true;
        controls.slots[2].extra[4].pressed = true;
        let frame = controls.sample();
        assert_eq!(frame.slots[2].menu, Some(MenuAction::Details));
        assert!(
            frame
                .command_input(Some(ControllerPort::Three), &[])
                .control_mode
        );
        assert!(
            !frame
                .command_input(Some(ControllerPort::One), &[])
                .control_mode
        );
    }

    #[test]
    fn character_switch_uses_the_owners_mapped_unison_button_and_latches_once() {
        let mut controls = Controls::default();
        let mut map = Keymap::default();
        map.assign(StandardAction::Skit, PhysicalInput::Key("KeyX".into()));
        let mut keys = ButtonInput::default();
        keys.press(KeyCode::KeyX);
        let sample = Sample::physical(&PhysicalState::keyboard(&keys), &map);
        controls.slots[0].gather(sample);
        controls.slots[0].gather(Sample::default());
        let changed = |frame: &Frame, port| frame.command_input(Some(port), &[]).change_character;
        let frame = controls.sample();
        assert!(changed(&frame, ControllerPort::One));
        assert!(!changed(&frame, ControllerPort::Two));
        assert!(!changed(&controls.sample(), ControllerPort::One));
    }

    #[test]
    fn disconnect_keeps_other_slots_and_restores_latched_keyboard_input() {
        let mut world = World::new();
        let pads: [_; 5] = std::array::from_fn(|_| world.spawn_empty().id());
        let mut controls = Controls::default();
        controls.assign_pads(&pads[..4]);
        let assigned = controls.devices();
        controls.assign_pads(&[pads[3], pads[1], pads[0], pads[2]]);
        assert_eq!(controls.devices(), assigned);
        let mut key = Sample::default();
        key.held[0] = true;
        controls.keyboard.gather(key);
        controls.keyboard.gather(Sample::default());
        controls.slots[0].buttons[1].held = true;
        controls.slots[1].buttons[2].held = true;
        // Device identity ordering is opaque; disconnect the assigned slots.
        let retained = [assigned[2].unwrap(), assigned[3].unwrap()];
        controls.assign_pads(&retained);
        let frame = controls.sample();
        assert!(frame.confirm());
        assert!(frame.slots[0].attack.released && frame.slots[0].cancel.released);
        assert!(!frame.slots[0].cancel.held);
        assert!(!frame.connected[0] && !frame.connected[1]);
        assert_eq!(&controls.devices()[2..], &assigned[2..]);
        controls.assign_pads(&[retained[1], retained[0], pads[4]]);
        assert_eq!(controls.devices()[0], Some(pads[4]));
        controls.slots[0].gather(key);
        assert!(controls.sample().confirm());
    }

    #[test]
    fn automatic_actors_read_only_enabled_interactions_without_consuming_manual_input() {
        use resonance_battle::{Activity, RecoilKind};
        let mut actors: [_; 6] =
            std::array::from_fn(|_| actor(ControllerPort::Three, Control::Auto));
        actors[1].equipment.casting.rhythm = true;
        actors[2].equipment.control_ex.charge = true;
        actors[3].equipment.control_ex.double_jump = true;
        actors[4].equipment.spell_revenge = true;
        actors[4].reaction.recoil.kind = RecoilKind::Down;
        actors[5].control = Control::Manual;
        let mut controls = Controls::default();
        controls.slots[2].gather(Sample {
            held: [true; 7],
            stick: Vec2::ONE,
            ..Default::default()
        });
        let frame = controls.sample();
        let activities = [
            Activity::Idle,
            Activity::Casting { held: false },
            Activity::Idle,
            Activity::Jumping,
            Activity::Hurt,
            Activity::Casting { held: false },
        ];
        for reverse in [false, true] {
            let mut readers: Vec<_> = actors
                .iter()
                .enumerate()
                .map(|(i, actor)| (ActorId::from_index(i).unwrap(), actor, activities[i]))
                .collect();
            if reverse {
                readers.reverse();
            }
            let mut routed = frame.actor_inputs(readers, resolve_arte).unwrap();
            routed.sort_by_key(|input| input.actor.index());
            assert_eq!(routed.len(), actors.len());
            assert!(routed.iter().all(|input| input.delay_spell.held));
            assert_eq!(routed[0].attack, BattleButton::default());
            assert!(routed[1].attack.pressed && !routed[1].attack.held);
            assert!(routed[2].attack.held && !routed[2].attack.pressed);
            assert_eq!(routed[3].vertical_pressed, 1);
            assert_eq!(routed[3].stick, [0; 2]);
            assert_eq!(routed[4].technique, BattleButton::default());
            assert!(routed[5].technique.held);
            assert_eq!(routed[4].stick, [0; 2]);
            assert!(
                routed[5].attack.pressed && !routed[5].technique.pressed && routed[5].guard.pressed
            );
            assert!(
                routed[..5]
                    .iter()
                    .all(|input| !input.guard.held && !input.taunt.held && !input.target.held)
            );
        }
        controls.slots[2].gather(Sample::default());
        let released = inputs(&controls.sample(), &actors);
        assert!(released.iter().all(|input| input.delay_spell.released));
        let next = inputs(&controls.sample(), &actors);
        assert_eq!(next.len(), 2); // Charge tracks release; the manual actor remains active.
        assert!(!next[0].attack.held);
        for actor in &mut actors[..5] {
            actor.equipment.control_ex.charge = false;
        }
        assert_eq!(inputs(&frame, &actors).len(), 6); // Delay Spell remains independently readable.
        let mut no_delay = frame;
        no_delay.slots[2].delay_spell = BattleButton::default();
        assert_eq!(inputs(&no_delay, &actors).len(), 1);
    }
}
