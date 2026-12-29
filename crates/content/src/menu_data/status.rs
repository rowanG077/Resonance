use super::*;

#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Serialize,
    Deserialize,
    symphonia_script::AssetSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum Element {
    Water,
    Wind,
    Fire,
    Earth,
    Lightning,
    Ice,
    Light,
    Darkness,
}
impl Element {
    pub const ALL: [Self; 8] = [
        Self::Water,
        Self::Wind,
        Self::Fire,
        Self::Earth,
        Self::Lightning,
        Self::Ice,
        Self::Light,
        Self::Darkness,
    ];
}

/// Ailment groups applied or prevented by equipment.
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Serialize,
    Deserialize,
    symphonia_script::AssetSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum EquipmentAilment {
    Poison,
    Stun,
    Paralysis,
    Weak,
    Petrify,
    Curse,
    Heavy,
    PhysicalAilments,
}

#[derive(
    Debug,
    Clone,
    Copy,
    Default,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Serialize,
    Deserialize,
    symphonia_script::AssetSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum TpDiscount {
    #[default]
    None,
    Third,
    Half,
}
impl TpDiscount {
    pub fn apply(self, cost: u32) -> u32 {
        match self {
            Self::None => cost,
            Self::Third => (u64::from(cost) * 2 / 3) as u32,
            Self::Half => cost / 2,
        }
    }

    fn technical(cost: u32, enabled: bool) -> u32 {
        if enabled { cost - cost / 8 } else { cost }
    }

    /// Spells apply Technical after equipment discounts and ignore Physical Arte Boost.
    pub fn spell_cost(self, raw: u32, technical: bool) -> u32 {
        Self::technical(self.apply(raw), technical)
    }

    /// Martial skills modify the base before equipment discounts. Special
    /// Guard falls back to the catalogue cost if its percentage rounds to zero.
    pub fn martial_cost(
        self,
        raw: u16,
        guard_max_tp: Option<u16>,
        technical: bool,
        skill_boost: bool,
    ) -> u32 {
        let adjusted = |base: u16| {
            let mut cost = Self::technical(u32::from(base), technical);
            if skill_boost {
                cost += cost / 4;
            }
            self.apply(cost)
        };
        guard_max_tp
            .map(|max_tp| adjusted(max_tp / 10))
            .filter(|&cost| cost != 0)
            .unwrap_or_else(|| adjusted(raw))
    }
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, symphonia_script::AssetSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum EquipmentRescue {
    Chance,
    Consumable,
}

/// The doll starts with one gem of each level, in ascending slot order.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct FormExSkills {
    pub name: String,
    pub initial: [crate::ex_skills::Key; 4],
    pub board: CharacterExSkills,
}

/// A battle-only replacement. The wearer retains their field identity and progression.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct BattleForm {
    pub model: crate::battle_model::document::PartyKey,
    pub profile: crate::battle_rules::ProfileKey,
    #[serde(default)]
    pub weapon: Option<crate::battle_model::document::EquipmentKey>,
    pub shortcuts: [Option<crate::arte::document::Key>; 4],
    #[serde(default)]
    pub unison: std::collections::BTreeMap<crate::battle_scene::document::Key, FormTrack>,
    #[serde(default)]
    pub cutins: std::collections::BTreeMap<crate::arte::document::Key, FormCutin>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub portrait: Option<crate::font::UiTexture>,
    /// Center the small action portrait within a 40 × 32 tile.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notice_portrait: Option<crate::font::UiTexture>,
    pub artes: Vec<crate::arte::document::Key>,
    /// Hidden commands are triggered by profile rules or Over Limit links, never assigned to shortcuts.
    #[serde(skip)]
    pub hidden: BTreeSet<crate::arte::document::Key>,
    /// Elemental variants and victory rewards travel with the doll once learned.
    #[serde(skip)]
    pub learnable: BTreeSet<crate::arte::document::Key>,
    /// Eligible U. Attack assignments, in menu order. The first is the default.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unison_artes: Vec<crate::arte::document::Key>,
    pub guard: crate::arte::document::Key,
    pub normal_combo_limit: u8,
    pub ex_skills: FormExSkills,
    #[serde(default)]
    pub overlimit_links: Vec<OverlimitLink>,
}

impl BattleForm {
    pub fn starts_with(&self, id: &crate::arte::document::Key) -> bool {
        self.artes.contains(id) && !self.hidden.contains(id) && !self.learnable.contains(id)
    }

