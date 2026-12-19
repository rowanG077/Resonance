use super::*;
use anyhow::{Context, ensure};
use resonance_content::session::{NARIKIRI_KIND, NARIKIRI_SLOT, SessionData};
use symphonia_constants::EquipmentSlot;
use symphonia_constants::ServiceCue;

pub const VISIBLE_EQUIPMENT: usize = 9;
/// Display order; saved parties store the arm slot after both accessories.
pub const SLOTS: [usize; 7] = [
    EquipmentSlot::Weapon.index(),
    EquipmentSlot::Body.index(),
    EquipmentSlot::Head.index(),
    EquipmentSlot::Arm.index(),
    EquipmentSlot::Accessory1.index(),
    EquipmentSlot::Accessory2.index(),
    NARIKIRI_SLOT,
];
pub const LABELS: [&str; 7] = [
    "weapon",
    "body",
    "head",
    "arm",
    "accessory_1",
    "accessory_2",
    "narikiri_doll",
];

pub fn has_battle_forms(session: &SessionData) -> bool {
    session
        .items
        .values()
        .any(|item| item.equipment_kind == Some(NARIKIRI_KIND))
}

pub fn has_distinct_thrust(item: &menu_data::Item) -> bool {
    let [slash, thrust, ..] = item.equipment_stats;
    thrust != 0 && thrust != slash
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize)]
pub enum Focus {
    Character,
    #[default]
    Slots,
    List,
    Optimal {
        thrust: bool,
    },
}
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Equipment {
    #[serde(flatten)]
    pub transition: super::Transition,
    pub focus: Focus,
    pub slot: usize,
    pub row: usize,
    pub first: usize,
    pub scroll: i8,
    pub by_parameter: bool,
    pub statistics: bool,
    /// The model and action bank are fixed when an encounter is prepared.
    #[serde(skip)]
    pub lock_battle_forms: bool,
    pub description_previous: Option<u16>,
    pub description_fade: u8,
    pub description_opacity: u8,
}
impl Default for Equipment {
    fn default() -> Self {
        Self {
            transition: Default::default(),
            focus: Default::default(),
            slot: 0,
            row: 0,
            first: 0,
            scroll: 0,
            by_parameter: false,
            statistics: false,
            lock_battle_forms: false,
            description_previous: None,
            description_fade: 0,
            description_opacity: 255,
        }
    }
}
impl Equipment {
    /// The field menu can change forms. A prepared encounter keeps its original form.
    pub fn slots(&self, session: &SessionData) -> &'static [usize] {
        if !self.lock_battle_forms && has_battle_forms(session) {
            &SLOTS
        } else {
            &SLOTS[..6]
        }
    }

    pub fn opening() -> Self {
        Self {
            transition: super::Transition::opening(),
            description_fade: DESCRIPTION_FADE_START,
            ..Default::default()
        }
    }

    fn reset_list(&mut self) {
        self.row = 0;
        self.first = 0;
        self.scroll = 0;
    }

    /// Update the shared page and commit accepted edits to its party.
    pub fn step_shared(
        &mut self,
        input: Input,
        party: &mut resonance_events::party::Party,
        session: &resonance_content::session::SessionData,
        data: &resonance_content::menu_data::MenuData,
        member: &mut usize,
    ) -> anyhow::Result<Visit> {
        if self.description_fade == 0 {
            self.description_previous = self.selected_item(party, session, data, *member);
        }
        let visit = self.advance(input, party, session, data, member)?;
        let selected = self.selected_item(party, session, data, *member);
        self.description_opacity = fade_description(
            &mut self.description_fade,
            self.description_previous != selected,
        );
        Ok(visit)
    }

    fn selected_item(
        &self,
        party: &resonance_events::party::Party,
        session: &resonance_content::session::SessionData,
        data: &resonance_content::menu_data::MenuData,
        character: usize,
    ) -> Option<u16> {
        let member = selected_member(party, character).ok()?;
        match self.focus {
            Focus::Slots => party.members[member]
                .equipped(*self.slots(session).get(self.slot)?)
                .and_then(|key| data.item_ui_handle(key).ok()),
            Focus::List => equipment_items_for(party, session, data, member, self)
                .get(self.row)
                .copied(),
            _ => None,
        }
    }

    fn advance(
        &mut self,
        input: Input,
        party: &mut resonance_events::party::Party,
        session: &resonance_content::session::SessionData,
        data: &resonance_content::menu_data::MenuData,
        member: &mut usize,
    ) -> anyhow::Result<Visit> {
        let action = input;
        let left = action == Some(MenuAction::Left);
        let right = action == Some(MenuAction::Right);
        let up = action == Some(MenuAction::Up);
        let down = action == Some(MenuAction::Down);
        let page_up = matches!(action, Some(MenuAction::PageUp | MenuAction::PreviousTab));
        let page_down = matches!(action, Some(MenuAction::PageDown | MenuAction::NextTab));
        let old_character = *member;
        let old_member = selected_member(party, *member)?;
        let old_equipment = party.members[old_member].equipment.clone();
        let slots = self.slots(session);
        let slot = *slots.get(self.slot).context("equipment slot unavailable")?;
        let old_item = party.members[old_member].equipped(slot).cloned();

        let transition = self.transition.advance();
        if self.transition.page_closing {
            return Ok(Visit {
                closed: transition == TransitionStatus::Closed,
                ..Default::default()
            });
        }
        self.scroll = (self.scroll + self.scroll.signum()) % 5;

        if action == Some(MenuAction::Details)
            && transition == TransitionStatus::Ready
            && self.scroll == 0
        {
            self.statistics = !self.statistics;
            return Ok(Visit {
                cue: Some(ServiceCue::Navigate),
                ..Default::default()
            });
        }

        if action == Some(MenuAction::Cancel) {
            match self.focus {
                Focus::Character => self.transition.close(),
                Focus::Slots | Focus::Optimal { .. } => self.focus = Focus::Character,
                Focus::List => {
                    self.focus = Focus::Slots;
                    self.reset_list();
                }
            }
            return Ok(Visit {
                cue: Some(ServiceCue::Cancel),
                ..Default::default()
            });
        }

        if matches!(self.focus, Focus::Character | Focus::Slots)
            && (page_up || page_down || self.focus == Focus::Character && (left || right))
        {
            let count = party.formation.len();
            ensure!(count != 0, "equipment page has no party members");
            let back = page_up || self.focus == Focus::Character && left;
            for _ in 0..count {
                *member = (*member + if back { count.saturating_sub(1) } else { 1 }) % count;
                let selected = selected_member(party, *member)?;
                if !party.members[selected].knocked_out() {
                    break;
                }
            }
            self.reset_list();
            let changed = old_character != *member;
            return Ok(Visit {
                cue: changed.then_some(ServiceCue::Navigate),
                ..Default::default()
            });
        }

        let mut cue = None;
        match self.focus {
            Focus::Character => {
                if action == Some(MenuAction::Menu) {
                    let native = session
                        .namespace
                        .as_ref()
                        .map(|library| {
                            Ok::<_, anyhow::Error>(
                                library
                                    .catalogue::<resonance_content::characters::Entry>()?
                                    .get(&party.members[old_member].character)?
                                    .native_role,
                            )
                        })
                        .transpose()?
                        .flatten();
                    if native == Some(resonance_content::overworld::PartyCharacter::Lloyd) {
                        self.focus = Focus::Optimal { thrust: false };
                        cue = Some(ServiceCue::Navigate);
                    } else {
                        let before = party.members[old_member].equipment.clone();
                        party.optimize_equipment(session, data, old_member, false)?;
                        cue = (party.members[old_member].equipment != before)
                            .then_some(ServiceCue::Navigate);
                    }
                } else if action == Some(MenuAction::Confirm) || up || down {
                    self.focus = Focus::Slots;
                    self.slot = if up { slots.len() - 1 } else { 0 };
                    self.reset_list();
                    cue = Some(if action == Some(MenuAction::Confirm) {
                        ServiceCue::Confirm
                    } else {
                        ServiceCue::Navigate
                    });
                }
            }
            Focus::Optimal { thrust } => {
                if up || down {
                    self.focus = Focus::Optimal { thrust: !thrust };
                    cue = Some(ServiceCue::Navigate);
                } else if action == Some(MenuAction::Confirm) {
                    let before = party.members[old_member].equipment.clone();
                    party.optimize_equipment(session, data, old_member, thrust)?;
                    cue = (party.members[old_member].equipment != before)
                        .then_some(ServiceCue::Navigate);
                }
            }
            Focus::Slots | Focus::List => {
                if action == Some(MenuAction::Menu) {
                    self.by_parameter = !self.by_parameter;
                    cue = Some(ServiceCue::Navigate);
                } else if self.focus == Focus::Slots {
                    if action == Some(MenuAction::Alternate) {
                        if self.slot == 0
                            || old_item.is_none()
                            || party.members[old_member].knocked_out()
                        {
                            cue = Some(ServiceCue::Error);
                        } else {
                            party.equip_slot(session, old_member, slot, None)?;
                            self.reset_list();
                            cue = Some(ServiceCue::Navigate);
                        }
                    } else if action == Some(MenuAction::Confirm) {
                        let items = equipment_items_for(party, session, data, old_member, self);
                        if items.is_empty() || party.members[old_member].knocked_out() {
                            cue = Some(ServiceCue::Error);
                        } else {
                            self.focus = Focus::List;
                            self.reset_list();
                            cue = Some(ServiceCue::Confirm);
                        }
                    } else if up || down {
                        if up && self.slot == 0 || down && self.slot == slots.len() - 1 {
                            self.focus = Focus::Character;
                        } else if up {
                            self.slot -= 1;
                        } else {
                            self.slot += 1;
                        }
                        self.reset_list();
                        cue = Some(ServiceCue::Navigate);
                    }
                } else {
                    let items = equipment_items_for(party, session, data, old_member, self);
                    if action == Some(MenuAction::Confirm) {
                        if let Some(&id) = items.get(self.row) {
                            party.equip_slot(
                                session,
                                old_member,
                                slot,
                                Some(
                                    data.item_ui_key(id)
                                        .context("selected equipment is unavailable")?,
                                ),
                            )?;
                            self.focus = Focus::Slots;
                            self.reset_list();
                            cue = Some(ServiceCue::Confirm);
                        } else {
                            cue = Some(ServiceCue::Error);
                        }
                    } else {
                        let old = self.row;
                        let first = self.first;
                        if up {
                            self.row = self.row.saturating_sub(1);
                        } else if down {
                            self.row = (self.row + 1).min(items.len().saturating_sub(1));
                        } else if page_up && first > 0 {
                            self.first = first.saturating_sub(VISIBLE_EQUIPMENT);
                            self.row -= first - self.first;
                            cue = Some(ServiceCue::Page);
                        } else if page_down && first + VISIBLE_EQUIPMENT < items.len() {
                            self.first += VISIBLE_EQUIPMENT;
                            self.row = (self.row + VISIBLE_EQUIPMENT).min(items.len() - 1);
                            cue = Some(ServiceCue::Page);
                        }
                        self.first = self
                            .first
                            .min(self.row)
                            .max(self.row.saturating_sub(VISIBLE_EQUIPMENT - 1));
                        if cue.is_none() && self.first != first {
                            self.scroll = (self.first as isize - first as isize).signum() as i8;
                        }
                        if cue.is_none() && old != self.row {
                            cue = Some(ServiceCue::Navigate);
                        }
                    }
                }
            }
        }
        let changed = old_equipment != party.members[old_member].equipment
            || old_item.as_ref() != party.members[old_member].equipped(slot);
        Ok(Visit {
            cue,
            changed,
            closed: false,
        })
    }
}

