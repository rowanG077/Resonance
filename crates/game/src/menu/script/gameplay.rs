//! Menus read the active checkpoint. Changes go through the party services and
//! participate in the host's tick rollback, including a later failed draw.
use super::*;
use resonance_content::{
    characters,
    menu_data::Element,
    overworld::PartyCharacter,
    resources::{Key as ResourceKey, Resource},
};
use resonance_events::{
    ResourceLibrary, SavedProgress,
    party::{Member, Party, Stats},
};
use symphonia_script::authored::{
    TextReferenceKind,
    Type::{Bool, I32},
};

const CHARACTER_TEXT: Type = Type::TextReference {
    name: "game::text::Character",
    kind: TextReferenceKind::Character,
};
const ITEM_TEXT: Type = Type::TextReference {
    name: "game::text::Item",
    kind: TextReferenceKind::Item,
};
const CHARACTER: Type = Type::Asset("game::characters::Character");
pub(super) const ITEM: Type = Type::Asset("game::items::Item");

const SUMMARY: Type =
    record!("game::party::Summary", members, inventory, locked: Bool, gald, battles, combo, active);
pub(super) const ACTOR: Type = variants!(
    "game::party::Actor",
    Formation(I32) = 0,
    Member(I32) = 1,
    BattleActor(I32) = 2
);
pub(super) const MEMBER: Type = record! {
    "game::party::Member", position, level, leader: Bool, hp, max_hp, tp, max_tp,
    name: TEXT, balance, experience, to_next, role, dual: Bool, battle_form: Bool, index, can_lead: Bool,
};
const EQUIPMENT: Type = record! {
    "game::party::Equipment", offers_thrust: Bool, doll: Bool, stats: STATS, slots, equipped: Type::Array { element: &I32, len: 7 }
};
pub(super) const ELEMENTS: Type = record! {
    "game::party::ElementTraits", attack, water, wind, fire, earth, lightning, ice, light, darkness,
};

pub(super) fn elements(attack: Option<Element>, resistance: [i32; 8]) -> [i32; 9] {
    let mut result = [attack.map_or(-1, |e| e as i32); 9];
    result[1..].copy_from_slice(&resistance);
    result
}

// A shortcut can name an off-roster member. Battle actor order is independent
// of field formation and its stats use the encounter's equipment snapshot.
pub(super) fn actor<'a>(h: &'a impl read::Read, a: &[i32]) -> Result<&'a Member, String> {
    let slot = a[1] as usize;
    let party = h.party()?;
    match a[0] {
        0 => party.formation.get(slot).and_then(|key| party.member(key)),
        1 => party.members.get(slot),
        2 => {
            let page = h.roster()?;
            if !page.battle() {
                return Err("not a battle roster".into());
            }
            return page.target_member(slot).map_err(|e| e.to_string());
        }
        _ => None,
    }
    .ok_or_else(|| "invalid party actor".into())
}

fn actor_stats(h: &impl read::Read, a: &[i32], member: &Member) -> Result<Stats, String> {
    if a[0] == 2 {
        return h
            .roster()?
            .target_stats(a[1] as usize, h.projection())
            .map_err(|e| e.to_string());
    }
    Ok(h.projection().member(h.data()?, member))
}

fn next(h: &impl read::Read, m: &Member) -> u32 {
    h.experience()
        .get(usize::from(m.level) + 1)
        .copied()
        .unwrap_or(m.experience)
}

