//! Render the disc arrangements into the Steam recordings' public paths. The
//! Steam music catalogue, cue bindings and live mixer settings stay in place.
use crate::prelude::*;
use crate::text;
use resonance_audio::cook::{bank::Bank, compile, parameters::Sustains, song::Song};
use resonance_audio::{SOURCE_RATE, music_voice, package::Loaded, sequence::recording};
use std::{fs, io::BufWriter};
use symphonia_constants::MusicId;

const SONGS: usize = 112;

pub(super) fn install(
    source: &mut super::Disc,
    assets: output::Inputs<'_>,
    stage: &Path,
) -> Result<usize> {
    let exe = source.meta.raw_dol.clone();
    // Keep the whole batch bounded before parsing. On both discs the bank
    // is 1.8 MiB and the largest arrangement is under 34 KiB.
    let instruments = source.read_limited("S/inst.snd", 2 * 1024 * 1024)?;
    let bank = Bank::parse(&instruments)?;
    let group = bank.music_group(0)?;
    let tables = tables(&exe)?;
    let sustains = Sustains::new(
        dol::slice(&exe, 0x802a_8a24, 1024)?.try_into()?,
        tables.mix.alternate_volume,
    )?;

    // The directory is not in ID order. In particular 103 precedes 48.
    native!(directory = dol::slice(&exe, 0x801f_982c, (SONGS + 1) * 8)? =>
        dol::u16(directory, SONGS * 8)? == u16::MAX, "unterminated music directory");
    let presets = dol::slice(&exe, 0x8021_08b0, SONGS)?;
    let mut ids = BTreeSet::new();
    let mut tracks = Vec::new();
    for row in directory[..SONGS * 8].as_chunks::<8>().0 {
        let id = MusicId::try_from(dol::u16(row, 0)?)?;
        ids.insert(id)
            .require_with(|| format!("duplicate GameCube track {id}"))?;
        // All nine are the same dummy arrangement. Steam uses some of these
        // slots (99, 102 and 111) for real tracks with no disc equivalent.
        use MusicId::*;
        if matches!(
            id,
            Placeholder0
                | Placeholder60
                | Placeholder62
                | Placeholder64
                | Placeholder67
                | Placeholder84
                | Placeholder99
                | Placeholder102
                | Placeholder111
        ) {
            continue;
        }
        let recording = authoring::music_recording(&authoring::source_key(id)?);
        output::checked(&assets.root.join(&recording))?
            .is_file()
            .require_with(|| format!("missing Steam recording {recording}"))?;

        let path = text::string(&exe, dol::u32(row, 4)?)?;
        let file = path
            .strip_prefix("s/")
            .filter(|file| file.ends_with(".song") && !file.contains(['/', '\\']))
            .with_context(|| format!("invalid music source {path:?}"))?;
        let bytes = source.read_limited(&format!("S/{file}"), 64 * 1024)?;
        let effects = reverbs(&exe, presets[usize::from(id.raw())])?;
        tracks.push((id, recording, bytes, effects));
    }

    // Saving three stereo buses while finding a settled loop costs 24 bytes
    // per frame on disk. Limit concurrent scratch files on many-core machines.
    parallel(
        tracks.iter().enumerate(),
        8,
        |(index, (id, file, bytes, effects))| {
            eprintln!("  [{}/{}] Music: {id}", index + 1, tracks.len());
            let mut song = Song::parse(bytes).with_context(|| format!("parse {id}"))?;
            // Deep Fear ends each part with a stop. Have them all return to
            // their first region at the end of the full arrangement.
            if *id == MusicId::DeepFear {
                let (_, end) = song.playback_interval()?;
                for track in &mut song.tracks {
                    track.end_tick = end;
                    track.loop_region = Some(0);
                }
            }
            let loaded = compile::music(
                &bank,
                &song,
                &group,
                id.raw(),
                &sustains,
                tables.clone(),
                *effects,
            )
            .with_context(|| format!("compile {id}"))?;
            render(&stage.join(file), loaded).with_context(|| format!("render {id}"))
        },
    )?;
    Ok(tracks.len())
}

