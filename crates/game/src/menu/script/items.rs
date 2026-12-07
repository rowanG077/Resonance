//! Inventory catalogue queries and checked item actions. All transactions
//! resolve their explicit handles against the live party, including a second
//! ownership check when opening a book after its transition.
use super::*;
use crate::menu::{equipment, items::ItemRow};
use resonance_content::items::Key as ItemKey;
use resonance_content::menu_data::{Element, ItemUse, ItemView, MenuData, MenuSpan};
use std::collections::BTreeMap;
use symphonia_constants::{EquipmentClass, InventoryTab, ItemCategory};

const fn link(view: ItemView) -> i32 {
    view as i32 + 1
}

// Keep the advertised links and their destination screens in lockstep.
// Script tags are one-based because zero is the absent link.
macro_rules! books {
    ($($view:ident => $page:ident),+) => {
        const LINK: Type = variants!("game::items::Link",
            None = 0, $($view = link(ItemView::$view)),+);
        fn destination_page(view: ItemView) -> Page {
            match view { $(ItemView::$view => Page::$page,)+ }
        }
    };
}
books! {
    CollectorsBook => Collection, MonsterList => Monsters, FigurineBook => Figurines,
    TrainingManual => Manual, SylvarantMap => WorldMap, TetheallaMap => WorldMap, NameEditor => Rename
}

menu_enum! { USE = items::Use as Use {
    None, Equipment, Single, Group, Transform, HolyAura, DarkAura,
} }

const PROMPT: Type = variants!("game::items::Prompt", Group = 0, BottleCount = 1);

const WEARER: Type = variants!("game::items::Wearer", Base = 0, Formation(I32) = 1);
const KIND: Type = variants! {
    "game::items::Kind",
    None = -1,
    Weapon = EquipmentClass::Weapon as i32,
    Body = EquipmentClass::Body as i32,
    Head = EquipmentClass::Head as i32,
    Arm = EquipmentClass::Arm as i32,
    Accessory = EquipmentClass::Accessory as i32,
    Narikiri = EquipmentClass::Narikiri as i32,
};

#[derive(Default)]
pub(super) struct Cache {
    rows: BTreeMap<(usize, bool), Vec<ItemRow>>,
    battle_forms: Option<bool>,
}

fn handle(id: i32) -> Reply<u16> {
    id.try_into().map_err(|_| "invalid inventory handle".into())
}

// Catalogue handles start at one. All menu queries use zero for an absent item.
pub(super) fn optional_id(data: &MenuData, key: Option<&ItemKey>) -> Reply<i32> {
    key.map_or(Ok(0), |key| data.item_ui_handle(key).map(i32::from))
        .script()
}

pub(super) fn item_key(data: &MenuData, id: i32) -> Reply<&ItemKey> {
    data.item_ui_key(handle(id)?)
        .ok_or_else(|| "unknown inventory item".into())
}

fn resolve_wearer<'a>(
    h: &'a impl read::Read,
    args: &[i32],
) -> Reply<Option<&'a resonance_events::party::Member>> {
    match args {
        [0, _] => Ok(None),
        [1, position] => gameplay::resolve_actor(h, &[0, *position]).map(Some),
        _ => Err("invalid equipment wearer".into()),
    }
}

fn inventory<'a>(host: &'a Host<'_>) -> Reply<&'a Menu> {
    host.require_service(Service::Items)?;
    host.saved()?;
    Ok(host.menu)
}

fn field_action(menu: &Menu, id: u16, transforming: bool) -> Reply<(bool, i32, Use, i32)> {
    let data = menu.data();
    let key = item_key(data, id.into())?;
    let item = &data.items[key];
    let action = match item.field_use {
        Some(ItemUse::Recover { party: true, .. })
            if menu.party().can_use_group_item(data, key) =>
        {
            Use::Group
        }
        Some(ItemUse::Recover { party: true, .. }) => Use::None,
        Some(ItemUse::Transform) => Use::Transform,
        Some(ItemUse::EncounterRate {
            aura: resonance_content::items::EncounterAura::Holy,
        }) => Use::HolyAura,
        Some(ItemUse::EncounterRate { .. }) => Use::DarkAura,
        Some(_) => Use::Single,
        None if item.equipment_kind().is_some() => Use::Equipment,
        None => Use::None,
    };
    // The target may be at its stack limit. The party rechecks on confirmation.
    let result = if transforming {
        let result = item.transforms_to.as_ref();
        let key = result.ok_or("invalid transformation source")?;
        let rule = data.items.get(key).ok_or("unknown transformation result")?;
        let party = menu.party();
        if party.item_count(key) >= party.item_limit(rule) {
            -1
        } else {
            data.item_ui_handle(key).script()?.into()
        }
    } else {
        0
    };
    Ok((item.price != 0, item.view.map_or(0, link), action, result))
}

