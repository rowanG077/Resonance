use super::*;
use crate::Required;

asset_choices! {
    #[derive(PartialOrd, Ord)]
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
}

#[symphonia_script::asset(snake_case, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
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

#[symphonia_script::asset(snake_case, Copy, PartialEq, Eq)]
pub enum EquipmentRescue {
    Chance,
    Consumable,
}

/// The doll starts with one gem of each level, in ascending slot order.
#[symphonia_script::asset(strict, PartialEq)]
pub struct FormExSkills {
    pub name: String,
    pub initial: [crate::ex_skills::Key; 4],
    pub board: CharacterExSkills,
}

/// A battle-only replacement. The wearer retains their field identity and progression.
#[symphonia_script::asset(sparse(unison_artes), omit_none, strict, PartialEq)]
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
    pub portrait: Option<crate::font::UiTexture>,
    /// Center the small action portrait within a 40 × 32 tile.
    pub notice_portrait: Option<crate::font::UiTexture>,
    pub artes: Vec<crate::arte::document::Key>,
    /// Hidden commands are triggered by profile rules or Over Limit links, never assigned to shortcuts.
    #[serde(skip)]
    pub hidden: BTreeSet<crate::arte::document::Key>,
    /// Elemental variants and victory rewards travel with the doll once learned.
    #[serde(skip)]
    pub learnable: BTreeSet<crate::arte::document::Key>,
    /// Eligible U. Attack assignments, in menu order. The first is the default.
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
        entries: &crate::resources::Catalogue<crate::arte::document::Entry>,
        unison_artes: &UnisonArtes,
        profile: &crate::battle_rules::Character,
    ) -> Result<()> {
        (self.normal_combo_limit > 0).require("empty normal combo")?;
        (!self.ex_skills.name.is_empty()
            && self
                .ex_skills
                .initial
                .iter()
                .zip(&self.ex_skills.board.levels)
                .all(|(skill, level)| level.contains(skill)))
        .require("invalid initial EX skills")?;
        let known = self.artes.iter().collect::<BTreeSet<_>>();
        (known.len() == self.artes.len()).require("duplicate form arte")?;
        self.hidden.clear();
        self.learnable.clear();
        for rule in &profile.finishers {
            if known.contains(&rule.output) {
                for key in rule.required_artes() {
                    known.contains(key).require_with(|| {
                        format!("finisher {} requires {key} in form artes", rule.output)
                    })?;
                }
                self.hidden.insert(rule.output.clone());
                self.learnable.extend(rule.learn_on_victory.clone());
            }
        }
        for link in &self.overlimit_links {
            (!self.hidden.contains(&link.finisher)).require_with(|| {
                format!(
                    "Over Limit link duplicates profile finisher {}",
                    link.finisher
                )
            })?;
        }
        self.hidden.extend(
            self.overlimit_links
                .iter()
                .map(|link| link.finisher.clone()),
        );
        self.hidden
            .is_disjoint(&self.learnable)
            .require("a hidden finisher cannot be a victory reward")?;
        for id in &self.artes {
            if let Some(base) = &entries.get(id)?.menu.elemental_base {
                (!self.hidden.contains(base)).require_with(|| {
                    format!("hidden finisher {base} cannot trigger an elemental substitution")
                })?;
                (!self.hidden.contains(id) && self.learnable.insert(id.clone())).require_with(
                    || format!("elemental arte {id} cannot be a finisher or victory reward"),
                )?;
            }
        }
        // A reassigned guard is self-targeted, even if its shared arte has a placement.
        self.unison_artes.retain(|id| id != &self.guard);
        for id in std::iter::once(&self.guard)
            .chain(self.shortcuts.iter().flatten())
            .chain(self.unison_artes.first())
        {
            self.starts_with(id)
                .require_with(|| format!("invalid starting arte {id}"))?;
        }
        for id in &self.unison_artes {
            (known.contains(id) && !self.hidden.contains(id) && unison_artes.contains_key(id))
                .require_with(|| format!("invalid Unison arte {id}"))?;
        }
        for link in &self.overlimit_links {
            use crate::battle_rules::MartialTrigger;
            let (inputs, replace) = match &link.trigger {
                MartialTrigger::Replace(keys) => (keys, true),
                MartialTrigger::FollowUp { after, .. } => (after, false),
                _ => anyhow::bail!("invalid Over Limit link to {}", link.finisher),
            };
            let output = &entries.get(&link.finisher)?.rules.capabilities;
            (known.contains(&link.finisher)
                && output.requires_overlimit
                && output.offensive
                && output.target == crate::arte::TechniqueTarget::Enemy
                && !output.spell
                && output.family == Some(crate::arte::ArteFamily::Finisher)
                && !inputs.is_empty()
                && inputs
                    .iter()
                    .all(|id| known.contains(id) && !self.hidden.contains(id)))
            .require_with(|| format!("invalid Over Limit link to {}", link.finisher))?;
            // A replacement inherits the selected command's recipient.
            if !replace {
                continue;
            }
            for id in inputs {
                (id != &self.guard
                        && entries.get(id)?.rules.capabilities.target == output.target).require_with(|| format!("Over Limit replacement needs an enemy-targeted command other than guard: {id}"))?;
            }
        }
        Ok(())
    }
}

