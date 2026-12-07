//! Shared song recordings, captured once with their effective mod-selected files.
use anyhow::{Context as ContextExt, Result, ensure};
use resonance_audio::recording::{Player, Prepared};
use resonance_audio::stream::{StreamIdentity, StreamReader};
use resonance_content::{field_audio::mix, library::Snapshot, music};
use std::{
    collections::BTreeMap,
    sync::{Arc, Weak},
};

pub(crate) struct Recording {
    main: Arc<Prepared>,
    pub(crate) gains: [f32; 128],
}

/// Weak references keep recordings owned by live scenes or startup.
pub(crate) type Recordings = BTreeMap<String, (StreamIdentity, Weak<Recording>)>;

impl Recording {
    pub(crate) fn cached(
        recordings: &mut Recordings,
        snapshot: &mut Snapshot,
        path: &str,
        cancelled: &impl Fn() -> bool,
    ) -> Result<Arc<Recording>> {
        let file = music::capture(snapshot, path, cancelled)?;
        let identity = file.identity()?;
        let gains = mix::Mix::music_gains(snapshot)?;
        recordings.retain(|_, (_, track)| track.strong_count() > 0);
        if let Some((original, track)) = recordings.get(path)
            && identity.as_ref() == Some(original)
            && let Some(recording) = track.upgrade()
            && recording.gains == gains
        {
            ensure!(!cancelled(), "music preparation cancelled");
            return Ok(recording);
        }
        let recording = Recording::prepare(file, gains, path, cancelled)?;
        if let Some(identity) = identity {
            recordings.insert(path.into(), (identity, Arc::downgrade(&recording)));
        }
        Ok(recording)
    }

    #[cfg(test)]
    pub(crate) fn test(
        pcm: &[[i16; 2]],
        repeat: Option<std::ops::Range<u32>>,
    ) -> Result<(Arc<Self>, std::fs::File)> {
        let mut file = tempfile::tempfile()?;
        let mut writer =
            resonance_formats::flac::Writer::new(&mut file, 2, resonance_audio::SOURCE_RATE)?;
        writer.write(pcm.as_flattened())?;
        writer.finish(repeat)?;
        let main = Prepared::new(file.try_clone()?)?;
        Ok((
            Arc::new(Self {
                main,
                gains: std::array::from_fn(|i| i as f32 / 127.),
            }),
            file,
        ))
    }

    pub(crate) fn capture(
        snapshot: &mut Snapshot,
        path: &str,
        cancelled: &impl Fn() -> bool,
    ) -> Result<Arc<Self>> {
        let captured = music::capture(snapshot, path, cancelled)
            .with_context(|| format!("music recording {path}"))?;
        let gains = mix::Mix::music_gains(snapshot)?;
        Self::prepare(captured, gains, path, cancelled)
    }

    fn prepare(
        captured: StreamReader,
        gains: [f32; 128],
        path: &str,
        cancelled: &impl Fn() -> bool,
    ) -> Result<Arc<Self>> {
        let main = Prepared::from_source(captured).with_context(|| format!("music FLAC {path}"))?;
        ensure!(!cancelled(), "music preparation cancelled");
        Ok(Arc::new(Self { main, gains }))
    }

    pub(crate) fn start(&self) -> Result<Player> {
        self.main.start(resonance_audio::SOURCE_RATE)
    }
}
