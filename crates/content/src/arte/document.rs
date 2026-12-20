//! Named arte rules. Runtime handles belong to the selected library.
use super::{Catalogue, Definition, MAX_USES};
use crate::prelude::*;
use crate::{
    action::{self, Execution, Release},
    battle_projectile::SupportBenefit,
    battle_rules::ProfileKey,
    battle_scene::{SpellRecipe, document as scene},
    menu_data::{NamedText, TechniqueUse},
    resources::property,
};
use serde_json::Value;
pub const BINDINGS: &str = "bindings/artes.jsonc";
pub type Key = crate::resources::Key<Entry>;
impl crate::resources::Resource for Entry {
    resource_paths!("arte", "battle/artes");
    fn validate_links(&self, _: &Key, library: &Library) -> Result<()> {
        let action = library.entry(&self.action)?;
        property(
            r#"$["action"]"#,
            self.validate_action(library, &action.execution),
        )?;
        if let Execution::Technique { variants, .. } = &action.execution
            && variants.is_empty()
        {
            self.validate_skill(library, action, None)?;
        }
        if let Execution::Cast { release } = &action.execution
            && let Release::Support { spell } = release.as_ref()
            && matches!(spell.benefit, SupportBenefit::Enchant { .. })
        {
            property(
                r#"$["rules"]["element"]"#,
                self.rules
                    .element
                    .with_context(|| format!("enchantment {} requires rules.element", self.action)),
            )?;
        }
        if let Some(base) = &self.menu.elemental_base {
            if self.menu.elemental_uses > MAX_USES {
                return property(
                    r#"$["menu"]["elemental_uses"]"#,
                    Err(anyhow::anyhow!("elemental_uses cannot exceed {MAX_USES}")),
                );
            }
            property(
                r#"$["menu"]["elemental_base"]"#,
                library
                    .entry(base)
                    .and_then(|base| self.validate_elemental_base(base)),
            )?;
        }
        Ok(())
    }
}

impl Entry {
    /// Level for ordinary battle learning and automatic level-up grants.
    pub fn learning_level(&self) -> Option<u8> {
        let level = u8::try_from(self.rules.required_level).ok()?;
        ((1..=250).contains(&level) && !self.menu.event_only && self.menu.elemental_base.is_none())
            .then_some(level)
    }

    /// Only plain level requirements grant an arte outside combat.
    pub fn automatic_level(&self) -> Option<u8> {
        let rule = &self.rules.learning;
        self.learning_level().filter(|_| {
            rule.route.is_none() && rule.parent.is_none() && rule.prerequisites.is_empty()
        })
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn fixture(tp: u8, level: u16) -> Self {
        serde_json::from_value(serde_json::json!({"action":"battle/artes/test","rules":{"tp_cost":tp,"required_level":level}})).unwrap()
    }

    fn validate_elemental_base(&self, base: &Entry) -> Result<()> {
        base.menu
            .elemental_base
            .is_none()
            .require("an elemental variant cannot itself be a base")?;
        self.rules
            .element
            .is_some()
            .require("elemental variant needs rules.element")?;
        self.rules
            .capabilities
            .validate_elemental_variant(base.rules.capabilities)
    }

    fn validate_action(&self, library: &Library, execution: &Execution) -> Result<()> {
        let spell = self.rules.capabilities.spell;
        let valid = match execution {
            Execution::Technique { .. } | Execution::Martial(_) => !spell,
            Execution::Cast { .. } => spell,
            Execution::Unavailable => true,
            _ => false,
        };
        valid.require_with(|| {
            format!(
                "rules.capabilities.spell={spell} requires a {} action, got {}",
                if spell {
                    "cast"
                } else {
                    "technique or martial"
                },
                self.action
            )
        })?;
        if let Execution::Technique {
            weapon_model: Some(action::WeaponModel::Skill(_)),
            ..
        } = execution
        {
            self.skill.is_some().require_with(|| {
                format!(
                    "weapon_model.skill in {} requires a skill scene on the arte",
                    self.action
                )
            })?;
        }
        // Summon Heart has the capability but uses an ordinary fixed pattern.
        (self.rules.capabilities.summon || !is_spirit_summon(library, execution)?).require_with(
            || {
                format!(
                    "spirit summon action {} requires rules.capabilities.summon=true",
                    self.action
                )
            },
        )
    }

    fn validate_skill(
        &self,
        library: &Library,
        action: &action::Definition,
        profile: Option<&ProfileKey>,
    ) -> Result<()> {
        if action
            .technique_tracks(profile)
            .is_some_and(action::Technique::needs_skill_effects)
        {
            let scenes = library.catalogue::<scene::Definition>()?;
            let scene = self.skill.as_ref().map(|key| scenes.get(key)).transpose()?;
            let effects = scene.and_then(|scene| scene.effects.as_ref());
            let action = &self.action;
            property(
                r#"$["skill"]"#,
                effects.with_context(|| format!("{action} requires a skill effects bank")),
            )?;
        }
        Ok(())
    }
}

/// A profile can replace the default track completely. Check only the tracks
/// selected by this learning list or battle form.
pub(crate) fn validate_profile_skills<'a>(
    library: &Library,
    profile: &ProfileKey,
    keys: impl IntoIterator<Item = &'a Key>,
) -> Result<()> {
    let artes = library.catalogue::<Entry>()?;
    let actions = library.catalogue::<action::Definition>()?;
    let known = keys.into_iter().collect::<BTreeSet<_>>();
    let mut variants = BTreeMap::new();
    for &key in &known {
        let arte = artes.get(key)?;
        let action = actions.get(&arte.action)?;
        if let Some(base) = &arte.menu.elemental_base {
            known.contains(base).require_with(|| {
                format!("elemental arte {key} requires {base} in the same list")
            })?;
            if let Some(other) = variants.insert((base, arte.rules.element), key) {
                anyhow::bail!("{other} and {key} replace {base} with the same element");
            }
        }
        if matches!(&action.execution, Execution::Technique { variants, .. } if !variants.is_empty())
        {
            arte.validate_skill(library, action, Some(profile))
                .map_err(|error| library.attribute(&key.entry_path(), error))?;
        }
    }
    Ok(())
}

