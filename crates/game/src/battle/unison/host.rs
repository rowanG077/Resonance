//! Assemble team attacks from the selected owners and already captured actions.
use super::*;
use resonance_battle::{
    ActionKey, CameraPose, Pose, UnisonArte, UnisonArteId, UnisonDefinition, UnisonMember,
    UnisonPrelude, UnisonRecipe, UnisonRecipeId,
};
use resonance_content::{
    action::Execution,
    arte, battle_unison,
    menu_data::{ExEffect, ex_effect},
    sound::Role,
};
use std::collections::{BTreeMap, BTreeSet};
use symphonia_constants::BattleCue;
use symphonia_constants::CommonEffect;

pub(crate) struct HostMember<'a> {
    pub form: Option<&'a FormTracks>,
    pub actor: ActorId,
    pub character: &'a characters::Key,
    pub model: &'a ModelDefinition,
    pub null_motions: &'a BTreeSet<u16>,
    pub techniques: &'a BTreeMap<u16, ActionKey>,
    pub temporary_weapons: &'a BTreeMap<
        (resonance_content::battle_scene::document::Key, bool),
        Vec<Arc<WeaponDefinition>>,
    >,
    pub short_weapon: bool,
}

pub(crate) fn prepare_host(
    catalogue: &battle_unison::Catalogue,
    plan: &Plan,
    party: &BTreeMap<usize, HostMember<'_>>,
    immune_targets: BTreeSet<ActorId>,
    ex_sources: &BTreeMap<ExEffect, &resonance_content::ex_skills::Key>,
    resources: &mut Resources<'_>,
    actions: &mut ActionDefinitions,
) -> Result<UnisonDefinition> {
    let host = &catalogue.host;
    let library = resources
        .files
        .library()
        .context("battle namespace missing")?;
    let arte_catalogue = library.catalogue::<arte::document::Entry>()?;
    let arte_id = |key: &arte::document::Key| -> Result<_> {
        Ok(UnisonArteId(u16::try_from(arte_catalogue.resolve(key)?)?))
    };
    let common = resources.common.clone();
    let effect = resources
        .prepared
        .effect_member(&common, CommonEffect::Acquisition.raw())?;
    let sound = (resources.sound)(Sound::from(BattleCue::Acquisition))?
        .context("missing Unison start sound")?;
    let mut members = Vec::with_capacity(party.len());
    let mut prelude_voices = Vec::new();
    for (&slot, actor) in party {
        let owner = resources
            .party
            .member(actor.character)
            .context("missing Unison party owner")?;
        let source = crate::battle::model::ModelSource::Party(actor.character.clone());
        let settings = catalogue
            .members
            .get(actor.character)
            .context("missing Unison member")?;
        let selected = resources
            .actions
            .get(&settings.opener)
            .context("uncaptured Unison opener")?;
        let execution = match &selected.execution {
            Execution::Opener { track } => {
                ActionExecution::Attack(action::prepare_opener(track, actor, &common, resources)?)
            }
            Execution::Normal { track } => {
                resources
                    .prepare_normal(
                        &source,
                        track,
                        resonance_battle::NormalAttack::Neutral,
                        Some(actor.model),
                    )?
                    .execution
            }
            Execution::Martial(_) => {
                resources
                    .authored(&source, &settings.opener, selected, Some(actor.model), 0)?
                    .execution
            }
            _ => anyhow::bail!("Unison requires an opener, normal or martial action"),
        };
        let ActionExecution::Attack(opener) = execution else {
            anyhow::bail!("Unison opener must prepare an attack");
        };
        let mut artes = Vec::new();
        let repertoire = &plan.members[&slot];
        for (&handle, ingredient) in repertoire {
            let &action = actor
                .techniques
                .get(&handle)
                .context("missing prepared Unison arte")?;
            let placement = &ingredient.placement;
            let duration = if ingredient.elemental
                && let resonance_battle::ActionExecution::Attack(attack) =
                    &actions[action].execution
            {
                placement.duration.max(attack.end_at)
            } else {
                placement.duration
            };
            artes.push(UnisonArte {
                action,
                native_id: arte_id(&ingredient.key)?,
                duration,
                distance: f32::from(placement.distance),
                altitude: placement.altitude as f32,
            });
        }
        let profile = resources.voices.profile(source.clone())?;
        let windup_voice = resources.voices.absolute_keyed(
            source,
            profile
                .voices
                .as_ref()
                .and_then(|voices| voices.unison_start.as_ref()),
            &mut resources.sound,
        )?;
        if let Some(key) = &settings.voice
            && let Some(sound) = (resources.sound)(resources.voices.sound(key, Role::ActionVoice)?)?
        {
            prelude_voices.push((actor.actor, sound));
        }
        members.push(UnisonMember {
            actor: actor.actor,
            opener,
            opener_contact_ticks: settings.contact_ticks,
            windup_motion: crate::battle::model::motion(Some(actor.model), 29)
                .context("missing Unison windup motion")?,
            windup_pose: Pose {
                rate: host.windup_rate,
                ..Default::default()
            },
            windup_voice,
            artes,
            selected: owner
                .active_unison_arte()
                .map(|key| -> Result<_> { Ok(resonance_battle::TechniqueId(arte_id(key)?.0)) })
                .transpose()?
                .filter(|id| repertoire.contains_key(&id.0)),
            short_weapon: actor.short_weapon,
        });
    }
    let mut recipes = Vec::with_capacity(catalogue.combinations.len());
    for (index, combination) in catalogue.combinations.iter().enumerate() {
        let ingredients = combination
            .recipes
            .iter()
            .map(|[a, b]| Ok([arte_id(a)?, arte_id(b)?]))
            .collect::<Result<Vec<_>>>()?;
        let execution = authored::prepare(
            combination,
            &plan.combinations[index],
            party,
            resources,
            actions,
        )?;
        let prelude = &host.prelude;
        let mut prelude_x = [prelude.first_x, prelude.first_x + prelude.spacing];
        if prelude.mirrored_scenes.contains(&combination.scene) {
            prelude_x = prelude_x.map(|x| -x);
        }
        recipes.push(UnisonRecipe {
            id: UnisonRecipeId(u8::try_from(index + 1)?),
            native_id: UnisonArteId(u16::try_from(
                library
                    .catalogue::<resonance_content::battle_scene::document::Definition>()?
                    .resolve(&combination.scene)?,
            )?),
            duration: combination
                .duration
                .saturating_add(host.combination_recovery),
            camera_pitch: combination.camera_pitch,
            prelude_x,
            ingredients,
            execution,
        });
    }
    let offset: [f32; 3] = std::array::from_fn(|axis| {
        host.prelude.camera_eye[axis] - host.prelude.camera_target[axis]
    });
    let horizontal = offset[0].hypot(offset[2]);
    Ok(UnisonDefinition {
        members,
        placement: host.placement,
        minimum_distance: host.minimum_distance,
        short_weapon_penalty: host.short_weapon_penalty,
        restore_height: host.restore_height,
        immune_targets,
        retain_gauge: ex_sources.contains_key(&ex_effect::RETAIN_UNISON_GAUGE),
        windup_effect: effect,
        windup_sound: sound,
        windup_color: Some(host.windup_color),
        entry_recovery: host.entry_recovery,
        recipes: Some(recipes),
        combination_prelude: Some(UnisonPrelude {
            duration: host.prelude.duration,
            camera: CameraPose {
                eye: host.prelude.camera_eye,
                focus: host.prelude.camera_target,
                pitch: offset[1].atan2(horizontal).to_degrees(),
                yaw: offset[2].atan2(offset[0]).to_degrees(),
                radius: horizontal.hypot(offset[1]),
            },
            color: Some(host.prelude.color),
            effect,
            sound,
            voices: prelude_voices,
        }),
        damage_bonus: ex_sources.contains_key(&ex_effect::UNISON_DAMAGE),
    })
}
