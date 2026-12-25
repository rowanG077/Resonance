//! Persistent battle records. Transient actors and result tasks never enter saves.
use super::{CharacterKey, Party};
use crate::battle::HuntingSymbol;
use anyhow::{Context, Result, ensure};
use resonance_content::{
    battle_profile::Species,
    library::Library,
    menu_data::{ExTendency, MenuData},
};
use std::collections::BTreeMap;
use symphonia_constants::EquipmentSlot;

// Shared by runtime counters, save recovery and strict validation.
const MAX_BATTLES: u16 = 9_999;
const MAX_ESCAPES: u32 = 99_999;
const MAX_COMBAT_TICKS: u32 = 359_999;
const MAX_GRADE: i32 = super::MAX_GRADE as i32;
const MAX_KILLS: u16 = 5_000;
const MAX_DEATHS_AND_ITEMS: u8 = 250;

/// Combine equipment and single EX tendency before the final balance clamp.
/// Compound EX skills do not contribute tendency.
fn technique_drift(member: &super::Member, data: &MenuData) -> Result<i32> {
    let mut drift = 0i32;
    for id in member.equipment.iter().flatten() {
        drift += i32::from(
            data.items
                .get(id)
                .context("missing battle equipment")?
                .properties
                .technique_drift,
        );
    }
    for id in member.active_skills().iter().flatten() {
        drift += match data
            .ex_skills
            .skills
            .get(id)
            .context("missing battle EX skill")?
            .tendency
        {
            Some(ExTendency::Technical) => -1,
            Some(ExTendency::Strike) => 1,
            None => 0,
        };
    }
    Ok(drift)
}

/// The last 32 enemy spawns in the current session. Empty slots count as Unknown.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SpeciesHistory([Species; 32]);

impl SpeciesHistory {
    pub fn record(&mut self, species: Species) {
        self.0.rotate_right(1);
        self.0[0] = species;
    }

