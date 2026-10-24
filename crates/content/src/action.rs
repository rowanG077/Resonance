//! Real action owners. Native recipes are explicit adapters; authored timelines use keys.
use crate::{
    battle_action::ActionPose,
    battle_martial::PoseStep,
    resources::{Key as ResourceKey, Resource},
    sound,
};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub type Key = ResourceKey<Definition>;
pub type EffectKey = ResourceKey<Effect>;
pub type ProjectileKey = ResourceKey<Projectile>;
pub type Hit = crate::battle_action::ActionHit<EffectKey, sound::Key>;
pub type Event = crate::battle_normal::Event<
    Hit,
    EffectKey,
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
    pub file: String,
    #[serde(default)]
    pub joints: crate::JointMap,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reference: Option<MotionReference>,
}
#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(deny_unknown_fields)]
pub struct MotionReference {
    pub file: String,
    pub frame: f32,
}
#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Execution {
    NativeRecipe {
        original_arte: u16,
    },
    /// Select an original directional recipe only at the explicit native adapter.
    NativeNormal {
        original_character: crate::overworld::PartyCharacter,
        role: crate::battle_normal::document::Role,
    },
    NativeEnemy {
        original_enemy: u16,
        attack: String,
    },
    NativeUnisonOpener {
        original_character: crate::overworld::PartyCharacter,
    },
    Martial(Martial),
    Spell(Spell),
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
    pub effect: EffectKey,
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
    pub effects: Vec<(u16, EffectKey)>,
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

#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
#[serde(transparent)]
pub struct Effect(pub crate::battle_effect::document::Definition);
pub type Projectile = crate::battle_projectile::Projectile<ProjectileBindings>;