fn render(path: &Path, loaded: Loaded) -> Result<()> {
    let path = output::checked(path)?;
    let directory = path.parent().context("missing music directory")?;
    fs::create_dir_all(directory)?;
    let file = BufWriter::new(fs::File::create_new(&path)?);
    let mut writer = resonance_formats::flac::Writer::new(file, 2, SOURCE_RATE)?;
    let rendered = recording::render(
        loaded.into(),
        &mut |frame| writer.write(&frame),
        &mut tempfile::tempfile_in(directory)?,
        || false,
    )?;
    let repeat = rendered
        .repeat
        .map(|range| -> Result<_> { Ok(u32::try_from(range.start)?..u32::try_from(range.end)?) })
        .transpose()?;
    writer.finish(repeat)
}

fn float(exe: &[u8], address: u32) -> Result<f32> {
    Ok(f32::from_be_bytes(dol::slice(exe, address, 4)?.try_into()?))
}

fn reverbs(exe: &[u8], preset: u8) -> Result<[[f32; 5]; 2]> {
    let main = match preset {
        1 => [
            0x8035_c47c,
            0x8035_c480,
            0x8035_c470,
            0x8035_c478,
            0x8035_c474,
        ],
        2 => [
            0x8035_c480,
            0x8035_c480,
            0x8035_c484,
            0x8035_c478,
            0x8035_c488,
        ],
        _ => bail!("invalid music reverb preset {preset}"),
    };
    let auxiliary = [
        0x8035_c490,
        0x8035_c4ac,
        0x8035_c490,
        0x8035_c47c,
        0x8035_c4a8,
    ];
    let mut buses = [[0.; 5]; 2];
    for (bus, addresses) in buses.iter_mut().zip([main, auxiliary]) {
        for (value, address) in bus.iter_mut().zip(addresses) {
            *value = float(exe, address)?;
        }
    }
    Ok(buses)
}

/// Fixed-size MusyX tables in the GQSEAF revision 0 executable.
fn tables(exe: &[u8]) -> Result<music_voice::Tables> {
    fn rows<const N: usize, const SIZE: usize>(
        exe: &[u8],
        address: u32,
    ) -> Result<[[u8; SIZE]; N]> {
        Ok(dol::slice(exe, address, N * SIZE)?
            .as_chunks::<SIZE>()
            .0
            .try_into()?)
    }

    let mut left_delay = [0; 128];
    for (delay, value) in left_delay.iter_mut().zip(rows::<128, 2>(exe, 0x801e_0618)?) {
        *delay = u8::try_from(u16::from_be_bytes(value))?;
    }
    Ok(music_voice::Tables {
        mix: resonance_audio::mix::Tables {
            volume: rows(exe, 0x802a_aa98)?.map(f32::from_be_bytes),
            alternate_volume: rows(exe, 0x802a_8e24)?.map(f32::from_be_bytes),
            pan: rows(exe, 0x802a_ac9c)?.map(f32::from_be_bytes),
            volume_16_scale: float(exe, 0x8035_e1d4)?,
            controller_14_scale: float(exe, 0x8035_e1ec)?,
            pan_16_scale: float(exe, 0x8035_e2a8)?,
            spatial: Some(resonance_audio::mix::Spatial {
                pan_scale: float(exe, 0x8035_e2bc)?,
                left_delay,
            }),
        },
        dls: resonance_audio::dls::Tables {
            attenuation: rows(exe, 0x802a_88a0)?.map(u16::from_be_bytes),
        },
        modulation: resonance_audio::modulation::Tables {
            sine: rows(exe, 0x802a_ad50)?.map(i16::from_be_bytes),
            tremolo: rows(exe, 0x8035_e1d8)?.map(f32::from_be_bytes),
        },
        coefficients: resonance_audio::resample::Coefficients::from_be_bytes(
            &resonance_audio::cook::interpolation::coefficients(),
        )?,
    })
}
