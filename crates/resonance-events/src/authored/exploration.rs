//! Field exploration primitives. The authored event owns sequencing and rewards;
//! these bindings validate handles and delegate to ordinary engine services.
use super::*;
use crate::TreasureReward;

const CHEST: Type = Type::Handle("game::treasure::Chest");

const KIND: Type = field_enum!(
    "game::treasure::Kind",
    TreasureKind,
    Chest,
    ReinforcedChest,
    Bag,
    CustomModel0,
    CustomModel1,
);
#[repr(i32)]
enum RewardTag {
    Item,
    Gald,
}
const REWARD: Type = Type::Enum {
    name: "game::treasure::Reward",
    variants: &[
        variant("Item", RewardTag::Item as i32, &[ITEM]),
        variant("Gald", RewardTag::Gald as i32, &[Type::I32]),
    ],
};

fn chest<'a>(host: &'a NativeHost<'_>, handle: i32) -> Result<&'a crate::TreasureChest, String> {
    host.world
        .treasures
        .get(usize::try_from(handle).map_err(|_| "invalid treasure handle")?)
        .ok_or_else(|| "treasure handle is stale".into())
}
fn animation<'a>(
    host: &'a mut NativeHost<'_>,
    id: i32,
) -> Result<&'a mut crate::Animation, String> {
    let id = host.actor_id(id)?;
    host.world
        .actors
        .get_mut(&id)
        .and_then(|a| a.animation.as_mut())
        .ok_or_else(|| "actor animation is missing".into())
}

field_api! {
    #[scalar]
    treasure::actor(CHEST) -> ACTOR => |h, a, _| {
        let id = chest(h, a[0])?.actor;
        answer(h.world.authored_actor(id)?)
    };
    #[scalar]
    treasure::kind(CHEST) -> KIND => |h, a, _| answer(chest(h, a[0])?.kind as i32);
    #[values]
    treasure::reward(CHEST) -> REWARD => |h, a, _| {
        Ok(NativeResult::TypedValues(
            match &chest(h, a[0].as_scalar()?)?.reward {
                TreasureReward::Item(item) => vec![
                    NativeValue::Scalar(RewardTag::Item as i32),
                    ResourceLibrary::asset(item),
                ],
                TreasureReward::Gald(amount) => vec![
                    NativeValue::Scalar(RewardTag::Gald as i32),
                    NativeValue::Scalar(i32::from(*amount)),
                ],
            },
        ))
    };
    #[scalar]
    treasure::mark_opened(CHEST) => |h, a, _| {
        let flag = chest(h, a[0])?.flag.clone();
        flag.open(&mut h.world.party.as_mut().ok_or("party is missing")?.travel);
        Ok(NativeResult::Continue(None))
    };
    #[scalar]
    actors::animate(ACTOR, Type::F32, Bool) => |h, a, _| {
        let tick = h.world.tick;
        let clip = animation(h, a[0])?;
        clip.seek(
            if a[2] != 0 {
                clip.duration_ticks as f32
            } else {
                0.
            },
            tick,
        );
        clip.rate = f32::from_bits(a[1] as u32);
        Ok(NativeResult::Continue(None))
    };
    #[scalar]
    actors::animation_finished(ACTOR) -> Bool => |h, a, _| {
        let tick = h.world.tick;
        let clip = animation(h, a[0])?;
        let done = if clip.repeat {
            false
        } else if clip.rate < 0. {
            clip.elapsed(tick, 0) <= 0.
        } else {
            clip.elapsed(tick, 0) >= clip.duration_ticks as f32
        };
        answer(done)
    };
    #[scalar]
    actors::stop_animation(ACTOR) => |h, a, _| {
        let tick = h.world.tick;
        let clip = animation(h, a[0])?;
        let frame = clip.sample(tick, 0, clip.duration_ticks as f32);
        clip.seek(frame, tick);
        clip.rate = 0.;
        Ok(NativeResult::Continue(None))
    };
    #[scalar]
    party::give_gald(I32) -> Bool => |h, a, _| {
        if a[0] < 0 {
            return Err("negative gald reward".into());
        }
        let party = h.world.party.as_mut().ok_or("party is missing")?;
        let received = party.gald < 99_999_999;
        if received {
            party.add_gald(a[0]);
        }
        answer(received)
    };
    #[values, suspends]
    field::instant_notice(Type::Message) => |h, a, _| h.notice(a, crate::dialogue::flags::INSTANT);
}
