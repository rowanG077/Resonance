//! Owned, verified encounter inputs. Loading never changes the retained field.
#[path = "named.rs"]
mod named;
use super::{Enemies, PrepareOptions, Prepared, placement::party_positions};
use crate::battle::model;
use anyhow::{Context, Result, ensure};
use resonance_content::{
    arte,
    battle_audio::Selection,
    battle_effect::{self, SourceBank},
    battle_enemy, battle_model, battle_profile,
    battle_stage::Stage,
    battle_ui::Art,
    menu_data::MenuData,
    prepared::Files,
    session::SessionData,
};
use resonance_events::{battle::Setup, party::Party};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

#[derive(Clone, Copy)]
pub(super) enum EquipmentKind {
    Weapon,
    NonvisualWeapon,
    Shield,
}

/// Verified CPU/art inputs can also enumerate required audio during cooking.
/// A live encounter resolves available audio before binding simulation requests.
pub struct Assets {
    pub authored_cutins: BTreeMap<u16, resonance_content::font::UiTexture>,
    pub setup: Setup,
    pub(super) events: Option<crate::battle::event::Plan>,
    event_audio: Selection,
    pub files: Files,
    pub(super) effect_models: model::EffectModels,
    pub(super) effect_programs: crate::battle::effect_program::cache::Programs,
    pub stage: Stage,
    pub(super) lineups: Option<resonance_content::battle_victory::Lineups>,
    pub ui: Art,
    pub catalogue: Arc<arte::Catalogue>,
    pub unison: Arc<resonance_content::battle_unison::Catalogue>,
    pub(super) projectiles: resonance_content::battle_projectile::Table,
    pub(super) recoil: crate::battle::recoil::Parameters,
    pub(crate) victory: resonance_content::battle_victory::Performances,
    pub game_over: Option<crate::game_over::Assets>,
    pub enemies: Enemies,
    pub(super) party: Party,
    pub(super) party_profiles: battle_profile::Table,
    pub(in crate::battle) defense_system: resonance_content::battle_rules::DefenseSystem,
    pub(super) party_actors: Vec<PartyInput>,
    pub(super) weapons: BTreeMap<resonance_content::items::Key, battle_model::Weapon>,
    pub(super) enemy_definitions: BTreeMap<u8, battle_enemy::rules::Rules>,
    pub(super) actions: super::resources::SelectedActions,
    pub(super) scenes: BTreeMap<
        resonance_content::battle_scene::document::Key,
        EncounterScene<Option<Arc<SourceBank>>>,
    >,
    pub(super) enemy_models: BTreeMap<
        u8,
        (
            battle_model::document::enemy::Captured,
            BTreeMap<u16, Arc<resonance_content::animation::Motion>>,
        ),
    >,
    pub common_effects: Option<Arc<SourceBank>>,
    pub technique_effects: Option<Arc<SourceBank>>,
    pub authored_effects: BTreeMap<resonance_content::action::EffectKey, Arc<SourceBank>>,
    pub stage_effects: Option<Arc<SourceBank>>,
    pub enemy_effects: BTreeMap<u8, Arc<SourceBank>>,
    pub(super) presentation_effects:
        BTreeMap<resonance_content::battle_enemy::document::EffectsKey, Arc<SourceBank>>,
    pub spell_scenes: BTreeMap<u16, EncounterScene<Arc<SourceBank>>>,
    pub skill_scenes: BTreeMap<u16, EncounterScene<Arc<SourceBank>>>,
}

/// Choreography is immutable as the captured effect bank becomes a runtime resource.
#[derive(Clone)]
pub struct EncounterScene<B> {
    pub choreography: Arc<resonance_content::battle_scene::Scene>,
    pub bank: B,
}

impl<B> EncounterScene<B> {
    pub(super) fn map_bank<T>(
        &self,
        prepare: impl FnOnce(&B) -> Result<T>,
    ) -> Result<EncounterScene<T>> {
        Ok(EncounterScene {
            choreography: self.choreography.clone(),
            bank: prepare(&self.bank)?,
        })
    }
}

impl EncounterScene<Option<Arc<SourceBank>>> {
    pub(super) fn capture(
        snapshot: &mut resonance_content::library::Snapshot,
        key: &resonance_content::battle_scene::document::Key,
        diagnostics: &resonance_content::diagnostics::Diagnostics,
        cancelled: &impl Fn() -> bool,
    ) -> Result<Self> {
        let (scene, bank) = resonance_content::battle_scene::document::capture_key(
            snapshot,
            key,
            diagnostics,
            cancelled,
        )?;
        Ok(Self {
            choreography: Arc::new(scene),
            bank: bank.map(Arc::new),
        })
    }
}

pub(super) struct PartyInput {
    pub(super) form_unison: Option<crate::battle::unison::FormTracks>,
    pub(super) form_weapon: Option<battle_model::Weapon>,
    pub(super) event_body: Option<Box<(battle_model::Party, battle_profile::ProfileBody)>>,
    pub character: resonance_content::characters::Key,
    pub(super) actions: BTreeSet<resonance_content::action::Key>,
    pub(super) native_skills: BTreeSet<u16>,
    pub position: [f32; 3],
    pub(super) source: battle_model::Party,
    pub(super) prepared_body: Option<Arc<super::CommonBody>>,
    pub(super) equipment: BTreeMap<resonance_content::items::Key, EquipmentKind>,
    pub(super) motions: BTreeMap<u16, Arc<resonance_content::animation::Motion>>,
}

