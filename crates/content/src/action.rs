//! Editable actions. Model-slot tracks and local-motion timelines share one namespace.
use crate::battle_action::Command as Op;
use crate::prelude::*;
use crate::{
    arte::document::Key as ArteKey,
    battle_action::{ActionPose, EnemyEvent, EnemyExecution, valid_animation_rate},
    battle_martial::{LandingKind, PoseStep},
    battle_normal::Event as AttackEvent,
    battle_rules::ProfileKey,
    battle_scene::document::Key as SceneKey,
    battle_voice::Sound,
    resources::Key as ResourceKey,
    sound,
};
use anyhow::bail;

#[cfg(test)]
mod tests;

pub type Key = ResourceKey<Definition>;
pub type EffectKey = ResourceKey<Effect>;
/// Technique timelines name their audio directly while retaining model slots and native hit feedback.
pub type TechniqueEvent = crate::battle_martial::TrackEvent<sound::Key, sound::Key>;
pub type TechniqueTrack = crate::battle_martial::Attack<TechniqueEvent, sound::Key>;
pub type Hit = crate::battle_action::ActionHit<Option<EffectRef>, Option<sound::Key>>;
pub type Event =
    AttackEvent<Hit, EffectRef, sound::Key, sound::Key, ProjectileKey, Feedback, String>;

#[symphonia_script::asset(strict)]
pub struct Definition {
    #[serde(default)]
    pub motions: BTreeMap<String, Motion>,
    pub execution: Execution,
}
#[symphonia_script::asset(omit_none, strict)]
pub struct Motion {
    #[asset_schema(as = "crate::media::links::Motion")]
    pub file: String,
    #[serde(default)]
    pub joints: crate::JointMap,
    pub reference: Option<MotionReference>,
}
#[symphonia_script::asset(strict)]
pub struct MotionReference {
    #[asset_schema(as = "crate::media::links::Motion")]
    pub file: String,
    pub frame: f32,
}
#[symphonia_script::asset(sparse(variants), kind, strict, omit_none)]
pub enum Execution {
    Cast {
        release: Box<Release>,
    },
    /// A complete model-slot track, with an optional replacement per battle profile.
    Technique {
        track: Box<TechniqueTrack>,
        variants: BTreeMap<crate::battle_rules::ProfileKey, TechniqueTrack>,
        #[asset_schema(as = "BTreeMap<u8, TechniqueTrack>")]
        #[serde(
            default,
            skip_serializing_if = "BTreeMap::is_empty",
            deserialize_with = "crate::battle_martial::read_slots"
        )]
        alternates: BTreeMap<u8, TechniqueTrack>,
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
        track: Box<EnemyExecution>,
    },
    Martial(Martial),
}

impl Definition {
    /// Artwork, model slots and playback must use the same owner's reachable tracks.
    pub fn technique_tracks(&self, profile: Option<&ProfileKey>) -> Option<Technique<'_>> {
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
        let alternate = match track.callbacks.landing.map(|landing| landing.kind) {
            Some(LandingKind::Dive { airborne, .. }) => Some(airborne),
            _ => track.lucky_alternate.map(|choice| choice.alternate),
        };
        Some(Technique {
            track,
            alternate: alternate.and_then(|id| alternates.get(&id)),
        })
    }
}

/// Only these tracks can execute on this fighter. Admission, artwork and
/// animation binding all query this selection, including its steal branches.
#[derive(Clone, Copy)]
pub struct Technique<'a> {
    pub track: &'a TechniqueTrack,
    pub alternate: Option<&'a TechniqueTrack>,
}

