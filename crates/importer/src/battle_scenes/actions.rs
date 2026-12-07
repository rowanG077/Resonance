//! The small native participant tracks used by the thrust combination scenes.
use crate::{
    battle_martial::CommandSet,
    battle_party_native::{ContactKind, MotionTrack, Streams, TrackClock, startup_effect},
    prelude::*,
};
#[cfg(test)]
use resonance_content::battle_action::Command as Op;
use resonance_content::{
    battle_martial::gameplay_tick,
    battle_normal::Event,
    battle_scene::{SceneAction, UnisonTrack},
};

fn variant(row: &[u8; 28], streams: &Streams<'_>) -> Result<UnisonTrack> {
    let MotionTrack {
        mut events,
        holds,
        finish_pose,
        ..
    } = streams.track(
        row,
        TrackClock::Combination,
        Some(CommandSet::Participant),
        |source| {
            Ok(Event::Contact(
                streams.rules.contact(source, ContactKind::Participant)?,
            ))
        },
    )?;
    events.sort_by_key(|(at, _)| *at);
    let duration = gameplay_tick(half(row, 0)?, 0, &holds)?
        .checked_sub(1)
        .context("empty combination duration")?;
    Ok(UnisonTrack {
        duration,
        recovery: half(row, 2)?,
        effect: startup_effect(row)?,
        events,
        finish_pose,
        ..Default::default()
    })
}

pub(super) fn read(bytes: &[u8]) -> Result<BTreeMap<u8, SceneAction>> {
    let streams = Streams::read(bytes, false)?;
    let mut actions = BTreeMap::new();
    for (index, row) in streams.variants.iter().enumerate() {
        ensure!(
            word(row, 12)? == 0,
            "participant hit-rule base is not prepared"
        );
        if half(row, 0)? != 0 {
            let action = match variant(row, &streams) {
                Ok(attack) => SceneAction::Prepared(Box::new(attack)),
                Err(error) => SceneAction::Unsupported {
                    reason: format!("{error:#}"),
                },
            };
            actions.insert(index as u8, action);
        }
    }
    ensure!(!actions.is_empty(), "combination has no actions");
    Ok(actions)
}

#[cfg(test)]
mod tests {
    use super::*;
    use resonance_content::battle_voice::Sound;
    #[test]
    fn expanded_voice_command_keeps_bank_identity_after_shared_track_compile() -> Result<()> {
        let mut bytes = native_row!(270;
            // Variant directory and hit rule.
            0 => 128u32, 4 => 156u32, 8 => 220u32, 12 => 256u32, 16 => 30u16, 24 => 1u32,
            128 => 0x20u16, 130 => 10u8, 141 => 1u8, 142 => 100u16,
            // One center contact, then the opening pose blend.
            158 => 2u8, 159 => 1u8, 160 => 255u8, 164 => 10f32,
            168 => 10f32, 176 => 1u8, 188 => u16::MAX,
            223 => 8u8, 226 => 8u8, 227 => 255u8, 228 => 1f32,
            // Rate changes apply on the next sample after the opening blend.
            232 => 14u16, 234 => 254u8, 240 => 0.5f32, 244 => -2i16,
            258 => 27u16, 260 => 2u32, 264 => 0x0a0001u32, 268 => u16::MAX,
        );
        let actions = read(&bytes)?;
        let action = actions[&0].prepared()?;
        assert_eq!(action.effect, Some(1));
        std::assert_matches!(action.events.as_slice(), [
            (0, Event::Pose(_)), (0, Event::Voice(Some(Sound::Stream(0x8901)))),
            (8, Event::Contact(contact)), (23, Event::Command(Op::AnimationRate(0.5))),
        ] if contact.radius == 10.);
        native_row!(mut bytes; 24 => u32::MAX);
        assert_eq!(read(&bytes)?[&0].prepared()?.effect, None);
        Ok(())
    }
}
