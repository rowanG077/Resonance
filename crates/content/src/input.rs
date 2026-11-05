//! Device-independent physical bindings, shared by preferences, saves and menus.
use std::collections::{BTreeMap, BTreeSet};

#[symphonia_script::asset(PartialEq, Eq, PartialOrd, Ord)]
#[serde(tag = "device", content = "input", rename_all = "snake_case")]
pub enum PhysicalInput {
    Key(String),
    Button(String),
    Axis(AxisDirection),
    Direction(ArteDirection),
    /// A named control in an arte chord. Unlike a recorded key it follows
    /// changes to the keymap and works with every device on the owner's port.
    Action(ArteAction),
}

#[symphonia_script::asset(snake_case, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ArteAction {
    Tech,
    MoveUp,
    MoveDown,
    MoveHorizontal,
    CameraUp,
    CameraDown,
}

impl ArteAction {
    pub fn controls(self) -> &'static [StandardAction] {
        use StandardAction as A;
        match self {
            Self::Tech => &[A::Cancel],
            Self::MoveUp => &[A::MoveUp],
            Self::MoveDown => &[A::MoveDown],
            Self::MoveHorizontal => &[A::MoveLeft, A::MoveRight],
            Self::CameraUp => &[A::CameraUp],
            Self::CameraDown => &[A::CameraDown],
        }
    }

    fn movement(self) -> bool {
        matches!(self, Self::MoveUp | Self::MoveDown | Self::MoveHorizontal)
    }
}
asset_choices! {
    #[derive(PartialOrd, Ord)]
    #[serde(rename_all = "snake_case")]
    pub enum DirectionSource {
        Keyboard,
        DPad,
        LeftStick,
        RightStick,
    }
}
#[symphonia_script::asset(snake_case, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum DirectionSlot {
    Left,
    Right,
    Down,
    Up,
    Horizontal,
}
impl DirectionSlot {
    fn normalized(self) -> Self {
        match self {
            Self::Left | Self::Right => Self::Horizontal,
            slot => slot,
        }
    }
    pub fn vertical(self) -> bool {
        matches!(self, Self::Up | Self::Down)
    }
}
#[symphonia_script::asset(Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct ArteDirection {
    pub source: DirectionSource,
    pub slot: DirectionSlot,
}
impl ArteDirection {
    fn normalized(self) -> Self {
        Self {
            slot: self.slot.normalized(),
            ..self
        }
    }
    fn label(self) -> String {
        let source = match self.source {
            DirectionSource::Keyboard => "Keyboard",
            DirectionSource::DPad => "D-pad",
            DirectionSource::LeftStick => "Left stick",
            DirectionSource::RightStick => "Right stick",
        };
        let slot = match self.slot {
            DirectionSlot::Horizontal => "Left/Right",
            DirectionSlot::Left => "Left",
            DirectionSlot::Right => "Right",
            DirectionSlot::Up => "Up",
            DirectionSlot::Down => "Down",
        };
        format!("{source} {slot}")
    }
}
#[symphonia_script::asset(snake_case, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum AxisDirection {
    LeftLeft,
    LeftRight,
    LeftDown,
    LeftUp,
    RightLeft,
    RightRight,
    RightDown,
    RightUp,
    /// Arte-only directions. Standard movement keeps its signed axes.
    LeftHorizontal,
    RightHorizontal,
}
impl AxisDirection {
    fn direction(self) -> ArteDirection {
        use DirectionSlot::*;
        use DirectionSource::*;
        let (source, slot) = match self {
            Self::LeftLeft => (LeftStick, Left),
            Self::LeftRight => (LeftStick, Right),
            Self::LeftDown => (LeftStick, Down),
            Self::LeftUp => (LeftStick, Up),
            Self::LeftHorizontal => (LeftStick, Horizontal),
            Self::RightLeft => (RightStick, Left),
            Self::RightRight => (RightStick, Right),
            Self::RightDown => (RightStick, Down),
            Self::RightUp => (RightStick, Up),
            Self::RightHorizontal => (RightStick, Horizontal),
        };
        ArteDirection { source, slot }
    }
}
impl PhysicalInput {
    fn valid_name(&self) -> bool {
        match self {
            Self::Key(name) | Self::Button(name) => (1..=64).contains(&name.len()),
            _ => true,
        }
    }
    fn same_arte_input(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Axis(a), Self::Axis(b)) => {
                a.direction().normalized() == b.direction().normalized()
            }
            _ => self == other,
        }
    }
    pub fn keyboard(&self) -> bool {
        matches!(
            self,
            Self::Key(_)
                | Self::Direction(ArteDirection {
                    source: DirectionSource::Keyboard,
                    ..
                })
        )
    }
    pub fn label(&self) -> String {
        match self {
            Self::Action(action) => action
                .controls()
                .iter()
                .map(|a| a.label())
                .collect::<Vec<_>>()
                .join("/"),
            Self::Direction(direction) => direction.label(),
            Self::Axis(axis) => axis.direction().label(),
            Self::Key(key) => key.strip_prefix("Key").unwrap_or(key).to_owned(),
            Self::Button(button) => format!("Pad {button}"),
        }
    }
}

