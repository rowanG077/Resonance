use super::{BASE_STAT_LIMITS, ItemKey, Member};
use resonance_content::menu_data::{
    Element, ExSkillData, ExStat, ExStatBonus, MenuData, MenuItems, TpDiscount,
};

pub(super) fn recover(current: &mut u16, maximum: u16, percent: u16) -> bool {
    let previous = *current;
    *current = (u32::from(previous) + u32::from(maximum) * u32::from(percent) / 100)
        .min(u32::from(maximum)) as u16;
    *current != previous
}

pub struct EquipmentTraits {
    pub attack_element: Option<Element>,
    pub neutral_resistance: i16,
    pub resistance: [i16; 8],
    /// Added critical probability in percentage points, capped at 100.
    pub critical_chance_bonus: u16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub struct Stats {
    pub hp: u16,
    pub tp: u16,
    pub strength: u16,
    pub slash: u16,
    pub thrust: u16,
    pub defense: u16,
    pub intelligence: u16,
    pub accuracy: u16,
    pub evasion: u16,
    pub luck: u16,
}

impl Member {
    /// Seven ordered random draws for one level. The caller owns EXP,
    /// technique learning and whether a scripted level change heals the member.
    pub(super) fn grow_level(
        &mut self,
        definition: &resonance_content::session::CharacterDefinition,
        title_growth: Option<[u8; 7]>,
        random: &mut impl FnMut() -> u32,
    ) {
        self.level += 1;
        for (index, growth) in definition.growth.iter().enumerate() {
            let gain = u32::from(growth.base)
                + random() % (u32::from(growth.random) + 1)
                + u32::from(title_growth.map_or(growth.title_bonus, |title| title[index]));
            let cap = u32::from(BASE_STAT_LIMITS[index]);
            self.base_stats[index] = (u32::from(self.base_stats[index]) + gain).min(cap) as u16;
        }
    }

    pub(crate) fn clamp_vitals(&mut self) {
        let [hp, tp] = self.maximum_vitals();
        self.hp = self.hp.min(hp);
        self.tp = self.tp.min(tp);
    }

