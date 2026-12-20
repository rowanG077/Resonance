//! Gameplay queries and transactions for the field and battle Tech editors.
//! Slots refer to the current roster. Arte handles refer to the menu catalogue.
use super::{read::Read, *};
use crate::menu::techniques::{Cast, Edit, Recording, Roster};
use resonance_content::arte::{TechniqueTarget, document::Key as ArteKey};
use resonance_content::menu_data::MenuData;
use resonance_events::party::{Party, TechniqueShortcut};

const CAST: Type = variants! {
    "game::tech::Cast",
    Cast, Unavailable, Ally, Party, Immediate,
};
const TARGET: Type = variants! {
    "game::tech::Target",
    TechniqueTarget, Unavailable, Enemy, Ally, SelfTarget,
};
menu_enum! { BINDING = tech::Binding as Binding { Empty, Valid, Conflict } }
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

fn rows<'a>(page: Roster<'_>, index: usize, cache: &'a mut Cache) -> &'a [u16] {
    cache
        .entry(index)
        .or_insert_with(|| page.technique_rows(index).map(|row| row.id).collect())
}

fn arte_key(page: Roster<'_>, id: i32) -> Reply<&ArteKey> {
    page.data()
        .arte_ui_key(id.try_into().map_err(|_| "invalid Tech arte")?)
        .ok_or_else(|| "invalid Tech arte".into())
}

fn update<'a>(h: &'a mut Host<'_>) -> Reply<Roster<'a>> {
    h.editing()?;
    reject!(
        h.menu.needs_physical_capture() || h.effects.edit.is_some(),
        "finish the current Tech transaction first"
    );
    h.roster(Service::Tech)
}

fn member(page: Roster<'_>, slot: i32) -> Reply<usize> {
    page.member_index(slot as usize).script()
}

/// A failed gameplay action dismisses no screen. Only a successful change
/// can submit a corresponding effect to the still-paused encounter.
pub(super) fn stage_edit(
    h: &mut Host<'_>,
    effect: Edit,
    edit: impl FnOnce(&mut Party, &MenuData) -> Reply<bool>,
) -> Reply<Option<bool>> {
    reject!(h.effects.edit.is_some(), "invalid battle Tech transaction");
    let service = match effect {
        Edit::Unison { .. } => Service::Unison,
        _ => Service::Tech,
    };
    let menu = h.stage_service(service)?;
    match menu.edit_party(|party, session| edit(party, &session.rules)) {
        Ok(changed) => {
            if menu.in_battle() {
                h.effects.edit = Some(effect);
            }
            Ok(Some(changed))
        }
        Err(message) => {
            menu.notice = Some(message);
            Ok(None)
        }
    }
}

