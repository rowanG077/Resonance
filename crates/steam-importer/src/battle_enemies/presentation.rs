//! Authored enemy voice holds use the shared battle presentation clock.
use super::*;
use crate::battle_voices::Durations;
use resonance_content::{
    battle_enemy::{
        ConversationBranch, ConversationLine, ConversationTiming, HealthConversation, Opening,
        Presentation,
    },
    battle_profile::Profile,
    battle_voice::TimedVoice,
};
use symphonia_constants::{BattleStream, PartyCharacterId};

#[path = "entrances.rs"]
mod entrances;

pub(super) fn verify(image: &pe::Image) -> Result<()> {
    for (address, bytes) in [
        (0x401035, &[0x8b, 0x80, 0xf8, 0, 0, 0][..]),
        (0x401042, &[0x8b, 0x91, 0x10, 1, 0, 0]),
        (0x4010bc, &[0x8b, 0x89, 0xfc, 0, 0, 0]),
        (0x4010eb, &[0x0f, 0xb7, 0x0c, 0x4a]),
        (0x4632b6, &[0xa9, 0, 0, 0xff, 0xff]),
        (0x4632cd, &[0x0f, 0xb7, 4, 0x41]),
        (0x4632d1, &[0xa8, 1, 0x74, 4, 0x40, 0x0f, 0xb7, 0xc0]),
        (0x467af1, &[0x8b, 0x48, 0x34]),
        (0x467afa, &[0x89, 0x87, 0x3c, 0x9a, 0, 0]),
    ] {
        ensure!(
            image.slice(address, bytes.len())? == bytes,
            "enemy voice-hold consumer changed at {address:#x}"
        );
    }
    Ok(())
}

/// Only enemies that wait for their defeat voice delay the victory fade.
fn has_defeat_hold(image: &pe::Image, update: u32) -> Result<bool> {
    // One direct call site per distinct update, including the shared wrapper.
    let call = match update {
        0x401900 => 0x4019b5,
        0x402230 => 0x402375,
        0x402540 => 0x40261b,
        0x4026a0 => 0x40273d,
        0x402cc0 => 0x402d5b,
        0x403380 => 0x40338d,
        0x404270 => 0x4044ea,
        0x404900 => 0x4049ee,
        0x4051f0 => 0x40528c,
        rules::MITHOS => 0x405e0d,
        rules::ABYSSION => 0x4062a1,
        _ => return Ok(false),
    };
    let code = image.slice(call, 5)?;
    Ok(code[0] == 0xe8 && (call + 5).wrapping_add(pe::word(code, 1)?) == 0x401000)
}

pub(super) fn read_package(
    image: &pe::Image,
    package: &[u8],
    durations: Durations<'_>,
    defeat_role: u32,
    profile: &mut Profile,
    callbacks: rules::Callbacks,
) -> Result<(Option<Presentation>, bool)> {
    let metadata = crate::monsters::metadata(package)?;
    let entrance = entrances::callback(image, callbacks.selector)?;
    let hold = has_defeat_hold(image, callbacks.update)?;
    if entrance == 0 && !hold {
        return Ok((None, false));
    }
    let override_id = pe::word(metadata, 0xf8)?;
    let defeat_id = if override_id != 0 {
        profile.voices.get_or_insert_with(Default::default).defeat =
            battle_voices::sound(override_id)?;
        override_id
    } else {
        battle_voices::role_id(defeat_role, metadata)? & 0xffff
    };
    let defeat = TimedVoice {
        sound: profile.voices.as_ref().and_then(|voices| voices.defeat),
        ticks: if hold { durations.ticks(defeat_id)? } else { 0 },
    };
    let opening = entrances::read(image, entrance, package, metadata, durations, profile)?;
    let deferred = entrance != 0 && opening.is_none();
    Ok((
        Some(Presentation {
            opening,
            defeat,
            conversation: conversation(image, callbacks.update, durations)?,
        }),
        deferred,
    ))
}

fn conversation(
    image: &pe::Image,
    update: u32,
    durations: Durations<'_>,
) -> Result<Option<HealthConversation>> {
    use BattleStream::*;
    use PartyCharacterId::{Colette, Lloyd};
    // Skip the conversation when 100 * HP / maximum HP exceeds the threshold.
    let threshold = |address| -> Result<u8> {
        let cmp = image.slice(address, 4)?;
        ensure!(
            cmp[..2] == [0x83, 0xf8] && cmp[3] == 0x7f,
            "changed conversation HP check"
        );
        Ok(cmp[2])
    };
    let line = |speaker: Option<PartyCharacterId>,
                stream: BattleStream|
     -> Result<ConversationLine> {
        Ok(ConversationLine {
            speaker: speaker.map(PartyCharacterId::raw),
            voice: TimedVoice {
                sound: Some(stream.into()),
                ticks: durations.ticks(u32::from(battle_voices::native_stream(image, stream)?))?,
            },
        })
    };
    Ok(Some(match update {
        rules::MITHOS => {
            let opening = [
                line(None, MithosHalfHpFirst)?,
                line(None, MithosHalfHpSecond)?,
                line(None, MithosHalfHpThird)?,
            ];
            let mut with_colette = opening.to_vec();
            with_colette.extend([
                line(Some(Colette), ColetteMithosReply)?,
                line(Some(Lloyd), LloydMithosWithColette)?,
                line(None, MithosColetteResponse)?,
                line(Some(Colette), ColetteMithosFollowup)?,
            ]);
            let mut with_lloyd = Vec::from(opening);
            with_lloyd.extend([
                line(Some(Lloyd), LloydMithosReply)?,
                line(None, MithosLloydResponse)?,
                line(Some(Lloyd), LloydMithosFollowup)?,
            ]);
            HealthConversation {
                hp_percent: threshold(0x405c08)?,
                timing: ConversationTiming::Spaced,
                branches: vec![
                    ConversationBranch {
                        party: vec![Lloyd.raw(), Colette.raw()],
                        lines: with_colette,
                    },
                    ConversationBranch {
                        party: vec![Lloyd.raw()],
                        lines: with_lloyd,
                    },
                ],
            }
        }
        rules::ABYSSION => HealthConversation {
            hp_percent: threshold(0x406155)?,
            timing: ConversationTiming::Continuous,
            branches: vec![ConversationBranch {
                party: Vec::new(),
                lines: vec![
                    line(None, AbyssionFirst)?,
                    line(None, AbyssionSecond)?,
                    line(None, AbyssionThird)?,
                    line(None, AbyssionFourth)?,
                ],
            }],
        },
        _ => return Ok(None),
    }))
}
