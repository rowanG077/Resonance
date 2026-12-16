//! Streaming playback of the original H4M movies.
use crate::{StreamReader, VideoFrame};
use anyhow::{Context, Result, ensure};
use std::{
    collections::BTreeMap,
    io::{BufReader, Read},
    time::Duration,
};

pub(super) fn is_h4m(source: &StreamReader) -> Result<bool> {
    let mut magic = [0; 5];
    source.clone().read_exact(&mut magic)?;
    Ok(&magic == b"HVQM4")
}

pub(super) struct Video {
    decoder: h4m::VideoDecoder<BufReader<StreamReader>>,
    pending: BTreeMap<u32, VideoFrame>,
    next: u32,
}

impl Video {
    pub fn new(source: StreamReader) -> Result<Self> {
        let decoder = h4m::VideoDecoder::with_limits(
            BufReader::new(source),
            h4m::VideoLimits {
                max_pixels: 640 * 480,
                max_frame_bytes: 4 * 1024 * 1024,
            },
        )?;
        let header = decoder.header();
        let info = header.video();
        ensure!(
            info.width() <= 640
                && info.height() <= 480
                && info.sampling() == h4m::ChromaSampling::Yuv420
                && (1..=100_000).contains(&header.video_frames())
                && (10_000..=100_000).contains(&header.microseconds_per_frame())
                && u64::from(header.video_frames()) * u64::from(header.microseconds_per_frame())
                    <= 3_600_000_000,
            "unsupported H4M dimensions or timing"
        );
        Ok(Self {
            decoder,
            pending: BTreeMap::new(),
            next: 0,
        })
    }

    pub fn header(&self) -> h4m::Header {
        *self.decoder.header()
    }

    pub fn next_frame(&mut self) -> Result<Option<VideoFrame>> {
        let header = self.header();
        loop {
            if let Some(frame) = self.pending.remove(&self.next) {
                self.next += 1;
                return Ok(Some(frame));
            }
            let Some(frame) = self.decoder.next_frame()? else {
                ensure!(
                    self.next == header.video_frames(),
                    "missing H4M display frames"
                );
                return Ok(None);
            };
            let index = frame.display_index();
            ensure!(
                (self.next..header.video_frames()).contains(&index)
                    && !self.pending.contains_key(&index),
                "invalid or repeated H4M display index"
            );
            let image = VideoFrame {
                index,
                timestamp: Duration::from_micros(u64::from(header.microseconds_per_frame()))
                    * index,
                width: u32::from(frame.info().width()),
                height: u32::from(frame.info().height()),
                rgba: rgba(frame),
            };
            if index == self.next {
                self.next += 1;
                return Ok(Some(image));
            }
            // Reference pictures can precede the pictures displayed before them.
            ensure!(self.pending.len() < 10, "too many reordered H4M frames");
            self.pending.insert(index, image);
        }
    }
}

pub(super) type Audio = h4m::AudioDecoder<BufReader<StreamReader>>;

pub(super) fn audio(source: StreamReader, selected: u16) -> Result<Audio> {
    let track = selected
        .checked_add(1)
        .context("invalid movie audio track")?;
    let audio = Audio::with_limits(
        BufReader::new(source),
        track,
        h4m::AudioLimits {
            max_packet_bytes: 1024 * 1024,
            max_frames_per_packet: 65_536,
        },
    )?;
    ensure!(
        audio.metadata().sample_rate() <= 96_000,
        "unsupported H4M audio sample rate"
    );
    Ok(audio)
}

// Studio-range BT.601. Round the individual contributions to quarter steps
// before combining them to retain the original movie colors.
const fn component(coefficient: f64, offset: i32) -> [i16; 256] {
    let mut values = [0; 256];
    let mut i = 0;
    while i < 256 {
        values[i] = ((i as i32 - offset) as f64 * coefficient * 4.).round() as i16;
        i += 1;
    }
    values
}

fn rgba(frame: h4m::Frame<'_>) -> Vec<u8> {
    const Y: [i16; 256] = component(1.164, 16);
    const VR: [i16; 256] = component(1.596, 128);
    const VG: [i16; 256] = component(-0.813, 128);
    const UG: [i16; 256] = component(-0.391, 128);
    const UB: [i16; 256] = component(2.018, 128);
    let [y, u, v] = frame.planes();
    let mut pixels = vec![0; y.data().len() * 4];
    for (row, line) in y.data().chunks_exact(y.width()).enumerate() {
        let chroma = row / 2 * u.width();
        let dst = &mut pixels[row * y.width() * 4..];
        for (x, pair) in line.as_chunks::<2>().0.iter().enumerate() {
            let u = usize::from(u.data()[chroma + x]);
            let v = usize::from(v.data()[chroma + x]);
            let (r, g, b) = (VR[v], VG[v] + UG[u], UB[u]);
            for (pixel, &luma) in dst[x * 8..][..8]
                .as_chunks_mut::<4>()
                .0
                .iter_mut()
                .zip(pair)
            {
                let y = Y[usize::from(luma)] + 2;
                let channel = |c: i16| ((y + c) >> 2).clamp(0, 255) as u8;
                pixel.copy_from_slice(&[channel(r), channel(g), channel(b), 255]);
            }
        }
    }
    pixels
}
