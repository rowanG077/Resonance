//! Gameplay queries and transactions for the field and battle Tech editors.
//! Slots refer to the current roster. Arte handles refer to the menu catalogue.
use super::{read::Read, *};
use crate::menu::techniques::{ArteRow, Cast, Edit, EditResult, Page as TechPage, Recording};
use resonance_content::arte::{TechniqueTarget, document::Key as ArteKey};
use resonance_events::party::TechniqueShortcut;

const CAST: Type = variants! {
    "game::tech::Cast",
    Cast, Unavailable, Ally, Party, Immediate,
};
const TARGET: Type = variants! {
    "game::tech::Target",
    TechniqueTarget, Unavailable, Enemy, Ally, SelfTarget,
};
menu_enum!(
    BINDING,
    "game::tech::Binding",
    Binding {
        Empty,
        Valid,
        Conflict
    }
);
const RECORDING: Type = variants!(
    "game::tech::Recording",
    Idle = 0,
    Capturing = 1,
    Recorded = 2,
    Conflict(I32, I32) = 3,
    Rejected(TEXT) = 4,
);

// A pass uses the same ordered handles for rows, shortcuts and related artes.
pub(super) type Cache = std::collections::BTreeMap<usize, Vec<u16>>;

fn rows<'a>(page: TechPage<'_>, index: usize, cache: &'a mut Cache) -> &'a [u16] {
    cache
        .entry(index)
        .or_insert_with(|| page.technique_rows(index).map(|row| row.id).collect())
}

fn arte_key(page: TechPage<'_>, id: i32) -> Result<&ArteKey, String> {
    page.data
        .arte_ui_key(id.try_into().map_err(|_| "invalid Tech arte")?)
        .ok_or_else(|| "invalid Tech arte".into())
}

impl Host<'_> {
    pub(super) fn require_tech(&self) -> Result<(), String> {
        self.require_service(Service::Tech)?;
        if self.menu.in_battle() != self.combat.is_some() {
            return Err("missing battle Tech context".into());
        }
        Ok(())
    }

    pub(super) fn tech_page(&mut self) -> Result<(TechPage<'_>, &mut Cache), String> {
        self.require_tech()?;
        Ok((self.menu.tech_page_for(self.combat), &mut self.cache.tech))
    }
}

fn update<'a>(h: &'a mut Host<'_>) -> Result<TechPage<'a>, String> {
    h.require_edit()?;
    if h.menu.needs_physical_capture() || h.menu.scripts.edit.is_some() {
        return Err("finish the current Tech transaction first".into());
    }
    h.roster()
}

fn member(page: TechPage<'_>, slot: i32) -> Result<usize, String> {
    page.member_index(slot as usize).script()
}

pub(super) fn stage_edit(h: &mut Host<'_>, edit: Edit) -> Result<Option<EditResult>, String> {
    let battle = h.menu.in_battle();
    if battle
        && (h.menu.scripts.edit.is_some()
            || matches!(edit, Edit::FieldForget { .. } | Edit::FieldCast { .. }))
    {
        return Err("invalid battle Tech transaction".into());
    }
    h.stage_service(match edit {
        Edit::Unison { .. } => Service::Unison,
        _ => Service::Tech,
    })?;
    let menu = &mut h.menu;
    let resources = menu.resources.as_ref().ok_or("missing Tech data")?.clone();
    let result = match edit
        .clone()
        .apply_to_party(menu.party_mut(), &resources.data)
    {
        Ok(result) => result,
        Err(error) => {
            if matches!(edit, Edit::TransferBinding(_)) {
                menu.drafts_mut().arte_binding = Recording::Rejected(error.to_string());
            } else {
                menu.notice = Some(error.to_string());
            }
            return Ok(None);
        }
    };
    // A battle tick accepts one edit. Its live effects wait for layout.
    if battle {
        menu.scripts.edit = Some(edit);
    }
    menu.party_changed |= result.changed;
    Ok(Some(result))
}

fn commit(h: &mut Host<'_>, edit: Edit) -> Reply {
    scalar(stage_edit(h, edit)?.is_some())
}

