//! A weak lookup for immutable, validated cues owned by scenes or startup.
use super::{Cache, PreparedEffect};
use anyhow::Result;
use resonance_content::sound::Definition;
use std::sync::{Arc, Weak};

pub(super) type Key = (Vec<u8>, [[u32; 5]; 2]);

struct Input {
    path: String,
    limit: usize,
    bytes: Weak<[u8]>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::field_audio::fixtures::fixture;

    use resonance_content::{diagnostics::Diagnostics, library::Library, prepared::Files};

    const PATH: &str = "audio/sounds/test-cue/sound.jsonc";
    const SHARED: &str = "audio/effects/programs/shared/program.jsonc";
    const SAMPLE: &str = "audio/instruments/test.flac";
    const REVERBS: [[f32; 5]; 2] = [[0.5, 0.5, 1., 0.5, 0.]; 2];

    fn prepare(
        cache: &mut Cache,
        library: &Library,
        reverbs: [[f32; 5]; 2],
    ) -> Result<(Arc<PreparedEffect>, Files)> {
        let mut snapshot = library.snapshot();
        cache.samples = Default::default();
        let key = resonance_content::sound::Key::new("audio/sounds/test-cue")?;
        let sound = snapshot.capture_resource(&key)?;
        let effect = cache.prepare_effect(&sound, reverbs, &mut |path, limit| {
            snapshot.read(path, limit)
        })?;
        Ok((
            effect,
            Files::from_snapshot(snapshot, || false, Diagnostics::new(true))?,
        ))
    }

    #[test]
    fn prepared_cues_share_exact_inputs_and_invalidate_nested_edits_and_reverbs() -> Result<()> {
        let root = fixture()?;
        let mut shared = root.share_program(PATH, SHARED, false)?;
        let mut definition: Definition = root.read(PATH)?;
        let mut library = root.library()?;
        let mut cache = Cache::default();
        let mut owners = Vec::new();
        let (mut previous, files) = prepare(&mut cache, &library, REVERBS)?;
        owners.push(files);
        let (same, files) = prepare(&mut cache, &library, REVERBS)?;
        owners.push(files);
        resonance_content::observe!(
            Arc::ptr_eq(&previous, &same),
            owners[0].keys().collect::<Vec<_>>() => owners[1].keys().collect::<Vec<_>>(),
        );
        for edit in 0..4 {
            match edit {
                0 => {
                    shared.instructions.insert(
                        0,
                        resonance_audio::data::Command::VolumeControl { value: 16380 },
                    );
                    root.save(SHARED, &shared)?;
                }
                1 => root.mono(SAMPLE, &[8192, 4096], 22050)?,
                2 => {
                    let path = resonance_audio::effect::recipe::TABLES;
                    let mut tables: serde_json::Value = root.read(path)?;
                    let previous = tables["mix"]["volume_16_scale"].as_f64().unwrap();
                    tables["mix"]["volume_16_scale"] = serde_json::json!(previous * 0.5);
                    root.save(path, &tables)?;
                }
                3 => {
                    let Definition::Synthesized(recipe) = &mut definition else {
                        unreachable!()
                    };
                    recipe.duration_ticks += 1;
                    root.save(PATH, &definition)?;
                }
                _ => unreachable!(),
            }
            library = root.library()?;
            let (current, files) = prepare(&mut cache, &library, REVERBS)?;
            owners.push(files);
            assert!(
                !Arc::ptr_eq(&previous, &current),
                "edit {edit} reused stale playback data"
            );
            previous = current;
        }
        let mut reverbs = REVERBS;
        reverbs[0][2] = 2.;
        let (changed, files) = prepare(&mut cache, &library, reverbs)?;
        owners.push(files);
        assert!(!Arc::ptr_eq(&previous, &changed));
        assert_eq!(changed.program().unwrap().reverbs(), reverbs);
        std::fs::remove_file(root.path().join(SAMPLE))?;
        assert!(
            prepare(&mut cache, &library, REVERBS).is_err(),
            "warm cue hid a missing sample"
        );
        // Editing the root to remove that sample must not replay obsolete reads.
        root.write(
            PATH,
            br#"{"kind":"silence","frames":128,"sample_rate":32000}"#,
        )?;
        library = root.library()?;
        let (_, files) = prepare(&mut cache, &library, REVERBS)?;
        assert_eq!(files.keys().map(String::as_str).collect::<Vec<_>>(), [PATH]);
        Ok(())
    }
}
pub(super) struct Entry {
    inputs: Vec<Input>,
    prepared: Weak<PreparedEffect>,
}

impl Entry {
    pub(super) fn live(&self) -> bool {
        self.prepared.strong_count() > 0 && self.inputs.iter().all(|i| i.bytes.strong_count() > 0)
    }

    fn reuse(
        &self,
        read: &mut impl FnMut(&str, usize) -> Result<Arc<[u8]>>,
    ) -> Result<Option<Arc<PreparedEffect>>> {
        let Some(prepared) = self.prepared.upgrade() else {
            return Ok(None);
        };
        // Replay in discovery order. An edit may remove subsequent dependencies.
        for input in &self.inputs {
            let Some(previous) = input.bytes.upgrade() else {
                return Ok(None);
            };
            if !resonance_content::same_bytes(&previous, &read(&input.path, input.limit)?) {
                return Ok(None);
            }
        }
        Ok(Some(prepared))
    }
}

impl Cache {
    pub(super) fn prepare_effect(
        &mut self,
        sound: &Definition,
        reverbs: [[f32; 5]; 2],
        read: &mut impl FnMut(&str, usize) -> Result<Arc<[u8]>>,
    ) -> Result<Arc<PreparedEffect>> {
        // The snapshot already captured the cue. Equivalent aliases can share PCM
        // while edits must change the lookup before we replay nested reads.
        let key = (
            serde_json::to_vec(sound)?,
            reverbs.map(|row| row.map(f32::to_bits)),
        );
        if let Some(entry) = self.effects.get(&key)
            && let Some(prepared) = entry.reuse(read)?
        {
            #[cfg(test)]
            {
                self.effect_hits += 1;
            }
            return Ok(prepared);
        }
        let mut inputs: Vec<Input> = Vec::new();
        let mut tracked = |path: &str, limit| {
            let bytes = read(path, limit)?;
            if let Some(input) = inputs.iter_mut().find(|input| input.path == path) {
                input.limit = input.limit.min(limit);
            } else {
                inputs.push(Input {
                    path: path.to_owned(),
                    limit,
                    bytes: Arc::downgrade(&bytes),
                });
            }
            Ok(bytes)
        };
        let prepared = Arc::new(sound.clone().prepare_in(
            Some(reverbs),
            &mut tracked,
            &mut self.samples,
        )?);
        self.effects.insert(
            key,
            Entry {
                inputs,
                prepared: Arc::downgrade(&prepared),
            },
        );
        Ok(prepared)
    }
}
