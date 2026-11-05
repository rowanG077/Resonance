//! Inventory catalogue queries and checked item actions. All transactions
//! resolve their explicit handles against the live party, including a second
//! ownership check when opening a book after its transition.
use super::*;
use crate::menu::{equipment, items::ItemRow};
use resonance_content::menu_data::{Element, ItemUse, ItemView, MenuSpan};
use std::collections::BTreeMap;
use symphonia_constants::{EquipmentClass, InventoryTab, ItemCategory};

const fn link(view: ItemView) -> i32 {
    view as i32 + 1
}

const LINK: Type = variants! {
    "game::items::Link",
    None = 0,
    CollectorsBook = link(ItemView::CollectorsBook),
    MonsterList = link(ItemView::MonsterList),
    FigurineBook = link(ItemView::FigurineBook),
    TrainingManual = link(ItemView::TrainingManual),
    SylvarantMap = link(ItemView::SylvarantMap),
    TetheallaMap = link(ItemView::TetheallaMap),
    NameEditor = link(ItemView::NameEditor),
};

menu_enum!(
    USE,
    "game::items::Use",
    Use {
        None,
        Equipment,
        Single,
        Group,
        Transform,
        HolyAura,
        DarkAura,
    }
);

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

fn handle(id: i32) -> Result<u16, String> {
    id.try_into().map_err(|_| "invalid inventory handle".into())
}

// Catalogue handles start at one. All menu queries use zero for an absent item.
pub(super) fn optional_id(
    data: &resonance_content::menu_data::MenuData,
    key: Option<&resonance_content::items::Key>,
) -> Result<i32, String> {
    key.map_or(Ok(0), |key| data.item_ui_handle(key).map(i32::from))
        .script()
}

pub(super) fn item_key(
    data: &resonance_content::menu_data::MenuData,
    id: i32,
) -> Result<&resonance_content::items::Key, String> {
    data.item_ui_key(handle(id)?)
        .ok_or_else(|| "unknown inventory item".into())
}

fn resolve_wearer<'a>(
    h: &'a impl read::Read,
    args: &[i32],
) -> Result<Option<&'a resonance_events::party::Member>, String> {
    match args {
        [0, _] => Ok(None),
        [1, position] => gameplay::resolve_actor(h, &[0, *position]).map(Some),
        _ => Err("invalid equipment wearer".into()),
    }
}

fn inventory<'a>(host: &'a Host<'_>) -> Result<&'a Menu, String> {
    host.require_service(Service::Items)?;
    host.saved()?;
    Ok(host.menu)
}

