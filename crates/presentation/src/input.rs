//! Translate physical devices once, then apply the user's standard action bindings.
use bevy::{
    ecs::system::SystemParam,
    input::{ButtonState, keyboard::KeyboardInput},
    prelude::*,
    window::PrimaryWindow,
};
use resonance_battle::{Actor, ActorId, Control, Side};
use resonance_content::input::{
    ArteAction, ArteBinding, AxisDirection, Keymap, PhysicalInput, StandardAction,
};
use std::collections::{BTreeMap, BTreeSet};

const STICK_DEAD_ZONE: f32 = 0.2;
const FLIGHT_AXIS_DEAD_ZONE: f32 = 0.16;

fn radial_dead_zone(stick: Vec2) -> Vec2 {
    let length = stick.length();
    if length <= STICK_DEAD_ZONE {
        return Vec2::ZERO;
    }
    stick * (((length - STICK_DEAD_ZONE) / (1. - STICK_DEAD_ZONE)).min(1.) / length)
}

#[derive(Clone, Default)]
pub(crate) struct PhysicalState {
    values: BTreeMap<PhysicalInput, f32>,
    pub pressed: BTreeSet<PhysicalInput>,
}
impl PhysicalState {
    pub fn keyboard(keys: &ButtonInput<KeyCode>) -> Self {
        let mut state = Self::default();
        for key in keys.get_pressed() {
            state
                .values
                .insert(PhysicalInput::Key(format!("{key:?}")), 1.);
        }
        for key in keys.get_just_pressed() {
            state.pressed.insert(PhysicalInput::Key(format!("{key:?}")));
        }
        state
    }
    pub fn gamepad(pad: &Gamepad) -> Self {
        let mut state = Self::default();
        for button in pad.get_pressed() {
            state
                .values
                .insert(PhysicalInput::Button(format!("{button:?}")), 1.);
        }
        for button in pad.get_just_pressed() {
            state
                .pressed
                .insert(PhysicalInput::Button(format!("{button:?}")));
        }
        state.merge_sticks(pad, radial_dead_zone, 0.);
        state
    }
    fn merge_sticks(&mut self, pad: &Gamepad, filter: fn(Vec2) -> Vec2, axis_dead_zone: f32) {
        use AxisDirection::*;
        for (stick, [negative_x, positive_x, negative_y, positive_y]) in [
            (pad.left_stick(), [LeftLeft, LeftRight, LeftDown, LeftUp]),
            (
                pad.right_stick(),
                [RightLeft, RightRight, RightDown, RightUp],
            ),
        ] {
            let stick = filter(stick);
            for (axis, value) in [
                (negative_x, -stick.x),
                (positive_x, stick.x),
                (negative_y, -stick.y),
                (positive_y, stick.y),
            ] {
                if value > axis_dead_zone {
                    let entry = self.values.entry(PhysicalInput::Axis(axis)).or_default();
                    *entry = entry.max(value);
                }
            }
        }
    }
    pub fn merge(&mut self, other: &Self) {
        for (input, value) in &other.values {
            let entry = self.values.entry(input.clone()).or_default();
            *entry = entry.max(*value);
        }
        self.pressed.extend(other.pressed.iter().cloned());
    }
    pub fn held(&self) -> BTreeSet<PhysicalInput> {
        self.values
            .iter()
            .filter(|(_, value)| **value > 0.65)
            .map(|(input, _)| input.clone())
            .collect()
    }
    pub fn capture_inputs(&self, keymap: &Keymap) -> BTreeSet<PhysicalInput> {
        self.capture_matching_inputs(keymap, |_| true)
    }
    fn capture_matching_inputs(
        &self,
        keymap: &Keymap,
        include: impl Fn(&PhysicalInput) -> bool,
    ) -> BTreeSet<PhysicalInput> {
        // Moderate tilts count, but each stick contributes only its strongest
        // direction. Vertical wins ties, giving bindings four cardinal directions.
        let mut inputs: BTreeSet<_> = self
            .values
            .iter()
            .filter(|(input, value)| matches!(input, PhysicalInput::Axis(_)) || **value > 0.65)
            .map(|(input, _)| input)
            .chain(&self.pressed)
            .filter(|input| include(input))
            .cloned()
            .collect();
        for source in resonance_content::input::DirectionSource::ALL {
            let strongest = inputs
                .iter()
                .filter_map(|input| {
                    let direction = keymap.direction(input)?;
                    (direction.source == source).then_some((input, direction.slot))
                })
                .max_by(|(a, a_slot), (b, b_slot)| {
                    let strength = |input| self.values.get(input).copied().unwrap_or(0.);
                    strength(a)
                        .total_cmp(&strength(b))
                        .then_with(|| a_slot.vertical().cmp(&b_slot.vertical()))
                })
                .map(|(input, _)| input.clone());
            inputs.retain(|input| {
                keymap.direction(input).is_none_or(|direction| {
                    direction.source != source || Some(input) == strongest.as_ref()
                })
            });
        }
        inputs
    }
    /// A release and a fresh digital press may arrive in the same render.
    /// Stick directions stay held through partial tilts until they return to center.
    pub fn retain_held(&self, inputs: &mut BTreeSet<PhysicalInput>) {
        inputs.retain(|input| self.values.contains_key(input) && !self.pressed.contains(input));
    }
    pub fn without(&self, consumed: &BTreeSet<PhysicalInput>) -> Self {
        Self {
            values: self
                .values
                .iter()
                .filter(|(input, _)| !consumed.contains(*input))
                .map(|(input, value)| (input.clone(), *value))
                .collect(),
            pressed: self.pressed.difference(consumed).cloned().collect(),
        }
    }
    pub fn restore_input(&mut self, source: &Self, input: &PhysicalInput) {
        if let Some(value) = source.values.get(input) {
            self.values.insert(input.clone(), *value);
        }
        if source.pressed.contains(input) {
            self.pressed.insert(input.clone());
        }
    }
    fn standard_input(&self, input: &PhysicalInput) -> bool {
        // Preserve the platform overlay shortcut without opening the game menu.
        !matches!(input, PhysicalInput::Key(key) if key == "Tab"
            && ["ShiftLeft", "ShiftRight"].into_iter().any(|shift| self.values.contains_key(&PhysicalInput::Key(shift.into()))))
    }
    pub fn value(&self, map: &Keymap, action: StandardAction) -> f32 {
        map.get(action)
            .iter()
            .filter(|i| self.standard_input(i))
            .filter_map(|i| self.values.get(i))
            .copied()
            .fold(0., f32::max)
    }
    pub fn down(&self, map: &Keymap, action: StandardAction) -> bool {
        self.value(map, action) > 0.5
    }
    pub fn edge(&self, map: &Keymap, action: StandardAction) -> bool {
        map.get(action)
            .iter()
            .any(|i| self.standard_input(i) && self.pressed.contains(i))
    }

