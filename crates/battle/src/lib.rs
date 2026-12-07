/// Maximum active party size.
pub const PARTY_CAPACITY: usize = 4;

// Keep battle entry values with the fields they initialize. Required inputs
// are constructor parameters, never placeholders in an invalid Default battle.
// The constructor block binds any values shared by several field expressions.
macro_rules! state_record {
    (
        $(#[$attr:meta])* $vis:vis struct $name:ident {
            fn default() -> Self { $($setup:tt)* }
            $($fields:tt)*
        }
    ) => {
        state_record! {
            $(#[$attr])* $vis struct $name {
                fn default_state() -> Self { $($setup)* }
                $($fields)*
            }
        }
        impl Default for $name {
            fn default() -> Self { Self::default_state() }
        }
    };
    (
        $(#[$attr:meta])* $vis:vis struct $name:ident {
            $(#[$doc:meta])* $ctor_vis:vis fn $ctor:ident($($params:tt)*) -> $out:ident $(<$ty:ty>)? {
                $($setup:tt)*
            }
            $(
                $(#[doc = $note:literal])* $(#[cfg($cfg:meta)])?
                $fv:vis $field:ident: $ft:ty $(= $value:expr)?,
            )*
        }
    ) => {
        $(#[$attr])* $vis struct $name {
            $($(#[doc = $note])* $(#[cfg($cfg)])? $fv $field: $ft,)*
        }
        impl $name {
            $(#[$doc])* $ctor_vis fn $ctor($($params)*) -> $out $(<$ty>)? {
                $($setup)*
                let state = Self {
                    $($(#[cfg($cfg)])? $field: state_record!(@value $($value)?),)*
                };
                state_record!(@return $out state)
            }
        }
    };
    (@value) => { Default::default() };
    (@value $value:expr) => { $value };
    (@return Result $state:ident) => { Ok($state) };
    (@return Self $state:ident) => { $state };
}

// Each trait declares the equipped or compound EX effects that enable it.
// Equipment-specific values are supplied by the actor's loadout.
macro_rules! ex_traits {
    ($(#[$meta:meta])* pub struct $name:ident {
        $($(#[doc = $note:literal])* pub $field:ident: $ty:ty $(= $first:ident $(| $other:ident)*)?,)*
    }) => {
        state_record! {
            $(#[$meta])*
            #[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
            pub struct $name {
                pub fn from_skills(has: impl Fn(resonance_content::menu_data::ExEffect) -> bool) -> Self {
                    use resonance_content::menu_data::ex_effect as ex;
                }
                $($(#[doc = $note])* pub $field: $ty $(= has(ex::$first) $(|| has(ex::$other))*)?,)*
            }
        }
    };
}

mod action_scene;
mod finisher;
pub use finisher::{MartialFinisher, MartialTrigger};
mod difficulty;
pub use difficulty::Difficulty;
mod action_rate;
mod actor_common;
pub use action_rate::ActionRate;
mod secondary_wind;
pub use secondary_wind::SecondaryWind;
mod seals;
pub use seals::SealDefinition;
mod common_recovery;
pub use common_recovery::{CommonRecoveryState, CommonRecoveryTraits};
mod camera;
mod capture;
mod casting;
mod spell_charge;
pub use spell_charge::SpellChargeDefinition;
pub mod conditions;
mod contact;
#[cfg(feature = "test-support")]
pub mod contact_observation;
mod contact_recovery;
pub use contact_recovery::ContactRecovery;
mod contact_ex;
pub use contact_ex::ContactEx;
mod approach;
mod control;
mod ground_control;
mod mobility;
mod player_control;
pub use approach::ApproachParameters;
mod companion;
pub use companion::{CompanionDefinition, PolicyLimits, StrategyRefresh};
mod damage;
mod death;
mod drains;
mod lethal_rescue;
pub use lethal_rescue::{LethalRescueTraits, RescueEquipment, RescueKind};
mod decision;
mod defense_system;
mod hosted;
pub use hosted::HostedParticipant;
mod distance;
mod effect;
mod enemy_decision;
mod enemy_policy;
mod enemy_transformation;
pub use enemy_policy::{EnemyBehavior, EnemyWeapons};
mod enemy_conversation;
mod enemy_presentation;
pub use enemy_conversation::{EnemyConversation, EnemyConversationLine};
pub use enemy_presentation::{EnemyPresentation, EnemyPresentationFrame};
mod escape;
pub use escape::{EscapeActorDefinition, EscapeDefinition, EscapeFrame, MAX_ESCAPE_GAUGE};
mod action_selection;
mod aerial_spell;
mod geometry;
mod guard;
pub mod item;
mod kill_recovery;
mod knockdown;
pub mod learning;
mod ledger;
mod technical_smash;
pub use action_selection::{ComboTraits, InputIntent};
pub use technical_smash::TechnicalSmash;
mod technique_command;
mod technique_uses;
pub use technique_command::{
    ArteFamily, PreparedTechnique, RegalArteFamily, TechniqueCapabilities, TechniqueId,
    TechniqueTarget,
};
mod attack;
mod body_push;
mod melee;
mod model;
pub use attack::{
    AttackEntry, AttackEvent, AttackOrigin, AttackPose, EntryCondition, HammerProjectile,
    HammerRing, PreparedAttack, ProjectileScatter, ProjectileShot, StealDefinition,
};
mod movement;
mod outcome;
mod overlimit;
pub use overlimit::OverLimit;
mod particle;
#[cfg(feature = "test-support")]
pub use particle::observed::FixtureParticle;
mod petrify;
mod prepare;
mod projectile;
mod release;
pub use release::{
    PreparedSpell, RecoveryBenefit, RecoveryEffectPlacement, RecoveryTargets, SpellCamera,
    SpellCutin, SpellEffect, SpellEffectPath, SpellEffectPlacement, SpellLaunch, SpellLift,
    SpellOrigin, SpellPolicy, SpellProjectile, SpellRecovery, SpellStartup, StageTint,
};
mod action;
#[cfg(any(test, feature = "test-support"))]
pub mod random_inputs;
mod reaction;
mod recoil;
mod state;
pub use state::ActorSet;
mod steering;
mod stun;
mod summon_entry;
pub use summon_entry::{SummonEntryDefinition, SummonFrame};
mod summon;
pub use summon::{
    PreparedSummon, SummonBlessing, SummonContact, SummonEffect, SummonHeading, SummonOrigin,
    SummonPoint,
};
mod target;
mod taunt;
mod unison;
pub use unison::{
    UnisonArte, UnisonArteEdit, UnisonCombination, UnisonCombinationFrame, UnisonCompletion,
    UnisonDefinition, UnisonFeedback, UnisonFrame, UnisonInput, UnisonMember, UnisonPhase,
    UnisonPlacement, UnisonRecipe, UnisonRecipeId, UnisonRole,
};
mod tp;
pub use taunt::MAX_UNISON_GAUGE;
mod control_ex;
pub use control_ex::{ChargeLevel, ControlExState, ControlExTraits};
mod voice;
mod weapon_flight;

pub use camera::{CameraDefinition, CameraPose, VERTICAL_FOV_DEGREES};
pub use casting::{
    CastPhase, CastReleasePose, CastReplacement, CastReplacementTrigger, CastingDefinition,
    CastingState, CastingThreat, CastingTraits,
};
use control::project_screen_x;
pub use control::{
    ButtonInput, ControlDefinition, ControlInput, ControlMotions, ControllerPort, Locomotion,
    NormalAttack, NormalContinuation, NormalControl, direction_from_heading,
};
pub use damage::{
    Affinity, AttackElements, CombatAdjustments, CombatStats, DamageKind, DamageTraits, Element,
    HitCondition, HitElement, HitResult, HitRule, Power,
};
pub use death::ActorAvailability;
pub use decision::DecisionDefinition;
pub use defense_system::{DefenseArm, DefenseParts, DefenseSystemDefinition};
#[cfg(feature = "test-support")]
pub use enemy_decision::FixtureEnemyChainInput;
pub use enemy_decision::{
    EnemyChoice, EnemyChoiceId, EnemyDecisionDefinition, EnemyId, EnemyRequirements,
};
pub use geometry::{Body, Collider, HitShape};
pub use guard::{Activity, Control, Guard, GuardKind, GuardResult};
pub use knockdown::{HitProtection, Protection, ProtectionMode, Stagger};
pub use ledger::{Ledger, TitleMilestone};
pub use melee::{MeleeAnchor, MeleeDefinition, MeleeVolume};
pub use model::{
    ActorShadowFrame, BodySphere, CommonPose, DefeatAppearance, EffectModelAttachment,
    EffectModelDefinition, EffectModelFrame, EffectModelParent, GroundedHost, ModelDefinition,
    ModelFrame, ModelMaterial, ModelRequest, ModelSample, ModelSampler, Models, MotionBinding,
    MotionClock, Playback, Pose, PreparedEffectModel, ReactionMotions, ShadowDefinition,
    WeaponAttachment, WeaponDefinition, WeaponFrame, WeaponLayerDefinition, WeaponPlayback,
    WeaponSlot, WeaponTextureAnimation, WeaponTextureFrame,
};
#[cfg(feature = "test-support")]
pub use movement::FixtureMotion;
pub use movement::{Floor, Hover, Movement};
pub use outcome::{BattlePhase, DepartureReason, TransitionFrame, TransitionKind, TransitionWipe};
pub use particle::{
    ParticleDefinition, ParticleFrame, ParticleGeometry, ParticleId, ParticleOriginAttachment,
    ParticleState, ParticleTemplate,
};
pub use prepare::{
    ActionDefinition, ActionDefinitions, ActionExecution, ActionKey, ActorSetup, PeriodicSpell,
    PreparedBattle, ResourceId, Sound,
};
pub use projectile::{
    EffectAppearance, ProjectileBoneDirection, ProjectileContact, ProjectileContactFeedback,
    ProjectileDefinition, ProjectileDeparture, ProjectileEffects, ProjectileFrame, ProjectileId,
    ProjectileMotion, ProjectileOrigin, ProjectileResponse, ProjectileShadow,
    ProjectileShadowFrame, ProjectileSteering, ProjectileVelocityReset,
};
pub use reaction::{Armor, ContactTraits, Reaction, RecoilDirection};
pub use recoil::{Recoil, RecoilKind, RecoilProfile, RecoilRule, VerticalRecoil};
pub use state::*;
pub use steering::{ArenaContact, RecoveryReturnDefinition, Steering};
pub use stun::Stun;
pub use target::{TargetActor, TargetPolicy, select_target};
pub use voice::{VoicePriority, VoiceTiming};
pub use weapon_flight::WeaponFlightDefinition;

#[cfg(test)]
mod tests;

#[cfg(feature = "test-support")]
pub use effect::FixtureEffectBirth;
pub use effect::{
    AmbientEffect, EffectBank, EffectDefinition, EffectFollow, EffectLibrary, EffectRequest,
    Effects, HeadAnchor, PassiveEffect,
};

pub use weapon_flight::WeaponFlightFrame;
