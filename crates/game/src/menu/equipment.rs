use anyhow::Context;
use resonance_battle::{Actor, ActorId, Battle};
use resonance_content::characters::Key as CharacterKey;
use resonance_content::menu_data;
use resonance_content::session::{NARIKIRI_KIND, NARIKIRI_SLOT, SessionData};
use resonance_events::party::{Member, Party, Stats};
use symphonia_constants::EquipmentSlot;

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

/// The two optimization choices only apply to the dual-sword role. A mod
/// can replace the character's key while keeping the original role.
pub fn offers_thrust(session: &SessionData, member: &Member) -> anyhow::Result<bool> {
    let Some(library) = &session.namespace else {
        return Ok(false);
    };
    let role = library
        .catalogue::<resonance_content::characters::Entry>()?
        .get(&member.character)?
        .native_role;
    Ok(role == Some(resonance_content::overworld::PartyCharacter::Lloyd))
}

/// The field menu can change forms. A prepared encounter keeps its original form.
pub fn slot_count(session: &SessionData, battle: bool) -> usize {
    NARIKIRI_SLOT + usize::from(!battle && has_battle_forms(session))
}

pub(super) fn check_slot(session: &SessionData, battle: bool, slot: usize) -> anyhow::Result<()> {
    // Ordinary slots never need to scan the item catalogue for battle forms.
    anyhow::ensure!(
        slot < NARIKIRI_SLOT || slot < slot_count(session, battle),
        "unavailable equipment slot"
    );
    Ok(())
}

pub(super) fn selected_member(party: &Party, character: usize) -> anyhow::Result<usize> {
    let owner = party
        .formation
        .get(character)
        .context("equipment page character is absent")?;
    party.member_index(owner).map_err(anyhow::Error::msg)
}

/// One immutable sample of the field party or the encounter's equipment draft.
#[derive(Clone)]
pub struct Page<'a> {
    pub party: &'a Party,
    pub session: &'a SessionData,
    pub data: &'a menu_data::MenuData,
    pub character: usize,
    pub stats: super::stats::Projection<'a>,
    pub battle: Option<BattleStats<'a>>,
}

#[derive(Clone, Copy)]
pub struct BattleStats<'a> {
    pub battle: &'a Battle,
    pub actors: &'a [(ActorId, CharacterKey)],
    /// Equipment and full formation before this menu's draft edits.
    pub committed: &'a Party,
}

impl<'a> BattleStats<'a> {
    fn actor(&self, member: &Member) -> Option<&'a Actor> {
        let (id, _) = self
            .actors
            .iter()
            .find(|(_, key)| key == &member.character)?;
        self.battle.actors().get(id.index())
    }
}

impl<'a> Page<'a> {
    pub fn for_menu(
        menu: &'a super::Menu,
        combat: Option<super::techniques::Context<'a>>,
    ) -> anyhow::Result<Self> {
        menu.resources.as_ref().context("missing equipment data")?;
        anyhow::ensure!(menu.has_party(), "missing equipment party");
        Ok(Self::for_roster(menu, menu.tech_page_for(combat)))
    }

    /// A painter borrows the same roster after the controller returns its draft.
    pub fn for_roster(menu: &super::Menu, roster: super::techniques::Page<'a>) -> Self {
        let (stats, battle) = match roster.context {
            super::techniques::Context::Battle {
                battle,
                actors,
                committed,
                stats,
                ..
            } => (
                stats,
                Some(BattleStats {
                    battle,
                    actors,
                    committed,
                }),
            ),
            _ => {
                let unlocked = menu.checkpoint.as_ref().is_some_and(|checkpoint| {
                    super::stats::Projection::scaling_unlocked(&checkpoint.progress().event_flags)
                });
                (
                    super::stats::Projection::new(unlocked, &roster.party.battles.kills),
                    None,
                )
            }
        };
        Self {
            party: roster.party,
            session: roster.session,
            data: roster.data,
            character: menu.character,
            stats,
            battle,
        }
    }