    /// Navigation latches stick edges from the resolved movement vector.
    pub fn digital_edge(&self, map: &Keymap, action: StandardAction) -> bool {
        map.get(action).iter().any(|input| {
            !matches!(input, PhysicalInput::Axis(_))
                && self.standard_input(input)
                && self.pressed.contains(input)
        })
    }

    /// Remember where each physical press began, including partial stick tilts.
    pub fn track_menu_presses(
        &self,
        started_in_menu: &mut BTreeMap<PhysicalInput, bool>,
        menu_open: bool,
    ) {
        started_in_menu.retain(|input, _| self.values.contains_key(input));
        for input in self.values.keys() {
            if !started_in_menu.contains_key(input) {
                started_in_menu.insert(input.clone(), menu_open);
            }
        }
        // A digital release and re-press can arrive together, even for the
        // same key that closed the menu on the previous render.
        for input in &self.pressed {
            started_in_menu.insert(input.clone(), menu_open);
        }
    }
    pub fn track_edges(&mut self, previous: &mut BTreeSet<PhysicalInput>) {
        let held = self.held();
        self.pressed.extend(
            held.difference(previous)
                .filter(|input| matches!(input, PhysicalInput::Axis(_)))
                .cloned(),
        );
        *previous = held;
    }
    pub fn movement(&self, map: &Keymap) -> Vec2 {
        use StandardAction::*;
        Vec2::new(
            self.value(map, MoveRight) - self.value(map, MoveLeft),
            self.value(map, MoveUp) - self.value(map, MoveDown),
        )
    }
    pub fn flight_movement<'a>(
        mut self,
        map: &Keymap,
        pads: impl IntoIterator<Item = &'a Gamepad>,
    ) -> Vec2 {
        // Even a small tilt commands full bank or pitch in flight. Filter the
        // raw axes independently before resolving the player's movement bindings.
        self.replace_sticks(pads, FLIGHT_AXIS_DEAD_ZONE);
        self.movement(map)
    }
    pub fn world_camera<'a>(
        mut self,
        map: &Keymap,
        pads: impl IntoIterator<Item = &'a Gamepad>,
    ) -> Vec2 {
        // Travel applies its own per-axis dead zone to the camera stick.
        self.replace_sticks(pads, 0.);
        self.camera(map)
    }
    fn replace_sticks<'a>(&mut self, pads: impl IntoIterator<Item = &'a Gamepad>, dead_zone: f32) {
        self.values
            .retain(|input, _| !matches!(input, PhysicalInput::Axis(_)));
        for pad in pads {
            self.merge_sticks(pad, std::convert::identity, dead_zone);
        }
    }
    pub fn camera(&self, map: &Keymap) -> Vec2 {
        use StandardAction::*;
        Vec2::new(
            self.value(map, CameraRight) - self.value(map, CameraLeft),
            self.value(map, CameraUp) - self.value(map, CameraDown),
        )
    }
}

/// Host shortcuts share physical bindings with gameplay, including controllers,
/// while keyboard repeats and events for other windows never create new edges.
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) struct HostActions;

/// Resolve host shortcuts once, before any input recorder can finish this frame.
#[derive(Resource, Default)]
pub(super) struct HostInput {
    actions: Vec<StandardAction>,
    pub slow_motion: bool,
}

impl HostInput {
    pub fn pressed(&self, action: StandardAction) -> bool {
        self.actions.contains(&action)
    }
}

pub(super) fn install(app: &mut App) {
    app.init_resource::<HostInput>()
        // Every host action runs before a field recorder can finish this frame.
        .configure_sets(
            PreUpdate,
            HostActions.before(crate::field_view::gather_controls),
        )
        .add_systems(
            PreUpdate,
            gather_host_input
                .after(bevy::input::InputSystems)
                .before(HostActions),
        );
}

/// Stick shortcuts latch until the direction is released well below the press
/// threshold. Each controller owns its latches before its edges are merged.
#[derive(Default)]
struct HostAxes(BTreeSet<PhysicalInput>);

impl HostAxes {
    fn sample(&mut self, physical: &mut PhysicalState) {
        const PRESS: f32 = 0.65;
        const RELEASE: f32 = 0.35;
        self.0.retain(|input| {
            physical
                .values
                .get(input)
                .is_some_and(|value| *value > RELEASE)
        });
        for (input, value) in &physical.values {
            if matches!(input, PhysicalInput::Axis(_))
                && *value > PRESS
                && self.0.insert(input.clone())
            {
                physical.pressed.insert(input.clone());
            }
        }
    }
}

