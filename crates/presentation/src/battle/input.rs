//! Device edges are latched between renders and sampled once per fixed update.
use crate::input::{ArteResolution, ArteRoster, PhysicalState, resolve_arte_bindings};
use Action::{
    Alternate, Cancel, Confirm, Menu, Next, OrderCancel, OrderLeft, OrderRight, OrderUp, Previous,
    Skit, Start, Walk,
};
use bevy::prelude::*;
use resonance_battle::ControllerPort;
use resonance_battle::Ex;
use resonance_battle::{Activity, BattlePhase, TechniqueId, UnisonFrame, UnisonInput};
use resonance_battle::{Actor, ActorId, ButtonInput as BattleButton, Control, ControlInput, Side};
use resonance_content::arte::document::Key as ArteKey;
use resonance_content::input::{ArteBinding, Keymap, PhysicalInput, StandardAction as Action};
use resonance_events::input::Button;
use resonance_game::battle::command::Input as CommandInput;
use resonance_game::battle::lifecycle::QuickOrder;
use resonance_game::{
    field::FieldInput,
    menu::{Input as SharedMenuInput, MenuAction},
};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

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
    current: ControllerSample,
    navigation: [DirectionRepeat; 6],
    consumed_cast_edges: [i8; 2],
}
impl LocalControls {
    fn clear(&mut self) {
        for button in &mut self.current.buttons {
            button.pressed = false;
            button.released = false;
        }
        for direction in &mut self.navigation {
            direction.clear();
        }
        self.consumed_cast_edges = [0; 2];
    }

    fn held_directions(&self) -> [i8; 6] {
        let s = &self.current;
        let [x, y] = s.stick.map(direction);
        let [cx, cy] = s.c_stick.map(direction);
        let [left, right, down, up] =
            [OrderLeft, OrderRight, OrderCancel, OrderUp].map(|a| i8::from(s[a].held));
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
        let mut sample = self.current;
        sample.directions = directions;
        sample.cast_target_step = [directions[0].pressed, directions[2].pressed]
            .into_iter()
            .zip(self.consumed_cast_edges)
            .filter_map(|(edge, consumed)| (edge != consumed).then_some(edge))
            .sum::<i8>()
            .signum();
        self.clear();
        sample
    }

    fn discard(&mut self) {
        self.directions();
        self.clear();
    }

    fn disconnected(&mut self, keyboard: Option<&Self>) {
        let previous = self.current;
        *self = keyboard.cloned().unwrap_or_default();
        for (button, old) in self.current.buttons.iter_mut().zip(previous.buttons) {
            button.released |= old.held && !button.held;
        }
    }

    fn gather(&mut self, mut sample: ControllerSample) {
        for (button, old) in sample.buttons.iter_mut().zip(self.current.buttons) {
            button.pressed |= old.pressed || button.held && !old.held;
            button.released |= old.released || !button.held && old.held;
        }
        self.current = sample;
        let held = self.held_directions();
        for (direction, held) in self.navigation.iter_mut().zip(held) {
            direction.gather(held);
        }
    }
}

#[derive(Clone, Copy, Default, Debug, PartialEq)]
struct ControllerSample {
    directions: [Direction; 6],
    buttons: [BattleButton; Action::ALL.len()],
    c_stick: [i8; 2],
    stick: [i8; 2],
    cast_target_step: i8,
}
impl std::ops::Index<Action> for ControllerSample {
    type Output = BattleButton;
    fn index(&self, action: Action) -> &BattleButton {
        &self.buttons[action as usize]
    }
}
impl std::ops::IndexMut<Action> for ControllerSample {
    fn index_mut(&mut self, action: Action) -> &mut BattleButton {
        &mut self.buttons[action as usize]
    }
}

impl ControllerSample {
    /// Chord consumption and acquisition use the same physical bindings.
    fn actions() -> impl Iterator<Item = Action> {
        Action::BATTLE
            .into_iter()
            .chain([OrderLeft, OrderRight, OrderCancel, OrderUp, Start, Walk])
    }
    fn physical(physical: &PhysicalState, map: &Keymap) -> Self {
        let mut sample = Self {
            stick: quantize(physical.movement(map)),
            c_stick: quantize(physical.camera(map)),
            ..default()
        };
        for action in Self::actions() {
            let button = &mut sample[action];
            button.held = physical.down(map, action);
            button.pressed = physical.edge(map, action);
        }
        sample
    }
    /// One controller supplies both the raw script input and the action.
    /// Cancel wins, then battle Details, then confirmation and navigation.
    fn menu(&self) -> (SharedMenuInput, FieldInput) {
        use MenuAction as M;
        let [_, _, position, scroll, x, y] = self.directions;
        let mut raw = FieldInput {
            direction: [x.held.into(), y.held.into()],
            preview_direction: [position.held.into(), scroll.held.into()],
            position_pressed: [position.pressed < 0, position.pressed > 0],
            scroll_direction: scroll.held,
            scroll_pressed: [scroll.pressed > 0, scroll.pressed < 0],
            ..default()
        };
        let mut action = None;
        for (state, button, edge) in [
            (self[Cancel], Button::Cancel, M::Cancel),
            (self[Start], Button::Start, M::Details),
            (self[Confirm], Button::Accept, M::Confirm),
            (self[Alternate], Button::Ring, M::Alternate),
            (self[Menu], Button::Menu, M::Menu),
            (self[Previous], Button::PreviousPage, M::PreviousTab),
            (self[Next], Button::NextPage, M::NextTab),
        ] {
            raw.held_buttons = raw.held_buttons.with(button, state.held);
            raw.pressed_buttons = raw.pressed_buttons.with(button, state.pressed);
            if state.pressed {
                action.get_or_insert(edge);
            }
        }
        for (axis, sign, button, step) in [
            (position, -1, None, M::PreviousPosition),
            (position, 1, None, M::NextPosition),
            (scroll, 1, None, M::PageUp),
            (scroll, -1, None, M::PageDown),
            (y, 1, Some(Button::Up), M::Up),
            (y, -1, Some(Button::Down), M::Down),
            (x, -1, Some(Button::Left), M::Left),
            (x, 1, Some(Button::Right), M::Right),
        ] {
            if let Some(button) = button {
                raw.pressed_buttons = raw.pressed_buttons.with(button, axis.pressed == sign);
            }
            if axis.step == sign {
                action.get_or_insert(step);
            }
        }
        (action, raw)
    }

    fn order(&self) -> Option<QuickOrder> {
        use QuickOrder::*;
        [
            (self[OrderRight], RightPreset),
            (self[OrderLeft], LeftPreset),
            (self[OrderUp], UpperPreset),
            (self[OrderCancel], Cancel),
        ]
        .into_iter()
        .find_map(|(button, order)| button.pressed.then_some(order))
    }

    fn selection(&self) -> [BattleButton; 4] {
        [Confirm, Cancel, Alternate, Menu].map(|a| self[a])
    }

