//! General native-function shims and event scheduling for SymphoniaScript.
//! No Bevy, title sequence, disc format, or GameCube address-space dependency.

/// Scene state and service boundaries shared by event handlers.
mod prelude {
    pub(crate) use crate::{Actor, GameWorld, Operation, ResourceLibrary, ScriptResult};
    pub(crate) use anyhow::{Context as _, Result};
    pub(crate) use resonance_content::Required;
    pub(crate) use std::{
        collections::{BTreeMap, BTreeSet},
        sync::Arc,
    };
    pub(crate) use symphonia_script::{
        NativeCall,
        vm::{Memory, NativeValue},
    };
}

#[cfg(test)]
extern crate self as resonance_events;
/// Declare scene fields with their initial values. Unspecified fields use
/// their default. Without a constructor signature the type implements Default.
/// For a prediction snapshot, specify a policy for every field. Use `copy`
/// for scalar values, `clone` for detached data or immutable shared assets,
/// and `fork` for values that can share live operations.
#[macro_export]
macro_rules! scene_state {
    (@initial) => { Default::default() };
    (@initial $value:expr) => { $value };
    (@create $name:ident $body:block) => {
        impl Default for $name { fn default() -> Self $body }
    };
    (@create $name:ident $body:block $(#[$note:meta])* $vis:vis fn $ctor:ident $args:tt) => {
        impl $name { $(#[$note])* $vis fn $ctor $args -> Self $body }
    };
    (@snapshot $source:expr, $fork:ident, copy) => { $source };
    (@snapshot $source:expr, $fork:ident, clone) => { $source.clone() };
    (@snapshot $source:expr, $fork:ident, fork) => { $crate::Fork::fork(&$source, $fork) };
    ($(#[$attr:meta])* $scope:vis struct $name:ident {
        $($(#[$doc:meta])* $vis:vis $field:ident: $ty:ty $(= $value:expr)? => $policy:ident,)+
    } $($constructor:tt)*) => {
        $crate::scene_state! {
            $(#[$attr])*
            $scope struct $name {
                $($(#[$doc])* $vis $field: $ty $(= $value)?,)+
            }
            $($constructor)*
        }
        impl $crate::Fork for $name {
            fn fork(&self, _fork: &mut $crate::OperationFork) -> Self {
                Self { $($field: $crate::scene_state!(@snapshot self.$field, _fork, $policy),)+ }
            }
        }
    };
    ($(#[$attr:meta])* $scope:vis struct $name:ident {
        $($(#[$doc:meta])* $vis:vis $field:ident: $ty:ty $(= $value:expr)?,)*
    } $( $(#[$note:meta])* $access:vis fn $ctor:ident $args:tt -> Self; )?) => {
        $(#[$attr])*
        $scope struct $name {
            $($(#[$doc])* $vis $field: $ty,)*
        }
        $crate::scene_state!(@create $name {
            Self { $($field: $crate::scene_state!(@initial $($value)?),)* }
        } $($(#[$note])* $access fn $ctor $args)?);
    };
}

mod ambient;
pub mod animation;
mod attachments;
pub mod authored;
mod autonomy;
mod emitter;
pub mod emote;
mod enemy_source;
mod environment;
#[cfg(test)]
#[path = "../tests/common/scene.rs"]
pub mod scene;
pub use ambient::AmbientSound;
#[cfg(test)]
use scene::{bytecode, commands, menu_fixture, model as model_fixture};
pub mod battle;
mod battle_party;
pub use native::prepare_field_program;
pub mod battle_event;
pub use autonomy::{Activity, Autonomy, Behavior};
mod face;
pub use face::EyeBlink;
pub mod field_damage;
mod field_exit;
mod native;
mod resources;
mod scheduler;
mod trigger;
mod wait;
mod wings;
pub use wait::{EventInstanceObservation, WaitObservation};
pub use wings::{WingEcho, WingStyle, Wings};
mod world;
pub use animation::Animation;
pub use authored::FieldScripts;
pub use resources::{
    ModelKind, ModelResource, ParticleKind, ResourceKind, ResourceLibrary, ResourceRequest,
    SceneContent,
};
pub use scheduler::{EventRuntime, FieldTask};

/// Convert errors only where services cross the VM boundary. Scripts receive
/// plain diagnostics so the VM can attach its call site. Runtime callers get
/// the same message as an error they can extend with context.
pub trait ScriptResult<T> {
    fn script(self) -> Result<T, String>;
    fn runtime(self) -> anyhow::Result<T>;
}

impl<T, E: std::fmt::Display + std::fmt::Debug + Send + Sync + 'static> ScriptResult<T>
    for Result<T, E>
{
    fn script(self) -> Result<T, String> {
        self.map_err(|error| error.to_string())
    }
    fn runtime(self) -> anyhow::Result<T> {
        self.map_err(anyhow::Error::msg)
    }
}
pub use world::random as libc_random;
pub use world::{
    ACTOR_CONTACT_HEIGHT, Actor, ActorContact, ActorMotion, ActorRole, Appearance, Attachment,
    AudioCommand, BoneAdjustment, BoneScale, BoneTarget, CameraTrack, Emote, Enemy, EventRecord,
    Face, Fade, FieldModelPose, FieldModelStart, FieldTransition, FieldWeapon, GameWorld,
    MusicCommand, MusicMode, NamedAudioCommand, Overlay, OverlayKind, PlayerSize, SavePoint,
    SceneDestination, SceneDissolve, SpriteOverlay, TreasureChest, TreasureId, TreasureKind,
    TreasureReward, Trigger, TriggerShape, VoiceCompletion, VoicePlayback, WorldTarget,
    WorldTransition,
};
mod operation;
mod prediction;
pub use operation::{Operation, OperationFork, Outcome, Progress};
pub use prediction::Fork;
pub mod camera;
pub mod caption;
pub mod collision;
pub mod dialogue;
pub mod effect;
pub mod input;
pub mod model_particle;
pub mod party;
mod persistent;
pub mod projectile;
pub mod ring;
pub mod rumble;
pub use resonance_content::random::Random as GameplayRandom;
pub mod menu;
pub mod session_screen;
pub mod skit;
pub mod stride;
pub use persistent::{AssetCell, PersistentState, SavedProgress, Story, script_global};

/// Script operand meaning “the currently controlled party member”.
pub const CONTROLLED_ACTOR: i32 = symphonia_constants::ActorSelector::Controlled.raw();
mod field_party;
