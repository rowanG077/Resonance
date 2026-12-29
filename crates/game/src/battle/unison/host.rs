//! Assemble team attacks from the selected owners and already captured actions.
use super::*;
use crate::battle::model::{self, ModelSource};
use resonance_battle::{
    ActionKey, CameraPose, Pose, PreparedAttack, TechniqueId, UnisonArte, UnisonDefinition,
    UnisonMember, UnisonPrelude, UnisonRecipe, UnisonRecipeId,
};
use resonance_content::{
    action::Execution,
    menu_data::{ExEffect, ex_effect},
    sound::Role,
};
use symphonia_constants::{BattleCue, CommonEffect};

pub(crate) struct HostMember<'a> {
    pub form: Option<&'a FormTracks>,
    pub actor: ActorId,
    pub character: &'a characters::Key,
    pub model: &'a ModelDefinition,
    pub null_motions: &'a BTreeSet<u16>,
    pub techniques: &'a BTreeMap<u16, ActionKey>,
    pub temporary_weapons: &'a BTreeMap<(SceneKey, bool), Vec<Arc<WeaponDefinition>>>,
    pub short_weapon: bool,
}

impl HostMember<'_> {
    pub(super) fn source(&self) -> ModelSource {
        ModelSource::Party(self.character.clone())
    }

    /// Only the opener can use a normal or a dedicated opening track.
    pub(super) fn attack(
        &self,
        key: &ActionName,
        opener_bank: Option<&EffectResource>,
        resources: &mut Resources<'_>,
    ) -> Result<PreparedAttack> {
        let selected = resources
            .actions
            .get(key)
            .with_context(|| format!("uncaptured action {key}"))?;
        let source = self.source();
        let model = Some(self.model);
        match (&selected.execution, opener_bank) {
            (Execution::Opener { track }, Some(bank)) => {
                action::prepare_opener(track, self, bank, resources)
            }
            (Execution::Normal { track }, Some(_)) => {
                resources.prepare_normal(&source, track, model, self.null_motions)
            }
            (Execution::Martial(track), _) => resources.local_attack(&source, key, track, model),
            _ => anyhow::bail!("unsupported Unison action {key}"),
        }
    }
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
    let prelude = &host.prelude;
    let arte_catalogue = resources.catalogue.entries();
    let arte_id = |key: &arte::document::Key| -> Result<_> {
        Ok(TechniqueId(u16::try_from(arte_catalogue.resolve(key)?)?))
    };
    let common = resources.common.clone();
    let effect = resources
        .prepared
        .effect_member(&common, CommonEffect::Acquisition.raw())?;
    let sound = (resources.sound)(Sound::from(BattleCue::Acquisition))?
        .context("missing Unison start sound")?;
    let mut members = Vec::with_capacity(party.len());
    let mut variant_durations = BTreeMap::new();
    let mut prelude_voices = Vec::new();
    for (&slot, actor) in party {
        let owner = resources
            .party
            .member(actor.character)
            .context("missing Unison party owner")?;
        let settings = catalogue
            .members
            .get(actor.character)
            .context("missing Unison member")?;
        let opener = actor.attack(&settings.opener, Some(&common), resources)?;
        // A form can cast a variant automatically even if only its base is assignable.
        for (&handle, &action) in actor.techniques {
            let (key, entry) = arte_catalogue.entry(usize::from(handle))?;
            if entry.rules.capabilities.spell
                && entry.menu.elemental_base.is_some()
                && let Some(placement) = catalogue.placements.get(key)
            {
                variant_durations.insert(action, placement.duration);
            }
        }
        let mut artes = Vec::new();
        let repertoire = &plan.members[&slot];
        for (&handle, (ingredient, placement)) in repertoire {
            let &action = actor
                .techniques
                .get(&handle)
                .context("missing prepared Unison arte")?;
            artes.push(UnisonArte {
                action,
                ingredient: arte_id(ingredient)?,
                duration: placement.duration,
                distance: f32::from(placement.distance),
                altitude: placement.altitude as f32,
            });
        }
        let windup_voice = resources.voices.select(
            actor.source(),
            |voices| voices.unison_start.clone(),
            &mut resources.sound,
        )?;
        if let Some(key) = &settings.voice
            && let Some(sound) = (resources.sound)(resources.voices.sound(key, Role::ActionVoice)?)?
        {
            prelude_voices.push((actor.actor, sound));
        }
        members.push(UnisonMember {
            actor: actor.actor,
            opener: actions.insert(ActionDefinition::attack(opener, 0)),
            opener_contact_ticks: settings.contact_ticks,
            windup_motion: model::motion(Some(actor.model), 29)
                .context("missing Unison windup motion")?,
            windup_pose: Pose {
                rate: host.windup_rate,
                ..Default::default()
            },
            windup_voice,
            artes,
            selected: owner
                .active_unison_arte()
                .map(arte_id)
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
        let mut prelude_x = [prelude.first_x, prelude.first_x + prelude.spacing];
        if prelude.mirrored_scenes.contains(&combination.scene) {
            prelude_x = prelude_x.map(|x| -x);
        }
        recipes.push(UnisonRecipe {
            id: UnisonRecipeId(u8::try_from(index + 1)?),
            duration: u32::from(combination.duration) + u32::from(host.combination_recovery),
            camera_pitch: combination.camera_pitch,
            prelude_x,
            ingredients,
            execution,
        });
    }
    let [x, y, z] = std::array::from_fn(|i| prelude.camera_eye[i] - prelude.camera_target[i]);
    let horizontal = x.hypot(z);
    Ok(UnisonDefinition {
        members,
        variant_durations,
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
        recipes,
        combination_prelude: UnisonPrelude {
            duration: prelude.duration,
            camera: CameraPose {
                eye: prelude.camera_eye,
                focus: prelude.camera_target,
                pitch: y.atan2(horizontal).to_degrees(),
                yaw: z.atan2(x).to_degrees(),
                radius: horizontal.hypot(y),
            },
            color: Some(prelude.color),
            effect,
            sound,
            voices: prelude_voices,
        },
        damage_bonus: ex_sources.contains_key(&ex_effect::UNISON_DAMAGE),
    })
}
