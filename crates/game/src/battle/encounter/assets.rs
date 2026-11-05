//! Owned, verified encounter inputs. Loading never changes the retained field.
#[path = "named.rs"]
mod named;
use super::{Enemies, PrepareOptions, Prepared, placement::party_positions};
use crate::battle::model;
use anyhow::{Context, Result, ensure};
use resonance_battle::ArteScene;
use resonance_content::{
    action, arte,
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

/// Live encounters can borrow startup data. A recorded action can be
/// observed outside the story event that would normally start the battle.
pub enum Capture<'a> {
    Battle(Setup, Option<&'a super::Common>),
    #[cfg(feature = "test-support")]
    Fixture(Setup),
}

impl From<Setup> for Capture<'_> {
    fn from(setup: Setup) -> Self {
        Self::Battle(setup, None)
    }
}

/// Verified CPU/art inputs can also enumerate required audio during cooking.
/// A live encounter resolves available audio before binding simulation requests.
pub struct Assets {
    pub authored_cutins: BTreeMap<ArteScene, resonance_content::font::UiTexture>,
    pub setup: Setup,
    pub(super) events: Option<crate::battle::event::Plan>,
    /// The sound bindings used when selecting the encounter's actions and event media.
    pub audio: Arc<resonance_content::battle_audio::document::Catalogue>,
    event_audio: Selection,
    pub files: Files,
    pub(super) effect_models: model::EffectModels,
    pub(super) effect_programs: crate::battle::effect_program::cache::Programs,
    pub stage: Stage,
    pub(super) lineups: Option<resonance_content::battle_victory::Lineups>,
    pub ui: Art,
    pub catalogue: Arc<arte::Catalogue>,
    pub unison: Arc<resonance_content::battle_unison::Catalogue>,
    pub(super) unison_plan: crate::battle::unison::Plan,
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
    pub(super) enemy_inputs: Vec<EnemyInput>,
    pub(super) actions: super::resources::SelectedActions,
    pub(super) scenes: BTreeMap<
        resonance_content::battle_scene::document::Key,
        EncounterScene<Option<Arc<SourceBank>>>,
    >,
    pub common_effects: Option<Arc<SourceBank>>,
    pub technique_effects: Option<Arc<SourceBank>>,
    pub authored_effects: BTreeMap<resonance_content::action::EffectKey, Arc<SourceBank>>,
    pub stage_effects: Option<Arc<SourceBank>>,
    pub(super) presentation_effects:
        BTreeMap<resonance_content::battle_enemy::document::EffectsKey, Arc<SourceBank>>,
    pub arte_scenes: BTreeMap<ArteScene, EncounterScene<Option<Arc<SourceBank>>>>,
}

/// One resource slot serves all its spawns, including reserves.
pub(super) struct EnemyInput {
    pub slot: u8,
    pub definition: battle_enemy::rules::Rules,
    pub model: Option<battle_model::document::enemy::Captured>,
    pub motions: BTreeMap<u16, Arc<resonance_content::animation::Motion>>,
    pub effects: Option<Arc<SourceBank>>,
}