// Keep the length available when the last use removed the selected row.
// Battle supplies its own ordered snapshot and has no field actions.
menu_record! {
    ENTRY = items::Entry;
    fn entry(menu: Option<&Menu>, rows: &[ItemRow], index: usize, transforming: bool) {
        let row = rows.get(index);
        let (discardable, link, action, result) = match (menu, row) {
            (Some(menu), Some(row)) => field_action(menu, row.id, transforming)?,
            _ => (false, 0, Use::None, 0),
        };
        let supported = if menu.is_none() {
            row.is_some_and(|r| r.battle_supported)
        } else if transforming {
            result > 0
        } else {
            action != Use::None || link != 0
        };
    } -> {
        count = rows.len() as i32,
        id = row.map_or(0, |r| r.id),
        discardable: Bool, link: LINK, action: USE = action as i32,
        transforms_to = result,
        quantity = row.map_or(0, |r| r.count),
        recent: Bool = row.is_some_and(|r| r.recent),
        urgent: Bool = row.is_some_and(|r| r.urgent),
        supported: Bool,
    }
}

fn destination(
    h: &mut Host<'_>,
    id: i32,
    target: usize,
    requested: Option<i32>,
) -> Reply<Option<Page>> {
    h.require_page(h.menu.page() == Page::Items)?;
    inventory(h)?;
    h.updating()?;
    let menu = &mut h.menu;
    let resources = menu.resources.as_ref().unwrap();
    let key = item_key(&resources.session.rules, id)?;
    let view = resources.session.rules.items[key]
        .view
        .filter(|&view| {
            requested.is_none_or(|tag| tag == link(view)) && menu.party().items.contains_key(key)
        })
        .ok_or("item does not open the requested page")?;
    let page = destination_page(view);
    let party = menu.party();
    Ok(match page {
        Page::Figurines if party.figurines.is_empty() => None,
        Page::Rename => {
            let key = party.formation.get(target).ok_or("invalid rename target")?;
            menu.open_rename(party.member_index(key)?).then_some(page)
        }
        _ => menu.admit_page(page).then_some(page),
    })
}

// All three orders re-resolve the submitted handles against the current
// checkpoint. No order keeps a borrow of a row after the list changes.
enum Order {
    Apply(i32, usize),
    Discard(i32),
    Transform(i32, i32),
}
use Order::*;

impl Order {
    fn apply(self, menu: &mut Menu) -> Reply<Option<ServiceCue>> {
        let resources = menu.resources.as_ref().unwrap();
        let (data, session) = (&resources.session.rules, &resources.session);
        let party = &mut menu.checkpoint.as_mut().unwrap().progress_mut().party;
        let changed = match self {
            Transform(bottle, ingredient) => {
                let (bottle, id) = (handle(bottle)?, handle(ingredient)?);
                let bottle = data.item_ui_key(bottle).ok_or("unknown bottle")?;
                let key = data.item_ui_key(id).ok_or("unknown ingredient")?;
                party.transform_item(session, bottle, key)?
            }
            Discard(id) => {
                let key = item_key(data, id)?;
                data.items[key].price != 0
                    && party.items.contains_key(key)
                    && party.change_item(session, key, -1)?
            }
            Apply(id, index) => {
                let id = handle(id)?;
                let owner = party.formation.get(index).ok_or("invalid item target")?;
                let target = party.member_index(owner)?;
                let key = data.item_ui_key(id).ok_or("unknown inventory item")?;
                return party.use_item(session, key, target);
            }
        };
        Ok(changed.then_some(ServiceCue::Confirm))
    }
}

fn transaction(host: &mut Host<'_>, order: Order) -> Reply {
    inventory(host)?;
    let menu = host.stage_service(Service::Items)?;
    let cue = match order.apply(menu) {
        Ok(Some(cue)) => {
            menu.party_changed = true;
            cue
        }
        Ok(None) => ServiceCue::Error,
        Err(message) => {
            menu.notice = Some(message);
            ServiceCue::Error
        }
    };
    scalar(cue.raw())
}