fn field_action(menu: &Menu, id: u16, transforming: bool) -> Result<(bool, i32, Use, i32), String> {
    let crate::menu::Resources { data, session, .. } = menu.resources.as_deref().unwrap();
    let key = item_key(data, id.into())?;
    let item = &data.items[key];
    let action = match item.field_use {
        Some(ItemUse::Recover { party: true, .. }) => {
            if menu.party().can_use_group_item(data, key) {
                Use::Group
            } else {
                Use::None
            }
        }
        Some(ItemUse::Transform) => Use::Transform,
        Some(ItemUse::EncounterRate { rate: 1 }) => Use::HolyAura,
        Some(ItemUse::EncounterRate { .. }) => Use::DarkAura,
        Some(_) => Use::Single,
        None if session
            .items
            .get(key)
            .is_some_and(|rule| rule.equipment_kind.is_some()) =>
        {
            Use::Equipment
        }
        None => Use::None,
    };
    // The target may be at its stack limit. The party rechecks on confirmation.
    let result = if transforming {
        let key = item
            .transforms_to
            .as_ref()
            .ok_or("invalid transformation source")?;
        let rule = session
            .items
            .get(key)
            .ok_or("unknown transformation result")?;
        let party = menu.party();
        if party.items.get(key).copied().unwrap_or(0) >= party.item_limit(rule) {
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
    menu: &mut Menu,
    id: u16,
    target: usize,
    requested: Option<i32>,
) -> Result<Option<Page>, String> {
    let resources = menu.resources.as_ref().unwrap();
    let key = item_key(&resources.data, id.into())?;
    let view = resources.data.items[key]
        .view
        .filter(|&view| {
            requested.is_none_or(|tag| tag == link(view)) && menu.party().items.contains_key(key)
        })
        .ok_or("item does not open the requested page")?;
    let page = match view {
        ItemView::CollectorsBook => Page::Collection,
        ItemView::MonsterList => Page::Monsters,
        ItemView::FigurineBook if menu.party().figurines.is_empty() => return Ok(None),
        ItemView::FigurineBook => Page::Figurines,
        ItemView::TrainingManual => Page::Manual,
        ItemView::SylvarantMap | ItemView::TetheallaMap => Page::WorldMap,
        ItemView::NameEditor => {
            let party = menu.party();
            let character =
                party.member_index(party.formation.get(target).ok_or("invalid rename target")?)?;
            return Ok(menu.open_rename(character).then_some(Page::Rename));
        }
    };
    Ok(menu.admit_page(page).then_some(page))
}

fn transaction(
    host: &mut Host<'_>,
    apply: impl FnOnce(&mut Menu) -> Result<Option<ServiceCue>, String>,
) -> Result<NativeResult, String> {
    inventory(host)?;
    host.stage_service(Service::Items)?;
    let cue = match apply(host.menu) {
        Ok(Some(cue)) => {
            host.menu.party_changed = true;
            cue
        }
        Ok(None) => ServiceCue::Error,
        Err(message) => {
            host.menu.notice = Some(message);
            ServiceCue::Error
        }
    };
    scalar(cue.raw())
}

// Optional localized resources are validated before the script consumes an item.
fn check_text(
    host: &mut Host<'_>,
    context: &str,
    check: impl FnOnce(&resonance_content::menu_data::MenuData) -> anyhow::Result<()>,
) -> Result<NativeResult, String> {
    host.require_writable()?;
    let data = &inventory(host)?.resources.as_ref().unwrap().data;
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
        if menu.resources.is_none() || menu.checkpoint.is_none() {
            return Err("missing field inventory".into());
        }
        if category >= InventoryTab::ALL.len() {
            return Err("invalid inventory category".into());
        }
        let rows = cache.items.rows.entry((category, transforming))
            .or_insert_with(|| menu.inventory_rows(category, transforming));
        values(entry(Some(menu), rows, row, transforming)?)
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
    items::info(item_id) => |h, t| {
        let data = h.text_data()?;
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
        let rule = session.items.get(key).ok_or("missing equipment rules")?;
        let kind = rule.equipment_kind;
        let (allowed, wearing, slot, replaced) = if let Some(kind) = kind
            && let Some(member) = resolve_wearer(h, wearer)?
        {
            let slot = member.preferred_equipment_slot(kind);
            let wearing = member.equipment.iter().flatten().any(|k| k == key)
                || member.narikiri_doll.as_ref() == Some(key);
            let replaced = optional_id(data, member.equipped(slot))?;
            (rule.allowed_characters.contains(&member.character), wearing, slot as i32, replaced)
        } else {
            (false, false, -1, 0)
        };
        // A grid compares the same weapon against the whole formation. Only
        // distinct slash/thrust values ever need a scan of the form catalogue.
        let item = &data.items[key];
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
        let key = h.game_key::<resonance_content::items::Entry>(item)?;
        scalar(h.text_data()?.item_ui_handle(&key).script()?)
    };
    items::owned(item_id) -> I32 => |h| {
        let key = item_key(h.data()?, item_id)?;
        scalar(h.party()?.items.get(key).copied().unwrap_or(0))
    };
}

menu_api! {
    items::prepare(item_id, link: LINK, target_slot: usize) -> Bool => |h| {
        h.require_page(h.menu.page() == Page::Items)?;
        inventory(h)?;
        h.require_update()?;
        let admitted =
            destination(h.menu, handle(item_id)?, target_slot, Some(link))?.is_some();
        scalar(admitted)
    };
    items::open(item_id, target_slot: usize) => |h| {
        h.require_page(h.menu.page() == Page::Items)?;
        inventory(h)?;
        h.require_update()?;
        let page = destination(h.menu, handle(item_id)?, target_slot, None)?
            .ok_or("item page unavailable")?;
        h.navigate(Transition::Show(Key::new(page.screen()).unwrap(), Some(page)))?;
        Ok(DONE)
    };
    items::apply(item_id, target_slot: usize) -> I32 => |h| {
        transaction(h, |menu| menu.apply_item(handle(item_id)?, target_slot))
    };
    items::discard(item_id) -> I32 => |h| {
        transaction(h, |menu| menu.discard_item(handle(item_id)?))
    };
    items::transform(bottle_id, ingredient_id) -> I32 => |h| {
        transaction(h, |menu| menu.transform_item(handle(bottle_id)?, handle(ingredient_id)?))
    };
    items::check_notice(caption: [paint::CAPTION], item_id) -> Bool => values |h| {
        if caption[0].as_scalar()? != 0 {
            return Err("item notices require a caption key".into());
        }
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
                0 => data.item_group_prompt()?,
                1 => data.item_bottle_count()?,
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
        let (session, mut data, mut party) = fixture();
        data.items[&item(2)].price = 10;
        party.items.insert(item(2), 2);
        party.recent_items = vec![item(2)];
        let mut menu = field_menu(Page::Items, (session, data, party), Some(Arc::new(scripts)));
        menu.prime_page()?;
        assert_eq!(
            menu.step(Default::default()),
            Some(ServiceCue::Confirm.raw())
        );
        assert!(!menu.party().items.contains_key(&item(2)));
        Ok(())
    }

    #[test]
    fn transactions_recheck_ownership_price_and_transformation_rules() {
        let (session, mut data, mut party) = fixture();
        data.items[&item(2)].price = 10;
        data.items[&item(3)].field_use = Some(ItemUse::Transform);
        data.items[&item(4)].transforms_to = Some(item(5));
        party.items = (2..=5).map(|id| (item(id), 1)).collect();
        let [weapon, bottle, ingredient] =
            [2, 3, 4].map(|id| data.item_ui_handle(&item(id)).unwrap());
        let mut menu = field_menu(Page::Items, (session, data, party), None);
        let before = menu.party().items.clone();
        assert_eq!(menu.discard_item(bottle).unwrap(), None);
        assert!(menu.apply_item(weapon, usize::MAX).is_err());
        assert_eq!(menu.transform_item(weapon, ingredient).unwrap(), None);
        assert_eq!(menu.transform_item(bottle, weapon).unwrap(), None);
        assert_eq!(menu.party().items, before);

        assert_eq!(
            menu.discard_item(weapon).unwrap(),
            Some(ServiceCue::Confirm)
        );
        assert_eq!(menu.discard_item(weapon).unwrap(), None);
        assert_eq!(menu.apply_item(weapon, 0).unwrap(), None);
        menu.party_mut().items.remove(&item(3));
        assert_eq!(menu.transform_item(bottle, ingredient).unwrap(), None);
        assert!(menu.party().items.contains_key(&item(4)));
    }
}
