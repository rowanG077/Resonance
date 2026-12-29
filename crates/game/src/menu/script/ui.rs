//! A controller owns its UI data. Only the script knows the names or meanings
//! of these values. Cloning a frame keeps a stable snapshot for prediction,
//! interpolation and redraw, even while the next update is running.
use super::*;
use std::collections::BTreeMap;

// Only the compiler names a slot. Scope is part of the declaration,
// so a write cannot promote a visit variable into a session preference.
// Qualified names are shared on copy and exposed for debugger inspection.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(super) struct Slots(Arc<BTreeMap<Arc<str>, i32>>);

impl Slots {
    pub(super) fn read(&self, slot: &State) -> Option<i32> {
        self.0.get(slot.name.as_str()).copied()
    }

    pub(super) fn write(&mut self, name: &str, value: i32) {
        if self.0.get(name) != Some(&value) {
            let map = Arc::make_mut(&mut self.0);
            if let Some(cell) = map.get_mut(name) {
                *cell = value;
            } else {
                map.insert(Arc::from(name), value);
            }
        }
    }
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct UiState {
    pub(super) instance: Slots,
    visit: Slots,
    session: Slots,
    encounter: Slots,
}

impl UiState {
    fn slots(&self, scope: StateScope) -> &Slots {
        match scope {
            StateScope::Instance => &self.instance,
            StateScope::Visit => &self.visit,
            StateScope::Session => &self.session,
            StateScope::Encounter => &self.encounter,
            StateScope::Persistent => unreachable!("persistent state belongs to the save"),
        }
    }

    pub(super) fn read(&self, slot: &State) -> Option<i32> {
        self.slots(slot.scope).read(slot)
    }

    fn all(&self) -> [&Slots; 4] {
        [&self.instance, &self.visit, &self.session, &self.encounter]
    }
    pub fn is_empty(&self) -> bool {
        self.all().iter().all(|slots| slots.0.is_empty())
    }
    /// Fully qualified slots for diagnostics, replay and test automation.
    pub fn snapshot(&self) -> BTreeMap<&str, i32> {
        self.all()
            .into_iter()
            .flat_map(|slots| slots.0.iter())
            .map(|(name, &value)| (name.as_ref(), value))
            .collect()
    }
    pub(super) fn instance_value(&self, name: &str) -> Option<i32> {
        self.instance.0.get(name).copied()
    }
    pub fn value(&self, name: &str) -> Option<i32> {
        self.all()
            .into_iter()
            .find_map(|slots| slots.0.get(name).copied())
    }
    pub fn get(&self, name: &str, fallback: i32) -> i32 {
        self.value(name).unwrap_or(fallback)
    }

    // Test fixtures can seed individual scopes before starting a VM.
    pub fn set_instance(&mut self, name: &str, value: i32) {
        self.instance.write(name, value);
    }
    pub fn set(&mut self, name: &str, value: i32) {
        self.visit.write(name, value);
    }
    pub fn retain(&mut self, name: &str, value: i32) {
        self.session.write(name, value);
    }
    pub fn set_encounter(&mut self, name: &str, value: i32) {
        self.encounter.write(name, value);
    }

    pub(crate) fn retained_for_battle(&self) -> Self {
        Self {
            encounter: self.encounter.clone(),
            ..self.retained()
        }
    }
    pub fn retained(&self) -> Self {
        Self {
            session: self.session.clone(),
            ..Self::default()
        }
    }
    pub fn merge_retained(&mut self, other: &Self) {
        if self.session.0.is_empty() {
            self.session = other.session.clone();
        } else {
            for (key, &value) in other.session.0.iter() {
                self.session.write(key, value);
            }
        }
    }
}

impl Host<'_> {
    fn battle_menu(&self) -> bool {
        self.menu.in_battle() || self.menu.scripts.battle.is_some()
    }

    pub(super) fn store_slot(&mut self, slot: &State, value: i32) -> Result<(), String> {
        let name = &slot.name;
        if slot.scope == StateScope::Instance {
            self.locals.write(name, value);
            return Ok(());
        }
        if slot.scope == StateScope::Encounter && !self.battle_menu() {
            return Err("encounter state requires an active battle menu".into());
        }
        let state = &mut self.menu.ui;
        if state.read(slot).is_none() {
            let retained = state.session.0.len() + state.encounter.0.len();
            if state.visit.0.len() + retained >= 1024 {
                return Err("too many menu values".into());
            }
            if slot.scope != StateScope::Visit && retained >= 128 {
                return Err("too many remembered menu values".into());
            }
        }
        match slot.scope {
            StateScope::Visit => state.set(name, value),
            StateScope::Session => state.retain(name, value),
            StateScope::Encounter => state.set_encounter(name, value),
            _ => return Err("expected shared menu state".into()),
        }
        Ok(())
    }
}

const CAPABILITIES: Type =
    record!("game::ui::Capabilities", equip: Bool, tech: Bool, strategy: Bool, unison: Bool);

const CONTEXT: Type = record! {
    "game::ui::Context",
    tick, character, battle: Bool, notice: Bool, at_save_point: Bool,
    has_party: Bool, has_data: Bool, root_links, parent, links,
};

// The controller and the selected paint pass share the simulation context,
// including on surfaces with no player menu (title, vendors, battle strip).
pub(super) type ContextValues = [i32; CONTEXT.slots()];