// Declaration order is also the saved keymap order. Keep each default binding
// beside its action so adding a control never requires updating numeric indices.
macro_rules! standard_actions {
    ($($action:ident => $label:literal, [$($key:literal),+] $(, $pad:expr)?;)+) => {
        asset_choices! {
            script;
            #[serde(rename_all = "snake_case")]
            #[repr(usize)]
            pub enum StandardAction { $($action),+ }
        }
        impl StandardAction {
            pub fn label_key(self) -> &'static str {
                match self { $(Self::$action => $label),+ }
            }
        }
        impl Default for Keymap {
            fn default() -> Self {
                use AxisDirection::*;
                use PhysicalInput::*;
                Self { bindings: [$(vec![$(Key($key.into()),)+ $($pad,)?]),+] }
            }
        }
    };
}

standard_actions! {
    Confirm => "action_confirm", ["Enter", "Space"], Button("South".into());
    Cancel => "action_cancel", ["Escape"], Button("East".into());
    Alternate => "action_alternate", ["KeyX"], Button("West".into());
    Menu => "action_menu", ["Tab"], Button("North".into());
    Previous => "action_previous", ["KeyQ"], Button("LeftTrigger".into());
    Next => "action_next", ["KeyE"], Button("RightTrigger".into());
    Skit => "action_skit", ["KeyZ"], Button("Z".into());
    Start => "action_start", ["Home"], Button("Start".into());
    MoveLeft => "action_move_left", ["ArrowLeft", "KeyA"], Axis(LeftLeft);
    MoveRight => "action_move_right", ["ArrowRight", "KeyD"], Axis(LeftRight);
    MoveDown => "action_move_down", ["ArrowDown", "KeyS"], Axis(LeftDown);
    MoveUp => "action_move_up", ["ArrowUp", "KeyW"], Axis(LeftUp);
    OrderLeft => "action_order_left", ["Digit1"], Button("DPadLeft".into());
    OrderRight => "action_order_right", ["Digit3"], Button("DPadRight".into());
    OrderCancel => "action_order_cancel", ["Digit0"], Button("DPadDown".into());
    OrderUp => "action_order_up", ["Digit2"], Button("DPadUp".into());
    CameraLeft => "action_camera_left", ["BracketLeft"], Axis(RightLeft);
    CameraRight => "action_camera_right", ["BracketRight"], Axis(RightRight);
    CameraDown => "action_camera_down", ["PageDown"], Axis(RightDown);
    CameraUp => "action_camera_up", ["PageUp"], Axis(RightUp);
    Walk => "action_walk", ["ShiftLeft", "ShiftRight"], Button("LeftTrigger2".into());
    Perspective => "action_perspective", ["KeyC"], Button("RightThumb".into());
    Fullscreen => "action_fullscreen", ["F1"];
    PerformanceOverlay => "action_performance_overlay", ["F3"];
    PerformanceSnapshot => "action_performance_snapshot", ["F4"];
    SpeedToggle => "action_speed_toggle", ["F6"];
    Pause => "action_pause", ["F7"];
    SkipEvent => "action_skip_event", ["F8"];
}

impl StandardAction {
    fn required_for_navigation(self) -> bool {
        matches!(
            self,
            Self::Confirm
                | Self::Cancel
                | Self::Menu
                | Self::MoveLeft
                | Self::MoveRight
                | Self::MoveDown
                | Self::MoveUp
        )
    }

