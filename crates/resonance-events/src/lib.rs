//! General native-function shims and event scheduling for SymphoniaScript.
//! No Bevy, title sequence, disc format, or GameCube address-space dependency.
#[cfg(test)]
extern crate self as resonance_events;
mod ambient;
pub mod animation;
mod attachments;
pub mod authored;
mod autonomy;
#[cfg(test)]
#[path = "../tests/common/bytecode.rs"]
mod bytecode;
mod emitter;
pub mod emote;
mod enemy_source;
mod environment;
#[cfg(test)]
#[path = "../../game/tests/common/menu_party.rs"]
mod menu_fixture;
pub use ambient::AmbientSound;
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
pub use resources::{
    AnimationClip, AttachmentPose, MemoryCircleText, ModelAttachments, ModelResource, ParticleKind,
    ResourceAction, ResourceKind, ResourceLibrary, ResourceRequest,
};
pub use scheduler::EventRuntime;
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
pub use persistent::{PersistentState, SavedAssetCell, SavedProgress, script_global};

/// Script operand meaning “the currently controlled party member”.
pub const CONTROLLED_ACTOR: i32 = symphonia_constants::ActorSelector::Controlled.raw();
mod field_party;