pub(super) fn member(
    h: &impl read::Read,
    t: &mut symphonia_script::stdlib::TextStore,
    party: &Party,
    m: &Member,
) -> Reply {
    let [max_hp, max_tp] = m.maximum_vitals();
    let library = h.library();
    let characters = library.and_then(|l| l.catalogue::<characters::Entry>().ok());
    let role = characters.and_then(|entries| entries.get(&m.character).ok()?.native_role);
    // The title browser has artwork but no live party. Data-only hosts can
    // still provide the localized name from the character catalogue.
    let name = if let Some(name) = m.saved_name(h.font()) {
        name.into_owned()
    } else {
        characters
            .and_then(|entries| {
                let i = entries.resolve(&m.character).ok()?;
                h.art()?.sprites.names.get(i)
            })
            .or_else(|| h.text_data().ok()?.initial_names.get(&m.character))
            .cloned()
            .unwrap_or_else(|| m.character.to_string())
    };
    let position = party.formation.iter().position(|key| key == &m.character);
    Ok(NativeResult::Values(vec![
        position.map_or(-1, |i| i as i32),
        m.level.into(),
        (party.field_leader.as_ref() == Some(&m.character)).into(),
        m.hp.into(),
        max_hp.into(),
        m.tp.into(),
        max_tp.into(),
        t.insert(name)?,
        m.active_balance().into(),
        m.experience as i32,
        next(h, m).saturating_sub(m.experience) as i32,
        role.map_or(-1, |r| r.index() as i32),
        (role == Some(PartyCharacter::Lloyd)).into(),
        m.battle_form().is_some().into(),
        party.member_index(&m.character)? as i32,
        (position.is_some() && m.can_lead_field()).into(),
    ]))
}

pub(super) const STATS: Type = record! {
    "game::party::Stats",
    max_hp, max_tp, strength, slash, thrust, defense, intelligence, accuracy, evasion, luck,
};

pub(super) fn stats(value: Stats) -> NativeResult {
    NativeResult::Values(stat_fields(value).into())
}

pub fn stat_fields(value: Stats) -> [i32; 10] {
    [
        value.hp.into(),
        value.tp.into(),
        value.strength.into(),
        value.slash.into(),
        value.thrust.into(),
        value.defense.into(),
        value.intelligence.into(),
        value.accuracy.into(),
        value.evasion.into(),
        value.luck.into(),
    ]
}

fn asset<T: Resource>(key: &ResourceKey<T>) -> Result<NativeResult, String> {
    Ok(NativeResult::Resource(ResourceLibrary::asset(key)))
}

/// The saved words include the VM's temporary prefix. Reading any portion of
/// a resource cell as an integer must fail just as it would in the field VM.
fn story_global(progress: &SavedProgress, index: i32) -> Result<i32, String> {
    let address = symphonia_script::scenario::global_address(i64::from(index))
        .ok_or("invalid story global index")?;
    if progress.script_assets.iter().any(|cell| {
        cell.offset < address + 4 && cell.offset.saturating_add(u16::from(cell.width)) > address
    }) {
        return Err(format!("story global {index} contains a resource"));
    }
    progress
        .script_globals
        .get(usize::from(address / 4))
        .copied()
        .ok_or_else(|| "missing story global".into())
}

pub(super) trait PartyRead: read::Read {
    fn game_key<T: Resource>(&self, value: &NativeValue) -> Result<ResourceKey<T>, String> {
        let asset = value
            .asset_ref()
            .ok_or("menu resource requires a full key")?;
        if asset.family != T::FAMILY {
            return Err(format!("expected {}", T::FAMILY));
        }
        ResourceKey::new(asset.key.clone()).map_err(|error| error.to_string())
    }

    fn formation_member(&self, value: &NativeValue) -> Result<(usize, &Member), String> {
        let key = self.game_key::<characters::Entry>(value)?;
        let party = self.party()?;
        let position = party
            .formation
            .iter()
            .position(|k| k == &key)
            .ok_or_else(|| format!("{key} is not in the formation"))?;
        Ok((position, &party.members[party.member_index(&key)?]))
    }

    fn game_character(&self, value: &NativeValue) -> Result<&Member, String> {
        Ok(self.formation_member(value)?.1)
    }
}

impl<T: read::Read> PartyRead for T {}