    /// Original battle button order shared by the options document and input sampling.
    pub const BATTLE: [Self; 7] = [
        Self::Confirm,
        Self::Cancel,
        Self::Alternate,
        Self::Menu,
        Self::Previous,
        Self::Next,
        Self::Skit,
    ];
    pub const HOST: [Self; 6] = [
        Self::Fullscreen,
        Self::PerformanceOverlay,
        Self::PerformanceSnapshot,
        Self::SpeedToggle,
        Self::Pause,
        Self::SkipEvent,
    ];
    /// English action name for diagnostics outside a prepared menu.
    pub fn label(self) -> &'static str {
        &crate::options::engine().labels[self.label_key()]
    }
    /// Protected combat and host controls. Contextual field/camera actions
    /// remain available for arte bindings.
    pub fn combat_action(self) -> Option<&'static str> {
        Some(match self {
            Self::Confirm => "Attack",
            Self::Alternate => "Guard",
            Self::Menu => "Battle Menu",
            Self::Previous => "Delay Spell",
            Self::Next => "Target",
            Self::Skit => "Unison / Taunt",
            Self::Start => "Pause",
            Self::MoveLeft => "Move Left",
            Self::MoveRight => "Move Right",
            Self::MoveDown => "Move Down",
            Self::MoveUp => "Move Up / Jump",
            Self::OrderLeft => "Quick Order Left",
            Self::OrderRight => "Quick Order Right",
            Self::OrderCancel => "Cancel Orders",
            Self::OrderUp => "Quick Order Up",
            host if Self::HOST.contains(&host) => host.label(),
            _ => return None,
        })
    }
}

#[symphonia_script::asset(strict, PartialEq, Eq)]
pub struct Keymap {
    /// Alternatives for each standard action. Keyboard and controller bindings coexist.
    pub bindings: [Vec<PhysicalInput>; StandardAction::ALL.len()],
}
impl Keymap {
    /// Physical directions and remapped movement keys share one classification.
    pub fn direction(&self, input: &PhysicalInput) -> Option<ArteDirection> {
        use DirectionSlot::*;
        use DirectionSource::*;
        let (source, name, prefix) = match input {
            PhysicalInput::Direction(direction) => return Some(*direction),
            PhysicalInput::Axis(axis) => return Some(axis.direction()),
            PhysicalInput::Action(_) => return None,
            PhysicalInput::Key(name) => (Keyboard, name, "Arrow"),
            PhysicalInput::Button(name) => (DPad, name, "DPad"),
        };
        // A remap takes precedence over an arrow or D-pad button's original direction.
        let slot = [
            (StandardAction::MoveLeft, Left),
            (StandardAction::MoveRight, Right),
            (StandardAction::MoveDown, Down),
            (StandardAction::MoveUp, Up),
        ]
        .into_iter()
        .find_map(|(action, slot)| self.get(action).contains(input).then_some(slot))
        .or_else(|| match name.strip_prefix(prefix)? {
            "Left" => Some(Left),
            "Right" => Some(Right),
            "Down" => Some(Down),
            "Up" => Some(Up),
            _ => None,
        })?;
        Some(ArteDirection { source, slot })
    }
    pub fn same_arte_input(&self, a: &PhysicalInput, b: &PhysicalInput) -> bool {
        match (self.direction(a), self.direction(b)) {
            (Some(a), Some(b)) => a.normalized() == b.normalized(),
            _ => a == b,
        }
    }
    pub fn get(&self, action: StandardAction) -> &[PhysicalInput] {
        &self.bindings[action as usize]
    }
    pub fn assign(&mut self, action: StandardAction, input: PhysicalInput) {
        let previous: Vec<_> = self.bindings[action as usize]
            .iter()
            .filter(|old| old.keyboard() == input.keyboard())
            .cloned()
            .collect();
        // Exchange occupied bindings so assigning an input does not trigger two actions.
        for other in StandardAction::ALL
            .into_iter()
            .filter(|&other| other != action)
        {
            if self.bindings[other as usize].contains(&input) {
                self.bindings[other as usize].retain(|old| old.keyboard() != input.keyboard());
                self.bindings[other as usize].extend(previous.iter().cloned());
            }
        }
        let row = &mut self.bindings[action as usize];
        row.retain(|old| old.keyboard() != input.keyboard());
        row.push(input);
    }
    /// An empty row cannot exchange a binding back to an essential
    /// action. Keep navigation usable when recording a newly added shortcut.
    /// A failed edit returns its options label for the active menu language.
    pub fn can_assign(
        &self,
        action: StandardAction,
        input: &PhysicalInput,
    ) -> Result<(), &'static str> {
        if !self
            .get(action)
            .iter()
            .any(|bound| bound.keyboard() == input.keyboard())
            && StandardAction::ALL.into_iter().any(|other| {
                other != action
                    && other.required_for_navigation()
                    && self.get(other).contains(input)
            })
        {
            return Err("keymap_exchange");
        }
        Ok(())
    }
    /// A failed edit returns its options label for the active menu language.
    pub fn clear(&mut self, action: StandardAction) -> Result<(), &'static str> {
        if action.required_for_navigation() {
            return Err("keymap_required");
        }
        self.bindings[action as usize].clear();
        Ok(())
    }
    pub fn combat_action(&self, input: &PhysicalInput) -> Option<&'static str> {
        StandardAction::ALL.into_iter().find_map(|action| {
            self.get(action)
                .contains(input)
                .then(|| action.combat_action())
                .flatten()
        })
    }
    pub fn validate(&self) -> anyhow::Result<()> {
        for row in &self.bindings {
            anyhow::ensure!(
                row.iter().collect::<BTreeSet<_>>().len() == row.len(),
                "duplicate keymap input"
            );
            for input in row {
                anyhow::ensure!(
                    !matches!(
                        input,
                        PhysicalInput::Direction(_)
                            | PhysicalInput::Action(_)
                            | PhysicalInput::Axis(
                                AxisDirection::LeftHorizontal | AxisDirection::RightHorizontal
                            )
                    ),
                    "arte-only direction in standard keymap"
                );
                anyhow::ensure!(input.valid_name(), "invalid physical input name");
            }
        }
        Ok(())
    }
}

