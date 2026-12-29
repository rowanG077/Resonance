//! Bind just the selected action against the resident battle data. The menu
//! needs no formation, inventory, opponents, audio player or battle state.
use super::{Appearance, Common, RenderModel};
use crate::battle::{
    self, EffectResource,
    encounter::{
        preparation::{Handles, PartyArt, thrown_weapon},
        render,
        resources::{NativeTechnique, Resources, SelectedAction, native_technique},
    },
};
use anyhow::{Context, Result};
use resonance_battle::{ActionExecution, ModelDefinition, ResourceId, Sound, TechniqueTarget};
use resonance_content::{
    action, arte, battle_audio,
    battle_effect::{EffectOperation, Tints, declaration::Declaration, document as effects},
    battle_model::{Attachment, ModelPart},
    battle_scene::document as scenes,
    resources::NativeBindings,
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
    let mut motions = battle::authored::MotionBindings::default();
    motions.bind(files, &entry.action, action, definition)?;
    let mut bank = |bank| EffectResource {
        bank,
        resource: handles.resource(),
        members: Vec::new(),
        models: BTreeMap::new(),
    };
    let mut spell_scenes = BTreeMap::new();
    let mut skill_scenes = BTreeMap::new();
    let mut authored_effects = BTreeMap::new();
    if let action::Execution::NativeRecipe { original_arte } = action.execution {
        let native = appearance
            .role
            .and_then(|role| native_technique(&rules.party, role, original_arte, &entry.rules));
        let (kind, id, scenes) = match native {
            Some(NativeTechnique::Spell(id)) => (scenes::Kind::Technique, id, &mut spell_scenes),
            Some(NativeTechnique::Martial(_)) => {
                (scenes::Kind::Skill, original_arte, &mut skill_scenes)
            }
            // Some prototype rows have catalogue text but no battle track.
            None => return Ok(None),
        };
        // Resident actions do not have a stored scene.
        let bindings = files.document::<NativeBindings<scenes::Definition>>(kind.mapping())?;
        if let Some(scene) = bindings
            .find(id.into())
            .and_then(|key| common.scenes.get(key))
        {
            scenes.insert(id, scene.map_bank(|source| Ok(bank(source.clone())))?);
        }
    } else {
        // Named effects may also be reached through a projectile or rebound.
        for (key, _) in files.catalogue::<action::Effect>()?.iter() {
            if let Some(source) = common.banks.get(&key.entry_path()) {
                authored_effects.insert(key.clone(), bank(Some(source.clone())));
            }
        }
    }
    let common_effects = bank(common.banks.get(effects::COMMON).cloned());
    let techniques = bank(common.banks.get(effects::TECHNIQUES).cloned());
    let mut models = Vec::new();
    let mut skill_weapons = BTreeMap::new();
    for (&id, scene) in &skill_scenes {
        if let Some(weapon) = &scene.choreography.weapon {
            let prepared =
                art.equipment(appearance.role, weapon, false, handles, |_, _| Ok(None))?;
            models.extend(prepared.models);
            skill_weapons.insert((appearance.who.clone(), id), prepared.weapons);
        }
    }
    let actions = BTreeMap::from([(
        entry.action.clone(),
        SelectedAction {
            definition: action.clone(),
            native_enemy: None,
        },
    )]);
    let tints = battle::effect_program::load_tints(files)?;
    let mut feedback = battle::feedback::Feedback::default();
    let mut audio = battle_audio::Selection::default();
    let mut sound = |id| common.audio.collect(&mut audio, files.diagnostics(), id);
    // Stored scene projectiles retain their native hit cues, including
    // variants. They do not pass through the martial action's sound resolver.
    for scene in spell_scenes.values() {
        for shot in &scene.choreography.projectiles {
            for hit in shot.hit.iter().chain(shot.hits.iter().flatten()) {
                if let Some(id) = hit.sound {
                    sound(Sound::Cue(id))?;
                }
            }
        }
    }
    let voices = battle::voice::Resolver::new(files, &rules.party, [])?;
    let mut resources = Resources {
        files,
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
        current_source: None,
        current_arte: None,
        unison_scenes: BTreeMap::new(),
        enemy_effects: BTreeMap::new(),
        spell_scenes,
        skill_scenes,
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
        &art.source.null_motions,
        None,
        std::slice::from_ref(key),
        &mut bindings,
    )?;
    let id = selected
        .into_values()
        .next()
        .with_context(|| format!("no action for {} using {key}", appearance.who))?;
    let thrown = thrown_weapon(appearance.role).and_then(|(skill, slot)| {
        let resource = match skill {
            Some(id) => resources.skill_scenes.get(&id)?.bank.resource,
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