#[derive(SystemParam)]
struct HostDevices<'w, 's> {
    keys: Res<'w, ButtonInput<KeyCode>>,
    keyboard: MessageReader<'w, 's, KeyboardInput>,
    windows: Query<'w, 's, Entity, With<PrimaryWindow>>,
    pads: Query<'w, 's, (Entity, &'static Gamepad)>,
    axes: Local<'s, BTreeMap<Entity, HostAxes>>,
}
impl HostDevices<'_, '_> {
    fn sample(&mut self) -> PhysicalState {
        let mut physical = PhysicalState::keyboard(&self.keys);
        let primary = self.windows.single().ok();
        let presses: BTreeSet<_> = self
            .keyboard
            .read()
            .filter(|event| {
                Some(event.window) == primary
                    && event.state == ButtonState::Pressed
                    && !event.repeat
            })
            .map(|event| PhysicalInput::Key(format!("{:?}", event.key_code)))
            .collect();
        physical.pressed.retain(|input| presses.contains(input));
        self.axes.retain(|entity, _| self.pads.contains(*entity));
        for (entity, pad) in &self.pads {
            let mut state = PhysicalState::gamepad(pad);
            self.axes.entry(entity).or_default().sample(&mut state);
            physical.merge(&state);
        }
        physical
    }
}

fn gather_host_input(
    mut devices: HostDevices,
    session: Option<Res<crate::new_game::Session>>,
    title: Option<Res<crate::saves::title::TitleMenu>>,
    preferences: Option<Res<crate::config::Preferences>>,
    battle: Option<Res<crate::battle::Owner>>,
    mut input: ResMut<HostInput>,
) {
    // Consume device edges even while recording so held inputs cannot leak on exit.
    let physical = devices.sample();
    input.actions.clear();
    input.slow_motion = false;
    if battle
        .as_ref()
        .is_some_and(|battle| battle.capturing_arte_binding())
    {
        return;
    }
    let menu = active_menu(
        session.as_ref().and_then(|session| session.menu()),
        title.as_ref().map(|title| &title.0),
    )
    .map(|(_, menu)| menu);
    if menu.is_some_and(|menu| menu.default_keymap() || menu.needs_physical_capture()) {
        return;
    }
    let party = battle
        .as_ref()
        .and_then(|battle| battle.prompt_party())
        .or_else(|| {
            session
                .as_ref()
                .and_then(|session| session.events().world.party.as_ref())
        });
    let map = active_keymap(menu, party, preferences.as_deref());
    input.actions.extend(
        StandardAction::HOST
            .into_iter()
            .filter(|&action| physical.edge(&map, action)),
    );
    input.slow_motion = physical.pressed.iter().any(|key| {
        matches!(key, PhysicalInput::Key(name) if name == "F10")
            && !map.bindings.iter().any(|inputs| inputs.contains(key))
            && !party.is_some_and(|party| {
                party.members.iter().any(|member| {
                    member
                        .active_bindings()
                        .any(|binding| binding.chord.0.contains(key))
                })
            })
    });
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MenuOwner {
    Title,
    Session,
}

/// The visible title/load menu owns input and previews over a retained session
/// menu. Accept shared or mutable references so both paths use the same policy.
pub(crate) fn active_menu<M>(session: Option<M>, title: Option<M>) -> Option<(MenuOwner, M)>
where
    M: std::ops::Deref<Target = resonance_game::menu::Menu>,
{
    title
        .filter(|menu| !menu.closed)
        .map(|menu| (MenuOwner::Title, menu))
        .or_else(|| {
            session
                .filter(|menu| !menu.closed)
                .map(|menu| (MenuOwner::Session, menu))
        })
}

/// Navigation and prompt eligibility must resolve the same map, including the
/// title's unsaved draft and the keymap editor's fixed escape/navigation keys.
pub(crate) fn active_keymap(
    menu: Option<&resonance_game::menu::Menu>,
    party: Option<&resonance_events::party::Party>,
    preferences: Option<&crate::config::Preferences>,
) -> Keymap {
    if menu.is_some_and(|menu| menu.default_keymap()) {
        return Keymap::default();
    }
    menu.and_then(|menu| menu.preferences())
        .map(|settings| &settings.keymap)
        .or_else(|| party.map(|party| &party.settings.preferences.keymap))
        .or_else(|| preferences.map(|preferences| &preferences.settings.keymap))
        .cloned()
        .unwrap_or_default()
}

pub(crate) fn settings(
    session: Option<&crate::new_game::Session>,
    preferences: Option<&crate::config::Preferences>,
) -> resonance_content::menu_data::CustomizeSettings {
    session
        .and_then(|s| {
            s.menu().and_then(|m| m.preferences()).or_else(|| {
                s.events()
                    .world
                    .party
                    .as_ref()
                    .map(|p| &p.settings.preferences)
            })
        })
        .or_else(|| preferences.map(|p| &p.settings))
        .cloned()
        .unwrap_or_default()
}

/// Keep the initiating chord latched on its port through binding edits and
/// formation changes. A held button cannot cast again as the next character.
pub(crate) type HeldBindings = BTreeSet<(usize, Vec<PhysicalInput>)>;

/// Actor indices stay stable when the players swap formation slots.
pub(crate) struct ArteRoster<'a> {
    pub actors: &'a [Actor],
    pub characters: &'a [resonance_content::characters::Key],
}

impl ArteRoster<'_> {
    fn owner(&self, port: usize) -> Option<ActorId> {
        let index = self.actors.iter().position(|actor| {
            actor.side == Side::Party
                && matches!(actor.control, Control::Manual | Control::SemiAuto)
                && actor.control_slot.index() == port
        })?;
        ActorId::from_index(index).ok()
    }

