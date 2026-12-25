//! Assemble team attacks from the selected owners and already captured actions.
use super::*;
use resonance_battle::{
    ActionKey, CameraPose, Pose, UnisonArte, UnisonArteId, UnisonDefinition, UnisonMember,
    UnisonPrelude, UnisonRecipe, UnisonRecipeId,
};
use resonance_content::{action::Execution, arte, battle_unison, sound::Role};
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
        (resonance_content::battle_scene::document::Key, u16),
        Vec<Arc<WeaponDefinition>>,
    >,
    pub short_weapon: bool,
    pub selected: Option<&'a arte::document::Key>,
}

pub(crate) fn prepare_host(
    catalogue: &battle_unison::Catalogue,
    party: &[HostMember<'_>],
    immune_targets: BTreeSet<ActorId>,
    retain_gauge: bool,
    damage_bonus: bool,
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
    for actor in party {
        let source = crate::battle::model::ModelSource::Party(actor.character.clone());
        let settings = catalogue
            .members
            .get(actor.character)
            .context("missing Unison member")?;
        resources.current_source = Some(source.clone());
        resources.current_arte = None;
        let selected = resources
            .actions
            .get(&settings.opener)
            .context("uncaptured Unison opener")?;
        let opener = match selected.definition.execution {
            Execution::NativeUnisonOpener { original_character } => {
                anyhow::ensure!(
                    resources.voices.original_role(&source)? == Some(original_character),
                    "native Unison opener differs from character provenance"
                );
                let opener = resources
                    .voices
                    .party_table()
                    .native_opener(original_character)?;
                let mut track = resonance_content::battle_martial::Attack {
                    duration: opener.duration,
                    recovery: opener.recovery,
                    events: opener.events.clone(),
                    chain_at: None,
                    effect: None,
                    skill_effects: false,
                    presentation: None,
                    finish_pose: None,
                    pose_sequence: None,
                    launches: Vec::new(),
                    callback_hits: Default::default(),
                    hammer: None,
                    steal: None,
                    fierce_fang: None,
                    contact_burst: None,
                    shots: None,
                    chain_delay: None,
                    manual_trails: false,
                    landing: None,
                    seal: None,
                };
                action::remove_empty_opening_blend(&mut track, actor.null_motions)?;
                for (_, event) in &mut track.events {
                    if let resonance_content::battle_normal::Event::Contact(contact) = event
                        && let resonance_content::battle_action::ContactAttachments::Groups(groups) =
                            &mut contact.attachments
                    {
                        groups
                            .retain(|group| !actor.model.contact_group_anchors(*group).is_empty());
                        anyhow::ensure!(
                            !groups.is_empty(),
                            "Unison opener for {} has no contact anchors",
                            actor.character
                        );
                    }
                }
                action::prepare(
                    &track,
                    &Participant {
                        track: None,
                        actor: actor.actor,
                        character: original_character,
                        owner: actor.character,
                        model: actor.model,
                        null_motions: actor.null_motions,
                        temporary_weapons: Vec::new(),
                    },
                    &common,
                    resources,
                )?
            }
            Execution::Martial(_) => {
                let prepared = resources.authored(
                    &settings.opener,
                    &selected.definition,
                    Some(actor.model),
                    0,
                )?;
                let ActionExecution::Attack(attack) = prepared.execution else {
                    anyhow::bail!("Unison opener must prepare an attack");
                };
                attack
            }
            _ => anyhow::bail!("Unison opener requires a martial action"),
        };
        let mut artes = Vec::new();
        for (&handle, &action) in actor.techniques {
            let key = arte_catalogue.key(usize::from(handle))?;
            let entry = arte_catalogue.get(key)?;
            let Some((ingredient, placement)) = catalogue.eligible_ingredient(key, entry) else {
                continue;
            };
            let duration = if entry.menu.elemental_base.is_some()
                && let resonance_battle::ActionExecution::Attack(attack) =
                    &actions[action].execution
            {
                placement.duration.max(attack.end_at)
            } else {
                placement.duration
            };
            artes.push(UnisonArte {
                action,
                native_id: arte_id(ingredient)?,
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
            selected: actor
                .selected
                .map(|key| -> Result<_> { Ok(resonance_battle::TechniqueId(arte_id(key)?.0)) })
                .transpose()?,
            short_weapon: actor.short_weapon,
        });
    }
    let available: BTreeSet<_> = members
        .iter()
        .flat_map(|member| member.artes.iter().map(|arte| arte.native_id))
        .collect();
    let mut recipes = Vec::with_capacity(catalogue.combinations.len());
    for (index, combination) in catalogue.combinations.iter().enumerate() {
        let ingredients = combination
            .recipes
            .iter()
            .map(|row| row.iter().map(&arte_id).collect::<Result<Vec<_>>>())
            .collect::<Result<Vec<_>>>()?;
        let eligible = ingredients
            .iter()
            .any(|row| row.iter().all(|id| available.contains(id)));
        let execution = if eligible {
            let scene = resources
                .unison_scenes
                .get(&combination.scene)
                .cloned()
                .context("uncaptured Unison scene")?;
            if let Some(native) = combination.native {
                let mut participants = Vec::new();
                for actor in party {
                    if let Some(character) = resources.voices.original_role(
                        &crate::battle::model::ModelSource::Party(actor.character.clone()),
                    )? {
                        let track = match actor.form {
                            Some(form) => match form.get(&combination.scene) {
                                Some(track) => Some(track),
                                None => continue,
                            },
                            None => None,
                        };
                        participants.push(Participant {
                            track,
                            actor: actor.actor,
                            character,
                            owner: actor.character,
                            model: actor.model,
                            null_motions: actor.null_motions,
                            temporary_weapons: actor
                                .temporary_weapons
                                .get(&(combination.scene.clone(), native.scene))
                                .cloned()
                                .unwrap_or_default(),
                        });
                    }
                }
                if let Some(execution) = &combination.execution {
                    authored::prepare(
                        execution,
                        &scene.choreography,
                        scene.bank.as_ref(),
                        &participants,
                        resources,
                        actions,
                    )?
                } else if family::has_pair(native.scene, &participants) {
                    family::prepare(
                        native,
                        &scene.choreography,
                        scene
                            .bank
                            .as_ref()
                            .context("native Unison scene has no effects bank")?,
                        &participants,
                        resources,
                        actions,
                    )?
                } else {
                    None
                }
            } else {
                ordinary(
                    combination,
                    &scene.choreography,
                    party,
                    catalogue,
                    resources,
                    actions,
                )?
            }
        } else {
            None
        };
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
        retain_gauge,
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
        damage_bonus,
    })
}

fn ordinary(
    combination: &resonance_content::battle_rules::unison::Combination,
    scene: &resonance_content::battle_scene::Scene,
    party: &[HostMember<'_>],
    catalogue: &battle_unison::Catalogue,
    resources: &mut Resources<'_>,
    actions: &mut ActionDefinitions,
) -> Result<Option<UnisonCombination>> {
    anyhow::ensure!(
        combination.participants == 2,
        "ordinary Unison execution supports two participants: {}",
        combination.name
    );
    let performance = scene
        .unison
        .as_ref()
        .context("missing ordinary Unison choreography")?;
    let library = resources
        .files
        .library()
        .context("battle namespace missing")?;
    let entries = library.catalogue::<arte::document::Entry>()?;
    let mut roles: [Vec<resonance_battle::UnisonRole>; 2] = Default::default();
    for (group, declarations) in performance.roles.iter().enumerate() {
        for role in declarations {
            for actor in party {
                let eligible = actor
                    .techniques
                    .keys()
                    .map(|handle| entries.key(usize::from(*handle)))
                    .collect::<Result<Vec<_>>>()?
                    .into_iter()
                    .map(|key| ingredient(catalogue, library, key))
                    .collect::<Result<Vec<_>>>()?
                    .into_iter()
                    .flatten()
                    .any(|(key, _)| {
                        combination
                            .recipes
                            .iter()
                            .any(|row| row.get(usize::from(role.participant)) == Some(key))
                    });
                if !eligible {
                    continue;
                }
                resources.current_source = Some(crate::battle::model::ModelSource::Party(
                    actor.character.clone(),
                ));
                resources.current_arte = None;
                let selected = resources
                    .actions
                    .get(&role.action)
                    .with_context(|| format!("uncaptured action {}", role.action))?;
                roles[group].push(resonance_battle::UnisonRole {
                    actor: actor.actor,
                    action: actions.insert(resources.authored(
                        &role.action,
                        &selected.definition,
                        Some(actor.model),
                        0,
                    )?),
                    placement: role.placement.map(|p| resonance_battle::UnisonPlacement {
                        direction: p.direction,
                        distance: p.distance,
                    }),
                    visible: role.visible,
                    temporary_weapons: Vec::new(),
                });
            }
        }
    }
    if roles.iter().any(Vec::is_empty) {
        return Ok(None);
    }
    let mut voices = Vec::new();
    for voice in &performance.voices {
        let sound = (resources.sound)(resources.voices.sound(&voice.sound, Role::ActionVoice)?)?
            .context("required Unison voice was suppressed")?;
        for first in &roles[0] {
            for second in &roles[1] {
                if first.actor != second.actor {
                    let pair = [first.actor, second.actor];
                    voices.push((pair, pair[usize::from(voice.speaker)], sound));
                }
            }
        }
    }
    Ok(Some(UnisonCombination {
        roles,
        color: scene.stage_color,
        voices,
    }))
}
