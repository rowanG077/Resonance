//! Character ABNF banks publish named speech alongside the streamed voices.
use crate::authoring;
use crate::{audio_streams, pe, source::Source};
use anyhow::{Context, Result, ensure};
use resonance_content::{
    arte, battle_voice::Sound, field_audio::document::SPEECH, resources::NativeBindings, sound,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    ops::Range,
    path::Path,
};
use symphonia_constants::{BattleStream, PartyCharacterId};

/// Read BTLSTR selectors where the game requests them. Shared battle IDs
/// name the requests, so their numeric order need not match Steam's bank.
pub(crate) fn native_stream(image: &pe::Image, voice: BattleStream) -> Result<u16> {
    use BattleStream::*;
    let address = match voice {
        ColetteStealSuccess => 0x408e0d,
        ColetteStealFailure => 0x408f96,
        ColetteJudgmentFallback => 0x42687b,
        ColetteHolySongFallback => {
            // Holy Song adds a signed offset to the magic number to select the voice.
            let code = image.slice(0x426864, 13)?;
            ensure!(
                code[0] == 0xb9 && code[10..12] == [0x8d, 0x71],
                "changed Holy Song voice"
            );
            let id = pe::word(code, 1)?.wrapping_add_signed(i32::from(code[12] as i8));
            return Ok(id.try_into()?);
        }
        PreseaCharge => 0x485181,
        UndineSummon => 0x41b43c,
        SephieSummon => 0x41bbc6,
        YutisSummon => 0x41bbe8,
        FairessWindBlade => 0x41bc0a,
        EfreetSummon => 0x41afca,
        GnomeSummon => 0x41c196,
        CelsiusSummon => 0x41c618,
        ShadowDarkSphere => 0x41d9ca,
        LunaSummon => 0x41d3a5,
        MaxwellMeteorStorm => 0x41defc,
        OriginSummon => 0x41e52a,
        PhotonTempest => 0x420ce4,
        MirageThrust => 0x41f968,
        PowerThrust => 0x41f98d,
        DarkSerpent => 0x41fbf5,
        CrossThrustLloydZelos => 0x41f6fb,
        CrossThrustLloydKratos => 0x41f6ba,
        CrossThrustZelosKratos => 0x41f654,
        LPunishment => 0x4206e3,
        PhotonBlastOrPlasmaBlade => 0x422214,
        Mjollnir => 0x420f41,
        StardustRain => 0x41fe91,
        ArchWindZelos => 0x420a32,
        ArchWindKratos => 0x420a57,
        PrismStars => 0x4212f1,
        ZelosOpening => 0x405275,
        LloydZelosReply => 0x4052ec,
        ZelosOpeningFollowup => 0x405385,
        KratosDuelOpening => 0x40359c,
        KratosDuelFollowup => 0x4035ea,
        LloydMithosReply => 0x405bb8,
        MithosLloydResponse => 0x405bcd,
        LloydMithosFollowup => 0x405be6,
        ColetteMithosReply => 0x405ac9,
        LloydMithosWithColette => 0x405aeb,
        MithosColetteResponse => 0x405b03,
        ColetteMithosFollowup => 0x405b1f,
        YggdrasillOpening => 0x404a2c,
        LloydYggdrasillReply => 0x404a6e,
        YggdrasillOpeningFollowup => 0x404b07,
        MithosHalfHpFirst => 0x405a89,
        MithosHalfHpSecond => 0x405a9b,
        MithosHalfHpThird => 0x405aad,
        AbyssionFirst => 0x406105,
        AbyssionSecond => 0x406117,
        AbyssionThird => 0x40611e,
        AbyssionFourth => 0x406125,
        GnomeOpening => 0x402e25,
        CelsiusOpening => 0x4028d0,
    };
    // A voice selector can be stored on the actor, loaded directly
    // or supplied as a conversation argument.
    let code = image.slice(address, 10)?;
    let offset = match code {
        [0xc7, 0x80 | 0x83 | 0x86, 0x94, 0x3a, 1, 0, ..] => 6,
        [0x68 | 0xba | 0xbe | 0xbf, ..] => 1,
        _ => anyhow::bail!("changed {voice:?} voice selector at {address:#x}"),
    };
    Ok(pe::word(code, offset)?.try_into()?)
}

