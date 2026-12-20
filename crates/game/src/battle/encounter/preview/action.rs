//! Bind just the selected action against the resident battle data. The menu
//! needs no formation, inventory, opponents, audio player or battle state.
use super::{Appearance, Arte, Common};
use crate::battle::{
    self, EffectSelection,
    encounter::{
        assets::SceneBanks,
        outfit::{Fitting, PartyArt},
        preparation::Artwork,
        render,
        resources::{Resources, weapon_bank},
    },
};
use crate::prelude::*;
use resonance_battle::{ActionDefinition, ArteScene, ModelDefinition, ResourceId, TechniqueTarget};
use resonance_content::{
    action,
    battle_effect::document as effects,
    battle_model::{Attachment, SharedPart},
    field_audio,
};

pub(super) struct PreparedAction {
    pub definition: ActionDefinition,
    pub effects: resonance_battle::Effects,
    pub cast: Option<battle::feedback::CastingFeedback>,
    pub contacts: Option<battle::contact_audio::ContactAudio>,
}

pub(super) fn prepare(
    common: &Common,
    appearance: &Appearance,
    arte: Arte<'_>,
    art: &PartyArt<'_>,
    equipment: &[Arc<Attachment>],
    definition: &mut Arc<ModelDefinition>,
    output: &mut Artwork<'_>,
) -> Result<
    Option<(
        PreparedAction,
        Vec<render::RenderEffect>,
        field_audio::Selection,
    )>,
> {
    let files = &common.files;
    let rules = &common.rules;
    let key = arte.key;
    let entry = arte.entry;
    let action = common.actions.get(&entry.action)?;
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
    let mut selection = action::Selection::default();
    selection.include(library, key, Some(profile))?;
    let scenes = SceneBanks {
        artes: selection.resolve_scenes(&common.scenes)?,
        authored: common.authored.clone(),
        unison: BTreeMap::new(),
        entrances: BTreeMap::new(),
    }
    .try_map(|bank| -> Result<_> { output.reserve_bank(Some(&bank)) })?;
    let common_effects = output.reserve_bank(common.banks.get(effects::COMMON))?;
    let techniques = output.reserve_bank(common.banks.get(effects::TECHNIQUES))?;
    let mut skill_weapons = BTreeMap::new();
    for id in selection.skill_weapons {
        if let Some(weapon) = &scenes.artes[&ArteScene::Skill(id)].choreography.weapon {
            skill_weapons.insert(id, art.fit(output, weapon, Fitting::Weapon)?);
        }
    }
    let tints = battle::effect_program::load_tints(files)?;
    let mut audio = field_audio::Selection::default();
    let mut sound = |id| common.audio.collect(&mut audio, id);
    let voices = battle::voice::Resolver::new(files, &rules.party, [])?;
    let mut resources = Resources {
        files,
        encounter: None,
        rules,
        item_policies: Default::default(),
        voices: &voices,
        common: common_effects,
        techniques,
        scenes,
        actions: &common.actions,
        authored_motions: Default::default(),
        enemy_effects: Vec::new(),
        definitions: Default::default(),
        prepared: std::mem::take(&mut output.banks),
        feedback: battle::feedback::Feedback {
            tints,
            ..Default::default()
        },
        spells: BTreeMap::new(),
        sound: &mut sound,
    };
    resources.install_motions(
        Some(Arc::make_mut(definition)),
        &selection.actions,
        Some(&selection.local_slots),
        &art.source.null_motions,
    )?;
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
            let resource = weapon_bank(&resources.scenes.artes, resources.techniques, skill)?;
            let part = equipment
                .iter()
                .filter(|item| !item.shield())
                .find_map(|item| item.model.as_ref()?.parts.get(&0))?;
            Some((resource, slot, part))
        });
    for (&resource, request) in &mut resources.prepared.0 {
        bind_models(resource, request, thrown, output)?;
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
    let (banks, render) = resources.publish_effects(&common.effect_programs)?;
    let action = PreparedAction {
        definition: resources.definitions[id].clone(),
        effects: resonance_battle::Effects::new(banks, None, 1, files.diagnostics().clone())?,
        cast: resources
            .feedback
            .actions
            .remove(&id)
            .and_then(|action| action.cast.map(|cast| *cast)),
        contacts,
    };
    Ok(Some((action, render, audio)))
}

/// A resident bank contains models shared by many unrelated spells. Only
/// publish templates that the selected programs and their children can spawn.
fn bind_models(
    resource: ResourceId,
    request: &mut EffectSelection,
    thrown: Option<(ResourceId, u8, &SharedPart)>,
    output: &mut Artwork<'_>,
) -> Result<()> {
    let Some(source) = request.source.as_deref() else {
        return Ok(());
    };
    for &slot in &request.slots {
        use render::EffectModel;
        let (part, style) = match thrown {
            Some((id, weapon, part)) if id == resource && weapon == slot => {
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
