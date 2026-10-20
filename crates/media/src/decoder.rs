//! An MPEG-1 elementary stream supplies pictures in coding order. plmpeg
//! reconstructs the reference pictures and emits them in display order.
use crate::{AudioChunk, DecodeResult, StreamReader, VideoFrame};
use anyhow::{Context, Result, ensure};
use plmpeg::{DecodeStatus, Decoder, Frame, FrameRate};
use resonance_audio::flac;
use std::{
    io::{BufRead, BufReader, Read, Seek},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::SyncSender,
    },
    time::Duration,
};

pub struct Mpeg1 {
    input: BufReader<StreamReader>,
    decoder: Decoder,
    dimensions: [u32; 2],
    pub(super) rate: FrameRate,
}

fn feed(input: &mut impl BufRead, decoder: &mut Decoder) -> Result<()> {
    let bytes = input.fill_buf()?;
    if bytes.is_empty() {
        decoder.finish();
    } else {
        ensure!(
            decoder.buffered_bytes() < 16 * 1024 * 1024,
            "oversized MPEG-1 picture"
        );
        decoder.push(bytes)?;
        let size = bytes.len();
        input.consume(size);
    }
    Ok(())
}

impl Mpeg1 {
    pub fn new(mut source: StreamReader) -> Result<Self> {
        source.rewind()?;
        let mut input = BufReader::with_capacity(64 * 1024, source);
        let mut decoder = Decoder::new();
        let sequence = loop {
            if let Some(sequence) = decoder.read_header()? {
                break sequence;
            }
            feed(&mut input, &mut decoder)?;
        };
        ensure!(
            sequence.width <= 3840 && sequence.height <= 2160,
            "movie exceeds 3840×2160"
        );
        Ok(Self {
            input,
            decoder,
            dimensions: [sequence.width as u32, sequence.height as u32],
            rate: sequence.frame_rate,
        })
    }

    pub fn dimensions(&self) -> [u32; 2] {
        self.dimensions
    }

    pub fn next_frame(&mut self) -> Result<Option<VideoFrame>> {
        loop {
            match self.decoder.decode()? {
                DecodeStatus::NeedMoreData => feed(&mut self.input, &mut self.decoder)?,
                DecodeStatus::EndOfStream => return Ok(None),
                DecodeStatus::FrameReady => {
                    let index = u32::try_from(self.decoder.frames_decoded() - 1)?;
                    let frame = self.decoder.frame().context("missing MPEG-1 picture")?;
                    let [width, height] = self.dimensions;
                    return Ok(Some(VideoFrame {
                        index,
                        timestamp: timestamp(self.rate, index),
                        width,
                        height,
                        rgba: rgba(frame),
                    }));
                }
            }
        }
    }
}

// Compute from the frame number each time so 30000/1001 never accumulates
// the rounding error of a single frame's duration.
pub(super) fn timestamp(rate: FrameRate, index: u32) -> Duration {
    Duration::from_secs_f64(
        f64::from(index) * f64::from(rate.denominator) / f64::from(rate.numerator),
    )
}

/// Offline capture planning counts picture start codes in the pinned video.
/// The rolling four bytes also cover codes crossing read boundaries.
pub(super) fn timestamps(mut source: StreamReader, rate: FrameRate) -> Result<Vec<Duration>> {
    source.rewind()?;
    let mut buffer = vec![0; 128 * 1024];
    let mut window = u32::MAX;
    let mut times = Vec::new();
    loop {
        let len = source.read(&mut buffer)?;
        if len == 0 {
            break;
        }
        for &byte in &buffer[..len] {
            window = (window << 8) | u32::from(byte);
            if window == 0x0000_0100 {
                times.push(timestamp(rate, times.len().try_into()?));
            }
        }
    }
    ensure!(!times.is_empty(), "movie contains no video frames");
    Ok(times)
}

/// Studio-range BT.601. Chroma is shared by 2×2 luma samples. Each plane
/// includes macroblock padding outside the display rectangle.
fn rgba(frame: &Frame) -> Vec<u8> {
    let mut pixels = vec![0; frame.width * frame.height * 4];
    for (row, line) in pixels.chunks_exact_mut(frame.width * 4).enumerate() {
        let luma = &frame.y.data[row * frame.y.width..][..frame.width];
        let cb = &frame.cb.data[row / 2 * frame.cb.width..];
        let cr = &frame.cr.data[row / 2 * frame.cr.width..];
        for (x, pair) in line.chunks_mut(8).enumerate() {
            let u = i32::from(cb[x]) - 128;
            let v = i32::from(cr[x]) - 128;
            for (pixel, &y) in pair.as_chunks_mut::<4>().0.iter_mut().zip(&luma[x * 2..]) {
                let y = 298 * (i32::from(y) - 16) + 128;
                let channel = |c: i32| ((y + c) >> 8).clamp(0, 255) as u8;
                *pixel = [
                    channel(409 * v),
                    channel(-100 * u - 208 * v),
                    channel(516 * u),
                    255,
                ];
            }
        }
    }
    pixels
}

pub(super) fn audio(
    mut reader: flac::Reader<'_>,
    stop: &AtomicBool,
    sender: &SyncSender<DecodeResult<AudioChunk>>,
) -> Result<()> {
    let format = reader.format();
    let mut frame = 0;
    let mut pcm = Vec::new();
    while frame < format.frames && !stop.load(Ordering::Acquire) {
        pcm.clear();
        reader.append_block(frame, &mut pcm)?;
        let chunk = AudioChunk {
            start_frame: u64::from(frame),
            timestamp: Duration::from_secs_f64(f64::from(frame) / f64::from(format.sample_rate)),
            samples: pcm
                .iter()
                .map(|&sample| f32::from(sample) / 32768.)
                .collect(),
        };
        frame += (pcm.len() / 2) as u32;
        sender
            .send(Ok(Some(chunk)))
            .context("movie consumer closed")?;
    }
    Ok(())
}