impl<'a> Technique<'a> {
    fn tracks(self) -> impl Iterator<Item = &'a TechniqueTrack> {
        std::iter::once(self.track).chain(self.alternate)
    }

    fn presentation(self) -> impl Iterator<Item = &'a crate::battle_martial::Presentation> {
        self.tracks()
            .flat_map(|row| row.presentation.iter().flatten().map(|(_, event)| event))
    }

    pub fn equips_skill_weapon(self) -> bool {
        self.presentation()
            .any(|e| matches!(e, crate::battle_martial::Presentation::EquipSkillWeapon))
    }

    pub fn needs_skill_effects(self) -> bool {
        self.tracks().any(|row| {
            row.callbacks.skill_effects
                || row
                    .all_events()
                    .any(TechniqueEvent::uses_skill_projectile_effect)
        }) || self
            .presentation()
            .any(|e| matches!(e, crate::battle_martial::Presentation::SkillEffect { .. }))
    }

    pub fn slots(self) -> BTreeSet<u16> {
        let mut slots = BTreeSet::new();
        for row in self.tracks() {
            slots.extend(row.pose_sequence.iter().map(|step| step.pose.clip));
            slots.extend(row.finish_pose.map(|pose| pose.clip));
            slots.extend(row.callbacks.landing.map(|landing| landing.pose.clip));
            for event in row.all_events() {
                if let TechniqueEvent::Pose(pose) = event {
                    slots.insert(pose.clip);
                }
            }
        }
        slots
    }
}

/// Model slot that displays the equipped weapon in an effect bank.
#[symphonia_script::asset(snake_case, Copy, PartialEq, Eq)]
pub enum WeaponModel {
    Techniques(u8),
    Skill(u8),
}

#[symphonia_script::asset(kind, strict)]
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

#[symphonia_script::asset(sparse(rearm_on_blend), strict, symphonia_script::TryMap)]
#[serde(bound(deserialize = "P: serde::Deserialize<'de>, E: serde::Deserialize<'de>"))]
pub struct Martial<E = Event, P = PoseStep<String>> {
    pub duration: u16,
    pub recovery: u16,
    pub rearm_on_blend: bool,
    #[serde(default)]
    pub chain_at: Option<u16>,
    pub events: Vec<(u16, E)>,
    #[serde(default)]
    pub pose_sequence: Vec<P>,
}
#[symphonia_script::asset(strict)]
pub struct Feedback {
    pub effect: EffectRef,
    #[serde(default)]
    #[asset_schema(as = "Option<sound::EffectKey>")]
    pub sound: Option<sound::Key>,
    #[serde(default)]
    pub on_guard: bool,
}
#[symphonia_script::asset(strict)]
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
    #[asset_schema(as = "Vec<(u16, sound::EffectKey)>")]
    pub sounds: Vec<(u16, sound::Key)>,
    #[serde(default)]
    pub voice: Option<sound::Key>,
}
#[symphonia_script::asset(kind, strict, Copy)]
pub enum Origin {
    Caster,
    CasterRoot,
    Target { toward_caster: f32 },
    Fixed { position: [f32; 3] },
}
#[symphonia_script::asset(strict)]
pub struct Shot {
    pub at: u16,
    pub projectile: ProjectileKey,
    #[serde(default)]
    pub offset: [f32; 3],
}

pub use crate::battle_effect::document::{Effect, EffectRef};
pub type Projectile = crate::battle_projectile::Projectile<ProjectileBindings>;