    pub fn member(&self) -> anyhow::Result<&'a Member> {
        Ok(&self.party.members[self.member_index()?])
    }

    pub(super) fn eligible(&self) -> anyhow::Result<bool> {
        let member = self.member()?;
        Ok(!member.knocked_out()
            && self
                .battle
                .is_none_or(|battle| battle.actor(member).is_some()))
    }

    pub fn current_member(&self) -> anyhow::Result<&'a Member> {
        let member = self.member()?;
        if let Some(battle) = self.battle
            && battle.actor(member).is_some()
        {
            return battle
                .committed
                .member(&member.character)
                .context("missing committed equipment owner");
        }
        Ok(member)
    }

    pub fn current_stats(&self) -> anyhow::Result<Stats> {
        let member = self.current_member()?;
        Ok(match self.battle.and_then(|battle| battle.actor(member)) {
            Some(actor) => super::stats::equipped_stats(self.data, member, &actor.equipment),
            None => self.stats.member(self.data, member),
        })
    }

    pub fn preview_stats(&self, slot: usize, item: u16) -> anyhow::Result<Stats> {
        let item = if item == 0 {
            None
        } else {
            Some(
                self.data
                    .item_ui_key(item)
                    .context("selected equipment is unavailable")?,
            )
        };
        self.preview_item(slot, item)
    }

    pub(super) fn preview_item(
        &self,
        slot: usize,
        item: Option<&resonance_content::items::Key>,
    ) -> anyhow::Result<Stats> {
        check_slot(self.session, self.battle.is_some(), slot)?;
        let preview = self.party.preview_loadout(self.member_index()?, slot, item);
        self.projected_stats(&preview)
    }

    pub(super) fn projected_stats(&self, member: &Member) -> anyhow::Result<Stats> {
        match self.battle {
            Some(battle) if battle.actor(member).is_some() => {
                let loadout = self.stats.battle_loadout(
                    self.session,
                    self.data,
                    member,
                    &battle.committed.formation,
                )?;
                Ok(super::stats::equipped_stats(
                    self.data,
                    member,
                    &loadout.attributes,
                ))
            }
            _ => Ok(self.stats.member(self.data, member)),
        }
    }

    pub fn member_index(&self) -> anyhow::Result<usize> {
        selected_member(self.party, self.character)
    }

    pub fn items(&self, slot: usize, by_parameter: bool) -> anyhow::Result<Vec<u16>> {
        check_slot(self.session, self.battle.is_some(), slot)?;
        Ok(equipment_items_for(
            self.party,
            self.session,
            self.data,
            self.member_index()?,
            slot,
            by_parameter,
        ))
    }
}

pub fn equipment_items_for(
    party: &Party,
    session: &SessionData,
    data: &menu_data::MenuData,
    member: usize,
    slot: usize,
    by_parameter: bool,
) -> Vec<u16> {
    let Some(wearer) = party.members.get(member) else {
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
                .is_some_and(|item| item.fits_slot(&wearer.character, slot))
        })
        .filter_map(|id| data.item_ui_handle(id).ok())
        .collect();
    let name = |id: u16| data.item_ui_text(id).ok().map(|text| text.name.as_str());
    items.sort_by(|a_id, b_id| {
        let a = data.item_ui(*a_id).expect("listed equipment");
        let b = data.item_ui(*b_id).expect("listed equipment");
        if by_parameter {
            let stat = if slot == EquipmentSlot::Weapon.index() {
                0
            } else {
                2
            };
            b.equipment_stats[stat].cmp(&a.equipment_stats[stat])
        } else {
            a.category.cmp(&b.category)
        }
        .then_with(|| name(*a_id).cmp(&name(*b_id)))
        .then_with(|| a.sort_priority().cmp(&b.sort_priority()))
    });
    items
}