impl Host<'_> {
    pub(super) fn context_values(&self) -> ContextValues {
        let menu = &self.menu;
        [
            menu.tick as i32,
            menu.character as i32,
            self.battle_menu().into(),
            menu.notice.is_some().into(),
            menu.at_save_point.into(),
            read::Read::party(self).is_ok().into(),
            menu.resources.is_some().into(),
            menu.main_entries().len() as i32,
            menu.main_parent_index().map_or(-1, |i| i as i32),
            self.catalog.links(self.key.as_str()).len() as i32,
        ]
    }
}

// A painter can outlive its controller. Keep the catalogue shared and
// capture only the enabled bits, including for a Main header under a child.
#[derive(Clone)]
pub(super) struct PaintContext {
    pub values: ContextValues,
    pub access: Option<Page>,
    catalog: Arc<Catalog>,
    current: Key,
    enabled: Arc<[bool]>,
    root_enabled: Arc<[bool]>,
}

impl Catalog {
    pub(super) fn links(&self, parent: &str) -> &[Key] {
        self.entries
            .get(parent)
            .map(Vec::as_slice)
            .unwrap_or_default()
    }

    pub(super) fn link_key(&self, parent: &str, index: i32) -> Result<&Key, String> {
        self.links(parent)
            .get(index as usize)
            .ok_or_else(|| "invalid menu entry".into())
    }

    pub(super) fn link_info(
        &self,
        parent: &str,
        index: i32,
        texts: &mut symphonia_script::stdlib::TextStore,
        enabled: impl FnOnce(&Key) -> bool,
    ) -> Reply {
        let key = self.link_key(parent, index)?;
        let entry = &self.screens[key].entries[parent];
        let (label, translated) = self.label(entry);
        Ok(NativeResult::TypedValues(vec![
            resonance_events::ResourceLibrary::asset(key),
            NativeValue::Scalar(enabled(key).into()),
            NativeValue::Scalar(entry.pick_character.into()),
            NativeValue::Scalar(entry.overlay.into()),
            NativeValue::Scalar(texts.insert(label.to_owned())?),
            NativeValue::Scalar(translated.into()),
        ]))
    }
}

impl PaintContext {
    pub(super) fn capture(h: &Host<'_>) -> Self {
        let enabled = |parent: &str| -> Arc<[bool]> {
            h.catalog
                .links(parent)
                .iter()
                .map(|key| h.menu.link_enabled(key, parent == Page::Main.screen()))
                .collect()
        };
        let root_enabled = enabled(Page::Main.screen());
        Self {
            values: h.context_values(),
            access: h.access,
            catalog: h.catalog.clone(),
            current: h.key.clone(),
            enabled: if h.key.as_str() == Page::Main.screen() {
                root_enabled.clone()
            } else {
                enabled(h.key.as_str())
            },
            root_enabled,
        }
    }

    pub(super) fn link(
        &self,
        root: bool,
        index: i32,
        texts: &mut symphonia_script::stdlib::TextStore,
    ) -> Reply {
        let (parent, enabled) = if root {
            (Page::Main.screen(), &self.root_enabled)
        } else {
            (self.current.as_str(), &self.enabled)
        };
        self.catalog
            .link_info(parent, index, texts, |_| enabled[index as usize])
    }
}

menu_reads! {
    ui::context() -> CONTEXT => |h, _| Ok(NativeResult::Values(h.context().into()));
    ui::link(index) -> controls::LINK => |h, a, t| h.link(false, a[0], t);
    ui::root_link(index) -> controls::LINK => |h, a, t| h.link(true, a[0], t);
}

menu_api! {
    ui::dismiss() => |h, _| {
        h.require_writable()?;
        h.menu.notice = None;
        Ok(DONE)
    };
    ui::capabilities() -> CAPABILITIES => |h, _| {
        let services = [Service::Equip, Service::Tech, Service::Strategy, Service::Unison];
        Ok(NativeResult::Values(services.map(|s| h.service_available(s).into()).into()))
    };
    ui::select_character(position) => |h, a| {
        h.require_page(true)?;
        let index = a[0] as usize;
        if index >= h.live_party()?.formation.len() {
            return Err("unknown party member".into());
        }
        h.menu.character = index;
        Ok(DONE)
    };
    page::motion(foreground, background, settled: Bool) => |h, a| {
        h.frame.foreground = a[0].try_into().map_err(|_| "invalid foreground fade")?;
        h.frame.background = a[1].try_into().map_err(|_| "invalid background fade")?;
        h.frame.animating = a[2] == 0;
        Ok(DONE)
    };
    page::default_keymap(enabled: Bool) => |h, a| {
        h.frame.default_keymap = a[0] != 0;
        Ok(DONE)
    };
    page::defer_repeat() => |h, _| {
        h.require_update()?;
        h.menu.scripts.defer_repeat = true;
        Ok(DONE)
    };
    page::leave() => |h, _| {
        h.require_plain_screen()?;
        h.require_update()?;
        if matches!(h.access, Some(Page::Slots(_))) {
            h.menu.slot_consent = None;
        }
        // Automatic System destinations return through Main's opening slide.
        // A subview opened with navigation::show resumes its immediate caller.
        if matches!(h.access, Some(Page::Slots(_) | Page::Customize)) && !h.menu.scripts.has_waiter() {
            h.navigate(Transition::Home)?;
        } else {
            h.navigate(Transition::Leave)?;
        }
        Ok(DONE)
    };
}