menu_reads! {
    text::character(character: CHARACTER) -> CHARACTER_TEXT => values |_, a| {
        Ok(NativeResult::Resource(a[0].clone()))
    };
    text::item(item: ITEM) -> ITEM_TEXT => values |_, a| Ok(NativeResult::Resource(a[0].clone()));
    party::formation_at(position) -> CHARACTER => |h, a| {
        asset(h.party()?.formation.get(a[0] as usize).ok_or("invalid formation index")?)
    };
    party::position(character: CHARACTER) -> I32 => values |h, a| {
        let key = h.game_key::<characters::Entry>(&a[0])?;
        scalar(h.party()?.formation.iter().position(|k| k == &key).map_or(-1, |i|i as i32))
    };
    party::member(actor: ACTOR) -> MEMBER => |h, a, t| {
        let who = actor(h,a)?;
        let party = h.party()?;
        member(h,t,party,who)
    };
    party::stats(actor: ACTOR) -> STATS => |h, a| {
        Ok(stats(actor_stats(h, a, actor(h, a)?)?))
    };
    party::equipment(actor: ACTOR) -> EQUIPMENT => |h, a| {
        use crate::menu::equipment::{offers_thrust, slot_count};
        let m = actor(h,a)?;
        let data = h.data()?;
        let session = h.session()?;
        let mut fields = vec![
            offers_thrust(session,m).map_err(|e| e.to_string())?.into(),m.narikiri_doll.is_some().into()
        ];
        fields.extend(stat_fields(actor_stats(h, a, m)?));
        fields.push(slot_count(session,false) as i32);
        for slot in 0..7 {
            fields.push(items::optional_id(data, m.equipped(slot))?);
        }
        Ok(NativeResult::Values(fields))
    };
    party::summary() -> SUMMARY => |h, _| {
        let party = h.party()?;
        Ok(NativeResult::Values(vec![
            i32::try_from(party.formation.len()).map_err(|_| "formation too large")?,
            i32::try_from(party.items.len()).map_err(|_| "inventory too large")?,
            party.leader_locked.into(),
            i32::try_from(party.gald).map_err(|_| "invalid gald value")?,
            party.battles.total.into(),
            party.battles.maximum_combo.into(),
            party.formation.len().min(crate::menu::VISIBLE_PARTY) as i32,
        ]))
    };
    party::inventory_at(index) -> ITEM => |h, a| {
        asset(
            h.party()?
                .items
                .keys()
                .nth(a[0] as usize)
                .ok_or("invalid inventory index")?,
        )
    };
}

impl Host<'_> {
    pub(super) fn live_party(&self) -> Result<&Party, String> {
        self.menu
            .has_party()
            .then(|| self.menu.party())
            .ok_or_else(|| "no menu party".into())
    }

    pub(super) fn saved(&self) -> Result<&SavedProgress, String> {
        Ok(self
            .menu
            .checkpoint
            .as_ref()
            .ok_or("menu has no active checkpoint")?
            .progress())
    }

    fn staged_party(&mut self) -> Result<&mut Party, String> {
        self.stage_party()?;
        Ok(&mut self
            .menu
            .checkpoint
            .as_mut()
            .ok_or("missing party checkpoint")?
            .progress_mut()
            .party)
    }
}