#[symphonia_script::asset]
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
            _ => self.validate_parameters(),
        }
    }

    pub(crate) fn validate_unison(&self) -> Result<()> {
        match self {
            Self::Projectile { .. } => bail!("Unison tracks do not support projectile"),
            Self::Throw { .. } => bail!("Unison tracks do not support throw"),
            Self::Command(Op::CameraShot(_)) => {
                bail!("Unison tracks use their own camera and do not support camera_shot")
            }
            _ => self.validate_parameters(),
        }
    }

    fn validate_parameters(&self) -> Result<()> {
        match self {
            Self::Pose(ActionPose { rate, .. }) => valid_animation_rate(*rate)
                .require_with(|| format!("invalid animation_rate {rate}"))?,
            Self::Command(op) => op.validate()?,
            Self::WeightedVoice(choice) => choice.validate()?,
            Self::VoiceChoice { options, .. } => {
                (!options.is_empty()).require("voice_choice requires at least one option")?;
            }
            _ => {}
        }
        Ok(())
    }

    fn validate_timing(&self, at: u16, duration: u16) -> Result<()> {
        if let Self::Command(Op::CameraShot(shot)) = self {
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
        (duration > 0).require_with(|| format!("{path} requires a positive duration"))?;
        validate_events(path, events, validate)?;
        for (index, (at, event)) in events.iter().enumerate() {
            (*at <= duration).require_with(|| {
                format!("{path}[{index}] starts at tick {at} after the final tick {duration}")
            })?;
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
        (*at >= previous)
            .require_with(|| format!("{path}[{index}] precedes the previous event"))?;
        validate(event).with_context(|| format!("{path}[{index}]"))?;
        previous = *at;
    }
    Ok(())
}

const ENEMY_EVENTS: &str = r#"$["execution"]["track"]["attack"]["events"]"#;

impl Spell {
    fn validate(&self, action: &Definition) -> Result<()> {
        fn check(field: &str, last: u16, ticks: impl Iterator<Item = u16>) -> Result<()> {
            let mut previous = 0;
            for (i, tick) in ticks.enumerate() {
                (tick >= previous).require_with(|| {
                    format!("execution.release.{field}[{i}] precedes the previous event")
                })?;
                (tick <= last).require_with(|| {
                    format!("execution.release.{field}[{i}] exceeds tick {last}")
                })?;
                previous = tick;
            }
            Ok(())
        }
        (self.duration > 0 && self.cast_ticks <= i16::MAX as u16)
            .require("invalid spell timeline")?;
        (!self.projectiles.is_empty()
            || !self.effects.is_empty()
            || !self.benefits.is_empty()
            || !self.sounds.is_empty())
        .require("execution.release requires a projectile, effect, benefit or sound at release")?;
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
    resource_paths!("action", "battle/artes");
    fn validate(&self) -> Result<()> {
        for (name, motion) in &self.motions {
            (!name.is_empty()).require("empty local motion name")?;
            crate::animation::validate_reference(&motion.file)?;
            if let Some(reference) = &motion.reference {
                crate::animation::validate_reference(&reference.file)?;
                (reference.frame.is_finite() && reference.frame >= 0.)
                    .require("invalid motion reference frame")?;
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
            _ => self
                .motions
                .is_empty()
                .require("this action cannot use local motions")?,
        }
        let model_event = |event: &AttackEvent| event.validate_for(&self.execution);
        match &self.execution {
            Execution::Cast { release } => match release.as_ref() {
                Release::Timeline(spell) => spell.validate(self)?,
                Release::Scene { .. } => {}
                Release::Resident { spell } => spell.validate()?,
                Release::Support { spell } => {
                    (!matches!(
                        spell.effect,
                        crate::battle_scene::RecipientEffect::Scene { .. }
                    ))
                    .require("support spell effect needs the techniques or common bank")?;
                    (spell.duration > 0 && spell.at <= spell.duration)
                        .require("invalid support spell timeline")?;
                    use crate::battle_projectile::SupportBenefit;
                    match spell.benefit {
                        SupportBenefit::Charge { speed, apex, .. } => {
                            (spell.at == 0 && apex.is_finite() && speed.is_finite() && speed > 0.)
                                .require("invalid transfer spell trajectory or release time")?
                        }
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
                use crate::battle_normal::ProjectileRef;
                let technique_event = |event: &TechniqueEvent| {
                    if let TechniqueEvent::Projectile {
                        member,
                        hit,
                        feedback,
                    } = event
                    {
                        match member {
                            ProjectileRef::Resident(_) => hit
                                .is_some()
                                .require("resident projectile requires a hit")?,
                            ProjectileRef::Named(_) => (hit.is_none() && feedback.is_none())
                                .require("set hit and feedback on the named projectile")?,
                        }
                    }
                    event.validate_for(&self.execution)
                };
                let main = std::iter::once(("execution.track".to_owned(), track.as_ref(), false));
                let variants = variants
                    .iter()
                    .map(|(key, row)| (format!("execution.variants[{key}]"), row, false));
                let branches = alternates
                    .iter()
                    .map(|(key, row)| (format!("execution.alternates[{key}]"), row, true));
                for (path, row, alternate) in main.chain(variants).chain(branches) {
                    let choices = [
                        row.lucky_alternate.is_some(),
                        row.steal.is_some(),
                        row.callbacks.landing.is_some(),
                    ]
                    .into_iter()
                    .filter(|enabled| *enabled)
                    .count();
                    (!alternate || choices == 0).require_with(|| {
                        format!(
                            "{path}: alternate tracks cannot use lucky_alternate, steal or landing"
                        )
                    })?;
                    (choices <= 1).require_with(|| {
                        format!("{path}: lucky_alternate, steal and landing are mutually exclusive")
                    })?;
                    row.callbacks.validate(&path)?;
                    for (i, salvo) in row.shots.iter().enumerate() {
                        salvo.validate(&path, i)?;
                    }
                    if let Some(hammer) = &row.hammer {
                        use crate::battle_martial::HammerPattern;
                        let valid_count = match hammer.pattern {
                            HammerPattern::Ring { .. } => hammer.times.len() == 2,
                            HammerPattern::Volley { .. } => !hammer.times.is_empty(),
                        };
                        (valid_count && hammer.times.is_sorted()).require_with(|| {
                            format!("{path}.hammer needs ordered times and rings need exactly two")
                        })?;
                    }
                    AttackEvent::validate_track(
                        &format!("{path}.events"),
                        row.duration,
                        row.blend_timing,
                        &row.events,
                        technique_event,
                    )?;
                    if let Some(branch) = &row.steal {
                        AttackEvent::validate_track(
                            &format!("{path}.steal.success_events"),
                            branch.success_duration,
                            row.blend_timing,
                            &branch.success_events,
                            technique_event,
                        )?;
                    }
                    if let Some(choice) = row.lucky_alternate {
                        alternates
                            .contains_key(&choice.alternate)
                            .require_with(|| {
                                format!("{path} is missing lucky alternate {}", choice.alternate)
                            })?;
                    }
                    if let Some(LandingKind::Dive { airborne, .. }) =
                        row.callbacks.landing.map(|landing| landing.kind)
                    {
                        alternates.contains_key(&airborne).require_with(|| {
                            format!("{path} is missing airborne dive alternate {airborne}")
                        })?;
                    }
                }
            }
            Execution::Enemy { track } => {
                let Some(attack) = track.validated_attack()? else {
                    return Ok(());
                };
                for (index, (at, event)) in attack.events.iter().enumerate() {
                    match event {
                        EnemyEvent::Command(op) => op.validate().and_then(|_| match op {
                            Op::CameraShot(shot) => shot.validate_end(*at, attack.duration),
                            _ => Ok(()),
                        }),
                        EnemyEvent::SkillPresentation {
                            event: crate::battle_martial::Presentation::EquipSkillWeapon,
                            ..
                        } => Err(anyhow::anyhow!("equip_skill_weapon requires a party owner")),
                        _ => Ok(()),
                    }
                    .and_then(|_| track.event_skill(event))
                    .with_context(|| format!("{ENEMY_EVENTS}[{index}]"))?;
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
                        (at <= action.duration).require_with(|| format!("execution.pose_sequence[{index}] starts at tick {at} after the final tick {}", action.duration))?;
                    }
                    self.validate_pose(&step.pose)?;
                }
            }
        }
        Ok(())
    }
    fn validate_links(&self, _: &Key, library: &crate::library::Library) -> Result<()> {
        if let Execution::Cast { release } = &self.execution
            && let Release::Scene { scene } = release.as_ref()
        {
            let definition = library.entry(scene)?;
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
                        format!(r#"{ENEMY_EVENTS}[{index}][1]["release_spell"]["technique"]"#),
                        crate::arte::document::require_enemy_spell(library, technique),
                    )?;
                }
            }
        }
        Ok(())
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
            visited
                .insert(key)
                .require_with(|| format!("cyclic projectile rebound {key}"))?;
            chain.push((key, projectile));
            next = projectile.bindings.rebound.as_ref();
        }
        Ok(chain)
    }
}
resource_paths!(Projectile as ProjectileKey; "projectile", "battle/projectiles");
impl Definition {
    fn validate_pose(&self, pose: &ActionPose<String>) -> Result<()> {
        self.motions
            .contains_key(&pose.clip)
            .require_with(|| format!("undeclared action motion {}", pose.clip))?;
        (pose.start.is_finite()
            && pose.start >= 0.
            && pose
                .end
                .is_none_or(|end| end.is_finite() && end >= pose.start)
            && valid_animation_rate(pose.rate)
            && pose.rate > 0.)
            .require("invalid action pose")
    }

    /// Warm-up covers every selectable track. Live battles bind native player
    /// cues during preparation, after profile selection.
    pub fn warm_cues(&self, sounds: &mut BTreeSet<Sound>) {
        match &self.execution {
            Execution::Normal { track } => {
                sounds.extend(track.events.iter().flat_map(|(_, e)| e.sounds()))
            }
            Execution::Opener { track } => {
                sounds.extend(track.events.iter().flat_map(|(_, e)| e.sounds()))
            }
            Execution::Technique {
                track,
                variants,
                alternates,
                ..
            } => sounds.extend(
                std::iter::once(track.as_ref())
                    .chain(variants.values())
                    .chain(alternates.values())
                    .flat_map(TechniqueTrack::sounds),
            ),
            Execution::Cast { release } => {
                if let Release::Resident { spell } = release.as_ref() {
                    sounds.extend(spell.sound);
                    sounds.extend(
                        spell
                            .hits
                            .iter()
                            .filter_map(|hit| hit.sound.map(Sound::Cue)),
                    );
                }
            }
            _ => {}
        }
    }

    pub fn enemy(&self) -> Option<&EnemyExecution> {
        match &self.execution {
            Execution::Enemy { track } => Some(track),
            _ => None,
        }
    }
}

/// A spell release and a physical finisher can refer to the same arte
/// without sharing their choreography or portrait. A form can override its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ArteScene {
    Skill(u16),
    Spell(u16),
    Form { arte: u16, owner: u16 },
}