fn selected_member(
    party: &resonance_events::party::Party,
    character: usize,
) -> anyhow::Result<usize> {
    let owner = party
        .formation
        .get(character)
        .context("equipment page character is absent")?;
    party.member_index(owner).map_err(anyhow::Error::msg)
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Visit {
    pub cue: Option<ServiceCue>,
    pub changed: bool,
    pub closed: bool,
}

/// Borrowed data used by the field and battle renderers.  Keeping the page
/// view here makes both owners consume the same cursor/equipment projection.
#[derive(Clone)]
pub struct Page<'a> {
    pub state: &'a Equipment,
    pub party: &'a resonance_events::party::Party,
    pub session: &'a resonance_content::session::SessionData,
    pub data: &'a resonance_content::menu_data::MenuData,
    pub character: usize,
    pub stats: super::stats::Projection<'a>,
    pub battle: Option<BattleStats<'a>>,
}

#[derive(Clone, Copy)]
pub struct BattleStats<'a> {
    pub actor: &'a resonance_battle::Actor,
    /// Committed equipment and base stats, before this menu's draft edits.
    pub committed: &'a resonance_events::party::Member,
    /// Saved battle formation, including temporarily absent members.
    pub formation: &'a [resonance_content::characters::Key],
}
impl<'a> Page<'a> {
    pub fn current_member(&self) -> anyhow::Result<&'a resonance_events::party::Member> {
        match self.battle {
            Some(battle) => Ok(battle.committed),
            None => Ok(&self.party.members[self.member_index()?]),
        }
    }

    pub fn current_stats(&self) -> anyhow::Result<resonance_events::party::Stats> {
        let member = self.current_member()?;
        Ok(match self.battle {
            Some(battle) => {
                super::stats::equipped_stats(self.data, member, &battle.actor.equipment)
            }
            None => self.stats.member(self.data, member),
        })
    }

    pub fn preview_stats(
        &self,
        slot: usize,
        item: u16,
    ) -> anyhow::Result<resonance_events::party::Stats> {
        let index = self.member_index()?;
        let item = if item == 0 {
            None
        } else {
            Some(
                self.data
                    .item_ui_key(item)
                    .context("selected equipment is unavailable")?,
            )
        };
        let preview = self.party.preview_loadout(index, slot, item);
        match self.battle {
            Some(battle) => {
                let loadout = self.stats.battle_loadout(
                    self.session,
                    self.data,
                    &preview,
                    battle.formation,
                )?;
                Ok(super::stats::equipped_stats(
                    self.data,
                    &preview,
                    &loadout.attributes,
                ))
            }
            None => Ok(self.stats.member(self.data, &preview)),
        }
    }

    pub fn member_index(&self) -> anyhow::Result<usize> {
        selected_member(self.party, self.character)
    }
    pub fn items(&self) -> Vec<u16> {
        self.member_index().map_or_else(
            |_| Vec::new(),
            |member| equipment_items_for(self.party, self.session, self.data, member, self.state),
        )
    }

    pub fn character_name(&self) -> &'a str {
        self.member_index()
            .ok()
            .and_then(|index| self.party.members[index].display_name(self.data))
            .unwrap_or("")
    }
}