/// An unordered chord held together on the character's controller port.
/// Keyboard and the first controller share port one.
#[symphonia_script::asset(PartialEq, Eq)]
pub struct InputChord(pub Vec<PhysicalInput>);
impl InputChord {
    /// The six rows of the GameCube editor are views onto these chords.
    /// The Tech button is also used for Cancel while a menu is open.
    const SHORTCUTS: [&'static [PhysicalInput]; 6] = {
        use ArteAction::*;
        use PhysicalInput::Action;
        [
            &[Action(Tech)],
            &[Action(Tech), Action(MoveUp)],
            &[Action(Tech), Action(MoveDown)],
            &[Action(Tech), Action(MoveHorizontal)],
            &[Action(CameraUp)],
            &[Action(CameraDown)],
        ]
    };

    pub fn shortcut(slot: usize) -> Option<Self> {
        Self::SHORTCUTS.get(slot).map(|row| Self(row.to_vec()))
    }

    pub fn shortcut_slot(&self) -> Option<usize> {
        Self::SHORTCUTS.iter().position(|row| *row == self.0)
    }

    pub fn is_logical(&self) -> bool {
        self.0.iter().any(|i| matches!(i, PhysicalInput::Action(_)))
    }

    /// Assigned movement keys are already stored as directions. Interpret only
    /// intrinsic directions here, since the player's keymap lives outside the save.
    pub fn stored_inputs(&self) -> Option<Vec<PhysicalInput>> {
        const UNMAPPED: Keymap = Keymap {
            bindings: [const { Vec::new() }; StandardAction::ALL.len()],
        };
        self.validate_shape().ok()?;
        self.single_direction_per_source(&UNMAPPED)
            .then(|| self.clone().normalized(&UNMAPPED).0)
    }