/// Only overlapping battle rows need a new selector. Full script selectors
/// retain their bank, and actor banks start at 0x8000.
pub(crate) fn stream_id(native: u16) -> Result<u16> {
    ensure!(native < 0x4000, "battle stream row exceeds selector range");
    Ok(if BattleStream::try_from(native).is_ok() {
        native | 0x4000
    } else {
        native
    })
}

pub(crate) fn bind_shared_streams(
    image: &pe::Image,
    bindings: &mut audio_streams::SoundBindings,
) -> Result<()> {
    for voice in BattleStream::ALL {
        let id = stream_id(native_stream(image, voice)?)?;
        let key = bindings
            .get(&u32::from(id))
            .with_context(|| format!("missing {voice:?}"))?
            .clone();
        ensure!(
            bindings.insert(voice.into(), key).is_none(),
            "conflicting battle selector {voice:?}"
        );
    }
    Ok(())
}

/// Steam keeps overlapping native and shared selectors in separate ranges.
pub(crate) fn check_stream_bindings(library: &Path) -> Result<()> {
    let bindings: NativeBindings<sound::Definition> = authoring::read_json(library, SPEECH)?;
    for voice in BattleStream::ALL {
        ensure!(
            bindings.find(voice.into()).is_some()
                && bindings.find(stream_id(voice.raw())?.into()).is_some(),
            "missing Steam battle stream bindings for {voice:?}"
        );
    }
    Ok(())
}

/// The resident table stores actor rows first, then BTLSTR. Steam advances
/// two battle ticks per update, rounding each hold up to a whole update.
#[derive(Clone, Copy)]
pub(crate) struct Durations<'a> {
    rows: &'a [[u8; 2]],
    first_stream: u32,
}

impl<'a> Durations<'a> {
    pub(crate) fn read(image: &pe::Image, rows: &'a [u8]) -> Result<Self> {
        let first_stream = image.word(0x4632c3)?;
        ensure!(
            image.byte(0x4632c2)? == 0x05
                && image.slice(0x4010df, 2)? == [0x81, 0xc1]
                && image.slice(0x4267e3, 2)? == [0x8d, 0x86]
                && image.word(0x4010e1)? == first_stream
                && image.word(0x4267e5)? == first_stream,
            "inconsistent voice duration table offsets"
        );
        Ok(Self {
            rows: rows.as_chunks::<2>().0,
            first_stream,
        })
    }

    pub(crate) fn ticks(self, encoded: u32) -> Result<u16> {
        let index = if encoded >> 16 != 0 {
            encoded & 0xffff
        } else {
            encoded
                .checked_add(self.first_stream)
                .context("voice index overflow")?
        };
        let &raw = self
            .rows
            .get(usize::try_from(index)?)
            .context("truncated Steam halfword")?;
        let value = u32::from(u16::from_le_bytes(raw));
        let rounded = (value + 1) & !1;
        ensure!(
            rounded <= u32::from(u16::MAX - 60),
            "voice hold exceeds battle clock"
        );
        Ok(rounded as u16)
    }
}

fn actor_selector(bank: u16, row: usize) -> Result<u16> {
    ensure!(
        (1..=80).contains(&bank) && row < 256,
        "unsupported actor voice {bank}/{row}"
    );
    Ok(0x8000 + (bank - 1) * 256 + row as u16)
}

