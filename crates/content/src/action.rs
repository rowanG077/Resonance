//! Editable actions. Model-slot tracks and local-motion timelines share one namespace.
use crate::{
    battle_action::ActionPose,
    battle_martial::PoseStep,
    resources::{Key as ResourceKey, Resource},
    sound,
};
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub type Key = ResourceKey<Definition>;
pub type EffectKey = ResourceKey<Effect>;
pub type ProjectileKey = ResourceKey<Projectile>;
pub type Hit = crate::battle_action::ActionHit<EffectRef, sound::Key>;
pub type Event = crate::battle_normal::Event<
    Hit,
    EffectRef,
    sound::Key,
    sound::Key,
    ProjectileKey,
    Feedback,
    String,
>;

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
    /// The caster supplies the pose, chant, and voice.
    Cast {
        release: Box<Release>,
    },
    /// A complete model-slot track, with an optional replacement per character.
    Technique {
        track: Box<crate::battle_martial::Attack>,
        #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
        variants: BTreeMap<crate::characters::Key, crate::battle_martial::Attack>,
        #[asset_schema(as = "BTreeMap<u8, crate::battle_martial::Attack>")]
        #[serde(
            default,
            skip_serializing_if = "BTreeMap::is_empty",
            deserialize_with = "crate::battle_martial::read_slots"
        )]
        alternates: BTreeMap<u8, crate::battle_martial::Attack>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        weapon_model: Option<u8>,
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
    Spell(Spell),
}

#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Release {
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
    pub benefits: Vec<(u16, Benefit)>,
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
#[derive(Debug, Clone, Copy, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Benefit {
    Hp { percent: u8 },
    Tp { amount: u16 },
    Haste { percent: u8, updates: u16 },
    CureAll,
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
fn validate_track(duration: u16, events: &[(u16, crate::battle_normal::Event)]) -> Result<()> {
    ensure!(
        duration > 0 && events.windows(2).all(|p| p[0].0 <= p[1].0),
        "invalid action timeline"
    );
    for (_, event) in events {
        if let crate::battle_normal::Event::WeightedVoice(choice) = event {
            choice.validate()?;
        }
    }
    Ok(())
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
        ensure!(
            self.motions.is_empty()
                || matches!(self.execution, Execution::Martial(_) | Execution::Spell(_)),
            "model-slot tracks cannot use local motions"
        );
        let pose = |pose: &ActionPose<String>| -> Result<()> {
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
                    && pose.rate.is_finite()
                    && pose.rate > 0.,
                "invalid action pose"
            );
            Ok(())
        };
        match &self.execution {
            Execution::Cast { release } => match release.as_ref() {
                Release::Scene { .. } => {}
                Release::Resident { spell } => spell.validate()?,
                Release::Support { spell } => {
                    ensure!(
                        spell.duration > 0 && spell.at <= spell.duration,
                        "invalid support spell timeline"
                    );
                    if let crate::battle_projectile::SupportBenefit::Charge {
                        speed, apex, ..
                    } = spell.benefit
                    {
                        ensure!(
                            spell.at == 0 && apex.is_finite() && speed.is_finite() && speed > 0.,
                            "invalid transfer spell trajectory or release time"
                        );
                    }
                }
            },
            Execution::Unavailable => {}
            Execution::Normal { track } => validate_track(track.duration, &track.events)?,
            Execution::Opener { track } => validate_track(track.duration, &track.events)?,
            Execution::Technique {
                track,
                variants,
                alternates,
                ..
            } => {
                use crate::battle_martial::{HammerPattern, LandingKind};
                for row in std::iter::once(track.as_ref())
                    .chain(variants.values())
                    .chain(alternates.values())
                {
                    validate_track(row.duration, &row.events)?;
                    if let Some(HammerPattern::Single {
                        ice,
                        toss,
                        toss_luck_divisor,
                    }) = row.hammer.as_ref().map(|hammer| &hammer.pattern)
                    {
                        ensure!(
                            *toss_luck_divisor > 0
                                && alternates.contains_key(ice)
                                && alternates.contains_key(toss),
                            "invalid hammer alternates"
                        );
                    }
                    if let Some(LandingKind::Dive {
                        airborne,
                        elemental,
                        ..
                    }) = row.landing.map(|landing| landing.kind)
                    {
                        ensure!(
                            alternates.contains_key(&airborne)
                                && elemental.iter().all(|index| alternates.contains_key(index)),
                            "missing dive alternates"
                        );
                    }
                }
            }
            Execution::Enemy { track } => track.validate()?,
            Execution::Martial(action) => {
                ensure!(
                    action.duration > 0 && action.events.windows(2).all(|p| p[0].0 <= p[1].0),
                    "invalid martial timeline"
                );
                for (_, event) in &action.events {
                    match event {
                        Event::Pose(value) => pose(value)?,
                        Event::WeightedVoice(choice) => choice.validate()?,
                        Event::EmitProjectile { .. } => anyhow::bail!(
                            "martial actions require named projectiles instead of native projectile callbacks"
                        ),
                        _ => {}
                    }
                }
                for step in &action.pose_sequence {
                    pose(&step.pose)?;
                }
            }
            Execution::Spell(spell) => {
                ensure!(
                    spell.duration > 0
                        && spell.cast_ticks <= i16::MAX as u16
                        && spell.chant.windows(2).all(|p| p[0].0 <= p[1].0)
                        && spell.chant.iter().all(|(at, _)| *at <= spell.cast_ticks)
                        && spell
                            .projectiles
                            .iter()
                            .all(|shot| shot.at < spell.duration)
                        && spell.effects.iter().all(|(at, _)| *at < spell.duration)
                        && spell.benefits.iter().all(|(at, _)| *at < spell.duration)
                        && spell.sounds.iter().all(|(at, _)| *at < spell.duration),
                    "invalid spell timeline"
                );
                for (_, value) in &spell.chant {
                    pose(value)?;
                }
                if let Some(value) = &spell.release_pose {
                    pose(value)?;
                }
            }
        }
        Ok(())
    }
    fn validate_links(&self, _: &Key, library: &crate::library::Library) -> Result<()> {
        for (path, key) in self.effect_sounds() {
            crate::resources::property(
                path,
                sound::require_role(library, key, sound::Role::Effect),
            )?;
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
        for (path, key) in self
            .bindings
            .hit
            .sound
            .iter()
            .map(|key| ("$[\"hit\"][\"sound\"]", key))
            .chain(
                self.bindings
                    .feedback
                    .iter()
                    .flat_map(|f| &f.sound)
                    .map(|key| ("$[\"feedback\"][\"sound\"]", key)),
            )
        {
            crate::resources::property(
                path,
                sound::require_role(library, key, sound::Role::Effect),
            )?;
        }
        Ok(())
    }
}
impl Definition {
    pub fn enemy(&self) -> Option<&crate::battle_action::EnemyExecution> {
        match &self.execution {
            Execution::Enemy { track } => Some(track),
            _ => None,
        }
    }

