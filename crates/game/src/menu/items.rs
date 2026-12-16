use super::*;
use resonance_content::menu_data::{ItemAttention, ItemUse, ItemView};
use symphonia_constants::InventoryTab;
use symphonia_constants::ItemCategory;
use symphonia_constants::ServiceCue;
mod transform;

pub const VISIBLE_ITEMS: usize = 18;

/// Inventory presentation data shared by field and battle menus.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ItemRow {
    pub id: u16,
    pub count: u8,
    pub recent: bool,
    pub urgent: bool,
}

/// The same item policy applies to saved field members and live battle actors.
pub(crate) struct ItemNeeds {
    pub hp: [i64; 2],
    pub tp: [i64; 2],
    pub knocked_out: bool,
    pub physical_ailment: bool,
    pub magical_ailment: bool,
}
impl ItemNeeds {
    pub fn urgent(&self, attention: Option<ItemAttention>) -> bool {
        let low = |[current, maximum]: [i64; 2]| maximum > 0 && current <= (maximum + 2) / 4;
        match attention {
            Some(ItemAttention::LowHp) => low(self.hp),
            Some(ItemAttention::LowTp) => low(self.tp),
            Some(ItemAttention::LowVitals) => low(self.hp) || low(self.tp),
            Some(ItemAttention::Knockout) => self.knocked_out,
            Some(ItemAttention::Ailment) => self.physical_ailment,
            Some(ItemAttention::AllAilments) => self.physical_ailment || self.magical_ailment,
            Some(ItemAttention::MagicalAilment) => self.magical_ailment,
            None => false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Focus {
    Categories,
    List,
    Target,
    Transform(u16),
    Discard(bool),
}
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub enum Description {
    #[default]
    None,
    Category(usize),
    Item(u16),
}
#[derive(Clone)]
pub struct Inventory {
    pub page_fade: u8,
    pub page_closing: bool,
    pub(super) destination: Option<Page>,
    pub category: usize,
    pub row: usize,
    pub first: usize,
    pub scroll: i8,
    pub focus: Focus,
    pub notice: Option<String>,
    pending_discard: Option<u16>,
    pub transform: transform::Transform,
    pub target: usize,
    pub target_all: bool,
    pub target_equipment: bool,
    pub target_preview: usize,
    pub target_ticks: u8,
    pub target_opacity: u8,
    pub target_closing: bool,
    pub description_previous: Description,
    pub description_fade: u8,
    pub description_opacity: u8,
}
impl Default for Inventory {
    fn default() -> Self {
        Self {
            page_fade: 0,
            page_closing: false,
            destination: None,
            category: InventoryTab::Items.index(),
            row: 0,
            first: 0,
            scroll: 0,
            focus: Focus::List,
            notice: None,
            pending_discard: None,
            transform: Default::default(),
            target: 0,
            target_all: false,
            target_equipment: false,
            target_preview: 0,
            target_ticks: 0,
            target_opacity: 0,
            target_closing: false,
            description_previous: Description::None,
            description_fade: 0,
            description_opacity: 255,
        }
    }
}
impl Inventory {
    pub(super) fn clamp(&mut self, length: usize) {
        self.row = self.row.min(length.saturating_sub(1));
        self.first = self
            .first
            .min(self.row / 2 * 2)
            .max((self.row / 2 * 2).saturating_sub(VISIBLE_ITEMS - 2));
    }
}

impl Menu {
    pub(super) fn step_item_preview(&mut self) {
        let target = &mut self.inventory;
        target.target_preview = target.target;
        if target.focus == Focus::Target && target.target_all {
            const PREVIEW_TICKS: u8 = 121;
            target.target_ticks += 1;
            if target.target_ticks == PREVIEW_TICKS {
                target.target_ticks = 0;
                target.target = (target.target + 1)
                    % self
                        .checkpoint
                        .as_ref()
                        .unwrap()
                        .progress()
                        .party
                        .formation
                        .len();
            }
        }
    }

    pub(super) fn fade_item_target(&mut self) {
        let target = &mut self.inventory;
        if !matches!(target.focus, Focus::Target | Focus::Transform(_)) {
            return;
        }
        target.target_opacity = if target.target_closing {
            target.target_opacity.saturating_sub(32)
        } else {
            target.target_opacity.saturating_add(32)
        };
        if target.target_closing && target.target_opacity == 0 {
            if matches!(target.focus, Focus::Transform(_)) {
                target.notice = None;
                target.transform.result = None;
            }
            target.target_closing = false;
            target.focus = Focus::List;
        }
    }

    pub(super) fn fade_item_description(&mut self) {
        let description = self.item_description();
        if description != Description::None {
            let state = &mut self.inventory;
            state.description_opacity = fade_description(
                &mut state.description_fade,
                state.description_previous != description,
            );
        }
    }

    pub(super) fn remember_item_description(&mut self) {
        if self.inventory.description_fade == 0 {
            self.inventory.description_previous = self.item_description();
        }
    }

    pub(super) fn advance_item_page(&mut self) -> bool {
        if self.inventory.page_fade == 255 {
            self.page = self
                .inventory
                .destination
                .take()
                .expect("Items destination");
            match self.page {
                Page::Main => self.return_to_main(),
                Page::Collection => self.open_collection(),
                Page::WorldMap => self.open_world_map(),
                Page::Monsters => {
                    self.monsters = monsters::MonsterList {
                        view: preview::View::open(),
                        ..Default::default()
                    };
                }
                Page::Figurines => {
                    self.figurines = figurines::Figurines {
                        view: preview::View::open(),
                        ..Default::default()
                    };
                }
                Page::Manual => {
                    self.manual = manual::Manual {
                        page_fade: 231 - MAIN_SLIDE_STEP,
                        ..Default::default()
                    };
                }
                Page::Rename => self.advance_rename(),
                _ => unreachable!("unsupported Items transition"),
            }
            return true;
        }
        let state = &mut self.inventory;
        if state.target_closing {
            return false;
        }
        state.page_fade = if state.page_closing {
            state.page_fade.saturating_add(MAIN_SLIDE_STEP)
        } else {
            state.page_fade.saturating_sub(MAIN_SLIDE_STEP)
        };
        if state.page_closing && state.page_fade == 255 {
            state.page_closing = false;
        }
        false
    }

    pub(super) fn open_items(&mut self) {
        let state = &mut self.inventory;
        state.page_fade = 231 - MAIN_SLIDE_STEP;
        state.page_closing = false;
        state.scroll = 0;
        state.destination = None;
        state.target_opacity = 0;
        state.target_closing = false;
        state.description_previous = Description::None;
        state.description_fade = DESCRIPTION_FADE_START;
    }

    pub(super) fn return_to_items(&mut self) {
        self.page = Page::Items;
        self.open_items();
        self.fade_item_description();
    }

    pub(super) fn close_items(&mut self, destination: Page) -> bool {
        if !self.admit_page(destination) {
            return false;
        }
        self.inventory.destination = Some(destination);
        self.inventory.page_closing = true;
        true
    }

    pub fn item_description(&self) -> Description {
        if self.inventory.notice.is_some() {
            return Description::None;
        }
        match self.inventory.focus {
            Focus::Categories => Description::Category(self.inventory.category),
            Focus::List | Focus::Transform(_) => self
                .inventory_items()
                .get(self.inventory.row)
                .copied()
                .map_or(Description::None, Description::Item),
            _ => Description::None,
        }
    }
    pub fn inventory_rows(&self) -> Vec<ItemRow> {
        let party = self.party();
        let data = &self.resources.as_ref().unwrap().data;
        let needs: Vec<_> = party
            .formation
            .iter()
            .map(|key| {
                let member = party.member(key).expect("validated formation member");
                let stats = member.stats(data);
                ItemNeeds {
                    hp: [i64::from(member.hp), i64::from(stats.hp)],
                    tp: [i64::from(member.tp), i64::from(stats.tp)],
                    knocked_out: member.knocked_out(),
                    physical_ailment: member.has_curable_ailment(),
                    magical_ailment: false,
                }
            })
            .collect();
        self.inventory_items()
            .into_iter()
            .map(|id| {
                let key = data.item_ui_key(id).expect("inventory UI handle");
                let item = &data.items[key];
                ItemRow {
                    id,
                    count: party.items[key],
                    recent: party.recent_items.contains(key),
                    urgent: item.field_usable
                        && needs.iter().any(|need| need.urgent(item.attention)),
                }
            })
            .collect()
    }

    pub fn inventory_items(&self) -> Vec<u16> {
        let party = self.party();
        let data = &self.resources.as_ref().unwrap().data;
        let transforming =
            matches!(self.inventory.focus, Focus::Transform(_)) && !self.inventory.target_closing;
        let source: Vec<_> = if self.inventory.category == 0 && !transforming {
            party.recent_items.clone()
        } else {
            party.items.keys().cloned().collect()
        };
        let mut items = source
            .into_iter()
            .filter(|key| {
                if !party.items.contains_key(key) {
                    return false;
                }
                let item = &data.items[key];
                if transforming {
                    item.transforms_to.is_some()
                } else {
                    self.inventory.category == 0
                        || item.inventory_category() == Some(self.inventory.category)
                }
            })
            .map(|key| {
                data.item_ui_handle(&key)
                    .expect("validated inventory catalogue")
            })
            .collect::<Vec<_>>();
        if transforming {
            items.sort_by_key(|&id| {
                let item = data.item_ui(id).expect("item UI handle");
                (
                    item.category,
                    data.item_ui_text(id).ok().map(|text| text.name.as_str()),
                    item.sort_priority(),
                )
            });
        } else {
            self.sort_items(&mut items, self.inventory.category);
        }
        items
    }

    pub(super) fn sort_items(&self, items: &mut [u16], category: usize) {
        if category == 0 {
            return;
        }
        let data = &self.resources.as_ref().unwrap().data;
        let has_figurines = !self.party().figurines.is_empty();
        items.sort_by_key(|&id| {
            let item = &data.item_ui(id).expect("item UI handle");
            let priority = match InventoryTab::ALL.get(category) {
                Some(InventoryTab::Items) => !item.field_usable,
                Some(InventoryTab::KeyItems) => {
                    !(item.view == Some(ItemView::NameEditor)
                        || match item.view {
                            Some(ItemView::FigurineBook) => has_figurines,
                            Some(_) => true,
                            None => false,
                        })
                }
                _ => false,
            };
            (
                priority,
                if category == InventoryTab::KeyItems.index() {
                    ItemCategory::Unclassified
                } else {
                    item.category
                },
                data.item_ui_text(id).ok().map(|text| text.name.as_str()),
                item.sort_priority(),
            )
        });
    }

    pub(super) fn step_items(&mut self, input: Input) -> Option<ServiceCue> {
        self.inventory.scroll = (self.inventory.scroll + self.inventory.scroll.signum()) % 5;
        if self.inventory.scroll != 0
            || (matches!(self.inventory.focus, Focus::Target | Focus::Transform(_))
                && (self.inventory.target_closing || self.inventory.target_opacity < 255))
        {
            return None;
        }
        if input == Some(MenuAction::Details) {
            self.item_statistics = !self.item_statistics;
            return Some(ServiceCue::Navigate);
        }
        use MenuAction::*;
        let [left, right, up, down, page_up, page_down] =
            [Left, Right, Up, Down, PageUp, PageDown].map(|action| input == Some(action));
        let resources = self.resources.as_ref().unwrap().clone();
        let items = self.inventory_items();
        let selected = items.get(self.inventory.row).copied();
        if self.inventory.notice.is_some() {
            if matches!(input, Some(Confirm | Cancel)) {
                if let Some(id) = self.inventory.transform.result {
                    return self.finish_transformation(id);
                }
                self.inventory.notice = None;
                if let Some(id) = self.inventory.pending_discard.take() {
                    let result = self
                        .checkpoint
                        .as_mut()
                        .unwrap()
                        .progress_mut()
                        .party
                        .change_item(
                            &resources.session,
                            resources.data.item_ui_key(id).expect("item UI handle"),
                            -1,
                        )
                        .map(|changed| changed.then_some(ServiceCue::Confirm));
                    return self.item_result(result);
                }
                return Some(ServiceCue::Confirm);
            }
            return None;
        }
        if matches!(input, Some(Cancel | Menu)) {
            match self.inventory.focus {
                Focus::Categories => {
                    self.close_items(Page::Main);
                    self.select_main(Page::Items);
                }
                Focus::List => self.inventory.focus = Focus::Categories,
                Focus::Target => self.inventory.target_closing = true,
                Focus::Transform(_) => self.close_transformation(),
                _ => {
                    self.inventory.focus = Focus::List;
                    self.inventory.clamp(self.inventory_items().len());
                }
            }
            return Some(ServiceCue::Cancel);
        }
        if self.inventory.focus == Focus::List && (matches!(input, Some(PreviousTab | NextTab)))
            || self.inventory.focus == Focus::Categories && (left || right)
        {
            let previous = if self.inventory.focus == Focus::Categories {
                left
            } else {
                input == Some(PreviousTab)
            };
            self.inventory.category = (self.inventory.category + if previous { 8 } else { 1 }) % 9;
            self.inventory.row = 0;
            self.inventory.first = 0;
            return Some(ServiceCue::Navigate);
        }
        match self.inventory.focus {
            Focus::Categories => {
                if down || input == Some(Confirm) {
                    self.inventory.focus = Focus::List;
                    self.inventory.row = 0;
                    self.inventory.first = 0;
                    return Some(ServiceCue::Confirm);
                }
            }
            Focus::Target => {
                let old = self.inventory.target;
                let party = &mut self.checkpoint.as_mut().unwrap().progress_mut().party;
                if up && !self.inventory.target_all {
                    self.inventory.target = old.saturating_sub(1);
                }
                if down && !self.inventory.target_all {
                    self.inventory.target = (old + 1).min(party.formation.len() - 1);
                }
                if left && old >= VISIBLE_PARTY && !self.inventory.target_all {
                    self.inventory.target = old - VISIBLE_PARTY;
                }
                if right
                    && old + VISIBLE_PARTY < party.formation.len()
                    && !self.inventory.target_all
                {
                    self.inventory.target = old + VISIBLE_PARTY;
                }
                if input == Some(Confirm) {
                    let id = selected?;
                    let target = party
                        .member_index(&party.formation[self.inventory.target])
                        .ok()?;
                    let key = resources.data.item_ui_key(id)?.clone();
                    if resources.data.items[&key].view == Some(ItemView::NameEditor) {
                        return Some(if self.open_rename(rename::Origin::Items, target) {
                            ServiceCue::Confirm
                        } else {
                            ServiceCue::Error
                        });
                    }
                    let result = if let Some(kind) = resources.session.items[&key].equipment_kind {
                        let slot = party.members[target].preferred_equipment_slot(kind);
                        if party.members[target].knocked_out() {
                            return Some(ServiceCue::Error);
                        }
                        let equipped = party.members[target].equipment[slot].as_ref() == Some(&key);
                        party
                            .equip_slot(&resources.session, target, slot, Some(&key))
                            .map(|changed| (changed || equipped).then_some(ServiceCue::Confirm))
                            .map_err(|error| error.to_string())
                    } else {
                        party.use_item(&resources.session, &resources.data, &key, target)
                    };
                    if !party.items.contains_key(&key) {
                        self.inventory.target_closing = true;
                    }
                    return self.item_result(if self.inventory.target_all {
                        result.map(|cue| cue.map(|_| ServiceCue::Confirm))
                    } else {
                        result
                    });
                }
                return (old != self.inventory.target).then_some(ServiceCue::Navigate);
            }
            Focus::Discard(yes) => {
                if up || down {
                    self.inventory.focus = Focus::Discard(!yes);
                    return Some(ServiceCue::Navigate);
                }
                if input == Some(Confirm) {
                    self.inventory.focus = Focus::List;
                    if !yes {
                        return Some(ServiceCue::Confirm);
                    }
                    let id = selected?;
                    let message = match (|| -> anyhow::Result<String> {
                        Ok(resources
                            .data
                            .label("discarded")?
                            .replace("%s", &resources.data.item_ui_text(id)?.name))
                    })() {
                        Ok(text) => text,
                        Err(error) => {
                            self.report_failure("Item description unavailable", error);
                            return Some(ServiceCue::Error);
                        }
                    };
                    // Keep the item row visible until the player acknowledges it.
                    self.inventory.pending_discard = Some(id);
                    self.inventory.notice = Some(message);
                    return Some(ServiceCue::Confirm);
                }
            }
            Focus::List | Focus::Transform(_) => {
                let old = self.inventory.row;
                let first = self.inventory.first;
                if page_up && first != 0 {
                    self.inventory.first = first.saturating_sub(VISIBLE_ITEMS);
                    self.inventory.row -= first - self.inventory.first;
                    return Some(ServiceCue::Page);
                }
                if page_down && first + VISIBLE_ITEMS < items.len() {
                    self.inventory.first += VISIBLE_ITEMS;
                    self.inventory.row = (old + VISIBLE_ITEMS).min(items.len() - 1);
                    return Some(ServiceCue::Page);
                }
                if up && old < 2 && self.inventory.focus == Focus::List {
                    self.inventory.focus = Focus::Categories;
                    return Some(ServiceCue::Navigate);
                }
                if left {
                    self.inventory.row = old.saturating_sub(1);
                }
                if right {
                    self.inventory.row = old + 1;
                }
                if up {
                    self.inventory.row = old.saturating_sub(2);
                }
                if down && old + 2 < items.len() {
                    self.inventory.row = old + 2;
                }
                self.inventory.clamp(items.len());
                self.inventory.scroll =
                    (self.inventory.first as isize - first as isize).signum() as i8;
                let selected = items.get(self.inventory.row).copied();
                if input == Some(Alternate) && self.inventory.focus == Focus::List {
                    if selected.is_some_and(|id| {
                        resources.data.item_ui(id).expect("item UI handle").price != 0
                    }) {
                        self.inventory.focus = Focus::Discard(false);
                        return Some(ServiceCue::Confirm);
                    }
                    return Some(ServiceCue::Error);
                }
                if input == Some(Confirm)
                    && let Some(id) = selected
                {
                    if matches!(self.inventory.focus, Focus::Transform(_)) {
                        return Some(self.preview_transformation(id));
                    }
                    let key = resources.data.item_ui_key(id)?;
                    let definition = &resources.data.items[key];
                    if let Some(view) = definition.view.filter(|view| *view != ItemView::NameEditor)
                    {
                        if view == ItemView::FigurineBook && self.party().figurines.is_empty() {
                            return Some(ServiceCue::Error);
                        }
                        let destination = match view {
                            ItemView::NameEditor => unreachable!("name editor selects a target"),
                            ItemView::CollectorsBook => Page::Collection,
                            ItemView::MonsterList => Page::Monsters,
                            ItemView::FigurineBook => Page::Figurines,
                            ItemView::TrainingManual => Page::Manual,
                            ItemView::SylvarantMap | ItemView::TetheallaMap => {
                                self.world_map.world = u8::from(view == ItemView::TetheallaMap);
                                Page::WorldMap
                            }
                        };
                        return Some(if self.close_items(destination) {
                            ServiceCue::Confirm
                        } else {
                            ServiceCue::Error
                        });
                    }
                    match definition.field_use {
                        Some(ItemUse::Recover { party: true, .. }) => {
                            if !self.party().can_use_group_item(
                                &resources.data,
                                resources.data.item_ui_key(id)?,
                            ) {
                                return Some(ServiceCue::Error);
                            }
                            if let Err(error) = resources.data.item_group_prompt() {
                                self.report_failure("Item prompt unavailable", error);
                                return Some(ServiceCue::Error);
                            }
                            self.inventory.focus = Focus::Target;
                        }
                        Some(ItemUse::Transform) => {
                            if let Err(error) = resources.data.item_bottle_count() {
                                self.report_failure("Item prompt unavailable", error);
                                return Some(ServiceCue::Error);
                            }
                            return Some(self.open_transformation(id));
                        }
                        Some(ItemUse::EncounterRate { rate }) => {
                            let notice = match resources.data.label(if rate == 1 {
                                "holy_aura"
                            } else {
                                "dark_aura"
                            }) {
                                Ok(text) => text.to_owned(),
                                Err(error) => {
                                    self.report_failure("Item notice unavailable", error);
                                    return Some(ServiceCue::Error);
                                }
                            };
                            let target = self.member_index();
                            let result = self
                                .checkpoint
                                .as_mut()
                                .unwrap()
                                .progress_mut()
                                .party
                                .use_item(
                                    &resources.session,
                                    &resources.data,
                                    resources.data.item_ui_key(id)?,
                                    target,
                                );
                            if matches!(result, Ok(Some(_))) {
                                self.inventory.notice = Some(notice);
                            }
                            return self.item_result(result);
                        }
                        Some(_) => self.inventory.focus = Focus::Target,
                        None if resources.session.items[key].equipment_kind.is_some() => {
                            self.inventory.focus = Focus::Target
                        }
                        None if definition.view == Some(ItemView::NameEditor) => {
                            self.inventory.focus = Focus::Target
                        }
                        None => return Some(ServiceCue::Error),
                    }
                    if self.inventory.focus == Focus::Target {
                        self.inventory.target_equipment =
                            resources.session.items[key].equipment_kind.is_some();
                        self.inventory.target_all = matches!(
                            definition.field_use,
                            Some(ItemUse::Recover { party: true, .. })
                        );
                        self.inventory.target_closing = false;
                        if self.inventory.target_all {
                            self.inventory.target = 0;
                            self.inventory.target_ticks = 0;
                        }
                        self.inventory.target_preview = self.inventory.target;
                    }
                    return Some(ServiceCue::Confirm);
                }
                return (old != self.inventory.row).then_some(ServiceCue::Navigate);
            }
        }
        None
    }

    fn item_result(&mut self, result: Result<Option<ServiceCue>, String>) -> Option<ServiceCue> {
        match result {
            Ok(Some(cue)) => {
                self.party_changed = true;
                let length = self.inventory_items().len();
                self.inventory.clamp(length);
                if length == 0
                    && !matches!(self.inventory.focus, Focus::Target | Focus::Transform(_))
                {
                    self.inventory.focus = Focus::List;
                }
                Some(cue)
            }
            Ok(None) => Some(ServiceCue::Error),
            Err(error) => {
                self.notice = Some(error);
                Some(ServiceCue::Error)
            }
        }
    }
}
