//! Ordinary victory rewards. The session applies these to its candidate party
//! once, before publishing results; presentation ticks never recalculate them.
use super::results::ResultNotice;
use crate::prelude::*;
use resonance_battle::ActorAvailability;
use resonance_content::{characters::Key as CharacterKey, items::Key as ItemKey};
use resonance_content::{
    grade::Benefit,
    monster::{BonusDrop, BonusDrops, Monster},
    session::{MAX_EXPERIENCE, MAX_GALD},
};
use resonance_events::GameplayRandom;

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

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Rewards {
    pub experience: u32,
    pub combo_experience: u32,
    pub gald: u32,
    pub items: Vec<ItemAward>,
}

/// All reward traits from one committed loadout. Equipment and skill
/// percentages round separately and exclude combo EXP.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MemberBonuses {
    pub equipment_percent: u8,
    /// Local EX72 or partywide EX92 takes precedence over local EX152.
    pub skill_percent: u8,
    /// Only available active members can grow their HP and TP.
    pub vital_growth: [bool; 2],
    pub happiness: bool,
}

/// Floor, equipment and skill reward modifiers. Gald Finder applies last.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RewardModifiers {
    pub floor_experience_double: bool,
    pub floor_gald_double: bool,
    pub members: BTreeMap<CharacterKey, MemberBonuses>,
    pub item_drop_bonus: u8,
    pub gald_one_and_a_half: bool,
    pub gald_double: bool,
    pub gald_finder: bool,
    /// Best declared Happiness contribution among available active members.
    pub happiness_luck: Option<u16>,
    /// Best declared carrier's luck, independent of active recipient availability.
    pub happiness_recipient_luck: Option<u16>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub enum MaximumVital {
    Hp,
    Tp,
}

pub struct RewardInput<'a> {
    pub enemies: Vec<&'a EnemyReward>,
    pub formation_drops: &'a [BonusDrops],
    pub formation_count: usize,
    pub maximum_combo: u16,
    pub technical_smash_bonus: u8,
    pub level_difference: i8,
    pub modifiers: RewardModifiers,
}

impl<'a> RewardInput<'a> {
    /// Keep a roster of references in combat order. Both ordinary rolls and
    /// bonus rolls see the same eligibility snapshot without copying drops.
    pub fn new(enemies: impl IntoIterator<Item = &'a EnemyReward>) -> Self {
        Self {
            enemies: enemies.into_iter().collect(),
            formation_drops: &[],
            formation_count: 1,
            maximum_combo: 0,
            technical_smash_bonus: 0,
            level_difference: 0,
            modifiers: Default::default(),
        }
    }
}

/// A complete reward transaction. Publish the party and random state together.
pub struct Awarded {
    pub party: Party,
    pub random: GameplayRandom,
    pub rewards: Rewards,
    /// Capped growth, Happiness EXP/Gald, learned techniques and levels in display order.
    pub notices: Vec<ResultNotice>,
}

/// Work on owned state so an invalid resource cannot publish partial rewards or random draws.
pub fn award(
    party: Party,
    session: &SessionData,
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
    let mut awarded = Awarded {
        party,
        random,
        rewards,
        notices: Vec::new(),
    };
    let mut recipients = Vec::with_capacity(awarded.party.formation.len());
    for (slot, key) in awarded.party.formation.iter().enumerate() {
        let index = awarded
            .party
            .member_index(key)
            .map_err(anyhow::Error::msg)?;
        let bonus = input
            .modifiers
            .members
            .get(key)
            .filter(|_| slot < resonance_battle::PARTY_CAPACITY)
            .copied()
            .unwrap_or_default();
        recipients.push((index, bonus));
    }
    // Preserve native draw order. Reward rolls precede all character rolls,
    // and optional bonus drops can never change level-up draws.
    awarded.distribute(
        session,
        &recipients,
        input.modifiers.happiness_recipient_luck,
    )?;
    awarded.advance(session, &recipients)?;
    awarded.collect(session, &input)?;
    Ok(awarded)
}