    /// Canonical storage form for captured, assigned and loaded arte bindings.
    /// Retain duplicates so validation can still reject malformed assignments.
    pub fn normalized(mut self, keymap: &Keymap) -> Self {
        for input in &mut self.0 {
            if let Some(direction) = keymap.direction(input) {
                *input = PhysicalInput::Direction(direction.normalized());
            }
        }
        self.0.sort();
        self
    }
    fn contains(&self, input: &PhysicalInput, keymap: &Keymap) -> bool {
        self.0
            .iter()
            .any(|bound| keymap.same_arte_input(bound, input))
    }
    pub fn same_inputs(&self, other: &Self, keymap: &Keymap) -> bool {
        self.0.len() == other.0.len() && self.0.iter().all(|input| other.contains(input, keymap))
    }
    pub fn label(&self) -> String {
        self.0
            .iter()
            .map(PhysicalInput::label)
            .collect::<Vec<_>>()
            .join(" + ")
    }
    pub fn validate_shape(&self) -> Result<(), String> {
        self.check_shape()
            .map_err(|key| crate::menu::engine().presentation[key].clone())
    }
    fn check_shape(&self) -> Result<(), &'static str> {
        if self.0.is_empty() {
            return Err("tech_combo_empty");
        }
        if (self.is_logical() && self.shortcut_slot().is_none())
            || !self.0.iter().all(PhysicalInput::valid_name)
        {
            return Err("tech_combo_unsupported");
        }
        let key = |name: &str| self.0.contains(&PhysicalInput::Key(name.into()));
        if key("Tab") && (key("ShiftLeft") || key("ShiftRight")) {
            return Err("tech_combo_overlay");
        }
        use AxisDirection::*;
        for (a, b) in [
            (LeftLeft, LeftRight),
            (LeftDown, LeftUp),
            (RightLeft, RightRight),
            (RightDown, RightUp),
        ] {
            if self.0.contains(&PhysicalInput::Axis(a)) && self.0.contains(&PhysicalInput::Axis(b))
            {
                return Err("tech_combo_opposite");
            }
        }
        if self.0.iter().enumerate().any(|(index, input)| {
            self.0[..index]
                .iter()
                .any(|other| input.same_arte_input(other))
        }) {
            return Err("tech_combo_repeat");
        }
        Ok(())
    }
    pub fn validate(&self, keymap: &Keymap) -> Result<(), String> {
        self.validate_with_labels(keymap, &crate::menu::engine().presentation)
    }
    pub fn validate_with_labels(
        &self,
        keymap: &Keymap,
        labels: &BTreeMap<String, String>,
    ) -> Result<(), String> {
        let label = |key: &str| {
            labels
                .get(key)
                .unwrap_or_else(|| &crate::menu::engine().presentation[key])
        };
        self.check_shape().map_err(|key| label(key).clone())?;
        if let Some(name) = self.protected_action(keymap, &StandardAction::HOST, labels) {
            return Err(label("tech_combo_host").replace("%s", name));
        }
        if !self.single_direction_per_source(keymap) {
            return Err(label("tech_combo_direction").clone());
        }
        let contains_key = |key: &str| self.contains(&PhysicalInput::Key(key.into()), keymap);
        if contains_key("Tab") && (contains_key("ShiftLeft") || contains_key("ShiftRight")) {
            return Err(label("tech_combo_overlay").clone());
        }
        if self.0.len() == 1
            && let Some(name) = self.protected_action(keymap, &StandardAction::ALL, labels)
        {
            return Err(label("tech_combo_combat").replace("%s", name));
        }
        Ok(())
    }
    // Both horizontal directions share one arte slot. Prefer the actual key
    // the player pressed when naming the conflicting control.
    fn protected_action<'a>(
        &self,
        keymap: &Keymap,
        actions: &[StandardAction],
        labels: &'a BTreeMap<String, String>,
    ) -> Option<&'a str> {
        let mut alias = None;
        for &action in actions {
            let Some(fallback) = action.combat_action() else {
                continue;
            };
            for bound in keymap.get(action) {
                let name = || {
                    labels
                        .get(action.label_key())
                        .map_or(fallback, String::as_str)
                };
                if self.0.contains(bound) {
                    return Some(name());
                }
                if alias.is_none() && self.contains(bound, keymap) {
                    alias = Some(name());
                }
            }
        }
        alias
    }
    fn single_direction_per_source(&self, keymap: &Keymap) -> bool {
        let mut seen = [false; DirectionSource::ALL.len()];
        self.0.iter().all(|input| {
            keymap.direction(input).is_none_or(|direction| {
                !std::mem::replace(&mut seen[direction.source as usize], true)
            })
        })
    }
    pub fn matches(&self, held: &BTreeSet<PhysicalInput>, keymap: &Keymap) -> bool {
        !self.0.is_empty()
            && self
                .0
                .iter()
                .all(|input| held.iter().any(|held| keymap.same_arte_input(input, held)))
    }
    /// Reject unassigned directions without falling back to a neutral arte.
    pub fn matches_directions(&self, held: &BTreeSet<PhysicalInput>, keymap: &Keymap) -> bool {
        if self.is_logical() {
            // Only movement modifies Tech. A camera shortcut is independent
            // of movement, and unrelated directions cannot mask either.
            return !self.0.contains(&PhysicalInput::Action(ArteAction::Tech))
                || held.iter().all(|i| {
                    !matches!(i, PhysicalInput::Action(a) if a.movement()) || self.0.contains(i)
                });
        }
        held.iter()
            .filter(|input| keymap.direction(input).is_some())
            .all(|input| self.contains(input, keymap))
    }
    /// Consumption retains the actual physical keys, buttons and signed axes.
    pub fn held_inputs(
        &self,
        held: &BTreeSet<PhysicalInput>,
        keymap: &Keymap,
    ) -> BTreeSet<PhysicalInput> {
        held.iter()
            .filter(|input| self.contains(input, keymap))
            .cloned()
            .collect()
    }
}