fn shortcut(h: &mut Host<'_>, owner: i32, slot: usize, caster: i32, arte: i32) -> Reply {
    let page = update(h)?;
    let index = member(page, owner)?;
    if slot >= page.shortcut_count(owner as usize) {
        return scalar(false);
    }
    // Zero denotes a missing arte. Only an explicit -1 can clear a slot.
    let selected = if arte == -1 {
        if page.party.members[index].shortcut_ref(slot).is_none() {
            return scalar(false);
        }
        None
    } else {
        let caster_index = member(page, caster)?;
        if (slot < 4 && caster_index != index) || (slot >= 4 && caster >= 4) {
            return scalar(false);
        }
        let Some(row) = page
            .active_arte(caster_index, arte)
            .filter(|row| page.available(caster_index, row.id))
        else {
            return scalar(false);
        };
        Some(TechniqueShortcut {
            character: page.party.members[caster_index].character.clone(),
            technique: row.key.clone(),
        })
    };
    commit(
        h,
        Edit::Shortcut {
            member: index,
            slot,
            selected,
        },
    )
}

fn cast(h: &mut Host<'_>, caster: i32, arte: i32, target: i32) -> Reply {
    let page = update(h)?;
    let member = member(page, caster)?;
    let Some(row) = page.active_arte(member, arte) else {
        return scalar(ServiceCue::Error.raw());
    };
    let target = match page.cast(member, &row) {
        Cast::Ally | Cast::Party if (target as usize) < page.party_count() => Some(target as usize),
        Cast::Immediate if target == -1 => None,
        _ => return scalar(ServiceCue::Error.raw()),
    };
    let technique = row.key.clone();
    if page.battle() {
        // The battle owns admission and closing. A rejected queue leaves the
        // script running with the same target so the player can try again.
        h.stage_service(Service::Tech)?;
        h.menu.scripts.edit = Some(Edit::BattleCast {
            member,
            technique,
            target,
        });
        return scalar(ServiceCue::Confirm.raw());
    }
    let edit = Edit::FieldCast {
        member,
        technique,
        target: page
            .member_index(target.ok_or("missing field target")?)
            .script()?,
        at_save_point: page.at_save_point(),
    };
    scalar(
        stage_edit(h, edit)?
            .and_then(|r| r.cue)
            .unwrap_or(ServiceCue::Error)
            .raw(),
    )
}

