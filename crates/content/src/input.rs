//! Device-independent physical bindings, shared by preferences, saves and menus.
use crate::diagnostics::shared_default;
use crate::prelude::*;
use std::sync::OnceLock;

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

    pub fn movement(self) -> bool {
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
// Hardware signs, display labels and binding aliases all use this order.
// Keep the two unsigned aliases last to preserve the saved sort order.
macro_rules! sticks {
    ($($stick:ident: [$left:ident,$right:ident,$down:ident,$up:ident] => $both:ident;)+) => {
        #[symphonia_script::asset(snake_case, Copy, PartialEq, Eq, PartialOrd, Ord)]
        pub enum AxisDirection {
            $($left,$right,$down,$up,)+
            $($both,)+
        }
        impl AxisDirection {
            pub const STICKS:[[Self;4];2]=[$([Self::$left, Self::$right, Self::$down, Self::$up]),+];

            pub fn direction(self) -> ArteDirection {
                use DirectionSlot::*;
                use DirectionSource::*;
                let (source, slot) = match self {
                    $(Self::$left => ($stick, Left),
                      Self::$right => ($stick, Right),
                      Self::$down => ($stick, Down),
                      Self::$up => ($stick, Up),
                      Self::$both => ($stick, Horizontal),)+
                };
                ArteDirection { source, slot }
            }
        }
    };
}

sticks! {
    LeftStick: [LeftLeft, LeftRight, LeftDown, LeftUp] => LeftHorizontal;
    RightStick: [RightLeft, RightRight, RightDown, RightUp] => RightHorizontal;
}

impl AxisDirection {
    pub fn pairs() -> impl Iterator<Item = [Self; 2]> {
        Self::STICKS
            .into_iter()
            .flat_map(|[left, right, down, up]| [[left, right], [down, up]])
    }
}

impl PhysicalInput {
    /// Shared slots follow either sign. Standard controls always retain the
    /// actual key, button or signed axis, including after a reassignment.
    pub fn shared_direction(&self) -> bool {
        matches!(
            self,
            Self::Direction(_)
                | Self::Axis(AxisDirection::LeftHorizontal | AxisDirection::RightHorizontal)
        )
    }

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

// Declaration order is also the saved keymap order. Field masks, alternative
// D-pad bindings, battle option names and protected controls all refer to these
// actions. Keyboard-only host shortcuts follow the gameplay controls.
macro_rules! standard_actions {
    (game {
        $($action:ident => $label:literal, [$($key:literal),+], $pad:expr
          $(=> $button:ident($mask:literal $(, $also:ident)?))?
          $(, $native:ident = $role:ident)? $(, $protected:literal)?;)+
    } host { $($host:ident => $host_label:literal, $shortcut:literal;)+ }) => {
        asset_choices! {
            script;
            #[serde(rename_all = "snake_case")]
            #[repr(usize)]
            pub enum StandardAction { $($action,)+ $($host),+ }
        }
        impl StandardAction {
            pub const HOST: [Self; 6] = [$(Self::$host),+];
            pub fn label_key(self) -> &'static str {
                match self {
                    $(Self::$action => concat!("action_", $label),)+
                    $(Self::$host => concat!("action_", $host_label),)+
                }
            }
            pub fn combat_action(self) -> Option<&'static str> {
                match self {
                    $($(Self::$action => Some($protected),)?)+
                    $(Self::$host => Some(self.label()),)+
                    _ => None,
                }
            }
        }
        standard_actions! { battle $($($action $native $role;)?)+ }
        #[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
        #[serde(rename_all = "snake_case")]
        #[repr(u16)]
        pub enum FieldButton { $($($button = $mask,)?)+ }
        impl FieldButton {
            pub const ACTIONS: [(Self, &'static [StandardAction]); 12] = [
                $($((Self::$button, Self::$button.controls()),)?)+
            ];
            pub const fn controls(self) -> &'static [StandardAction] {
                match self {
                    $($(Self::$button => &[StandardAction::$action $(, StandardAction::$also)?],)?)+
                }
            }
        }
        impl Default for Keymap {
            fn default() -> Self {
                use AxisDirection::*;
                use PhysicalInput::*;
                static DEFAULT: OnceLock<Keymap> = OnceLock::new();
                shared_default(&DEFAULT, || Keymap {
                    bindings: Arc::new([$(vec![$(Key($key.into()),)+ $pad],)+ $(vec![Key($shortcut.into())]),+])
                })
            }
        }
    };
    (battle $($action:ident $native:ident $role:ident;)+) => {
        impl StandardAction {
            pub const BATTLE: [Self;7] = [$(Self::$action),+];
        }
        pub const BUTTONS: [&str; StandardAction::BATTLE.len()] = [$(stringify!($native)),+];
        pub const ACTIONS: [&str; StandardAction::BATTLE.len()] = [$(stringify!($role)),+];
    };
}

