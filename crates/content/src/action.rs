//! Editable actions. Model-slot tracks and local-motion timelines share one namespace.
use crate::{
    battle_action::{ActionPose, EnemyEvent, EnemyExecution, valid_animation_rate},
    battle_martial::{LandingKind, PoseStep},
    battle_normal::Event as AttackEvent,
    battle_rules::ProfileKey,
    resources::{Key as ResourceKey, Resource},
    sound,
};
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[cfg(test)]
mod tests;

pub type Key = ResourceKey<Definition>;
pub type EffectKey = ResourceKey<Effect>;
pub type ProjectileKey = ResourceKey<Projectile>;
/// Technique timelines name their audio directly while retaining model slots and native hit feedback.
pub type TechniqueEvent = crate::battle_martial::TrackEvent<sound::Key, sound::Key>;
pub type TechniqueTrack = crate::battle_martial::Attack<TechniqueEvent, sound::Key>;
pub type Hit = crate::battle_action::ActionHit<EffectRef, sound::Key>;
pub type Event =
    AttackEvent<Hit, EffectRef, sound::Key, sound::Key, ProjectileKey, Feedback, String>;

#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct Definition {
    #[serde(default)]
    pub motions: BTreeMap<String, Motion>,
    pub execution: Execution,
}
#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct Motion {
    #[asset_schema(as = "crate::media::links::Motion")]
    pub file: String,
    #[serde(default)]
    pub joints: crate::JointMap,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reference: Option<MotionReference>,
}
#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct MotionReference {
    #[asset_schema(as = "crate::media::links::Motion")]
    pub file: String,
    pub frame: f32,
}
#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Execution {
    Cast {
        release: Box<Release>,
    },
    /// A complete model-slot track, with an optional replacement per battle profile.
    Technique {
        track: Box<TechniqueTrack>,
        #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
        variants: BTreeMap<crate::battle_rules::ProfileKey, TechniqueTrack>,
        #[asset_schema(as = "BTreeMap<u8, TechniqueTrack>")]
        #[serde(
            default,
            skip_serializing_if = "BTreeMap::is_empty",
            deserialize_with = "crate::battle_martial::read_slots"
        )]
        alternates: BTreeMap<u8, TechniqueTrack>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        weapon_model: Option<WeaponModel>,
    },
    Normal {
        track: Box<crate::battle_normal::Attack>,
    },
    Opener {
        track: Box<crate::battle_unison::Opener>,
    },
    /// Unused menu rows without a runnable track.
    Unavailable,
    /// Enemy attacks use the acting model's motion slots and effect bank.
    Enemy {
        track: Box<crate::battle_action::EnemyExecution>,
    },
    Martial(Martial),
}

enum TrackSlot<'a> {
    Default,
    Variant(&'a ProfileKey),
    Alternate(u8),
}

/// Document checks cover all tracks, including branches unused by current fighters.
fn all_tracks<'a>(
    track: &'a TechniqueTrack,
    variants: &'a BTreeMap<ProfileKey, TechniqueTrack>,
    alternates: &'a BTreeMap<u8, TechniqueTrack>,
) -> impl Iterator<Item = (TrackSlot<'a>, &'a TechniqueTrack)> {
    let main = std::iter::once((TrackSlot::Default, track));
    let variants = variants
        .iter()
        .map(|(key, row)| (TrackSlot::Variant(key), row));
    let alternates = alternates
        .iter()
        .map(|(&slot, row)| (TrackSlot::Alternate(slot), row));
    main.chain(variants).chain(alternates)
}

impl Definition {
    /// Artwork, model slots and playback must use the same owner's reachable tracks.
    pub fn technique_tracks(
        &self,
        profile: Option<&ProfileKey>,
    ) -> Option<(&TechniqueTrack, Option<&TechniqueTrack>)> {
        let Execution::Technique {
            track,
            variants,
            alternates,
            ..
        } = &self.execution
        else {
            return None;
        };
        let track = profile.and_then(|key| variants.get(key)).unwrap_or(track);
        let alternate = match track.landing.map(|landing| landing.kind) {
            Some(LandingKind::Dive { airborne, .. }) => Some(airborne),
            _ => track.lucky_alternate.map(|choice| choice.alternate),
        };
        Some((track, alternate.and_then(|id| alternates.get(&id))))
    }
}