#[symphonia_script::asset(omit_none, strict, PartialEq, Eq)]
pub struct ArteBinding {
    pub technique: crate::arte::document::Key,
    pub chord: InputChord,
    /// An assist is owned by the player issuing it, even when an ally casts.
    pub caster: Option<crate::characters::Key>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(name: &str) -> PhysicalInput {
        PhysicalInput::Key(name.into())
    }

    fn pad(name: &str) -> PhysicalInput {
        PhysicalInput::Button(name.into())
    }

    fn check_horizontal_inputs(
        map: &Keymap,
        binding: &InputChord,
        button: &PhysicalInput,
        left: PhysicalInput,
        right: PhysicalInput,
    ) {
        assert!(binding.same_inputs(&InputChord(vec![button.clone(), right.clone()]), map));
        for direction in [left, right] {
            let held = [button.clone(), direction].into();
            assert!(binding.matches(&held, map));
            assert!(binding.matches_directions(&held, map));
            assert_eq!(binding.held_inputs(&held, map), held);
        }
    }

    #[test]
    fn shortcut_rows_are_device_independent_chords() {
        let map = Keymap::default();
        for slot in 0..6 {
            let chord = InputChord::shortcut(slot).unwrap();
            assert_eq!(chord.shortcut_slot(), Some(slot));
            assert_eq!(chord.stored_inputs().unwrap(), chord.0);
            assert!(chord.validate(&map).is_ok());
            assert_eq!(chord.clone().normalized(&map), chord);
        }
        assert!(InputChord::shortcut(6).is_none());
        let mut malformed = InputChord::shortcut(1).unwrap();
        malformed.0.push(key("F12"));
        assert!(malformed.stored_inputs().is_none());
        let mut invalid = map.clone();
        invalid.assign(
            StandardAction::Cancel,
            PhysicalInput::Action(ArteAction::Tech),
        );
        assert!(invalid.validate().is_err());
    }

    #[test]
    fn arte_chords_yield_to_the_current_pause_binding_and_allow_its_old_key_after_remapping() {
        let mut map = Keymap::default();
        let pause = key("F7");
        for chord in [
            InputChord(vec![pause.clone()]),
            InputChord(vec![pause.clone(), pad("East")]),
        ] {
            chord.validate_shape().unwrap();
            assert!(chord.validate(&map).unwrap_err().contains("Pause"));
        }
        map.clear(StandardAction::Pause).unwrap();
        InputChord(vec![pause.clone()]).validate(&map).unwrap();
        map.assign(StandardAction::Pause, key("F2"));
        InputChord(vec![pause, pad("East")]).validate(&map).unwrap();
        assert!(InputChord(vec![key("F2")]).validate(&map).is_err());
    }