menu_reads! {
    tech::arte_text(arte) => |h, t| {
        let id = u16::try_from(arte).map_err(|_| "invalid arte UI handle")?;
        let text = h.text_data()?.arte_ui_text(id).script()?;
    } -> ArteText {
        name: TEXT = t.insert(&text.name)?,
        description: TEXT = t.insert(&text.description)?,
    };
    tech::roster(position) => |h| {
        let (page, cache) = h.tech()?;
        let slot = position as usize;
        let index = member(page, position)?;
        // Battle actor order may differ from field formation order.
        let id = &page.party.members[index].character;
        let formation = page.party.formation.iter().position(|key| key == id)
            .ok_or("missing Tech portrait")?;
    } -> Roster {
        members = page.party_count() as i32,
        member = index as i32, formation = formation as i32,
        mode = page.control_mode_at(slot),
        shortcut_count = page.shortcut_count(slot) as i32,
        count = rows(page, index, cache).len() as i32,
    };
    tech::arte(position, row: usize) => |h| {
        let (page, cache) = h.tech()?;
        let index = member(page, position)?;
        let Some(&id) = rows(page, index, cache).get(row) else {
            // Missing rows carry handle zero and Cast::Unavailable.
            return values(Arte::default());
        };
        let key = arte_key(page, id.into())?;
        let row = ArteRow { id, key, tech: &page.data.techniques[key] };
        let actor = &page.party.members[index];
    } -> Arte {
        id, learned: Bool = actor.active_arte(key),
        can_forget: Bool = !page.battle() && actor.can_forget_technique(key, row.tech),
        cast: CAST = page.cast(index, &row) as i32, rank = row.tech.rank,
        disabled: Bool = actor.disabled_techniques.contains(key),
        ready: Bool = page.ready(index, id),
        available: Bool = page.available(index, id),
        target: TARGET = row.tech.target as i32,
    };
    tech::binding(owner, caster: usize, arte) -> BINDING => |h| {
        let page = h.roster()?;
        let id = arte.try_into().map_err(|_| "invalid binding arte")?;
        if id == 0 {
            return scalar(Binding::Empty as i32);
        }
        let chord = page.recorded_chord(owner as usize, caster, id).script()?;
        let owner = &page.party.members[member(page, owner)?];
        let map = &page.party.settings.preferences.keymap;
        scalar(match chord {
            None => Binding::Empty,
            Some(c) if c.validate(map).is_ok() && owner.recording_for_chord(c, map).is_ok() => Binding::Valid,
            Some(_) => Binding::Conflict,
        } as i32)
    };
    tech::assignment(owner, slot: usize) => |h| {
        let (page, cache) = h.tech()?;
        let index = member(page, owner)?;
        let Some((caster, key)) = page.party.members[index].shortcut_ref(slot) else {
            let missing: Assignment = [-1, 0, -1];
            return values(missing);
        };
        // An assist can belong to a party member outside the battle roster.
        let member = page.party.member_index(caster)?;
        let id = page.data.arte_ui_handle(key).script()?;
        let row = rows(page, member, cache).iter().position(|&n| n == id);
    } -> Assignment {
        member = member as i32, arte = id,
        row = row.map_or(-1, |n| n as i32),
    };
    tech::details(member: usize, arte) => |h| {
        let page = h.roster()?;
        let actor = page.party.members.get(member).ok_or("invalid Tech caster")?;
        let key = arte_key(page, arte)?;
        let uses = actor.doll_progress.as_ref().map_or(&actor.technique_uses, |d| &d.uses);
    } -> Details {
        element = page.data.techniques[key].element,
        cost = page.arte_cost(member, key).map_or(-1, |n| n as i32),
        uses = uses.get(key).copied().unwrap_or(0) as i32,
        doll: Bool = actor.doll_progress.is_some(),
    };
    tech::related(position, arte, row: usize) -> I32 => |h| {
        let (page, cache) = h.tech()?;
        let rows = rows(page, member(page, position)?, cache);
        let key = arte_key(page, arte)?;
        let mut related = page.data.techniques[key].alternatives.iter()
            .filter_map(|id| page.data.arte_ui_handle(id).ok()).filter(|id| rows.contains(id));
        scalar(related.nth(row).unwrap_or_default())
    };
    tech::recording() -> RECORDING => |h, t| {
        let page = h.roster()?;
        let recording = match page.binding {
            Recording::Idle => [0, 0, 0],
            Recording::Capturing { .. } => [1, 0, 0],
            Recording::Recorded => [2, 0, 0],
            Recording::Conflict(pending) => [
                3,
                page.party.member_index(&pending.previous.character)? as i32,
                page.data.arte_ui_handle(&pending.previous.technique).script()?.into(),
            ],
            Recording::Rejected(message) => [4, t.insert(message)?, 0],
        };
        values(recording)
    };
}

const OP: Type = variants!(
    "game::tech::Operation",
    ToggleAi = 0,
    Forget = 1,
    Record(I32) = 2,
    ClearBinding(I32) = 3,
);

// The position selects the caster. Only binding operations carry a second
// position for the controller whose loadout is being edited.
fn edit_arte(h: &mut Host<'_>, position: i32, id: i32, op: i32, owner: i32) -> Reply {
    let opener = h.action;
    let page = update(h)?;
    let caster = member(page, position)?;
    let actor = &page.party.members[caster];
    if op == 2 && matches!(page.binding, Recording::Conflict(_)) {
        return Err("finish the pending arte binding first".into());
    }
    let Some(row) = page
        .active_arte(caster, id)
        .filter(|row| op != 2 || page.available(caster, row.id))
    else {
        if op == 2 {
            h.menu.drafts_mut().arte_binding =
                Recording::Rejected(page.data.label("tech_combo_learn").script()?.to_owned());
        }
        return scalar(false);
    };
    let technique = row.key.clone();
    let edit = match op {
        0 if page.available(caster, row.id) => Edit::Enabled {
            member: caster,
            enabled: actor.disabled_techniques.contains(row.key),
            technique,
        },
        1 if !page.battle() => {
            let edit = Edit::FieldForget {
                member: caster,
                technique,
            };
            return scalar(stage_edit(h, edit)?.is_some_and(|r| r.changed));
        }
        2 | 3 => {
            let owner = member(page, owner)?;
            let target = TechniqueShortcut {
                character: actor.character.clone(),
                technique,
            };
            if op == 2 {
                h.menu.drafts_mut().arte_binding =
                    Recording::start(page.party, owner, target, opener);
                return scalar(true);
            }
            if page.party.members[owner]
                .recorded_binding(&target.character, &target.technique)
                .is_none()
            {
                return scalar(false);
            }
            Edit::RemoveBinding { owner, target }
        }
        _ => return scalar(false),
    };
    commit(h, edit)
}