pub fn equipment_items_for(
    party: &resonance_events::party::Party,
    session: &resonance_content::session::SessionData,
    data: &resonance_content::menu_data::MenuData,
    member: usize,
    state: &Equipment,
) -> Vec<u16> {
    let Some(&slot) = state.slots(session).get(state.slot) else {
        return Vec::new();
    };
    let mut items: Vec<_> = party
        .items
        .keys()
        .chain(party.transferable_dolls().map(|(key, _)| key))
        .filter(|id| {
            session
                .items
                .get(*id)
                .is_some_and(|item| item.fits_slot(&party.members[member].character, slot))
        })
        .filter_map(|id| data.item_ui_handle(id).ok())
        .collect();
    let name = |id: u16| data.item_ui_text(id).ok().map(|text| text.name.as_str());
    items.sort_by(|a_id, b_id| {
        let a = data.item_ui(*a_id).expect("listed equipment");
        let b = data.item_ui(*b_id).expect("listed equipment");
        if state.by_parameter {
            let stat = if state.slot == 0 { 0 } else { 2 };
            b.equipment_stats[stat].cmp(&a.equipment_stats[stat])
        } else {
            a.category.cmp(&b.category)
        }
        .then_with(|| name(*a_id).cmp(&name(*b_id)))
        .then_with(|| a.sort_priority().cmp(&b.sort_priority()))
    });
    items
}

