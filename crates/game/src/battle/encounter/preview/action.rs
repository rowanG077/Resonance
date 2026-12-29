//! Bind just the selected action against the resident battle data. The menu
//! needs no formation, inventory, opponents, audio player or battle state.
use super::{Appearance, Common, RenderModel};
use crate::battle::{
    self, EffectResource,
    encounter::{
        assets::SelectedArtes,
        preparation::{Handles, PartyArt},
        render,
        resources::Resources,
    },
};
use anyhow::{Context, Result};
use resonance_battle::{ActionExecution, ArteScene, ModelDefinition, ResourceId, TechniqueTarget};
use resonance_content::{
    action, arte, battle_audio,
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
    pub models: Vec<RenderModel>,
    pub cast: Option<battle::feedback::CastingFeedback>,
    pub contacts: Option<battle::contact_audio::ContactAudio>,
    pub audio: battle_audio::Selection,
    pub tints: Option<Arc<Tints>>,
}

pub(super) fn prepare(
    common: &Common,
    appearance: &Appearance,
    key: &arte::document::Key,
    art: &PartyArt<'_>,
    equipment: &[Attachment],
    definition: &mut Arc<ModelDefinition>,
    handles: &mut Handles,
) -> Result<Option<PreparedAction>> {
    let files = &common.files;
    let rules = &common.rules;
    let entry = rules.techniques.entries().get(key)?;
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
    selection.select(library, &rules.techniques, key)?;
    let mut motions = battle::authored::MotionBindings::default();
    motions.bind(
        files,
        &entry.action,
        action,
        Some(profile),
        &art.source.null_motions,
        definition,
    )?;
    let mut bank = |bank| EffectResource {
        bank,
        resource: handles.resource(),
        members: Vec::new(),
        models: BTreeMap::new(),
    };
    let mut arte_scenes = BTreeMap::new();
    for (id, scene_key) in selection.scenes {
        let scene = common
            .scenes
            .get(&scene_key)
            .with_context(|| format!("missing preview scene {scene_key} for {key}"))?;
        let scene = scene.map_bank(|source| Ok(source.clone().map(|source| bank(Some(source)))))?;
        arte_scenes.insert(id, scene);
    }
    let mut authored_effects = BTreeMap::new();
    // Named effects may also be reached through a projectile or rebound.
    for (key, _) in files.catalogue::<action::Effect>()?.iter() {
        if let Some(source) = common.banks.get(&key.entry_path()) {
            authored_effects.insert(key.clone(), bank(Some(source.clone())));
        }
    }
    let common_effects = bank(common.banks.get(effects::COMMON).cloned());
    let techniques = bank(common.banks.get(effects::TECHNIQUES).cloned());
    let mut models = Vec::new();
    let mut skill_weapons = BTreeMap::new();
    for (&id, scene) in &arte_scenes {
        if let ArteScene::Skill(id) = id
            && let Some(weapon) = &scene.choreography.weapon
            && battle::authored::equips_skill_weapon(action, profile)
        {
            let member = rules.party.member(&appearance.who)?;
            let prepared = art.equipment(
                member.combat.weapon_attachment,
                weapon,
                false,
                handles,
                |_, _| Ok(None),
            )?;
            models.extend(prepared.models);
            skill_weapons.insert((appearance.who.clone(), id), prepared.weapons);
        }
    }
    let actions = BTreeMap::from([(entry.action.clone(), action.clone())]);
    let tints = battle::effect_program::load_tints(files)?;
    let mut feedback = battle::feedback::Feedback::default();
    let mut audio = battle_audio::Selection::default();
    let mut sound = |id| common.audio.collect(&mut audio, files.diagnostics(), id);
    let voices = battle::voice::Resolver::new(files, &rules.party, [])?;
    let mut resources = Resources {
        files,
        menus: None,
        costumes: BTreeMap::from([(&appearance.who, &appearance.costume)]),
        enemies: &[],
        catalogue: &rules.techniques,
        recoil: &battle::recoil::Parameters::from_table(rules.recoil.clone()),
        party_null_motions: BTreeMap::from([(appearance.who.clone(), &art.source.null_motions)]),
        projectiles: &rules.projectiles,
        item_policies: Default::default(),
        tints: tints.as_deref(),
        voices: &voices,
        common: common_effects,
        techniques,
        authored_effects,
        actions: &actions,
        authored_motions: &motions,
        unison_scenes: BTreeMap::new(),
        enemy_effects: BTreeMap::new(),
        arte_scenes,
        skill_weapons,
        prepared: Default::default(),
        feedback: &mut feedback,
        spells: BTreeMap::new(),
        sound: &mut sound,
    };
    let mut bindings = battle::ActionDefinitions::default();
    let selected = resources.prepare_techniques(
        &appearance.who,
        Some(definition),
        profile,
        None,
        std::slice::from_ref(key),
        &mut bindings,
    )?;
    let id = selected
        .into_values()
        .next()
        .with_context(|| format!("no action for {} using {key}", appearance.who))?;
    // One selected action can bind at most one thrown weapon model.
    let thrown = selection
        .weapon_models
        .into_iter()
        .next()
        .and_then(|(skill, slot)| {
            let resource = match skill {
                Some(id) => {
                    resources
                        .arte_scenes
                        .get(&ArteScene::Skill(id))?
                        .bank
                        .as_ref()?
                        .resource
                }
                None => resources.techniques.resource,
            };
            let part = equipment.iter().find_map(|item| match item {
                Attachment::Weapon(weapon) => weapon.parts.get(&0),
                _ => None,
            })?;
            Some((resource, slot, part))
        });
    for request in resources.prepared.effects.values_mut() {
        bind_models(common, art, request, thrown, handles, &mut models)?;
    }
    // The passive opponent cannot attack or guard. Only prepare the
    // performer's possible impact sounds, excluding unrelated reaction lines.
    let contacts = if entry.rules.capabilities.target == TechniqueTarget::Enemy {
        let owner = battle::model::ModelSource::Party(appearance.who.clone());
        let contacts = battle::contact_audio::prepare(&voices, &[owner], |id| Ok(Some(id)))?;
        let weapon = appearance
            .weapon
            .as_ref()
            .and_then(|key| contacts.weapons.get(key));
        for id in contacts
            .elements
            .into_iter()
            .flatten()
            .chain(contacts.actors[0].neutral)
            .chain(weapon.copied())
        {
            (resources.sound)(id)?;
        }
        Some(contacts)
    } else {
        None
    };
    Ok(Some(PreparedAction {
        execution: bindings[id].execution.clone(),
        resources: resources.prepared,
        models,
        cast: feedback.casting.remove(&id),
        contacts,
        audio,
        tints,
    }))
}

/// A resident bank contains models shared by many unrelated spells. Only
/// publish templates that the selected programs and their children can spawn.
fn bind_models(
    common: &Common,
    art: &PartyArt<'_>,
    request: &mut EffectResource,
    thrown: Option<(ResourceId, u8, &ModelPart)>,
    handles: &mut Handles,
    models: &mut Vec<RenderModel>,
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
        let weapon =
            thrown.filter(|&(resource, index, _)| resource == request.resource && index == slot);
        let part = weapon
            .map(|(_, _, part)| part)
            .or_else(|| source.art.as_ref()?.models.get(&slot));
        if let Some(part) = part
            && let Some((model, mut render)) = render::effect_model(
                art.files,
                part,
                handles.resource(),
                weapon.is_some(),
                &common.effect_models,
            )?
        {
            if weapon.is_none() {
                render.suppressed_nodes = render::suppressed_body_nodes(&part.rig.skeleton, false);
            }
            request.models.insert(slot, model);
            models.push(render);
        }
    }
    Ok(())
}
