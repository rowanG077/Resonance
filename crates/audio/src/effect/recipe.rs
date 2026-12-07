//! Only authored effect instructions and entry voices belong in each cue.
use super::*;
use crate::{
    data::{Command, Event, EventKind, Note, Resources, Score, ScoreOrigin, VoiceSource},
    music_voice::Controls,
    package::editable::Sample,
};
use std::collections::BTreeMap;

pub const TABLES: &str = "audio/synthesis.jsonc";

#[asset(strict, sparse(duration_ticks), omit_none)]
pub struct Recipe {
    #[asset_schema(as = "BTreeMap<u16, ProgramSource>")]
    #[serde(deserialize_with = "symphonia_script::schema::id_table")]
    pub programs: BTreeMap<u16, ProgramSource>,
    #[serde(
        default,
        skip_serializing_if = "BTreeMap::is_empty",
        deserialize_with = "symphonia_script::schema::id_table"
    )]
    #[asset_schema(as = "BTreeMap<u16, Sample>")]
    pub samples: BTreeMap<u16, Sample>,
    pub voices: Vec<Voices>,
    pub duration_ticks: u32,
    pub reverbs: Option<crate::reverb::Presets>,
}

#[asset]
#[serde(untagged)]
pub enum ProgramSource {
    Inline(Vec<Command>),
    Shared(String),
}

/// One reusable program with its direct sample bindings. It cannot include
/// another document; calls resolve within the consuming cue's program table.
#[asset(strict)]
pub struct SharedProgram {
    pub instructions: Vec<Command>,
    #[serde(
        default,
        skip_serializing_if = "BTreeMap::is_empty",
        deserialize_with = "symphonia_script::schema::id_table"
    )]
    #[asset_schema(as = "BTreeMap<u16, Sample>")]
    pub samples: BTreeMap<u16, Sample>,
}

/// Voices started together. The group shares allocation limits across cue uses;
/// timing and release behavior live in the programs, not sequence wrappers.
#[asset(strict, sparse(channel))]
pub struct Voices {
    pub group: u16,
    pub notes: Vec<Note>,
    pub channel: u8,
}

impl Recipe {
    pub(super) fn prepare(
        mut self,
        reverbs: [[f32; 5]; 2],
        read: &mut impl FnMut(&str, usize) -> Result<Arc<[u8]>>,
        cache: &mut SampleCache,
    ) -> Result<Loaded> {
        let mut programs = BTreeMap::new();
        for (id, source) in self.programs {
            let instructions = match source {
                ProgramSource::Inline(code) => code,
                ProgramSource::Shared(path) => {
                    crate::package::relative_path(&path)?;
                    let shared: SharedProgram =
                        serde_json::from_slice(&read(&path, 16 * 1024 * 1024)?)
                            .with_context(|| format!("shared effect program {path}"))?;
                    for (sample, binding) in shared.samples {
                        if let Some(previous) = self.samples.get(&sample) {
                            ensure!(
                                previous == &binding,
                                "conflicting sample {sample} in shared effect program {path}"
                            );
                        } else {
                            self.samples.insert(sample, binding);
                        }
                    }
                    shared.instructions
                }
            };
            programs.insert(id, instructions);
        }
        let tables = serde_json::from_slice(&read(TABLES, 4 * 1024 * 1024)?)?;
        let samples = cache.load(self.samples, read)?;
        Loaded::new(
            Resources { programs, samples },
            Score::effect(self.duration_ticks, self.voices),
            tables,
            reverbs,
        )
    }
}

impl Score {
    /// Entry notes start together. Their programs and live controls own
    /// release, so effects never inherit arrangement note lengths.
    pub fn effect(end_tick: u32, voices: Vec<Voices>) -> Self {
        Score {
            origin: ScoreOrigin::SoundEffect,
            initial_bpm_1024: 120 * 1024,
            loop_start_tick: 0,
            end_tick,
            tempos: vec![],
            controls: [Controls::default(); 16],
            first_events: voices
                .into_iter()
                .map(|voices| Event {
                    tick: 0,
                    channel: voices.channel,
                    kind: EventKind::Notes {
                        source: VoiceSource::SoundEffect { id: voices.group },
                        voices: voices.notes,
                        length: 0,
                    },
                })
                .collect(),
            loop_events: vec![],
        }
    }
}
