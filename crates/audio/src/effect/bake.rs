//! Render uncomplicated one-shot cues once during import. Programmed timing,
//! release envelopes, loops and auxiliary routing retain their authored recipe.
use super::*;
use crate::data::Command;

pub fn simple_pcm(loaded: Arc<Loaded>) -> Result<Option<Vec<i16>>> {
    let resources = loaded.resources();
    let simple = |command: &Command| {
        matches!(
            command,
            Command::AgePeriod { .. }
                | Command::Interpolation { .. }
                | Command::SelectControl { .. }
                | Command::StartSample { .. }
                | Command::Wait { .. }
                | Command::StopSample
                | Command::SetAge { .. }
                | Command::End
        )
    };
    if loaded.score().first_events.is_empty()
        || resources
            .samples
            .values()
            .any(|sample| sample.loop_length != 0)
        || !resources.programs.values().flatten().all(simple)
    {
        return Ok(None);
    }
    let mut stream = crate::sequence::stream::Stream::new(loaded, false)?;
    let mut pcm = Vec::new();
    while let Some(block) = stream.block(LiveControls::default())? {
        if pcm.len() + block.len() * 2 > SOURCE_RATE as usize * 2 * 30 {
            return Ok(None);
        }
        for frame in block {
            if frame[1..].iter().flatten().any(|&v| v != 0)
                || frame[0].iter().any(|&v| i16::try_from(v).is_err())
            {
                return Ok(None);
            }
            pcm.extend(frame[0].map(|v| v as i16));
        }
    }
    Ok((!pcm.is_empty()).then_some(pcm))
}