// Optional localized resources are validated before the script consumes an item.
fn check_text(
    host: &mut Host<'_>,
    context: &str,
    check: impl FnOnce(&MenuData) -> anyhow::Result<()>,
) -> Reply {
    host.writable()?;
    let data = inventory(host)?.data();
    if let Err(error) = check(data) {
        host.menu.report_failure(context, error);
        return scalar(false);
    }
    scalar(true)
}

menu_reads! {
    items::entry(category: usize, transforming: Bool, row: usize) -> ENTRY => |h| {
        if let Some(rows) = h.battle_items() {
            return values(entry(None, rows, row, false)?);
        }
        let (menu, cache) = h.cached_service(Service::Items)?;
        reject!(menu.resources.is_none() || menu.checkpoint.is_none(), "missing field inventory");
        reject!(category >= InventoryTab::ALL.len(), "invalid inventory category");
        let rows = cache.items.rows.entry((category, transforming))
            .or_insert_with(|| menu.inventory_rows(category, transforming));
        entry(Some(menu), rows, row, transforming)?
    };
    items::bottle_span(index: usize) => |h, t| {
        let spans = h.data()?.item_bottle_count().script()?;
        let Some(MenuSpan::Text { text, color }) = spans.get(index) else {
            return Err("unknown bottle count span".into());
        };
    } -> BottleSpan {
        count = spans.len() as i32,
        text: TEXT = t.insert(text)?,
        color = *color,
    };
    // The battle inventory has a catalogue even without a field session or party.
    items::info(item_id) => |data = text_data(), t| {
        let id = handle(item_id)?;
        let category = data.item_ui(id).ok_or("unknown item UI handle")?.category;
        let text = data.item_ui_text(id).script()?;
    } -> Info {
        name: TEXT = t.insert(&text.name)?,
        icon = category.index() as i32 - 1,
        key_item: Bool = category == ItemCategory::KeyItem,
        food: Bool = category.inventory_tab() == Some(InventoryTab::Food),
        dual_blades: Bool = category == ItemCategory::DualBlades,
    };
    items::fit(item_id, wearer: [WEARER]) => |h| {
        let battle_forms = h.cache().items.battle_forms;
        let data = h.data()?;
        let key = item_key(data, item_id)?;
        let session = h.session()?;
        let item = &data.items[key];
        let kind = item.equipment_kind();
        let (allowed, wearing, slot, replaced) = if let Some(kind) = kind
            && let Some(member) = resolve_wearer(h, wearer)?
        {
            let slot = member.preferred_equipment_slot(kind);
            let wearing = member.equipment.iter().flatten().any(|k| k == key)
                || member.narikiri_doll.as_ref() == Some(key);
            let replaced = optional_id(data, member.equipped(slot))?;
            (item.characters.contains(&member.character), wearing, slot as i32, replaced)
        } else {
            (false, false, -1, 0)
        };
        // A grid compares the same weapon against the whole formation. Only
        // distinct slash/thrust values ever need a scan of the form catalogue.
        let mut split = item.category == ItemCategory::DualBlades;
        if !split && kind.is_some() && equipment::has_distinct_thrust(item) {
            split = battle_forms.unwrap_or_else(|| equipment::has_battle_forms(session));
            h.cache().items.battle_forms = Some(split);
        }
    } -> Fit {
        kind: KIND = kind.map_or(-1, |kind| kind as i32), allowed: Bool, wearing: Bool,
        slot, replaced, split_attack: Bool = split,
    };
    items::stats(item_id, wearer: [WEARER]) => |h| {
        let item = h.data()?.item_ui(handle(item_id)?).ok_or("unknown item UI handle")?;
        let owner = resolve_wearer(h, wearer)?.map(|member| &member.character);
        let properties = &item.properties;
        let resistance = Element::ALL.map(|element| {
            properties.resistance.get(&element).copied().unwrap_or_default().into()
        });
        let [slash, thrust, defense, intelligence, accuracy, evasion, luck] =
            h.projection().equipment(item, owner);
    } -> Stats {
        slash, thrust, defense, intelligence, accuracy, evasion, luck,
        elements: gameplay::ELEMENTS = gameplay::elements(properties.attack_element, resistance)?,
    };
    items::key(item_id) -> gameplay::ITEM => |h| {
        Ok(NativeResult::Resource(resonance_events::ResourceLibrary::asset(item_key(h.text_data()?, item_id)?)))
    };
    items::id(item: gameplay::ITEM) -> I32 => values |h| {
        let key = game_key::<resonance_content::items::Entry>(item)?;
        h.text_data()?.item_ui_handle(&key).script()?
    };
    items::owned(item_id) -> I32 => |h| {
        let key = item_key(h.data()?, item_id)?;
        h.party()?.item_count(key)
    };
}