impl ArteScene {
    pub fn arte(self) -> u16 {
        match self {
            Self::Skill(id) | Self::Spell(id) | Self::Form { arte: id, .. } => id,
        }
    }
}

/// Only techniques with local clips need to restrict which model slots are installed.
pub type MotionSlots = BTreeMap<Key, BTreeSet<u16>>;

/// Scope each party selection to one rig. Its actions and choreography join
/// the encounter's shared selection, while local slots and weapons stay on the rig.
#[derive(Default)]
pub struct Selection {
    pub actions: BTreeSet<Key>,
    pub scenes: BTreeMap<ArteScene, SceneKey>,
    pub weapon_models: BTreeSet<(Option<u16>, u8)>,
    pub skill_weapons: BTreeSet<u16>,
    pub local_slots: MotionSlots,
    pub cues: BTreeSet<Sound>,
}

impl Selection {
    pub fn normals(&mut self, member: &crate::battle_rules::Character) {
        for normal in member.normal_attacks.values() {
            self.actions.insert(normal.action.clone());
        }
    }

    /// Aliases can share a track while preserving their own scene and weapon.
    pub fn include<'a>(
        &mut self,
        library: &'a Library,
        arte: &ArteKey,
        profile: Option<&ProfileKey>,
    ) -> Result<&'a Key> {
        let (index, entry) = library.catalogue()?.lookup(arte)?;
        let id = u16::try_from(index)?;
        let key = &entry.action;
        let action = library.entry(key)?;
        let first = self.actions.insert(key.clone());
        match &action.execution {
            Execution::Technique { weapon_model, .. } => {
                if let Some(track) = profile.and_then(|p| action.technique_tracks(Some(p))) {
                    if first && !action.motions.is_empty() {
                        self.local_slots.insert(key.clone(), track.slots());
                    }
                    if entry.skill.is_some() && track.equips_skill_weapon() {
                        self.skill_weapons.insert(id);
                    }
                }
                if let Some(scene) = &entry.skill {
                    self.scenes.insert(ArteScene::Skill(id), scene.clone());
                    // A portrait-only scene cannot display a thrown weapon.
                    if let Some(WeaponModel::Skill(slot)) = *weapon_model
                        && library.entry(scene)?.effects.is_some()
                    {
                        self.weapon_models.insert((Some(id), slot));
                    }
                }
                if let Some(WeaponModel::Techniques(slot)) = *weapon_model {
                    self.weapon_models.insert((None, slot));
                }
            }
            Execution::Cast { release } => {
                if let Release::Scene { scene } = release.as_ref() {
                    self.scenes.insert(ArteScene::Spell(id), scene.clone());
                }
            }
            _ => {}
        }
        Ok(key)
    }

    pub(crate) fn enemy(
        &mut self,
        library: &Library,
        key: &Key,
        action: &Definition,
    ) -> Result<()> {
        if self.actions.insert(key.clone())
            && let Some(track) = action.enemy()
        {
            let dependencies = track.dependencies()?;
            self.cues.extend(dependencies.sounds);
            for spell in dependencies.spells {
                self.include(library, spell, None)?;
            }
            for key in dependencies.skills {
                let (index, arte) = library.catalogue()?.lookup(key)?;
                let scene = arte
                    .skill
                    .as_ref()
                    .with_context(|| format!("missing skill artwork for {key}"))?;
                self.scenes
                    .insert(ArteScene::Skill(index.try_into()?), scene.clone());
            }
        }
        Ok(())
    }

    pub fn resolve_scenes<T: Clone>(
        &self,
        sources: &BTreeMap<SceneKey, T>,
    ) -> Result<BTreeMap<ArteScene, T>> {
        self.scenes
            .iter()
            .map(|(&id, key)| {
                let scene = sources
                    .get(key)
                    .with_context(|| format!("missing scene {key} for {id:?}"))?;
                Ok((id, scene.clone()))
            })
            .collect()
    }
}