menu_api! {
    tech::control(position: usize, mode) -> Bool => |h| {
        let page = update(h)?;
        if position >= page.party_count().min(4) || !(0..3).contains(&mode) {
            return Err("invalid Tech control mode".into());
        }
        commit(
            h,
            Edit::Control {
                slot: position,
                value: mode as u8,
            },
        )
    };
    tech::shortcut(owner, slot: usize, caster, arte) -> Bool => |h| { shortcut(h, owner, slot, caster, arte) };
    tech::edit(caster, arte, operation: [OP]) -> Bool => |h| { edit_arte(h, caster, arte, operation[0], operation[1]) };
    tech::cast(caster, arte, target) -> I32 => |h| { cast(h, caster, arte, target) };
    tech::finish_binding(transfer: Bool) -> Bool => |h| {
        update(h)?;
        let binding = std::mem::take(&mut h.menu.drafts_mut().arte_binding);
        if !transfer {
            return scalar(true);
        }
        let Recording::Conflict(pending) = binding else {
            return Err("no pending arte binding transfer".into());
        };
        commit(h, Edit::TransferBinding(pending))
    };
}
#[cfg(test)]
mod tests {
    mod stock {
        use crate as resonance_game;
        include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/common/tech.rs"));
    }
    use super::*;
    use crate::menu_fixture::{arte, fixture};
    use resonance_content::menu_data::TechniqueUse;
    use resonance_events::input::Button::{
        self, Accept, Cancel, Down, NextPage, Right, Ring, Start,
    };
    use stock::{Focus, TestTech};

    impl Catalog {
        pub(crate) fn arte_bindings_demo() -> anyhow::Result<Self> {
            Self::stock_overlay(&[
                (
                    "scripts/menu/tech.sym",
                    include_str!("../../../../../mods/arte-bindings/scripts/menu/tech.sym"),
                ),
                (
                    "scripts/menu/paint/tech.sym",
                    include_str!("../../../../../mods/arte-bindings/scripts/menu/paint/tech.sym"),
                ),
            ])
        }
    }

    fn scripted_page(bindings: bool) -> anyhow::Result<Menu> {
        let catalog = if bindings {
            Catalog::arte_bindings_demo()?
        } else {
            test_controller("tech", "", "")?
        };
        page_with(catalog)
    }

    fn page_with(mut catalog: Catalog) -> anyhow::Result<Menu> {
        let (session, mut data, mut party) = fixture();
        catalog.library = session.namespace.clone();
        party.settings.battle_controls = [0, 2, 2, 1];
        party.members[1].hp = 0;
        party.members[5].hp = 10;
        for tech in data.techniques.values_mut() {
            tech.field_use = Some(TechniqueUse::Recover {
                hp: 30,
                party: false,
            });
            tech.tp = 2;
            tech.alternatives = vec![arte(12)];
        }
        let mut menu = field_menu(Page::Tech, (session, data, party), Some(Arc::new(catalog)));
        assert!(menu.open_techniques());
        menu.prime_page()?;
        assert!(
            menu.script_frame()
                .is_some_and(|frame| frame.paint.is_some())
        );
        Ok(menu)
    }