menu_api! {
    items::prepare(item_id, link: LINK, target_slot: usize) -> Bool => |h| {
        destination(h, item_id, target_slot, Some(link))?.is_some()
    };
    items::open(item_id, target_slot: usize) => |h| {
        let page = destination(h, item_id, target_slot, None)?
            .ok_or("item page unavailable")?;
        let key = Key::new(page.screen()).unwrap();
        h.navigate(Transition::Visit(key, Entry::Subview(Some(page)), None))?;
    };
    items::apply(item_id, target_slot: usize) -> I32 => |h| {
        transaction(h, Apply(item_id, target_slot))
    };
    items::discard(item_id) -> I32 => |h| {
        transaction(h, Discard(item_id))
    };
    items::transform(bottle_id, ingredient_id) -> I32 => |h| {
        transaction(h, Transform(bottle_id,ingredient_id))
    };
    items::check_notice(caption: [paint::CAPTION], item_id) -> Bool => values |h| {
        reject!(caption[0].as_scalar()? != 0, "item notices require a caption key");
        let key = h.string(&caption[1])?
            .strip_prefix("data.")
            .ok_or("item notices require a menu data caption")?;
        let context = if item_id > 0 {
            "Item description unavailable"
        } else {
            "Item notice unavailable"
        };
        check_text(h, context, |data| {
            data.label(key)?;
            if item_id > 0 {
                data.item_ui_text(item_id.try_into()?)?;
            }
            Ok(())
        })
    };
    items::check_prompt(prompt: PROMPT) -> Bool => |h| {
        check_text(h, "Item prompt unavailable", |data| {
            match prompt {
                0 => { data.item_group_prompt()?; }
                1 => { data.item_bottle_count()?; }
                _ => anyhow::bail!("unknown item prompt"),
            };
            Ok(())
        })
    };
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::menu_fixture::{fixture, item};

    #[test]
    fn inventory_reads_see_each_discard_in_the_same_update() -> anyhow::Result<()> {
        let scripts = test_controller(
            "items",
            "if update(ui::action()) {",
            r#"
            let first = items::entry(0, false, 0);
            if first.count == 1 && first.quantity == 2 && first.discardable && first.recent
                && items::discard(first.id) == Confirm && items::entry(0, false, 0).quantity == 1
                && items::discard(first.id) == Confirm {
                let empty = items::entry(0, false, 0);
                if empty.count == 0 && empty.id == 0 && items::owned(first.id) == 0 {
                    ui::cue(Confirm);
                }
            }
            if update(ui::action()) {"#,
        )?;
        let (mut session, mut party) = fixture();
        let data = crate::menu_fixture::rules_mut(&mut session);
        data.items[&item(2)].price = 10;
        party.items.insert(item(2), 2);
        party.recent_items = vec![item(2)];
        let mut menu = field_menu(Page::Items, (session, party), Some(Arc::new(scripts)));
        menu.prime_page()?;
        observe!("inventory confirmation";
            menu.step(Default::default()) => Some(ServiceCue::Confirm.raw());
            !menu.party().items.contains_key(&item(2));
        );
        Ok(())
    }

    #[test]
    fn transactions_recheck_ownership_price_and_transformation_rules() {
        let (mut session, mut party) = fixture();
        let data = crate::menu_fixture::rules_mut(&mut session);
        data.items[&item(2)].price = 10;
        data.items[&item(3)].field_use = Some(ItemUse::Transform);
        data.items[&item(4)].transforms_to = Some(item(5));
        party.items = (2..=5).map(|id| (item(id), 1)).collect();
        let [weapon, bottle, ingredient] =
            [2, 3, 4].map(|id| i32::from(data.item_ui_handle(&item(id)).unwrap()));
        let mut menu = field_menu(Page::Items, (session, party), None);
        let before = menu.party().items.clone();
        run_steps!(|order: Order| order.apply(&mut menu).unwrap();
            [Discard(bottle) => None];
            [] Apply(weapon, usize::MAX).apply(&mut menu).is_err();
            [Transform(weapon, ingredient) => None, Transform(bottle, weapon) => None]
                menu.party().items => before;
            [Discard(weapon) => Some(ServiceCue::Confirm)];
            [Discard(weapon) => None, Apply(weapon, 0) => None];
        );
        menu.party_mut().items.remove(&item(3));
        observe!("invalid transform";
            Transform(bottle, ingredient).apply(&mut menu).unwrap() => None;
            menu.party().items.contains_key(&item(4));
        );
    }
}