/// Keep packed native bank/row selectors inside this importer.
pub(crate) fn sound(id: u32) -> Result<Option<Sound>> {
    let selector = match id {
        0 => return Ok(None),
        1..0x8000 => stream_id(id as u16)?,
        _ => actor_selector((id >> 16) as u16, (id & 0xffff) as usize)?,
    };
    Ok(Some(Sound::Stream(selector)))
}

fn actor_line(
    library: &Path,
    bindings: &mut audio_streams::SoundBindings,
    media: &mut audio_streams::Recordings,
    owner: &str,
    bank: u16,
    index: usize,
    takes: [&[u8]; 2],
) -> Result<()> {
    let id = u32::from(actor_selector(bank, index)?);
    let key = sound::Key::new(format!("audio/sounds/speech/{owner}/line-{index:03}"))?;
    for (prefix, recording) in ["", audio_streams::JAPANESE].into_iter().zip(takes) {
        let data = (!recording.is_empty()).then_some(recording);
        media.clock(
            prefix,
            &key,
            audio_streams::voice(library, prefix, &key, data, false)?,
        )?;
    }
    if let Some(previous) = bindings.insert(id, key.clone()) {
        ensure!(previous == key, "actor voice collides with speech ID {id}");
    }
    Ok(())
}

pub(crate) fn cook(
    source: &Source,
    library: &Path,
    voices: &mut audio_streams::SoundBindings,
) -> Result<()> {
    let image = source.executable.as_ref();
    let mut media = audio_streams::Recordings::default();
    ensure!(
        image.slice(0x428cc3, 7)? == [0x8b, 0x0c, 0x85, 0x20, 0x98, 0x8e, 0]
            && image.slice(0x428cd0, 7)? == [0x8b, 0x04, 0x95, 0x48, 0x98, 0x8e, 0],
        "changed party voice directory"
    );
    for character in PartyCharacterId::ALL {
        let bank = u16::from(character.raw());
        let name = character
            .resource_name()
            .context("unnamed voice character")?;
        let read = |table| -> Result<_> {
            let filename = image.text(image.word(table + u32::from(bank) * 4)?)?;
            let bytes = source.require(filename)?;
            let slots = ranges(&bytes, bank)?;
            Ok((bytes, slots))
        };
        let (english, slots) = read(0x8e9848)?;
        let (japanese, paired) = read(0x8e9820)?;
        ensure!(
            slots.len() == paired.len(),
            "party voice languages have different slots"
        );
        eprintln!("  Party voices: {name} ({} slots)", slots.len());
        let owner = format!("party/{name}");
        for (index, (en, jp)) in slots.into_iter().zip(paired).enumerate() {
            if !en.is_empty() || !jp.is_empty() {
                actor_line(
                    library,
                    voices,
                    &mut media,
                    &owner,
                    bank,
                    index,
                    [&english[en], &japanese[jp]],
                )?;
            }
        }
    }
    media.write(library)
}

/// The English files override the ABNF member embedded in each enemy package.
/// The player registers the bank number in the selected ABNF header. It can
/// differ from the override filename (e.g. Gatekeeper uses bank 66 in Japanese).
fn embedded_enemy_banks(source: &Source, image: &pe::Image) -> Result<BTreeMap<u16, Vec<u8>>> {
    let mut banks = BTreeMap::new();
    for id in 0..u16::try_from(crate::monsters::count(image)?)? {
        let package = source.enemy(id)?;
        let Some(bytes) = crate::monsters::member(&package, 0x1e4)? else {
            continue;
        };
        let bank = pe::half(bytes, 4)?;
        if let Some(previous) = banks.insert(bank, bytes.to_vec()) {
            ensure!(previous == bytes, "conflicting embedded enemy bank {bank}");
        }
    }
    Ok(banks)
}