    fn trace(mut menu: Menu, buttons: &[Button]) -> anyhow::Result<Menu> {
        for &button in buttons {
            menu.step(press(button));
            if let Some(error) = menu.take_failure() {
                return Err(error.context(format!("Tech input {button:?}")));
            }
            assert_eq!(menu.notice, None, "{button:?}");
            assert_eq!(
                menu.ui.value("menu::tech_state::character"),
                (menu.page() == Page::Tech).then_some(menu.character as i32),
                "{button:?}"
            );
        }
        Ok(menu)
    }

    #[test]
    fn transactions_validate_owners_casters_handles_and_targets() -> anyhow::Result<()> {
        let catalog = test_controller(
            "tech",
            "update(ui::action());",
            r#"
                let id = tech::arte(0, 0).id;
                if tech::shortcut(0, 6, 0, id)
                    || tech::shortcut(0, 0, 1, id)
                    || tech::shortcut(0, 4, 4, id)
                    || tech::shortcut(0, 0, 0, tech::arte(0, 12).id)
                    || tech::shortcut(7, 0, 7, id)
                    || tech::edit(0, 0, tech::Operation::ToggleAi)
                    || tech::edit(0, 65537, tech::Operation::ToggleAi)
                    || tech::edit(0, - 1, tech::Operation::ToggleAi)
                    || tech::edit(0, - 1, tech::Operation::Forget)
                    || tech::cast(0, id, 8) != Error {
                    ui::cue(Error);
                } else {
                    ui::cue(Confirm);
                }
            "#,
        )?;
        let mut menu = page_with(catalog)?;
        let before = serde_json::to_value(menu.party())?;
        assert_eq!(menu.step(press(Accept)), Some(ServiceCue::Confirm.raw()));
        assert_eq!(serde_json::to_value(menu.party())?, before);
        assert!(!menu.party_changed);
        let prompt = trace(scripted_page(false)?, &[Accept, Ring, NextPage])?;
        assert_eq!(prompt.tech_focus(), Focus::Forget);
        assert_eq!(prompt.ui.get("menu::tech_state::yes", -1), 0);
        assert_eq!(prompt.character, 0);
        Ok(())
    }

    #[test]
    fn field_cast_from_an_assist_list_uses_the_caster_then_returns_to_the_owner()
    -> anyhow::Result<()> {
        let mut menu = scripted_page(false)?;
        let party = menu.party_mut();
        party.settings.battle_controls[1] = 1;
        party.members[0].hp = 10;
        party.members[1].hp = 100;
        party.members[1].ailments.curse = true;
        let mut menu = trace(menu, &[Down, Down, Down, Down, Accept, Right, Accept])?;
        assert_eq!(
            (
                menu.tech_focus(),
                menu.ui.get("menu::tech_state::assist", -1)
            ),
            (Focus::AssistList, 1)
        );
        assert_eq!(
            menu.step(press(Button::Menu)),
            Some(ServiceCue::Error.raw())
        );
        assert_eq!(menu.tech_focus(), Focus::AssistList);
        let party = menu.party_mut();
        party.members[1].ailments.curse = false;
        let before = [party.members[0].tp, party.members[1].tp];
        let expected = menu.selected_technique().unwrap();
        assert_eq!(expected.character, menu.party().members[1].character);
        assert_eq!(
            menu.step(press(Button::Menu)),
            Some(ServiceCue::Confirm.raw())
        );
        assert_eq!(menu.tech_focus(), Focus::Target);
        menu.step(press(Accept));
        assert!(menu.party_changed);
        let members = &menu.party().members;
        assert!(members[0].hp > 10);
        assert_eq!(members[0].tp, before[0]);
        assert_eq!(members[1].tp, before[1] - 2);
        let menu = trace(menu, &[Cancel, Accept])?;
        assert_eq!(
            (
                menu.tech_focus(),
                menu.ui.get("menu::tech_state::character", -1)
            ),
            (Focus::Shortcuts, 0)
        );
        assert_eq!(menu.party().members[0].shortcut(4), Some(expected));
        Ok(())
    }

