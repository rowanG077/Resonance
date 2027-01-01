//! Assemble team attacks from the selected owners and already captured actions.
use super::*;
use crate::battle::model::{self, ModelSource};
use resonance_battle::{
    ActorSetup, PreparedAttack, TechniqueId, UnisonArte, UnisonDefinition, UnisonMember,
    UnisonRecipe, UnisonRecipeId,
};
use resonance_content::{action::Execution, menu_data::ExEffect, sound::Role};
use symphonia_constants::{BattleCue, CommonEffect};

pub(crate) struct HostMember<'a> {
    pub form: Option<&'a FormTracks>,
    pub selected: Option<&'a arte::document::Key>,
    pub actor: ActorId,
    pub source: &'a ModelSource,
    pub character: &'a characters::Key,
    pub model: &'a ModelDefinition,
    pub null_motions: &'a BTreeSet<u16>,
    pub setup: &'a ActorSetup,
    pub temporary_weapons: &'a BTreeMap<(SceneKey, bool), Vec<Arc<WeaponDefinition>>>,
    pub short_weapon: bool,
}

impl HostMember<'_> {
    /// Only the opener can use a normal or a dedicated opening track.
    pub(super) fn attack(
        &self,
        key: &ActionName,
        opener_bank: Option<resonance_battle::ResourceId>,
        resources: &mut Resources<'_>,
    ) -> Result<PreparedAttack> {
        let selected = resources
            .actions
            .get(key)
            .with_context(|| format!("uncaptured action {key}"))?;
        let model = Some(self.model);
        match (&selected.execution, opener_bank) {
            (Execution::Opener { track }, Some(bank)) => {
                action::prepare_opener(track, self, bank, resources)
            }
            (Execution::Normal { .. }, Some(_)) => {
                resources.normal(self.source, key, model, self.null_motions)
            }
            (Execution::Martial(track), _) => {
                resources.local_attack(self.source, key, track, model)
            }
            _ => anyhow::bail!("unsupported Unison action {key}"),
        }
    }
}

pub(crate) fn prepare_host(
    catalogue: &battle_unison::Catalogue,
    plan: &Plan,
    party: &BTreeMap<usize, HostMember<'_>>,
    immune_targets: BTreeSet<ActorId>,
    ex: resonance_battle::ExSet,
    resources: &mut Resources<'_>,
) -> Result<UnisonDefinition> {
    let host = &catalogue.host;
    let prelude = &host.prelude;
    let arte_catalogue = resources.rules.techniques.entries();
    let arte_id = |key: &arte::document::Key| resources.rules.techniques.technique_id(key);
    let common = resources.common;
    let effect = resources
        .prepared
        .effect_member(common, CommonEffect::Acquisition.raw())?;
    let sound = (resources.sound)(Sound::from(BattleCue::Acquisition))?
        .context("missing Unison start sound")?;
    let mut members = Vec::with_capacity(party.len());
    let mut variant_durations = BTreeMap::new();
    for (&slot, actor) in party {
        let Participant {
            settings,
            repertoire,
        } = &plan.members[&slot];
        let opener = actor.attack(&settings.opener, Some(common), resources)?;
        // A form can cast a variant automatically even if only its base is assignable.
        for technique in &actor.setup.techniques {
            let handle = technique.catalogue.0;
            let (key, entry) = arte_catalogue.entry(usize::from(handle))?;
            if entry.rules.capabilities.spell
                && entry.menu.elemental_base.is_some()
                && let Some(placement) = catalogue.placements.get(key)
            {
                variant_durations.insert(technique.action, placement.duration);
            }
        }
        let mut artes = Vec::new();
        for (&handle, (ingredient, placement)) in repertoire {
            let action = actor
                .setup
                .technique_by_id(TechniqueId(handle))
                .context("missing prepared Unison arte")?
                .action;
            artes.push(UnisonArte {
                action,
                ingredient: arte_id(ingredient)?,
                duration: placement.duration,
                distance: f32::from(placement.distance),
                altitude: placement.altitude as f32,
                draw_resolved_start: placement.draw_resolved_start,
            });
        }
        let lines = resources.voices.available_voices(actor.source)?;
        let windup_voice = resources.voices.line(
            lines.and_then(|voices| voices.unison_start.as_ref()),
            &mut resources.sound,
        )?;
        let prelude_voice = match &settings.voice {
            Some(key) => (resources.sound)(resources.voices.sound(key, Role::ActionVoice)?)?,
            None => None,
        };
        members.push(UnisonMember {
            actor: actor.actor,
            opener: resources
                .definitions
                .insert(ActionDefinition::attack(opener, 0)),
            opener_contact_ticks: settings.contact_ticks,
            windup_motion: model::motion(Some(actor.model), 29)
                .context("missing Unison windup motion")?,
            prelude_voice,
            windup_voice,
            artes,
            selected: actor
                .selected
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
        let execution =
            authored::prepare(combination, &plan.combinations[index], party, resources)?;
        recipes.push(UnisonRecipe {
            id: UnisonRecipeId(u8::try_from(index + 1)?),
            duration: combination.duration,
            camera_pitch: combination.camera_pitch,
            mirrored: prelude.mirrored_scenes.contains(&combination.scene),
            ingredients,
            execution,
        });
    }
    Ok(UnisonDefinition {
        members,
        variant_durations,
        host: host.clone(),
        immune_targets,
        retain_gauge: ex.has(ExEffect::RetainUnisonGauge),
        windup_effect: effect,
        windup_sound: sound,
        recipes,
        damage_bonus: ex.has(ExEffect::UnisonDamage),
    })
}