    fn actor_input(&self, id: ActorId, actor: &Actor, activity: Activity) -> Option<ControlInput> {
        if actor.side != Side::Party || actor.control == Control::Enemy {
            return None;
        }
        if actor.control != Control::Auto {
            return Some(ControlInput {
                stick: self.stick,
                free_run: self[Walk].held,
                horizontal_pressed: self.directions[0].pressed,
                vertical_pressed: self.directions[1].pressed,
                attack: self[Confirm],
                // Casting delay and finishers still use the held button.
                // All technique edges have already been resolved as bindings.
                technique: BattleButton {
                    held: self[Cancel].held,
                    ..Default::default()
                },
                delay_spell: self[Previous],
                // Taunt is the same command when its EX skill is equipped and
                // the gauge is not full; the core applies those conditions.
                taunt: self[Skit],
                guard: self[Alternate],
                target: self[Next],
                target_step: self.directions[0].step,
                cast_target_step: self.cast_target_step,
                ..ControlInput::neutral(id)
            });
        }
        let rhythm = actor.has_ex(Ex::Rhythm) && matches!(activity, Activity::Casting { .. });
        let charge = actor.has_ex(Ex::Charge);
        let jump = actor.has_ex(Ex::DoubleJump)
            && activity == Activity::Jumping
            && self.directions[1].pressed > 0;
        if self[Previous] == BattleButton::default()
            && !(rhythm && self[Confirm].pressed || charge || jump)
        {
            return None;
        }
        let mut input = ControlInput::neutral(id);
        input.delay_spell = self[Previous];
        input.attack.pressed = rhythm && self[Confirm].pressed;
        input.attack.held = charge && self[Confirm].held;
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
    technique: ArteKey,
}

/// One immutable sample is shared by command, results and actor readers.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Frame {
    slots: [ControllerSample; 4],
    connected: [bool; 4],
    assigned_artes: Arc<[Assignment]>,
}
impl Frame {
    fn sample(
        slots: &mut [LocalControls; 4],
        pads: [Option<Entity>; 4],
        assigned_artes: Arc<[Assignment]>,
    ) -> Self {
        Self {
            slots: slots.each_mut().map(LocalControls::sample),
            connected: pads.map(|pad| pad.is_some()),
            assigned_artes,
        }
    }