fn is_spirit_summon(library: &Library, execution: &Execution) -> Result<bool> {
    if let Execution::Cast { release } = execution
        && let Release::Scene { scene } = release.as_ref()
    {
        let scene = library.entry(scene)?;
        return Ok(matches!(scene.spell_recipe, Some(SpellRecipe::Summon(_))));
    }
    Ok(false)
}

pub(crate) fn require_enemy_spell<'a>(
    library: &'a Library,
    key: &Key,
) -> Result<(&'a Entry, &'a Release)> {
    let arte = library.entry(key)?;
    let action = library.entry(&arte.action)?;
    let Execution::Cast { release } = &action.execution else {
        anyhow::bail!(
            "spell arte {key} requires a cast action, got {}",
            arte.action
        );
    };
    (!is_spirit_summon(library, &action.execution)?)
        .require_with(|| format!("enemy spell {key} uses a party-only spirit summon"))?;
    Ok((arte, release))
}

pub(crate) fn require_periodic_spell(library: &Library, key: &Key) -> Result<()> {
    let (arte, release) = require_enemy_spell(library, key)?;
    // Only enemy aim produces an opponent pulse. Charge transfers TP directly.
    let allied = arte.rules.capabilities.target != super::TechniqueTarget::Enemy;
    let support = match release {
        Release::Support { spell } => {
            allied || matches!(spell.benefit, SupportBenefit::Charge { .. })
        }
        Release::Timeline(spell) => allied && !spell.benefits.is_empty(),
        Release::Scene { .. } | Release::Resident { .. } => false,
    };
    support
        .require_with(|| format!("periodic release requires a resident support spell, got {key}"))
}

#[symphonia_script::asset(sparse(menu), omit_none, strict)]
pub struct Entry {
    pub action: crate::action::Key,
    /// Artwork shared by party and enemy timelines for this arte.
    pub skill: Option<crate::battle_scene::document::Key>,
    pub rules: Definition,
    pub menu: Menu,
    #[serde(default, skip_serializing_if = "crate::menu::Caption::missing")]
    #[asset_schema(as = "Value")]
    pub text: crate::menu::Caption<NamedText>,
}
#[symphonia_script::asset(omit_none, Default, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct Menu {
    /// Selects the optional technique-menu marker sprite; zero means no marker.
    #[serde(skip_serializing_if = "crate::defaults::is_default")]
    pub rank: u8,
    /// Event-only menu entries remain hidden until acquired.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub event_only: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub forget_with: Vec<Key>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub field_use: Option<TechniqueUse>,
    /// The base link enables elemental substitution and optional permanent learning.
    pub elemental_base: Option<Key>,
    /// Number of uses of the base arte needed to trigger this alternative.
    #[serde(skip_serializing_if = "crate::defaults::is_default")]
    pub elemental_uses: u16,
}