    #[test]
    fn menu_alone_cancels_recording_but_still_works_in_combos() -> anyhow::Result<()> {
        use resonance_content::input::PhysicalInput::{Button, Key};
        let abort = Button("North".into());
        let combo = [abort.clone(), Button("East".into())].into();
        let mut menu = scripted_page(true)?;
        for held in [&combo, &[Key("Tab".into())].into(), &[abort].into()] {
            menu = trace(menu, &[Accept])?;
            assert!(menu.capture_physical(&Default::default()));
            assert!(menu.capture_physical(held));
            assert!(menu.capture_physical(&Default::default()));
            assert_eq!(menu.step(Default::default()), None);
            assert!(!menu.needs_physical_capture());
            assert_eq!(menu.tech_focus(), Focus::List);
            let binding = menu.party().members[0].recorded_bindings().next().unwrap();
            assert!(binding.chord.0.iter().eq(&combo));
        }
        Ok(())
    }

    #[test]
    fn recorded_chord_replacement_can_be_declined_or_transferred() -> anyhow::Result<()> {
        use resonance_content::input::PhysicalInput;
        let record = |menu: &mut super::Menu| {
            assert!(menu.capture_physical(&Default::default()));
            assert!(menu.capture_physical(&[PhysicalInput::Button("Other(9)".into())].into()));
            assert!(menu.capture_physical(&Default::default()));
            assert_eq!(menu.step(Default::default()), None);
        };
        // The same arte can occupy several logical slots as well as a
        // recorded chord. Transferring that chord must leave both slots alone.
        let mut menu = scripted_page(true)?;
        let selected = menu.selected_technique().unwrap().technique;
        let slots = [Some(selected.clone()), Some(selected), None, None];
        let party = menu.party_mut();
        for owner in &mut party.members[..2] {
            owner.set_active_shortcuts(slots.clone());
        }
        let mut menu = trace(menu, &[Accept])?;
        assert_eq!(menu.step(press(NextPage)), None);
        assert_eq!(menu.character, 0);
        record(&mut menu);
        assert_eq!(menu.ui.get("menu::tech_state::message", 0), 1);
        assert_eq!(menu.party().members[0].recorded_bindings().count(), 1);
        assert_eq!(menu.party().members[0].active_shortcuts(), slots);
        let mut menu = trace(menu, &[NextPage, Accept])?;
        record(&mut menu);
        // The second controller may reuse the button. Only moving it between
        // two commands on this controller requires confirmation.
        assert_eq!(menu.ui.get("menu::tech_state::message", 0), 1);
        let first = menu.selected_technique().unwrap();
        let mut menu = trace(menu, &[Down, Accept])?;
        let second = menu.selected_technique().unwrap();
        record(&mut menu);
        assert_eq!(
            (menu.tech_focus(), menu.ui.get("menu::tech_state::yes", -1)),
            (Focus::ReplaceBinding, 0)
        );
        let declined = trace(menu.clone(), &[Accept])?;
        let chord = &declined.party().members[0]
            .recorded_bindings()
            .next()
            .unwrap()
            .chord;
        assert_eq!(
            declined.party().arte_binding_target(1, chord).as_ref(),
            Some(&first)
        );
        // A stale confirmation still goes through the recorder's error prompt.
        let mut stale = menu.clone();
        assert!(
            stale.party_mut().members[1]
                .remove_recorded_binding(&first.character, &first.technique)
        );
        let stale = trace(stale, &[Down, Accept])?;
        assert_eq!(stale.tech_focus(), Focus::BindingError);
        assert!(matches!(
            stale.drafts().arte_binding,
            Recording::Rejected(_)
        ));
        assert_eq!(stale.party().members[1].recorded_bindings().count(), 0);
        let transferred = trace(menu, &[Down, Accept])?;
        assert_eq!(
            transferred.party().arte_binding_target(1, chord),
            Some(second)
        );
        let cleared = trace(transferred, &[Start])?;
        assert_eq!(cleared.ui.get("menu::tech_state::message", 0), 2);
        assert!(cleared.party().arte_binding_target(0, chord).is_some());
        let cleared = trace(cleared, &[Button::PreviousPage, Start])?;
        for owner in &cleared.party().members[..2] {
            assert_eq!(owner.recorded_bindings().count(), 0);
            assert_eq!(owner.active_shortcuts(), slots);
            assert_eq!(owner.arte_bindings.len(), 2);
        }
        Ok(())
    }
}