    fn effect_sounds(&self) -> Vec<(String, &sound::Key)> {
        let mut result = Vec::new();
        if let Execution::Martial(action) = &self.execution {
            for (index, (_, event)) in action.events.iter().enumerate() {
                if let Event::Sound { cue: key, .. } = event {
                    result.push((
                        format!("$[\"execution\"][\"events\"][{index}][1][\"sound\"][\"cue\"]"),
                        key,
                    ));
                }
                if let Event::Projectile {
                    feedback: Some(feedback),
                    ..
                } = event
                    && let Some(key) = &feedback.sound
                {
                    result.push((
                            format!(
                                "$[\"execution\"][\"events\"][{index}][1][\"projectile\"][\"feedback\"][\"sound\"]"
                            ),
                            key,
                        ));
                }
                let (hit, tag) = match event {
                    Event::Contact(contact) => (Some(&contact.hit), "contact"),
                    Event::Projectile { hit, .. } => (hit.as_ref(), "projectile"),
                    Event::Throw { hit, .. } => (Some(hit), "throw"),
                    _ => (None, ""),
                };
                if let Some(key) = hit.and_then(|hit| hit.sound.as_ref()) {
                    result.push((
                        format!("$[\"execution\"][\"events\"][{index}][1][\"{tag}\"][\"hit\"][\"sound\"]"),
                        key,
                    ));
                }
            }
        } else if let Execution::Spell(spell) = &self.execution {
            for (index, (_, key)) in spell.sounds.iter().enumerate() {
                result.push((format!("$[\"execution\"][\"sounds\"][{index}][1]"), key));
            }
        }
        result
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
    has_bank: impl Fn(&EffectKey) -> bool,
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
