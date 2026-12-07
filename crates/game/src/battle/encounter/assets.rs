//! Owned, verified encounter inputs. Loading never changes the retained field.
#[path = "named.rs"]
mod named;
use super::{Common, Enemies, PrepareOptions, Prepared, placement::party_positions};
use crate::battle::model;
use anyhow::{Context, Result, ensure};
use resonance_battle::ArteScene;
use resonance_content::{
    action, arte,
    battle_audio::{Selection, document::Catalogue as Audio},
    battle_effect::{self, SourceBank},
    battle_enemy, battle_model, battle_profile,
    battle_stage::Stage,
    battle_ui::Art,
    diagnostics::Diagnostics,
    library::Snapshot,
    menu_data::MenuData,
    prepared::Files,
    session::SessionData,
    sound::Role,
};
use resonance_events::{battle::Setup, party::Party};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

/// Keep a single captured descriptor per item. The actor owns its eligible set,
/// including reserve transfers and story equipment hidden under a battle form.
pub(super) type Equipment = BTreeMap<resonance_content::items::Key, Arc<battle_model::Attachment>>;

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
    pub menus: Arc<MenuData>,
    pub authored_cutins: BTreeMap<ArteScene, resonance_content::font::UiTexture>,
    pub setup: Setup,
    pub(super) events: Option<crate::battle::event::Plan>,
    /// The sound bindings used when selecting the encounter's actions and event media.
    pub audio: Arc<resonance_content::battle_audio::document::Catalogue>,
    event_audio: Selection,
    pub files: Files,
    pub(super) effect_models: model::EffectModels,
    pub(super) effect_programs: Arc<resonance_battle::EffectLibrary>,
    pub stage: Stage,
    pub(super) lineups: Option<resonance_content::battle_victory::Lineups>,
    pub ui: Art,
    pub rules: resonance_content::battle_rules::Captured,
    pub(super) unison_plan: crate::battle::unison::Plan,
    pub(crate) victory: resonance_content::battle_victory::Performances,
    pub game_over: Option<crate::game_over::Assets>,
    pub enemies: Enemies<EnemyInput>,
    pub(super) party: Party,
    pub(super) party_actors: Vec<PartyInput>,
    pub(super) actions: super::resources::SelectedActions,
    pub(in crate::battle) scenes: SceneBanks<Arc<SourceBank>>,
    pub common_effects: Option<Arc<SourceBank>>,
    pub technique_effects: Option<Arc<SourceBank>>,
    pub stage_effects: Option<Arc<SourceBank>>,
}

/// Each captured scene retains its choreography when the bank is linked.
/// Field order fixes the allocation order for every live encounter.
#[derive(Clone, symphonia_script::TryMap)]
pub(in crate::battle) struct SceneBanks<B> {
    pub artes: BTreeMap<ArteScene, EncounterScene<Option<B>>>,
    pub authored: BTreeMap<action::EffectKey, B>,
    pub unison: BTreeMap<resonance_content::battle_scene::document::Key, EncounterScene<Option<B>>>,
    pub entrances: BTreeMap<resonance_content::battle_enemy::document::EffectsKey, B>,
}

pub(super) type SceneSources = BTreeMap<
    resonance_content::battle_scene::document::Key,
    EncounterScene<Option<Arc<SourceBank>>>,
>;
type ActionBanks = BTreeMap<action::EffectKey, Arc<SourceBank>>;
/// Capture from one namespace and one diagnostic policy. Only resident
/// warm-up may defer a bad action or scene until its first real use.
pub(super) struct Loader<'a> {
    pub snapshot: &'a mut Snapshot,
    pub diagnostics: &'a Diagnostics,
    pub cancelled: &'a dyn Fn() -> bool,
    pub common: Option<&'a Common>,
}

