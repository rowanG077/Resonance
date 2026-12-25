//! Read-only menu statistics. Combat retains its separate derived base.
use resonance_content::menu_data::{Item, MenuData};
use resonance_content::{characters::Key as CharacterKey, items::Key as ItemKey};
use resonance_events::party::{Member, Stats};
use std::collections::BTreeMap;
use symphonia_constants::{EquipmentSlot, StoryFlag};

type BattleRoster = [(resonance_battle::ActorId, CharacterKey)];

#[derive(Clone, Copy, Default)]
pub struct Projection<'a> {
    kills: Option<&'a BTreeMap<CharacterKey, u16>>,
    pending: Option<(&'a BattleRoster, &'a resonance_battle::Ledger)>,
}

impl<'a> Projection<'a> {
    pub fn scaling_unlocked(flags: &std::collections::BTreeSet<u16>) -> bool {
        flags.contains(&StoryFlag::DevilsArmsPreseaPossessionSceneSeen.raw())
    }

    pub fn new(unlocked: bool, kills: &'a BTreeMap<CharacterKey, u16>) -> Self {
        Self {
            kills: unlocked.then_some(kills),
            pending: None,
        }
    }

    pub(crate) fn with_battle(
        mut self,
        roster: &'a BattleRoster,
        ledger: &'a resonance_battle::Ledger,
    ) -> Self {
        self.pending = Some((roster, ledger));
        self
    }

    fn weapon_kills(&self, owner: &CharacterKey) -> u16 {
        let Some(kills) = self.kills else { return 0 };
        let saved = kills.get(owner).copied().unwrap_or_default();
        if let Some((roster, pending)) = self.pending
            && let Some((actor, _)) = roster.iter().find(|(_, member)| member == owner)
        {
            saved
                .saturating_add(pending.achievements[actor].kills)
                .min(5_000)
        } else {
            saved
        }
    }

    fn weapon_bonus(&self, item: &Item, owner: &CharacterKey) -> u16 {
        if item.properties.kills_damage {
            self.weapon_kills(owner)
        } else {
            0
        }
    }

    pub fn member(&self, data: &MenuData, member: &Member) -> Stats {
        let mut stats = member.stats(data);
        let bonus = member.equipment[EquipmentSlot::Weapon.index()]
            .as_ref()
            .and_then(|key| data.items.get(key).ok())
            .map_or(0, |item| self.weapon_bonus(item, &member.character));
        // Combat adds kills after the ordinary 3000-point equipment cap.
        stats.slash = stats.slash.saturating_add(bonus);
        stats.thrust = stats.thrust.saturating_add(bonus);
        stats
    }

    pub fn preview_equipment(
        &self,
        data: &MenuData,
        member: &Member,
        slot: usize,
        item: Option<&ItemKey>,
    ) -> Stats {
        self.member(data, &member.with_equipment(slot, item))
    }

    pub(crate) fn battle_loadout(
        &self,
        session: &resonance_content::session::SessionData,
        member: &Member,
        formation: &[resonance_content::characters::Key],
    ) -> anyhow::Result<crate::battle::party::Loadout> {
        let catalogue = session.catalogue::<resonance_content::characters::Entry>()?;
        let roles = crate::battle::party::native_formation(catalogue, formation)?;
        let mut loadout = crate::battle::party::loadout(member, session)?;
        loadout.attributes.stats = loadout.battle_stats(
            &roles,
            self.kills.is_some(),
            self.weapon_kills(&member.character),
        );
        Ok(loadout)
    }

    /// With no selected wielder, report the static item values.
    pub fn equipment(&self, item: &Item, character: Option<&CharacterKey>) -> [i32; 7] {
        let stats = item.stats;
        let bonus = i32::from(character.map_or(0, |character| self.weapon_bonus(item, character)));
        // The equipment screen consumes its rows in display order.
        [
            i32::from(stats.slash) + bonus,
            i32::from(stats.thrust) + bonus,
            stats.defense.into(),
            stats.intelligence.into(),
            stats.accuracy.into(),
            stats.evasion.into(),
            stats.luck.into(),
        ]
    }
}

pub(crate) fn equipped_stats(
    data: &MenuData,
    member: &Member,
    equipment: &resonance_battle::EquipmentAttributes,
) -> Stats {
    let mut stats = member.stats(data);
    let display = |value: i32| value.clamp(0, i32::from(u16::MAX)) as u16;
    let combat = equipment.stats;
    stats.hp = display(equipment.max_hp);
    stats.tp = equipment.max_tp;
    stats.luck = equipment.luck;
    stats.slash = display(combat.slash);
    stats.thrust = display(combat.thrust);
    stats.defense = display(combat.defense);
    stats.intelligence = display(combat.intelligence);
    stats.accuracy = display(combat.accuracy);
    stats.evasion = display(combat.evasion);
    stats
}