/// Model slot that displays the equipped weapon in an effect bank.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, symphonia_script::AssetSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum WeaponModel {
    Techniques(u8),
    Skill(u8),
}

#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Release {
    /// An independent timeline supplies its own cast timing, poses and named resources.
    Timeline(Spell),
    Scene {
        scene: crate::battle_scene::document::Key,
    },
    Resident {
        spell: crate::battle_projectile::ResidentSpell,
    },
    Support {
        spell: crate::battle_projectile::SupportSpell,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct Martial {
    pub duration: u16,
    pub recovery: u16,
    #[serde(default, skip_serializing_if = "crate::defaults::is_default")]
    pub rearm_on_blend: bool,
    #[serde(default)]
    pub chain_at: Option<u16>,
    #[serde(default)]
    pub pose_sequence: Vec<PoseStep<String>>,
    pub events: Vec<(u16, Event)>,
}
#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct Feedback {
    pub effect: EffectRef,
    #[serde(default)]
    pub sound: Option<sound::Key>,
    #[serde(default)]
    pub on_guard: bool,
}
#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct Spell {
    pub cast_ticks: u16,
    pub recovery_ticks: u16,
    pub duration: u16,
    pub origin: Origin,
    #[serde(default)]
    pub fixed_timing: bool,
    #[serde(default)]
    pub chant: Vec<(u16, ActionPose<String>)>,
    #[serde(default)]
    pub release_pose: Option<ActionPose<String>>,
    #[serde(default)]
    pub projectiles: Vec<Shot>,
    #[serde(default)]
    pub effects: Vec<(u16, EffectRef)>,
    #[serde(default)]
    pub benefits: Vec<(u16, crate::battle_scene::RecoveryBenefit)>,
    #[serde(default)]
    pub sounds: Vec<(u16, sound::Key)>,
    #[serde(default)]
    pub voice: Option<sound::Key>,
}
#[derive(Debug, Clone, Copy, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Origin {
    Caster,
    CasterRoot,
    Target { toward_caster: f32 },
    Fixed { position: [f32; 3] },
}
#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct Shot {
    pub at: u16,
    pub projectile: ProjectileKey,
    #[serde(default)]
    pub offset: [f32; 3],
}

pub use crate::battle_effect::document::{Effect, EffectRef};
pub type Projectile = crate::battle_projectile::Projectile<ProjectileBindings>;

#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
pub struct ProjectileBindings {
    #[serde(default)]
    pub offset: [f32; 3],
    pub hit: Hit,
    #[serde(default)]
    pub birth: Option<EffectRef>,
    #[serde(default)]
    pub ground: Option<EffectRef>,
    #[serde(default)]
    pub trail: Option<(EffectRef, u32)>,
    #[serde(default)]
    pub feedback: Option<Feedback>,
    #[serde(default)]
    pub rebound: Option<ProjectileKey>,
}

impl<H, E, S, V, P, F, M> AttackEvent<H, E, S, V, P, F, M> {
    fn validate_for(&self, execution: &Execution) -> Result<()> {
        match (execution, self) {
            (Execution::Normal { .. }, Self::Projectile { .. }) => {
                bail!("normal tracks do not support projectile")
            }
            (Execution::Normal { .. } | Execution::Martial(_), Self::EmitProjectile { .. }) => {
                bail!("normal and martial actions do not support emit_projectile")
            }
            (
                Execution::Enemy { .. },
                Self::Pose(_)
                | Self::Contact(_)
                | Self::Projectile { .. }
                | Self::Throw { .. }
                | Self::Sound { .. }
                | Self::WeightedVoice(_)
                | Self::VoiceChoice { .. }
                | Self::Effect(_),
            ) => {
                bail!(
                    "enemy authored_callback supports only voice, emit_projectile, camera_shot and movement commands"
                )
            }
            _ => self.validate_parameters(),
        }
    }

