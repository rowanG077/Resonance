//! Actual named arte rules; runtime handles belong only to encounter preparation.
use super::{Catalogue, Definition};
use crate::{
    action::{self, Execution, Release},
    battle_scene::{SpellRecipe, document as scene},
    library::Library,
    menu_data::{MenuTechniques, NamedText, Technique, TechniqueUse},
};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
pub const BINDINGS: &str = "bindings/artes.jsonc";
pub type Key = crate::resources::Key<Entry>;
impl crate::resources::Resource for Entry {
    const FAMILY: &'static str = "arte";
    const ROOT: &'static str = "battle/artes";
    const ENTRY: &'static str = "arte.jsonc";
    fn validate_links(&self, _: &Key, library: &Library) -> Result<()> {
        crate::resources::property(r#"$["action"]"#, self.validate_action(library))?;
        if let Some(base) = &self.menu.elemental_base {
            crate::resources::property(
                r#"$["menu"]["elemental_base"]"#,
                library
                    .catalogue::<Entry>()?
                    .get(base)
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

    fn validate_elemental_base(&self, base: &Entry) -> Result<()> {
        ensure!(
            base.menu.elemental_base.is_none(),
            "an elemental variant cannot itself be a base"
        );
        ensure!(
            self.rules.element.is_some(),
            "elemental variant needs rules.element"
        );
        self.rules
            .capabilities
            .validate_elemental_variant(base.rules.capabilities)
    }

    fn validate_action(&self, library: &Library) -> Result<()> {
        let action = library
            .catalogue::<action::Definition>()?
            .get(&self.action)?;
        let spell = self.rules.capabilities.spell;
        let valid = match action.execution {
            Execution::Technique { .. } | Execution::Martial(_) => !spell,
            Execution::Cast { .. } | Execution::Spell(_) => spell,
            Execution::Unavailable => true,
            _ => false,
        };
        ensure!(
            valid,
            "rules.capabilities.spell={spell} requires a {} action, got {}",
            if spell {
                "cast or spell"
            } else {
                "technique or martial"
            },
            self.action
        );
        if let Execution::Technique {
            weapon_model: Some(action::WeaponModel::Skill(_)),
            ..
        } = action.execution
        {
            ensure!(
                self.skill.is_some(),
                "weapon_model.skill in {} requires a skill scene on the arte",
                self.action
            );
        }
        // Summon Heart has the capability but uses an ordinary fixed pattern.
        ensure!(
            self.rules.capabilities.summon || !is_spirit_summon(library, &action.execution)?,
            "spirit summon action {} requires rules.capabilities.summon=true",
            self.action
        );
        Ok(())
    }
}

fn is_spirit_summon(library: &Library, execution: &Execution) -> Result<bool> {
    if let Execution::Cast { release } = execution
        && let Release::Scene { scene } = release.as_ref()
    {
        let scene = library.catalogue::<scene::Definition>()?.get(scene)?;
        return Ok(matches!(scene.spell_recipe, Some(SpellRecipe::Summon(_))));
    }
    Ok(false)
}

pub(crate) fn require_enemy_spell<'a>(
    library: &'a Library,
    key: &Key,
) -> Result<(&'a Entry, &'a Execution)> {
    let arte = library.catalogue::<Entry>()?.get(key)?;
    let action = library
        .catalogue::<action::Definition>()?
        .get(&arte.action)?;
    ensure!(
        matches!(
            action.execution,
            Execution::Cast { .. } | Execution::Spell(_)
        ),
        "spell arte {key} requires a cast or spell action, got {}",
        arte.action
    );
    ensure!(
        !is_spirit_summon(library, &action.execution)?,
        "enemy spell {key} uses a party-only spirit summon"
    );
    Ok((arte, &action.execution))
}

pub(crate) fn require_periodic_spell(library: &Library, key: &Key) -> Result<()> {
    use crate::battle_projectile::SupportBenefit;
    let (arte, execution) = require_enemy_spell(library, key)?;
    // Only enemy aim produces an opponent pulse. Charge transfers TP directly.
    let allied = arte.rules.capabilities.target != super::TechniqueTarget::Enemy;
    let support = match execution {
        Execution::Cast { release } => match release.as_ref() {
            Release::Support { spell } => {
                allied || matches!(spell.benefit, SupportBenefit::Charge { .. })
            }
            Release::Scene { .. } | Release::Resident { .. } => false,
        },
        Execution::Spell(spell) => allied && !spell.benefits.is_empty(),
        _ => false,
    };
    ensure!(
        support,
        "periodic release requires a resident support spell, got {key}"
    );
    Ok(())
}

#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    pub action: crate::action::Key,
    /// Artwork shared by party and enemy timelines for this arte.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skill: Option<crate::battle_scene::document::Key>,
    pub rules: Definition,
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub menu: Menu,
    #[serde(default, skip_serializing_if = "Value::is_null")]
    pub text: Value,
}
#[derive(
    Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, symphonia_script::AssetSchema,
)]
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub elemental_base: Option<Key>,
    /// Number of uses of the base arte needed to trigger this alternative.
    #[serde(skip_serializing_if = "crate::defaults::is_default")]
    pub elemental_uses: u16,
}

