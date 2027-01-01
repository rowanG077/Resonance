//! Nintendo `GameCube` DSP-ADPCM primitives used by `MusyX` sample directories.
//!
//! The `GameCube` DSP consumes eight-byte frames: one predictor/scale byte and
//! fourteen signed four-bit samples.  This module intentionally contains no
//! container assumptions; callers provide the coefficient table and the exact
//! decoded sample count from a `MusyX` section-two entry.

use thiserror::Error;

#[derive(Debug, Error, PartialEq, Eq)]
pub enum DspError {
    #[error("DSP sample count {0} is too large")]
    SampleCount(u32),
    #[error("DSP payload is {actual} bytes, but at least {required} are required")]
    PayloadShort { actual: usize, required: usize },
    #[error("DSP frame {frame} selects invalid predictor {predictor}")]
    Predictor { frame: usize, predictor: u8 },
    #[error("DSP sample range {start}..{end} is reversed")]
    SampleRange { start: u32, end: u32 },
}

#[derive(Clone, Copy, Debug)]
pub struct State {
    pub predictor_scale: u8,
    /// (yn1, yn2), in decoder recurrence order.
    pub history: [i16; 2],
}

/// Return the encoded bytes needed for `sample_count` samples in ordinary
/// `GameCube` DSP-ADPCM.  The final partial frame uses two header/rounding bytes
/// plus one byte per pair of nibbles.
#[must_use]
pub fn encoded_size(sample_count: u32) -> usize {
    // A header per started frame and one byte per pair of signed nibbles.
    (sample_count.div_ceil(14) + sample_count.div_ceil(2)) as usize
}

/// Decode a mono `GameCube` DSP-ADPCM payload.
///
/// `coefficients[predictor]` contains the two signed predictor coefficients.
/// `history` is the `(yn1, yn2)` state before the first frame; ordinary `MusyX`
/// samples use `[0, 0]`. Decoding rounds with a `+1024` bias and clamps
/// each sample to the signed 16-bit range.
///
/// # Errors
///
/// Returns an error when the payload is too short, the sample count cannot be
/// represented by the host, or a frame selects a predictor outside the eight
/// coefficient pairs supplied by the sample directory.
#[allow(clippy::cast_possible_truncation)]
pub fn decode(
    payload: &[u8],
    sample_count: u32,
    coefficients: [[i16; 2]; 8],
    history: [i16; 2],
) -> Result<Vec<i16>, DspError> {
    decode_range(
        payload,
        0..sample_count,
        coefficients,
        State {
            predictor_scale: payload.first().copied().unwrap_or(0),
            history,
        },
    )
}

/// Decode a sample interval with an explicit predictor/scale and history at
/// its first nibble. MusyX restores this state on every loop, even when the
/// loop begins partway through a fourteen-sample ADPCM frame.
pub fn decode_range(
    payload: &[u8],
    range: std::ops::Range<u32>,
    coefficients: [[i16; 2]; 8],
    state: State,
) -> Result<Vec<i16>, DspError> {
    if range.start > range.end {
        return Err(DspError::SampleRange {
            start: range.start,
            end: range.end,
        });
    }
    if range.end > 0x00ff_ffff {
        return Err(DspError::SampleCount(range.end));
    }
    let required = encoded_size(range.end);
    if payload.len() < required {
        return Err(DspError::PayloadShort {
            actual: payload.len(),
            required,
        });
    }
    if range.is_empty() {
        return Ok(Vec::new());
    }
    let mut output = Vec::with_capacity(range.len());
    let mut history = state.history.map(i64::from);
    // Each frame has one header and at most fourteen samples. The initial
    // predictor comes from the caller even on a partial-frame loop restart.
    let first = (range.start / 14) as usize;
    for (frame, bytes) in payload[..required].chunks(8).enumerate().skip(first) {
        let header = if frame == first {
            state.predictor_scale
        } else {
            bytes[0]
        };
        let predictor = header >> 4;
        let Some(pair) = coefficients.get(usize::from(predictor)) else {
            return Err(DspError::Predictor { frame, predictor });
        };
        let [a, b] = pair.map(i64::from);
        let base = frame * 14;
        let start = (range.start as usize).saturating_sub(base);
        let end = (range.end as usize - base).min(14);
        for i in start..end {
            let packed = bytes[1 + i / 2];
            // Move the selected nibble to the sign position before shifting back.
            let nibble = ((packed << (4 * (i % 2))) as i8) >> 4;
            let delta = i64::from(nibble) << (header & 15);
            let prediction = (1024 + a * history[0] + b * history[1]) >> 11;
            let sample = (delta + prediction).clamp(i64::from(i16::MIN), i64::from(i16::MAX));
            output.push(sample as i16);
            history = [sample, history[0]];
        }
    }
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_signed_nibbles_and_predictor_state() {
        let samples = |header, bytes, count| {
            let mut frame = [0; 8];
            frame[..3].copy_from_slice(&[header, bytes, 0xf8]);
            decode(&frame, count, [[0; 2]; 8], [0; 2]).unwrap()
        };
        assert_eq!(samples(0, 0x17, 4), [1, 7, -1, -8]);
        assert_eq!(samples(1, 0x12, 2), [2, 4]);
    }

    #[test]
    fn rejects_short_payload_and_bad_predictor() {
        let first = |bytes: &[u8]| decode(bytes, 1, [[0; 2]; 8], [0; 2]).unwrap_err();
        let short = DspError::PayloadShort {
            actual: 0,
            required: 2,
        };
        assert_eq!(first(&[]), short);
        let bad = DspError::Predictor {
            frame: 0,
            predictor: 8,
        };
        assert_eq!(first(&[0x80, 0, 0, 0, 0, 0, 0, 0]), bad);
    }

    #[test]
    fn predictor_accumulation_does_not_overflow_before_saturation() {
        assert_eq!(
            decode(&[0x0f, 0x70], 1, [[32767; 2]; 8], [32767; 2]).unwrap(),
            [32767]
        );
        assert_eq!(
            decode(&[], u32::MAX, [[0; 2]; 8], [0; 2]),
            Err(DspError::SampleCount(u32::MAX))
        );
    }

    #[test]
    fn partial_frame_loop_restores_history_then_reads_the_next_header() {
        let resume = |pcm: &[u8], range, feedback, previous| {
            let state = State {
                predictor_scale: 0,
                history: [previous, 0],
            };
            decode_range(pcm, range, [[feedback, 0]; 8], state)
        };
        let partial = [0, 0x01, 0xf0];
        let split = [0, 0, 0, 0, 0, 0, 0, 1, 1, 0x77];
        assert_eq!(resume(&partial, 1..3, 1024, 100).unwrap(), [51, 25]);
        assert_eq!(resume(&split, 13..16, 0, 0).unwrap(), [1, 14, 14]);
        let reversed = std::ops::Range { start: 10, end: 9 };
        assert!(resume(&split, reversed, 0, 0).is_err());
    }
}