    #[test]
    fn unbound_host_actions_preserve_existing_bindings() {
        let mut loaded = Keymap::default();
        for action in StandardAction::HOST {
            loaded.clear(action).unwrap();
        }
        loaded.assign(StandardAction::Confirm, key("F1"));
        loaded.assign(StandardAction::Skit, key("F7"));
        loaded.validate().unwrap();
        let mut explicit = loaded.clone();
        explicit.clear(StandardAction::PerformanceOverlay).unwrap();
        let again: Keymap =
            serde_json::from_value(serde_json::to_value(&explicit).unwrap()).unwrap();
        assert_eq!(again, explicit);
        assert!(
            again
                .can_assign(StandardAction::Fullscreen, &key("F1"))
                .is_err()
        );
        let mut rebound = again;
        rebound.assign(StandardAction::Fullscreen, key("F2"));
        rebound
            .can_assign(StandardAction::Fullscreen, &key("F1"))
            .unwrap();
        rebound.assign(StandardAction::Fullscreen, key("F1"));
        assert!(rebound.get(StandardAction::Confirm).contains(&key("F2")));
        let defaults = Keymap::default();
        assert_eq!(
            serde_json::from_value::<Keymap>(serde_json::to_value(&defaults).unwrap()).unwrap(),
            defaults
        );
        let f1 = InputChord(vec![key("F1")]);
        f1.validate_shape().unwrap();
        assert!(f1.validate(&loaded).is_err()); // It is the existing Confirm input.
        let mut free = defaults;
        free.assign(StandardAction::Fullscreen, key("F2"));
        f1.validate(&free).unwrap();
    }

    #[test]
    fn keymaps_require_every_action() {
        let mut map = serde_json::to_value(Keymap::default()).unwrap();
        map["bindings"].as_array_mut().unwrap().pop();
        assert!(serde_json::from_value::<Keymap>(map).is_err());
    }