#[derive(Debug, Clone, Serialize, Deserialize, symphonia_script::AssetSchema)]
pub struct ProjectileBindings {
    #[serde(default)]
    pub offset: [f32; 3],
    pub hit: Hit,
    #[serde(default)]
    pub birth: Option<EffectKey>,
    #[serde(default)]
    pub ground: Option<EffectKey>,
    #[serde(default)]
    pub trail: Option<(EffectKey, u32)>,
    #[serde(default)]
    pub feedback: Option<Feedback>,
    #[serde(default)]
    pub rebound: Option<ProjectileKey>,
}
impl Resource for Definition {
    const FAMILY: &'static str = "action";
    const ROOT: &'static str = "battle/artes";
    const ENTRY: &'static str = "action.jsonc";
    fn validate(&self) -> Result<()> {
        for (name, motion) in &self.motions {
            ensure!(!name.is_empty(), "empty local motion name");
            crate::library::validate_path(&motion.file)?;
            if let Some(reference) = &motion.reference {
                crate::library::validate_path(&reference.file)?;
                ensure!(
                    reference.frame.is_finite() && reference.frame >= 0.,
                    "invalid motion reference frame"
                );
            }
        }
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
            Execution::NativeRecipe { original_arte } => ensure!(
                *original_arte > 0 && self.motions.is_empty(),
                "invalid native action recipe"
            ),
            Execution::NativeNormal { .. } | Execution::NativeUnisonOpener { .. } => ensure!(
                self.motions.is_empty(),
                "native normal has authored motions"
            ),
            Execution::NativeEnemy { attack, .. } => ensure!(
                !attack.is_empty() && self.motions.is_empty(),
                "invalid native enemy recipe"
            ),
            Execution::Martial(action) => {
                ensure!(
                    action.duration > 0 && action.events.windows(2).all(|p| p[0].0 <= p[1].0),
                    "invalid martial timeline"
                );
                for (_, event) in &action.events {
                    if let Event::Pose(value) = event {
                        pose(value)?;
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
                for (_, benefit) in &spell.benefits {
                    ensure!(
                        match benefit {
                            Benefit::Hp { percent } => *percent > 0 && *percent <= 100,
                            Benefit::Tp { amount } => *amount > 0,
                            Benefit::Haste { percent, updates } => *percent <= 100 && *updates > 0,
                            Benefit::CureAll => true,
                        },
                        "invalid spell benefit"
                    );
                }
            }
        }
        Ok(())
    }
    fn validate_links(&self, _: &Key, library: &crate::library::Library) -> Result<()> {
        match &self.execution {
            Execution::NativeNormal {
                original_character,
                role,
            } => {
                let rows = library.document::<crate::battle_rules::NativeNormals>(
                    crate::battle_rules::NORMAL_ATTACKS,
                )?;
                ensure!(
                    rows.get(original_character)
                        .is_some_and(|row| row.contains_key(role)),
                    "native normal recipe has no declared input for {original_character:?}/{role:?}"
                );
            }
            Execution::NativeUnisonOpener { original_character } => {
                ensure!(
                    library
                        .document::<crate::battle_rules::NativeOpeners>(
                            crate::battle_rules::UNISON_OPENERS
                        )?
                        .contains_key(original_character),
                    "native Unison opener has no declared input for {original_character:?}"
                );
            }
            _ => {}
        }
        for (path, key) in self.effect_sounds() {
            crate::resources::property(
                path,
                sound::require_role(library, key, sound::Role::Effect),
            )?;
        }
        Ok(())
    }
}
impl Resource for Effect {
    const FAMILY: &'static str = "battle_effect";
    const ROOT: &'static str = "battle/effects";
    const ENTRY: &'static str = "effect.jsonc";
    fn validate(&self) -> Result<()> {
        ensure!(!self.0.programs.is_empty(), "effect has no root program");
        ensure!(
            self.0.programs.iter().flatten().all(|event| !matches!(
                event.operation,
                crate::battle_effect::EffectOperation::Sound { .. }
                    | crate::battle_effect::EffectOperation::Unsupported { .. }
            )),
            "named effects use action Sound events; native sound selectors and unsupported operations are not authored effects"
        );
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
    fn effect_sounds(&self) -> Vec<(String, &sound::Key)> {
        let mut result = Vec::new();
        if let Execution::Martial(action) = &self.execution {
            for (index, (_, event)) in action.events.iter().enumerate() {
                if let Event::Sound(key) = event {
                    result.push((
                        format!("$[\"execution\"][\"events\"][{index}][1][\"sound\"]"),
                        key,
                    ));
                }
                if let Event::Projectile {
                    feedback: Some(feedback),
                    ..
                } = event
                {
                    if let Some(key) = &feedback.sound {
                        result.push((
                            format!(
                                "$[\"execution\"][\"events\"][{index}][1][\"projectile\"][\"feedback\"][\"sound\"]"
                            ),
                            key,
                        ));
                    }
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
    pub native_enemy: Option<std::sync::Arc<crate::battle_action::EnemyExecution>>,
}

pub fn capture(
    snapshot: &mut crate::library::Snapshot,
    key: &Key,
    cancelled: &impl Fn() -> bool,
) -> Result<Captured> {
    let action: Definition = snapshot.capture_resource(key)?;
    for motion in action.motions.values() {
        snapshot.read(&motion.file, crate::preparation::ASSET_LIMIT)?;
        if let Some(reference) = &motion.reference {
            snapshot.read(&reference.file, crate::preparation::ASSET_LIMIT)?;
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
    let native_enemy = if let Execution::NativeEnemy {
        original_enemy,
        attack,
    } = &action.execution
    {
        use crate::battle_enemy::document::{NATIVE_ACTIONS, NativeActions};
        let native = snapshot
            .document::<crate::resources::NativeBindings<NativeActions>>(NATIVE_ACTIONS)?
            .target(u32::from(*original_enemy))?
            .clone();
        Some(
            snapshot
                .resource(&native)?
                .0
                .get(attack)
                .with_context(|| {
                    format!("missing native enemy execution {original_enemy}/{attack}")
                })?
                .clone(),
        )
    } else {
        None
    };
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
        snapshot.resource(&key)?;
        let bank = crate::battle_effect::document::capture(
            snapshot,
            &key.entry_path(),
            &crate::diagnostics::Diagnostics::new(true),
            cancelled,
        )?;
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
        native_enemy,
    })
}
