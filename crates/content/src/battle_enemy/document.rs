//! Named enemies reference the same action documents as party members.
use super::*;
use crate::battle_effect::SourceBank;
use crate::prelude::*;
pub const MAPPINGS: &str = "bindings/enemies.jsonc";
pub type Key = crate::resources::Key<Entry>;
pub type EffectsKey = crate::resources::Key<crate::battle_effect::document::Definition>;
impl crate::resources::Resource for crate::battle_effect::document::Definition {
    resource_paths!("native_enemy_effects", "battle/enemies", "effects.jsonc");
}
#[symphonia_script::asset(strict)]
pub struct Effect {
    pub bank: EffectsKey,
    pub program: u16,
}
impl crate::resources::Resource for Entry {
    resource_paths!("enemy", "battle/enemies");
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
#[symphonia_script::asset(omit_none, strict)]
pub struct Entry {
    pub monster: crate::monster::Key,
    pub rules: Rules,
    pub artwork: Option<crate::battle_model::document::enemy::Definition>,
    pub effects: Option<EffectsKey>,
}
pub use super::rules::Rules;
/// Periodic releases need artwork, but only executable rows install model clips.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActionUse {
    Performed,
    Periodic,
}

pub type Actions = BTreeMap<crate::action::Key, ActionUse>;

#[derive(Debug)]
pub struct Captured {
    pub monster: crate::monster::Key,
    pub definition: Rules,
    pub artwork: Option<crate::battle_model::document::enemy::Captured>,
    pub effects: Option<Arc<SourceBank>>,
    pub actions: Actions,
}
/// Resources shared by every reserve in this encounter.
#[derive(Default)]
pub struct Dependencies {
    pub actions: crate::action::Selection,
    pub entrances: BTreeMap<EffectsKey, Arc<SourceBank>>,
}

pub fn capture(
    snapshot: &mut Snapshot,
    key: &Key,
    dependencies: &mut Dependencies,
) -> Result<Captured> {
    let selected = &mut dependencies.actions;
    let entrances = &mut dependencies.entrances;
    let entry: Entry = snapshot.capture_resource(key)?;
    snapshot.resource(&entry.monster)?;
    let definition = entry.rules;
    // Retain executable keys for this model. The encounter owns one action
    // catalogue across all combatants, including periodic spell releases.
    let library = snapshot.library().clone();
    let mut spell_action = |key: &crate::arte::document::Key| {
        snapshot.resource(key)?;
        selected.include(&library, key, None).cloned()
    };
    let mut actions = Actions::new();
    for row in &definition.actions.rows {
        let action = match &row.execution {
            Some(rules::Execution::Action(key)) => key.clone(),
            Some(rules::Execution::Spell { spell }) => spell_action(spell)?,
            None => continue,
        };
        actions.insert(action, ActionUse::Performed);
    }
    if let Some(periodic) = &definition.periodic_spell {
        for spell in &periodic.choices {
            let key = spell_action(spell)?;
            actions.entry(key).or_insert(ActionUse::Periodic);
        }
    }
    for key in actions.keys() {
        selected.enemy(&library, key, snapshot.resource(key)?)?;
    }
    let artwork = if let Some(artwork) = entry.artwork {
        crate::battle_model::document::enemy::capture(
            snapshot,
            &key.entry_path(),
            artwork,
            &definition.null_motions,
        )?
    } else {
        None
    };
    let mut bank = |key: &EffectsKey| -> Result<_> {
        snapshot.resource(key)?;
        crate::battle_effect::document::capture(snapshot, &key.entry_path()).map(Arc::new)
    };
    let effects = match &entry.effects {
        Some(key) => Some(match entrances.get(key) {
            Some(shared) => shared.clone(),
            None => bank(key)?,
        }),
        None => None,
    };
    if let Some(Opening::Entrance(entrance)) = definition
        .presentation
        .as_ref()
        .and_then(|p| p.opening.as_ref())
    {
        for (_, cue) in &entrance.cues {
            let EntranceCue::Effect(effect) = cue else {
                continue;
            };
            if let std::collections::btree_map::Entry::Vacant(slot) =
                entrances.entry(effect.bank.clone())
            {
                let shared = effects
                    .as_ref()
                    .filter(|_| entry.effects.as_ref() == Some(&effect.bank));
                slot.insert(match shared {
                    Some(shared) => shared.clone(),
                    None => bank(&effect.bank)?,
                });
            }
            (usize::from(effect.program) < entrances[&effect.bank].programs.len())
                .require_with(|| format!("missing entrance effect program {}", effect.program))?;
        }
    }
    snapshot.check()?;
    Ok(Captured {
        monster: entry.monster,
        definition,
        artwork,
        effects,
        actions,
    })
}