    pub(crate) fn validate_unison(&self) -> Result<()> {
        match self {
            Self::Projectile { .. } => bail!("Unison tracks do not support projectile"),
            Self::Throw { .. } => bail!("Unison tracks do not support throw"),
            Self::CameraShot(_) => {
                bail!("Unison tracks use their own camera and do not support camera_shot")
            }
            _ => self.validate_parameters(),
        }
    }

    fn validate_parameters(&self) -> Result<()> {
        match self {
            Self::AnimationRate(rate) | Self::Pose(ActionPose { rate, .. }) => {
                ensure!(valid_animation_rate(*rate), "invalid animation_rate {rate}")
            }
            Self::CameraShot(shot) => shot.validate()?,
            Self::WeightedVoice(choice) => choice.validate()?,
            Self::VoiceChoice { options, .. } => {
                ensure!(
                    !options.is_empty(),
                    "voice_choice requires at least one option"
                );
            }
            _ => {}
        }
        Ok(())
    }

    fn validate_timing(&self, at: u16, duration: u16) -> Result<()> {
        if let Self::CameraShot(shot) = self {
            shot.validate_end(at, duration)?;
        }
        Ok(())
    }

    fn validate_track(
        path: &str,
        duration: u16,
        blend_timing: bool,
        events: &[(u16, Self)],
        validate: impl Fn(&Self) -> Result<()>,
    ) -> Result<()> {
        ensure!(duration > 0, "{path} requires a positive duration");
        validate_events(path, events, validate)?;
        for (index, (at, event)) in events.iter().enumerate() {
            ensure!(
                *at <= duration,
                "{path}[{index}] starts at tick {at} after the final tick {duration}"
            );
            // Blends change elapsed time. PreparedAttack checks the resolved clock.
            if !blend_timing {
                event
                    .validate_timing(*at, duration)
                    .with_context(|| format!("{path}[{index}]"))?;
            }
        }
        Ok(())
    }
}

pub(crate) fn validate_events<E>(
    path: &str,
    events: &[(u16, E)],
    validate: impl Fn(&E) -> Result<()>,
) -> Result<()> {
    let mut previous = 0;
    for (index, (at, event)) in events.iter().enumerate() {
        ensure!(
            *at >= previous,
            "{path}[{index}] precedes the previous event"
        );
        validate(event).with_context(|| format!("{path}[{index}]"))?;
        previous = *at;
    }
    Ok(())
}

fn enemy_events_path(track: &EnemyExecution) -> &'static str {
    match track {
        EnemyExecution::Physical { .. } => {
            r#"$["execution"]["track"]["physical"]["attack"]["events"]"#
        }
        _ => r#"$["execution"]["track"]["attack"]["events"]"#,
    }
}

