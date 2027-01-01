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
use resonance_events::input::Buttons;
use resonance_game::field::FieldInput;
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

/// Keep the signed value for hysteresis. Physical bindings select one sign.
pub(crate) fn stick_axes(
    pad: &Gamepad,
    filter: fn(Vec2) -> Vec2,
) -> impl Iterator<Item = (AxisDirection, f32)> {
    let [left, right] = [pad.left_stick(), pad.right_stick()].map(filter);
    AxisDirection::pairs()
        .zip([left.x, left.y, right.x, right.y])
        .map(|([negative, positive], value)| (if value < 0. { negative } else { positive }, value))
}

#[derive(Clone, Default)]
pub(crate) struct PhysicalState {
    values: BTreeMap<PhysicalInput, f32>,
    pub pressed: BTreeSet<PhysicalInput>,
}
impl PhysicalState {
    fn digital<'a, T: std::fmt::Debug + 'a>(
        held: impl Iterator<Item = &'a T>,
        pressed: impl Iterator<Item = &'a T>,
        kind: fn(String) -> PhysicalInput,
    ) -> Self {
        let input = |key| kind(format!("{key:?}"));
        Self {
            values: held.map(|key| (input(key), 1.)).collect(),
            pressed: pressed.map(input).collect(),
        }
    }
    pub fn keyboard(keys: &ButtonInput<KeyCode>) -> Self {
        Self::digital(
            keys.get_pressed(),
            keys.get_just_pressed(),
            PhysicalInput::Key,
        )
    }
    pub fn devices<'a>(
        keys: &ButtonInput<KeyCode>,
        pads: impl IntoIterator<Item = &'a Gamepad>,
    ) -> Self {
        let mut state = Self::keyboard(keys);
        for pad in pads {
            state.merge(&Self::gamepad(pad));
        }
        state
    }
    pub fn gamepad(pad: &Gamepad) -> Self {
        let mut state = Self::digital(
            pad.get_pressed(),
            pad.get_just_pressed(),
            PhysicalInput::Button,
        );
        state.merge_sticks(pad, radial_dead_zone, 0.);
        state
    }
    fn merge_sticks(&mut self, pad: &Gamepad, filter: fn(Vec2) -> Vec2, axis_dead_zone: f32) {
        for (axis, value) in stick_axes(pad, filter) {
            if value.abs() > axis_dead_zone {
                let entry = self.values.entry(PhysicalInput::Axis(axis)).or_default();
                *entry = entry.max(value.abs());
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
        use resonance_content::input::DirectionSource;
        let mut chosen = [None; DirectionSource::ALL.len()];
        let mut inputs = BTreeSet::new();
        for input in self
            .values
            .keys()
            .chain(&self.pressed)
            .filter(|key| include(key))
        {
            let value = self.values.get(input).copied().unwrap_or_default();
            if !matches!(input, PhysicalInput::Axis(_))
                && value <= 0.65
                && !self.pressed.contains(input)
            {
                continue;
            }
            if let Some(direction) = keymap.direction(input) {
                // Key order breaks exact ties, including when a release and
                // another digital edge occur in the same render.
                let best = &mut chosen[direction.source as usize];
                let candidate = (value, direction.slot.vertical(), input);
                if best.is_none_or(|current| candidate > current) {
                    *best = Some(candidate);
                }
            } else {
                inputs.insert(input.clone());
            }
        }
        inputs.extend(chosen.into_iter().flatten().map(|(_, _, key)| key.clone()));
        inputs
    }
    /// A release and a fresh digital press may arrive in the same render.
    /// Stick directions stay held through partial tilts until they return to center.
    pub fn retain_held(&self, inputs: &mut BTreeSet<PhysicalInput>) {
        inputs.retain(|input| self.values.contains_key(input) && !self.pressed.contains(input));
    }
    pub fn without(&self, consumed: &BTreeSet<PhysicalInput>) -> Self {
        let mut available = self.clone();
        available.values.retain(|key, _| !consumed.contains(key));
        available.pressed.retain(|key| !consumed.contains(key));
        available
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
    pub(super) fn orders(&self, map: &resonance_content::input::Keymap) -> Vec2 {
        use resonance_content::input::StandardAction::*;
        let down = |action| f32::from(self.down(map, action));
        Vec2::new(
            down(OrderRight) - down(OrderLeft),
            down(OrderUp) - down(OrderCancel),
        )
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
        .configure_sets(PreUpdate, HostActions.before(gather))
        .add_systems(
            PreUpdate,
            gather_host_input
                .after(bevy::input::InputSystems)
                .before(HostActions),
        );
}

#[derive(Resource, Default)]
pub(super) struct Controls {
    pub(super) field: FieldInput,
    pub(super) title: crate::PendingInput,
    pub(super) battle: crate::battle::input::Controls,
    pub(super) accepted: bool,
    pub(super) world: resonance_game::overworld::Input,
}
impl Controls {
    /// A native owner consumed this sample. A scene handoff may accept
    /// twice in one fixed update, but the replay advances only once.
    pub(crate) fn accept(&mut self) {
        self.accepted = true;
    }

    pub(super) fn suspend(&mut self) {
        self.clear_actions();
        self.world = default();
    }

    pub(super) fn consume_travel(&mut self) -> resonance_game::overworld::Input {
        let input = self.world;
        self.world.confirm = false;
        self.world.cancel = false;
        self.world.skit = false;
        self.world.skip_skit = false;
        self.world.travel.toggle_noishe = false;
        self.world.travel.vehicle = false;
        self.world.travel.toggle_perspective = false;
        self.world.travel.cycle_map = false;
        input
    }

    pub(super) fn clear_actions(&mut self) {
        self.field.pressed_buttons = Buttons::default();
        self.field.scroll_pressed = [false; 2];
        self.field.position_pressed = [false; 2];
    }

    /// Keep a tap while the renderer catches up with a selection change
    /// (e.g. loading a preview), but never queue it through a busy operation.
    pub(super) fn wait_for_menu(&mut self, menu: Option<&resonance_game::menu::Menu>) {
        if menu.is_none_or(|menu| !menu.settled()) {
            self.clear_actions();
        }
    }

    pub(super) fn consume(&mut self) -> FieldInput {
        let input = self.field;
        self.clear_actions();
        input
    }
}
pub(super) fn install_players(app: &mut App) {
    use bevy::input::InputSystems;
    let replay = resource_exists::<crate::saves::ScenarioInput>;
    crate::input_icons::install(app);
    let sample = || {
        (crate::input_icons::track_device, gather)
            .chain()
            .after(InputSystems)
    };
    app.add_systems(PreUpdate, sample().run_if(not(replay)))
        .add_systems(FixedPreUpdate, sample().run_if(replay));
}

/// Sample every device once per render or replay update. The battle ports
/// keep device identity. Other scenes merge the same samples before
/// applying their own edge thresholds, keymaps and consumption clocks.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub(super) fn gather(
    keys: Res<ButtonInput<KeyCode>>,
    pads: Query<(Entity, &Gamepad)>,
    mut previous: Local<BTreeSet<PhysicalInput>>,
    mut controls: ResMut<Controls>,
    owner: Option<ResMut<crate::battle::Owner>>,
    mut sources: ParamSet<(
        crate::loading::Transitions,
        (
            Option<ResMut<crate::new_game::Session>>,
            Option<ResMut<crate::saves::title::TitleMenu>>,
        ),
    )>,
    preferences: Option<Res<crate::config::Preferences>>,
    testing: Option<Res<crate::testing::Controls>>,
    replay: Option<Res<crate::Replay>>,
    scenario: Option<Res<crate::saves::ScenarioInput>>,
) {
    let sample_title = scenario.is_some() || !sources.p0().loading_assets();
    let (session, title) = sources.p1();
    let map = game_keymap(session.as_deref(), preferences.as_deref());
    let mut physical = PhysicalState::keyboard(&keys);
    let pads: Vec<_> = pads
        .iter()
        .map(|(id, pad)| (id, pad, PhysicalState::gamepad(pad)))
        .collect();
    controls.accepted = false;
    crate::battle::input::gather(&mut controls.battle, owner, &map, &physical, &pads);
    for (_, _, pad) in &pads {
        physical.merge(pad);
    }
    if sample_title && replay.is_none_or(|r| r.0.is_none()) {
        controls
            .title
            .gather(&physical, active_keymap(None, None, preferences.as_deref()));
    }

    physical.track_edges(&mut previous);
    let mount = session
        .as_ref()
        .and_then(|owner| owner.overworld())
        .map(|scene| scene.session.travel.state().mount);
    crate::field_view::gather_controls(
        &physical,
        &mut controls,
        testing,
        session,
        title,
        preferences,
    );
    crate::overworld::controls(
        &mut controls.world,
        physical,
        &map,
        pads.into_iter().map(|(_, pad, _)| pad),
        mount,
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

/// Host shortcuts and controller prompts resolve the same visible menu,
/// battle party and preferences, including unsaved edits.
#[derive(SystemParam)]
pub(crate) struct BindingSources<'w> {
    session: Option<Res<'w, crate::new_game::Session>>,
    title: Option<Res<'w, crate::saves::title::TitleMenu>>,
    preferences: Option<Res<'w, crate::config::Preferences>>,
    battle: Option<Res<'w, crate::battle::Owner>>,
}
impl BindingSources<'_> {
    fn menu(&self) -> Option<&resonance_game::menu::Menu> {
        active_menu(
            self.session.as_ref().and_then(|s| s.menu()),
            self.title.as_ref().map(|t| &t.0),
        )
        .map(|(_, menu)| menu)
    }
    pub(crate) fn active(&self) -> (&Keymap, Option<&resonance_events::party::Party>) {
        let party = self
            .battle
            .as_deref()
            .and_then(crate::battle::Owner::prompt_party)
            .or_else(|| self.session.as_ref()?.events.world.party.as_ref());
        (
            active_keymap(self.menu(), party, self.preferences.as_deref()),
            party,
        )
    }
}

fn gather_host_input(
    mut devices: HostDevices,
    sources: BindingSources,
    mut input: ResMut<HostInput>,
) {
    // Consume device edges even while recording so held inputs cannot leak on exit.
    let physical = devices.sample();
    input.actions.clear();
    input.slow_motion = false;
    if sources
        .battle
        .as_ref()
        .is_some_and(|b| b.capturing_arte_binding())
        || sources
            .menu()
            .is_some_and(|m| m.default_keymap() || m.needs_physical_capture())
    {
        return;
    }
    let (map, party) = sources.active();
    input.actions.extend(
        StandardAction::HOST
            .into_iter()
            .filter(|&action| physical.edge(map, action)),
    );
    let shortcut = physical
        .pressed
        .iter()
        .find(|key| matches!(key, PhysicalInput::Key(name) if name == "F10"));
    input.slow_motion = shortcut.is_some_and(|shortcut| {
        !map.bindings.iter().any(|inputs| inputs.contains(shortcut))
            && !party
                .into_iter()
                .flat_map(|party| &party.members)
                .flat_map(|member| member.active_bindings())
                .any(|binding| binding.chord.0.contains(shortcut))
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
    [(MenuOwner::Title, title), (MenuOwner::Session, session)]
        .into_iter()
        .find_map(|(owner, menu)| menu.filter(|menu| !menu.closed).map(|menu| (owner, menu)))
}

fn selected_settings<'a>(
    menu: Option<&'a resonance_game::menu::Menu>,
    party: Option<&'a resonance_events::party::Party>,
    preferences: Option<&'a crate::config::Preferences>,
) -> Option<&'a resonance_content::menu_data::CustomizeSettings> {
    menu.and_then(|m| m.preferences())
        .or_else(|| party.map(|p| &p.settings.preferences))
        .or_else(|| preferences.map(|p| &p.settings))
}

/// Navigation and prompt eligibility must resolve the same map, including the
/// title's unsaved draft and the keymap editor's fixed escape/navigation keys.
pub(crate) fn active_keymap<'a>(
    menu: Option<&'a resonance_game::menu::Menu>,
    party: Option<&'a resonance_events::party::Party>,
    preferences: Option<&'a crate::config::Preferences>,
) -> &'a Keymap {
    static DEFAULT: std::sync::LazyLock<Keymap> = std::sync::LazyLock::new(Keymap::default);
    selected_settings(menu, party, preferences)
        .filter(|_| !menu.is_some_and(|menu| menu.default_keymap()))
        .map_or_else(|| &*DEFAULT, |settings| &settings.keymap)
}