pub(crate) fn enemies(
    source: &Source,
    library: &Path,
    voices: &mut audio_streams::SoundBindings,
) -> Result<()> {
    let image = source.executable.as_ref();
    ensure!(
        image.slice(0x428bfb, 4)? == [0x66, 0x83, 0xf8, 0x50]
            && image.slice(0x458ddc, 8)? == [0x38, 0x8a, 0x74, 2, 0, 0, 0x75, 0x2d]
            && image.slice(0x458de4, 7)? == [0x8b, 0x1c, 0x9d, 0x58, 0x5f, 0x8e, 0]
            && image.slice(0x45919c, 6)? == [0x8b, 0x8b, 0xe4, 0x01, 0, 0]
            && image.slice(0x4591be, 2)? == [0x03, 0xd9],
        "enemy voice directory changed"
    );
    let mut embedded = embedded_enemy_banks(source, image)?;
    let mut media = audio_streams::Recordings::default();
    let mut names = BTreeSet::new();
    let mut recordings = 0;
    let mut empty = 0;
    for bank in 10..=80u16 {
        let filename = format!("{bank:02}e.abn");
        let Some(english) = source.read(&filename)? else {
            continue;
        };
        let japanese = embedded.remove(&bank).unwrap_or_default();
        names.insert(filename);
        let slots = ranges(&english, bank)?;
        // A few unused English banks have no embedded Japanese counterpart.
        // Preserve their selectors as silence, along with empty ABNF slots.
        let paired = if japanese.is_empty() {
            vec![0..0; slots.len()]
        } else {
            ranges(&japanese, bank)?
        };
        ensure!(
            slots.len() == paired.len(),
            "enemy bank {bank} slot mismatch"
        );
        let owner = format!("enemy-{bank:02}");
        for (index, (en, jp)) in slots.into_iter().zip(paired).enumerate() {
            let takes = [&english[en], &japanese[jp]];
            for take in takes {
                if take.is_empty() {
                    empty += 1;
                } else {
                    recordings += 1;
                }
            }
            actor_line(library, voices, &mut media, &owner, bank, index, takes)?;
        }
    }
    ensure!(embedded.is_empty(), "unpaired embedded enemy voice banks");
    for id in 0..crate::monsters::count(image)? {
        let pointer = image.word(0x8e5f58 + id as u32 * 4)?;
        ensure!(
            pointer == 0 || names.contains(image.text(pointer)?),
            "missing declared enemy voice bank for enemy {id}"
        );
    }
    eprintln!(
        "  Enemy voices: {} banks, {recordings} recordings, {empty} empty slots",
        names.len()
    );
    media.write(library)
}

fn ranges(bytes: &[u8], character: u16) -> Result<Vec<Range<usize>>> {
    ensure!(
        bytes.get(..4) == Some(b"ABNF")
            && pe::half(bytes, 4)? == character
            && bytes.get(6..16) == Some(&[0; 10]),
        "invalid actor voice bank"
    );
    let count = pe::word(bytes, 16)? as usize;
    ensure!((1..=256).contains(&count), "invalid voice slot count");
    let header = 20 + count * 8;
    let mut ranges = Vec::<Range<usize>>::new();
    for index in 0..count {
        let offset = pe::word(bytes, 20 + index * 8)? as usize;
        let size = pe::word(bytes, 24 + index * 8)? as usize;
        if offset == 0 && size == 0 {
            ranges.push(0..0);
            continue;
        }
        let start = 16usize
            .checked_add(offset)
            .context("voice offset overflow")?;
        let end = start.checked_add(size).context("voice length overflow")?;
        ensure!(
            start >= header
                && start < end
                && end <= bytes.len()
                && ranges
                    .iter()
                    .all(|range| range.end <= start || end <= range.start),
            "voice outside bank or overlapping another slot"
        );
        ranges.push(start..end);
    }
    Ok(ranges)
}

