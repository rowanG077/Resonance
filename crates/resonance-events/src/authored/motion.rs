//! Live field actors. Poll movement from authored tasks so each update checks
//! the handle again before touching an actor that might have been replaced.
use super::*;
use symphonia_constants::{ActorProperty, AnimationFlag, AnimationSlot, AnimationSource};

const PROPERTY: Type = field_enum!(
    "game::actors::Property",
    ActorProperty,
    PositionX,
    PositionY,
    PositionZ,
    ScaleX,
    ScaleY,
    ScaleZ,
    TiltX,
    TiltY,
    Opacity,
    ShadowAlpha,
    TintRed,
    TintGreen,
    TintBlue,
    Radius,
);
const FLAG: Type = field_enum!(
    "game::actors::Flag",
    ActorProperty,
    HideModel,
    DisableShadow,
    DisableGrounding,
    DisableCollision,
    DisableInteraction,
    Unlit,
);
const GEOMETRY: Type = field_enum!(
    "game::actors::Geometry",
    GeometryQuery,
    Bearing,
    DistanceXY,
    HeightDifference,
    DistanceXYZ,
);
const FACING: Type = field_enum!(
    "game::actors::Facing",
    MovementFacing,
    FollowMovement,
    KeepHeading,
);
const CLIP: Type = field_enum!(
    "game::actors::Clip",
    AnimationSlot,
    Idle,
    Talk,
    Walk,
    Run,
    TurnRight,
    TurnLeft,
    Stagger,
    EventTalk,
    EventIdle,
    EventWalk,
    EventRun,
);
// The legacy Heart and Hidden selectors actually draw two light bulbs.
const EMOTE: Type = field_enum!(
    "game::actors::Emote",
    EmoteId,
    Ellipsis,
    Distress,
    ColorBurst,
    Steam,
    Blush,
    Exclamation,
    Question,
    Music,
    Sweat,
    SweatDrops,
    Sleep,
    Hearts,
    Surprise,
    Anger,
);

const PACE: Type = Type::Enum {
    name: "game::actors::Pace",
    variants: &[
        variant("Speed", 0, &[I32]),
        variant("Duration", 1, &[Type::Ticks]),
    ],
};

// The native movement commands use the sign bit to distinguish ticks from speed.
fn pace(args: &[NativeValue]) -> Result<NativeValue, String> {
    let value = args[1].as_scalar()?;
    match args[0].as_scalar()? {
        0 if value > 0 => Ok(value.into()),
        1 if value > 0 => Ok((value | i32::MIN).into()),
        _ => Err("movement speed or duration must be positive".into()),
    }
}

fn party_actor(host: &NativeHost<'_>, character: &NativeValue) -> Result<Option<i32>, String> {
    let owner = host.key::<resonance_content::characters::Entry>(character)?;
    host.world.party_actor(&owner)
}

