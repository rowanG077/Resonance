//! Owned, verified encounter inputs. Loading never changes the retained field.
#[path = "named.rs"]
mod named;
use super::{Common, Enemies, PrepareOptions, Prepared, placement::party_positions};
use crate::battle::model;
use crate::prelude::*;
use resonance_battle::ArteScene;
use resonance_content::{
    action,
    battle_audio::document::Catalogue as Audio,
    battle_effect::{self, SourceBank},
    battle_enemy, battle_model, battle_rules,
    battle_stage::Stage,
    battle_ui::Art,
    field_audio::Selection,
};
use resonance_events::battle::Setup;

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
    pub party: Party,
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
pub(super) type ActionBanks = BTreeMap<action::EffectKey, Arc<SourceBank>>;
/// Capture from one namespace and one diagnostic policy. Only resident
/// warm-up may defer a bad action or scene until its first real use.
pub(super) struct Loader<'a, 'job> {
    pub snapshot: &'a mut Snapshot<'job>,
    pub common: Option<&'a Common>,
}

impl Loader<'_, '_> {
    pub(super) fn scenes(
        &mut self,
        keys: BTreeSet<resonance_content::battle_scene::document::Key>,
        common: Option<&SourceBank>,
        mut warm: Option<&mut BTreeMap<String, Arc<SourceBank>>>,
    ) -> Result<SceneSources> {
        let mut scenes = BTreeMap::new();
        for key in keys {
            let capture = |snapshot: &mut Snapshot| {
                let (scene, bank) =
                    resonance_content::battle_scene::document::capture(snapshot, &key)?;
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
                let Some(scene) = self
                    .snapshot
                    .preload(&format!("common scene {key}"), capture)?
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
                capture(self.snapshot)?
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
        sounds: &mut Selection,
        mut warm: Option<&mut BTreeSet<resonance_content::battle_voice::Sound>>,
    ) -> Result<(super::resources::SelectedActions, ActionBanks)> {
        let mut captured = action::Captured::default();
        let mut captured_keys = Vec::new();
        for key in keys {
            let mut add = |snapshot: &mut Snapshot| {
                captured.add(snapshot, &key, |effect| {
                    self.common.and_then(|c| c.authored.get(effect)).cloned()
                })
            };
            if let Some(cues) = &mut warm {
                if self
                    .snapshot
                    .preload(&format!("common action {key}"), add)?
                    .is_none()
                {
                    continue;
                }
                self.snapshot.library().entry(&key)?.warm_cues(cues);
            } else {
                add(self.snapshot)?;
            }
            captured_keys.push(key);
        }
        sounds.include_named(self.snapshot.library(), &captured.sounds)?;
        Ok((
            self.snapshot.catalogue()?.select(captured_keys)?,
            captured.effects,
        ))
    }
}

/// One resource slot serves all its spawns, including reserves.
pub struct EnemyInput {
    pub resource: super::EnemyResource,
    pub slot: u8,
    /// Only executable rows install clips on this model. Periodic spell
    /// releases select artwork without owning an actor animation.
    pub actions: battle_enemy::document::Actions,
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

/// Only a native costume can roll for a cosmetic weapon. A doll can
/// retain a second body for story scenes, with its original attachments.
pub(super) enum Outfit {
    Costume(Option<(std::num::NonZeroU16, battle_model::Weapon)>),
    Doll(CapturedForm),
}

pub(in crate::battle) struct CapturedForm {
    pub rules: Arc<resonance_content::menu_data::BattleForm>,
    pub unison: crate::battle::unison::FormTracks,
    pub(super) weapon: Option<battle_model::Weapon>,
    pub(super) event_body: Option<Box<(battle_model::Party, Arc<battle_rules::Character>)>>,
}

impl PartyInput {
    pub(in crate::battle) fn form(&self) -> Option<&CapturedForm> {
        match &self.outfit {
            Outfit::Costume(_) => None,
            Outfit::Doll(form) => Some(form),
        }
    }
}

pub(in crate::battle) struct PartyInput {
    pub character: resonance_content::characters::Key,
    pub member: usize,
    pub role: Option<crate::battle::party::Character>,
    pub(super) outfit: Outfit,
    pub(super) action_profile: resonance_content::battle_rules::ProfileKey,
    pub(in crate::battle) actions: BTreeSet<resonance_content::action::Key>,
    pub(super) local_slots: action::MotionSlots,
    pub(super) weapon_models: BTreeSet<(Option<u16>, u8)>,
    pub(super) skill_weapons: BTreeSet<u16>,
    pub position: [f32; 3],
    pub(in crate::battle) body: Arc<super::common::Body>,
    pub(super) equipment: Equipment,
}

impl Assets {
    /// An arte can provide different cut-ins for its spell, skill, and battle form.
    pub fn cutins(&self) -> BTreeMap<ArteScene, resonance_content::battle_scene::Texture> {
        self.scenes
            .artes
            .iter()
            .filter_map(|(&id, scene)| Some((id, scene.choreography.cutin.clone()?)))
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
        use resonance_content::Required;

        let input = self
            .party_actors
            .get_mut(actor)
            .context("fixture motion party actor is absent")?;
        (clip >= 100).require("fixture motion must use an external slot")?;
        (!input.body.motions.contains_key(&clip))
            .require("fixture motion slot is already bound")?;
        motion.validate(&input.body.source.body.skeleton)?;
        Arc::make_mut(&mut input.body)
            .motions
            .insert(clip, Arc::new(motion));
        Ok(())
    }
}