    pub fn unison_input(
        &self,
        actors: &[Actor],
        frame: Option<&UnisonFrame>,
    ) -> Option<UnisonInput> {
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
            return (pressed_slots != 0).then_some(UnisonInput::Select { pressed_slots });
        }
        actors.iter().enumerate().find_map(|(index, actor)| {
            (actor.side == Side::Party
                && matches!(actor.control, Control::Manual | Control::SemiAuto)
                && self.slots[actor.control_slot.index()][Skit].pressed)
                .then(|| UnisonInput::Activate(ActorId::from_index(index).unwrap()))
        })
    }

    pub fn confirm(&self) -> bool {
        self.slots[0][Confirm].pressed
    }

    pub fn cook(&self) -> bool {
        self.slots[0][Alternate].pressed
    }

    pub fn order(&self) -> Option<QuickOrder> {
        self.slots.iter().find_map(ControllerSample::order)
    }

    pub fn command_input(&self, owner: Option<ControllerPort>, actors: &[Actor]) -> CommandInput {
        let controller = owner.or_else(|| {
            actors.iter().find_map(|actor| {
                let slot = actor.control_slot;
                (actor.side == Side::Party
                    && (matches!(actor.control, Control::Manual | Control::SemiAuto)
                        || slot == ControllerPort::One)
                    && self.slots[slot.index()][Menu].pressed)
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
        let (shared_menu, raw_menu) = sample.menu();
        CommandInput {
            controller,
            connected: self.connected,
            open: sample[Menu],
            confirm_a: sample[Confirm],
            cancel_b: sample[Cancel],
            cancel_y: sample[Menu],
            control_mode: sample[Start].pressed,
            change_character: sample[Skit].pressed,
            formation: sample[Previous].pressed || sample[Next].pressed,
            picker_directions: match step {
                -1 => 1,
                1 => 2,
                _ => 0,
            },
            raw_menu,
            shared_menu,
            step,
        }
    }

    pub fn actor_inputs<'a>(
        &self,
        actors: impl IntoIterator<Item = (ActorId, &'a Actor, Activity)>,
        resolve: impl Fn(&ArteKey) -> anyhow::Result<TechniqueId>,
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
#[derive(Default)]
pub(crate) struct Controls {
    slots: [LocalControls; 4],
    pads: [Option<Entity>; 4],
    keyboard: LocalControls,
    assigned_artes: Arc<[Assignment]>,
    held_bindings: crate::input::HeldBindings,
    consumed_inputs: [BTreeSet<PhysicalInput>; 4],
    keyboard_presses: BTreeMap<PhysicalInput, bool>,
    pad_presses: BTreeMap<Entity, BTreeMap<PhysicalInput, bool>>,
}
impl Controls {
    pub(super) fn devices(&self) -> [Option<Entity>; 4] {
        self.pads
    }

    fn devices_mut(&mut self) -> impl Iterator<Item = &mut LocalControls> {
        self.slots.iter_mut().chain([&mut self.keyboard])
    }
    pub fn clear(&mut self) {
        self.devices_mut().for_each(LocalControls::clear);
    }

    pub fn reset(&mut self) {
        for slot in self.devices_mut() {
            slot.navigation = default();
            slot.discard();
        }
    }

    pub fn discard(&mut self) {
        self.assigned_artes = Arc::default();
        self.devices_mut().for_each(LocalControls::discard);
    }

    pub fn sample(&mut self) -> Frame {
        self.keyboard.discard();
        Frame::sample(
            &mut self.slots,
            self.pads,
            std::mem::take(&mut self.assigned_artes),
        )
    }

    /// Preview the next fixed sample without consuming edges or advancing
    /// repeats. Binding history and device routing belong to the live host.
    pub(super) fn peek(&self) -> Frame {
        Frame::sample(
            &mut self.slots.clone(),
            self.pads,
            self.assigned_artes.clone(),
        )
    }

    fn resolve<'a, B: IntoIterator<Item = &'a ArteBinding>>(
        &self,
        port: usize,
        physical: &PhysicalState,
        map: &Keymap,
        roster: ArteRoster<'_>,
        bindings: impl FnOnce(ActorId) -> Option<B>,
    ) -> ArteResolution<'a> {
        resolve_arte_bindings(
            port,
            physical,
            self.menu_inputs(port),
            &self.held_bindings,
            map,
            roster,
            bindings,
        )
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
        resolution: ArteResolution<'_>,
        accepting: bool,
    ) {
        if !accepting {
            self.assigned_artes = Arc::default();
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
            // Only a new chord changes this list. Repeated renders and the
            // committed visit can all retain the same immutable assignments.
            let assignment = Assignment {
                issuer: selected.actor,
                caster: selected.caster,
                technique: selected.binding.technique.clone(),
            };
            self.assigned_artes = self
                .assigned_artes
                .iter()
                .cloned()
                .chain([assignment])
                .collect();
        }
        // Arte chords use the dominant direction of each stick. A diagonal
        // that triggers an Up shortcut also claims that stick's sideways tilt.
        let mut cast_consumed = consumed.clone();
        for axes in resonance_content::input::AxisDirection::STICKS {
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
            Action::MoveLeft,
            Action::MoveRight,
            Action::MoveDown,
            Action::MoveUp,
            Walk,
        ] {
            for input in map.get(action) {
                filtered.restore_input(&physical, input);
            }
        }
        // An earlier render can have latched a normal-action edge before the
        // complete chord arrived. Cancel that pending edge too.
        for action in ControllerSample::actions() {
            if map.get(action).iter().any(|i| consumed.contains(i))
                && !filtered.down(map, action)
                && !filtered.edge(map, action)
            {
                slot.current[action].pressed = false;
            }
        }
        slot.gather(ControllerSample::physical(&filtered, map));
    }

    fn menu_inputs(&self, port: usize) -> impl Iterator<Item = &PhysicalInput> + Clone {
        (port == 0)
            .then_some(&self.keyboard_presses)
            .into_iter()
            .chain(self.pads[port].and_then(|pad| self.pad_presses.get(&pad)))
            .flatten()
            .filter_map(|(input, menu)| menu.then_some(input))
    }

    fn assign_pads(&mut self, mut connected: Vec<Entity>) {
        for (index, pad) in self.pads.iter_mut().enumerate() {
            if pad.is_some_and(|entity| !connected.contains(&entity)) {
                *pad = None;
                self.slots[index].disconnected((index == 0).then_some(&self.keyboard));
            }
        }
        connected.sort_unstable_by_key(|entity| entity.to_bits());
        for entity in connected {
            if self.pads.contains(&Some(entity)) {
                continue;
            }
            if let Some(slot) = self.pads.iter_mut().find(|slot| slot.is_none()) {
                *slot = Some(entity);
            }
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
    let tech = physical.down(map, Cancel) || physical.edge(map, Cancel);
    [tech.then_some(Tech), movement, camera]
}

pub(crate) fn gather(
    controls: &mut Controls,
    mut owner: Option<ResMut<super::Owner>>,
    map: &Keymap,
    keyboard_physical: &PhysicalState,
    pads: &[(Entity, &Gamepad, PhysicalState)],
) {
    controls
        .keyboard
        .gather(ControllerSample::physical(keyboard_physical, map));
    let connected: Vec<_> = pads
        .iter()
        .filter(|(entity, pad, _)| {
            controls.pads.contains(&Some(*entity))
                || pad
                    .get_pressed()
                    .any(|button| !matches!(button, GamepadButton::Other(_)))
                || pad.left_stick().abs().max_element() > 0.3
                || pad.right_stick().abs().max_element() > 0.3
        })
        .map(|(entity, _, _)| *entity)
        .collect();
    controls.assign_pads(connected);
    let menu_port = owner
        .as_deref()
        .and_then(super::Owner::scene)
        .and_then(|scene| scene.sim.lifecycle.commands().controller())
        .map(|port| port.index());
    let mut physical_ports: [_; 4] = std::array::from_fn(|_| PhysicalState::default());
    keyboard_physical.track_menu_presses(&mut controls.keyboard_presses, menu_port.is_some());
    physical_ports[0] = keyboard_physical.clone();
    // A pad can begin a partial tilt before its first button press claims a
    // port. Track every device even while the Tech recorder owns the menu.
    controls
        .pad_presses
        .retain(|pad, _| pads.iter().any(|(entity, _, _)| entity == pad));
    for &(entity, _, ref physical) in pads {
        physical.track_menu_presses(
            controls.pad_presses.entry(entity).or_default(),
            menu_port.is_some(),
        );
        if let Some(port) = controls.pads.iter().position(|pad| *pad == Some(entity)) {
            physical_ports[port].merge(physical);
        }
    }
    if let Some(scene) = owner.as_deref_mut().and_then(super::Owner::scene_mut)
        && let Some(candidate) = scene.sim.lifecycle.candidate_mut()
        && candidate.capturing_arte_binding()
        && candidate
            .capture_arte_binding(&physical_ports[menu_port.unwrap_or(0)].capture_inputs(map))
    {
        controls.discard();
        // Discard recorder buttons as well as their pending edges.
        for slot in &mut controls.slots {
            *slot = LocalControls::default();
        }
        // Recording changes the command candidate between fixed visits.
        scene.source.edit();
        return;
    }
    let mut held_bindings = BTreeSet::new();
    for (index, physical) in physical_ports.into_iter().enumerate() {
        if let Some(scene) = owner.as_deref().and_then(super::Owner::scene)
            && let Some(candidate) = scene.sim.lifecycle.candidate()
        {
            let party = candidate.persistent_party();
            let member = |id: ActorId| party.member(scene.characters.get(id.index())?);
            let mut resolution = controls.resolve(
                index,
                &physical,
                map,
                ArteRoster {
                    actors: scene.sim.core.actors(),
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
                && scene.sim.lifecycle.event().is_none()
                && scene.state == super::SceneState::Active
                && scene.sim.core.phase() == BattlePhase::Combat
                && !scene.sim.core.is_paused()
                && scene.frame.unison.is_none();
            controls.route_artes(index, physical, map, resolution, accepting);
        } else {
            controls.slots[index].gather(ControllerSample::physical(&physical, map));
        }
    }
    controls.held_bindings = held_bindings;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::battle::fixtures::actor_id;
    use crate::input::Controls as PlayerInput;
    use crate::input::fixture::{
        self, Change,
        Change::{Button as Push, Lift, Press, Release, Tilt},
        Devices, actor,
    };
    use crate::test_support::prelude::*;
    use Control::{Auto, Manual, SemiAuto};
    use ControllerPort::{Four, One, Three, Two};
    use GamepadButton::East;
    use KeyCode::{
        ArrowRight, ArrowUp, Digit0, Digit1, Digit2, Digit3, Enter, Escape, F11, Home, KeyA, KeyD,
        KeyE, KeyQ, KeyS, KeyT, KeyV, KeyW, KeyX, KeyZ, PageDown, PageUp, ShiftLeft, Space, Tab,
    };
    use resonance_content::input::{
        AxisDirection::LeftRight,
        InputChord,
        PhysicalInput::Axis,
        fixture::{chord, key, pad},
    };

    fn device(
        stick: Vec2,
        camera: Vec2,
        buttons: impl IntoIterator<Item = Action>,
    ) -> ControllerSample {
        let mut sample = ControllerSample {
            stick: quantize(stick),
            c_stick: quantize(camera),
            ..default()
        };
        for action in buttons {
            sample[action].held = true;
        }
        sample
    }

    fn input_app() -> App {
        let mut app = App::new();
        app.init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<PlayerInput>()
            .add_systems(Update, crate::input::gather);
        app
    }

    fn key_frame(app: &mut App, keys: &[KeyCode]) -> Frame {
        let mut input = app.edit_resource::<ButtonInput<KeyCode>>();
        input.reset_all();
        for &key in keys {
            input.press(key);
        }
        app.update();
        app.edit_resource::<PlayerInput>().battle.sample()
    }

    #[test]
    fn consumer_hid_does_not_reserve_a_battle_controller_port() {
        let mut app = input_app();
        let hid = app.spawn_node(Gamepad::default());
        let controller = app.spawn_node(Gamepad::default());
        app.update();
        assert_eq!(
            app.read_resource::<PlayerInput>().battle.devices(),
            [None; 4]
        );
        let mut idle_pad = app.edit_component::<Gamepad>(hid);
        idle_pad.digital_mut().press(GamepadButton::Other(123));
        idle_pad.analog_mut().set(GamepadAxis::LeftStickX, 0.25);
        app.update();
        let controls = &app.read_resource::<PlayerInput>().battle;
        assert_eq!(controls.devices(), [None; 4]);
        // This tilt is large enough for an arte but too small to claim a port.
        let right = Axis(LeftRight);
        assert!(controls.pad_presses[&hid].contains_key(&right));

        let mut pad = app.edit_component::<Gamepad>(controller);
        pad.analog_mut().set(GamepadAxis::LeftStickX, 1.);
        pad.digital_mut().press(GamepadButton::South);
        app.update();
        let controls = &mut app.edit_resource::<PlayerInput>().battle;
        assert_eq!(controls.devices(), [Some(controller), None, None, None]);
        let frame = controls.sample();
        let leader = actor(One, Manual);
        let inputs = inputs(&frame, &[leader]);
        resonance_content::observe!(inputs[0].stick => [70, 0], inputs[0].attack.pressed);

        let mut pad = app.edit_component::<Gamepad>(controller);
        pad.analog_mut().set(GamepadAxis::LeftStickX, 0.);
        pad.digital_mut().reset_all();
        app.update();
        assert_eq!(
            app.read_resource::<PlayerInput>().battle.devices()[0],
            Some(controller)
        );
        let second = app.spawn_node(Gamepad::default());
        app.edit_component::<Gamepad>(second)
            .digital_mut()
            .press(GamepadButton::East);
        app.update();
        assert_eq!(
            app.read_resource::<PlayerInput>().battle.devices(),
            [Some(controller), Some(second), None, None]
        );
    }

    fn inputs(frame: &Frame, actors: &[Actor]) -> Vec<ControlInput> {
        frame
            .actor_inputs(
                actors
                    .iter()
                    .enumerate()
                    .map(|(index, actor)| (actor_id(index), actor, Activity::Idle)),
                resolve_arte,
            )
            .unwrap()
    }

    fn resolve_arte(key: &ArteKey) -> anyhow::Result<TechniqueId> {
        (key.as_str() == "battle/artes/assigned").require("unknown fixture arte")?;
        Ok(TechniqueId(0))
    }

    // Keep press history across renders and choose when a fixed update samples it.
    struct Routing {
        controls: Controls,
        devices: Devices,
        map: Keymap,
        actors: Vec<Actor>,
        roster: Vec<resonance_content::characters::Key>,
        bindings: Vec<ArteBinding>,
    }

    #[derive(PartialEq, Clone, Copy)]
    enum Context {
        Combat,
        Menu,
        Unison,
    }

    impl Routing {
        fn new(bindings: impl Into<Vec<ArteBinding>>) -> Self {
            Self {
                controls: default(),
                devices: default(),
                map: default(),
                actors: vec![actor(One, Manual)],
                roster: vec![],
                bindings: bindings.into(),
            }
        }

        fn assist(mut order: ArteBinding) -> Self {
            order.caster = Some(character("genis"));
            let mut route = Self::new([order]);
            route.actors.push(actor(Two, Auto));
            route.roster = ["lloyd", "genis"].map(character).into();
            route
        }

        fn gather(&mut self, context: Context, changes: impl IntoIterator<Item = Change>) {
            let physical = self.devices.sample(changes);
            let controls = &mut self.controls;
            physical.track_menu_presses(&mut controls.keyboard_presses, context == Context::Menu);
            let mut resolution = controls.resolve(
                0,
                &physical,
                &self.map,
                ArteRoster {
                    actors: &self.actors,
                    characters: &self.roster,
                },
                |_| Some(&self.bindings),
            );
            let active = std::mem::take(&mut resolution.active);
            controls.route_artes(
                0,
                physical,
                &self.map,
                resolution,
                context == Context::Combat,
            );
            controls.held_bindings = active;
        }

        fn frame(&mut self, context: Context, changes: impl IntoIterator<Item = Change>) -> Frame {
            self.gather(context, changes);
            let predicted = self.controls.peek();
            let consumed = self.controls.sample();
            assert_eq!(consumed, predicted);
            consumed
        }

        fn combat(&mut self, changes: impl IntoIterator<Item = Change>) -> Frame {
            self.frame(Context::Combat, changes)
        }

        fn casts(&mut self, changes: impl IntoIterator<Item = Change>) -> bool {
            match self.combat(changes).assigned_artes.len() {
                0 => false,
                1 => true,
                n => panic!("a single controller issued {n} commands"),
            }
        }

        fn leader(&mut self, changes: impl IntoIterator<Item = Change>) -> ControlInput {
            inputs(&self.combat(changes), &self.actors)[0]
        }
    }

    fn character(name: &str) -> resonance_content::characters::Key {
        resonance_content::characters::Key::new(format!("characters/{name}")).unwrap()
    }

    fn shortcut(slot: usize) -> ArteBinding {
        fixture::binding("assigned", InputChord::shortcut(slot).unwrap())
    }

    fn binding<const N: usize>(keys: [&str; N]) -> ArteBinding {
        fixture::binding("assigned", chord(keys.map(key)))
    }

    #[test]
    fn unbound_directions_do_not_fire_neutral_artes_even_when_released() {
        let mut route = Routing::new([binding(["F11"])]);
        assert!(!route.casts([Press(F11), Press(ArrowRight)]));
        assert!(!route.casts([Release(ArrowRight)]));
        route.combat([Release(F11)]);
        assert!(route.casts([Press(F11)]));
    }
    #[test]
    fn cancel_is_an_arte_in_combat_and_cancel_in_menus() {
        let mut route = Routing::new([binding(["Escape"])]);
        let combat = route.combat([Press(Escape)]);
        assert_eq!(combat.assigned_artes.len(), 1);
        assert!(!combat.slots[0][Cancel].pressed);

        let held = route.frame(Context::Menu, []);
        assert!(!held.slots[0][Cancel].pressed && !held.slots[0].selection()[1].pressed);
        // The release and re-press both arrive on the render that closes the menu.
        let menu = route.frame(Context::Menu, [Release(Escape), Press(Escape)]);
        assert_eq!(menu.slots[0].menu().0, Some(MenuAction::Cancel));
        assert!(menu.slots[0].selection()[1].pressed);
        assert!(menu.assigned_artes.is_empty());

        assert!(!route.casts([]));
        assert!(route.casts([Release(Escape), Press(Escape), Release(Escape)]));
    }
    #[test]
    fn a_menu_chord_needs_a_fresh_combat_input() {
        let mut route = Routing::new([binding(["Escape", "KeyD"])]);
        let closing = route.frame(Context::Menu, [Press(Escape), Press(KeyD)]);
        assert_eq!(closing.slots[0].menu().0, Some(MenuAction::Cancel));
        let resumed = route.combat([Press(ArrowRight)]);
        assert!(resumed.assigned_artes.is_empty());
        assert!(resumed.slots[0].stick[0] > 0);
        assert!(route.casts([Release(ArrowRight), Release(Escape), Press(Escape)]));

        // Switching to an eligible alias cannot repeat the arte while Escape stays held.
        route.combat([]);
        assert!(!route.casts([Press(ArrowRight)]));

        // Escape now comes from combat. A fresh alias for the menu direction
        // can finish the chord even while the original movement key stays held.
        route.combat([Release(ArrowRight), Release(KeyD)]);
        route.frame(Context::Menu, [Press(KeyD)]);
        assert!(!route.casts([]));
        assert!(route.casts([Press(ArrowRight)]));
    }

    #[test]
    fn a_fresh_arte_button_uses_a_stick_held_across_menu_close() {
        use Context::{Combat, Menu};
        let mut route = Routing::new([
            fixture::binding("test-66", chord([pad("East")])),
            fixture::binding("test-67", chord([pad("East"), Axis(LeftRight)])),
        ]);
        for (tilt, context, button, expected) in [
            // A tilt that began in combat remains available after the menu.
            (0.9, Combat, Lift(East), None),
            (0.9, Menu, Lift(East), None),
            (0.9, Combat, Push(East), Some(67)),
            (0., Combat, Lift(East), None),
            // The first B closes the menu. Only the second B uses the held tilt.
            (0.4, Menu, Push(East), None),
            (0.4, Combat, Push(East), None),
            (0.4, Combat, Lift(East), None),
            (0.4, Combat, Push(East), Some(67)),
            (0.9, Combat, Push(East), None),
            (0., Combat, Lift(East), None),
            (0., Combat, Push(East), Some(66)),
            (0.4, Combat, Push(East), Some(67)),
        ] {
            let frame = route.frame(context, [Tilt(GamepadAxis::LeftStickX, tilt), button]);
            if context == Menu && matches!(button, Push(_)) {
                assert!(frame.command_input(Some(One), &[]).cancel_b.pressed);
            }
            assert_eq!(
                frame.assigned_artes.first().map(|a| a.technique.clone()),
                expected.map(|id| ArteKey::new(format!("battle/artes/test-{id}")).unwrap()),
                "tilt {tilt}"
            );
        }
    }

    #[test]
    fn free_run_follows_the_held_walk_binding_on_the_players_port() {
        let mut route = Routing::new([]);
        let first = route.leader([Press(ShiftLeft), Press(KeyW)]);
        observe!(first.free_run, first.stick => [0, 70], route.leader([]).free_run);
        assert!(!route.leader([Release(ShiftLeft)]).free_run);
        route.map.assign(Walk, key("KeyT"));
        assert!(!route.leader([Press(ShiftLeft)]).free_run);
        assert!(route.leader([Press(KeyT)]).free_run);
        assert!(
            route
                .leader([Release(KeyT), Push(GamepadButton::LeftTrigger2)])
                .free_run
        );

        let mut route = Routing::new([binding(["ShiftLeft", "KeyV"])]);
        let cast = route.leader([Press(ShiftLeft), Press(KeyV)]);
        observe!(cast.free_run, cast.assigned_arte => Some(TechniqueId(0)));
        let resumed = route.leader([Release(KeyV), Press(KeyW)]);
        observe!(resumed.free_run, resumed.stick => [0, 70], resumed.assigned_arte => None);

        let mut controls = Controls::default();
        controls.slots[1].gather(device(Vec2::NEG_Y, Vec2::ZERO, [Walk]));
        let actors = [actor(Two, SemiAuto), actor(One, Manual), actor(Two, Auto)];
        let routed = inputs(&controls.sample(), &actors);
        observe!(
            routed.len() => 2,
            routed[0].free_run,
            routed[0].stick => [0, -70],
            !routed[1].free_run,
        );
    }

    #[test]
    fn protected_single_inputs_keep_their_normal_combat_actions() {
        use Action::{MoveRight, MoveUp};
        for (key, name, action) in [
            (Space, "Space", Confirm),
            (KeyX, "KeyX", Alternate),
            (Tab, "Tab", Menu),
            (KeyQ, "KeyQ", Previous),
            (KeyE, "KeyE", Next),
            (KeyZ, "KeyZ", Skit),
            (Home, "Home", Start),
            (KeyD, "KeyD", MoveRight),
            (KeyW, "KeyW", MoveUp),
            (ShiftLeft, "ShiftLeft", Walk),
            (Digit1, "Digit1", OrderLeft),
            (Digit3, "Digit3", OrderRight),
            (Digit0, "Digit0", OrderCancel),
            (Digit2, "Digit2", OrderUp),
        ] {
            let mut route = Routing::new([binding([name])]);
            let frame = route.combat([Press(key)]);
            assert!(
                frame.assigned_artes.is_empty(),
                "{action:?} must not be stolen by an invalid binding"
            );
            let sample = frame.slots[0];
            assert!(
                match action {
                    Confirm | Alternate | Menu | Previous | Next | Skit => sample[action].pressed,
                    Start => sample.menu().0 == Some(MenuAction::Details),
                    MoveRight => sample.stick[0] > 0,
                    MoveUp => sample.stick[1] > 0,
                    Walk => sample[Walk].held,
                    _ => sample.order().is_some(),
                },
                "{action:?} lost its normal behavior"
            );
        }
    }
    #[test]
    fn combos_keep_movement_and_unrelated_actions_without_retriggering_on_release() {
        let mut route = Routing::new([binding(["Space", "KeyD"])]);

        route.map.assign(Action::MoveRight, key("KeyD"));
        route.map.assign(Alternate, key("ArrowRight"));
        route.map.validate().unwrap();
        route.frame(Context::Menu, [Press(Escape), Press(KeyD)]);
        // Simulate multiple renders before a fixed update. Attack is already latched.
        let prior = route.devices.sample([Press(Space)]);
        route.controls.slots[0].gather(ControllerSample::physical(&prior, &route.map));
        // D is still held from the menu. A supplies the horizontal direction.
        let combo = route.combat([Press(KeyA), Press(ArrowRight)]);
        assert_eq!(combo.assigned_artes.len(), 1);
        assert!(!combo.slots[0][Confirm].pressed && !combo.slots[0][Confirm].held);
        assert!(
            combo.slots[0][Alternate].pressed,
            "unrelated Guard remains usable"
        );
        let moving = route.combat([Release(KeyD)]);
        assert!(moving.slots[0].stick[0] < 0 && moving.slots[0][Alternate].held);
        let released_modifier = route.combat([Release(ArrowRight), Release(KeyA)]);
        assert!(
            !released_modifier.slots[0][Confirm].pressed
                && !released_modifier.slots[0][Confirm].held
        );
        route.combat([Release(Space)]);
        assert!(route.combat([Press(Space)]).slots[0][Confirm].pressed);
        let alternate = route.combat([Press(KeyD), Press(Enter)]);
        assert!(
            alternate.slots[0][Confirm].pressed,
            "a different Attack binding still works"
        );
    }

    #[test]
    fn a_bound_stick_orders_an_arte_without_moving_the_cast_cursor() {
        use GamepadAxis::{LeftStickX, LeftStickY, RightStickX, RightStickY};
        use resonance_content::input::AxisDirection::*;

        for (axis, vertical, direction, final_tilt, other_tap) in [
            (LeftStickX, None, LeftRight, 0.75, 0),
            (RightStickX, None, RightRight, 0.75, 0),
            (LeftStickX, Some(LeftStickY), LeftUp, 0.75, 0),
            (RightStickX, Some(RightStickY), RightUp, 0.75, 0),
            // The bound tilt can relax before the button press. A tap of the other stick still counts.
            (LeftStickX, None, LeftRight, 0.4, 0),
            (RightStickX, None, RightRight, 0.4, -1),
        ] {
            let mut route = Routing::assist(fixture::binding(
                "assigned",
                chord([pad("East"), Axis(direction)]),
            ));
            // Order the other party member while continuing the player's own chant.
            let other = if axis == LeftStickX {
                RightStickX
            } else {
                LeftStickX
            };
            let tilt = [Tilt(axis, 0.75), Tilt(other, f32::from(other_tap))];
            route.gather(
                Context::Combat,
                tilt.into_iter().chain(vertical.map(|v| Tilt(v, 1.))),
            );
            route.gather(
                Context::Combat,
                [Tilt(axis, final_tilt), Tilt(other, 0.), Push(East)],
            );
            let inputs = inputs(&route.controls.sample(), &route.actors);
            observe!(format_args!("{direction:?} at {final_tilt}");
                inputs[0].assigned_assist => Some((actor_id(1), TechniqueId(0)));
                inputs[0].cast_target_step => other_tap;
            );
            if axis == LeftStickX {
                assert!(inputs[0].stick[0] > 0);
            }
        }
    }
    #[test]
    fn contextual_controls_never_execute_arte_bindings_or_consume_their_buttons() {
        let mut route = Routing::new([binding(["Space", "KeyD"])]);
        // Unison uses the face buttons even when a combat chord matches.
        let frame = route.frame(Context::Unison, [Press(Space), Press(KeyD)]);
        let chord = route.bindings[0].chord.0.clone();
        let slot = frame.slots[0];
        observe!("matched combat chord during unison";
            route.controls.held_bindings.contains(&(0,chord));
            frame.assigned_artes.is_empty();
            slot[Confirm].pressed;
            slot.selection()[0].pressed;
            slot.stick[0]>0;
        );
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
            let sample = device(stick, c_stick, left.then_some(OrderLeft));
            let mut controls = Controls::default();
            controls.slots[0].gather(sample);
            let predicted = controls.peek().slots[0];
            assert_eq!(predicted.menu().0, Some(expected));
            for _ in 0..60 {
                controls.slots[0].gather(ControllerSample::default());
                assert_eq!(controls.peek().slots[0].menu().0, Some(expected));
            }
            let actual = controls.sample().slots[0];
            resonance_content::observe!(
                actual.menu().0 => predicted.menu().0,
                actual.directions.map(|d| d.pressed) => predicted.directions.map(|d| d.pressed),
            );
            for _ in 0..60 {
                assert_eq!(controls.sample().slots[0].menu().0, None);
            }
            controls.slots[0].gather(sample);
            controls.discard();
            controls.slots[0].gather(ControllerSample::default());
            assert_eq!(controls.sample().slots[0].menu().0, None);
        }
    }

    #[test]
    fn position_taps_survive_higher_priority_actions_but_do_not_repeat() {
        for (stick, action, pressed) in [
            (Vec2::NEG_X, MenuAction::PreviousPosition, [true, false]),
            (Vec2::X, MenuAction::NextPosition, [false, true]),
        ] {
            let mut controls = LocalControls::default();
            controls.gather(device(Vec2::ZERO, stick, []));
            let mut tap = controls.clone();
            tap.gather(ControllerSample::default());
            tap.current[Confirm].pressed = true;
            let first = tap.sample();
            assert_eq!(first.menu().0, Some(MenuAction::Confirm));
            assert_eq!(first.menu().1.position_pressed, pressed);
            assert_eq!(tap.sample().menu().1.position_pressed, [false; 2]);

            assert_eq!(controls.sample().menu().1.position_pressed, pressed);
            for _ in 1..NAVIGATION.initial_delay {
                controls.sample();
            }
            let repeat = controls.sample();
            assert_eq!(repeat.menu().0, Some(action));
            assert_eq!(repeat.menu().1.position_pressed, [false; 2]);
        }
    }

    #[test]
    fn shift_tab_does_not_open_battle_commands() {
        let mut app = input_app();
        let shifted = key_frame(&mut app, &[ShiftLeft, Tab]);
        assert!(!shifted.slots[0][Menu].pressed);
        assert!(key_frame(&mut app, &[Tab]).slots[0][Menu].pressed);
    }

    #[test]
    fn actions_latch_short_presses_once_and_share_result_buttons() {
        let actions = |s: ControllerSample| Action::BATTLE.map(|action| s[action]);
        for (physical, action) in Action::BATTLE.into_iter().enumerate() {
            let mut controls = Controls::default();
            controls.slots[0].gather(device(Vec2::ZERO, Vec2::ZERO, [action]));
            controls.slots[0].gather(ControllerSample::default());
            let frame = controls.sample();
            let sample = frame.slots[0];
            for (logical, button) in actions(sample).iter().enumerate() {
                assert_eq!(button.pressed, logical == physical);
                assert_eq!(button.released, button.pressed);
                assert!(!button.held);
            }
            let activation = (action == Skit).then_some(UnisonInput::Activate(actor_id(0)));
            observe!(format_args!("tap {action:?}");
                frame.confirm() => physical == 0;
                frame.cook() => physical == 2;
                frame.unison_input(&[actor(One,Manual)],None) => activation;
            );
            for (slot, button) in sample.selection().iter().enumerate() {
                assert_eq!(button.pressed, slot == physical);
            }
            assert_eq!(
                actions(controls.sample().slots[0]),
                [BattleButton::default(); 7]
            );
        }
    }

    #[test]
    fn actor_and_command_readers_share_immutable_controller_samples() {
        let mut controls = Controls::default();
        let actors = [
            actor(Four, Manual),
            actor(One, SemiAuto),
            actor(Three, Manual),
            actor(Two, SemiAuto),
        ];
        for (slot, controls) in controls.slots.iter_mut().enumerate() {
            let stick = if slot.is_multiple_of(2) {
                Vec2::X
            } else {
                Vec2::NEG_X
            };
            controls.gather(device(stick, Vec2::ZERO, [Confirm, Menu]));
        }
        let frame = controls.sample();
        assert_eq!(frame.command_input(None, &actors).controller, Four);
        assert_eq!(frame.command_input(Some(Two), &actors).controller, Two);
        for _ in 0..2 {
            let inputs = inputs(&frame, &actors);
            assert_eq!(inputs.len(), 4);
            for (input, actor) in inputs.iter().zip(&actors) {
                let sign = if actor.control_slot.index().is_multiple_of(2) {
                    1
                } else {
                    -1
                };
                observe!(format_args!("port {:?}", actor.control_slot);
                    input.horizontal_pressed => sign;
                    input.target_step => sign;
                    input.cast_target_step => sign;
                    input.attack.held && input.attack.pressed;
                );
            }
        }
        let next = controls.sample();
        assert!(
            inputs(&next, &actors)
                .iter()
                .all(|input| input.attack.held && !input.attack.pressed)
        );
        let mut changed = actors;
        changed[0].control = Auto;
        changed[2].side = Side::Enemy;
        assert_eq!(inputs(&next, &changed).len(), 2);
    }

    #[test]
    fn direction_repeat_keeps_battle_sticks_separate_from_shared_menu_dpad() {
        let mut analog = LocalControls::default();
        let mut digital = LocalControls::default();
        analog.current.stick[0] = STICK_RANGE as i8;
        digital.current[OrderRight].held = true;
        assert_eq!(analog.sample().directions[0].step, 1);
        let first = digital.sample();
        assert_eq!(first.directions[0].step, 0);
        assert_eq!(first.menu().0, Some(MenuAction::Right));
        let events: Vec<_> = (0..60)
            .map(|_| {
                let a = analog.sample();
                let b = digital.sample();
                observe!("stick and D-pad repeat";
                    a.directions[0].step == 1 => b.menu().0 == Some(MenuAction::Right);
                    b.directions[0].step => 0;
                    [a.directions[0].pressed, a.directions[1].pressed] => [0; 2];
                );
                a.directions[0].step
            })
            .collect();
        assert!(events.contains(&0));
        assert!(events.contains(&1));
        analog.current.c_stick[0] = -(STICK_RANGE as i8);
        assert_eq!(analog.sample().cast_target_step, -1);
        assert_eq!(analog.sample().cast_target_step, 0);
        assert_eq!(first.cast_target_step, 0);
        analog.current[OrderLeft].held = true;
        assert_eq!(analog.sample().menu().0, None);
        analog.current.stick[0] = 0;
        let digital_only = analog.sample();
        assert_eq!(digital_only.directions[0].step, 0);
        assert_eq!(digital_only.menu().0, Some(MenuAction::Left));
    }

    #[test]
    fn quick_orders_latch_once_without_battle_navigation_or_hold_repeat() {
        let mut app = input_app();
        for (key, order) in [
            (Digit1, QuickOrder::LeftPreset),
            (Digit2, QuickOrder::UpperPreset),
            (Digit3, QuickOrder::RightPreset),
            (Digit0, QuickOrder::Cancel),
        ] {
            key_frame(&mut app, &[]);
            let frame = key_frame(&mut app, &[key]);
            assert_eq!(frame.order(), Some(order));
            let actor_input = inputs(&frame, &[actor(One, Manual)])[0];
            assert_eq!(actor_input.stick, [0; 2]);
            assert_eq!(actor_input.horizontal_pressed, 0);
            assert_eq!(actor_input.vertical_pressed, 0);
            assert_eq!(actor_input.target_step, 0);
            assert_eq!(frame.command_input(Some(One), &[]).step, 0);
            for _ in 0..60 {
                assert_eq!(
                    app.edit_resource::<PlayerInput>().battle.sample().order(),
                    None
                );
            }
        }
        let mut controls = Controls::default();
        controls.slots[3].gather(device(Vec2::ZERO, Vec2::ZERO, [OrderUp]));
        controls.slots[3].gather(ControllerSample::default());
        assert_eq!(controls.sample().order(), Some(QuickOrder::UpperPreset));
        assert_eq!(controls.sample().order(), None);
    }

    #[test]
    fn directional_assignments_follow_the_keymap_and_only_fire_on_a_fresh_press() {
        let mut map = Keymap::default();
        map.assign(Cancel, key("KeyT"));
        let mut choices = (0..6)
            .map(|slot| {
                fixture::binding(format!("slot-{slot}"), InputChord::shortcut(slot).unwrap())
            })
            .collect::<Vec<_>>();
        choices.push(binding(["F11"]));
        for (movement, button, slot) in [
            (None, KeyT, 0),
            (Some(KeyW), KeyT, 1),
            (Some(KeyS), KeyT, 2),
            (Some(ArrowRight), KeyT, 3),
            (Some(KeyA), KeyT, 3),
            (Some(KeyA), PageUp, 4),
            (Some(KeyW), PageDown, 5),
            (None, F11, 6),
        ] {
            let mut route = Routing::new(choices.clone());
            route.map = map.clone();
            let frame = route.combat(movement.map(Press).into_iter().chain([Press(button)]));
            observe!(format_args!("{movement:?} + {button:?}");
                frame.assigned_artes.len() => 1;
                frame.assigned_artes[0].technique => choices[slot].technique;
                frame.slots[0][Cancel].held => button == KeyT;
                !route.casts([]);
            );
            assert!(!route.casts(movement.map(Release)));
        }
    }

    #[test]
    fn the_same_pad_button_can_cast_or_order_an_ally_on_different_players() {
        let names = ["lloyd", "colette", "genis"].map(character);
        // The players have swapped places since battle preparation.
        let party = [actor(Two, SemiAuto), actor(One, Manual), actor(Three, Auto)];
        let direct = fixture::binding("assigned", chord([pad("East")]));
        let mut order = direct.clone();
        order.caster = Some(names[2].clone());
        let bindings = [[direct], [order]];
        let map = Keymap::default();
        let mut controls = Controls::default();
        let pressed = Devices::default().sample([Push(East)]);
        for (port, issuer) in [Some(1), Some(0), None].into_iter().enumerate() {
            let physical = pressed.clone();
            let resolution = controls.resolve(
                port,
                &physical,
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
            controls.route_artes(port, physical, &map, resolution, true);
        }
        let frame = controls.sample();
        assert!(!frame.slots[0][Cancel].pressed && !frame.slots[1][Cancel].pressed);
        assert!(frame.slots[2][Cancel].pressed);
        let inputs = inputs(&frame, &party);
        assert_eq!(inputs.len(), 2);
        let arte = TechniqueId(0);
        assert_eq!(inputs[0].assigned_arte, Some(arte));
        assert_eq!(inputs[0].assigned_assist, None);
        assert_eq!(inputs[1].assigned_arte, None);
        assert_eq!(inputs[1].assigned_assist, Some((actor_id(2), arte)));
    }

    #[test]
    fn an_unavailable_or_player_controlled_ally_cannot_consume_a_recorded_button() {
        use resonance_battle::ActorAvailability::{Absent, Active, Dead, Petrified};
        for (mode, availability) in [
            (Manual, Active),
            (SemiAuto, Active),
            (Auto, Absent),
            (Auto, Dead),
            (Auto, Petrified),
        ] {
            let mut route = Routing::assist(binding(["Escape"]));
            route.actors[1].control = mode;
            route.actors[1].availability = availability;
            let frame = route.combat([Press(Escape)]);
            assert!(frame.assigned_artes.is_empty());
            assert!(frame.slots[0][Cancel].pressed);
        }
    }

    #[test]
    fn camera_assists_resolve_the_current_roster_even_while_a_tech_is_held() {
        let names = ["lloyd", "genis"].map(character);
        let mut map = Keymap::default();
        map.assign(Action::CameraUp, key("KeyV"));
        let tech = shortcut(1);
        let mut assist = shortcut(4);
        let id = TechniqueId(0);
        for (roster, target, direct, ally) in [
            (&names[..], 1, None, Some((actor_id(1), id))),
            (&names[..], 0, Some(id), None),
            (&names[..1], 1, None, None),
        ] {
            assist.caster = Some(names[target].clone());
            let mut route = Routing::new([tech.clone(), assist.clone()]);
            route.actors.push(actor(Two, Auto));
            route.roster = roster.to_vec();
            route.map = map.clone();
            if ally.is_some() {
                assert_eq!(
                    route.leader([Press(ArrowUp), Press(Escape)]).assigned_arte,
                    Some(id)
                );
            }
            let input = route.leader([Press(KeyV)]);
            assert_eq!(input.assigned_arte, direct);
            assert_eq!(input.assigned_assist, ally);
            if ally.is_some() {
                assert!(input.technique.held);
            }
            let held = route.leader([]);
            assert!(held.assigned_arte.is_none() && held.assigned_assist.is_none());
        }
    }

    #[test]
    fn removing_an_earlier_assignment_cannot_repeat_a_held_command() {
        let mut route = Routing::new([binding(["F12"]), binding(["F11"])]);
        assert!(route.casts([Press(F11)]));
        route.bindings.remove(0);
        assert!(!route.casts([]));
    }

    #[test]
    fn recorded_chord_and_shortcut_compete_for_one_command() {
        let recorded = fixture::binding("override", chord([key("Escape"), key("ArrowUp")]));
        let mut route = Routing::new([shortcut(1), recorded]);
        let frame = route.combat([Press(ArrowUp), Press(Escape)]);
        resonance_content::observe!(
            frame.assigned_artes.len() => 1,
            frame.assigned_artes[0].technique => route.bindings[1].technique,
            !route.casts([Release(ArrowUp)]),
        );
    }

    #[test]
    fn loading_and_auto_control_do_not_retrigger_held_directions() {
        let mut controls = Controls::default();
        controls.slots[2].gather(device(Vec2::ONE, Vec2::Y, []));
        controls.discard();
        let frame = controls.sample();
        let mut actors = [actor(Three, Auto)];
        assert!(inputs(&frame, &actors).is_empty());
        actors[0].control = Manual;
        let manual = inputs(&frame, &actors)[0];
        assert_eq!([manual.horizontal_pressed, manual.vertical_pressed], [0; 2]);
        assert!(manual.assigned_assist.is_none());
    }

    #[test]
    fn menus_use_the_owner_and_do_not_mix_direction_or_other_pad_buttons() {
        let mut controls = Controls::default();
        controls.slots[2].gather(device(Vec2::ONE, Vec2::ZERO, [Confirm]));
        controls.slots[0].current[Cancel].pressed = true;
        let frame = controls.sample();
        let input = frame.command_input(Some(Three), &[]);
        assert_eq!(input.shared_menu, Some(MenuAction::Confirm));
        assert!(input.confirm_a.pressed && !input.cancel_b.pressed);
        let held = input.raw_menu;
        assert_eq!(held.direction, [1., 1.]);
        assert!(held.pressed(Button::Up));
        assert!(held.pressed(Button::Right));
        assert!(held.held_buttons.contains(Button::Accept));
        assert!(!held.pressed(Button::Cancel));
        // Simultaneous actions have a deterministic priority instead of an invalid combination.
        controls.slots[2].current[Confirm].pressed = true;
        controls.slots[2].current[Cancel].pressed = true;
        controls.slots[2].current[Start].pressed = true;
        let frame = controls.sample();
        assert_eq!(frame.slots[2].menu().0, Some(MenuAction::Cancel));
        let strip = frame.command_input(Some(Three), &[]);
        assert!(strip.control_mode && strip.cancel_b.pressed);
        assert_eq!(strip.shared_menu, Some(MenuAction::Cancel));
        controls.slots[2].current[Confirm].pressed = true;
        controls.slots[2].current[Start].pressed = true;
        let frame = controls.sample();
        assert_eq!(frame.slots[2].menu().0, Some(MenuAction::Details));
        assert!(frame.command_input(Some(Three), &[]).control_mode);
        assert!(!frame.command_input(Some(One), &[]).control_mode);
    }

    #[test]
    fn character_switch_uses_the_owners_mapped_unison_button_and_latches_once() {
        let mut controls = Controls::default();
        let mut map = Keymap::default();
        map.assign(Skit, key("KeyX"));
        let sample = ControllerSample::physical(&Devices::default().sample([Press(KeyX)]), &map);
        controls.slots[0].gather(sample);
        controls.slots[0].gather(ControllerSample::default());
        let changed = |frame: &Frame, port| frame.command_input(Some(port), &[]).change_character;
        let frame = controls.sample();
        assert!(changed(&frame, One));
        assert!(!changed(&frame, Two));
        assert!(!changed(&controls.sample(), One));
    }

    #[test]
    fn disconnect_keeps_other_slots_and_restores_latched_keyboard_input() {
        let mut world = World::new();
        let pads: [_; 5] = std::array::from_fn(|_| world.spawn_empty().id());
        let mut controls = Controls::default();
        controls.assign_pads(pads[..4].to_vec());
        let assigned = controls.devices();
        controls.assign_pads(vec![pads[3], pads[1], pads[0], pads[2]]);
        assert_eq!(controls.devices(), assigned);
        let key = device(Vec2::ZERO, Vec2::ZERO, [Confirm]);
        controls.keyboard.gather(key);
        controls.keyboard.gather(ControllerSample::default());
        controls.slots[0].current[Cancel].held = true;
        controls.slots[1].current[Alternate].held = true;
        // Device identity ordering is opaque; disconnect the assigned slots.
        let retained = [assigned[2].unwrap(), assigned[3].unwrap()];
        controls.assign_pads(retained.to_vec());
        let frame = controls.sample();
        assert!(frame.confirm());
        assert!(frame.slots[0][Confirm].released && frame.slots[0][Cancel].released);
        assert!(!frame.slots[0][Cancel].held);
        assert!(!frame.connected[0] && !frame.connected[1]);
        assert_eq!(&controls.devices()[2..], &assigned[2..]);
        controls.assign_pads(vec![retained[1], retained[0], pads[4]]);
        assert_eq!(controls.devices()[0], Some(pads[4]));
        controls.slots[0].gather(key);
        assert!(controls.sample().confirm());
    }

    #[test]
    fn automatic_actors_read_only_enabled_interactions_without_consuming_manual_input() {
        use resonance_battle::RecoilKind;
        let mut actors: [_; 6] = std::array::from_fn(|_| actor(Three, Auto));
        actors[1].equipment.ex.insert(Ex::Rhythm);
        actors[2].equipment.ex.insert(Ex::Charge);
        actors[3].equipment.ex.insert(Ex::DoubleJump);
        actors[4].equipment.ex.insert(Ex::SpellRevenge);
        actors[4].reaction.recoil.kind = RecoilKind::Down;
        actors[5].control = Manual;
        let mut controls = Controls::default();
        controls.slots[2].gather(device(Vec2::ONE, Vec2::ZERO, Action::BATTLE));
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
                .map(|(i, actor)| (actor_id(i), actor, activities[i]))
                .collect();
            if reverse {
                readers.reverse();
            }
            let mut routed = frame.actor_inputs(readers, resolve_arte).unwrap();
            routed.sort_by_key(|input| input.actor.index());
            observe!(format_args!("automatic actors, reversed={reverse}");
                routed.len() => actors.len();
                routed.iter().all(|input| input.delay_spell.held);
                routed[0].attack => BattleButton::default();
                routed[1].attack.pressed && !routed[1].attack.held;
                routed[2].attack.held && !routed[2].attack.pressed;
                routed[3].vertical_pressed => 1;
                routed[3].stick => [0; 2];
                routed[4].technique => BattleButton::default();
                routed[5].technique.held;
                routed[4].stick => [0; 2];
                routed[5].attack.pressed && !routed[5].technique.pressed && routed[5].guard.pressed;
                routed[..5].iter().all(|i| !i.guard.held && !i.taunt.held && !i.target.held);
            );
        }
        controls.slots[2].gather(ControllerSample::default());
        let released = inputs(&controls.sample(), &actors);
        assert!(released.iter().all(|input| input.delay_spell.released));
        let next = inputs(&controls.sample(), &actors);
        assert_eq!(next.len(), 2); // Charge tracks release; the manual actor remains active.
        assert!(!next[0].attack.held);
        for actor in &mut actors[..5] {
            actor.equipment.ex.set(Ex::Charge, false);
        }
        assert_eq!(inputs(&frame, &actors).len(), 6); // Delay Spell remains independently readable.
        let mut no_delay = frame;
        no_delay.slots[2][Previous] = BattleButton::default();
        assert_eq!(inputs(&no_delay, &actors).len(), 1);
    }
}