/// The player accepts row == count and reads one more offset/size pair.
/// A zero-filled terminal pair has no recording to prepare. Keep this
/// exception limited to the slot immediately after the last row.
pub(crate) fn empty_terminal(bytes: &[u8], character: u16, row: usize) -> Result<bool> {
    let ranges = ranges(bytes, character)?;
    if row < ranges.len() {
        return Ok(false);
    }
    ensure!(row == ranges.len(), "actor voice exceeds native bank count");
    let terminal = 20 + row * 8;
    let first_payload = ranges
        .iter()
        .filter(|range| !range.is_empty())
        .map(|range| range.start)
        .min()
        .unwrap_or(bytes.len());
    ensure!(
        terminal + 8 <= first_payload && bytes.get(terminal..terminal + 8) == Some(&[0; 8]),
        "actor voice terminal has no proven empty source entry"
    );
    Ok(true)
}

/// Native role indices are common; only their source sound storage differs.
pub(crate) fn selectors(image: &pe::Image) -> Result<Vec<u32>> {
    let mut address = 0x442027;
    let mut roles = Vec::new();
    for slot in 0..58_i32 {
        let displacement = -236 + slot * 4;
        let width = if displacement < -128 { 10 } else { 7 };
        let code = image.slice(address, width)?;
        let valid = if width == 10 {
            code[..2] == [0xc7, 0x85] && pe::word(code, 2)? as i32 == displacement
        } else {
            code[..2] == [0xc7, 0x45] && i32::from(code[2] as i8) == displacement
        };
        ensure!(valid, "voice role initializer changed");
        roles.push(pe::word(code, width - 4)?);
        address += width as u32;
    }
    ensure!(address == 0x44220e, "voice role count changed");
    Ok(roles)
}

/// A push immediately before the role lookup selects a row of the actor table.
pub(crate) fn requested_role(image: &pe::Image, selectors: &[u32], address: u32) -> Result<u32> {
    let code = image.slice(address, 7)?;
    ensure!(
        code[0] == 0x6a
            && code[2] == 0xe8
            && (address + 7).wrapping_add(pe::word(code, 3)?) == 0x442010,
        "changed voice role request at {address:#x}"
    );
    selectors
        .get(usize::from(code[1]))
        .copied()
        .context("missing voice role")
}

pub(crate) fn role_id(selector: u32, row: &[u8]) -> Result<u32> {
    if selector & 0x10000000 != 0 {
        ensure!(selector & 0xefff0000 == 0, "unknown stream voice role");
        pe::word(row, 0x110)?.checked_add(selector & 0xffff)
    } else {
        ensure!(selector < 256, "unknown actor voice role");
        pe::word(row, 0x10c)?.checked_add(selector)
    }
    .context("actor voice role overflow")
}

pub(crate) fn role(selector: u32, row: &[u8]) -> Result<Sound> {
    sound(role_id(selector, row)?)?.context("actor voice role resolves to silence")
}

pub(crate) fn actor(
    selectors: &[u32],
    row: &[u8],
) -> Result<Option<resonance_content::battle_voice::Voices>> {
    if pe::word(row, 0x10c)? == 0 {
        return Ok(None);
    }
    let lines = selectors
        .iter()
        .map(|&selector| role(selector, row))
        .collect::<Result<Vec<_>>>()?;
    let mut voices = crate::battle_enemy_profile::voices_from_lines(&lines);
    if pe::word(row, 0x5c)? & 0x10 != 0 {
        voices.half_hp = lines.get(5).copied();
    }
    Ok(Some(voices))
}