impl Assets {
    /// Native cut-in cues carry the original recipe number selected by the action.
    pub fn cutins(&self) -> BTreeMap<u16, &resonance_content::battle_scene::Texture> {
        self.actions
            .values()
            .filter_map(|action| {
                let resonance_content::action::Execution::NativeRecipe { original_arte } =
                    action.definition.execution
                else {
                    return None;
                };
                let scene = self.skill_scenes.get(&original_arte).or_else(|| {
                    self.spell_scenes
                        .get(&crate::battle::stored_spells::scene(original_arte)?)
                })?;
                Some((original_arte, scene.choreography.cutin.as_ref()?))
            })
            .collect()
    }

    /// Replay externally selected choreography without changing ordinary encounter assets.
    #[cfg(feature = "test-support")]
    pub fn bind_fixture_party_motion(
        &mut self,
        actor: usize,
        clip: u16,
        motion: resonance_content::animation::Motion,
    ) -> Result<()> {
        let input = self
            .party_actors
            .get_mut(actor)
            .context("fixture motion party actor is absent")?;
        ensure!(clip >= 100, "fixture motion must use an external slot");
        ensure!(
            !input.motions.contains_key(&clip),
            "fixture motion slot is already bound"
        );
        motion.validate(&input.source.body.skeleton)?;
        input.motions.insert(clip, Arc::new(motion));
        Ok(())
    }
}

pub(super) fn learned_actions<'a>(
    library: &resonance_content::library::Library,
    catalogue: &arte::Catalogue,
    characters: impl IntoIterator<Item = &'a resonance_content::characters::Key>,
) -> Result<BTreeSet<resonance_content::action::Key>> {
    let mut actions = BTreeSet::new();
    for character in characters {
        for key in catalogue.learned_by(character)? {
            actions.insert(
                library
                    .catalogue::<arte::document::Entry>()?
                    .get(key)?
                    .action
                    .clone(),
            );
        }
    }
    Ok(actions)
}

pub(super) fn choreography_keys(
    snapshot: &mut resonance_content::library::Snapshot,
    actions: BTreeSet<resonance_content::action::Key>,
) -> Result<[BTreeMap<u16, resonance_content::battle_scene::document::Key>; 2]> {
    use resonance_content::battle_scene::document::{Definition, Kind};
    let library = snapshot.library();
    let mut spells = BTreeSet::new();
    let mut skills = BTreeSet::new();
    for key in native_action_closure(library, actions)? {
        if let resonance_content::action::Execution::NativeRecipe { original_arte } = library
            .catalogue::<resonance_content::action::Definition>()?
            .get(&key)?
            .execution
        {
            if crate::battle::skill_scene::contains(original_arte) {
                skills.insert(original_arte);
            }
            spells.extend(
                crate::battle::stored_spells::scene(original_arte)
                    .or_else(|| crate::battle::summons::scene(original_arte)),
            );
        }
    }
    let mut bind = |kind: Kind, ids: BTreeSet<u16>| -> Result<BTreeMap<_, _>> {
        let bindings = snapshot
            .document::<resonance_content::resources::NativeBindings<Definition>>(kind.mapping())?;
        ids.into_iter()
            .map(|id| Ok((id, bindings.target(u32::from(id))?.clone())))
            .collect()
    };
    Ok([bind(Kind::Technique, spells)?, bind(Kind::Skill, skills)?])
}

pub(super) fn native_action_closure(
    library: &resonance_content::library::Library,
    mut keys: BTreeSet<resonance_content::action::Key>,
) -> Result<BTreeSet<resonance_content::action::Key>> {
    use resonance_content::{
        action::Execution,
        battle_action::{EnemyEvent, EnemyExecution},
        battle_enemy::document::{NATIVE_ACTIONS, NativeActions},
    };
    let mut pending = keys.clone();
    while let Some(key) = pending.pop_first() {
        let action = library
            .catalogue::<resonance_content::action::Definition>()?
            .get(&key)?;
        if let Execution::NativeEnemy {
            original_enemy,
            attack,
        } = &action.execution
        {
            let binding = library
                .document::<resonance_content::resources::NativeBindings<NativeActions>>(
                    NATIVE_ACTIONS,
                )?
                .target(u32::from(*original_enemy))?;
            let execution = library
                .catalogue::<NativeActions>()?
                .get(binding)?
                .0
                .get(attack)
                .context("native enemy action is missing")?;
            let mut magic = execution
                .events()
                .iter()
                .filter_map(|(_, event)| match event {
                    EnemyEvent::ReleaseSpell { technique, .. } => Some(*technique),
                    _ => None,
                })
                .collect::<BTreeSet<_>>();
            if let EnemyExecution::Spell(id) = execution.as_ref() {
                magic.insert(*id);
            }
            for selector in magic {
                let arte = library
                    .document::<resonance_content::battle_rules::NativeMatching>(
                        resonance_content::battle_rules::UNISON_MATCHING,
                    )?
                    .target(u32::from(selector))?;
                let child = library
                    .catalogue::<arte::document::Entry>()?
                    .get(arte)?
                    .action
                    .clone();
                if keys.insert(child.clone()) {
                    pending.insert(child);
                }
            }
        }
    }
    Ok(keys)
}
