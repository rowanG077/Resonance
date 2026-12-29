//! Gameplay queries and transactions for the field and battle Tech editors.
//! Slots refer to the current roster. Arte handles refer to the menu catalogue.
use super::{read::Read, *};
use crate::menu::techniques::{ArteRow, Cast, Edit, EditResult, Page as TechPage, Recording};
use resonance_content::arte::{TechniqueTarget, document::Key as ArteKey};
use resonance_events::party::TechniqueShortcut;

const ROSTER: Type = record! {
    "game::tech::Roster",
    members, member, formation, mode, shortcut_count, count,
};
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
const ARTE: Type = record! {
    "game::tech::Arte",
    id, learned: Bool, can_forget: Bool, cast: CAST, rank, disabled: Bool, ready: Bool, available: Bool, target: TARGET,
};
const ASSIGNMENT: Type = record!("game::tech::Assignment", member, arte, row);
const DETAILS: Type = record!("game::tech::Details", element, cost, uses, doll: Bool);
const ARTE_TEXT: Type = record!("game::tech::ArteText", name: TEXT, description: TEXT);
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
    page.member_index(slot as usize)
        .map_err(|error| error.to_string())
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

fn shortcut(h: &mut Host<'_>, args: &[i32]) -> Reply {
    let page = update(h)?;
    let owner = args[0] as usize;
    let index = member(page, args[0])?;
    let slot = args[1] as usize;
    if slot >= page.shortcut_count(owner) {
        return scalar(false);
    }
    // Zero denotes a missing arte. Only an explicit -1 can clear a slot.
    let selected = if args[3] == -1 {
        if page.party.members[index].shortcut_ref(slot).is_none() {
            return scalar(false);
        }
        None
    } else {
        let caster = member(page, args[2])?;
        if (slot < 4 && caster != index) || (slot >= 4 && args[2] >= 4) {
            return scalar(false);
        }
        let Some(row) = page
            .active_arte(caster, args[3])
            .filter(|row| page.available(caster, row.id))
        else {
            return scalar(false);
        };
        Some(TechniqueShortcut {
            character: page.party.members[caster].character.clone(),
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

fn cast(h: &mut Host<'_>, args: &[i32]) -> Reply {
    let page = update(h)?;
    let member = member(page, args[0])?;
    let Some(row) = page.active_arte(member, args[1]) else {
        return scalar(ServiceCue::Error.raw());
    };
    let target = match page.cast(member, &row) {
        Cast::Ally | Cast::Party if (args[2] as usize) < page.party_count() => {
            Some(args[2] as usize)
        }
        Cast::Immediate if args[2] == -1 => None,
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
            .map_err(|error| error.to_string())?,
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
    tech::arte_text(arte) -> ARTE_TEXT => |h, a, t| {
        let id = u16::try_from(a[0]).map_err(|_| "invalid arte UI handle")?;
        let text = h.text_data()?.arte_ui_text(id).map_err(|e| e.to_string())?;
        Ok(NativeResult::Values(vec![t.insert(&text.name)?, t.insert(&text.description)?]))
    };
    tech::roster(position) -> ROSTER => |h, a| {
        let (page, cache) = h.tech()?;
        let slot = a[0] as usize;
        let index = member(page, a[0])?;
        // Battle actor order may differ from field formation order.
        let id = &page.party.members[index].character;
        let formation = page.party.formation.iter().position(|key| key == id)
            .ok_or("missing Tech portrait")?;
        Ok(NativeResult::Values(vec![
            page.party_count() as i32, index as i32, formation as i32,
            page.control_mode_at(slot).into(), page.shortcut_count(slot) as i32,
            rows(page, index, cache).len() as i32,
        ]))
    };
    tech::arte(position, row) -> ARTE => |h, a| {
        let (page, cache) = h.tech()?;
        let index = member(page, a[0])?;
        let Some(&id) = rows(page, index, cache).get(a[1] as usize) else {
            // Missing rows carry handle zero and Cast::Unavailable.
            return Ok(NativeResult::Values(vec![0; ARTE.slots()]));
        };
        let key = arte_key(page, id.into())?;
        let row = ArteRow { id, key, tech: &page.data.techniques[key] };
        let actor = &page.party.members[index];
        Ok(NativeResult::Values(vec![
            id.into(), actor.active_arte(key).into(), (!page.battle() && actor.can_forget_technique(key, row.tech)).into(),
            page.cast(index, &row) as i32, row.tech.rank.into(),
            actor.disabled_techniques.contains(key).into(), page.ready(index, id).into(),
            page.available(index, id).into(), row.tech.target as i32,
        ]))
    };
    tech::binding(owner, caster, arte) -> BINDING => |h, a| {
        let page = h.roster()?;
        let id = a[2].try_into().map_err(|_| "invalid binding arte")?;
        if id == 0 {
            return scalar(Binding::Empty as i32);
        }
        let chord = page.recorded_chord(a[0] as usize, a[1] as usize, id)
            .map_err(|error| error.to_string())?;
        let owner = &page.party.members[member(page, a[0])?];
        let map = &page.party.settings.preferences.keymap;
        scalar(match chord {
            None => Binding::Empty,
            Some(c) if c.validate(map).is_ok() && owner.recording_for_chord(c, map).is_ok() => Binding::Valid,
            Some(_) => Binding::Conflict,
        } as i32)
    };
    tech::assignment(owner, slot) -> ASSIGNMENT => |h, a| {
        let (page, cache) = h.tech()?;
        let index = member(page, a[0])?;
        let Some((caster, key)) = page.party.members[index].shortcut_ref(a[1] as usize) else {
            return Ok(NativeResult::Values(vec![-1, 0, -1]));
        };
        // An assist can belong to a party member outside the battle roster.
        let member = page.party.member_index(caster)?;
        let id = page.data.arte_ui_handle(key).map_err(|e| e.to_string())?;
        let row = rows(page, member, cache).iter().position(|&n| n == id);
        Ok(NativeResult::Values(vec![member as i32, id.into(), row.map_or(-1, |n| n as i32)]))
    };
    tech::details(member, arte) -> DETAILS => |h, a| {
        let page = h.roster()?;
        let index = a[0] as usize;
        let actor = page.party.members.get(index).ok_or("invalid Tech caster")?;
        let key = arte_key(page, a[1])?;
        let uses = actor.doll_progress.as_ref().map_or(&actor.technique_uses, |d| &d.uses);
        Ok(NativeResult::Values(vec![
            page.data.techniques[key].element.into(), page.arte_cost(index, key).map_or(-1, |n| n as i32),
            uses.get(key).copied().unwrap_or(0) as i32, actor.doll_progress.is_some().into(),
        ]))
    };
    tech::related(position, arte, row) -> I32 => |h, a| {
        let (page, cache) = h.tech()?;
        let rows = rows(page, member(page, a[0])?, cache);
        let key = arte_key(page, a[1])?;
        let mut related = page.data.techniques[key].alternatives.iter()
            .filter_map(|id| page.data.arte_ui_handle(id).ok()).filter(|id| rows.contains(id));
        scalar(related.nth(a[2] as usize).unwrap_or_default())
    };
    tech::recording() -> RECORDING => |h, _, t| {
        let page = h.roster()?;
        let values = match page.binding {
            Recording::Idle => [0, 0, 0],
            Recording::Capturing { .. } => [1, 0, 0],
            Recording::Recorded => [2, 0, 0],
            Recording::Conflict(pending) => [
                3,
                page.party.member_index(&pending.previous.character)? as i32,
                page.data.arte_ui_handle(&pending.previous.technique).map_err(|e| e.to_string())?.into(),
            ],
            Recording::Rejected(message) => [4, t.insert(message)?, 0],
        };
        Ok(NativeResult::Values(values.into()))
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
            h.menu.drafts_mut().arte_binding = Recording::Rejected(
                page.data
                    .label("tech_combo_learn")
                    .map_err(|e| e.to_string())?
                    .to_owned(),
            );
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
    tech::control(position, mode) -> Bool => |h, a| {
        let page = update(h)?;
        let slot = a[0] as usize;
        if slot >= page.party_count().min(4) || !(0..3).contains(&a[1]) {
            return Err("invalid Tech control mode".into());
        }
        commit(
            h,
            Edit::Control {
                slot,
                value: a[1] as u8,
            },
        )
    };
    tech::shortcut(owner, slot, caster, arte) -> Bool => |h, a| shortcut(h, a);
    tech::edit(caster, arte, operation: OP) -> Bool => |h, a| edit_arte(h, a[0], a[1], a[2], a[3]);
    tech::cast(caster, arte, target) -> I32 => |h, a| cast(h, a);
    tech::finish_binding(transfer: Bool) -> Bool => |h, a| {
        update(h)?;
        let binding = std::mem::take(&mut h.menu.drafts_mut().arte_binding);
        if a[0] == 0 {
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
            super::super::catalog::tests::controller("tech", "", "")?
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
        let catalog = super::super::catalog::tests::controller(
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
        let party = &mut menu.checkpoint.as_mut().unwrap().progress_mut().party;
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
        let party = &mut menu.checkpoint.as_mut().unwrap().progress_mut().party;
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
        let party = &mut menu.checkpoint.as_mut().unwrap().progress_mut().party;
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
