//! Shared disk and synthesizer inputs for menu, field and battle audio tests.
use anyhow::{Context, Result};
use resonance_audio::{
    data::{Command, Resources, Score},
    effect::{
        Definition, Prepared, Recipe,
        recipe::{ProgramSource, SharedProgram},
    },
    music_voice::Tables,
    package::{
        Loaded,
        editable::{Program, Sample},
    },
};
use resonance_content::library::{self, Library, Mod};
use std::{fs, path::Path, sync::Arc};

#[track_caller]
pub fn rejected<T>(result: Result<T>, reason: &str) {
    let Err(error) = result else {
        panic!("expected rejection for {reason}")
    };
    assert!(
        format!("{error:#}").contains(reason),
        "expected {reason}, got {error:#}"
    );
}

/// The offline driver and both production decoders expose interleaved stereo.
/// Assert lengths explicitly so an early EOF cannot pass as a silent tail.
pub trait TestPcm: Iterator<Item = f32> + Sized {
    #[track_caller]
    fn expect_output(&mut self, frames: usize, expected: [f32; 2]) {
        for frame in 0..frames {
            assert_eq!(
                [self.next(), self.next()],
                expected.map(Some),
                "PCM frame {frame}"
            );
        }
    }

    #[track_caller]
    fn samples(&mut self, count: usize) -> Vec<f32> {
        let samples: Vec<_> = self.take(count).collect();
        assert_eq!(samples.len(), count, "short PCM window");
        samples
    }
}
impl<T: Iterator<Item = f32>> TestPcm for T {}

pub fn test_music() -> Arc<super::Recording> {
    super::Recording::test(&[[12000; 2]; 160], Some(0..160))
        .unwrap()
        .0
}

pub(crate) struct Package(tempfile::TempDir);

impl Package {
    pub fn new() -> Result<Self> {
        Ok(Self(tempfile::tempdir()?))
    }

    pub fn base() -> Result<Self> {
        let root = Self::new()?;
        root.save(
            library::DESCRIPTOR,
            &library::Descriptor {
                version: library::VERSION,
                game: library::GAME.into(),
            },
        )?;
        Ok(root)
    }

    pub fn path(&self) -> &Path {
        self.0.path()
    }

    pub fn library(&self) -> Result<Library> {
        Library::open(self.path(), &[])
    }

    pub fn modded(&self, name: &str, overlay: &Self) -> Result<Library> {
        Library::open(
            self.path(),
            &[Mod {
                name: name.into(),
                root: overlay.path().into(),
            }],
        )
    }

    pub fn write(&self, path: &str, bytes: &[u8]) -> Result<()> {
        let path = self.path().join(path);
        fs::create_dir_all(path.parent().unwrap())?;
        fs::write(&path, bytes).with_context(|| format!("write {}", path.display()))
    }

    pub fn save(&self, path: &str, value: &impl serde::Serialize) -> Result<()> {
        self.write(path, &serde_json::to_vec(value)?)
    }

    pub fn read<T: serde::de::DeserializeOwned>(&self, path: &str) -> Result<T> {
        let bytes = fs::read(self.path().join(path))?;
        serde_json::from_slice(&bytes).with_context(|| format!("read fixture {path}"))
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

    pub fn effect(&self, owner: &str, program: &Program) -> Result<()> {
        let file = format!("{owner}/recipe.jsonc");
        self.save(
            &file,
            &Definition::Synthesized(Recipe::from_program(program)?),
        )?;
        self.save(
            &format!("{owner}/sound.jsonc"),
            &resonance_content::sound::Definition::Effect { file },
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

pub const DRY: [[f32; 5]; 2] = [[0., 0., 1., 0., 0.]; 2];

pub fn program(sample: &str) -> Program {
    let (resources, score, tables) = score_data(1);
    let sample = Sample {
        silence: None,
        path: sample.into(),
        key: 60,
        loop_start: 0,
        loop_length: 0,
    };
    Program {
        programs: resources.programs,
        samples: [(1, sample)].into(),
        score,
        tables,
        reverbs: None,
    }
}

pub fn broken_score(id: u16, reverbs: [[f32; 5]; 2]) -> Result<Arc<Prepared>> {
    let (mut resources, score, tables) = score_data(id);
    resources.programs.insert(
        1,
        vec![Command::Jump {
            program: 1,
            instruction: 0,
        }],
    );
    Ok(Arc::new(
        Loaded::new(resources, score, tables, reverbs)?.into(),
    ))
}

pub fn tone(
    id: u16,
    amplitude: i16,
    frames: usize,
    repeat: bool,
    max_voices: u8,
) -> Result<Arc<Prepared>> {
    let (resources, score, tables) = tone_data(id, amplitude, frames, repeat, max_voices);
    Ok(Arc::new(Loaded::new(resources, score, tables, DRY)?.into()))
}

pub fn score_data(id: u16) -> (Resources, Score, Tables) {
    tone_data(id, 12000, 160, true, 1)
}

fn tone_data(
    id: u16,
    amplitude: i16,
    frames: usize,
    repeat: bool,
    max_voices: u8,
) -> (Resources, Score, Tables) {
    use resonance_audio::{data::*, envelope, music_voice::Controls, sample::Sample};
    let wait = Command::Wait {
        milliseconds: None,
        from_start: false,
        key_off: false,
        sample_end: false,
    };
    let program = vec![
        Command::Interpolation {
            mode: Interpolation::Direct,
            coefficients: 0,
        },
        Command::VolumeControl { value: 16383 },
        Command::Envelope {
            envelope: Envelope::Ordinary(envelope::Parameters::default()),
        },
        Command::StartSample { sample: 1 },
        if repeat { wait } else { Command::End },
    ];
    let sample = Sample {
        key: 60,
        rate: 32000,
        pcm: vec![amplitude; frames],
        loop_start: 0,
        loop_length: if repeat { frames as u32 } else { 0 },
        loop_pcm: if repeat {
            vec![amplitude; frames]
        } else {
            vec![]
        },
    };
    let resources = Resources {
        programs: [(1, program)].into(),
        samples: [(1, Arc::new(sample))].into(),
    };
    let note = Note {
        macro_id: 1,
        key: 60,
        velocity: 127,
        pan: 64,
        priority: 9,
        max_voices,
    };
    let kind = EventKind::Notes {
        source: VoiceSource::SoundEffect { id },
        voices: vec![note],
        length: u16::MAX,
    };
    let score = Score {
        origin: ScoreOrigin::SoundEffect,
        initial_bpm_1024: 120 * 1024,
        loop_start_tick: 0,
        end_tick: u32::from(u16::MAX),
        tempos: vec![],
        controls: [Controls::default(); 16],
        first_events: vec![Event {
            tick: 0,
            channel: 0,
            kind,
        }],
        loop_events: vec![],
    };
    (resources, score, linear_tables())
}

fn linear_tables() -> Tables {
    use resonance_audio::{dls, mix, modulation, resample};
    let volume = std::array::from_fn(|i| (i as f32 / 127.).min(1.));
    Tables {
        mix: mix::Tables {
            volume,
            alternate_volume: volume,
            pan: [1.; 4],
            volume_16_scale: 1. / (127 << 16) as f32,
            controller_14_scale: 1. / 16383.,
            pan_16_scale: 1. / (63 << 16) as f32,
            spatial: None,
        },
        dls: dls::Tables {
            attenuation: [0; 194],
        },
        modulation: modulation::Tables {
            sine: [0; 1024],
            tremolo: [1.; 5],
        },
        coefficients: resample::Coefficients([[[0; 4]; 128]; 4]),
    }
}