impl Assets {
    pub fn enemy_effects(&self, slot: usize) -> Option<&SourceBank> {
        self.enemy_inputs.get(slot)?.effects.as_deref()
    }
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
        let (scene, bank) = resonance_content::battle_scene::document::capture(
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
    pub(super) weapon_attachment: battle_profile::WeaponAttachment,
    pub(super) form_unison: Option<crate::battle::unison::FormTracks>,
    pub(super) form_weapon: Option<battle_model::Weapon>,
    pub(super) costume_weapon: Option<battle_model::Weapon>,
    pub(super) event_body: Option<
        Box<(
            battle_model::Party,
            battle_profile::ProfileBody,
            battle_profile::WeaponAttachment,
        )>,
    >,
    pub character: resonance_content::characters::Key,
    pub(super) action_profile: resonance_content::battle_rules::ProfileKey,
    pub(super) actions: BTreeSet<resonance_content::action::Key>,
    pub(super) weapon_models: BTreeSet<(Option<u16>, u8)>,
    pub position: [f32; 3],
    pub(super) source: battle_model::Party,
    pub(super) prepared_body: Option<Arc<super::CommonBody>>,
    pub(super) equipment: BTreeMap<resonance_content::items::Key, EquipmentKind>,
    pub(super) motions: BTreeMap<u16, Arc<resonance_content::animation::Motion>>,
}

impl Assets {
    /// An arte can provide different cut-ins for its spell, skill, and battle form.
    pub fn cutins(&self) -> BTreeMap<ArteScene, &resonance_content::battle_scene::Texture> {
        self.arte_scenes
            .iter()
            .filter_map(|(&id, scene)| Some((id, scene.choreography.cutin.as_ref()?)))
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

/// Retain the arte key through selection. Two aliases can share artwork while
/// keeping independent rules, feedback, and menu identities.
#[derive(Default)]
pub(super) struct SelectedArtes {
    pub actions: BTreeSet<action::Key>,
    pub scenes: BTreeMap<ArteScene, resonance_content::battle_scene::document::Key>,
    pub weapon_models: BTreeSet<(Option<u16>, u8)>,
}

impl SelectedArtes {
    pub(super) fn select(
        &mut self,
        library: &resonance_content::library::Library,
        catalogue: &arte::Catalogue,
        key: &arte::document::Key,
    ) -> Result<()> {
        use action::{Execution, Release, WeaponModel};
        let (index, arte) = catalogue.entries().lookup(key)?;
        let action = &arte.action;
        self.actions.insert(action.clone());
        let definition = library.catalogue::<action::Definition>()?.get(action)?;
        let index = u16::try_from(index)?;
        match &definition.execution {
            Execution::Technique { weapon_model, .. } => {
                if let Some(WeaponModel::Techniques(slot)) = *weapon_model {
                    self.weapon_models.insert((None, slot));
                }
                if let Some(scene) = &arte.skill {
                    self.scenes.insert(ArteScene::Skill(index), scene.clone());
                    // A portrait-only scene has no effect bank to attach a weapon to.
                    if let Some(WeaponModel::Skill(slot)) = *weapon_model
                        && library.catalogue()?.get(scene)?.effects.is_some()
                    {
                        self.weapon_models.insert((Some(index), slot));
                    }
                }
            }
            Execution::Cast { release } => {
                if let Release::Scene { scene } = release.as_ref() {
                    self.scenes.insert(ArteScene::Spell(index), scene.clone());
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn enemy(
        &mut self,
        library: &resonance_content::library::Library,
        catalogue: &arte::Catalogue,
        definition: &action::Definition,
    ) -> Result<()> {
        use resonance_content::battle_action::EnemyEvent;
        if let Some(track) = definition.enemy() {
            let mut skills = BTreeSet::from_iter(track.effect_skill());
            for (_, event) in track.events() {
                skills.extend(track.event_skill(event)?);
                if let EnemyEvent::ReleaseSpell { technique, .. } = event {
                    self.select(library, catalogue, technique)?;
                }
            }
            for skill in skills {
                let (index, arte) = catalogue.entries().lookup(skill)?;
                let index = u16::try_from(index)?;
                let scene = arte
                    .skill
                    .as_ref()
                    .with_context(|| format!("missing skill artwork for {skill}"))?;
                self.scenes.insert(ArteScene::Skill(index), scene.clone());
            }
        }
        Ok(())
    }
}

pub(super) fn learned_actions<'a>(
    library: &resonance_content::library::Library,
    catalogue: &arte::Catalogue,
    characters: impl IntoIterator<Item = &'a resonance_content::characters::Key>,
) -> Result<SelectedArtes> {
    let mut learned = SelectedArtes::default();
    for character in characters {
        for key in catalogue.learned_by(character)? {
            learned.select(library, catalogue, key)?;
        }
    }
    Ok(learned)
}