standard_actions! {
    game {
        Confirm => "confirm", ["Enter", "Space"], Button("South".into()) => Accept(0x0100), a = attack, "Attack";
        Cancel => "cancel", ["Escape"], Button("East".into()) => Cancel(0x0200), b = techniques;
        Alternate => "alternate", ["KeyX"], Button("West".into()) => Ring(0x0400), x = defend, "Guard";
        Menu => "menu", ["Tab"], Button("North".into()) => Menu(0x0800), y = menu, "Battle Menu";
        Previous => "previous", ["KeyQ"], Button("LeftTrigger".into()) => PreviousPage(0x0040), l = delay_spell, "Delay Spell";
        Next => "next", ["KeyE"], Button("RightTrigger".into()) => NextPage(0x0020), r = target_change, "Target";
        Skit => "skit", ["KeyZ"], Button("Z".into()) => Skit(0x0010), z = unison_attack, "Unison / Taunt";
        Start => "start", ["Home"], Button("Start".into()) => Start(0x1000), "Pause";
        MoveLeft => "move_left", ["ArrowLeft", "KeyA"], Axis(LeftLeft) => Left(0x0001, OrderLeft), "Move Left";
        MoveRight => "move_right", ["ArrowRight", "KeyD"], Axis(LeftRight) => Right(0x0002, OrderRight), "Move Right";
        MoveDown => "move_down", ["ArrowDown", "KeyS"], Axis(LeftDown) => Down(0x0004, OrderCancel), "Move Down";
        MoveUp => "move_up", ["ArrowUp", "KeyW"], Axis(LeftUp) => Up(0x0008, OrderUp), "Move Up / Jump";
        OrderLeft => "order_left", ["Digit1"], Button("DPadLeft".into()), "Quick Order Left";
        OrderRight => "order_right", ["Digit3"], Button("DPadRight".into()), "Quick Order Right";
        OrderCancel => "order_cancel", ["Digit0"], Button("DPadDown".into()), "Cancel Orders";
        OrderUp => "order_up", ["Digit2"], Button("DPadUp".into()), "Quick Order Up";
        CameraLeft => "camera_left", ["BracketLeft"], Axis(RightLeft);
        CameraRight => "camera_right", ["BracketRight"], Axis(RightRight);
        CameraDown => "camera_down", ["PageDown"], Axis(RightDown);
        CameraUp => "camera_up", ["PageUp"], Axis(RightUp);
        Walk => "walk_free_run", ["ShiftLeft", "ShiftRight"], Button("LeftTrigger2".into()), "Free Run";
        Perspective => "perspective", ["KeyC"], Button("RightThumb".into());
    }
    host {
        Fullscreen => "fullscreen", "F1";
        PerformanceOverlay => "performance_overlay", "F3";
        PerformanceSnapshot => "performance_snapshot", "F4";
        SpeedToggle => "speed_toggle", "F6";
        Pause => "pause", "F7";
        SkipEvent => "skip_event", "F8";
    }
}

impl StandardAction {
    fn required_for_navigation(self) -> bool {
        use StandardAction::*;
        matches!(
            self,
            Confirm | Cancel | Menu | MoveLeft | MoveRight | MoveDown | MoveUp
        )
    }

    /// English action name for diagnostics outside a prepared menu.
    pub fn label(self) -> &'static str {
        &crate::options::engine().labels[self.label_key()]
    }
}