/// The complete named audio and effect dependencies of a selected action set.
#[derive(Debug, Default)]
pub struct Captured {
    pub sounds: BTreeSet<sound::Key>,
    pub effects: BTreeMap<EffectKey, Arc<crate::battle_effect::SourceBank>>,
}

impl Captured {
    /// Warm-up may skip a malformed action. Publish no partial dependencies
    /// until all its motions, rebound chains and newly needed banks are valid.
    pub fn add(
        &mut self,
        snapshot: &mut Snapshot,
        key: &Key,
        mut reuse: impl FnMut(&EffectKey) -> Option<Arc<crate::battle_effect::SourceBank>>,
    ) -> Result<()> {
        let library = snapshot.library().clone();
        let document = key.entry_path();
        snapshot.read(&document, crate::preparation::JSON_LIMIT)?;
        for motion in library.entry(key)?.motions.values() {
            crate::animation::capture(snapshot, &motion.file)?;
            if let Some(reference) = &motion.reference {
                crate::animation::capture(snapshot, &reference.file)?;
            }
        }
        let mut dependencies = BTreeSet::new();
        let projectiles = library.catalogue::<Projectile>()?;
        for root in library.referenced_resources::<Projectile>(&document)? {
            for (key, _) in Projectile::rebound_chain(projectiles, root)? {
                if dependencies.insert(key.entry_path()) {
                    snapshot.resource(key)?;
                }
            }
        }
        let mut sounds = BTreeSet::new();
        let mut effects = BTreeMap::new();
        for path in std::iter::once(document).chain(dependencies) {
            sounds.extend(
                library
                    .referenced_resources::<sound::Definition>(&path)?
                    .cloned(),
            );
            for key in library.referenced_resources::<Effect>(&path)? {
                snapshot.check()?;
                if self.effects.contains_key(key) || effects.contains_key(key) {
                    continue;
                }
                let bank = match reuse(key) {
                    Some(bank) => bank,
                    None => Arc::new(Effect::capture(snapshot, key)?),
                };
                effects.insert(key.clone(), bank);
            }
        }
        for key in sounds.difference(&self.sounds) {
            snapshot.resource(key)?;
        }
        snapshot.check()?;
        self.sounds.append(&mut sounds);
        self.effects.append(&mut effects);
        Ok(())
    }
}

pub fn capture(snapshot: &mut Snapshot, key: &Key) -> Result<Captured> {
    let mut captured = Captured::default();
    captured.add(snapshot, key, |_| None)?;
    Ok(captured)
}
