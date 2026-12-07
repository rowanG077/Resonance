//! Bind just the selected action against the resident battle data. The menu
//! needs no formation, inventory, opponents, audio player or battle state.
use super::{Appearance, Arte, Common};
use crate::battle::{
    self, EffectResource,
    encounter::{
        assets::{SceneBanks, SelectedArtes},
        preparation::{Artwork, Fitting, PartyArt},
        render,
        resources::{Resources, weapon_bank},
    },
};
use anyhow::{Context, Result};
use resonance_battle::{ActionExecution, ArteScene, ModelDefinition, ResourceId, TechniqueTarget};
use resonance_content::{
    action, battle_audio,
    battle_effect::{EffectOperation, Tints, declaration::Declaration, document as effects},
    battle_model::{Attachment, ModelPart},
};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

pub(super) struct PreparedAction {
    pub execution: ActionExecution,
    pub resources: battle::ActionResources,
    pub cast: Option<battle::feedback::CastingFeedback>,
    pub contacts: Option<battle::contact_audio::ContactAudio>,
    pub audio: battle_audio::Selection,
    pub tints: Option<Arc<Tints>>,
}

pub(super) fn prepare(
    common: &Common,
    appearance: &Appearance,
    arte: Arte<'_>,
    art: &PartyArt<'_>,
    equipment: &[Arc<Attachment>],
    definition: &mut Arc<ModelDefinition>,
    output: &mut Artwork<'_>,
) -> Result<Option<PreparedAction>> {
    let files = &common.files;
    let rules = &common.rules;
    let key = arte.key;
    let entry = arte.entry;
    let action = files.resource(&entry.action)?;
    if matches!(action.execution, action::Execution::Unavailable) {
        return Ok(None);
    }
    let library = files.library().context("missing menu preview library")?;
    let profile = library
        .catalogue()?
        .get(&appearance.who)?
        .battle
        .as_ref()
        .context("missing menu battle profile")?;
    let mut selection = SelectedArtes::default();
    selection.include(library, arte, action)?;
    let mut motions = battle::authored::MotionBindings::default();
    motions.bind(
        files,
        &entry.action,
        action,
        Some(profile),
        &art.source.null_motions,
        definition,
    )?;
    let mut arte_scenes = BTreeMap::new();
    for (id, scene_key) in selection.scenes {
        let scene = common
            .scenes
            .get(&scene_key)
            .with_context(|| format!("missing preview scene {scene_key} for {key}"))?;
        arte_scenes.insert(id, scene.clone());
    }
    // Named effects may also be reached through a projectile or rebound.
    let mut authored = BTreeMap::new();
    for (key, _) in files.catalogue::<action::Effect>()?.iter() {
        if let Some(bank) = common.banks.get(&key.entry_path()) {
            authored.insert(key.clone(), bank.clone());
        }
    }
    let scenes = SceneBanks {
        artes: arte_scenes,
        authored,
        unison: BTreeMap::new(),
        entrances: BTreeMap::new(),
    }
    .try_map(|bank| -> Result<_> { Ok(Arc::new(output.reserve_bank(Some(&bank)))) })?;
    let common_effects = output.reserve_bank(common.banks.get(effects::COMMON));
    let techniques = output.reserve_bank(common.banks.get(effects::TECHNIQUES));
    let mut skill_weapons = BTreeMap::new();
    for (&id, scene) in &scenes.artes {
        if let ArteScene::Skill(id) = id
            && let Some(weapon) = &scene.choreography.weapon
            && battle::authored::equips_skill_weapon(action, profile)
        {
            let weapons = art.fit(output, weapon, Fitting::Weapon)?;
            skill_weapons.insert(id, weapons);
        }
    }
    let actions = files.catalogue()?.select([entry.action.clone()])?;
    let tints = battle::effect_program::load_tints(files)?;
    let mut audio = battle_audio::Selection::default();
    let mut sound = |id| common.audio.collect(&mut audio, files.diagnostics(), id);
    let voices = battle::voice::Resolver::new(files, &rules.party, [])?;
    let mut resources = Resources {
        files,
        encounter: None,
        rules,
        item_policies: Default::default(),
        voices: &voices,
        common: common_effects,
        techniques: Arc::new(techniques),
        scenes,
        actions: &actions,
        authored_motions: motions,
        enemy_effects: Vec::new(),
        definitions: Default::default(),
        prepared: Default::default(),
        feedback: battle::feedback::Feedback {
            tints,
            ..Default::default()
        },
        spells: BTreeMap::new(),
        sound: &mut sound,
    };
    let owner = battle::model::ModelSource::Party(appearance.who.clone());
    let performer = battle::martial::Performer {
        source: &owner,
        profile,
        guard: rules.party.member(&appearance.who)?.special_guard.as_ref(),
        form: None,
        costume: &appearance.costume,
        null_motions: &art.source.null_motions,
        skills: &skill_weapons,
    };
    let id = resources
        .prepare_technique(performer, Some(definition), arte)?
        .with_context(|| format!("no action for {} using {key}", appearance.who))?;
    // One selected action can bind at most one thrown weapon model.
    let thrown = selection
        .weapon_models
        .into_iter()
        .next()
        .and_then(|(skill, slot)| {
            let resource =
                weapon_bank(&resources.scenes.artes, &resources.techniques, skill)?.resource;
            let part = equipment.iter().find_map(|item| match item.as_ref() {
                Attachment::Weapon(weapon) => weapon.parts.get(&0),
                _ => None,
            })?;
            Some((resource, slot, part))
        });
    for request in resources.prepared.effects.values_mut() {
        bind_models(request, thrown, output)?;
    }
    // The passive opponent cannot attack or guard. Only prepare the
    // performer's possible impact sounds, excluding unrelated reaction lines.
    let contacts = if entry.rules.capabilities.target == TechniqueTarget::Enemy {
        let contacts = battle::contact_audio::prepare(&voices, &[owner], |id| Ok(Some(id)))?;
        let weapon = appearance
            .weapon
            .as_ref()
            .and_then(|key| contacts.weapons.get(key));
        for id in contacts
            .elements
            .into_iter()
            .flatten()
            .chain(contacts.neutral[0])
            .chain(weapon.copied())
        {
            (resources.sound)(id)?;
        }
        Some(contacts)
    } else {
        None
    };
    Ok(Some(PreparedAction {
        execution: resources.definitions[id].execution.clone(),
        resources: resources.prepared,
        cast: resources
            .feedback
            .actions
            .remove(&id)
            .and_then(|action| action.cast.map(|cast| *cast)),
        contacts,
        tints: resources.feedback.tints,
        audio,
    }))
}