impl Menu {
    pub fn equipment_items(&self) -> Vec<u16> {
        let resources = self.resources.as_ref().unwrap();
        let member = self.member_index();
        equipment_items_for(
            self.party(),
            &resources.session,
            &resources.data,
            member,
            &self.equipment,
        )
    }

    pub fn equipment_item(&self) -> Option<u16> {
        let resources = self.resources.as_ref()?;
        self.equipment.selected_item(
            self.party(),
            &resources.session,
            &resources.data,
            self.character,
        )
    }

    pub(super) fn step_equipment(&mut self, input: Input) -> Option<ServiceCue> {
        let resources = self.resources.as_ref()?;
        self.equipment.statistics = self.item_statistics;
        let result = self.equipment.step_shared(
            input,
            &mut self.checkpoint.as_mut()?.progress_mut().party,
            &resources.session,
            &resources.data,
            &mut self.character,
        );
        self.item_statistics = self.equipment.statistics;
        match result {
            Ok(visit) => {
                self.party_changed |= visit.changed;
                if self.equipment.transition.page_closing {
                    self.select_main(super::Page::Equip);
                }
                if visit.closed {
                    self.return_to_main();
                }
                visit.cue
            }
            Err(error) => {
                self.notice = Some(error.to_string());
                Some(ServiceCue::Error)
            }
        }
    }
}