pub(crate) fn party_extras(
    image: &pe::Image,
    profiles: &mut [resonance_content::battle_profile::Profile],
) -> Result<()> {
    let selector = |address| -> Result<Sound> {
        let code = image.slice(address, 5)?;
        ensure!(code[0] == 0xbe, "character voice selector changed");
        sound(pe::word(code, 1)?)?.context("character voice is silent")
    };
    ensure!(
        image.slice(0x485158, 5)? == [0x68, 0x92, 0, 0, 0],
        "Lucky Charge consumer changed"
    );
    let charge_id = native_stream(image, BattleStream::PreseaCharge)?;
    let charge = Sound::Stream(stream_id(charge_id)?);
    ensure!(
        charge == selector(0x48528c)?,
        "Charge success branches differ"
    );
    let presea = profiles[6]
        .voices
        .as_mut()
        .context("missing Presea voices")?;
    presea.charge = Some(charge);
    presea.charge_failed = Some(selector(0x48524a)?);
    ensure!(
        image.slice(0x465f4c, 3)? == [0x80, 0xfa, 2]
            && image.slice(0x465f51, 7)? == [0x80, 0xbf, 0xb0, 1, 0, 0, 0x11],
        "Colette stun consumer changed"
    );
    let colette = profiles[1]
        .voices
        .as_mut()
        .context("missing Colette voices")?;
    colette.stunned = Some(selector(0x465f5d)?);
    colette.alternate_interrupted_cast = Some(selector(0x465fb2)?);
    let queued = |address| -> Result<Sound> {
        let code = image.slice(address, 10)?;
        ensure!(
            code[..6] == [0xc7, 0x86, 0x98, 0x3a, 1, 0],
            "queued character voice selector changed"
        );
        sound(pe::word(code, 6)?)?.context("queued character voice is silent")
    };
    colette.alternate_enemy_defeated = Some([queued(0x465ab6)?, queued(0x465ad7)?]);
    // Role 15 also supplies Raine's discovery line.
    let raine = profiles[3]
        .voices
        .as_mut()
        .context("missing Raine voices")?;
    raine.item_discovery = raine.acquisition;
    Ok(())
}

pub(crate) fn casting_policies(
    image: &pe::Image,
    durations: &[u8],
    elemental: &[crate::techniques::elemental::Variant],
    mut audio: &crate::battle_audio::Audio<'_>,
) -> Result<Vec<resonance_content::battle_profile::VoicePolicy<sound::Key, arte::document::Key>>> {
    use resonance_content::battle_profile::{VoicePolicy, VoiceSequence};
    // The casting table selects by magic number. Several characters learn
    // distinct named artes for the same magic, including all three Judgments.
    let mut variants = BTreeMap::<u16, Vec<arte::document::Key>>::new();
    for (native, row) in crate::techniques::technique_rows(image)? {
        let keys = variants.entry(pe::half(row, 0)?).or_default();
        let id = crate::techniques::logical_id(native.into());
        keys.push(crate::techniques::logical_key(id)?);
        for variant in elemental.iter().filter(|v| u32::from(v.base) == id) {
            keys.push(crate::techniques::logical_key(variant.id.into())?);
        }
    }
    let durations = Durations::read(image, durations)?;
    let lead_ticks = image.byte(0x426803)?;
    ensure!(
        image.slice(0x426801, 2)? == [0x8d, 0x42]
            && image.slice(0x426887, 3)? == [0x83, 0xc0, lead_ticks]
            && image.slice(0x426892, 4)? == [0xf6, 0x40, 0x38, 0x20],
        "casting voice clock changed"
    );
    // The battle player adds its own tail to each cooked hold.
    let lead = |id| -> Result<u16> {
        durations
            .ticks(id)?
            .checked_add(u16::from(lead_ticks))
            .and_then(|ticks| {
                ticks.checked_sub(resonance_content::battle_profile::INCANTATION_TAIL_TICKS)
            })
            .context("invalid casting voice lead")
    };
    let selectors = selectors(image)?;
    let chant_role = requested_role(image, &selectors, 0x4265bf)?;
    ensure!(
        chant_role == requested_role(image, &selectors, 0x42683d)?,
        "casting roles disagree"
    );
    (0..9)
        .map(|index| {
            let row = image.slice(0x8e1f18 + index * 512, 512)?;
            let id = role_id(chant_role, row)?;
            let chant_ticks = lead(id)?;
            let chant = sound(id)?.context("missing default chant")?;
            let default = VoiceSequence {
                chant: Some(chant),
                chant_ticks,
                self_chant: Some(chant),
                release: None,
                fallback: Some(chant),
                fallback_ticks: chant_ticks,
            };
            let mut policy = VoicePolicy {
                default,
                techniques: Default::default(),
            };
            let owner = index + 1;
            let colette = owner == u32::from(PartyCharacterId::Colette);
            let pointer = image.word(0x91902c + owner * 4)?;
            if pointer != 0 {
                let mut terminated = false;
                for entry in 0..128 {
                    let row = image.slice(pointer + entry * 12, 12)?;
                    let technique = pe::word(row, 0)?;
                    if technique == 0 {
                        terminated = true;
                        break;
                    }
                    let technique = u16::try_from(technique)?;
                    let chant_id = pe::word(row, 4)?;
                    let chant = sound(chant_id)?;
                    let release = sound(pe::word(row, 8)?)?;
                    // Three retained release calls have no technique in this
                    // edition. Check their selectors and keep the recordings,
                    // without assigning those lines to unrelated artes.
                    if !variants.contains_key(&technique) {
                        ensure!(
                            chant.is_none()
                                && matches!(
                                    (owner, technique, release),
                                    (3, 234, Some(Sound::Stream(254)))
                                        | (3, 235, Some(Sound::Stream(255)))
                                        | (4, 262, Some(Sound::Stream(348)))
                                ),
                            "unknown casting selector {owner}/{technique}"
                        );
                        let key = audio(release.unwrap())?;
                        eprintln!("  Unused casting selector {owner}/{technique} retains {key}");
                        continue;
                    }
                    let mut line = VoiceSequence { release, ..default };
                    if chant.is_some() {
                        line.chant = chant;
                        line.chant_ticks = lead(chant_id)?;
                        if colette {
                            line.self_chant = chant;
                        }
                    }
                    ensure!(
                        policy.techniques.insert(technique, line).is_none(),
                        "duplicate casting voice policy"
                    );
                }
                ensure!(terminated, "unterminated casting voice policy");
            }
            if colette {
                crate::battle_party_rules::colette_fallbacks(&mut policy, |stream| {
                    lead(u32::from(native_stream(image, stream)?))
                })?;
            }
            policy.map_native(owner, &mut audio, &mut |magic| {
                variants
                    .get(&magic)
                    .cloned()
                    .context("missing casting magic")
            })
        })
        .collect()
}