    pub fn count(&self, species: Species) -> u8 {
        self.0.iter().filter(|&&entry| entry == species).count() as u8
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BattleStatistics {
    #[serde(skip)]
    pub species_history: SpeciesHistory,
    /// No previous formation until the first encounter starts.
    pub previous_formation: Option<resonance_content::battle_rules::FormationKey>,
    pub battle_gel_used: bool,
    /// Whether Lloyd entered battle or changed weapons with a non-Wooden Blade.
    pub lloyd_non_wooden_blade_used: bool,
    pub ordinary_escape_used: bool,
    /// Ordinary escapes led by Sheena.
    #[serde(deserialize_with = "super::recovery::number")]
    pub sheena_escapes: u8,
    #[serde(deserialize_with = "super::recovery::number")]
    pub total: u16,
    /// Victories at Hard or Mania difficulty.
    #[serde(deserialize_with = "super::recovery::number")]
    pub hard_victories: u16,
    /// Last field model or encounter group hunted with Presea in slot one.
    pub hunting_symbol: Option<HuntingSymbol>,
    #[serde(deserialize_with = "super::recovery::number")]
    pub hunting_streak: u8,
    #[serde(deserialize_with = "super::recovery::number")]
    pub escaped: u32,
    /// Duration of the most recently completed battle, not a cumulative clock.
    #[serde(deserialize_with = "super::recovery::number")]
    pub combat_ticks: u32,
    /// Zero before a battle.
    #[serde(deserialize_with = "super::recovery::number")]
    pub formation_count: u32,
    /// Signed hundredths, with a cap only on the positive total.
    #[serde(deserialize_with = "super::recovery::number")]
    pub grade: i32,
    #[serde(deserialize_with = "super::recovery::number")]
    pub maximum_combo: u16,
    #[serde(deserialize_with = "super::recovery::number")]
    pub maximum_combo_damage: u32,
    /// One entry per character, independent of current formation order.
    #[serde(deserialize_with = "super::recovery::counts")]
    pub participation: BTreeMap<CharacterKey, u16>,
    #[serde(deserialize_with = "super::recovery::counts")]
    pub kills: BTreeMap<CharacterKey, u16>,
    #[serde(deserialize_with = "super::recovery::counts")]
    pub deaths: BTreeMap<CharacterKey, u8>,
    /// New Game Plus can retain lifetime deaths while resetting title eligibility.
    pub death_this_run: bool,
    #[serde(deserialize_with = "super::recovery::counts")]
    pub items: BTreeMap<CharacterKey, u8>,
    /// Accepted victory voice groups, recorded at confirmation.
    pub victory_groups: u64,
}

impl BattleStatistics {
    pub(super) fn recover(&mut self) {
        self.total = self.total.min(MAX_BATTLES);
        self.hard_victories = self.hard_victories.min(MAX_BATTLES);
        self.escaped = self.escaped.min(MAX_ESCAPES);
        self.combat_ticks = self.combat_ticks.min(MAX_COMBAT_TICKS);
        self.grade = self.grade.min(MAX_GRADE);
        self.hunting_streak = self.hunting_streak.min(self.hunting_limit());
        for count in self.participation.values_mut() {
            *count = (*count).min(MAX_BATTLES);
        }
        for count in self.kills.values_mut() {
            *count = (*count).min(MAX_KILLS);
        }
        for count in self.deaths.values_mut().chain(self.items.values_mut()) {
            *count = (*count).min(MAX_DEATHS_AND_ITEMS);
        }
    }

    /// Apply one actor's ledger to its persistent character. An unused counter stays absent.
    pub fn record_actor_result(
        &mut self,
        character: &CharacterKey,
        kills: u16,
        deaths: u8,
        items: u8,
    ) {
        self.death_this_run |= deaths != 0;
        if kills != 0 {
            let total = self.kills.entry(character.clone()).or_default();
            *total = total.saturating_add(kills).min(MAX_KILLS);
        }
        for (history, count) in [(&mut self.deaths, deaths), (&mut self.items, items)] {
            if count != 0 {
                let total = history.entry(character.clone()).or_default();
                *total = total.saturating_add(count).min(MAX_DEATHS_AND_ITEMS);
            }
        }
    }

    pub(super) fn for_new_game_plus(&self) -> Self {
        Self {
            species_history: SpeciesHistory::default(),
            previous_formation: None,
            battle_gel_used: false,
            lloyd_non_wooden_blade_used: false,
            ordinary_escape_used: false,
            death_this_run: false,
            hunting_symbol: None,
            hunting_streak: 0,
            combat_ticks: 0,
            formation_count: 0,
            ..self.clone()
        }
    }

    pub fn count(&self, member: Option<&CharacterKey>) -> u16 {
        member.map_or(self.total, |key| {
            self.participation.get(key).copied().unwrap_or(0)
        })
    }

    pub(super) fn validate(&self) -> Result<()> {
        ensure!(
            self.total <= MAX_BATTLES
                && self.hard_victories <= MAX_BATTLES
                && self.escaped <= MAX_ESCAPES
                && self.combat_ticks <= MAX_COMBAT_TICKS
                && self.grade <= MAX_GRADE
                && self.hunting_streak <= self.hunting_limit()
                && self.participation.values().all(|&n| n <= MAX_BATTLES)
                && self.kills.values().all(|&n| n <= MAX_KILLS)
                && self.deaths.values().all(|&n| n <= MAX_DEATHS_AND_ITEMS)
                && self.items.values().all(|&n| n <= MAX_DEATHS_AND_ITEMS),
            "invalid saved battle statistics"
        );
        Ok(())
    }

    /// Record an ordinary escape once, before updating the aggregate total.
    pub fn record_ordinary_escape(&mut self, sheena_leads: bool) {
        self.ordinary_escape_used = true;
        if sheena_leads {
            self.sheena_escapes = self.sheena_escapes.saturating_add(1);
        }
    }

    fn hunting_limit(&self) -> u8 {
        match self.hunting_symbol {
            Some(HuntingSymbol::Group(_)) => 5,
            _ => u8::MAX,
        }
    }

    pub fn record_hunt(&mut self, symbol: Option<HuntingSymbol>) {
        // Grouped hunts count repeats, with group zero selected at new game.
        // Unrelated battles and escapes leave the group and repeat count intact.
        self.hunting_streak = match (&symbol, &self.hunting_symbol) {
            (None, Some(HuntingSymbol::Group(_))) => return,
            (None, _) => 0,
            _ if symbol == self.hunting_symbol => self
                .hunting_streak
                .saturating_add(1)
                .min(self.hunting_limit()),
            (Some(HuntingSymbol::Group(0)), None) => 1,
            (Some(HuntingSymbol::Group(_)), _) => 0,
            (Some(HuntingSymbol::Model(_)), _) => 1,
        };
        self.hunting_symbol = symbol;
    }

    pub fn hunting_repeats(&self) -> u8 {
        match self.hunting_symbol {
            Some(HuntingSymbol::Group(_)) => self.hunting_streak,
            _ => self.hunting_streak.saturating_sub(1),
        }
    }

    pub fn record_escape(&mut self) {
        self.record_hunt(None);
        self.escaped = self.escaped.saturating_add(1).min(MAX_ESCAPES);
    }

    pub fn add_grade(&mut self, grade: i32) {
        self.grade = self.grade.saturating_add(grade).min(MAX_GRADE);
    }
}

impl super::Member {
    /// Eternal Apprentice tracks Lloyd's weapon whenever he enters battle or changes it.
    pub fn lloyd_uses_non_wooden_blade(&self, library: &Library) -> Result<bool> {
        let role = library
            .catalogue::<resonance_content::characters::Entry>()?
            .get(&self.character)?
            .native_role;
        if role != Some(symphonia_constants::PartyCharacterId::Lloyd) {
            return Ok(false);
        }
        let wooden = library
            .native_asset_if_bound("item", symphonia_constants::ItemId::WoodenBlade as u32)?;
        Ok(
            match (&self.equipment[EquipmentSlot::Weapon.index()], wooden) {
                (Some(weapon), Some(wooden)) => weapon.as_str() != wooden.key,
                _ => true,
            },
        )
    }

    /// Project the balance once while admitting the battle actor.
    /// Equipment and menu reloads use the activated persistent value.
    pub fn activated_technique_balance(&self, data: &MenuData) -> Result<i8> {
        Ok(
            (i32::from(self.active_balance()) + 2 * technique_drift(self, data)?).clamp(-100, 100)
                as i8,
        )
    }
}

impl Party {
    /// Activate after the entire encounter is prepared.
    /// Keep mutations in the candidate party until the encounter is committed.
    pub fn begin_battle(&mut self, active: &[(CharacterKey, i8)], library: &Library) -> Result<()> {
        ensure!(
            (1..=4).contains(&active.len()),
            "invalid active battle formation"
        );
        let mut participants = Vec::with_capacity(active.len());
        let mut non_wooden_blade = false;
        for (key, balance) in active {
            let index = self.member_index(key).map_err(anyhow::Error::msg)?;
            ensure!(
                (-100..=100).contains(balance)
                    && !participants.iter().any(|(other, _)| *other == index),
                "invalid active battle formation"
            );
            non_wooden_blade |= self.members[index].lloyd_uses_non_wooden_blade(library)?;
            participants.push((index, *balance));
        }
        self.battles.lloyd_non_wooden_blade_used |= non_wooden_blade;
        self.battles.total = self.battles.total.saturating_add(1).min(MAX_BATTLES);
        for (index, balance) in participants {
            let member = &mut self.members[index];
            let count = self
                .battles
                .participation
                .entry(member.character.clone())
                .or_default();
            *count = count.saturating_add(1).min(MAX_BATTLES);
            if let Some(d) = &mut member.doll_progress {
                d.balance = balance;
            } else {
                member.technique_balance = balance;
            }
        }
        self.cooking.full = false;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn battle_history_roundtrips_and_requires_current_fields() -> Result<()> {
        let history = BattleStatistics {
            previous_formation: Some(resonance_content::battle_rules::FormationKey::new(
                "battle/formations/history",
            )?),
            battle_gel_used: true,
            lloyd_non_wooden_blade_used: true,
            ordinary_escape_used: true,
            sheena_escapes: 50,
            victory_groups: (1 << 5) | (1 << 27) | (1 << 54),
            ..Default::default()
        };
        let mut active = history.clone();
        active.species_history.record(Species::Plant);
        for _ in 0..31 {
            active.species_history.record(Species::Beast);
        }
        assert_eq!(active.species_history.count(Species::Plant), 1);
        active.species_history.record(Species::Human);
        assert_eq!(active.species_history.count(Species::Plant), 0);
        assert_eq!(active.species_history.count(Species::Beast), 31);
        let encoded = serde_json::to_value(&active)?;
        let restored: BattleStatistics = serde_json::from_value(encoded.clone())?;
        assert_eq!(restored, history);
        restored.validate()?;
        for field in [
            "battle_gel_used",
            "lloyd_non_wooden_blade_used",
            "ordinary_escape_used",
            "sheena_escapes",
        ] {
            let mut incomplete = encoded.clone();
            incomplete.as_object_mut().unwrap().remove(field);
            assert!(
                serde_json::from_value::<BattleStatistics>(incomplete).is_err(),
                "{field}"
            );
        }
        Ok(())
    }

    #[test]
    fn signed_grade_and_escape_keep_their_caps() {
        let mut records = BattleStatistics::default();
        records.add_grade(-150);
        assert_eq!(records.grade, -150);
        records.grade = 99_999_990;
        records.add_grade(100);
        assert_eq!(records.grade, 99_999_999);
        records.grade = i32::MIN;
        records.validate().unwrap();
        records.add_grade(-22);
        assert_eq!(records.grade, i32::MIN);
        records.add_grade(22);
        assert_eq!(records.grade, i32::MIN + 22);
        records.escaped = 99_999;
        records.record_escape();
        assert_eq!(records.escaped, 99_999);
        records.validate().unwrap();
    }

    #[test]
    fn ordinary_leader_history_caps_independently_of_total_escapes() -> Result<()> {
        let mut history = BattleStatistics {
            sheena_escapes: u8::MAX - 1,
            ..Default::default()
        };
        history.record_ordinary_escape(false);
        assert_eq!(history.sheena_escapes, u8::MAX - 1);
        history.record_ordinary_escape(true);
        history.record_ordinary_escape(true);
        assert_eq!(history.sheena_escapes, u8::MAX);
        assert!(history.ordinary_escape_used);
        assert_eq!(history.escaped, 0);
        history.record_escape();
        assert_eq!(history.escaped, 1);
        history.validate()?;
        Ok(())
    }

    #[test]
    fn weapon_history_remembers_any_non_wooden_blade() -> Result<()> {
        use super::super::native_test_source as source;
        let (_root, library) = source::library_with(|root| {
            source::write(
                root,
                "bindings/items.jsonc",
                &serde_json::json!({"135":source::item(1)}),
            )
        })?;
        let data =
            resonance_content::session::SessionData::load(source::files(&library)?.as_ref())?;
        let mut party = Party::new(&data, Default::default())?;
        let lloyd = [(source::character(1), 0)];
        let member = party
            .member_index(&lloyd[0].0)
            .map_err(anyhow::Error::msg)?;
        party.members[member].equipment[0] = Some(source::item(1));
        party.begin_battle(&lloyd, &library)?;
        assert!(!party.battles.lloyd_non_wooden_blade_used);
        party.members[member].equipment[0] = Some(source::item(2));
        party.begin_battle(&[(source::character(2), 0)], &library)?;
        assert!(!party.battles.lloyd_non_wooden_blade_used);
        party.begin_battle(&lloyd, &library)?;
        party.members[member].equipment[0] = Some(source::item(1));
        party.begin_battle(&lloyd, &library)?;
        assert!(party.battles.lloyd_non_wooden_blade_used);
        Ok(())
    }

    #[test]
    fn hunter_streak_survives_saves_and_resets_on_another_symbol_or_escape() -> Result<()> {
        let mut history = BattleStatistics::default();
        use resonance_content::field::document::ModelKey;
        let symbol = HuntingSymbol::Model(ModelKey::new("models/field/hunting-symbol")?);
        let other = HuntingSymbol::Model(ModelKey::new("models/field/other-symbol")?);
        for _ in 0..4 {
            history.record_hunt(Some(symbol.clone()));
        }
        assert_eq!(
            serde_json::to_value(&history)?["hunting_symbol"],
            "models/field/hunting-symbol"
        );
        let mut history: BattleStatistics = serde_json::from_slice(&serde_json::to_vec(&history)?)?;
        history.record_hunt(Some(symbol.clone()));
        assert_eq!(history.hunting_streak, 5);
        history.record_hunt(Some(symbol.clone()));
        assert_eq!(history.hunting_streak, 6);
        history.record_hunt(Some(other));
        assert_eq!(history.hunting_streak, 1);
        history.record_escape();
        assert_eq!(
            (history.hunting_symbol.as_ref(), history.hunting_streak),
            (None, 0)
        );
        Ok(())
    }

    #[test]
    fn hunter_groups_count_repeats_across_unrelated_encounters() -> Result<()> {
        let mut history = BattleStatistics::default();
        for group in [0, 6, 0] {
            if history.hunting_symbol.is_some() {
                history.record_hunt(Some(HuntingSymbol::Group(group)));
                assert_eq!(history.hunting_streak, 0);
            }
            for _ in 0..3 {
                history.record_hunt(Some(HuntingSymbol::Group(group)));
            }
            history.record_hunt(None);
            history.record_escape();
            history = serde_json::from_slice(&serde_json::to_vec(&history)?)?;
            assert_eq!(history.hunting_repeats(), 3);
            history.record_hunt(Some(HuntingSymbol::Group(group)));
            assert_eq!(history.hunting_repeats(), 4);
            for _ in 0..2 {
                history.record_hunt(Some(HuntingSymbol::Group(group)));
                assert_eq!(history.hunting_repeats(), 5);
            }
        }
        Ok(())
    }
}
