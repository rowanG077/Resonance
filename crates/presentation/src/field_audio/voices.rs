//! Weak voice views; active scenes, recent encounters and startup own the PCM.
use super::Clip;
use anyhow::{Context, Result};
use resonance_content::{
    field_audio::{Voice as Metadata, speech::Source},
    media::Reader,
    sound::Definition as Sound,
};
use std::{
    collections::BTreeMap,
    sync::{Arc, Weak},
};

type Key = (String, Option<u32>);

#[derive(Default)]
pub(super) struct Cache {
    entries: BTreeMap<Key, Weak<Clip>>,
    #[cfg(test)]
    hits: usize,
}

impl Cache {
    pub(super) fn prepare(&mut self, voice: &Sound, mut reader: impl Reader) -> Result<Arc<Clip>> {
        let (source, sample_rate) = voice.voice().context("sound is not a recorded voice")?;
        let path = match source.resolve(&mut reader)? {
            Source::Silence { silence } => {
                return Ok(Arc::new(Clip::silence(silence, sample_rate)?));
            }
            Source::Wave(path) => path,
        };
        // A replacement may be longer. Apply the tighter bound only after
        // reading the current header, never from the previous recording.
        let bytes = reader.read(&path)?;
        let key = (path, sample_rate);
        if let Some(clip) = self.entries.get(&key).and_then(Weak::upgrade)
            && resonance_content::same_bytes(&clip.bytes, &bytes)
        {
            #[cfg(test)]
            {
                self.hits += 1;
            }
            return Ok(clip);
        }
        let metadata = Metadata::from_wave(&key.0, sample_rate, &bytes)?;
        let clip = Clip::capture(&metadata, bytes)?;
        self.entries.insert(key, Arc::downgrade(&clip));
        Ok(clip)
    }

    pub(super) fn prune(&mut self) {
        self.entries.retain(|_, clip| clip.strong_count() > 0);
    }
    pub(super) fn adopt(&mut self, other: Self) {
        self.entries.extend(other.entries);
        self.prune();
    }
    #[cfg(test)]
    pub(super) fn hits(&self) -> usize {
        self.hits
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::field_audio::named_tests::{fixture, flac, write};
    use resonance_content::{diagnostics::Diagnostics, library::Library, prepared::Files};
    const PATH: &str = "audio/speech/cache-test.flac";

    fn prepare(
        cache: &mut Cache,
        library: &Library,
        rate: Option<u32>,
    ) -> Result<(Arc<Clip>, Files)> {
        let mut snapshot = library.snapshot();
        let clip = cache.prepare(
            &Sound::Voice {
                source: Source::Wave(PATH.into()),
                sample_rate: rate,
            },
            &mut snapshot,
        )?;
        Ok((
            clip,
            Files::from_snapshot(snapshot, || false, Diagnostics::new(true))?,
        ))
    }

    #[test]
    fn cached_speech_reuses_views_and_tracks_wave_and_clock_edits() -> Result<()> {
        let root = fixture()?;
        write(
            root.path(),
            PATH,
            &flac(&[1024, -1024, 2048, -2048], 32000)?,
        )?;
        let library = Library::open(root.path(), &[])?;
        let mut cache = Cache::default();
        let (first, first_files) = prepare(&mut cache, &library, None)?;
        let (alias, alias_files) = prepare(&mut cache, &library, None)?;
        assert!(Arc::ptr_eq(&first, &alias));
        assert_eq!(cache.hits(), 1);
        assert_eq!(
            first_files.keys().collect::<Vec<_>>(),
            alias_files.keys().collect::<Vec<_>>()
        );
        let (clocked, _) = prepare(&mut cache, &library, Some(24000))?;
        assert_eq!(clocked.rate, 24000);
        assert_eq!(first.rate, 32000);
        assert!(!Arc::ptr_eq(&first, &clocked));
        write(
            root.path(),
            PATH,
            &flac(&[-4096, 4096, -8192, 8192], 22050)?,
        )?;
        let (edited, _) = prepare(&mut cache, &library, None)?;
        assert!(!Arc::ptr_eq(&first, &edited));
        assert_eq!(edited.rate, 22050);
        assert!(edited.value(0) < 0 && first.value(0) > 0);
        let (clocked_edit, _) = prepare(&mut cache, &library, Some(24000))?;
        assert_eq!(clocked_edit.rate, 24000);
        assert!(!Arc::ptr_eq(&clocked, &clocked_edit));
        // Constant samples compress too well to exceed the shorter clip's size limit.
        let previous_limit = edited.sample_count() * 2 + 1024 * 1024;
        let mut state = 1u32;
        let noise: Vec<_> = (0..550_000)
            .map(|_| {
                state = state.wrapping_mul(1664525).wrapping_add(1013904223);
                (state >> 16) as i16
            })
            .collect();
        let replacement = flac(&noise, 32000)?;
        assert!(replacement.len() > previous_limit);
        write(root.path(), PATH, &replacement)?;
        let (longer, _) = prepare(&mut cache, &library, None)?;
        assert_eq!(longer.sample_count(), noise.len());
        std::fs::remove_file(root.path().join(PATH))?;
        assert!(prepare(&mut cache, &library, None).is_err());
        write(root.path(), PATH, b"invalid wave")?;
        assert!(prepare(&mut cache, &library, None).is_err());
        write(root.path(), PATH, &flac(&[1024, -1024], 32000)?)?;
        assert!(prepare(&mut cache, &library, Some(0)).is_err());
        Ok(())
    }
}