impl Spell {
    fn validate(&self, action: &Definition) -> Result<()> {
        fn check(field: &str, last: u16, ticks: impl Iterator<Item = u16>) -> Result<()> {
            let mut previous = 0;
            for (i, tick) in ticks.enumerate() {
                ensure!(
                    tick >= previous,
                    "execution.release.{field}[{i}] precedes the previous event"
                );
                ensure!(
                    tick <= last,
                    "execution.release.{field}[{i}] exceeds tick {last}"
                );
                previous = tick;
            }
            Ok(())
        }
        ensure!(
            self.duration > 0 && self.cast_ticks <= i16::MAX as u16,
            "invalid spell timeline"
        );
        ensure!(
            !self.projectiles.is_empty()
                || !self.effects.is_empty()
                || !self.benefits.is_empty()
                || !self.sounds.is_empty(),
            "execution.release requires a projectile, effect, benefit or sound at release"
        );
        let last = self.duration - 1;
        check("chant", self.cast_ticks, self.chant.iter().map(|row| row.0))?;
        check(
            "projectiles",
            last,
            self.projectiles.iter().map(|shot| shot.at),
        )?;
        check("effects", last, self.effects.iter().map(|row| row.0))?;
        check("benefits", last, self.benefits.iter().map(|row| row.0))?;
        for (i, (_, benefit)) in self.benefits.iter().enumerate() {
            benefit.validate_at(format!(r#"$["execution"]["release"]["benefits"][{i}][1]"#))?;
        }
        check("sounds", last, self.sounds.iter().map(|row| row.0))?;
        for (_, value) in &self.chant {
            action.validate_pose(value)?;
        }
        if let Some(value) = &self.release_pose {
            action.validate_pose(value)?;
        }
        Ok(())
    }
}

impl Resource for Definition {
    const FAMILY: &'static str = "action";
    const ROOT: &'static str = "battle/artes";
    const ENTRY: &'static str = "action.jsonc";
    fn validate(&self) -> Result<()> {
        for (name, motion) in &self.motions {
            ensure!(!name.is_empty(), "empty local motion name");
            crate::animation::validate_reference(&motion.file)?;
            if let Some(reference) = &motion.reference {
                crate::animation::validate_reference(&reference.file)?;
                ensure!(
                    reference.frame.is_finite() && reference.frame >= 0.,
                    "invalid motion reference frame"
                );
            }
        }
        match self.execution {
            Execution::Technique { .. } => {
                for name in self.motions.keys() {
                    crate::battle_motion::slot(name)?;
                }
            }
            Execution::Martial(_) => {}
            Execution::Cast { ref release } if matches!(**release, Release::Timeline(_)) => {}
            _ => ensure!(
                self.motions.is_empty(),
                "this action cannot use local motions"
            ),
        }
        let model_event = |event: &AttackEvent| event.validate_for(&self.execution);
        match &self.execution {
            Execution::Cast { release } => match release.as_ref() {
                Release::Timeline(spell) => spell.validate(self)?,
                Release::Scene { .. } => {}
                Release::Resident { spell } => spell.validate()?,
                Release::Support { spell } => {
                    ensure!(
                        !matches!(
                            spell.effect,
                            crate::battle_scene::RecipientEffect::Scene { .. }
                        ),
                        "support spell effect needs the techniques or common bank"
                    );
                    ensure!(
                        spell.duration > 0 && spell.at <= spell.duration,
                        "invalid support spell timeline"
                    );
                    use crate::battle_projectile::SupportBenefit;
                    match spell.benefit {
                        SupportBenefit::Charge { speed, apex, .. } => ensure!(
                            spell.at == 0 && apex.is_finite() && speed.is_finite() && speed > 0.,
                            "invalid transfer spell trajectory or release time"
                        ),
                        SupportBenefit::Recovery(benefit) => benefit
                            .validate_at(r#"$["execution"]["release"]["spell"]["benefit"]"#)?,
                        SupportBenefit::Inspect { .. } | SupportBenefit::Enchant { .. } => {}
                    }
                }
            },
            Execution::Unavailable => {}
            Execution::Normal { track } => AttackEvent::validate_track(
                "execution.track.events",
                track.duration,
                false,
                &track.events,
                model_event,
            )?,
            Execution::Opener { track } => AttackEvent::validate_track(
                "execution.track.events",
                track.duration,
                false,
                &track.events,
                AttackEvent::validate_unison,
            )?,
            Execution::Technique {
                track,
                variants,
                alternates,
                ..
            } => {
                use crate::battle_martial::validate_launches;
                use crate::battle_normal::ProjectileRef;
                let technique_event = |event: &TechniqueEvent| {
                    if let TechniqueEvent::Projectile {
                        member,
                        hit,
                        feedback,
                    } = event
                    {
                        match member {
                            ProjectileRef::Resident(_) => {
                                ensure!(hit.is_some(), "resident projectile requires a hit")
                            }
                            ProjectileRef::Named(_) => ensure!(
                                hit.is_none() && feedback.is_none(),
                                "set hit and feedback on the named projectile"
                            ),
                        }
                    }
                    event.validate_for(&self.execution)
                };
                for (slot, row) in all_tracks(track, variants, alternates) {
                    let path = match slot {
                        TrackSlot::Default => "execution.track".to_owned(),
                        TrackSlot::Variant(key) => format!("execution.variants[{key}]"),
                        TrackSlot::Alternate(key) => format!("execution.alternates[{key}]"),
                    };
                    let choices = [
                        row.lucky_alternate.is_some(),
                        row.steal.is_some(),
                        row.landing.is_some(),
                    ]
                    .into_iter()
                    .filter(|enabled| *enabled)
                    .count();
                    ensure!(
                        !matches!(slot, TrackSlot::Alternate(_)) || choices == 0,
                        "{path}: alternate tracks cannot use lucky_alternate, steal or landing"
                    );
                    ensure!(
                        choices <= 1,
                        "{path}: lucky_alternate, steal and landing are mutually exclusive"
                    );
                    validate_launches(
                        &path,
                        &row.launches,
                        row.shots,
                        row.hammer.as_ref().map(|hammer| &hammer.pattern),
                        row.seal,
                        row.contact_burst.is_some(),
                    )?;
                    AttackEvent::validate_track(
                        &format!("{path}.events"),
                        row.duration,
                        row.blend_timing,
                        &row.events,
                        technique_event,
                    )?;
                    if let Some(steal) = &row.steal {
                        AttackEvent::validate_track(
                            &format!("{path}.steal.success_events"),
                            steal.success_duration,
                            row.blend_timing,
                            &steal.success_events,
                            technique_event,
                        )?;
                    }
                    if let Some(choice) = row.lucky_alternate {
                        ensure!(
                            alternates.contains_key(&choice.alternate),
                            "{path} is missing lucky alternate {}",
                            choice.alternate
                        );
                    }
                    if let Some(LandingKind::Dive { airborne, .. }) =
                        row.landing.map(|landing| landing.kind)
                    {
                        ensure!(
                            alternates.contains_key(&airborne),
                            "{path} is missing airborne dive alternate {airborne}"
                        );
                    }
                }
            }
            Execution::Enemy { track } => {
                let Some(attack) = track.validated_attack()? else {
                    return Ok(());
                };
                for (index, (at, event)) in attack.events.iter().enumerate() {
                    match event {
                        EnemyEvent::AuthoredCallback { event, .. } => model_event(event)
                            .and_then(|_| event.validate_timing(*at, attack.duration)),
                        EnemyEvent::AnimationRate(rate) if !valid_animation_rate(*rate) => {
                            Err(anyhow::anyhow!("invalid animation_rate {rate}"))
                        }
                        EnemyEvent::SkillPresentation {
                            event: crate::battle_martial::Presentation::EquipSkillWeapon,
                            ..
                        } => Err(anyhow::anyhow!("equip_skill_weapon requires a party owner")),
                        _ => Ok(()),
                    }
                    .and_then(|_| track.event_skill(event))
                    .with_context(|| format!("{}[{index}]", enemy_events_path(track)))?;
                }
            }
            Execution::Martial(action) => {
                AttackEvent::validate_track(
                    "execution.events",
                    action.duration,
                    false,
                    &action.events,
                    |event| {
                        if let Event::Pose(value) = event {
                            self.validate_pose(value)?;
                        }
                        event.validate_for(&self.execution)
                    },
                )?;
                for (index, step) in action.pose_sequence.iter().enumerate() {
                    if let crate::battle_martial::PoseStart::At(at) = step.start {
                        ensure!(
                            at <= action.duration,
                            "execution.pose_sequence[{index}] starts at tick {at} after the final tick {}",
                            action.duration
                        );
                    }
                    self.validate_pose(&step.pose)?;
                }
            }
        }
        Ok(())
    }
    fn validate_links(&self, owner: &Key, library: &crate::library::Library) -> Result<()> {
        if let Execution::Cast { release } = &self.execution
            && let Release::Scene { scene } = release.as_ref()
        {
            let definition = library
                .catalogue::<crate::battle_scene::document::Definition>()?
                .get(scene)?;
            crate::resources::property(
                r#"$["execution"]["release"]["scene"]"#,
                definition
                    .validate_spell_release()
                    .with_context(|| format!("invalid spell scene {scene}")),
            )?;
        }
        if let Execution::Enemy { track } = &self.execution {
            for (index, (_, event)) in track.events().iter().enumerate() {
                if let EnemyEvent::ReleaseSpell { technique, .. } = event {
                    crate::resources::property(
                        format!(
                            r#"{}[{index}][1]["release_spell"]["technique"]"#,
                            enemy_events_path(track)
                        ),
                        crate::arte::document::require_enemy_spell(library, technique),
                    )?;
                }
            }
        }
        self.validate_sounds(owner, library)
    }
}
impl Projectile {
    /// The selected projectile followed by its successive contact ricochets.
    pub fn rebound_chain<'a>(
        catalogue: &'a crate::resources::Catalogue<Self>,
        first: &ProjectileKey,
    ) -> Result<Vec<(&'a ProjectileKey, &'a Self)>> {
        let mut chain = Vec::new();
        let mut visited = BTreeSet::new();
        let mut next = Some(first);
        while let Some(key) = next {
            let (key, projectile) = catalogue.entry(catalogue.resolve(key)?)?;
            ensure!(visited.insert(key), "cyclic projectile rebound {key}");
            chain.push((key, projectile));
            next = projectile.bindings.rebound.as_ref();
        }
        Ok(chain)
    }
}
impl Resource for Projectile {
    const FAMILY: &'static str = "projectile";
    const ROOT: &'static str = "battle/projectiles";
    const ENTRY: &'static str = "projectile.jsonc";
    fn validate_links(&self, _: &ProjectileKey, library: &crate::library::Library) -> Result<()> {
        let feedback = self
            .bindings
            .feedback
            .as_ref()
            .and_then(|f| f.sound.as_ref());
        for (field, key) in [
            ("hit", self.bindings.hit.sound.as_ref()),
            ("feedback", feedback),
        ] {
            if let Some(key) = key {
                crate::resources::property(
                    format!(r#"$["{field}"]["sound"]"#),
                    sound::require_role(library, key, sound::Role::Effect),
                )?;
            }
        }
        Ok(())
    }
}
impl Definition {
    fn validate_pose(&self, pose: &ActionPose<String>) -> Result<()> {
        ensure!(
            self.motions.contains_key(&pose.clip),
            "undeclared action motion {}",
            pose.clip
        );
        ensure!(
            pose.start.is_finite()
                && pose.start >= 0.
                && pose
                    .end
                    .is_none_or(|end| end.is_finite() && end >= pose.start)
                && valid_animation_rate(pose.rate)
                && pose.rate > 0.,
            "invalid action pose"
        );
        Ok(())
    }

    pub fn enemy(&self) -> Option<&crate::battle_action::EnemyExecution> {
        match &self.execution {
            Execution::Enemy { track } => Some(track),
            _ => None,
        }
    }

    fn validate_sounds(&self, owner: &Key, library: &crate::library::Library) -> Result<()> {
        let effect = |path, key: &sound::Key| {
            crate::resources::property(path, sound::require_role(library, key, sound::Role::Effect))
        };
        if let Execution::Technique {
            track,
            variants,
            alternates,
            ..
        } = &self.execution
        {
            for (slot, row) in all_tracks(track, variants, alternates) {
                let path = match slot {
                    TrackSlot::Default => r#"$["execution"]["track"]"#.to_owned(),
                    TrackSlot::Variant(key) => format!(r#"$["execution"]["variants"]["{key}"]"#),
                    TrackSlot::Alternate(key) => {
                        format!(r#"$["execution"]["alternates"]["{key}"]"#)
                    }
                };
                let events = std::iter::once((r#"["events"]"#, &row.events));
                let success = row
                    .steal
                    .iter()
                    .map(|steal| (r#"["steal"]["success_events"]"#, &steal.success_events));
                for (field, timeline) in events.chain(success) {
                    for (index, (_, event)) in timeline.iter().enumerate() {
                        if let TechniqueEvent::Sound { cue, .. } = event {
                            effect(format!(r#"{path}{field}[{index}][1]["sound"]["cue"]"#), cue)?;
                        }
                    }
                }
            }
        } else if let Execution::Martial(action) = &self.execution {
            let document = owner.entry_path();
            for (index, (_, event)) in action.events.iter().enumerate() {
                let cue = match event {
                    Event::Sound { cue, .. } => Some(cue),
                    Event::Projectile { feedback, .. } => {
                        feedback.as_ref().and_then(|f| f.sound.as_ref())
                    }
                    _ => None,
                };
                let hit = event.hit().and_then(|hit| hit.sound.as_ref());
                for key in cue.into_iter().chain(hit) {
                    // The same key may also be used as a voice in a different event.
                    let prefix = format!(r#"$["execution"]["events"][{index}][1]"#);
                    sound::require_role_at(library, &document, &prefix, key, sound::Role::Effect)?;
                }
            }
        } else if let Execution::Cast { release } = &self.execution
            && let Release::Timeline(spell) = release.as_ref()
        {
            for (index, (_, key)) in spell.sounds.iter().enumerate() {
                effect(
                    format!(r#"$["execution"]["release"]["sounds"][{index}][1]"#),
                    key,
                )?;
            }
        }
        Ok(())
    }
}

/// Capture the whole selected graph, including every rebound and private effect media.
#[derive(Debug)]
pub struct Captured {
    pub definition: Definition,
    pub sounds: BTreeSet<sound::Key>,
    pub effects: BTreeMap<EffectKey, crate::battle_effect::SourceBank>,
}

pub fn capture(
    snapshot: &mut crate::library::Snapshot,
    key: &Key,
    cancelled: &impl Fn() -> bool,
) -> Result<Captured> {
    capture_additional(snapshot, key, cancelled, |_| false)
}

/// Capture another action into the same snapshot. Return only effect banks
/// the caller has not already captured, including their shared artwork.
pub fn capture_additional(
    snapshot: &mut crate::library::Snapshot,
    key: &Key,
    cancelled: &impl Fn() -> bool,
    mut has_bank: impl FnMut(&EffectKey) -> bool,
) -> Result<Captured> {
    let action: Definition = snapshot.capture_resource(key)?;
    for motion in action.motions.values() {
        crate::animation::capture(snapshot, &motion.file)?;
        if let Some(reference) = &motion.reference {
            crate::animation::capture(snapshot, &reference.file)?;
        }
    }
    let document = key.entry_path();
    let mut sounds = snapshot
        .library()
        .referenced_resources::<sound::Definition>(&document)?;
    let mut effects = snapshot
        .library()
        .referenced_resources::<Effect>(&document)?;
    let projectiles = snapshot
        .library()
        .referenced_resources::<Projectile>(&document)?;
    let catalogue = snapshot.library().catalogue::<Projectile>()?.clone();
    for root in projectiles {
        for (key, _) in Projectile::rebound_chain(&catalogue, &root)? {
            snapshot.resource(key)?;
            let document = key.entry_path();
            sounds.extend(
                snapshot
                    .library()
                    .referenced_resources::<sound::Definition>(&document)?,
            );
            effects.extend(
                snapshot
                    .library()
                    .referenced_resources::<Effect>(&document)?,
            );
        }
    }
    let mut banks = BTreeMap::new();
    for key in effects {
        ensure!(!cancelled(), "action capture cancelled");
        if has_bank(&key) {
            continue;
        }
        let bank = Effect::capture(snapshot, &key, cancelled)?;
        banks.insert(key, bank);
    }
    for key in &sounds {
        snapshot.resource(key)?;
    }
    ensure!(!cancelled(), "action capture cancelled");
    Ok(Captured {
        definition: action,
        sounds,
        effects: banks,
    })
}