    fn caster(&self, owner: ActorId, binding: &ArteBinding) -> Option<ActorId> {
        let Some(character) = &binding.caster else {
            return Some(owner);
        };
        let index = self.characters.iter().position(|key| key == character)?;
        let caster = ActorId::from_index(index).ok()?;
        (caster == owner || self.actors.get(index)?.accepts_assist()).then_some(caster)
    }
}

/// Both named and recorded chords belong to the character on this port.
/// A binding can command a companion without reading the companion's buttons.
pub(crate) fn resolve_arte_bindings<'a, 'i, B: IntoIterator<Item = &'a ArteBinding>>(
    port: usize,
    physical: &PhysicalState,
    menu_inputs: impl Iterator<Item = &'i PhysicalInput> + Clone,
    previously_active: &HeldBindings,
    map: &Keymap,
    roster: ArteRoster<'_>,
    bindings: impl FnOnce(ActorId) -> Option<B>,
) -> ArteResolution<'a> {
    let Some(actor_id) = roster.owner(port) else {
        return ArteResolution::default();
    };
    let Some(bindings) = bindings(actor_id) else {
        return ArteResolution::default();
    };
    let mut held = physical.capture_inputs(map);
    // Expand the player's keymap once for this port. Standard chords follow
    // the configured actions, recorded chords retain their physical inputs.
    // Movement can carry over from a menu, but closing a menu cannot cast.
    let blocked = |input: &PhysicalInput| menu_inputs.clone().any(|key| key == input);
    let active_keys = |action: ArteAction| {
        action
            .controls()
            .iter()
            .flat_map(|&control| map.get(control))
            .filter(|key| physical.pressed.contains(key) || physical.values.contains_key(key))
    };
    for action in crate::battle::input::arte_actions(physical, map)
        .into_iter()
        .flatten()
    {
        use ArteAction::{MoveDown, MoveHorizontal, MoveUp};
        if matches!(action, MoveUp | MoveDown | MoveHorizontal)
            || active_keys(action).any(|key| !blocked(key))
        {
            held.insert(PhysicalInput::Action(action));
        }
    }
    // Keep the chosen direction for each source. When it came from the
    // menu, apply the usual capture order to its eligible physical aliases.
    let eligible = menu_inputs
        .clone()
        .any(|input| held.contains(input))
        .then(|| {
            let mut keys = physical.capture_matching_inputs(map, |input| {
                !blocked(input) && held.iter().any(|chosen| map.same_arte_input(input, chosen))
            });
            keys.extend(
                held.iter()
                    .filter(|i| matches!(i, PhysicalInput::Action(_)))
                    .cloned(),
            );
            keys
        });
    // A new combat button can use a direction already held when the menu closed.
    // Keep menu buttons excluded, even in chords with several buttons.
    let with_menu_directions = eligible.as_ref().map(|eligible| {
        let mut inputs = eligible.clone();
        inputs.extend(
            held.iter()
                .filter(|input| {
                    map.direction(input).is_some()
                        && !eligible
                            .iter()
                            .any(|other| map.same_arte_input(input, other))
                })
                .cloned(),
        );
        inputs
    });
    let eligible = eligible.as_ref().unwrap_or(&held);
    let mut matches = Vec::new();
    let mut active = BTreeSet::new();
    let mut consumed = BTreeSet::new();
    for binding in bindings {
        // Moving while holding Tech changes the modifier, never the
        // initiating press. Recorded chords require all of their inputs.
        let tech = PhysicalInput::Action(ArteAction::Tech);
        let uses_tech = binding.chord.0.contains(&tech);
        let trigger = || {
            (
                port,
                if uses_tech {
                    vec![tech.clone()]
                } else {
                    binding.chord.0.clone()
                },
            )
        };
        // A fresh button can complete the chord with a menu direction.
        // Keep it active while held so changing direction aliases cannot repeat it.
        let usable = with_menu_directions
            .as_ref()
            .filter(|_| {
                binding.chord.0.iter().any(|input| {
                    map.direction(input).is_none()
                        && (physical.pressed.contains(input)
                            || previously_active.contains(&trigger()))
                })
            })
            .unwrap_or(eligible);
        let matched = binding.chord.matches(usable, map) && binding.chord.validate(map).is_ok();
        if matched || uses_tech && usable.contains(&tech) {
            active.insert(trigger());
        }
        if !matched || !binding.chord.matches_directions(&held, map) {
            continue;
        }
        let Some(caster) = roster.caster(actor_id, binding) else {
            continue;
        };
        let mut inputs = binding.chord.held_inputs(usable, map);
        if binding.chord.is_logical() {
            // Check physical overlaps without eating movement or casting delay.
            for token in &binding.chord.0 {
                if let PhysicalInput::Action(action) = token {
                    inputs.extend(active_keys(*action).cloned());
                }
            }
        } else {
            consumed.extend(inputs.iter().cloned());
        }
        matches.push(ArteMatch {
            actor: actor_id,
            caster,
            fresh: !previously_active.contains(&trigger()),
            binding,
            inputs,
        });
    }
    matches.sort_by_key(|m| {
        (
            std::cmp::Reverse(m.binding.chord.0.len()),
            // A recorded override wins ties with a standard action alias.
            m.binding.chord.is_logical(),
        )
    });
    let mut claimed = BTreeSet::new();
    let selected = matches.into_iter().find(|m| {
        if !m.inputs.is_disjoint(&claimed) {
            return false;
        }
        // A held chord still wins overlaps, but an independent press can
        // supply this player's command for the update.
        claimed.extend(m.inputs.iter().cloned());
        m.fresh
    });
    ArteResolution {
        selected,
        active,
        consumed,
    }
}
#[derive(Default)]
pub(crate) struct ArteResolution<'a> {
    pub selected: Option<ArteMatch<'a>>,
    pub active: HeldBindings,
    pub consumed: BTreeSet<PhysicalInput>,
}
pub(crate) struct ArteMatch<'a> {
    pub actor: ActorId,
    pub caster: ActorId,
    fresh: bool,
    pub binding: &'a ArteBinding,
    inputs: BTreeSet<PhysicalInput>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use resonance_battle::ControllerPort;
    use resonance_content::input::InputChord;

    fn arte(id: u16) -> resonance_content::arte::document::Key {
        resonance_content::arte::document::Key::new(format!("battle/artes/input-test-{id}"))
            .unwrap()
    }

    #[test]
    fn title_menu_owns_bindings_and_edits_until_it_closes() {
        use resonance_game::menu::{Menu, Page};
        let mut session = Menu::new(Page::Customize, None, false);
        let mut title = Menu::new(Page::Customize, None, false);
        session
            .customize
            .draft
            .keymap
            .assign(StandardAction::Fullscreen, PhysicalInput::Key("F2".into()));
        title
            .customize
            .draft
            .keymap
            .assign(StandardAction::Fullscreen, PhysicalInput::Key("F10".into()));
        let (owner, menu) = active_menu(Some(&session), Some(&title)).unwrap();
        assert_eq!(owner, MenuOwner::Title);
        let map = active_keymap(Some(menu), None, None);
        assert_eq!(
            map.get(StandardAction::Fullscreen),
            &[PhysicalInput::Key("F10".into())]
        );
        active_menu(Some(&mut session), Some(&mut title))
            .unwrap()
            .1
            .customize
            .display_mode_override = Some(resonance_content::menu_data::DisplayMode::Borderless);
        assert!(session.customize.display_mode_override.is_none());
        assert_eq!(
            title.customize.display_mode_override,
            Some(resonance_content::menu_data::DisplayMode::Borderless)
        );

        // A load menu still owns the screen over a retained Customize page.
        title.start_at(Page::Slots(resonance_game::menu::Mode::Load));
        assert_eq!(
            active_menu(Some(&session), Some(&title)).unwrap().0,
            MenuOwner::Title
        );
        title.closed = true;
        let (owner, menu) = active_menu(Some(&session), Some(&title)).unwrap();
        assert_eq!(owner, MenuOwner::Session);
        assert_eq!(
            active_keymap(Some(menu), None, None).get(StandardAction::Fullscreen),
            &[PhysicalInput::Key("F2".into())]
        );
    }

    #[test]
    fn host_shortcuts_sample_primary_nonrepeat_keys_controller_buttons_and_axes_once() {
        use bevy::input::gamepad::{
            RawGamepadAxisChangedEvent, RawGamepadButtonChangedEvent, RawGamepadEvent,
        };
        #[derive(Resource, Default)]
        struct Edges([usize; 4]);
        let mut app = App::new();
        app.add_plugins(bevy::input::InputPlugin)
            .init_resource::<crate::config::Preferences>()
            .init_resource::<Edges>()
            .add_systems(Update, |input: Res<HostInput>, mut edges: ResMut<Edges>| {
                for (index, action) in [
                    StandardAction::Fullscreen,
                    StandardAction::Pause,
                    StandardAction::SpeedToggle,
                ]
                .into_iter()
                .enumerate()
                {
                    edges.0[index] += usize::from(input.pressed(action));
                }
                edges.0[3] += usize::from(input.slow_motion);
            });
        install(&mut app);
        let window = app
            .world_mut()
            .spawn((Window::default(), PrimaryWindow))
            .id();
        let other = app.world_mut().spawn_empty().id();
        let pad = app.world_mut().spawn(Gamepad::default()).id();
        {
            let mut preferences = app.world_mut().resource_mut::<crate::config::Preferences>();
            preferences
                .settings
                .keymap
                .assign(StandardAction::Fullscreen, PhysicalInput::Key("F2".into()));
            preferences.settings.keymap.assign(
                StandardAction::Pause,
                PhysicalInput::Button("Other(9)".into()),
            );
            preferences.settings.keymap.assign(
                StandardAction::SpeedToggle,
                PhysicalInput::Axis(AxisDirection::RightRight),
            );
        }
        for key_code in [KeyCode::F2, KeyCode::F10] {
            for (target, state, repeat) in [
                (window, ButtonState::Pressed, false),
                (window, ButtonState::Released, false),
                (window, ButtonState::Pressed, true),
                (window, ButtonState::Released, false),
                (other, ButtonState::Pressed, false),
            ] {
                app.world_mut().write_message(KeyboardInput {
                    key_code,
                    logical_key: bevy::input::keyboard::Key::Character("test".into()),
                    state,
                    text: None,
                    repeat,
                    window: target,
                });
                app.update();
            }
        }
        app.world_mut()
            .write_message(RawGamepadEvent::Button(RawGamepadButtonChangedEvent::new(
                pad,
                GamepadButton::Other(9),
                1.,
            )));
        app.update();
        app.update();
        for value in [0.9, 0.9, 0., 0.9] {
            app.world_mut()
                .write_message(RawGamepadEvent::Axis(RawGamepadAxisChangedEvent::new(
                    pad,
                    GamepadAxis::RightStickX,
                    value,
                )));
            app.update();
        }
        assert_eq!(app.world().resource::<Edges>().0, [1, 1, 2, 1]);

        // The inspection key follows recorder ownership, and a player binding
        // takes precedence after recording ends.
        use crate::saves::title::TitleMenu;
        use resonance_game::menu::{Page, input_capture::Capture};
        for page in [Page::Customize, Page::Tech] {
            let mut menu = TitleMenu::load(&Default::default());
            menu.0.start_at(page);
            if page == Page::Customize {
                menu.0.drafts_mut().key_capture =
                    Some((StandardAction::Confirm, Capture::after_opening([])));
            } else {
                menu.0.drafts_mut().arte_binding =
                    resonance_game::menu::techniques::Recording::Capturing {
                        owner: 0,
                        input: Capture::chord([]),
                        target: resonance_events::party::TechniqueShortcut {
                            character: resonance_content::characters::Key::new("characters/lloyd")
                                .unwrap(),
                            technique: arte(1),
                        },
                    };
            }
            app.insert_resource(menu);
            for state in [
                ButtonState::Released,
                ButtonState::Pressed,
                ButtonState::Released,
            ] {
                app.world_mut().write_message(KeyboardInput {
                    key_code: KeyCode::F10,
                    logical_key: bevy::input::keyboard::Key::F10,
                    state,
                    text: None,
                    repeat: false,
                    window,
                });
                app.update();
                assert!(!app.world().resource::<HostInput>().slow_motion);
            }
        }
        app.world_mut().remove_resource::<TitleMenu>();
        app.world_mut()
            .resource_mut::<crate::config::Preferences>()
            .settings
            .keymap
            .assign(StandardAction::Fullscreen, PhysicalInput::Key("F10".into()));
        app.world_mut().write_message(KeyboardInput {
            key_code: KeyCode::F10,
            logical_key: bevy::input::keyboard::Key::F10,
            state: ButtonState::Pressed,
            text: None,
            repeat: false,
            window,
        });
        app.update();
        let input = app.world().resource::<HostInput>();
        assert!(input.pressed(StandardAction::Fullscreen));
        assert!(!input.slow_motion);
    }

    fn host_axis_app(direction: AxisDirection) -> (App, Entity) {
        let mut app = App::new();
        app.add_plugins(bevy::input::InputPlugin)
            .init_resource::<crate::config::Preferences>();
        install(&mut app);
        app.world_mut().spawn((Window::default(), PrimaryWindow));
        app.world_mut()
            .resource_mut::<crate::config::Preferences>()
            .settings
            .keymap
            .assign(StandardAction::Pause, PhysicalInput::Axis(direction));
        let pad = app.world_mut().spawn(Gamepad::default()).id();
        (app, pad)
    }

    fn update_gamepad_axes(app: &mut App, changes: &[(Entity, GamepadAxis, f32)]) {
        use bevy::input::gamepad::{RawGamepadAxisChangedEvent, RawGamepadEvent};
        for &(pad, axis, value) in changes {
            app.world_mut()
                .write_message(RawGamepadEvent::Axis(RawGamepadAxisChangedEvent::new(
                    pad, axis, value,
                )));
        }
        app.update();
    }

    fn pause_axis_frame(app: &mut App, changes: &[(Entity, GamepadAxis, f32)]) -> bool {
        update_gamepad_axes(app, changes);
        app.world()
            .resource::<HostInput>()
            .pressed(StandardAction::Pause)
    }

    #[test]
    fn host_axis_shortcuts_require_release_before_repeating() {
        use AxisDirection::*;
        for (axis, direction, sign) in [
            (GamepadAxis::LeftStickX, LeftLeft, -1.),
            (GamepadAxis::LeftStickX, LeftRight, 1.),
            (GamepadAxis::LeftStickY, LeftDown, -1.),
            (GamepadAxis::LeftStickY, LeftUp, 1.),
            (GamepadAxis::RightStickX, RightLeft, -1.),
            (GamepadAxis::RightStickX, RightRight, 1.),
            (GamepadAxis::RightStickY, RightDown, -1.),
            (GamepadAxis::RightStickY, RightUp, 1.),
        ] {
            let (mut app, pad) = host_axis_app(direction);
            for (value, pressed) in [
                (0.9, true),
                (0.71, false),
                (0.73, false),
                (0.71, false),
                (0.73, false),
                (0.55, false), // Still tilted: stay latched even well below the press threshold.
                (0.9, false),
                (0.4, false), // Release enough to rearm without requiring exact zero.
                (0.71, false),
                (0.9, true),
                (0., false),
                (0.9, true),
            ] {
                assert_eq!(
                    pause_axis_frame(&mut app, &[(pad, axis, value * sign)]),
                    pressed,
                    "{direction:?} at {value}"
                );
            }
        }
    }

    #[test]
    fn host_axis_shortcuts_keep_controllers_independent() {
        let (mut app, a) = host_axis_app(AxisDirection::RightRight);
        let b = app.world_mut().spawn(Gamepad::default()).id();
        let axis = GamepadAxis::RightStickX;
        assert!(pause_axis_frame(&mut app, &[(a, axis, 0.9)]));
        assert!(pause_axis_frame(&mut app, &[(b, axis, 0.9)]));
        assert!(!pause_axis_frame(&mut app, &[]));
        for pad in [b, a] {
            assert!(!pause_axis_frame(&mut app, &[(pad, axis, 0.)]));
            assert!(pause_axis_frame(&mut app, &[(pad, axis, 0.9)]));
        }
        assert!(!pause_axis_frame(&mut app, &[(a, axis, 0.), (b, axis, 0.)]));
        // Simultaneous presses still resolve to one host action in this frame.
        assert!(pause_axis_frame(
            &mut app,
            &[(a, axis, 0.9), (b, axis, 0.9)]
        ));
        assert!(!pause_axis_frame(&mut app, &[]));
    }

    #[test]
    fn host_axis_shortcuts_consume_tilts_while_controls_owns_input() {
        use resonance_game::menu::Menu;
        let (mut app, pad) = host_axis_app(AxisDirection::RightRight);
        let settings = app
            .world()
            .resource::<crate::config::Preferences>()
            .settings
            .clone();
        let mut menu = Menu::title_customize(
            settings,
            resonance_content::test_support::options(resonance_content::options::DIFFICULTIES),
        )
        .unwrap();
        menu.ui.set_instance("menu::customize_state::fade", 0);
        menu.ui.set_instance("menu::customize_state::panel", 6);
        menu.prime_page().unwrap();
        assert!(menu.default_keymap());
        app.insert_resource(crate::saves::title::TitleMenu(menu));
        let axis = GamepadAxis::RightStickX;
        assert!(!pause_axis_frame(&mut app, &[(pad, axis, 0.9)]));
        {
            let mut title = app
                .world_mut()
                .resource_mut::<crate::saves::title::TitleMenu>();
            title.0.ui.set_instance("menu::customize_state::panel", 0);
            title.0.step(default());
            assert!(!title.0.default_keymap());
        }
        for value in [0.71, 0.73, 0.9, 0.] {
            assert!(!pause_axis_frame(&mut app, &[(pad, axis, value)]));
        }
        assert!(pause_axis_frame(&mut app, &[(pad, axis, 0.9)]));
    }

    #[test]
    fn host_axis_shortcuts_forget_disconnected_controllers() {
        let (mut app, pad) = host_axis_app(AxisDirection::RightRight);
        let axis = GamepadAxis::RightStickX;
        assert!(pause_axis_frame(&mut app, &[(pad, axis, 0.9)]));
        app.world_mut().entity_mut(pad).remove::<Gamepad>();
        assert!(!pause_axis_frame(&mut app, &[]));
        app.world_mut().entity_mut(pad).insert(Gamepad::default());
        assert!(pause_axis_frame(&mut app, &[(pad, axis, 0.9)]));
    }

    #[test]
    fn digital_directions_use_vertical_priority_and_follow_remapped_movement() {
        let mut map = Keymap::default();
        map.assign(StandardAction::MoveRight, PhysicalInput::Key("KeyL".into()));
        let mut keys = ButtonInput::default();
        for (horizontal, vertical) in [
            (KeyCode::ArrowRight, KeyCode::ArrowUp),
            (KeyCode::KeyL, KeyCode::KeyW),
        ] {
            keys.reset_all();
            keys.press(horizontal);
            keys.press(vertical);
            let state = PhysicalState::keyboard(&keys);
            assert_eq!(
                state.capture_inputs(&map),
                [PhysicalInput::Key(format!("{vertical:?}"))].into()
            );
            assert!(state.down(&map, StandardAction::MoveUp));
        }
        let mut pad = Gamepad::default();
        pad.digital_mut().press(GamepadButton::DPadRight);
        pad.digital_mut().press(GamepadButton::DPadUp);
        let state = PhysicalState::gamepad(&pad);
        assert_eq!(
            state.capture_inputs(&map),
            [PhysicalInput::Button("DPadUp".into())].into()
        );
        assert!(state.down(&map, StandardAction::OrderRight));
        assert!(state.down(&map, StandardAction::OrderUp));
    }

    #[test]
    fn each_stick_contributes_one_cardinal_binding_direction() {
        use AxisDirection::*;
        let map = Keymap::default();
        for (axes, directions) in [
            (
                [GamepadAxis::LeftStickX, GamepadAxis::LeftStickY],
                [LeftLeft, LeftRight, LeftDown, LeftUp],
            ),
            (
                [GamepadAxis::RightStickX, GamepadAxis::RightStickY],
                [RightLeft, RightRight, RightDown, RightUp],
            ),
        ] {
            for (x, y, direction) in [
                (0.9, 0.8, directions[1]),
                (-0.9, 0.8, directions[0]),
                (0.8, 0.9, directions[3]),
                (0.8, -0.9, directions[2]),
                (0.8, 0.8, directions[3]),
                (-0.8, -0.8, directions[2]),
                (0.3, 0.4, directions[3]),
            ] {
                let mut pad = Gamepad::default();
                pad.analog_mut().set(axes[0], x);
                pad.analog_mut().set(axes[1], y);
                let mut state = PhysicalState::gamepad(&pad);
                state.track_edges(&mut BTreeSet::new());
                assert_eq!(
                    state.capture_inputs(&map),
                    [PhysicalInput::Axis(direction)].into()
                );
                let movement = if axes[0] == GamepadAxis::LeftStickX {
                    state.movement(&map)
                } else {
                    state.camera(&map)
                };
                assert!(movement.distance(radial_dead_zone(Vec2::new(x, y))) < 1e-6);
            }
        }
    }

    #[test]
    fn flight_steering_applies_the_same_dead_zone_to_each_axis() {
        use GamepadAxis::{LeftStickX, LeftStickY};
        let map = Keymap::default();
        let mut app = App::new();
        app.add_plugins(bevy::input::InputPlugin);
        let entity = app.world_mut().spawn(Gamepad::default()).id();
        for (x, y, expected) in [
            (0.95, -0.165, [0.95, -0.165]),
            (0.95, 0., [0.95, 0.]),
            (0.95, -0.16, [0.95, 0.]),
            (-0.165, -0.95, [-0.165, -0.95]),
            (0., -0.95, [0., -0.95]),
            (-0.16, -0.95, [0., -0.95]),
            (0., 0.165, [0., 0.165]),
            (0., 0., [0., 0.]),
            (0., 0.16, [0., 0.]),
        ] {
            update_gamepad_axes(
                &mut app,
                &[(entity, LeftStickX, x), (entity, LeftStickY, y)],
            );
            let pad = app.world().get::<Gamepad>(entity).unwrap();
            let movement = PhysicalState::gamepad(pad).flight_movement(&map, [pad]);
            assert_eq!(movement.to_array(), expected, "stick ({x}, {y})");
        }
    }

    fn resolve_chords<'a>(
        port: usize,
        physical: &PhysicalState,
        actor: &Actor,
        bindings: &'a [ArteBinding],
    ) -> ArteResolution<'a> {
        resolve_arte_bindings(
            port,
            physical,
            std::iter::empty(),
            &BTreeSet::new(),
            &Keymap::default(),
            ArteRoster {
                actors: std::slice::from_ref(actor),
                characters: &[],
            },
            |_| Some(bindings),
        )
    }

    #[test]
    fn moderate_stick_tilts_record_and_resolve_combos_with_every_standard_button() {
        use AxisDirection::*;
        use resonance_game::menu::input_capture::Capture;
        let map = Keymap::default();
        let mut actor = crate::test_support::actor(Side::Party, 100, 20);
        actor.control = Control::Manual;
        actor.control_slot = ControllerPort::One;
        for (axis, value, direction) in [
            (GamepadAxis::LeftStickX, -0.35, LeftLeft),
            (GamepadAxis::LeftStickX, 0.35, LeftRight),
            (GamepadAxis::LeftStickY, -0.35, LeftDown),
            (GamepadAxis::LeftStickY, 0.35, LeftUp),
            (GamepadAxis::RightStickX, -0.35, RightLeft),
            (GamepadAxis::RightStickX, 0.35, RightRight),
            (GamepadAxis::RightStickY, -0.35, RightDown),
            (GamepadAxis::RightStickY, 0.35, RightUp),
        ] {
            for button in [
                GamepadButton::South,
                GamepadButton::East,
                GamepadButton::West,
                GamepadButton::North,
                GamepadButton::LeftTrigger,
                GamepadButton::RightTrigger,
                GamepadButton::Z,
                GamepadButton::Start,
            ] {
                let mut pad = Gamepad::default();
                pad.analog_mut().set(axis, value);
                pad.digital_mut().press(GamepadButton::South);
                let mut capture = Capture::chord(map.get(StandardAction::Confirm).iter().cloned());
                let sample = |pad: &Gamepad| PhysicalState::gamepad(pad).capture_inputs(&map);
                assert!(capture.sample(&sample(&pad)).is_none());
                pad.digital_mut().release(GamepadButton::South);
                pad.digital_mut().clear();
                // The direction stays tilted while the opener is released.
                assert!(capture.sample(&sample(&pad)).is_none());
                pad.digital_mut().press(button);
                let physical = PhysicalState::gamepad(&pad);
                assert!(capture.sample(&physical.capture_inputs(&map)).is_none());
                pad.digital_mut().release(button);
                pad.digital_mut().clear();
                assert!(capture.sample(&sample(&pad)).is_none());
                pad.analog_mut().set(axis, 0.);
                let chord = capture.sample(&sample(&pad)).unwrap();
                assert_eq!(
                    chord.0.iter().cloned().collect::<BTreeSet<_>>(),
                    [
                        PhysicalInput::Axis(direction),
                        PhysicalInput::Button(format!("{button:?}"))
                    ]
                    .into()
                );
                chord.validate(&map).unwrap();
                let binding = [ArteBinding {
                    caster: None,
                    technique: arte(66),
                    chord,
                }];
                let resolution = resolve_chords(0, &physical, &actor, &binding);
                assert_eq!(resolution.selected.unwrap().binding.technique, arte(66));
            }
        }
        assert!(
            InputChord(vec![PhysicalInput::Button("South".into())])
                .validate(&map)
                .is_err()
        );
    }
    #[test]
    fn most_specific_chord_belongs_to_the_player_on_its_port() {
        let mut manual = crate::test_support::actor(Side::Party, 100, 20);
        manual.control = Control::Manual;
        manual.control_slot = ControllerPort::Three;
        let mut auto = manual.clone();
        auto.control = Control::Auto;
        let cancel = PhysicalInput::Button("East".into());
        let axis = PhysicalInput::Axis(AxisDirection::LeftRight);
        let bindings = [
            ArteBinding {
                caster: None,
                technique: arte(1),
                chord: InputChord(vec![cancel.clone()]),
            },
            ArteBinding {
                caster: None,
                technique: arte(35),
                chord: InputChord(vec![cancel.clone(), axis.clone()]),
            },
        ];
        let physical = PhysicalState {
            pressed: [cancel.clone(), axis].into(),
            ..Default::default()
        };
        let sample = |port, actor| resolve_chords(port, &physical, actor, &bindings);
        assert!(sample(0, &manual).selected.is_none());
        let resolution = sample(2, &manual);
        assert_eq!(resolution.selected.unwrap().binding.technique, arte(35));
        assert_eq!(resolution.active.len(), 2);
        assert_eq!(resolution.consumed, physical.pressed);
        for port in [0, 2] {
            let ignored = sample(port, &auto);
            assert!(ignored.selected.is_none());
            assert!(ignored.active.is_empty() && ignored.consumed.is_empty());
        }
        let physical = PhysicalState {
            pressed: [cancel].into(),
            ..Default::default()
        };
        let single = resolve_chords(2, &physical, &manual, &bindings[..1]);
        assert_eq!(single.selected.unwrap().binding.technique, arte(1));
    }
}