impl crate::menu::Captioned for Entry {
    type Caption = NamedText;
    const CAPTION_KIND: &'static str = "arte";
    const NAME_KIND: &'static str = "technique";
    fn text(&self) -> &Value {
        &self.text
    }
}

pub struct Prepared {
    pub catalogue: Catalogue,
    pub menu: MenuTechniques,
    pub unison_members: BTreeSet<crate::characters::Key>,
}
pub fn load(files: &crate::prepared::Files) -> Result<Prepared> {
    load_namespace(
        files
            .library()
            .context("arte metadata namespace is unavailable")?,
    )
}
pub fn load_namespace(library: &crate::library::Library) -> Result<Prepared> {
    let catalogue = Catalogue::from_library(library)?;
    let unison = library
        .document::<crate::battle_unison::Catalogue>(crate::battle_unison::PATH)
        .ok();
    let actions = library.catalogue::<action::Definition>()?;
    let mut menu = MenuTechniques::new();
    for (key, entry) in catalogue.entries.iter() {
        let rule = &entry.rules;
        let execution = &actions.get(&entry.action)?.execution;
        menu.insert(
            key.clone(),
            Technique {
                target: rule.capabilities.target,
                tp: rule.tp_cost,
                spell: rule.capabilities.spell,
                unison_usable: unison
                    .is_some_and(|u| u.eligible_ingredient(key, entry, execution).is_some()),
                rank: entry.menu.rank,
                element: rule.element_index(),
                level: rule.required_level,
                route: if entry.menu.event_only {
                    3
                } else {
                    match rule.learning.route {
                        None => 0,
                        Some(super::LearningRoute::Technical) => 1,
                        Some(super::LearningRoute::Strike) => 2,
                    }
                },
                prerequisite: rule.learning.parent.clone(),
                alternatives: entry.menu.forget_with.clone(),
                field_use: entry.menu.field_use,
                elemental: entry.menu.elemental_base.is_some(),
            },
        );
    }
    Ok(Prepared {
        catalogue,
        menu,
        unison_members: unison
            .into_iter()
            .flat_map(|u| u.members.keys().cloned())
            .collect(),
    })
}

impl Catalogue {
    pub fn from_library(library: &crate::library::Library) -> Result<Self> {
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
            learning.insert(owner.clone(), ordered);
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

    #[test]
    fn elemental_base_drives_menu_membership_and_checks_the_final_pair() -> Result<()> {
        let fixture = Fixture::new();
        let base = Key::new("battle/artes/thrust")?;
        let variant = Key::new("battle/artes/ice-thrust")?;
        fixture.publish(
            "base",
            "battle/artes/thrust/action.jsonc",
            json!({"execution":{"kind":"martial","duration":30,"recovery":10,"events":[]}}),
        );
        fixture.publish(
            "base",
            &base.entry_path(),
            json!({"action":base,"rules":{"tp_cost":4,"capabilities":{"family":"basic"}}}),
        );
        let linked = json!({
            "action":base, "rules":{"tp_cost":7,"element":"ice","capabilities":{"family":"arcane"}},
            "menu":{"elemental_base":base}
        });
        fixture.publish("base", &variant.entry_path(), linked.clone());
        let prepared = load_namespace(&fixture.open(&[])?)?;
        assert!(!prepared.menu[&base].elemental);
        assert!(prepared.menu[&variant].elemental);
        for capabilities in [
            json!({"requires_overlimit":true}),
            json!({"hp_below_percent":30}),
            json!({"summon":true}),
            json!({"target":"ally"}),
            json!({"revives":true}),
            json!({"offensive":true}),
            json!({"aerial":true}),
        ] {
            let mut edited = linked.clone();
            edited["rules"]["capabilities"] = capabilities;
            fixture.publish("mod", &variant.entry_path(), edited);
            let error = format!("{:#}", fixture.open(&["mod"]).unwrap_err());
            assert!(
                error.contains(&variant.entry_path())
                    && error.contains(r#"$["menu"]["elemental_base"]"#),
                "{error}"
            );
        }
        Ok(())
    }
}