    pub(super) fn prepare(
        &mut self,
        artes: &crate::arte::document::Prepared,
        profile: &crate::battle_rules::Character,
    ) -> Result<()> {
        ensure!(self.normal_combo_limit > 0, "empty normal combo");
        ensure!(
            !self.ex_skills.name.is_empty()
                && self
                    .ex_skills
                    .initial
                    .iter()
                    .zip(&self.ex_skills.board.levels)
                    .all(|(skill, level)| level.contains(skill)),
            "invalid initial EX skills"
        );
        let known = self.artes.iter().collect::<BTreeSet<_>>();
        ensure!(known.len() == self.artes.len(), "duplicate form arte");
        self.hidden.clear();
        self.learnable.clear();
        for rule in &profile.finishers {
            if known.contains(&rule.output) {
                for key in rule.required_artes() {
                    ensure!(
                        known.contains(key),
                        "finisher {} requires {key} in form artes",
                        rule.output
                    );
                }
                self.hidden.insert(rule.output.clone());
                self.learnable.extend(rule.learn_on_victory.clone());
            }
        }
        for link in &self.overlimit_links {
            ensure!(
                !self.hidden.contains(&link.finisher),
                "Over Limit link duplicates profile finisher {}",
                link.finisher
            );
        }
        self.hidden.extend(
            self.overlimit_links
                .iter()
                .map(|link| link.finisher.clone()),
        );
        ensure!(
            self.hidden.is_disjoint(&self.learnable),
            "a hidden finisher cannot be a victory reward"
        );
        let entries = artes.catalogue.entries();
        for id in &self.artes {
            if let Some(base) = &entries.get(id)?.menu.elemental_base {
                ensure!(
                    !self.hidden.contains(base),
                    "hidden finisher {base} cannot trigger an elemental substitution"
                );
                ensure!(
                    !self.hidden.contains(id) && self.learnable.insert(id.clone()),
                    "elemental arte {id} cannot be a finisher or victory reward"
                );
            }
        }
        // A reassigned guard is self-targeted, even if its shared arte has a placement.
        self.unison_artes.retain(|id| id != &self.guard);
        for id in std::iter::once(&self.guard)
            .chain(self.shortcuts.iter().flatten())
            .chain(self.unison_artes.first())
        {
            ensure!(self.starts_with(id), "invalid starting arte {id}");
        }
        for id in &self.unison_artes {
            ensure!(
                known.contains(id) && !self.hidden.contains(id) && artes.menu[id].unison_usable,
                "invalid Unison arte {id}"
            );
        }
        for link in &self.overlimit_links {
            let output = &entries.get(&link.finisher)?.rules.capabilities;
            ensure!(
                known.contains(&link.finisher)
                    && output.requires_overlimit
                    && output.offensive
                    && output.target == crate::arte::TechniqueTarget::Enemy
                    && !output.spell
                    && output.family == Some(crate::arte::ArteFamily::Finisher)
                    && (link.after.is_empty() != link.replace.is_empty())
                    && (!link.hold_attack || link.replace.is_empty())
                    && link
                        .after
                        .iter()
                        .chain(&link.replace)
                        .all(|id| known.contains(id) && !self.hidden.contains(id)),
                "invalid Over Limit link to {}",
                link.finisher
            );
            // A replacement inherits the selected command's recipient.
            for id in &link.replace {
                ensure!(
                    id != &self.guard
                        && entries.get(id)?.rules.capabilities.target == output.target,
                    "Over Limit replacement needs an enemy-targeted command other than guard: {id}"
                );
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct FormCutin {
    pub at: u16,
    pub duration: u16,
    pub portrait: crate::font::UiTexture,
}

pub type FormEvent =
    crate::battle_normal::Event<crate::battle_action::ActionHit, u16, u16, crate::sound::Key>;
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct FormTrack {
    pub role: u8,
    pub phase: u8,
    pub events: Vec<(u16, FormEvent)>,
    #[serde(default)]
    pub release_bone: Option<String>,
}

/// A hidden finisher follows contact or replaces a command at activation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct OverlimitLink {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub after: Vec<crate::arte::document::Key>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub replace: Vec<crate::arte::document::Key>,
    pub finisher: crate::arte::document::Key,
    #[serde(default)]
    pub hold_attack: bool,
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub minimum_level: u8,
}

#[derive(
    Debug, Clone, Default, PartialEq, Serialize, Deserialize, symphonia_script::AssetSchema,
)]
#[serde(default, deny_unknown_fields)]
pub struct EquipmentProperties {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub battle_form: Option<BattleForm>,
    #[serde(skip_serializing_if = "crate::defaults::is_default")]
    pub combo_damage: ComboDamage,
    #[serde(skip_serializing_if = "crate::defaults::is_default")]
    pub free_arte_chance: u8,
    #[serde(skip_serializing_if = "crate::defaults::is_default")]
    pub attack_element: Option<Element>,
    #[serde(skip_serializing_if = "crate::defaults::is_default")]
    pub neutral_resistance: i8,
    #[serde(skip_serializing_if = "crate::defaults::is_default")]
    pub resistance: BTreeMap<Element, i8>,
    #[serde(skip_serializing_if = "crate::defaults::is_default")]
    pub critical_chance_bonus: u8,
    #[serde(skip_serializing_if = "crate::defaults::is_default")]
    pub technique_drift: i8,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub species_bonus: Option<crate::battle_profile::Species>,
    #[serde(skip_serializing_if = "crate::defaults::is_default")]
    pub stat_bonuses: Vec<ExStatBonus>,
    #[serde(skip_serializing_if = "crate::defaults::is_default")]
    pub tp_discount: TpDiscount,
    #[serde(skip_serializing_if = "crate::defaults::is_default")]
    pub rescue: Option<EquipmentRescue>,
    #[serde(skip_serializing_if = "crate::defaults::is_default")]
    pub immunities: std::collections::BTreeSet<EquipmentAilment>,
    #[serde(skip_serializing_if = "crate::defaults::is_default")]
    pub ailments: std::collections::BTreeSet<EquipmentAilment>,
    #[serde(skip_serializing_if = "crate::defaults::is_default")]
    pub hp_regeneration: u8,
    #[serde(skip_serializing_if = "crate::defaults::is_default")]
    pub tp_regeneration: u8,
    #[serde(skip_serializing_if = "crate::defaults::is_default")]
    pub movement_bonus: i16,
    #[serde(skip_serializing_if = "crate::defaults::is_default")]
    pub experience_percent: u8,
    #[serde(skip_serializing_if = "crate::defaults::is_default")]
    pub ailment_resistance: bool,
    #[serde(skip_serializing_if = "crate::defaults::is_default")]
    pub short_stun: bool,
    #[serde(skip_serializing_if = "crate::defaults::is_default")]
    pub faster_casting: bool,
    #[serde(skip_serializing_if = "crate::defaults::is_default")]
    pub kill_hp_recovery: bool,
    #[serde(skip_serializing_if = "crate::defaults::is_default")]
    pub kill_tp_recovery: bool,
    #[serde(skip_serializing_if = "crate::defaults::is_default")]
    pub physical_damage_boost: bool,
    #[serde(skip_serializing_if = "crate::defaults::is_default")]
    pub physical_damage_reduction: bool,
    #[serde(skip_serializing_if = "crate::defaults::is_default")]
    pub magic_damage_boost: bool,
    #[serde(skip_serializing_if = "crate::defaults::is_default")]
    pub gald_one_and_a_half: bool,
    #[serde(skip_serializing_if = "crate::defaults::is_default")]
    pub gald_double: bool,
    #[serde(skip_serializing_if = "crate::defaults::is_default")]
    pub defense_halved: bool,
    #[serde(skip_serializing_if = "crate::defaults::is_default")]
    pub quick_escape: bool,
    #[serde(skip_serializing_if = "crate::defaults::is_default")]
    pub kills_damage: bool,
    /// Named status-page descriptions; these never select gameplay effects.
    #[serde(skip_serializing_if = "crate::defaults::is_default")]
    pub descriptions: Vec<crate::items::DescriptionKey>,
    /// A selected item whose behavior is unavailable cannot enter battle.
    #[serde(skip_serializing_if = "crate::defaults::is_default")]
    pub unsupported_modifier: bool,
}

#[derive(
    Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize, symphonia_script::AssetSchema,
)]
#[serde(deny_unknown_fields)]
pub struct ComboDamage {
    /// Percent per prior hit, rounded to the nearest hundredth of a percent.
    pub per_hit: f64,
    pub limit: u8,
}
impl ComboDamage {
    pub fn bonus_basis_points(self, previous_hits: u32) -> u32 {
        previous_hits
            .saturating_mul((self.per_hit * 100.0).round() as u32)
            .min(u32::from(self.limit) * 100)
    }
}
#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
pub struct EquipmentEffect {
    pub suppresses: Vec<crate::items::DescriptionKey>,
}
#[derive(Debug, Clone, Default, Serialize, Deserialize, symphonia_script::AssetSchema)]
pub struct StatusData {
    pub equipment_effects: BTreeMap<crate::items::DescriptionKey, EquipmentEffect>,
}
impl StatusData {
    pub fn validate(&self, items: &super::MenuItems) -> Result<()> {
        ensure!(
            self.equipment_effects
                .iter()
                .all(|(id, e)| !e.suppresses.contains(id)
                    && e.suppresses
                        .iter()
                        .all(|i| self.equipment_effects.contains_key(i)))
                && items.values().all(|i| i
                    .properties
                    .descriptions
                    .iter()
                    .all(|id| self.equipment_effects.contains_key(id))),
            "invalid equipment effects"
        );
        Ok(())
    }
}
impl FormCutin {
    pub fn capture(&self, snapshot: &mut crate::library::Snapshot) -> Result<()> {
        crate::ui_art::prepare_image(&self.portrait, |path| {
            snapshot.read(path, crate::preparation::ASSET_LIMIT)
        })
    }
}