#[symphonia_script::asset(strict, PartialEq)]
pub struct FormCutin {
    pub at: u16,
    pub duration: u16,
    pub portrait: crate::font::UiTexture,
}

pub type FormEvent =
    crate::battle_normal::Event<crate::battle_action::ActionHit, u16, u16, crate::sound::Key>;
#[symphonia_script::asset(strict, PartialEq, symphonia_script::TryMap)]
pub struct FormTrack<E = FormEvent> {
    pub role: u8,
    pub phase: u8,
    pub events: Vec<(u16, E)>,
    #[serde(default)]
    pub release_bone: Option<String>,
}

/// A hidden finisher follows contact or replaces a command at activation.
#[symphonia_script::asset(sparse(minimum_level), strict, PartialEq)]
pub struct OverlimitLink {
    pub trigger: crate::battle_rules::MartialTrigger,
    pub finisher: crate::arte::document::Key,
    pub minimum_level: u8,
}

#[symphonia_script::asset(sparse, Default, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct EquipmentProperties {
    pub battle_form: Option<std::sync::Arc<BattleForm>>,
    pub combo_damage: ComboDamage,
    pub free_arte_chance: u8,
    pub attack_element: Option<Element>,
    pub neutral_resistance: i8,
    pub resistance: BTreeMap<Element, i8>,
    pub critical_chance_bonus: u8,
    pub technique_drift: i8,
    pub species_bonus: Option<crate::battle_profile::Species>,
    pub stat_bonuses: Vec<ExStatBonus>,
    pub tp_discount: TpDiscount,
    pub rescue: Option<EquipmentRescue>,
    /// Equipment suppresses forced ailments without curing persistent ones.
    pub immunities: crate::battle_conditions::ConditionSet,
    pub ailments: crate::battle_conditions::ConditionSet,
    pub intrinsic: crate::battle_conditions::ConditionSet,
    pub hp_regeneration: u8,
    pub tp_regeneration: u8,
    pub movement_bonus: i16,
    pub experience_percent: u8,
    pub physical_damage_boost: bool,
    pub physical_damage_reduction: bool,
    pub magic_damage_boost: bool,
    pub gald_one_and_a_half: bool,
    pub gald_double: bool,
    pub quick_escape: bool,
    pub kills_damage: bool,
    /// Named status-page descriptions; these never select gameplay effects.
    pub descriptions: Vec<crate::items::DescriptionKey>,
    /// A selected item whose behavior is unavailable cannot enter battle.
    pub unsupported_modifier: bool,
}

#[symphonia_script::asset(strict, Copy, Default, PartialEq)]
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
pub type StatusData = crate::resources::Catalogue<crate::items::Description>;
impl StatusData {
    pub fn validate(&self, items: &super::MenuItems) -> Result<()> {
        (self.iter().all(|(id, e)| {
            !e.suppresses().contains(id) && e.suppresses().iter().all(|i| self.contains_key(i))
        }) && items.values().all(|i| {
            i.properties
                .descriptions
                .iter()
                .all(|id| self.contains_key(id))
        }))
        .require("invalid equipment effects")
    }
}
impl FormCutin {
    pub fn capture(&self, snapshot: &mut crate::library::Snapshot) -> Result<()> {
        crate::ui_art::prepare_image(&self.portrait, |path| {
            snapshot.read(path, crate::preparation::ASSET_LIMIT)
        })
    }
}