/// Keep the current bindings through the whole sample, even if a menu
/// finishes a capture during this pass. Keymap clones share the bindings.
pub(crate) fn game_keymap(
    session: Option<&crate::new_game::Session>,
    preferences: Option<&crate::config::Preferences>,
) -> Keymap {
    selected_settings(
        session.and_then(|session| session.menu()),
        session.and_then(|s| s.events.world.party.as_ref()),
        preferences,
    )
    .map_or_else(Keymap::default, |s| s.keymap.clone())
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
    let Some((actor_id, bindings)) = roster.owner(port).and_then(|id| Some((id, bindings(id)?)))
    else {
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
        if action.movement() || active_keys(action).any(|key| !blocked(key)) {
            held.insert(PhysicalInput::Action(action));
        }
    }
    // Keep the chosen direction for each source. When it came from the
    // menu, apply the usual capture order to its eligible physical aliases.
    let menu = menu_inputs.clone().any(|key| held.contains(key)).then(|| {
        let aliases = |key: &PhysicalInput, inputs: &BTreeSet<_>| {
            inputs.iter().any(|other| map.same_arte_input(key, other))
        };
        let mut keys =
            physical.capture_matching_inputs(map, |key| !blocked(key) && aliases(key, &held));
        for key in &held {
            if matches!(key, PhysicalInput::Action(_)) {
                keys.insert(key.clone());
            }
        }
        // A new combat button can use a direction held when the menu closed,
        // but no other menu buttons, even in chords with several buttons.
        let mut extended = keys.clone();
        for input in &held {
            if map.direction(input).is_some() && !aliases(input, &keys) {
                extended.insert(input.clone());
            }
        }
        (keys, extended)
    });
    let (usable, extended) = menu
        .as_ref()
        .map_or((&held, None), |(keys, all)| (keys, Some(all)));
    let mut matches = Vec::new();
    let mut active = BTreeSet::new();
    let mut consumed = BTreeSet::new();
    let tech = PhysicalInput::Action(ArteAction::Tech);
    for binding in bindings {
        // Moving while holding Tech changes the modifier, never the initiating
        // press. Recorded chords require all of their inputs.
        let chord = &binding.chord;
        let uses_tech = chord.0.contains(&tech);
        let trigger = if uses_tech {
            std::slice::from_ref(&tech)
        } else {
            chord.0.as_slice()
        };
        // Compare borrowed chords. Only latched inputs need an owned copy.
        let fresh = !previously_active
            .iter()
            .any(|(id, keys)| *id == port && keys == trigger);
        // Keep the initiating button latched when direction aliases change.
        let usable = extended
            .filter(|_| {
                chord.0.iter().any(|key| {
                    map.direction(key).is_none() && (!fresh || physical.pressed.contains(key))
                })
            })
            .unwrap_or(usable);
        let matched = chord.matches(usable, map) && chord.validate(map).is_ok();
        if matched || uses_tech && usable.contains(&tech) {
            active.insert((port, trigger.to_vec()));
        }
        if !matched || !chord.matches_directions(&held, map) {
            continue;
        }
        let Some(caster) = roster.caster(actor_id, binding) else {
            continue;
        };
        let mut inputs = chord.held_inputs(usable, map);
        if chord.is_logical() {
            // Check physical overlaps without eating movement or casting delay.
            for token in &chord.0 {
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
            fresh,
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

/// Physical frames shared by prompt, recording, host and battle checks.
#[cfg(test)]
pub(crate) mod fixture {
    use super::*;
    use resonance_content::input::InputChord;
    use resonance_content::menu_data::CustomizeSettings;
    use resonance_game::menu::Menu;

    #[derive(Debug, Clone, Copy)]
    pub enum Change {
        Press(KeyCode),
        Release(KeyCode),
        Button(GamepadButton),
        Lift(GamepadButton),
        Tilt(GamepadAxis, f32),
    }

    /// Keep held buttons and analogue positions across frames. Clear only the
    /// edge flags, as Bevy does before it receives the next set of events.
    #[derive(Default)]
    pub struct Devices {
        pub keys: ButtonInput<KeyCode>,
        pub pad: Gamepad,
    }
    impl Devices {
        pub fn sample(&mut self, changes: impl IntoIterator<Item = Change>) -> PhysicalState {
            use Change::{Button, Lift, Press, Release, Tilt};
            self.keys.clear();
            self.pad.digital_mut().clear();
            for change in changes {
                match change {
                    Press(key) => self.keys.press(key),
                    Release(key) => self.keys.release(key),
                    Button(button) => self.pad.digital_mut().press(button),
                    Lift(button) => self.pad.digital_mut().release(button),
                    Tilt(axis, value) => {
                        self.pad.analog_mut().set(axis, value);
                    }
                }
            }
            PhysicalState::devices(&self.keys, [&self.pad])
        }
    }

    pub fn actor(slot: resonance_battle::ControllerPort, control: Control) -> Actor {
        let mut actor = crate::test_support::actor(Side::Party, 100, 20);
        actor.control = control;
        actor.control_slot = slot;
        actor
    }

    pub fn binding(name: impl std::fmt::Display, chord: InputChord) -> ArteBinding {
        ArteBinding {
            caster: None,
            technique: resonance_content::arte::document::Key::new(format!("battle/artes/{name}"))
                .unwrap(),
            chord,
        }
    }

    pub fn customize_menu(settings: CustomizeSettings) -> Menu {
        let data =
            resonance_content::test_support::options(resonance_content::options::DIFFICULTIES);
        let mut menu = Menu::title_customize(settings, data).unwrap();
        menu.ui.set_instance("menu::customize_state::fade", 0);
        menu
    }

    pub fn host(window: Window) -> (App, Entity) {
        let mut app = App::new();
        app.add_plugins(bevy::input::InputPlugin)
            .init_resource::<crate::config::Preferences>();
        let window = app.world_mut().spawn((window, PrimaryWindow)).id();
        install(&mut app);
        (app, window)
    }

    pub fn event(window: Entity, key_code: KeyCode, state: ButtonState) -> KeyboardInput {
        KeyboardInput {
            key_code,
            state,
            window,
            logical_key: bevy::input::keyboard::Key::Character("test".into()),
            text: None,
            repeat: false,
        }
    }

    pub fn key(app: &mut App, window: Entity, code: KeyCode, state: ButtonState, repeat: bool) {
        app.world_mut().write_message(KeyboardInput {
            repeat,
            ..event(window, code, state)
        });
        app.update();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Preferences;
    use crate::saves::title::TitleMenu;
    use crate::test_support::prelude::*;
    use AxisDirection::*;
    use StandardAction::{Fullscreen, Pause, SpeedToggle};
    use fixture::{
        Change::{Button, Lift, Press, Tilt},
        Devices, actor, binding,
    };
    use resonance_battle::ControllerPort;
    use resonance_content::input::{
        PhysicalInput::Axis,
        fixture::{chord, key, pad},
    };
    const CARDINAL: [(GamepadAxis, AxisDirection, f32); 8] = [
        (GamepadAxis::LeftStickX, LeftLeft, -1.),
        (GamepadAxis::LeftStickX, LeftRight, 1.),
        (GamepadAxis::LeftStickY, LeftDown, -1.),
        (GamepadAxis::LeftStickY, LeftUp, 1.),
        (GamepadAxis::RightStickX, RightLeft, -1.),
        (GamepadAxis::RightStickX, RightRight, 1.),
        (GamepadAxis::RightStickY, RightDown, -1.),
        (GamepadAxis::RightStickY, RightUp, 1.),
    ];
    fn arte(id: u16) -> resonance_content::arte::document::Key {
        resonance_content::arte::document::Key::new(format!("battle/artes/input-test-{id}"))
            .unwrap()
    }

    #[test]
    fn title_menu_owns_bindings_and_edits_until_it_closes() {
        use resonance_content::menu_data::DisplayMode::Borderless;
        use resonance_game::menu::{Menu, Page};
        let menu = |shortcut| {
            let mut menu = Menu::new(Page::Customize, None, false);
            menu.customize
                .draft
                .keymap
                .assign(Fullscreen, key(shortcut));
            menu
        };
        let mut session = menu("F2");
        let mut title = menu("F10");
        let check = |title: &Menu, session: &Menu, expected, name| {
            let (owner, active) = active_menu(Some(session), Some(title)).unwrap();
            let map = active_keymap(Some(active), None, None);
            resonance_content::observe!(owner => expected, map.get(Fullscreen) => &[key(name)]);
        };
        check(&title, &session, MenuOwner::Title, "F10");
        let (_, editor) = active_menu(Some(&mut session), Some(&mut title)).unwrap();
        editor.customize.display_mode_override = Some(Borderless);
        assert!(session.customize.display_mode_override.is_none());
        assert_eq!(title.customize.display_mode_override, Some(Borderless));
        title.start_at(Page::Slots(resonance_game::menu::Mode::Load));
        let (owner, _) = active_menu(Some(&session), Some(&title)).unwrap();
        assert_eq!(owner, MenuOwner::Title);
        title.closed = true;
        check(&title, &session, MenuOwner::Session, "F2");
    }

    #[test]
    fn host_shortcuts_sample_primary_nonrepeat_keys_controller_buttons_and_axes_once() {
        use bevy::input::gamepad::{RawGamepadButtonChangedEvent, RawGamepadEvent};
        #[derive(Resource, Default)]
        struct Edges([usize; 4]);
        let (mut app, window) = fixture::host(default());
        app.init_resource::<Edges>().add_systems(
            Update,
            |input: Res<HostInput>, mut edges: ResMut<Edges>| {
                for (index, action) in [Fullscreen, Pause, SpeedToggle].into_iter().enumerate() {
                    edges.0[index] += usize::from(input.pressed(action));
                }
                edges.0[3] += usize::from(input.slow_motion);
            },
        );

        let other = app.world_mut().spawn_empty().id();
        let pad = app.spawn_node(Gamepad::default());
        {
            let mut preferences = app.edit_resource::<Preferences>();
            let keymap = &mut preferences.settings.keymap;
            keymap.assign(Fullscreen, key("F2"));
            keymap.assign(Pause, PhysicalInput::Button("Other(9)".into()));
            keymap.assign(SpeedToggle, PhysicalInput::Axis(RightRight));
        }
        for key_code in [KeyCode::F2, KeyCode::F10] {
            for (target, state, repeat) in [
                (window, ButtonState::Pressed, false),
                (window, ButtonState::Released, false),
                (window, ButtonState::Pressed, true),
                (window, ButtonState::Released, false),
                (other, ButtonState::Pressed, false),
            ] {
                fixture::key(&mut app, target, key_code, state, repeat);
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
            update_gamepad_axes(&mut app, &[(pad, GamepadAxis::RightStickX, value)]);
        }
        assert_eq!(app.read_resource::<Edges>().0, [1, 1, 2, 1]);

        // The inspection key follows recorder ownership, and a player binding
        // takes precedence after recording ends.

        let inspect = |app: &mut App, state| {
            app.world_mut().write_message(KeyboardInput {
                logical_key: bevy::input::keyboard::Key::F10,
                ..fixture::event(window, KeyCode::F10, state)
            });
            app.update();
            assert!(!app.read_resource::<HostInput>().slow_motion);
        };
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
                inspect(&mut app, state);
            }
        }
        app.world_mut().remove_resource::<TitleMenu>();
        app.edit_resource::<Preferences>()
            .settings
            .keymap
            .assign(Fullscreen, key("F10"));
        inspect(&mut app, ButtonState::Pressed);
        assert!(app.read_resource::<HostInput>().pressed(Fullscreen));
    }

    fn host_axis_app(direction: AxisDirection) -> (App, Entity) {
        let (mut app, _) = fixture::host(default());
        app.edit_resource::<Preferences>()
            .settings
            .keymap
            .assign(Pause, PhysicalInput::Axis(direction));
        let pad = app.spawn_node(Gamepad::default());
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
        app.read_resource::<HostInput>().pressed(Pause)
    }

    #[test]
    fn host_axis_shortcuts_require_release_before_repeating() {
        for (axis, direction, sign) in CARDINAL {
            let (mut app, pad) = host_axis_app(direction);
            // 0.55 is still latched, while 0.4 rearms without requiring exact zero.
            let tilts = [
                0.9, 0.71, 0.73, 0.71, 0.73, 0.55, 0.9, 0.4, 0.71, 0.9, 0., 0.9,
            ];
            let edges = tilts.map(|value| pause_axis_frame(&mut app, &[(pad, axis, value * sign)]));
            let presses: Vec<_> = edges
                .iter()
                .enumerate()
                .filter_map(|(i, down)| down.then_some(i))
                .collect();
            assert_eq!(presses, [0, 9, 11], "{direction:?} on {tilts:?}");
        }
    }

    #[test]
    fn host_axis_shortcuts_keep_controllers_independent() {
        let (mut app, a) = host_axis_app(RightRight);
        let b = app.spawn_node(Gamepad::default());
        let mut frame = |pads: &[Entity], value| {
            let changes: Vec<_> = pads
                .iter()
                .map(|&pad| (pad, GamepadAxis::RightStickX, value))
                .collect();
            pause_axis_frame(&mut app, &changes)
        };
        // A held tilt never rearms another pad. Simultaneous presses still
        // resolve to one host action in this frame.
        for (pads, value, expected) in [
            (&[a][..], 0.9, true),
            (&[b], 0.9, true),
            (&[], 0., false),
            (&[b], 0., false),
            (&[b], 0.9, true),
            (&[a], 0., false),
            (&[a], 0.9, true),
            (&[a, b], 0., false),
            (&[a, b], 0.9, true),
            (&[], 0., false),
        ] {
            assert_eq!(frame(pads, value), expected, "{pads:?} at {value}");
        }
    }

    resonance_content::scenarios! {
        setup {
            let (mut app, pad) = host_axis_app(RightRight);
            let tilt = |app:&mut App,value| pause_axis_frame(app,&[(pad,GamepadAxis::RightStickX,value)]);
        }

        host_axis_shortcuts_consume_tilts_while_controls_owns_input {
            let mut menu = fixture::customize_menu(app.read_resource::<Preferences>().settings.clone());
            menu.ui.set_instance("menu::customize_state::panel", 6);
            menu.prime_page().unwrap();
            assert!(menu.default_keymap());
            app.insert_resource(TitleMenu(menu));
            assert!(!tilt(&mut app,0.9));
            {
                let mut title = app.edit_resource::<TitleMenu>();
                title.0.ui.set_instance("menu::customize_state::panel", 0);
                title.0.step(default());
                assert!(!title.0.default_keymap());
            }
            for value in [0.71, 0.73, 0.9, 0.] {
                assert!(!tilt(&mut app,value));
            }
        } => [tilt(&mut app,0.9)];

        host_axis_shortcuts_forget_disconnected_controllers {
            assert!(tilt(&mut app,0.9));
            app.world_mut().entity_mut(pad).remove::<Gamepad>();
            assert!(!pause_axis_frame(&mut app, &[]));
            app.world_mut().entity_mut(pad).insert(Gamepad::default());
        } => [tilt(&mut app,0.9)];
    }

    #[test]
    fn digital_directions_use_vertical_priority_and_follow_remapped_movement() {
        use GamepadButton::{DPadRight, DPadUp};
        use KeyCode::{ArrowRight, ArrowUp, KeyL, KeyW};
        use StandardAction::{MoveRight, MoveUp, OrderRight, OrderUp};
        let mut map = Keymap::default();
        map.assign(MoveRight, key("KeyL"));
        for (pair, expected, action) in [
            ([Press(ArrowRight), Press(ArrowUp)], key("ArrowUp"), MoveUp),
            ([Press(KeyL), Press(KeyW)], key("KeyW"), MoveUp),
            ([Button(DPadRight), Button(DPadUp)], pad("DPadUp"), OrderUp),
        ] {
            let state = Devices::default().sample(pair);
            assert_eq!(state.capture_inputs(&map), [expected].into());
            assert!(state.down(&map, action));
            if action == OrderUp {
                assert!(state.down(&map, OrderRight));
            }
        }
    }

    #[test]
    fn each_stick_contributes_one_cardinal_binding_direction() {
        let map = Keymap::default();
        use GamepadAxis::*;
        let axes = [(LeftStickX, LeftStickY), (RightStickX, RightStickY)];
        for ((horizontal, vertical), directions) in axes.into_iter().zip(AxisDirection::STICKS) {
            for (x, y, direction) in [
                (0.9, 0.8, directions[1]),
                (-0.9, 0.8, directions[0]),
                (0.8, 0.9, directions[3]),
                (0.8, -0.9, directions[2]),
                (0.8, 0.8, directions[3]),
                (-0.8, -0.8, directions[2]),
                (0.3, 0.4, directions[3]),
            ] {
                let mut state = Devices::default().sample([Tilt(horizontal, x), Tilt(vertical, y)]);
                state.track_edges(&mut BTreeSet::new());
                assert_eq!(state.capture_inputs(&map), [Axis(direction)].into());
                let movement = if horizontal == LeftStickX {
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
        let entity = app.spawn_node(Gamepad::default());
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
            let pad = app.component::<Gamepad>(entity);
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
        use resonance_game::menu::input_capture::Capture;
        let map = Keymap::default();
        use GamepadButton::*;
        let actor = actor(ControllerPort::One, Control::Manual);
        for (axis, direction, sign) in CARDINAL {
            let value = 0.35 * sign;
            for button in [
                South,
                East,
                West,
                North,
                LeftTrigger,
                RightTrigger,
                Z,
                Start,
            ] {
                let mut devices = Devices::default();
                let mut capture = Capture::chord(map.get(StandardAction::Confirm).iter().cloned());
                let mut sample =
                    |state: &PhysicalState| capture.sample(&state.capture_inputs(&map));
                // The direction stays tilted as the opener is released and
                // remains tilted after releasing the chosen button.
                let open = devices.sample([Tilt(axis, value), Button(South)]);
                assert!(sample(&open).is_none());
                assert!(sample(&devices.sample([Lift(South)])).is_none());
                let physical = devices.sample([Button(button)]);
                assert!(sample(&physical).is_none());
                assert!(sample(&devices.sample([Lift(button)])).is_none());
                let chord = sample(&devices.sample([Tilt(axis, 0.)])).unwrap();
                let actual = chord.0.iter().cloned().collect::<BTreeSet<_>>();
                assert_eq!(
                    actual,
                    [Axis(direction), pad(&format!("{button:?}"))].into()
                );
                chord.validate(&map).unwrap();
                let binding = [binding("input-test-66", chord)];
                let resolution = resolve_chords(0, &physical, &actor, &binding);
                assert_eq!(resolution.selected.unwrap().binding.technique, arte(66));
            }
        }
        assert!(chord([pad("South")]).validate(&map).is_err());
    }

    #[test]
    fn most_specific_chord_belongs_to_the_player_on_its_port() {
        let manual = actor(ControllerPort::Three, Control::Manual);
        let mut auto = manual.clone();
        auto.control = Control::Auto;
        let cancel = pad("East");
        let axis = Axis(LeftRight);
        let bindings = [
            binding("input-test-1", chord([cancel.clone()])),
            binding("input-test-35", chord([cancel.clone(), axis.clone()])),
        ];
        let physical = PhysicalState {
            pressed: [cancel.clone(), axis].into(),
            ..Default::default()
        };
        let sample = |port, actor| resolve_chords(port, &physical, actor, &bindings);
        assert!(sample(0, &manual).selected.is_none());
        let resolution = sample(2, &manual);
        observe!("more specific two-key chord";
            resolution.selected.unwrap().binding.technique => arte(35);
            resolution.active.len() => 2;
            resolution.consumed => physical.pressed;
        );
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