#[symphonia_script::asset(strict, PartialEq, Eq)]
pub struct Keymap {
    /// Alternatives for each standard action. Keyboard and controller bindings coexist.
    pub bindings: Arc<[Vec<PhysicalInput>; StandardAction::ALL.len()]>,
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
    pub fn bindings_mut(&mut self) -> &mut [Vec<PhysicalInput>] {
        Arc::make_mut(&mut self.bindings).as_mut_slice()
    }
    pub fn assign(&mut self, action: StandardAction, input: PhysicalInput) {
        // Exchange that device's alternatives, leaving all other devices intact.
        // Extract before looking for conflicts so reassigning the same key works.
        let same_device = |old: &PhysicalInput| old.keyboard() == input.keyboard();
        let bindings = self.bindings_mut();
        let previous: Vec<_> = bindings[action as usize]
            .extract_if(.., |old| same_device(old))
            .collect();
        for row in bindings.iter_mut() {
            if row.contains(&input) {
                row.retain(|old| !same_device(old));
                row.extend(previous.iter().cloned());
            }
        }
        bindings[action as usize].push(input);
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
        self.bindings_mut()[action as usize].clear();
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
        for row in &*self.bindings {
            (row.iter().collect::<BTreeSet<_>>().len() == row.len())
                .require("duplicate keymap input")?;
            for input in row {
                (!input.shared_direction() && !matches!(input, PhysicalInput::Action(_)))
                    .require("arte-only direction in standard keymap")?;
                input.valid_name().require("invalid physical input name")?;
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
        static UNMAPPED: OnceLock<Keymap> = OnceLock::new();
        self.validate_shape().ok()?;
        let map = shared_default(&UNMAPPED, || Keymap {
            bindings: Default::default(),
        });
        self.single_direction_per_source(&map)
            .then(|| self.clone().normalized(&map).0)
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
        for [a, b] in AxisDirection::pairs() {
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

#[cfg(any(test, feature = "test-support"))]
pub mod fixture {
    use super::*;
    pub fn key(name: &str) -> PhysicalInput {
        PhysicalInput::Key(name.into())
    }
    pub fn pad(name: &str) -> PhysicalInput {
        PhysicalInput::Button(name.into())
    }
    pub fn chord<const N: usize>(inputs: [PhysicalInput; N]) -> InputChord {
        InputChord(inputs.into())
    }
}

#[cfg(test)]
mod tests {
    use super::{fixture::*, *};
    use AxisDirection::*;
    use PhysicalInput::Axis;
    use StandardAction::*;

    fn saved<T: serde::Serialize + serde::de::DeserializeOwned>(input: &T) -> T {
        crate::check::round_trip(input).unwrap()
    }

    // Exercise both signs against the same physical pair, checking the precise
    // inputs consumed even though the recorded slot has no sign.
    fn horizontal(map: &Keymap, left: PhysicalInput, right: PhysicalInput) -> InputChord {
        let binding = chord([pad("East"), left.clone()]).normalized(map);
        assert!(binding.same_inputs(&chord([pad("East"), right.clone()]), map));
        for direction in [left, right] {
            let held = [pad("East"), direction].into();
            crate::observe!(format_args!("{held:?}");
                binding.matches(&held,map);
                binding.matches_directions(&held,map);
                binding.held_inputs(&held,map) => held;
            );
        }
        binding
    }

    crate::scenarios! {
        setup { let mut map = Keymap::default(); }

        shortcut_rows_are_device_independent_chords {
            for slot in 0..6 {
                let chord = InputChord::shortcut(slot).unwrap();
                crate::observe!(slot;
                    chord.shortcut_slot() => Some(slot);
                    chord.stored_inputs().unwrap() => chord.0;
                    chord.validate(&map).is_ok();
                    chord.clone().normalized(&map) => chord;
                );
            }
            assert!(InputChord::shortcut(6).is_none());
            let mut malformed = InputChord::shortcut(1).unwrap();
            malformed.0.push(key("F12"));
            assert!(malformed.stored_inputs().is_none());
            map.assign(Cancel, PhysicalInput::Action(ArteAction::Tech));
        } => [map.validate().is_err()];

        arte_chords_yield_to_the_current_pause_binding_and_allow_its_old_key_after_remapping {
            let single = chord([key("F7")]);
            let pair = chord([key("F7"), pad("East")]);
            for chord in [&single, &pair] {
                chord.validate_shape().unwrap();
                assert!(chord.validate(&map).unwrap_err().contains("Pause"));
            }
            map.clear(Pause).unwrap();
            single.validate(&map).unwrap();
            map.assign(Pause, key("F2"));
            pair.validate(&map).unwrap();
        } => [chord([key("F2")]).validate(&map).is_err()];

        unbound_host_actions_preserve_existing_bindings {
            for action in StandardAction::HOST {
                map.clear(action).unwrap();
            }
            map.assign(Confirm, key("F1"));
            map.assign(Skit, key("F7"));
            map.validate().unwrap();
            let f1 = chord([key("F1")]);
            f1.validate_shape().unwrap();
            assert!(f1.validate(&map).is_err()); // reserved by Confirm
            map.clear(PerformanceOverlay).unwrap();
            let mut rebound = saved(&map);
            assert_eq!(rebound, map);
            assert!(rebound.can_assign(Fullscreen, &key("F1")).is_err());
            rebound.assign(Fullscreen, key("F2"));
            rebound.can_assign(Fullscreen, &key("F1")).unwrap();
            rebound.assign(Fullscreen, key("F1"));
            assert!(rebound.get(Confirm).contains(&key("F2")));
            let mut fresh = Keymap::default();
            assert_eq!(saved(&fresh), fresh);
            fresh.assign(Fullscreen, key("F2"));
            f1.validate(&fresh).unwrap();
        }
    }

    #[test]
    fn keymaps_require_every_action() {
        let mut map = serde_json::to_value(Keymap::default()).unwrap();
        map["bindings"].as_array_mut().unwrap().pop();
        crate::check::unreadable::<Keymap>(&map);
    }

    crate::scenarios! {
        setup { let mut map = Keymap::default(); }

        keyboard_and_dpad_share_horizontal_slots_and_reject_combined_directions {
            use DirectionSource::{DPad, Keyboard};
            map.assign(MoveLeft, key("KeyJ"));
            map.assign(MoveRight, key("KeyL"));
            for (source, [left, right, up]) in [
                (Keyboard, ["ArrowLeft", "ArrowRight", "ArrowUp"].map(key)),
                (Keyboard, ["KeyJ", "KeyL", "KeyW"].map(key)),
                (DPad, ["DPadLeft", "DPadRight", "DPadUp"].map(pad)),
            ] {
                let binding = horizontal(&map, left.clone(), right);
                let direction = ArteDirection {
                    source,
                    slot: DirectionSlot::Horizontal,
                };
                let mixed = chord([pad("East"), up.clone(), left]);
                crate::observe!(format_args!("{source:?}");
                    binding.0 => [pad("East"),PhysicalInput::Direction(direction)];
                    binding.validate(&map).is_ok();
                    mixed.validate(&map).is_err();
                    !binding.matches(&[pad("East"),up].into(),&map);
                );
            }
        }

        neutral_artes_reject_unassigned_directions_including_remapped_movement {
            let neutral = chord([pad("East")]);
            map.assign(MoveRight, key("KeyJ"));
            assert!(neutral.matches_directions(&[pad("East")].into(), &map));
            for direction in [
                Axis(LeftRight),
                Axis(RightUp),
                key("ArrowRight"),
                key("KeyJ"),
                pad("DPadLeft"),
            ] {
                let held = [pad("East"), direction].into();
                assert!(neutral.matches(&held, &map));
                assert!(!neutral.matches_directions(&held, &map));
            }
        } => [neutral.matches_directions(&[pad("East"), key("F11")].into(), &map)];

        combat_controls_are_protected_but_contextual_inputs_are_available {
            for action in StandardAction::ALL {
                for input in map.get(action) {
                    let blocked = chord([input.clone()]).validate(&map).is_err();
                    assert_eq!(
                        blocked,
                        action.combat_action().is_some(),
                        "{action:?} {input:?}"
                    );
                }
            }
            let east = chord([pad("East")]);
            east.validate(&map).unwrap();
            map.assign(Confirm, pad("East"));
            assert!(east.validate(&map).unwrap_err().contains("Attack"));
            chord([pad("East"), Axis(LeftRight)])
                .validate(&map)
                .unwrap();
        }

        keymap_keeps_keyboard_and_controller_independent_and_roundtrips {
            map.assign(Confirm, key("KeyJ"));
            assert!(map.get(Confirm).contains(&pad("South")));
            map.validate().unwrap();
        } => [saved(&map) => map];
    }

    crate::scenarios! {
        setup { let map = Keymap::default(); }

        arte_bindings_allow_only_one_direction_from_each_stick {
            let pair = |a, b| chord([pad("East"), Axis(a), Axis(b)]);
            for (x, y) in [
                (LeftLeft, LeftUp),
                (LeftHorizontal, LeftDown),
                (RightRight, RightDown),
                (RightHorizontal, RightUp),
            ] {
                let binding = pair(x, y);
                binding.validate_shape().unwrap();
                let error = binding.validate(&map).unwrap_err();
                assert!(error.contains("one direction"), "{binding:?}: {error}");
            }
            pair(LeftHorizontal, RightUp).validate(&map).unwrap();
        }

        horizontal_artes_share_both_signs_but_keep_sticks_and_vertical_slots_separate {
            let pair = |axis| chord([pad("East"), Axis(axis)]);
            for ([left, right, both], unmatched) in [
                (
                    [LeftLeft, LeftRight, LeftHorizontal],
                    [RightLeft, LeftUp, LeftDown],
                ),
                (
                    [RightLeft, RightRight, RightHorizontal],
                    [LeftLeft, RightUp, RightDown],
                ),
            ] {
                let binding = horizontal(&map, Axis(left), Axis(right));
                for axis in unmatched {
                    assert!(!binding.matches(&[pad("East"), Axis(axis)].into(), &map));
                }
                let signed = saved(&pair(left));
                crate::observe!(format_args!("{both:?}");
                    binding => pair(both).normalized(&map);
                    signed.matches(&[pad("East"),Axis(right)].into(),&map);
                    signed.normalized(&map).label() => binding.label();
                    saved(&binding) => binding;
                );
            }
        }

        invalid_combos_explain_why_they_cannot_work {
            crate::check::cases! { |binding:InputChord| binding.validate(&map);
                chord([]) => ["Press a key"];
                chord([key("KeyA"),key("KeyA")]) => ["repeat"];
                chord([key("ShiftLeft"),key("Tab")]) => ["overlay"];
                chord([Axis(LeftLeft),Axis(LeftRight)]) => ["opposite"];
            }
        }
    }
}