    pub fn equipment_traits(&self, data: &MenuData) -> EquipmentTraits {
        let properties = |slot: usize| {
            self.equipment[slot]
                .as_ref()
                .map(|key| &data.items[key].properties)
        };
        let mut traits = EquipmentTraits {
            attack_element: [0, 4, 3]
                .into_iter()
                .filter_map(|slot| properties(slot)?.attack_element)
                .next_back(),
            resistance: [0; 8],
            neutral_resistance: 0,
            critical_chance_bonus: 0,
        };
        for slot in 0..6 {
            if let Some(properties) = properties(slot) {
                traits.neutral_resistance += i16::from(properties.neutral_resistance);
                traits.critical_chance_bonus += u16::from(properties.critical_chance_bonus);
                for (&element, &value) in &properties.resistance {
                    traits.resistance[element as usize] += i16::from(value);
                }
            }
        }
        traits.critical_chance_bonus = traits.critical_chance_bonus.min(100);
        traits
    }
    pub fn equipment_captions<'a>(
        &self,
        data: &'a MenuData,
    ) -> anyhow::Result<Vec<&'a resonance_content::items::DescriptionKey>> {
        use anyhow::Context;
        let captions: Vec<_> = [0, 1, 2, 5, 3, 4]
            .into_iter()
            .filter_map(|slot| self.equipment[slot].as_ref())
            .flat_map(|key| data.items[key].properties.descriptions.iter())
            .collect();
        let mut suppressed = std::collections::BTreeSet::new();
        for caption in &captions {
            let rule = data
                .status
                .equipment_effects
                .get(*caption)
                .context("missing selected equipment caption rules")?;
            suppressed.extend(&rule.suppresses);
        }
        Ok(captions
            .into_iter()
            .filter(|id| !suppressed.contains(id))
            .collect())
    }

    pub fn tp_discount(&self, data: &MenuData) -> TpDiscount {
        self.equipment
            .iter()
            .flatten()
            .map(|key| data.items[key].properties.tp_discount)
            .max()
            .unwrap_or_default()
    }

    pub fn with_equipment(&self, slot: usize, id: Option<&ItemKey>) -> Self {
        let mut preview = self.clone();
        preview.equipment[slot] = id.cloned();
        preview
    }
    pub(crate) fn recover(&mut self) {
        [self.hp, self.tp] = self.maximum_vitals();
        self.ailments = Default::default();
    }

    pub fn maximum_vitals(&self) -> [u16; 2] {
        self.vitals_with_rules(self.rules.as_deref())
    }
    pub(super) fn vitals_with_rules(&self, data: Option<&MenuData>) -> [u16; 2] {
        let s = self.derive_stats::<false>(data.map(|d| (&d.items, &d.ex_skills)));
        [s.hp, s.tp]
    }
    pub fn maximum_vitals_for(
        &self,
        items: &MenuItems,
        ex: &ExSkillData,
    ) -> anyhow::Result<[u16; 2]> {
        anyhow::ensure!(
            self.equipment
                .iter()
                .flatten()
                .all(|key| items.contains_key(key)),
            "invalid saved equipment for {}",
            self.character
        );
        self.validate_ex(Some(ex))?;
        let s = self.derive_stats::<false>(Some((items, ex)));
        Ok([s.hp, s.tp])
    }

    pub fn stats(&self, data: &MenuData) -> Stats {
        self.derive_stats::<true>(Some((&data.items, &data.ex_skills)))
    }

    /// Apply each item's flat stats, then its bonuses, then equipped EX bonuses.
    /// The vitals-only path skips combat stats without a second gear traversal.
    fn derive_stats<const COMBAT: bool>(&self, rules: Option<(&MenuItems, &ExSkillData)>) -> Stats {
        let [hp, tp, strength, defense, intelligence, evasion, accuracy] = self.base_stats;
        let mut stats = Stats {
            hp: hp.min(BASE_STAT_LIMITS[0]),
            tp: tp.min(BASE_STAT_LIMITS[1]),
            strength: (strength / 10).min(3000),
            slash: (strength / 10).min(3000),
            thrust: (strength / 10).min(3000),
            defense: (defense / 10).min(3000),
            intelligence: (intelligence / 10).min(999),
            accuracy: (accuracy / 10).min(999),
            evasion: (evasion / 10).min(999),
            luck: u16::from(self.luck),
        };
        let add = |value: &mut u16, delta: i32, cap: i32| {
            *value = (i32::from(*value) + delta).clamp(0, cap) as u16
        };
        // Bonuses round independently from the base. Combat stats are stored in tenths.
        let bonus = |s: &mut Stats, b: &ExStatBonus| {
            let (target, base, cap, divisor) = match b.stat {
                ExStat::MaxHp => (&mut s.hp, hp, 9999, 100),
                ExStat::MaxTp => (&mut s.tp, tp, 999, 100),
                _ if !COMBAT => return,
                ExStat::Strength => (&mut s.strength, strength, 3000, 1000),
                ExStat::Defense => (&mut s.defense, defense, 3000, 1000),
                ExStat::Accuracy => (&mut s.accuracy, accuracy, 999, 1000),
                ExStat::Evasion => (&mut s.evasion, evasion, 999, 1000),
                ExStat::Luck => (&mut s.luck, u16::from(self.luck) * 10, 999, 1000),
                ExStat::Intelligence => (&mut s.intelligence, intelligence, 999, 1000),
            };
            let delta = (i32::from(base) * i32::from(b.percent) + divisor / 2) / divisor;
            add(target, delta, cap);
            if b.stat == ExStat::Strength {
                add(&mut s.slash, delta, cap);
                add(&mut s.thrust, delta, cap);
            }
        };
        if let Some((items, _)) = rules {
            for id in self.equipment.iter().flatten() {
                let item = &items[id];
                if COMBAT {
                    let targets = [
                        &mut stats.slash,
                        &mut stats.thrust,
                        &mut stats.defense,
                        &mut stats.intelligence,
                        &mut stats.accuracy,
                        &mut stats.evasion,
                        &mut stats.luck,
                    ];
                    let caps = [3000, 3000, 3000, 999, 999, 999, 999];
                    for ((stat, cap), delta) in
                        targets.into_iter().zip(caps).zip(item.equipment_stats)
                    {
                        add(stat, i32::from(delta), cap);
                    }
                }
                for b in &item.properties.stat_bonuses {
                    bonus(&mut stats, b);
                }
            }
        }
        for b in self.ex_bonuses(rules.map(|(_, ex)| ex)) {
            bonus(&mut stats, b);
        }
        stats
    }
}