pub(crate) fn overlimit(image: &pe::Image) -> Result<[Option<Sound>; 9]> {
    ensure!(
        image.slice(0x439438, 4)? == [0x8b, 0x74, 0x8c, 0x38],
        "Over Limit voice consumer changed"
    );
    let mut sounds = [None; 9];
    for (index, slot) in sounds.iter_mut().enumerate() {
        let code = image.slice(0x439080 + index as u32 * 8, 8)?;
        ensure!(
            code[..4] == [0xc7, 0x44, 0x24, 0x3c + index as u8 * 4],
            "Over Limit voice initializer changed"
        );
        *slot = sound(pe::word(code, 4)?)?;
    }
    Ok(sounds)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn actor_and_stream_voice_holds_round_up_on_the_authored_clock() -> Result<()> {
        let mut durations = vec![0; 656 * 2];
        durations[2..4].copy_from_slice(&31u16.to_le_bytes());
        durations[654 * 2..655 * 2].copy_from_slice(&84u16.to_le_bytes());
        let ticks = |rows: &[u8], id| {
            Durations {
                rows: rows.as_chunks::<2>().0,
                first_stream: 652,
            }
            .ticks(id)
        };
        assert_eq!(ticks(&durations, 0x0a0001)?, 32);
        assert_eq!(ticks(&durations, 2)?, 84);
        assert!(ticks(&durations, u32::MAX).is_err());
        durations[2..4].copy_from_slice(&u16::MAX.to_le_bytes());
        assert!(ticks(&durations, 0x0a0001).is_err());
        Ok(())
    }
}