impl Catalogue {
    pub(crate) fn from_library(library: &Library) -> Result<Self> {
        let entries = library.catalogue::<Entry>()?.clone();
        let mut learning = BTreeMap::new();
        let sheets = library.catalogue::<crate::characters::Learning>()?;
        for (owner, character) in library.catalogue::<crate::characters::Entry>()?.iter() {
            if character.initial.is_none() {
                continue;
            }
            let sheet = crate::resources::Key::new(owner.as_str())?;
            let ordered = sheets
                .get(&sheet)
                .map(crate::resources::ordered_keys)
                .unwrap_or_default();
            learning.insert(owner.clone(), std::sync::Arc::new(ordered));
        }
        let mut catalogue = Self::new(entries, learning)?;
        catalogue.native_priority = library.native_priorities::<Entry>(BINDINGS)?;
        Ok(catalogue)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::tests::Fixture;
    use serde_json::json;

    #[test]
    fn ordinary_learning_excludes_special_levels_and_acquisition_routes() -> Result<()> {
        let mut arte: Entry = serde_json::from_value(json!({
            "action":"battle/artes/thrust", "rules":{}
        }))?;
        for (level, expected) in [
            (0, None),
            (1, Some(1)),
            (250, Some(250)),
            (251, None),
            (257, None),
        ] {
            arte.rules.required_level = level;
            assert_eq!(arte.learning_level(), expected);
        }
        arte.rules.required_level = 6;
        arte.menu.event_only = true;
        assert_eq!(arte.learning_level(), None);
        arte.menu.event_only = false;
        arte.menu.elemental_base = Some(Key::new("battle/artes/thrust")?);
        assert_eq!(arte.learning_level(), None);
        Ok(())
    }

    crate::scenarios! {
        setup { let fixture = Fixture::new(); }

        skill_effects_follow_the_selected_profile {
            let library = fixture.open(&[])?;
            let arte: Entry = serde_json::from_value(json!({"action":"battle/artes/test","rules":{}}))?;
            let action: action::Definition = serde_json::from_value(json!({"execution":{
                "kind":"technique",
                "track":{"duration":10,"recovery":2,"events":[]},
                "variants":{"battle/profiles/caster":{"duration":10,"recovery":2,"events":[],
                    "presentation":[[0,{"skill_effect":{"member":1}}]]}}
            }}))?;
            let caster = ProfileKey::new("battle/profiles/caster")?;
            let fighter = ProfileKey::new("battle/profiles/fighter")?;
            arte.validate_skill(&library, &action, Some(&fighter))?;
        } => [arte.validate_skill(&library, &action, Some(&caster)).is_err()];

        elemental_base_drives_menu_membership_and_checks_the_final_pair {
            let base = Key::new("battle/artes/thrust")?;
            let variant = Key::new("battle/artes/ice-thrust")?;
            crate::check::install! { fixture, "base";
                "battle/artes/thrust/action.jsonc" => json {"execution":{"kind":"martial","duration":30,"recovery":10,"events":[]}};
                base.entry_path() => json {"action":base,"rules":{"tp_cost":4,"capabilities":{"family":"basic"}}};
            }
            let linked = json!({
                "action":base, "rules":{"tp_cost":7,"element":"ice","capabilities":{"family":"arcane"}},
                "menu":{"elemental_base":base}
            });
            fixture.publish("base", &variant.entry_path(), linked.clone());
            let copy = Key::new("battle/artes/other-ice-thrust")?;
            fixture.publish("base", &copy.entry_path(), linked.clone());
            let library = fixture.open(&[])?;
            let profile = ProfileKey::new("battle/profiles/fighter")?;
            validate_profile_skills(&library, &profile, [&base, &variant])?;
            validate_profile_skills(&library, &profile, [&base, &copy])?;
            assert!(validate_profile_skills(&library, &profile, [&variant]).is_err());
            let error =
                validate_profile_skills(&library, &profile, [&base, &variant, &copy]).unwrap_err();
            for key in [&base, &variant, &copy] {
                assert!(error.to_string().contains(key.as_str()), "{error}");
            }
            let prepared = library.artes()?;
            assert!(prepared.entries[&base].menu.elemental_base.is_none());
            assert_eq!(prepared.entries[&variant].menu.elemental_base.as_ref(), Some(&base));
            let path=variant.entry_path();
            let edit=|(field,value)| fixture.admit("mod",&path,crate::check::changed(&linked,field,value));
            crate::check::cases!{edit;
                ("/menu/elemental_uses",json!(999)) => ok;
                ("/menu/elemental_uses",json!(1000)) => [r#"$["menu"]["elemental_uses"]"#];
            }
            for capabilities in [
                json!({"requires_overlimit":true}),
                json!({"hp_below_percent":30}),
                json!({"summon":true}),
                json!({"target":"ally"}),
                json!({"revives":true}),
                json!({"offensive":true}),
                json!({"aerial":true}),
            ] {
                crate::library::tests::expect_failure(edit(("/rules/capabilities",capabilities)),
                    &[&path,r#"$["menu"]["elemental_base"]"#]);
            }
        }
    }
}