menu_api! {
    story::flag(id) -> Bool => values |h, a| {
        let id = u16::try_from(a[0].as_scalar()?).map_err(|_| "invalid event flag")?;
        scalar(h.saved()?.event_flags.contains(&id))
    };
    story::named_flag(name: Type::String) -> Bool => values |h, a| {
        scalar(
            h.live_party()?
                .travel
                .named_flags
                .contains(h.string(&a[0])?),
        )
    };
    story::global(index) -> I32 => values |h, a| {
        scalar(story_global(h.saved()?, a[0].as_scalar()?)?)
    };
    story::synopsis(id) -> I32 => values |h, a| {
        let id = u8::try_from(a[0].as_scalar()?)
            .ok()
            .filter(|id| *id <= 200)
            .ok_or("invalid synopsis record")?;
        scalar(
            h.saved()?
                .event_records
                .get(&id)
                .map_or(0, |record| record.value),
        )
    };
    party::exchange(first, second) -> Bool => |h, a| {
        let (first, second) = (a[0] as usize, a[1] as usize);
        let count = h.saved()?.party.formation.len();
        if first == second || first >= count || second >= count {
            return scalar(false);
        }
        h.staged_party()?.formation.swap(first, second);
        h.menu.party_changed = true;
        scalar(true)
    };
    party::set_leader(position) -> Bool => |h, a| {
        let party = &h.saved()?.party;
        let Some(who) = party.formation.get(a[0] as usize) else {
            return scalar(false);
        };
        if party.leader_locked || !party.member(who).is_some_and(Member::can_lead_field)
        {
            return scalar(false);
        }
        h.staged_party()?.field_leader = Some(who.clone());
        h.menu.party_changed = true;
        scalar(true)
    };
    party::selecting() -> Bool => |h, _| {
        scalar(matches!(h.menu.page(), Page::Character | Page::Party))
    };
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        field::FieldCheckpoint,
        menu_fixture::{character, fixture, item},
    };
    use std::collections::BTreeMap;

    #[test]
    fn global_reads_exclude_temporaries_and_overlapping_resource_cells() {
        let mut progress = FieldCheckpoint::fixture().progress;
        progress.script_globals[16] = -42;
        assert_eq!(story_global(&progress, 0), Ok(-42));
        assert!(story_global(&progress, -1).is_err());
        assert!(
            story_global(
                &progress,
                symphonia_script::scenario::STORY_GLOBAL_COUNT.into()
            )
            .is_err()
        );
        progress
            .script_assets
            .push(resonance_events::SavedAssetCell {
                offset: 0x47,
                width: 2,
                asset: ResourceLibrary::asset(&item(1))
                    .asset_ref()
                    .unwrap()
                    .clone(),
            });
        assert!(story_global(&progress, 1).is_err());
        assert!(story_global(&progress, 2).is_err());
        assert_eq!(story_global(&progress, 3), Ok(0));
    }

    fn task(source: &str) -> Menu {
        let sources = BTreeMap::from([("screen".into(), source.into())]);
        let program = Arc::new(
            symphonia_script_compiler::compile("screen", &sources, &native_declarations())
                .unwrap()
                .program,
        );
        let (session, mut data, mut party) = fixture();
        let gel = data.items.get_mut(&item(3)).unwrap();
        gel.field_usable = true;
        gel.field_use = Some(resonance_content::menu_data::ItemUse::Recover {
            hp: 30,
            tp: 0,
            party: false,
        });
        // Formation order is intentionally different from roster order.
        party.formation.swap(0, 1);
        party.members[1].hp = 12;
        party.items = BTreeMap::from([(item(2), 1), (item(3), 1)]);
        party.travel.named_flags.insert("test/won".into());
        let key = Key::new("menus/test").unwrap();
        let catalog = Catalog {
            programs: BTreeMap::from([(key.clone(), program)]),
            library: session.namespace.clone(),
            ..Default::default()
        };
        let mut menu = field_menu(Page::Main, (session, data, party), Some(Arc::new(catalog)));
        let progress = menu.checkpoint.as_mut().unwrap().progress_mut();
        progress.event_flags.insert(99);
        progress.script_globals[20] = 75;
        progress.event_records.insert(
            17,
            resonance_events::EventRecord {
                value: 2,
                extra: 0,
                tick: 0,
                level: None,
                recorded_at: None,
            },
        );
        menu.open_root(key, crate::menu::script::catalog::Caller::Engine, None)
            .unwrap();
        menu
    }

    #[test]
    fn menu_task_reads_checkpoint_and_uses_party_services_by_key() {
        let source = r#"
            script menu;
            use game::story;
            use game::items;
            use game::equip;
            use game::equip::Operation;
            use game::party;
            use game::ui;
            use game::text;
            message label(who: text::Character, what: text::Item) = "{who} / {what}";
            pub task run() {
                if !story::flag(99) || !story::named_flag("test/won") { return; }
                if story::global(4) != 75 || story::synopsis(17) != 2 { return; }
                let hero = party::formation_at(game::ui::context().character);
                let next = party::formation_at(1);
                let sword = party::inventory_at(0);
                let gel = party::inventory_at(1);
                let summary = party::summary();
                if summary.members != 8 || summary.inventory != 2 { return; }
                let member = party::member(party::Actor::Formation(party::position(hero)));
                if !member.can_lead || party::member(party::Actor::Member(8)).can_lead { return; }
                let pos = member.position;
                let id = items::id(sword);
                let wear = Operation::Wear(id);
                if member.hp != 12 || !equip::can_apply(pos, 0, wear) { return; }
                if items::owned(id) != 1 || equip::apply(pos, 0, Operation::Remove) { return; }
                let preview = equip::stats(pos, equip::Projection::Preview(0, wear));
                if !equip::apply(pos, 0, wear) || equip::apply(pos, 0, wear) { return; }
                if items::key(equip::slot(pos, 0).equipped) != sword { return; }
                if equip::stats(pos, equip::Projection::Current).slash != preview.slash || items::owned(id) != 0 { return; }
                if !party::exchange(pos, party::position(next)) || party::exchange(pos, pos) { return; }
                let moved = party::position(hero);
                if moved != 1 || !party::set_leader(moved) || !game::cooking::set_chef(moved) { return; }
                if equip::optimize(moved, false) == equip::Optimization::Rejected { return; }
                let gel_id = items::id(gel);
                ui::cue(items::apply(gel_id, moved));
                // Reusing the spent gel should return an error cue without aborting the task.
                if items::apply(gel_id, moved) != 4 || items::discard(gel_id) != 4
                    || items::transform(gel_id, id) != 4 { return; }
                game::paint::text(game::text::resolve(label(text::character(hero), text::item(sword))), 0.0,0.0,24.0,24.0,9);
                await ui::next_tick();
                ui::set_result(party::member(party::Actor::Formation(party::position(hero))).hp);
            }
        "#;
        let mut menu = task(source);
        let cue = menu.step(Default::default());
        assert_eq!(
            cue,
            Some(ServiceCue::Recovery.raw()),
            "{:?}",
            menu.take_failure()
        );
        assert!(menu.party_changed);
        assert!(matches!(menu.script_frame().unwrap().commands.as_slice(),
            [Draw::Text { text, .. }] if text == "Member 1 / Weapon 2"));
        let party = menu.party();
        assert_eq!(party.formation[0], character(1));
        assert_eq!(party.field_leader, Some(character(2)));
        assert_eq!(party.members[1].equipped(0), Some(&item(2)));
        assert_eq!(party.items, BTreeMap::from([(item(1), 1)]));
        menu.step(Default::default());
        assert_eq!(menu.script_result(), 42);
    }

    #[test]
    fn equipment_trial_checks_stack_limits_without_publishing_a_notice() {
        let mut menu = task(
            r#"
            script menu;
            use game::equip;
            use game::ui;
            pub task run() {
                let id = game::items::id(game::party::inventory_at(1));
                let change = equip::Operation::Wear(id);
                if !equip::can_apply(0, 0, change) && !ui::context().notice
                    && !equip::apply(0, 0, change) && ui::context().notice { ui::cue(2); }
                await ui::next_tick();
            }
        "#,
        );
        menu.party_mut().items.insert(item(1), 20);
        let original = serde_json::to_value(menu.party()).unwrap();
        assert_eq!(
            menu.step(Default::default()),
            Some(ServiceCue::Confirm.raw())
        );
        assert_eq!(serde_json::to_value(menu.party()).unwrap(), original);
        assert!(!menu.party_changed);
    }

    #[test]
    fn managed_layout_and_busy_controllers_cannot_modify_the_party() {
        for edit in [
            "party::exchange(0, 1)",
            "party::set_leader(0)",
            "game::items::apply(game::items::id(party::inventory_at(1)), 0)",
            "game::items::discard(game::items::id(party::inventory_at(1)))",
            "game::items::transform(game::items::id(party::inventory_at(1)), game::items::id(party::inventory_at(0)))",
            "game::equip::apply(0, 0, game::equip::Operation::Wear(game::items::id(party::inventory_at(0))))",
            "game::equip::optimize(0, false)",
        ] {
            for (busy, body) in [
                (
                    false,
                    format!("if !game::page::begin() {{ let result = {edit}; }}"),
                ),
                (
                    false,
                    format!("let result = {edit}; let update = game::page::begin();"),
                ),
                (true, format!("let result = {edit};")),
            ] {
                let mut menu = task(&format!(
                    "script menu; use game::party; pub task run() {{ {body} await game::ui::next_tick(); }}"
                ));
                menu.busy = busy;
                let original = serde_json::to_value(menu.party()).unwrap();
                assert!(menu.prime().is_err(), "{body}");
                assert_eq!(serde_json::to_value(menu.party()).unwrap(), original);
                assert!(!menu.party_changed);
            }
        }
    }

    #[test]
    fn custom_controller_can_combine_field_services_in_one_update() {
        let mut menu = task(
            r#"
            script menu;
            use game::party;
            use game::cooking;
            use game::status;
            use game::ui;
            visit item: i32 = 0;
            pub task run() {
                while true {
                    if game::page::begin() {
                        if party::exchange(0, 1) && party::set_leader(1)
                            && cooking::set_chef(1) && cooking::selected().chef == 1
                            && game::ex_skill::gems().slots[0].level == 0
                            && game::items::owned(item) == 1
                            && status::apply_choice(false, status::choices(false).equipped) {
                            ui::cue(2);
                        }
                    }
                    await ui::next_tick();
                }
            }
        "#,
        );
        let handle = menu
            .resources
            .as_ref()
            .unwrap()
            .data
            .item_ui_handle(&item(2))
            .unwrap();
        menu.ui.set("screen::item", handle.into());
        menu.prime().unwrap();
        assert_eq!(
            menu.step(Default::default()),
            Some(ServiceCue::Confirm.raw()),
            "{:?}",
            menu.take_failure()
        );
        menu.refresh_layout().unwrap();
        let party = menu.party();
        assert_eq!(party.formation[0], character(1));
        assert_eq!(party.field_leader, Some(character(2)));
        assert_eq!(party.cooking.chef, character(2));
    }

    #[test]
    fn failed_task_rolls_back_all_changes_in_the_tick() {
        let mut menu = task(
            r#"
            script menu;
            use game::party;
            pub task run() {
                let hero = party::formation_at(game::ui::context().character);
                let sword = party::inventory_at(0);
                let gel = party::inventory_at(1);
                if game::items::apply(game::items::id(gel), party::position(hero)) == 4 { return; }
                let wear = game::equip::Operation::Wear(game::items::id(sword));
                if !game::equip::apply(party::position(hero), 0, wear) { return; }
                if !party::exchange(0, 1) { return; }
                let invalid = game::equip::slot(party::position(hero), 999);
            }
        "#,
        );
        assert_eq!(menu.step(Default::default()), Some(ServiceCue::Error.raw()));
        let error = menu.take_failure().unwrap();
        assert!(
            format!("{error:#}").contains("unavailable equipment slot"),
            "{error:#}"
        );
        assert!(!menu.party_changed);
        let party = menu.party();
        assert_eq!(party.formation[0], character(2));
        assert_eq!(party.members[1].hp, 12);
        assert_eq!(party.members[1].equipped(0), Some(&item(1)));
        assert_eq!(party.items, BTreeMap::from([(item(2), 1), (item(3), 1)]));
    }
}