menu_reads! {
    tech::arte_text(arte) => |h, t| {
        let id = u16::try_from(arte).map_err(|_| "invalid arte UI handle")?;
        let text = h.text_data()?.arte_ui_text(id).script()?;
    } -> ArteText {
        name: TEXT = t.insert(&text.name)?,
        description: TEXT = t.insert(&text.description)?,
    };
    tech::roster(position) => |(page, cache) = tech()| {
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
    tech::arte(position, row: usize) => |(page, cache) = tech()| {
        let index = member(page, position)?;
        let Some(&id) = rows(page, index, cache).get(row) else {
            // Missing rows carry handle zero and Cast::Unavailable.
            return values(Arte::default());
        };
        let key = arte_key(page, id.into())?;
        let tech = &page.data().techniques[key];
        let actor = &page.party.members[index];
        let status = page.availability(actor, key);
    } -> Arte {
        id, learned: Bool = status.learned,
        can_forget: Bool = !page.battle() && actor.can_forget_technique(key, tech),
        cast: CAST = status.cast as i32, rank = tech.menu.rank,
        disabled: Bool = actor.disabled_techniques.contains(key),
        ready: Bool = status.ready,
        available: Bool = status.available,
        target: TARGET = tech.rules.capabilities.target as i32,
    };
    tech::binding(owner, caster: usize, arte) -> BINDING => |page = roster(Service::Tech)| {
        let id = arte.try_into().map_err(|_| "invalid binding arte")?;
        if id == 0 {
            return scalar(Binding::Empty as i32);
        }
        let chord = page.recorded_chord(owner as usize, caster, id).script()?;
        let owner = &page.party.members[member(page, owner)?];
        let map = &page.party.settings.preferences.keymap;
        (match chord {
            None => Binding::Empty,
            Some(c) if c.validate(map).is_ok() && owner.recording_for_chord(c, map).is_ok() => Binding::Valid,
            Some(_) => Binding::Conflict,
        }) as i32
    };
    tech::assignment(owner, slot: usize) => |(page, cache) = tech()| {
        let index = member(page, owner)?;
        let Some((caster, key)) = page.party.members[index].shortcut_ref(slot) else {
            let missing: Assignment = [-1, 0, -1];
            return values(missing);
        };
        // An assist can belong to a party member outside the battle roster.
        let member = page.party.member_index(caster)?;
        let id = page.data().arte_ui_handle(key).script()?;
        let row = rows(page, member, cache).iter().position(|&n| n == id);
    } -> Assignment {
        member = member as i32, arte = id,
        row = row.map_or(-1, |n| n as i32),
    };
    tech::details(member: usize, arte) => |page = roster(Service::Tech)| {
        let actor = page.party.members.get(member).ok_or("invalid Tech caster")?;
        let key = arte_key(page, arte)?;
        let uses = &actor.active_training().technique_uses;
    } -> Details {
        element = page.data().techniques[key].rules.element_index(),
        cost = page.arte_cost(member, key).map_or(-1, |n| n as i32),
        uses = uses.get(key).copied().unwrap_or(0) as i32,
        doll: Bool = actor.doll.is_some(),
    };
    tech::related(position, arte, row: usize) -> I32 => |(page, cache) = tech()| {
        let rows = rows(page, member(page, position)?, cache);
        let key = arte_key(page, arte)?;
        let mut related = page.data().techniques[key].menu.forget_with.iter()
            .filter_map(|id| page.data().arte_ui_handle(id).ok()).filter(|id| rows.contains(id));
        related.nth(row).unwrap_or_default()
    };
    tech::recording() -> RECORDING => |page = roster(Service::Tech), t| {
        let recording = match page.binding() {
            Recording::Idle => [0, 0, 0],
            Recording::Capturing { .. } => [1, 0, 0],
            Recording::Recorded => [2, 0, 0],
            Recording::Conflict(pending) => [
                3,
                page.party.member_index(&pending.previous.character)? as i32,
                page.data().arte_ui_handle(&pending.previous.technique).script()?.into(),
            ],
            Recording::Rejected(message) => [4, t.insert(message)?, 0],
        };
        recording
    };
}

const OP: Type = variants!(
    "game::tech::Operation",
    ToggleAi = 0,
    Forget = 1,
    Record(I32) = 2,
    ClearBinding(I32) = 3,
);

menu_api! {
    tech::control(position: usize, mode) -> Bool => |h| {
        let page = update(h)?;
        reject!(position >= page.party_count().min(4) || !(0..3).contains(&mode), "invalid Tech control mode");
        let value = mode as u8;
        stage_edit(h, Edit::Control { slot: position, value }, |party, _| {
            reject!(position >= party.formation.len(), "invalid Tech control edit");
            Ok(std::mem::replace(&mut party.settings.battle_controls[position], value) != value)
        })?.is_some()
    };
    tech::shortcut(owner, slot: usize, caster, arte) -> Bool => |h| {
        let page = update(h)?;
        let index = member(page, owner)?;
        reject!(slot >= page.shortcut_count(owner as usize));
        // Zero denotes a missing arte. Only an explicit -1 can clear a slot.
        let selected = if arte == -1 {
            reject!(page.party.members[index].shortcut_ref(slot).is_none());
            None
        } else {
            let actor = member(page, caster)?;
            reject!((slot < 4 && actor != index) || (slot >= 4 && caster >= 4));
            let Some(row) = page.active_arte(actor, arte).filter(|r| page.available(actor, r.id)) else {
                return scalar(false);
            };
            Some(TechniqueShortcut {
                character: page.party.members[actor].character.clone(),
                technique: row.key.clone(),
            })
        };
        stage_edit(h, Edit::PartyOnly, |party, _| party.assign_technique(index, slot, selected))?.is_some()
    };
    tech::edit(caster, arte, operation: [OP]) -> Bool => |h| {
        // The position selects the caster. Only binding operations carry a second
        // position for the controller whose loadout is being edited.
        let (op, owner) = (operation[0], operation[1]);
        let opener = h.action;
        let page = update(h)?;
        let caster = member(page, caster)?;
        let actor = &page.party.members[caster];
        reject!(op == 2 && matches!(page.binding(), Recording::Conflict(_)),
            "finish the pending arte binding first");
        let row = page.active_arte(caster, arte).filter(|r| op != 2 || page.available(caster, r.id));
        let Some(row) = row else {
            if op == 2 {
                let reason = page.data().label("tech_combo_learn").script()?;
                h.menu.drafts_mut().arte_binding = Recording::Rejected(reason.to_owned());
            }
            return scalar(false);
        };
        let technique = row.key.clone();
        match op {
            0 if page.available(caster, row.id) => {
                let enabled = actor.disabled_techniques.contains(row.key);
                let effect = Edit::Enabled { member: caster, technique: technique.clone(), enabled };
                stage_edit(h, effect, |party, _| {
                    let disabled = &mut party.members[caster].disabled_techniques;
                    Ok(if enabled { disabled.remove(&technique) } else { disabled.insert(technique) })
                })?.is_some()
            }
            1 if !page.battle() => {
                stage_edit(h, Edit::PartyOnly, |party, data| party.forget_technique(data, caster, &technique))? == Some(true)
            }
            2 | 3 => {
                let owner = member(page, owner)?;
                let target = TechniqueShortcut { character: actor.character.clone(), technique };
                if op == 2 {
                    let recording = Recording::start(page.party, owner, target, opener);
                    h.menu.drafts_mut().arte_binding = recording;
                    return scalar(true);
                }
                let actor = &page.party.members[owner];
                reject!(actor.recorded_binding(&target.character, &target.technique).is_none());
                stage_edit(h, Edit::PartyOnly, |party, _| {
                    Ok(party.members[owner].remove_recorded_binding(&target.character, &target.technique))
                })?.is_some()
            }
            _ => false,
        }
    };
    tech::cast(caster, arte, target) -> I32 => |h| {
        let page = update(h)?;
        let member = member(page, caster)?;
        let Some(row) = page.active_arte(member, arte) else {
            return scalar(ServiceCue::Error.raw());
        };
        let target = match page.availability(&page.party.members[member], row.key).cast {
            Cast::Ally | Cast::Party if (target as usize) < page.party_count() => Some(target as usize),
            Cast::Immediate if target == -1 => None,
            _ => return scalar(ServiceCue::Error.raw()),
        };
        let technique = row.key.clone();
        if page.battle() {
            // The battle owns admission and closing. A rejected queue leaves the
            // script running with the same target so the player can try again.
            h.stage_service(Service::Tech)?;
            h.effects.edit = Some(Edit::BattleCast { member, technique, target });
            return scalar(ServiceCue::Confirm.raw());
        }
        let at_save_point = page.at_save_point();
        let target = page.member_index(target.ok_or("missing field target")?).script()?;
        h.stage_service(Service::Tech)?.field_action(|party, session| {
            party.cast_technique(&session.rules, member, target, &technique, at_save_point)
        })
    };
    tech::finish_binding(transfer: Bool) -> Bool => |h| {
        update(h)?;
        let binding = std::mem::take(&mut h.menu.drafts_mut().arte_binding);
        if !transfer {
            return scalar(true);
        }
        let Recording::Conflict(pending) = binding else {
            return Err("no pending arte binding transfer".into());
        };
        let menu = h.stage_service(Service::Tech)?;
        match menu.edit_party(|party, _| {
            party.record_arte_binding(pending.owner, pending.target, pending.chord, Some(pending.previous))
        }) {
            Ok(_) => {
                if menu.in_battle() {
                    h.effects.edit = Some(Edit::PartyOnly);
                }
                true
            }
            Err(reason) => {
                menu.drafts_mut().arte_binding = Recording::Rejected(reason);
                false
            }
        }
    };
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::tech::{Focus, TestTech};
    use crate::menu_fixture::{arte, fixture};
    use resonance_content::input::PhysicalInput;
    use resonance_content::menu_data::TechniqueUse;
    use resonance_events::input::Button::{
        self, Accept, Cancel, Down, NextPage, Right, Ring, Start,
    };
    use std::collections::BTreeSet;

    #[track_caller]
    fn record(menu: &mut Menu, held: &BTreeSet<PhysicalInput>) {
        crate::menu_fixture::capture(menu, held);
        assert_eq!(menu.step(Default::default()), None);
    }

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
        let (mut session, mut party) = fixture();
        let data = crate::menu_fixture::rules_mut(&mut session);
        party.settings.battle_controls = [0, 2, 2, 1];
        party.members[1].hp = 0;
        party.members[5].hp = 10;
        for key in data.techniques.clone().keys() {
            let tech = data.techniques.get_mut(key)?;
            tech.menu.field_use = Some(TechniqueUse::Recover {
                hp: 30,
                party: false,
            });
            tech.rules.tp_cost = 2;
            tech.menu.forget_with = vec![arte(12)];
        }
        catalog.library = Some(session.namespace.clone());
        let mut menu = field_menu(Page::Tech, (session, party), Some(Arc::new(catalog)));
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
        run_steps!(|key| menu.step(press(key));
            [] menu.tech_focus() => Focus::AssistList;
            [] menu.ui.get("menu::tech_state::assist", -1) => 1;
            [Button::Menu => Some(ServiceCue::Error.raw())] menu.tech_focus() => Focus::AssistList;
        );
        let party = menu.party_mut();
        party.members[1].ailments.curse = false;
        let before = [party.members[0].tp, party.members[1].tp];
        let expected = menu.selected_technique().unwrap();
        run_steps!(|key| menu.step(press(key));
            [] expected.character => menu.party().members[1].character;
            [Button::Menu => Some(ServiceCue::Confirm.raw())] menu.tech_focus() => Focus::Target;
            [Accept] menu.party_changed;
        );
        let members = &menu.party().members;
        assert!(members[0].hp > 10);
        assert_eq!(members[0].tp, before[0]);
        assert_eq!(members[1].tp, before[1] - 2);
        let menu = trace(menu, &[Cancel, Accept])?;
        observe!("return to owner";
            menu.tech_focus() => Focus::Shortcuts;
            menu.ui.get("menu::tech_state::character", -1) => 0;
            menu.party().members[0].shortcut(4) => Some(expected);
        );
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
            record(&mut menu, held);
            assert!(!menu.needs_physical_capture());
            assert_eq!(menu.tech_focus(), Focus::List);
            let binding = menu.party().members[0].recorded_bindings().next().unwrap();
            assert!(binding.chord.0.iter().eq(&combo));
        }
        Ok(())
    }

    #[test]
    fn recorded_chord_replacement_can_be_declined_or_transferred() -> anyhow::Result<()> {
        let held = [PhysicalInput::Button("Other(9)".into())].into();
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
        resonance_content::observe!(menu.step(press(NextPage)) => None, menu.character => 0);
        record(&mut menu, &held);
        assert_eq!(menu.ui.get("menu::tech_state::message", 0), 1);
        assert_eq!(menu.party().members[0].recorded_bindings().count(), 1);
        assert_eq!(menu.party().members[0].active_shortcuts(), slots);
        let mut menu = trace(menu, &[NextPage, Accept])?;
        record(&mut menu, &held);
        // The second controller may reuse the button. Only moving it between
        // two commands on this controller requires confirmation.
        assert_eq!(menu.ui.get("menu::tech_state::message", 0), 1);
        let first = menu.selected_technique().unwrap();
        let mut menu = trace(menu, &[Down, Accept])?;
        let second = menu.selected_technique().unwrap();
        record(&mut menu, &held);
        assert_eq!(menu.tech_focus(), Focus::ReplaceBinding);
        assert_eq!(menu.ui.get("menu::tech_state::yes", -1), 0);
        let declined = trace(menu.clone(), &[Accept])?;
        let owner = &declined.party().members[0];
        let chord = &owner.recorded_bindings().next().unwrap().chord;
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
        observe!("stale confirmation";
            stale.tech_focus() => Focus::BindingError;
            matches!(stale.drafts().arte_binding, Recording::Rejected(_));
            stale.party().members[1].recorded_bindings().count() => 0;
        );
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
            assert_eq!(owner.training.arte_bindings.len(), 2);
        }
        Ok(())
    }
}
