//! Shared disk and synthesizer inputs for menu, field and battle audio tests.
use anyhow::Result;
pub use resonance_audio::fixtures::{DRY, TestPcm, expect_error as rejected};
use resonance_audio::{
    data::Command,
    effect::{
        Prepared, Recipe,
        recipe::{ProgramSource, SharedProgram, Voices},
    },
    fixtures::{DIRECT, FULL_VELOCITY, START_SAMPLE, Scenario, WAIT_FOREVER, envelope, jump},
    music_voice::Tables,
    package::editable::Sample,
};
use resonance_content::sound::Definition;
use std::sync::Arc;

pub fn test_music() -> Arc<super::Recording> {
    super::Recording::test(&[[12000; 2]; 160], Some(0..160))
        .unwrap()
        .0
}

pub(crate) use crate::test_support::Overlay;

impl Overlay {
    /// One set of gain and resampling tables for every test bank.
    pub fn audio_tables(&self, field: [[f32; 5]; 2], battle: [[f32; 5]; 2]) -> Result<()> {
        use resonance_content::field_audio::mix::{Mix, PATH};
        let tables = linear_tables();
        let linear = tables.mix.volume[..128].to_vec();
        self.save(
            PATH,
            Mix::from_native(linear.clone(), linear, None, field, battle)?,
        )?;
        self.save(resonance_audio::effect::recipe::TABLES, tables)
    }

    pub fn mono(&self, path: &str, samples: &[i16], rate: u32) -> Result<()> {
        self.write(
            path,
            &resonance_formats::flac::encode(1, rate, samples, None)?,
        )
    }

    pub fn looped(&self, path: &str, samples: &[i16], rate: u32) -> Result<()> {
        let repeat = Some(0..samples.len() as u32);
        self.write(
            path,
            &resonance_formats::flac::encode(1, rate, samples, repeat)?,
        )
    }

    pub fn effect(&self, owner: &str, program: &Recipe) -> Result<()> {
        self.save(
            &format!("{owner}/sound.jsonc"),
            &Definition::Synthesized(program.clone()),
        )
    }

    /// Keep the sample local or move it with its instructions into the shared program.
    pub fn share_program(
        &self,
        cue: &str,
        path: &str,
        move_samples: bool,
    ) -> Result<SharedProgram> {
        let Definition::Synthesized(mut recipe) = self.read(cue)? else {
            anyhow::bail!("expected synthesized cue {cue}")
        };
        let ProgramSource::Inline(instructions) = recipe
            .programs
            .insert(1, ProgramSource::Shared(path.into()))
            .unwrap()
        else {
            anyhow::bail!("expected inline program in {cue}")
        };
        let samples = if move_samples {
            std::mem::take(&mut recipe.samples)
        } else {
            Default::default()
        };
        let shared = SharedProgram {
            instructions,
            samples,
        };
        self.save(path, &shared)?;
        self.save(cue, &Definition::Synthesized(recipe))?;
        Ok(shared)
    }
}

pub fn program(sample: &str) -> Recipe {
    let sample = Sample {
        silence: None,
        path: sample.into(),
        key: 60,
        loop_start: 0,
        loop_length: 0,
    };
    Recipe {
        programs: [(1, ProgramSource::Inline(commands(true)))].into(),
        samples: [(2, sample)].into(),
        voices: vec![Voices {
            group: 1,
            notes: vec![FULL_VELOCITY.priority(9).polyphony(1)],
            channel: 0,
        }],
        duration_ticks: u16::MAX.into(),
        reverbs: None,
    }
}

pub fn broken_score(id: u16, reverbs: [[f32; 5]; 2]) -> Result<Arc<Prepared>> {
    let mut case = score_data(id, reverbs);
    case.program(1, [jump(1, 0)]);
    Ok(Arc::new(case.prepare()?.into()))
}

pub fn tone(
    id: u16,
    amplitude: i16,
    frames: usize,
    repeat: bool,
    max_voices: u8,
) -> Result<Arc<Prepared>> {
    let mut case = score_data(id, DRY);
    case.voices()[0].max_voices = max_voices;
    case.signal(vec![amplitude; frames], repeat);
    case.program(1, commands(repeat));
    Ok(Arc::new(case.prepare()?.into()))
}

pub fn score_data(group: u16, reverbs: [[f32; 5]; 2]) -> Scenario {
    let mut case = Scenario::default().sound(group, 0, FULL_VELOCITY.priority(9));
    case.score.end_tick = u16::MAX.into();
    case.program(1, commands(true));
    case.signal(vec![12000; 160], true);
    case.reverbs = reverbs;
    case.tables = linear_tables();
    case
}

fn commands(repeat: bool) -> Vec<Command> {
    vec![
        DIRECT,
        Command::VolumeControl { value: 16383 },
        envelope(0, 32767, 0),
        START_SAMPLE,
        if repeat { WAIT_FOREVER } else { Command::End },
    ]
}

pub fn linear_tables() -> Tables {
    let mut tables = resonance_audio::fixtures::playback_tables();
    let mix = &mut tables.mix;
    mix.volume = std::array::from_fn(|i| (i as f32 / 127.).min(1.));
    mix.alternate_volume = mix.volume;
    mix.volume_16_scale = 1. / (127 << 16) as f32;
    mix.controller_14_scale = 1. / 16383.;
    mix.pan_16_scale = 1. / (63 << 16) as f32;
    tables
}