field_api! {
    actors::has_character(character: CHARACTER) -> Bool => |h, a, _| {
        let present = party_actor(h, &a[0])?.is_some();
        Ok(NativeResult::Continue(Some(i32::from(present))))
    };
    actors::for_character(character: CHARACTER) -> ACTOR => |h, a, _| {
        let id = party_actor(h, &a[0])?.ok_or("character has no live party actor")?;
        Ok(NativeResult::Continue(Some(h.world.authored_actor(id)?)))
    };
    actors::exists(actor: ACTOR) -> Bool => |h, a, _| {
        let live = h.actor_id(a[0].as_scalar()?).is_ok_and(|id| !h.world.actors[&id].retiring);
        Ok(NativeResult::Continue(Some(i32::from(live))))
    };

    actors::get(actor: ACTOR, property: PROPERTY) -> I32 => GetActorProperty;
    actors::set(actor: ACTOR, property: PROPERTY, value: I32) -> I32 => |h, a, m| {
        use ActorProperty::*;
        match ActorProperty::try_from(a[1].as_scalar()?).map_err(|_| "unknown actor property")? {
            Opacity | ShadowAlpha | TintRed | TintGreen | TintBlue => {
                u8::try_from(a[2].as_scalar()?).map_err(|_| "actor color outside 0..255")?;
            }
            Radius if a[2].as_scalar()? < 0 => return Err("negative actor radius".into()),
            _ => {}
        }
        h.forward(NativeCall::SetActorProperty, &[ACTOR, PROPERTY, I32], a, m)
    };
    actors::flag(actor: ACTOR, flag: FLAG) -> Bool => GetActorProperty;
    actors::set_flag(actor: ACTOR, flag: FLAG, enabled: Bool) -> Bool => SetActorProperty;
    actors::measure(query: GEOMETRY, from: ACTOR, to: ACTOR) -> I32 => MeasureActorGeometry;
    actors::set_position(actor: ACTOR, x: I32, y: I32, z: I32) => SetActorPosition;
    actors::heading(actor: ACTOR) -> I32 => GetActorHeading;
    actors::turn_to(actor: ACTOR, degrees: I32) => SetActorHeading;
    actors::face(actor: ACTOR, degrees: I32) => |h, a, m| {
        let actor = h.actor_id(a[0].as_scalar()?)?;
        let immediate = symphonia_constants::HeadingOperation::SetImmediate as i32;
        h.scenario(NativeCall::SetActorOrientation, &[actor.into(), immediate.into(), a[1].clone()], m)
    };
    actors::is_moving(actor: ACTOR) -> Bool => IsActorMoving;
    actors::move_to(actor: ACTOR, x: I32, y: I32, z: I32, pace: PACE) => |h, a, m| {
        let args = [a[0].clone(), a[1].clone(), a[2].clone(), a[3].clone(), pace(&a[4..])?];
        h.forward(NativeCall::MoveActor, &[ACTOR, I32, I32, I32, I32], &args, m)
    };
    actors::move_relative(actor: ACTOR, degrees: I32, distance: I32, pace: PACE, facing: FACING) => |h, a, m| {
        let args = [a[0].clone(), a[1].clone(), a[2].clone(), pace(&a[3..])?, a[5].clone()];
        h.forward(NativeCall::MoveActorRelative, &[ACTOR, I32, I32, I32, FACING], &args, m)
    };

    actors::play_animation(actor: ACTOR, clip: CLIP, blend: Type::Ticks, repeat: Bool) => |h, a, m| {
        let actor = h.actor_id(a[0].as_scalar()?)?;
        let flags = if a[3].as_scalar()? != 0 { AnimationFlag::Default } else { AnimationFlag::Once };
        let args = [
            actor, AnimationSource::CurrentModel as i32, a[1].as_scalar()?,
            a[2].as_scalar()?, flags as i32,
        ];
        h.scenario(NativeCall::ConfigureActorAnimation, &args.map(NativeValue::Scalar), m)
    };
    actors::automatic_animation(actor: ACTOR, blend: Type::Ticks) => |h, a, m| {
        let actor = h.actor_id(a[0].as_scalar()?)?;
        let args = [
            actor, AnimationSource::Automatic as i32, AnimationSlot::Default as i32,
            a[1].as_scalar()?, AnimationFlag::Default as i32,
        ];
        h.scenario(NativeCall::ConfigureActorAnimation, &args.map(NativeValue::Scalar), m)
    };
    actors::emote(actor: ACTOR, kind: EMOTE, duration: Type::Ticks) => |h, a, m| {
        let actor = h.actor_id(a[0].as_scalar()?)?;
        // Negative emote selectors allocate independent effects, never an actor slot.
        let args = [
            *crate::emote::SCRIPT_IDS.end(), 0, 0, 0, a[1].as_scalar()?, actor, 0, a[2].as_scalar()?,
        ];
        h.scenario(NativeCall::SpawnActor, &args.map(NativeValue::Scalar), m)
    };
}