/// A resident bank contains models shared by many unrelated spells. Only
/// publish templates that the selected programs and their children can spawn.
fn bind_models(
    request: &mut EffectResource,
    thrown: Option<(ResourceId, u8, &ModelPart)>,
    output: &mut Artwork<'_>,
) -> Result<()> {
    let Some(source) = request.bank.as_deref() else {
        return Ok(());
    };
    let mut slots = BTreeSet::new();
    for &member in &request.members {
        for event in source
            .programs
            .get(usize::from(member))
            .into_iter()
            .flatten()
        {
            if let EffectOperation::Spawn {
                particle, birth, ..
            } = &event.operation
                && let Some(Declaration::ModelParticle { binding, .. }) =
                    source.actors.get(usize::from(*particle))
            {
                slots.insert(binding.slot);
                if let Some(range) = birth.model {
                    slots.extend(range.min as u8..=range.max as u8);
                }
            }
        }
    }
    for slot in slots {
        use render::EffectModel;
        let (part, style) = match thrown {
            Some((id, weapon, part)) if id == request.resource && weapon == slot => {
                (part, EffectModel::Equipment)
            }
            _ => {
                let Some(part) = source.art.as_ref().and_then(|art| art.models.get(&slot)) else {
                    continue;
                };
                (part, EffectModel::Scene)
            }
        };
        if let Some(model) = output.effect_model(part, style)? {
            request.models.insert(slot, model);
        }
    }
    Ok(())
}
