//! Ordinary victory rewards. The session applies these to its candidate party
//! once, before publishing results; presentation ticks never recalculate them.
use anyhow::{Context, Result, ensure};
use resonance_battle::ActorAvailability;
use resonance_content::{
    arte::Catalogue,
    grade::Benefit,
    menu_data::Title,
    monster::{BonusDrops, Monster},
    session::{MAX_EXPERIENCE, MAX_GALD, SessionData},
};
use resonance_content::{
    characters::Key as CharacterKey, items::Key as ItemKey, titles::Key as TitleKey,
};
use resonance_events::{GameplayRandom, party::Party};
use std::collections::{BTreeMap, BTreeSet};

const GALD_FINDER_PERCENT_RANGE: u32 = 20;

/// One admitted enemy instance, in battle roster order. Excluded encounter
/// categories are removed by the caller before any reward random draws.
#[derive(Debug, Clone)]
pub struct EnemyReward {
    pub monster: resonance_content::monster::Key,
    pub experience: u32,
    pub gald: u32,
    pub drops: [Option<ItemKey>; 2],
    pub drop_chances: [u8; 2],
    pub bonus_drops: BonusDrops,
}

impl EnemyReward {
    pub fn from_monster<P>(
        key: &resonance_content::monster::Key,
        monster: &Monster<P>,
        variant: usize,
    ) -> Result<Self> {
        let stats = monster
            .statistics
            .get(variant)
            .context("missing reward statistics variant")?;
        Ok(Self {
            monster: key.clone(),
            experience: stats.experience,
            gald: stats.gald,
            drops: monster.drops.clone(),
            drop_chances: monster.drop_chances,
            bonus_drops: monster.bonus_drops.clone(),
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItemAward {
    pub item: ItemKey,
    pub count: u16,
    /// The inventory could only accept part or none of this drop.
    pub overflow: bool,
    /// Knowledge is awarded even when the inventory stack is already full.
    pub discoveries: Vec<(resonance_content::monster::Key, usize)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rewards {
    pub experience: u32,
    pub combo_experience: u32,
    pub gald: u32,
    pub items: Vec<ItemAward>,
}

/// Successful Happiness bonuses for an active member.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HappinessAward {
    pub character: CharacterKey,
    pub experience: u32,
    pub gald: u32,
}

/// Floor, equipment and skill reward modifiers. Gald Finder applies last.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RewardModifiers {
    pub floor_experience_double: bool,
    pub floor_gald_double: bool,
    /// Maximum-vital growth for available active members, indexed by character and then HP/TP.
    pub maximum_vital_growth: BTreeMap<CharacterKey, [bool; 2]>,
    /// Local EX72 or partywide EX92 takes precedence over local EX152.
    /// This bonus uses base EXP, excluding combo EXP.
    pub experience_bonus_percent: BTreeMap<CharacterKey, u8>,
    /// Experience bonuses from each admitted member's committed equipment at reward time.
    pub equipment_experience_percent: BTreeMap<CharacterKey, u8>,
    pub item_drop_bonus: u8,
    pub gald_one_and_a_half: bool,
    pub gald_double: bool,
    pub gald_finder: bool,
    /// Best declared Happiness contribution among available active members.
    pub happiness_luck: Option<u16>,
    /// Best declared carrier's luck, independent of active recipient availability.
    pub happiness_recipient_luck: Option<u16>,
    pub happiness_recipients: BTreeSet<CharacterKey>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MaximumVital {
    Hp,
    Tp,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MaximumVitalAward {
    pub character: CharacterKey,
    pub vital: MaximumVital,
    /// Actual base-stat increase after applying the stat cap.
    pub amount: u16,
}

pub struct RewardInput<'a> {
    pub enemies: &'a [EnemyReward],
    pub formation_drops: &'a [BonusDrops],
    pub formation_count: usize,
    pub maximum_combo: u16,
    pub technical_smash_bonus: u8,
    pub level_difference: i8,
    pub modifiers: RewardModifiers,
}

/// A complete reward transaction. Publish the party and random state together.
pub struct Awarded {
    pub party: Party,
    pub random: GameplayRandom,
    pub rewards: Rewards,
    pub advancement: Vec<Advancement>,
    pub maximum_vitals: Vec<MaximumVitalAward>,
    pub happiness: Vec<HappinessAward>,
}

/// Work on owned state so an invalid resource cannot publish partial rewards or random draws.
pub fn award(
    mut party: Party,
    session: &SessionData,
    techniques: &Catalogue,
    titles: &BTreeMap<TitleKey, Title>,
    input: RewardInput<'_>,
    mut random: GameplayRandom,
) -> Result<Awarded> {
    let mut rewards = Rewards::calculate(&input, &mut random)?;
    let benefits = &party.new_game_plus.benefits;
    let (numerator, denominator) = if benefits.contains(&Benefit::HalfExperience) {
        (1, 2)
    } else if benefits.contains(&Benefit::DoubleExperience) {
        (2, 1)
    } else if benefits.contains(&Benefit::TenfoldExperience) {
        (10, 1)
    } else {
        (1, 1)
    };
    rewards.experience = u32::try_from(u64::from(rewards.experience) * numerator / denominator)
        .context("Grade Shop experience overflow")?;
    rewards.combo_experience = combo_experience(rewards.experience, &input)?;
    if benefits.contains(&Benefit::ComboExperience) {
        rewards.experience = 1;
        rewards.combo_experience = rewards
            .combo_experience
            .checked_mul(10)
            .context("Grade Shop combo experience overflow")?;
    }
    let (maximum_vitals, advancement, happiness) =
        rewards.apply(&mut party, session, techniques, titles, &input, &mut random)?;
    Ok(Awarded {
        party,
        random,
        rewards,
        advancement,
        maximum_vitals,
        happiness,
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Advancement {
    /// Persistent character identity, independent of its battle slot.
    pub character: CharacterKey,
    pub levels: u8,
    pub techniques: Vec<resonance_content::arte::document::Key>,
    /// Last learned technique for each gained level.
    pub notices: Vec<resonance_content::arte::document::Key>,
}

/// Each extra formation adds 50%; two halves represent an ordinary battle.
pub(super) fn combined_multiplier_halves(formation_count: usize) -> Result<u32> {
    ensure!(formation_count > 0, "empty reward encounter");
    u32::try_from(formation_count)?
        .checked_add(1)
        .context("combined reward multiplier overflow")
}

/// Apply ordinary drop bonuses before the combined-battle multiplier.
fn drop_chance(base: u8, bonus: u8, item_bonus: u8, multiplier_halves: u32) -> u32 {
    let base = u32::from(base);
    let chance = base + base * u32::from(bonus) / 100 + u32::from(item_bonus);
    (u64::from(chance) * u64::from(multiplier_halves) / 2).min(100) as u32
}

fn succeeds(chance: u32, total: u32, roll: impl FnOnce() -> u32) -> bool {
    chance != 0 && (chance >= total || roll() % total < chance)
}

fn happiness_chance(luck: u16) -> u32 {
    (u32::from(luck) / 20 + 5).min(100)
}

fn item_bonus(modifiers: &RewardModifiers, can_help: bool, random: &mut GameplayRandom) -> u8 {
    let bonus = modifiers.item_drop_bonus;
    if can_help
        && let Some(luck) = modifiers.happiness_luck
        && succeeds(happiness_chance(luck), 100, || random.next_u32())
    {
        bonus.saturating_add(10)
    } else {
        bonus
    }
}

/// Increase and EXP Plus take precedence over the low-HP Tough bonus.
pub(super) fn experience_bonus_percent(increase: bool, tough: bool, hp: i32, maximum: i32) -> u8 {
    if increase {
        10
    } else if tough && maximum > 0 {
        ((3 - (i64::from(hp.max(0)) * 100 / i64::from(maximum)) / 25).max(0) * 5) as u8
    } else {
        0
    }
}

impl Rewards {
    fn add_drop(&mut self, item: &ItemKey, count: u8) -> Result<&mut ItemAward> {
        let index = self
            .items
            .iter()
            .position(|award| &award.item == item)
            .unwrap_or_else(|| {
                self.items.push(ItemAward {
                    item: item.clone(),
                    count: 0,
                    overflow: false,
                    discoveries: Vec::new(),
                });
                self.items.len() - 1
            });
        let award = &mut self.items[index];
        award.count = award
            .count
            .checked_add(u16::from(count))
            .context("victory item quantity overflow")?;
        Ok(award)
    }

    fn bonus_drops(&mut self, input: &RewardInput<'_>, random: &mut GameplayRandom) -> Result<()> {
        let halves = combined_multiplier_halves(input.formation_count)?;
        let chance = |base, bonus| drop_chance(base, input.technical_smash_bonus, bonus, halves);
        for drops in input
            .enemies
            .iter()
            .map(|enemy| &enemy.bonus_drops)
            .chain(input.formation_drops)
        {
            let can_help = drops.values().any(|drop| {
                drop.modifiers
                    && drop.chance > 0
                    && chance(drop.chance, input.modifiers.item_drop_bonus) < 100
            });
            let bonus = item_bonus(&input.modifiers, can_help, random);
            for (item, drop) in drops {
                let percent = if drop.modifiers && drop.chance > 0 {
                    chance(drop.chance, bonus)
                } else {
                    u32::from(drop.chance)
                };
                if succeeds(percent, 100, || random.next_u32()) {
                    self.add_drop(item, drop.count)?;
                }
            }
        }
        Ok(())
    }

    fn calculate(input: &RewardInput<'_>, random: &mut GameplayRandom) -> Result<Self> {
        let &RewardInput {
            enemies,
            formation_count,
            technical_smash_bonus,
            level_difference,
            ref modifiers,
            ..
        } = input;
        let multiplier_halves = combined_multiplier_halves(formation_count)?;
        ensure!(
            (-8..=8).contains(&level_difference)
                && technical_smash_bonus <= 100
                && enemies.iter().all(|enemy| enemy
                    .drops
                    .iter()
                    .zip(enemy.drop_chances)
                    .all(|(item, chance)| item.is_none() || chance <= 100)),
            "invalid victory reward inputs"
        );
        let mut reward = Self {
            experience: 0,
            combo_experience: 0,
            gald: 0,
            items: Vec::new(),
        };
        let drop_bonus = technical_smash_bonus;
        for enemy in enemies {
            let bonus_can_help = (0..2).any(|slot| {
                enemy.drops[slot].is_some()
                    && drop_chance(
                        enemy.drop_chances[slot],
                        drop_bonus,
                        modifiers.item_drop_bonus,
                        multiplier_halves,
                    ) < 100
            });
            let item_bonus = item_bonus(modifiers, bonus_can_help, random);
            for slot in 0..2 {
                if let Some(item) = &enemy.drops[slot]
                    && succeeds(
                        drop_chance(
                            enemy.drop_chances[slot],
                            drop_bonus,
                            item_bonus,
                            multiplier_halves,
                        ),
                        100,
                        || random.next_u32(),
                    )
                {
                    reward
                        .add_drop(item, 1)?
                        .discoveries
                        .push((enemy.monster.clone(), slot));
                }
            }
            reward.experience = reward
                .experience
                .checked_add(enemy.experience)
                .context("victory experience overflow")?;
            reward.gald = reward
                .gald
                .checked_add(enemy.gald)
                .context("victory gald overflow")?;
        }
        for (value, double) in [
            (&mut reward.experience, modifiers.floor_experience_double),
            (&mut reward.gald, modifiers.floor_gald_double),
        ] {
            if double {
                *value = value
                    .checked_mul(2)
                    .context("floor reward multiplier overflow")?;
            }
        }
        if level_difference > 2 {
            let percent = (100 - 10 * (i32::from(level_difference) - 2)).max(50) as u64;
            reward.experience = (u64::from(reward.experience) * percent / 100) as u32;
        }
        // Round down once, before combo, equipment and skill bonuses.
        for value in [&mut reward.experience, &mut reward.gald] {
            *value = (u64::from(*value) * u64::from(multiplier_halves) / 2)
                .try_into()
                .context("combined reward overflow")?;
        }
        reward.combo_experience = combo_experience(reward.experience, input)?;
        if modifiers.gald_double {
            reward.gald = reward
                .gald
                .checked_mul(2)
                .context("Gald reward multiplier overflow")?;
        } else if modifiers.gald_one_and_a_half {
            reward.gald = reward
                .gald
                .checked_add(reward.gald >> 1)
                .context("Gald reward multiplier overflow")?;
        }
        if modifiers.gald_finder
            && reward.gald < MAX_GALD
            && u64::from(reward.gald) * u64::from(GALD_FINDER_PERCENT_RANGE - 1) / 100 != 0
        {
            let percent = u64::from(random.next_u32() % GALD_FINDER_PERCENT_RANGE);
            let bonus = u64::from(reward.gald) * percent / 100;
            let gald = u64::from(reward.gald)
                .checked_add(bonus)
                .context("Gald Finder reward overflow")?;
            reward.gald = gald.min(u64::from(MAX_GALD)) as u32;
        } else {
            reward.gald = reward.gald.min(MAX_GALD);
        }
        Ok(reward)
    }

    /// Roll maximum-vital growth for active members before adding experience.
    fn grow_vitals(
        &self,
        party: &mut Party,
        formation: &[CharacterKey],
        session: &SessionData,
        modifiers: &RewardModifiers,
        random: &mut GameplayRandom,
    ) -> Result<Vec<MaximumVitalAward>> {
        let experience = self.experience.saturating_add(self.combo_experience);
        let mut awards = Vec::new();
        if experience == 0 {
            return Ok(awards);
        }
        for character in formation.iter().take(4) {
            let index = party.member_index(character).map_err(anyhow::Error::msg)?;
            let member = &mut party.members[index];
            let skills = modifiers
                .maximum_vital_growth
                .get(character)
                .copied()
                .unwrap_or_default();
            if member.level >= session.max_level() || member.hp == 0 || member.ailments.petrified {
                continue;
            }
            let level = usize::from(member.level);
            let span = session.experience[level + 1] - session.experience[level];
            // Equal thresholds give no EXP interval for a growth roll.
            if span == 0 {
                continue;
            }
            for (index, enabled) in skills.into_iter().enumerate() {
                let before = member.base_stats[index];
                let gain = if index == 0 {
                    (before / 100) >> 1
                } else {
                    before / 100
                };
                let cap = if index == 0 { 9999 } else { 999 };
                if !enabled || gain == 0 || before >= cap {
                    continue;
                }
                if !succeeds(experience, span, || random.next_u32()) {
                    continue;
                }
                member.base_stats[index] = before.saturating_add(gain).min(cap);
                awards.push(MaximumVitalAward {
                    character: character.clone(),
                    vital: if index == 0 {
                        MaximumVital::Hp
                    } else {
                        MaximumVital::Tp
                    },
                    amount: member.base_stats[index] - before,
                });
            }
        }
        Ok(awards)
    }

    fn apply(
        &mut self,
        party: &mut Party,
        session: &SessionData,
        techniques: &Catalogue,
        titles: &BTreeMap<TitleKey, Title>,
        input: &RewardInput<'_>,
        random: &mut GameplayRandom,
    ) -> Result<(
        Vec<MaximumVitalAward>,
        Vec<Advancement>,
        Vec<HappinessAward>,
    )> {
        let modifiers = &input.modifiers;
        let formation = party.formation.clone();
        for character in &formation {
            party.member_index(character).map_err(anyhow::Error::msg)?;
        }
        let maximum_vitals = self.grow_vitals(party, &formation, session, modifiers, random)?;
        let gald = i32::try_from(self.gald).context("victory gald exceeds session range")?;

        party.add_gald(gald);
        let experience = self.experience.saturating_add(self.combo_experience);
        for (slot, character) in formation.iter().enumerate() {
            let index = party.member_index(character).map_err(anyhow::Error::msg)?;
            let member = &mut party.members[index];
            if member.hp > 0 && !member.ailments.petrified {
                // Equipment and skill bonuses round separately and exclude combo experience.
                let bonus = if slot < 4 {
                    let base = u64::from(self.experience);
                    base * u64::from(
                        modifiers
                            .equipment_experience_percent
                            .get(character)
                            .copied()
                            .unwrap_or_default(),
                    ) / 100
                        + base
                            * u64::from(
                                modifiers
                                    .experience_bonus_percent
                                    .get(character)
                                    .copied()
                                    .unwrap_or_default(),
                            )
                            / 100
                } else {
                    0
                };
                member.experience = (u64::from(member.experience) + u64::from(experience) + bonus)
                    .min(u64::from(MAX_EXPERIENCE)) as u32;
            }
        }
        let mut happiness_awards = Vec::new();
        if let Some(luck) = modifiers.happiness_recipient_luck {
            // Only active recipients with Happiness receive its additional rolls.
            for character in formation.iter().take(4) {
                let index = party.member_index(character).map_err(anyhow::Error::msg)?;
                let member = &party.members[index];
                if member.hp == 0
                    || member.ailments.petrified
                    || !modifiers.happiness_recipients.contains(character)
                {
                    continue;
                }
                let exp_bonus = self.experience / 20;
                let exp_success = exp_bonus != 0
                    && member.experience < MAX_EXPERIENCE
                    && succeeds(happiness_chance(luck), 100, || random.next_u32());
                let exp = if exp_success { exp_bonus } else { 0 };
                if exp_success {
                    let member = &mut party.members[index];
                    member.experience = member.experience.saturating_add(exp).min(MAX_EXPERIENCE);
                }
                let gald_bonus = self.gald / 20;
                let gald_success = gald_bonus != 0
                    && party.gald < MAX_GALD
                    && succeeds(happiness_chance(luck), 100, || random.next_u32());
                let gald = if gald_success { gald_bonus } else { 0 };
                if gald_success {
                    party.add_gald(
                        i32::try_from(gald).context("Happiness Gald exceeds session range")?,
                    );
                }
                if exp_success || gald_success {
                    happiness_awards.push(HappinessAward {
                        character: character.clone(),
                        experience: exp,
                        gald,
                    });
                }
            }
        }
        let mut advancement = Vec::new();
        for (slot, character) in formation.iter().enumerate() {
            let index = party.member_index(character).map_err(anyhow::Error::msg)?;
            let member = &party.members[index];
            let before = member.level;
            if before >= session.max_level()
                || member.experience < session.experience[usize::from(before) + 1]
            {
                continue;
            }
            let growth = titles
                .get(&member.title)
                .context("missing reward title growth")?
                .growth;
            let learned = party
                .gain_experience(
                    session,
                    index,
                    0,
                    growth,
                    |id| {
                        if slot >= 4 {
                            Ok(true)
                        } else {
                            techniques
                                .definition(id)
                                .map(|row| row.learn_on_level_up)
                                .map_err(|error| error.to_string())
                        }
                    },
                    || random.next_u32(),
                )
                .map_err(anyhow::Error::msg)?;
            let levels = party.members[index].level - before;
            if levels != 0 || !learned.techniques.is_empty() {
                advancement.push(Advancement {
                    character: character.clone(),
                    levels,
                    techniques: learned.techniques,
                    notices: learned.notices,
                });
            }
        }
        // Keep the original drop, growth and skill draws independent of additions.
        self.bonus_drops(input, random)?;
        for award in &mut self.items {
            let previous = party.items.get(&award.item).copied().unwrap_or_default();
            let definition = session
                .items
                .get(&award.item)
                .with_context(|| format!("missing awarded item {}", award.item))?;
            let room = party.item_limit(definition).saturating_sub(previous);
            let received = award.count.min(u16::from(room));
            for (monster, slot) in &award.discoveries {
                party.monsters.entry(monster.clone()).or_default().drops[*slot] = true;
            }
            if received > 0 {
                party
                    .change_item(session, &award.item, i32::from(received))
                    .map_err(anyhow::Error::msg)?;
            }
            award.overflow = received < award.count;
        }
        Ok((maximum_vitals, advancement, happiness_awards))
    }
}

/// Technical Smash contributes to both item chances and the EXP bonus.
fn combo_experience(experience: u32, input: &RewardInput<'_>) -> Result<u32> {
    let percent = u64::from(input.maximum_combo) + u64::from(input.technical_smash_bonus);
    u32::try_from(u64::from(experience) * percent / 100)
        .context("victory combo experience overflow")
}

/// Only living, active actors with a nonzero maximum TP receive recovery.
pub fn recover_tp_for_actor(
    current: u16,
    maximum: u16,
    percent_bonus: u8,
    availability: ActorAvailability,
    hp: i32,
) -> Option<u16> {
    (availability == ActorAvailability::Active && hp > 0 && maximum != 0).then(|| {
        let amount = (u32::from(maximum) * (8 + u32::from(percent_bonus)) / 100).max(10);
        (u32::from(current) + amount).min(u32::from(maximum)) as u16
    })
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use resonance_content::session::{CharacterDefinition, ItemDefinition, StatGrowth};
    pub(in crate::battle) fn key<T: resonance_content::resources::Resource>(
        id: u16,
    ) -> resonance_content::resources::Key<T> {
        let name = if matches!(T::FAMILY, "item" | "arte") {
            format!("test-{id:03}")
        } else {
            format!("test-{id}")
        };
        resonance_content::resources::Key::new(format!("{}/{name}", T::ROOT)).unwrap()
    }
    pub(in crate::battle) fn reward_fixture()
    -> (SessionData, Catalogue, BTreeMap<TitleKey, Title>, Party) {
        let session = SessionData {
            rules: None,
            namespace: None,
            experience: vec![0, 0, 10, 30],
            initial: resonance_content::session::NewGameDefaults {
                start_field: key(0),
                start_position: [0.; 3],
                start_heading: 0.,
                start_idle: None,
                new_game_plus_field: key(0),
                members: (1..=9).map(key).collect(),
                formation: vec![key(1)],
                leader: key(1),
                chef: key(1),
                items: BTreeMap::new(),
                gald: 0,
                recipes: BTreeSet::new(),
            },
            items: (0..51)
                .map(|id| {
                    (
                        key(id),
                        ItemDefinition {
                            equipment_kind: None,
                            allowed_characters: resonance_content::items::Characters::Group(
                                resonance_content::items::CharacterGroup::All,
                            ),
                            stack_limit: 20,
                        },
                    )
                })
                .collect(),
            characters: (1..=9)
                .map(|id| {
                    (
                        key(id),
                        CharacterDefinition {
                            costume: key(id),
                            title: key(id),
                            titles: [key(id)].into(),
                            cooking: BTreeMap::new(),
                            ex_skills: [None, None, None, None],
                            ex_gems: [0; 4],
                            compound_ex_skills: BTreeSet::new(),
                            recent_compound_ex_skills: BTreeSet::new(),
                            technique_balance: 0,
                            affinity: 0,
                            level: 1,
                            experience: 8,
                            base_stats: [100, 20, 30, 40, 50, 60, 70],
                            luck: 10,
                            overlimit: 0,
                            equipment: [None, None, None, None, None, None],
                            techniques: BTreeSet::new(),
                            allowed_techniques: vec![key(2), key(1)],
                            shortcuts: [None, None, None, None],
                            growth: std::array::from_fn(|_| StatGrowth {
                                base: 1,
                                random: 1,
                                title_bonus: 0,
                            }),
                            level_techniques: [(2, vec![key(1), key(2)])].into(),
                        },
                    )
                })
                .collect(),
        };
        let techniques = Catalogue::new(
            resonance_content::resources::Catalogue::new((0..3).map(|id| {
                (
                    key(id),
                    resonance_content::arte::document::Entry {
                        skill: None,
                        action: key(id),
                        rules: resonance_content::arte::Definition {
                            learn_on_level_up: id == 1,
                            ..Default::default()
                        },
                        menu: Default::default(),
                        text: Default::default(),
                    },
                )
            }))
            .unwrap(),
            BTreeMap::new(),
        )
        .unwrap();
        let titles = (1..=9)
            .map(|id| {
                (
                    key(id),
                    Title {
                        character: key(id),
                        order: 0,
                        growth: [0; 7],
                        costume: None,
                    },
                )
            })
            .collect();
        let party = Party::new(&session, Default::default()).unwrap();
        (session, techniques, titles, party)
    }

    fn input(enemies: &[EnemyReward]) -> RewardInput<'_> {
        RewardInput {
            enemies,
            formation_drops: &[],
            formation_count: 1,
            maximum_combo: 0,
            technical_smash_bonus: 0,
            level_difference: 0,
            modifiers: Default::default(),
        }
    }

    fn enemy(experience: u32, gald: u32) -> EnemyReward {
        EnemyReward {
            monster: key(36),
            experience,
            gald,
            drops: [None, None],
            drop_chances: [0; 2],
            bonus_drops: Default::default(),
        }
    }

    #[test]
    fn grade_shop_experience_reaches_members_and_stacks_with_encounter_bonuses() {
        let (mut session, techniques, titles, party) = reward_fixture();
        session.experience = vec![0, 0, 100_000, 300_000];
        let enemies = [enemy(101, 100)];
        for (benefit, formations, floor_double, experience, combo, gald) in [
            (None, 1, false, 101, 14, 100),
            (Some(Benefit::HalfExperience), 1, false, 50, 7, 100),
            (Some(Benefit::DoubleExperience), 1, false, 202, 28, 100),
            (Some(Benefit::TenfoldExperience), 1, false, 1010, 141, 100),
            (Some(Benefit::ComboExperience), 1, false, 1, 140, 100),
            (Some(Benefit::HalfExperience), 2, false, 75, 10, 150),
            (Some(Benefit::DoubleExperience), 3, true, 808, 113, 200),
            (Some(Benefit::ComboExperience), 3, true, 1, 560, 200),
        ] {
            let mut party = party.clone();
            party.new_game_plus.benefits = benefit.into_iter().collect();
            let mut request = input(&enemies);
            request.formation_count = formations;
            request.modifiers.floor_experience_double = floor_double;
            request.maximum_combo = 9;
            request.technical_smash_bonus = 5;
            let awarded = award(
                party,
                &session,
                &techniques,
                &titles,
                request,
                GameplayRandom::new(1),
            )
            .unwrap();
            assert_eq!(
                (
                    awarded.rewards.experience,
                    awarded.rewards.combo_experience,
                    awarded.rewards.gald
                ),
                (experience, combo, gald),
                "{benefit:?}, {formations}, {floor_double}"
            );
            assert_eq!(awarded.party.members[0].experience, 8 + experience + combo);
        }
    }

    #[test]
    fn excluded_enemies_award_nothing_and_consume_no_reward_randomness() {
        let (session, techniques, titles, party) = reward_fixture();
        let random = GameplayRandom::new(1);
        let awarded = award(
            party.clone(),
            &session,
            &techniques,
            &titles,
            input(&[]),
            random,
        )
        .unwrap();
        assert_eq!((awarded.rewards.experience, awarded.rewards.gald), (0, 0));
        assert!(awarded.rewards.items.is_empty());
        assert_eq!(awarded.party.gald, party.gald);
        assert_eq!(
            awarded
                .party
                .members
                .iter()
                .map(|member| member.experience)
                .collect::<Vec<_>>(),
            party
                .members
                .iter()
                .map(|member| member.experience)
                .collect::<Vec<_>>()
        );
        assert_eq!(awarded.random, random);
    }

    #[test]
    fn combined_rosters_scale_experience_gald_and_drop_chances() {
        let mut enemies = vec![
            EnemyReward {
                drops: [Some(key(1)), None],
                drop_chances: [50, 0],
                ..enemy(5, 7)
            };
            18
        ];
        enemies[0].experience += 1;
        enemies[0].gald += 1;
        for (formation_count, experience, gald, chance) in [
            (1, 91, 127, 50),
            (2, 136, 190, 75),
            (3, 182, 254, 100),
            (4, 227, 317, 100),
        ] {
            let mut request = input(&enemies);
            request.formation_count = formation_count;
            request.maximum_combo = 20;
            request.modifiers.gald_double = true;
            let mut random = GameplayRandom::new(1);
            let reward = Rewards::calculate(&request, &mut random).unwrap();
            assert_eq!((reward.experience, reward.gald), (experience, gald * 2));
            assert_eq!(reward.combo_experience, experience / 5);
            let mut expected_random = GameplayRandom::new(1);
            let drops = (0..enemies.len())
                .filter(|_| chance == 100 || expected_random.next_u32() % 100 < chance)
                .count();
            assert_eq!(usize::from(reward.items[0].count), drops);
            assert_eq!(reward.items[0].discoveries.len(), drops);
            assert_eq!(random, expected_random);
        }
    }

    #[test]
    fn floor_rewards_compose_with_combined_encounters_equipment_and_combo() {
        let enemies = [EnemyReward {
            drops: [Some(key(1)), None],
            drop_chances: [20, 0],
            ..enemy(91, 127)
        }];
        for (formations, experience, gald, chance) in [(2, 244, 762, 82), (3, 326, 1016, 100)] {
            let mut request = input(&enemies);
            request.formation_count = formations;
            request.level_difference = 3;
            request.maximum_combo = 20;
            request.modifiers.floor_experience_double = true;
            request.modifiers.floor_gald_double = true;
            request.modifiers.gald_double = true;
            request.modifiers.item_drop_bonus = 25 + 10;
            let mut random = GameplayRandom::new(1);
            let reward = Rewards::calculate(&request, &mut random).unwrap();
            assert_eq!((reward.experience, reward.gald), (experience, gald));
            assert_eq!(reward.combo_experience, experience / 5);
            let mut expected_random = GameplayRandom::new(1);
            let dropped = chance == 100 || expected_random.next_u32() % 100 < chance;
            assert_eq!(!reward.items.is_empty(), dropped);
            assert_eq!(random, expected_random);
        }
    }

    #[test]
    fn probability_boundaries_and_luck_have_the_expected_rates() {
        assert_eq!(happiness_chance(0), 5);
        assert_eq!(happiness_chance(100), 10);
        assert_eq!(happiness_chance(u16::MAX), 100);
        assert_eq!(drop_chance(49, 4, 0, 2), 50);
        assert_eq!(drop_chance(100, 100, 0, 2), 100);
        assert_eq!(drop_chance(50, 0, 0, 3), 75);
        assert_eq!(drop_chance(50, 0, 0, 4), 100);
        assert_eq!(drop_chance(0, 0, 0, 4), 0);
        assert_eq!(drop_chance(40, 50, 10, 3), 100);
        assert_eq!(drop_chance(40, 0, 10, 3), 75);
        assert!(!succeeds(0, 100, || 0));
        assert!(succeeds(100, 100, || 99));
        assert!(succeeds(200, 100, || 99));
        assert!(succeeds(20, 100, || 19));
        assert!(!succeeds(20, 100, || 20));
    }

    #[test]
    fn technical_smash_finder_and_happiness_raise_drop_chances() {
        let (session, techniques, titles, party) = reward_fixture();
        for bonus in 0..3 {
            let enemies = [EnemyReward {
                drops: [Some(key(1)), None],
                drop_chances: [if bonus == 0 { 50 } else { 90 }, 0],
                ..enemy(0, 0)
            }];
            let mut request = input(&enemies);
            match bonus {
                0 => request.technical_smash_bonus = 100,
                1 => request.modifiers.item_drop_bonus = 10,
                _ => request.modifiers.happiness_luck = Some(u16::MAX),
            }
            let awarded = award(
                party.clone(),
                &session,
                &techniques,
                &titles,
                request,
                GameplayRandom::new(7),
            )
            .unwrap();
            assert_eq!(awarded.party.items[&key(1)], 1);
            assert_eq!(awarded.rewards.items[0].discoveries, [(key(36), 0)]);
        }
    }

    #[test]
    fn bonuses_preserve_precedence_rounding_caps_and_reserve_eligibility() {
        let (mut session, techniques, titles, mut party) = reward_fixture();
        session.experience = vec![0, 0, 1000, 3000];
        party.formation = vec![key(1), key(2), key(3), key(4), key(5)];
        party.members[1].hp = 0;
        party.members[2].ailments.petrified = true;
        let enemies = [enemy(19, 101)];
        let mut request = input(&enemies);
        request.maximum_combo = 40;
        request.modifiers.experience_bonus_percent = (1..=9).map(|id| (key(id), 10)).collect();
        request.modifiers.equipment_experience_percent = (1..=9).map(|id| (key(id), 50)).collect();
        request
            .modifiers
            .experience_bonus_percent
            .insert(key(4), 15);
        request
            .modifiers
            .equipment_experience_percent
            .insert(key(4), 100);
        request.modifiers.gald_double = true;
        request.modifiers.gald_one_and_a_half = true;
        let awarded = award(
            party,
            &session,
            &techniques,
            &titles,
            request,
            GameplayRandom::new(1),
        )
        .unwrap();
        assert_eq!(awarded.rewards.gald, 202);
        assert_eq!(awarded.rewards.combo_experience, 7);
        assert_eq!(
            awarded
                .party
                .members
                .iter()
                .map(|member| member.experience)
                .collect::<Vec<_>>(),
            [44, 8, 8, 55, 34, 8, 8, 8, 8]
        );
        assert!(awarded.advancement.is_empty());
        assert_eq!(experience_bonus_percent(false, true, i32::MAX, i32::MAX), 0);
        assert_eq!(
            experience_bonus_percent(false, true, i32::MAX / 2, i32::MAX),
            10
        );
        for (hp, expected) in [(1, 15), (249, 15), (250, 10), (500, 5), (750, 0), (1000, 0)] {
            assert_eq!(experience_bonus_percent(false, true, hp, 1000), expected);
            assert_eq!(experience_bonus_percent(true, true, hp, 1000), 10);
        }
    }

    #[test]
    fn level_penalty_combo_and_gald_finder_apply_to_their_base_awards() {
        let (mut session, techniques, titles, mut party) = reward_fixture();
        session.experience = vec![0, 0, 1000, 3000];
        party.formation = vec![key(1)];
        for (level_difference, experience, combo) in [(3, 98, 8), (8, 54, 4)] {
            let enemies = [enemy(109, 101)];
            let mut request = input(&enemies);
            request.maximum_combo = 9;
            request.level_difference = level_difference;
            request.modifiers.gald_one_and_a_half = true;
            request.modifiers.gald_finder = true;
            let awarded = award(
                party.clone(),
                &session,
                &techniques,
                &titles,
                request,
                GameplayRandom::new(3),
            )
            .unwrap();
            assert_eq!(
                (awarded.rewards.experience, awarded.rewards.combo_experience),
                (experience, combo)
            );
            assert!((151..=179).contains(&awarded.rewards.gald));
        }
        let enemies = [enemy(0, 60_000_000)];
        let mut request = input(&enemies);
        request.modifiers.gald_double = true;
        request.modifiers.gald_finder = true;
        let awarded = award(
            party,
            &session,
            &techniques,
            &titles,
            request,
            GameplayRandom::new(3),
        )
        .unwrap();
        assert_eq!(awarded.rewards.gald, MAX_GALD);
        assert_eq!(awarded.party.gald, MAX_GALD);
    }

    #[test]
    fn drops_record_discoveries_even_at_capacity_and_levels_preserve_vitals() {
        let (mut session, techniques, titles, mut party) = reward_fixture();
        party.formation = vec![key(1), key(2), key(3), key(4), key(5)];
        // Future and already learned active techniques need no catalogue row.
        session
            .characters
            .get_mut(&key(1))
            .unwrap()
            .allowed_techniques
            .extend([key(300), key(301)]);
        session
            .characters
            .get_mut(&key(1))
            .unwrap()
            .level_techniques
            .insert(3, vec![key(300)]);
        session
            .characters
            .get_mut(&key(1))
            .unwrap()
            .level_techniques
            .get_mut(&2)
            .unwrap()
            .push(key(301));
        party.members[0].techniques.insert(key(301));
        // Reserve learning uses session level data without battle learning policy.
        session
            .characters
            .get_mut(&key(5))
            .unwrap()
            .allowed_techniques
            .push(key(302));
        session
            .characters
            .get_mut(&key(5))
            .unwrap()
            .level_techniques
            .get_mut(&2)
            .unwrap()
            .push(key(302));
        for member in &mut party.members {
            member.hp = 73;
            member.tp = 12;
        }
        party.members[1].hp = 0;
        party.members[2].ailments.petrified = true;
        party.items.insert(key(1), 20);
        let enemies = [EnemyReward {
            drops: [Some(key(1)), Some(key(50))],
            drop_chances: [100; 2],
            ..enemy(8, 12)
        }];
        // Both slots drop the same item, but only one unit fits.
        let mut near_limit = party.clone();
        near_limit.items.insert(key(1), 19);
        let doubled = [EnemyReward {
            drops: [Some(key(1)), Some(key(1))],
            ..enemies[0].clone()
        }];
        let partial = award(
            near_limit,
            &session,
            &techniques,
            &titles,
            input(&doubled),
            GameplayRandom::new(1),
        )
        .unwrap();
        let [drop] = partial.rewards.items.as_slice() else {
            panic!("identical drops should share one award")
        };
        assert_eq!(
            (drop.count, drop.overflow, partial.party.items[&key(1)]),
            (2, true, 20)
        );
        let awarded = award(
            party,
            &session,
            &techniques,
            &titles,
            input(&enemies),
            GameplayRandom::new(1),
        )
        .unwrap();
        assert_eq!(
            awarded
                .rewards
                .items
                .iter()
                .map(|award| award.overflow)
                .collect::<Vec<_>>(),
            [true, false]
        );
        assert_eq!(awarded.party.items[&key(1)], 20);
        assert_eq!(awarded.party.items[&key(50)], 1);
        assert_eq!(awarded.party.monsters[&key(36)].drops, [true, true]);
        assert!(!awarded.party.monsters[&key(36)].scanned);
        assert_eq!(
            awarded.party.members[0].active_shortcuts(),
            [Some(key(1)), None, None, None]
        );
        assert_eq!(
            awarded.party.members[4].active_shortcuts(),
            [Some(key(2)), Some(key(1)), Some(key(302)), None]
        );
        assert!(!awarded.party.members[0].techniques.contains(&key(300)));
        assert!(awarded.party.members[0].techniques.contains(&key(301)));
        assert_eq!(
            (awarded.party.members[0].hp, awarded.party.members[0].tp),
            (73, 12)
        );
        assert_eq!(
            awarded
                .advancement
                .iter()
                .map(|row| row.character.clone())
                .collect::<Vec<_>>(),
            [
                key::<resonance_content::characters::Entry>(1),
                key::<resonance_content::characters::Entry>(4),
                key::<resonance_content::characters::Entry>(5)
            ]
        );
    }

    #[test]
    fn maximum_vital_growth_skips_flat_intervals_and_final_levels() {
        let (mut session, techniques, titles, mut party) = reward_fixture();
        party.members[0].base_stats[0] = 500;
        let enemies = [enemy(10, 0)];
        for (curve, level, expected) in [
            (vec![0, 0, 0, 100], 1, 2),
            (vec![0, 0, 10, 20], 3, 3),
            (vec![0; 252], 250, 250),
        ] {
            session.experience = curve;
            party.members[0].level = level;
            let mut request = input(&enemies);
            request
                .modifiers
                .maximum_vital_growth
                .insert(key(1), [true; 2]);
            let awarded = award(
                party.clone(),
                &session,
                &techniques,
                &titles,
                request,
                GameplayRandom::new(1),
            )
            .unwrap();
            assert!(awarded.maximum_vitals.is_empty());
            assert_eq!(awarded.party.members[0].level, expected);
        }
    }

    #[test]
    fn happiness_and_maximum_vitals_apply_only_to_eligible_active_members() {
        let (mut session, techniques, titles, mut party) = reward_fixture();
        use resonance_content::menu_data::{
            CharacterExSkills, ExActivation, ExSkill, ExSkillData, ExTendency,
        };
        let (mut rules, _) = crate::battle::party::projection_tests::fixture().unwrap();
        rules.ex_skills = ExSkillData {
            foraging: Default::default(),
            skills: [(
                key(33),
                ExSkill {
                    effects: [resonance_content::menu_data::ExEffect::Happiness].into(),
                    stat_bonuses: vec![],
                    save_point_tp_cost: None,
                    tendency: Some(ExTendency::Technical),
                    activation: ExActivation::BattleEnd,
                },
            )]
            .into(),
            characters: (1..=9)
                .map(|id| {
                    (
                        key(id),
                        CharacterExSkills {
                            levels: std::array::from_fn(|_| std::array::from_fn(|_| key(33))),
                            compounds: Default::default(),
                        },
                    )
                })
                .collect(),
            gem_items: [1, 2, 3, 4, 5].map(key).to_vec(),
        };
        session.rules = Some(std::sync::Arc::new(rules));
        party.bind_rules(&session);
        session.experience = vec![0, 0, 100, 300];
        party.formation = vec![key(1), key(2), key(3), key(4), key(5)];
        party.members[0].base_stats[..2].copy_from_slice(&[9990, 995]);
        party.members[1].hp = 0;
        party.members[2].ailments.petrified = true;
        for member in &mut party.members {
            member.ex_skills[0] = Some(key(33));
        }
        let enemies = [enemy(100, 200)];
        let mut request = input(&enemies);
        request.modifiers.maximum_vital_growth = (1..=9).map(|id| (key(id), [true; 2])).collect();
        request.modifiers.happiness_recipient_luck = Some(u16::MAX);
        request.modifiers.happiness_recipients = (1..=9).map(key).collect();
        let awarded = award(
            party,
            &session,
            &techniques,
            &titles,
            request,
            GameplayRandom::new(1),
        )
        .unwrap();
        assert!(awarded.maximum_vitals.contains(&MaximumVitalAward {
            character: key::<resonance_content::characters::Entry>(1),
            vital: MaximumVital::Hp,
            amount: 9
        }));
        assert!(awarded.maximum_vitals.contains(&MaximumVitalAward {
            character: key::<resonance_content::characters::Entry>(1),
            vital: MaximumVital::Tp,
            amount: 4
        }));
        assert!(
            awarded
                .maximum_vitals
                .iter()
                .all(|row| row.character == key::<resonance_content::characters::Entry>(1))
        );
        assert_eq!(
            awarded
                .happiness
                .iter()
                .map(|row| row.character.clone())
                .collect::<Vec<_>>(),
            [
                key::<resonance_content::characters::Entry>(1),
                key::<resonance_content::characters::Entry>(4)
            ]
        );
        assert!(
            awarded
                .happiness
                .iter()
                .all(|row| row.experience == 5 && row.gald == 10)
        );
        assert_eq!(awarded.party.gald, 220);
        assert_eq!(awarded.party.members[4].experience, 108);
    }

    #[test]
    fn result_tp_caps_actual_recovery_and_requires_a_living_active_actor() {
        assert_eq!(
            recover_tp_for_actor(28, 32, 0, ActorAvailability::Active, 100),
            Some(32)
        );
        assert_eq!(
            recover_tp_for_actor(0, 250, 5, ActorAvailability::Active, 100),
            Some(32)
        );
        for (availability, hp, maximum) in [
            (ActorAvailability::Active, 0, 250),
            (ActorAvailability::Dead, 100, 250),
            (ActorAvailability::Petrified, 100, 250),
            (ActorAvailability::Active, 100, 0),
        ] {
            assert_eq!(recover_tp_for_actor(0, maximum, 5, availability, hp), None);
        }
        assert_eq!(
            recover_tp_for_actor(249, 250, 5, ActorAvailability::Active, 100),
            Some(250)
        );
    }
}