/// Each extra formation adds 50%; two halves represent an ordinary battle.
pub(super) fn combined_multiplier_halves(formation_count: usize) -> Result<u32> {
    (formation_count > 0).require("empty reward encounter")?;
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
    /// Roll a group together. Happiness is sampled once per group, and only
    /// when a modifier could still affect the outcome of one of its drops.
    fn roll_drops<'a>(
        &mut self,
        drops: impl Iterator<Item = (&'a ItemKey, BonusDrop, Option<usize>)> + Clone,
        source: Option<&EnemyReward>,
        input: &RewardInput<'_>,
        random: &mut GameplayRandom,
    ) -> Result<()> {
        let halves = combined_multiplier_halves(input.formation_count)?;
        let chance = |base, bonus| drop_chance(base, input.technical_smash_bonus, bonus, halves);
        let mut bonus = input.modifiers.item_drop_bonus;
        if let Some(luck) = input.modifiers.happiness_luck
            && drops
                .clone()
                .any(|(_, drop, _)| drop.modifiers && chance(drop.chance, bonus) < 100)
            && succeeds(happiness_chance(luck), 100, || random.next_u32())
        {
            bonus = bonus.saturating_add(10);
        }
        for (item, drop, slot) in drops {
            let percent = if drop.modifiers {
                chance(drop.chance, bonus)
            } else {
                u32::from(drop.chance)
            };
            if !succeeds(percent, 100, || random.next_u32()) {
                continue;
            }
            let award = match self.items.iter().position(|row| row.item == *item) {
                Some(index) => &mut self.items[index],
                None => {
                    self.items.push(ItemAward {
                        item: item.clone(),
                        count: 0,
                        overflow: false,
                        discoveries: Vec::new(),
                    });
                    self.items.last_mut().unwrap()
                }
            };
            award.count = award
                .count
                .checked_add(u16::from(drop.count))
                .context("victory item quantity overflow")?;
            if let Some((enemy, slot)) = source.zip(slot) {
                award.discoveries.push((enemy.monster.clone(), slot));
            }
        }
        Ok(())
    }

    fn calculate(input: &RewardInput<'_>, random: &mut GameplayRandom) -> Result<Self> {
        let modifiers = &input.modifiers;
        let level_difference = input.level_difference;
        let multiplier_halves = combined_multiplier_halves(input.formation_count)?;
        let valid = |enemy: &EnemyReward| {
            enemy
                .drops
                .iter()
                .zip(enemy.drop_chances)
                .all(|(item, chance)| item.is_none() || chance <= 100)
        };
        ((-8..=8).contains(&level_difference)
            && input.technical_smash_bonus <= 100
            && input.enemies.iter().copied().all(valid))
        .require("invalid victory reward inputs")?;
        let mut reward = Self::default();
        for &enemy in &input.enemies {
            let drops = enemy.drops.iter().enumerate().filter_map(|(slot, item)| {
                let chance = enemy.drop_chances[slot];
                let row = BonusDrop {
                    chance,
                    count: 1,
                    modifiers: true,
                };
                Some((item.as_ref()?, row, Some(slot)))
            });
            reward.roll_drops(drops, Some(enemy), input, random)?;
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
        let mut gald = u64::from(reward.gald);
        if modifiers.gald_double {
            gald *= 2;
        } else if modifiers.gald_one_and_a_half {
            gald += gald >> 1;
        }
        (gald <= u64::from(u32::MAX)).require("Gald reward multiplier overflow")?;
        if modifiers.gald_finder
            && gald < u64::from(MAX_GALD)
            && gald * u64::from(GALD_FINDER_PERCENT_RANGE - 1) / 100 != 0
        {
            let percent = u64::from(random.next_u32() % GALD_FINDER_PERCENT_RANGE);
            gald = gald
                .checked_add(gald * percent / 100)
                .context("Gald Finder reward overflow")?;
        }
        reward.gald = gald.min(u64::from(MAX_GALD)) as u32;
        Ok(reward)
    }
}

type Recipient = (usize, MemberBonuses);

impl Awarded {
    fn distribute(
        &mut self,
        session: &SessionData,
        recipients: &[Recipient],
        happiness_luck: Option<u16>,
    ) -> Result<()> {
        let Self {
            party,
            rewards,
            random,
            notices,
        } = self;
        let experience = rewards.experience.saturating_add(rewards.combo_experience);
        let party = &mut **party;
        // Roll all growth first, then Happiness, then advancement, always in
        // formation order. Skipped and guaranteed effects consume no draws.
        for &(index, bonus) in recipients {
            if !bonus.vital_growth.contains(&true) {
                continue;
            }
            let member = &mut party.members[index];
            if experience == 0
                || member.level >= session.max_level()
                || member.hp == 0
                || member.ailments.petrified
            {
                continue;
            }
            let level = usize::from(member.level);
            let span = session.experience[level + 1] - session.experience[level];
            // Equal thresholds give no EXP interval for a growth roll.
            if span == 0 {
                continue;
            }
            for (slot, vital, divisor, cap) in [
                (0, MaximumVital::Hp, 200, 9999u16),
                (1, MaximumVital::Tp, 100, 999),
            ] {
                let value = &mut member.base_stats[slot];
                let amount = (*value / divisor).min(cap.saturating_sub(*value));
                if bonus.vital_growth[slot]
                    && amount != 0
                    && succeeds(experience, span, || random.next_u32())
                {
                    *value += amount;
                    notices.push(ResultNotice::MaximumVital {
                        character: member.character.clone(),
                        vital,
                        amount,
                    });
                }
            }
        }
        party.add_gald(i32::try_from(rewards.gald).context("victory gald exceeds session range")?);
        for &(index, bonus) in recipients {
            let member = &mut party.members[index];
            if member.hp == 0 || member.ailments.petrified {
                continue;
            }
            let extra = |percent: u8| u64::from(rewards.experience) * u64::from(percent) / 100;
            let total = u64::from(member.experience)
                + u64::from(experience)
                + extra(bonus.equipment_percent)
                + extra(bonus.skill_percent);
            member.experience = total.min(u64::from(MAX_EXPERIENCE)) as u32;
            if bonus.happiness
                && let Some(luck) = happiness_luck
            {
                let mut roll = |amount: u32, room| {
                    let extra = amount / 20;
                    if extra > 0
                        && room
                        && succeeds(happiness_chance(luck), 100, || random.next_u32())
                    {
                        extra
                    } else {
                        0
                    }
                };
                let experience = roll(rewards.experience, member.experience < MAX_EXPERIENCE);
                let gald = roll(rewards.gald, party.gald < MAX_GALD);
                if experience != 0 {
                    notices.push(ResultNotice::HappinessExperience {
                        character: member.character.clone(),
                        amount: experience,
                    });
                    member.experience = member
                        .experience
                        .saturating_add(experience)
                        .min(MAX_EXPERIENCE);
                }
                if gald != 0 {
                    notices.push(ResultNotice::HappinessGald {
                        character: member.character.clone(),
                        amount: gald,
                    });
                    party.add_gald(
                        i32::try_from(gald).context("Happiness Gald exceeds session range")?,
                    );
                }
            }
        }
        Ok(())
    }

    fn advance(&mut self, session: &SessionData, recipients: &[Recipient]) -> Result<()> {
        let Self {
            party,
            random,
            notices,
            ..
        } = self;
        // The last arte learned at each level is announced before any level markers.
        let mut levels = Vec::new();
        for (slot, &(index, _)) in recipients.iter().enumerate() {
            let member = &party.members[index];
            let before = member.level;
            if before >= session.max_level()
                || member.experience < session.experience[usize::from(before) + 1]
            {
                continue;
            }
            let growth = session
                .rules
                .titles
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
                        if slot >= resonance_battle::PARTY_CAPACITY {
                            Ok(true)
                        } else {
                            session
                                .catalogue::<resonance_content::arte::document::Entry>()
                                .and_then(|entries| entries.get(id))
                                .with_context(|| format!("missing arte {id}"))
                                .map(|row| row.rules.learn_on_level_up)
                                .map_err(|error| error.to_string())
                        }
                    },
                    || random.next_u32(),
                )
                .map_err(anyhow::Error::msg)?;
            let member = &party.members[index];
            for technique in learned.notices {
                notices.push(ResultNotice::Technique {
                    character: member.character.clone(),
                    technique,
                });
            }
            if member.level != before {
                levels.push(ResultNotice::Level {
                    character: member.character.clone(),
                    level: member.level,
                });
            }
        }
        notices.extend(levels);
        Ok(())
    }

    fn collect(&mut self, session: &SessionData, input: &RewardInput<'_>) -> Result<()> {
        let Self {
            party,
            rewards,
            random,
            ..
        } = self;
        let groups = input
            .enemies
            .iter()
            .map(|enemy| &enemy.bonus_drops)
            .chain(input.formation_drops);
        for group in groups {
            let drops = group.iter().map(|(item, &row)| {
                let mut drop = row;
                drop.modifiers &= drop.chance > 0;
                (item, drop, None)
            });
            rewards.roll_drops(drops, None, input, random)?;
        }
        for award in &mut rewards.items {
            let previous = party.items.get(&award.item).copied().unwrap_or_default();
            let definition = session
                .rules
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
        Ok(())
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
    use crate::battle::fixtures::{effect, key, native_session, reward_session};

    struct Fixture {
        session: SessionData,
    }

    impl Fixture {
        #[track_caller]
        fn award(&self, party: Party, input: RewardInput<'_>, seed: u64) -> Awarded {
            super::award(party, &self.session, input, GameplayRandom::new(seed)).unwrap()
        }
    }

    fn fixture() -> (Fixture, Party) {
        let session = reward_session();
        let party = Party::new(&session, Default::default()).unwrap();
        (Fixture { session }, party)
    }

    fn experience(party: &Party) -> Vec<u32> {
        party
            .members
            .iter()
            .map(|member| member.experience)
            .collect()
    }

    fn unavailable_members_and_reserve(party: &mut Party) {
        party.formation = (1..=5).map(key).collect();
        party.members[1].hp = 0;
        party.members[2].ailments.petrified = true;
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
        let (mut f, party) = fixture();
        f.session.experience = vec![0, 0, 100_000, 300_000];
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
            let mut request = RewardInput::new(&enemies);
            request.formation_count = formations;
            request.modifiers.floor_experience_double = floor_double;
            request.maximum_combo = 9;
            request.technical_smash_bonus = 5;
            let awarded = f.award(party, request, 1);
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
        let (f, party) = fixture();
        let random = GameplayRandom::new(1);
        let awarded = f.award(party.clone(), RewardInput::new(&[]), 1);
        assert_eq!((awarded.rewards.experience, awarded.rewards.gald), (0, 0));
        assert!(awarded.rewards.items.is_empty());
        assert_eq!(awarded.party.gald, party.gald);
        assert_eq!(experience(&awarded.party), experience(&party));
        assert_eq!(awarded.random, random);
    }

    fn with_drop(experience: u32, gald: u32, chance: u8) -> EnemyReward {
        EnemyReward {
            drops: [Some(key(1)), None],
            drop_chances: [chance, 0],
            ..enemy(experience, gald)
        }
    }

    /// The reference stream consumes one roll per uncertain slot.
    #[track_caller]
    fn check_rolls(request: RewardInput<'_>, experience: u32, gald: u32, chance: u32) {
        let mut random = GameplayRandom::new(1);
        let mut expected = random;
        let reward = Rewards::calculate(&request, &mut random).unwrap();
        let drops = request
            .enemies
            .iter()
            .filter(|_| chance == 100 || expected.next_u32() % 100 < chance)
            .count();
        observe!(format_args!("{} formations, chance {chance}", request.formation_count);
            reward.experience => experience;
            reward.gald => gald;
            reward.combo_experience => experience / 5;
            reward.items.len() => usize::from(drops > 0);
            reward.items.first().map_or(0, |row| usize::from(row.count)) => drops;
            reward.items.first().map_or(0, |row| row.discoveries.len()) => drops;
            random => expected;
        );
    }

    #[test]
    fn combined_rosters_scale_experience_gald_and_drop_chances() {
        let mut enemies = vec![with_drop(5, 7, 50); 18];
        enemies[0].experience += 1;
        enemies[0].gald += 1;
        for (formation_count, experience, gald, chance) in [
            (1, 91, 127, 50),
            (2, 136, 190, 75),
            (3, 182, 254, 100),
            (4, 227, 317, 100),
        ] {
            let mut request = RewardInput::new(&enemies);
            request.formation_count = formation_count;
            request.maximum_combo = 20;
            request.modifiers.gald_double = true;
            check_rolls(request, experience, gald * 2, chance);
        }
    }

    #[test]
    fn floor_rewards_compose_with_combined_encounters_equipment_and_combo() {
        let enemies = [with_drop(91, 127, 20)];
        for (formations, experience, gald, chance) in [(2, 244, 762, 82), (3, 326, 1016, 100)] {
            let mut request = RewardInput::new(&enemies);
            request.formation_count = formations;
            request.level_difference = 3;
            request.maximum_combo = 20;
            request.modifiers.floor_experience_double = true;
            request.modifiers.floor_gald_double = true;
            request.modifiers.gald_double = true;
            request.modifiers.item_drop_bonus = 25 + 10;
            check_rolls(request, experience, gald, chance);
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
        let (f, party) = fixture();
        for bonus in 0..3 {
            let enemies = [with_drop(0, 0, if bonus == 0 { 50 } else { 90 })];
            let mut request = RewardInput::new(&enemies);
            match bonus {
                0 => request.technical_smash_bonus = 100,
                1 => request.modifiers.item_drop_bonus = 10,
                _ => request.modifiers.happiness_luck = Some(u16::MAX),
            }
            let awarded = f.award(party.clone(), request, 7);
            assert_eq!(awarded.party.items[&key(1)], 1);
            assert_eq!(awarded.rewards.items[0].discoveries, [(key(36), 0)]);
        }
    }

    #[test]
    fn bonuses_preserve_precedence_rounding_caps_and_reserve_eligibility() {
        let (mut f, mut party) = fixture();
        f.session.experience = vec![0, 0, 1000, 3000];
        unavailable_members_and_reserve(&mut party);
        let enemies = [enemy(19, 101)];
        let mut request = RewardInput::new(&enemies);
        request.maximum_combo = 40;
        for id in 1..=9 {
            let bonus = request.modifiers.members.entry(key(id)).or_default();
            bonus.skill_percent = if id == 4 { 15 } else { 10 };
            bonus.equipment_percent = if id == 4 { 100 } else { 50 };
        }
        request.modifiers.gald_double = true;
        request.modifiers.gald_one_and_a_half = true;
        let awarded = f.award(party, request, 1);
        observe!("EXP and Gald multipliers";
            awarded.rewards.gald => 202;
            awarded.rewards.combo_experience => 7;
            experience(&awarded.party) => [44, 8, 8, 55, 34, 8, 8, 8, 8];
            awarded.notices.is_empty();
            experience_bonus_percent(false, true, i32::MAX, i32::MAX) => 0;
            experience_bonus_percent(false, true, i32::MAX / 2, i32::MAX) => 10;
        );
        for (hp, expected) in [(1, 15), (249, 15), (250, 10), (500, 5), (750, 0), (1000, 0)] {
            assert_eq!(experience_bonus_percent(false, true, hp, 1000), expected);
            assert_eq!(experience_bonus_percent(true, true, hp, 1000), 10);
        }
    }

    #[test]
    fn level_penalty_combo_and_gald_finder_apply_to_their_base_awards() {
        let (mut f, mut party) = fixture();
        f.session.experience = vec![0, 0, 1000, 3000];
        party.formation = vec![key(1)];
        for (level_difference, experience, combo) in [(3, 98, 8), (8, 54, 4)] {
            let enemies = [enemy(109, 101)];
            let mut request = RewardInput::new(&enemies);
            request.maximum_combo = 9;
            request.level_difference = level_difference;
            request.modifiers.gald_one_and_a_half = true;
            request.modifiers.gald_finder = true;
            let awarded = f.award(party.clone(), request, 3);
            assert_eq!(
                (awarded.rewards.experience, awarded.rewards.combo_experience),
                (experience, combo)
            );
            assert!((151..=179).contains(&awarded.rewards.gald));
        }
        let enemies = [enemy(0, 60_000_000)];
        let mut request = RewardInput::new(&enemies);
        request.modifiers.gald_double = true;
        request.modifiers.gald_finder = true;
        let awarded = f.award(party, request, 3);
        assert_eq!(awarded.rewards.gald, MAX_GALD);
        assert_eq!(awarded.party.gald, MAX_GALD);
    }

    #[test]
    fn drops_record_discoveries_even_at_capacity_and_levels_preserve_vitals() {
        let (mut f, mut party) = fixture();
        // Future and already learned active techniques need no battle learning policy.
        let active = f.session.characters.get_mut(&key(1)).unwrap();
        std::sync::Arc::make_mut(&mut active.allowed_techniques).extend([key(300), key(301)]);
        party.members[0].training.techniques.insert(key(301));
        // Reserve learning uses session level data without battle learning policy.
        let reserve = f.session.characters.get_mut(&key(5)).unwrap();
        std::sync::Arc::make_mut(&mut reserve.allowed_techniques).push(key(302));
        for (id, level) in [(300, 3), (301, 2), (302, 2)] {
            std::sync::Arc::make_mut(&mut f.session.rules)
                .techniques
                .insert(
                    key(id),
                    resonance_content::arte::document::Entry::fixture(0, level),
                );
        }
        for member in &mut party.members {
            member.hp = 73;
            member.tp = 12;
        }
        unavailable_members_and_reserve(&mut party);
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
        let partial = f.award(near_limit, RewardInput::new(&doubled), 1);
        let [drop] = partial.rewards.items.as_slice() else {
            panic!("identical drops should share one award")
        };
        assert_eq!(
            (drop.count, drop.overflow, partial.party.items[&key(1)]),
            (2, true, 20)
        );
        let awarded = f.award(party, RewardInput::new(&enemies), 1);
        let overflow: Vec<_> = awarded
            .rewards
            .items
            .iter()
            .map(|award| award.overflow)
            .collect();
        observe!("inventory and shortcuts";
            overflow => [true, false];
            awarded.party.items[&key(1)] => 20;
            awarded.party.items[&key(50)] => 1;
            awarded.party.monsters[&key(36)].drops => [true, true];
            !awarded.party.monsters[&key(36)].scanned;
            awarded.party.members[0].active_shortcuts() => [Some(key(1)), None, None, None];
        );
        assert_eq!(
            awarded.party.members[4].active_shortcuts(),
            [Some(key(2)), Some(key(1)), Some(key(302)), None]
        );
        observe!("learned skill and vitals";
            !awarded.party.members[0].training.techniques.contains(&key(300));
            awarded.party.members[0].training.techniques.contains(&key(301));
            (awarded.party.members[0].hp, awarded.party.members[0].tp) => (73, 12);
        );
        let levels: Vec<_> = resonance_content::matching_values!(
            awarded.notices, ResultNotice::Level { character, .. } => character.clone()
        )
        .collect();
        assert_eq!(
            levels,
            [1, 4, 5].map(key::<resonance_content::characters::Entry>)
        );
    }

    #[test]
    fn maximum_vital_growth_skips_flat_intervals_and_final_levels() {
        let (mut f, mut party) = fixture();
        party.members[0].base_stats[0] = 500;
        let enemies = [enemy(10, 0)];
        for (curve, level, expected) in [
            (vec![0, 0, 0, 100], 1, 2),
            (vec![0, 0, 10, 20], 3, 3),
            (vec![0; 252], 250, 250),
        ] {
            f.session.experience = curve;
            party.members[0].level = level;
            let mut request = RewardInput::new(&enemies);
            request
                .modifiers
                .members
                .entry(key(1))
                .or_default()
                .vital_growth = [true; 2];
            let awarded = f.award(party.clone(), request, 1);
            assert!(awarded.notices.iter().all(|notice| matches!(
                notice,
                ResultNotice::Level { .. } | ResultNotice::Technique { .. }
            )));
            assert_eq!(awarded.party.members[0].level, expected);
        }
    }

    #[test]
    fn happiness_and_maximum_vitals_apply_only_to_eligible_active_members() {
        let (mut f, mut party) = fixture();
        use resonance_content::menu_data::{ExActivation, ExEffect, ExTendency};
        // Give every member the same Happiness board. The award still needs
        // to exclude unavailable characters and reserves.
        let happiness = effect(ExEffect::Happiness);
        let mut rules = native_session().rules.clone();
        let data = &mut std::sync::Arc::make_mut(&mut rules).ex_skills;
        let row = data.skills.get_mut(&happiness).unwrap();
        row.activation = ExActivation::BattleEnd;
        row.tendency = Some(ExTendency::Technical);
        for board in data.characters.values_mut() {
            board.levels = std::array::from_fn(|_| std::array::from_fn(|_| happiness.clone()));
            board.compounds.clear();
        }
        f.session.rules = rules;
        party.bind_rules(&f.session);
        f.session.experience = vec![0, 0, 100, 300];
        party.members[0].base_stats[..2].copy_from_slice(&[9990, 995]);
        unavailable_members_and_reserve(&mut party);
        for member in &mut party.members {
            member.training.ex_skills[0] = Some(happiness.clone());
        }
        let enemies = [enemy(100, 200)];
        let mut request = RewardInput::new(&enemies);
        for id in 1..=9 {
            let bonus = request.modifiers.members.entry(key(id)).or_default();
            bonus.vital_growth = [true; 2];
            bonus.happiness = true;
        }
        request.modifiers.happiness_recipient_luck = Some(u16::MAX);
        let awarded = f.award(party, request, 1);
        use ResultNotice::{HappinessExperience, HappinessGald, MaximumVital as Growth};
        let mut bonuses = awarded.notices.into_iter().filter(|n| {
            !matches!(
                n,
                ResultNotice::Level { .. } | ResultNotice::Technique { .. }
            )
        });
        for (vital, amount) in [(MaximumVital::Hp, 9), (MaximumVital::Tp, 4)] {
            assert_eq!(
                bonuses.next(),
                Some(Growth {
                    character: key(1),
                    vital,
                    amount
                })
            );
        }
        for character in [key(1), key(4)] {
            observe!("eligible Happiness recipient";
                bonuses.next() => Some(HappinessExperience { character: character.clone(), amount: 5 });
                bonuses.next() => Some(HappinessGald { character, amount: 10 });
            );
        }
        assert!(bonuses.next().is_none());
        assert_eq!(awarded.party.gald, 220);
        assert_eq!(awarded.party.members[4].experience, 108);
    }

    #[test]
    fn result_tp_caps_actual_recovery_and_requires_a_living_active_actor() {
        use ActorAvailability::*;
        for (current, maximum, bonus, availability, hp, expected) in [
            (28, 32, 0, Active, 100, Some(32)),
            (0, 250, 5, Active, 100, Some(32)),
            (0, 250, 5, Active, 0, None),
            (0, 250, 5, Dead, 100, None),
            (0, 250, 5, Petrified, 100, None),
            (0, 0, 5, Active, 100, None),
            (249, 250, 5, Active, 100, Some(250)),
        ] {
            let result = recover_tp_for_actor(current, maximum, bonus, availability, hp);
            assert_eq!(
                result, expected,
                "{availability:?}, hp {hp}, tp {current}/{maximum}"
            );
        }
    }
}