    #[test]
    fn keyboard_and_dpad_share_horizontal_slots_and_reject_combined_directions() {
        use DirectionSource::{DPad, Keyboard};
        let mut map = Keymap::default();
        map.assign(StandardAction::MoveLeft, key("KeyJ"));
        map.assign(StandardAction::MoveRight, key("KeyL"));
        let button = pad("East");
        for (source, [left, right, up]) in [
            (Keyboard, ["ArrowLeft", "ArrowRight", "ArrowUp"].map(key)),
            (Keyboard, ["KeyJ", "KeyL", "KeyW"].map(key)),
            (DPad, ["DPadLeft", "DPadRight", "DPadUp"].map(pad)),
        ] {
            let left_chord = InputChord(vec![button.clone(), left.clone()]);
            let binding = left_chord.clone().normalized(&map);
            assert_eq!(
                binding.0,
                [
                    button.clone(),
                    PhysicalInput::Direction(ArteDirection {
                        source,
                        slot: DirectionSlot::Horizontal
                    })
                ]
            );
            check_horizontal_inputs(&map, &binding, &button, left, right);
            binding.validate(&map).unwrap();
            assert!(
                InputChord(vec![button.clone(), up.clone(), left_chord.0[1].clone()])
                    .validate(&map)
                    .is_err()
            );
            assert!(!binding.matches(&[button.clone(), up].into(), &map));
        }
    }
    #[test]
    fn arte_bindings_allow_only_one_direction_from_each_stick() {
        use AxisDirection::*;
        let chord = |a, b| {
            InputChord(vec![
                pad("East"),
                PhysicalInput::Axis(a),
                PhysicalInput::Axis(b),
            ])
        };
        for (horizontal, vertical) in [
            (LeftLeft, LeftUp),
            (LeftHorizontal, LeftDown),
            (RightRight, RightDown),
            (RightHorizontal, RightUp),
        ] {
            let binding = chord(horizontal, vertical);
            binding.validate_shape().unwrap();
            assert!(
                binding
                    .validate(&Keymap::default())
                    .unwrap_err()
                    .contains("one direction")
            );
        }
        chord(LeftHorizontal, RightUp)
            .validate(&Keymap::default())
            .unwrap();
    }
    #[test]
    fn horizontal_artes_share_both_signs_but_keep_sticks_and_vertical_slots_separate() {
        use AxisDirection::*;
        use PhysicalInput::Axis;
        let map = Keymap::default();
        let button = pad("East");
        let chord = |axis| InputChord(vec![button.clone(), Axis(axis)]);
        for ([left, right, horizontal], unmatched) in [
            (
                [LeftLeft, LeftRight, LeftHorizontal],
                [RightLeft, LeftUp, LeftDown],
            ),
            (
                [RightLeft, RightRight, RightHorizontal],
                [LeftLeft, RightUp, RightDown],
            ),
        ] {
            let binding = chord(left).normalized(&map);
            assert_eq!(binding, chord(horizontal).normalized(&map));
            check_horizontal_inputs(&map, &binding, &button, Axis(left), Axis(right));
            for axis in unmatched {
                assert!(!binding.matches(&[button.clone(), Axis(axis)].into(), &map));
            }
            // Existing signed saves stay readable and acquire shared matching.
            let old: InputChord =
                serde_json::from_str(&serde_json::to_string(&chord(left)).unwrap()).unwrap();
            assert!(old.matches(&[button.clone(), Axis(right)].into(), &map));
            assert_eq!(old.normalized(&map).label(), binding.label());
            assert_eq!(
                serde_json::from_str::<InputChord>(&serde_json::to_string(&binding).unwrap())
                    .unwrap(),
                binding
            );
        }
    }
    #[test]
    fn neutral_artes_reject_unassigned_directions_including_remapped_movement() {
        let button = pad("East");
        let chord = InputChord(vec![button.clone()]);
        let mut map = Keymap::default();
        map.assign(StandardAction::MoveRight, key("KeyJ"));
        assert!(chord.matches_directions(&[button.clone()].into(), &map));
        for direction in [
            PhysicalInput::Axis(AxisDirection::LeftRight),
            PhysicalInput::Axis(AxisDirection::RightUp),
            key("ArrowRight"),
            key("KeyJ"),
            pad("DPadLeft"),
        ] {
            let held = [button.clone(), direction].into();
            assert!(chord.matches(&held, &map));
            assert!(!chord.matches_directions(&held, &map));
        }
        assert!(chord.matches_directions(&[button, key("F11")].into(), &map));
    }
    #[test]
    fn combat_controls_are_protected_but_contextual_inputs_are_available() {
        let mut map = Keymap::default();
        for action in StandardAction::ALL {
            for input in map.get(action) {
                let chord = InputChord(vec![input.clone()]);
                assert_eq!(
                    chord.validate(&map).is_err(),
                    action.combat_action().is_some(),
                    "{action:?} {input:?}"
                );
            }
        }
        let cancel = pad("East");
        InputChord(vec![cancel.clone()]).validate(&map).unwrap();
        map.assign(StandardAction::Confirm, cancel.clone());
        assert!(
            InputChord(vec![cancel.clone()])
                .validate(&map)
                .unwrap_err()
                .contains("Attack")
        );
        InputChord(vec![cancel, PhysicalInput::Axis(AxisDirection::LeftRight)])
            .validate(&map)
            .unwrap();
    }
    #[test]
    fn invalid_combos_explain_why_they_cannot_work() {
        use PhysicalInput::*;
        for (inputs, reason) in [
            (vec![], "Press a key"),
            (vec![Key("KeyA".into()), Key("KeyA".into())], "repeat"),
            (vec![Key("ShiftLeft".into()), Key("Tab".into())], "overlay"),
            (
                vec![
                    Axis(AxisDirection::LeftLeft),
                    Axis(AxisDirection::LeftRight),
                ],
                "opposite",
            ),
        ] {
            assert!(
                InputChord(inputs)
                    .validate(&Keymap::default())
                    .unwrap_err()
                    .contains(reason)
            );
        }
    }
    #[test]
    fn keymap_keeps_keyboard_and_controller_independent_and_roundtrips() {
        let mut map = Keymap::default();
        map.assign(StandardAction::Confirm, key("KeyJ"));
        assert!(map.get(StandardAction::Confirm).contains(&pad("South")));
        map.validate().unwrap();
        assert_eq!(
            serde_json::from_str::<Keymap>(&serde_json::to_string(&map).unwrap()).unwrap(),
            map
        );
    }
}
