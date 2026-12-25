use super::{BASE_STAT_LIMITS, ItemKey, Member};
use resonance_content::menu_data::{Element, ExStat, ExStatBonus, Item, MenuData, TpDiscount};

pub(super) fn recover(current: &mut u16, maximum: u16, percent: u16) -> bool {
    let previous = *current;
    *current = (u32::from(previous) + u32::from(maximum) * u32::from(percent) / 100)
        .min(u32::from(maximum)) as u16;
    *current != previous
}

#[derive(Default)]
pub struct EquipmentTraits {
    pub attack_element: Option<Element>,
    pub neutral_resistance: i16,
    pub resistance: [i16; 8],
    /// Added critical probability in percentage points, capped at 100.
    pub critical_chance_bonus: u16,
}

// Read the same base, units and cap for flat equipment changes and for each
// independently rounded percentage. Strength contributes to all three attack
// totals, while a weapon's slash and thrust additions remain independent.
macro_rules! party_stats {
    ($member:ident; $($field:ident: $stat:ident($base:expr, $units:literal, $cap:expr)
        $(+ equipment.$bonus:ident)?;)+) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
        pub struct Stats {
            $(pub $field: u16,)+
        }
        impl Stats {
            fn base($member: &Member) -> Self {
                Self { $($field: ($base / $units).min($cap),)+ }
            }
            fn equip(&mut self, flat: resonance_content::items::EquipmentStats) {
                $($(add(&mut self.$field, flat.$bonus.into(), $cap);)?)+
            }
            fn bonus(&mut self, $member: &Member, bonus: &ExStatBonus) {
                $(if bonus.stat == ExStat::$stat {
                    let divisor = 100 * $units;
                    let delta = (i32::from($base) * i32::from(bonus.percent) + divisor / 2) / divisor;
                    add(&mut self.$field, delta, $cap);
                })+
            }
        }
    };
}

fn add(value: &mut u16, delta: i32, cap: u16) {
    *value = (i32::from(*value) + delta).clamp(0, i32::from(cap)) as u16;
}

party_stats! {
    m;
    hp: MaxHp(m.base_stats[0], 1, BASE_STAT_LIMITS[0]);
    tp: MaxTp(m.base_stats[1], 1, BASE_STAT_LIMITS[1]);
    strength: Strength(m.base_stats[2], 10, 3000);
    slash: Strength(m.base_stats[2], 10, 3000) + equipment.slash;
    thrust: Strength(m.base_stats[2], 10, 3000) + equipment.thrust;
    defense: Defense(m.base_stats[3], 10, 3000) + equipment.defense;
    intelligence: Intelligence(m.base_stats[4], 10, 999) + equipment.intelligence;
    accuracy: Accuracy(m.base_stats[6], 10, 999) + equipment.accuracy;
    evasion: Evasion(m.base_stats[5], 10, 999) + equipment.evasion;
    luck: Luck(u16::from(m.luck) * 10, 10, 999) + equipment.luck;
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

    /// Keep current HP and TP within the limits of the member's new loadout.
    pub fn clamp_vitals(&mut self) {
        let [hp, tp] = self.maximum_vitals();
        self.hp = self.hp.min(hp);
        self.tp = self.tp.min(tp);
    }

    fn gear<'a>(&'a self, data: &'a MenuData) -> impl Iterator<Item = &'a Item> {
        self.equipment.iter().flatten().map(|id| &data.items[id])
    }

    pub fn equipment_traits(&self, data: &MenuData) -> EquipmentTraits {
        let attack_element = [3, 4, 0].into_iter().find_map(|slot| {
            let item = self.equipment[slot].as_ref()?;
            data.items[item].properties.attack_element
        });
        let mut traits = EquipmentTraits {
            attack_element,
            ..Default::default()
        };
        for item in self.gear(data) {
            let p = &item.properties;
            traits.neutral_resistance += i16::from(p.neutral_resistance);
            traits.critical_chance_bonus += u16::from(p.critical_chance_bonus);
            for (&element, &value) in &p.resistance {
                traits.resistance[element as usize] += i16::from(value);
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
                .get(*caption)
                .context("missing selected equipment caption rules")?;
            suppressed.extend(rule.suppresses());
        }
        Ok(captions
            .into_iter()
            .filter(|id| !suppressed.contains(id))
            .collect())
    }

    pub fn tp_discount(&self, data: &MenuData) -> TpDiscount {
        self.gear(data)
            .map(|item| item.properties.tp_discount)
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
        let s = self.derive_stats::<false>(data);
        [s.hp, s.tp]
    }

    pub fn stats(&self, data: &MenuData) -> Stats {
        self.derive_stats::<true>(Some(data))
    }

    /// Apply each item's flat stats, then its bonuses, then equipped EX bonuses.
    /// The vitals-only path skips combat stats without a second gear traversal.
    fn derive_stats<const COMBAT: bool>(&self, data: Option<&MenuData>) -> Stats {
        let mut stats = Stats::base(self);
        let Some(data) = data else {
            assert!(
                self.training.ex_skills.iter().all(Option::is_none),
                "EX skill rules were not prepared"
            );
            return stats;
        };
        let bonus = |stats: &mut Stats, b: &ExStatBonus| {
            if COMBAT || matches!(b.stat, ExStat::MaxHp | ExStat::MaxTp) {
                stats.bonus(self, b);
            }
        };
        for item in self.gear(data) {
            if COMBAT {
                stats.equip(item.stats);
            }
            for b in &item.properties.stat_bonuses {
                bonus(&mut stats, b);
            }
        }
        for (_, skill) in self.equipped_skills(&data.ex_skills) {
            for b in &skill.stat_bonuses {
                bonus(&mut stats, b);
            }
        }
        stats
    }
}
