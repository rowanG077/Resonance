//! Named enemies reference the same action documents as party members.
use super::*;
use crate::{diagnostics::Diagnostics, library::Snapshot};
use anyhow::{Context, Result, ensure};
use std::collections::BTreeMap;
pub const MAPPINGS: &str = "bindings/enemies.jsonc";
pub type Key = crate::resources::Key<Entry>;
pub type EffectsKey = crate::resources::Key<crate::battle_effect::document::Definition>;
impl crate::resources::Resource for crate::battle_effect::document::Definition {
    const FAMILY: &'static str = "native_enemy_effects";
    const ROOT: &'static str = "battle/enemies";
    const ENTRY: &'static str = "effects.jsonc";
}
#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct Effect {
    pub bank: EffectsKey,
    pub program: u16,
}
impl crate::resources::Resource for Entry {
    const FAMILY: &'static str = "enemy";
    const ROOT: &'static str = "battle/enemies";
    const ENTRY: &'static str = "enemy.jsonc";
    fn validate(&self) -> Result<()> {
        self.rules.body_collider.validate()
    }
    fn validate_links(&self, _: &Key, library: &crate::library::Library) -> Result<()> {
        use crate::{
            action::{self, Execution},
            arte::document::{require_enemy_spell, require_periodic_spell},
            resources::property,
        };
        let actions = library.catalogue::<action::Definition>()?;
        for (index, row) in self.rules.actions.rows.iter().enumerate() {
            let path = format!(r#"$["rules"]["actions"]["rows"][{index}]["execution"]"#);
            match &row.execution {
                Some(rules::Execution::Action(key)) => {
                    let valid = match &actions.get(key)?.execution {
                        Execution::Enemy { .. } | Execution::Martial(_) => true,
                        Execution::Cast { release } => {
                            matches!(**release, action::Release::Timeline(_))
                        }
                        _ => false,
                    };
                    property(path, valid.then_some(()).with_context(|| format!(
                        "direct enemy action {key} must be enemy, martial or a timeline cast. Use a spell arte for profile-based cast actions"
                    )))?;
                }
                Some(rules::Execution::Spell { spell }) => {
                    property(
                        format!(r#"{path}["spell"]"#),
                        require_enemy_spell(library, spell),
                    )?;
                }
                None => {}
            }
        }
        if let Some(periodic) = &self.rules.periodic_spell {
            property(
                r#"$["rules"]["periodic_spell"]["interval_ticks"]"#,
                (periodic.interval_ticks > 0)
                    .then_some(())
                    .context("periodic spell interval must be positive"),
            )?;
            property(
                r#"$["rules"]["periodic_spell"]["choices"]"#,
                (!periodic.choices.is_empty())
                    .then_some(())
                    .context("periodic spell needs at least one choice"),
            )?;
            for (index, spell) in periodic.choices.iter().enumerate() {
                property(
                    format!(r#"$["rules"]["periodic_spell"]["choices"][{index}]"#),
                    require_periodic_spell(library, spell),
                )?;
            }
        }
        Ok(())
    }
}
#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    pub monster: crate::monster::Key,
    pub rules: Rules,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artwork: Option<crate::battle_model::document::enemy::Definition>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effects: Option<EffectsKey>,
}
pub use super::rules::Rules;
#[derive(Debug)]
pub struct Captured {
    pub monster: crate::monster::Key,
    pub definition: Rules,
    pub artwork: Option<crate::battle_model::document::enemy::Captured>,
    pub effects: Option<(EffectsKey, crate::battle_effect::SourceBank)>,
    /// The encounter captures action media once across enemies and party members.
    pub actions: BTreeMap<crate::action::Key, crate::action::Definition>,
    pub presentation_effects: BTreeMap<EffectsKey, crate::battle_effect::SourceBank>,
}
pub fn capture(
    snapshot: &mut Snapshot,
    key: &Key,
    diagnostics: &Diagnostics,
    cancelled: &impl Fn() -> bool,
) -> Result<Captured> {
    ensure!(!cancelled(), "enemy preparation cancelled");
    let entry: Entry = snapshot.capture_resource(key)?;
    snapshot.capture_resource(&entry.monster)?;
    let definition = entry.rules;
    let mut actions = BTreeMap::new();
    let spells = definition
        .spells()
        .map(|arte| Ok(snapshot.resource(arte)?.action.clone()))
        .collect::<Result<Vec<_>>>()?;
    for action in definition
        .actions
        .rows
        .iter()
        .filter_map(|row| row.execution.as_ref()?.action())
        .chain(&spells)
    {
        if !actions.contains_key(action) {
            actions.insert(action.clone(), snapshot.capture_resource(action)?);
        }
    }
    let artwork = if let Some(artwork) = entry.artwork {
        crate::battle_model::document::enemy::capture(
            snapshot,
            &key.entry_path(),
            artwork,
            &definition.null_motions,
            diagnostics,
            cancelled,
        )?
    } else {
        None
    };
    let effects = entry
        .effects
        .map(|key| -> Result<_> {
            snapshot.capture_resource(&key)?;
            let bank = crate::battle_effect::document::capture(
                snapshot,
                &key.entry_path(),
                diagnostics,
                cancelled,
            )?;
            Ok((key, bank))
        })
        .transpose()?;
    let mut presentation_effects = BTreeMap::new();
    if let Some(Opening::Entrance(entrance)) = definition
        .presentation
        .as_ref()
        .and_then(|presentation| presentation.opening.as_ref())
    {
        for (_, cue) in &entrance.cues {
            if let EntranceCue::Effect(effect) = cue {
                if !presentation_effects.contains_key(&effect.bank) {
                    snapshot.capture_resource(&effect.bank)?;
                    let bank = match &effects {
                        Some((key, bank)) if key == &effect.bank => bank.clone(),
                        _ => crate::battle_effect::document::capture(
                            snapshot,
                            &effect.bank.entry_path(),
                            diagnostics,
                            cancelled,
                        )?,
                    };
                    presentation_effects.insert(effect.bank.clone(), bank);
                }
                ensure!(
                    presentation_effects[&effect.bank]
                        .programs
                        .get(usize::from(effect.program))
                        .is_some(),
                    "missing entrance effect program {}",
                    effect.program
                );
            }
        }
    }
    ensure!(!cancelled(), "enemy preparation cancelled");
    Ok(Captured {
        monster: entry.monster,
        definition,
        artwork,
        effects,
        actions,
        presentation_effects,
    })
}