impl Loader<'_> {
    pub(super) fn scenes(
        &mut self,
        keys: BTreeSet<resonance_content::battle_scene::document::Key>,
        common: Option<&SourceBank>,
        mut warm: Option<&mut BTreeMap<String, Arc<SourceBank>>>,
    ) -> Result<SceneSources> {
        let mut scenes = BTreeMap::new();
        for key in keys {
            let mut capture = || {
                let (scene, bank) = resonance_content::battle_scene::document::capture(
                    self.snapshot,
                    &key,
                    self.diagnostics,
                    &self.cancelled,
                )?;
                let mut bank = bank.map(Arc::new);
                if let Some(bank) = &mut bank {
                    // Model-slot tracks share the resident texture namespace.
                    super::common::inherit_textures(bank, common);
                }
                Ok(EncounterScene {
                    choreography: Arc::new(scene),
                    bank,
                })
            };
            let scene = if let Some(scene) = self.common.and_then(|c| c.scenes.get(&key)) {
                scene.clone()
            } else if let Some(banks) = &mut warm {
                let Some(scene) = self.diagnostics.preload(
                    &format!("common scene {key}"),
                    &self.cancelled,
                    capture,
                )?
                else {
                    continue;
                };
                if let Some(bank) = &scene.bank
                    && let Some(path) = &bank.document
                {
                    banks.entry(path.clone()).or_insert_with(|| bank.clone());
                }
                scene
            } else {
                capture()?
            };
            scenes.insert(key, scene);
        }
        Ok(scenes)
    }

    /// Capture one ordered set. Warm-up may skip bad entries. A selected
    /// encounter always resolves every requested action and its dependencies.
    pub(super) fn actions(
        &mut self,
        keys: BTreeSet<action::Key>,
        audio: &Audio,
        sounds: &mut Selection,
        warm: bool,
    ) -> Result<(super::resources::SelectedActions, ActionBanks)> {
        let mut banks = ActionBanks::new();
        let mut captured_keys = Vec::new();
        for key in keys {
            let mut capture = || {
                action::capture_additional(self.snapshot, &key, &self.cancelled, |effect| {
                    if let Some(bank) = self.common.and_then(|c| c.banks.get(&effect.entry_path()))
                    {
                        banks.entry(effect.clone()).or_insert_with(|| bank.clone());
                    }
                    banks.contains_key(effect)
                })
            };
            let captured = if warm {
                self.diagnostics.preload(
                    &format!("common action {key}"),
                    &self.cancelled,
                    capture,
                )?
            } else {
                ensure!(!(self.cancelled)(), "action capture cancelled");
                Some(capture()?)
            };
            let Some(captured) = captured else { continue };
            for sound in captured.sounds {
                audio.select_key(sounds, &sound, Role::ActionVoice)?;
            }
            if !warm && let Some(execution) = self.snapshot.catalogue()?.get(&key)?.enemy() {
                for sound in execution.sounds() {
                    audio.collect(sounds, self.diagnostics, sound)?;
                }
            }
            banks.extend(
                captured
                    .effects
                    .into_iter()
                    .map(|(key, bank)| (key, Arc::new(bank))),
            );
            captured_keys.push(key);
        }
        Ok((self.snapshot.catalogue()?.select(captured_keys)?, banks))
    }
}

pub(super) fn victory_audio(
    victory: &resonance_content::battle_victory::Performances,
    audio: &Audio,
    sounds: &mut Selection,
) -> Result<()> {
    for key in victory
        .groups
        .iter()
        .filter_map(|group| group.voice.as_ref())
    {
        audio.select_key(sounds, key, Role::ActionVoice)?;
    }
    Ok(())
}

/// One resource slot serves all its spawns, including reserves.
pub struct EnemyInput {
    pub resource: super::EnemyResource,
    pub slot: u8,
    /// Only executable rows install clips on this model. Periodic spell
    /// releases select artwork without owning an actor animation.
    pub actions: BTreeSet<action::Key>,
    pub definition: battle_enemy::rules::Rules,
    pub model: Option<battle_model::document::enemy::Captured>,
    pub motions: model::Motions,
    pub effects: Option<Arc<SourceBank>>,
}

/// Choreography is immutable as the captured effect bank becomes a runtime resource.
#[derive(Clone, symphonia_script::TryMap)]
pub struct EncounterScene<B> {
    pub choreography: Arc<resonance_content::battle_scene::Scene>,
    pub bank: B,
}

pub(in crate::battle) struct PartyInput {
    pub member: usize,
    pub role: Option<crate::battle::party::Character>,
    pub(in crate::battle) form_unison: Option<crate::battle::unison::FormTracks>,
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
    pub(in crate::battle) actions: BTreeSet<resonance_content::action::Key>,
    pub(super) weapon_models: BTreeSet<(Option<u16>, u8)>,
    pub position: [f32; 3],
    pub(super) source: Arc<battle_model::Party>,
    pub(super) prepared_body: Option<Arc<super::CommonBody>>,
    pub(super) equipment: Equipment,
    pub(super) motions: Arc<model::Motions>,
}

impl Assets {
    /// An arte can provide different cut-ins for its spell, skill, and battle form.
    pub fn cutins(&self) -> BTreeMap<ArteScene, &resonance_content::battle_scene::Texture> {
        self.scenes
            .artes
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
        Arc::make_mut(&mut input.motions).insert(clip, Arc::new(motion));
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
        let arte = super::resources::Arte::resolve(catalogue, key)?;
        let definition = library.catalogue()?.get(&arte.entry.action)?;
        self.include(library, arte, definition)
    }

    pub(super) fn include(
        &mut self,
        library: &resonance_content::library::Library,
        selected: super::resources::Arte<'_>,
        definition: &action::Definition,
    ) -> Result<()> {
        use action::{Execution, Release, WeaponModel};
        self.actions.insert(selected.entry.action.clone());
        let index = selected.id;
        let arte = selected.entry;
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
