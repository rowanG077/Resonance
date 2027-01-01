//! Bounded PCM16 encoding for songs and resident audio clips.
use anyhow::{Result, ensure};
use flacenc::{
    bitsink::ByteSink,
    component::{BitRepr, MetadataBlockData, Stream, StreamInfo},
    error::{Verified, Verify},
    source::{Context, Fill, FrameBuf},
};
use std::io::{Cursor, Seek, Write};
use std::ops::Range;

const BLOCK: usize = 4096;
// Reserve room for two loop tags. The renderer discovers the loop only
// after emitting the song, so no audio has to be moved or kept in memory.
const HEADER: usize = 42 + 80;

pub struct Writer<W> {
    output: W,
    config: Verified<flacenc::config::Encoder>,
    info: StreamInfo,
    digest: Context,
    frame: FrameBuf,
    samples: Vec<i32>,
    sink: ByteSink,
}

impl<W: Write + Seek> Writer<W> {
    pub fn new(mut output: W, channels: u16, rate: u32) -> Result<Self> {
        let channels = usize::from(channels);
        let info = StreamInfo::new(rate as usize, channels, 16)?;
        let config = flacenc::config::Encoder::default()
            .into_verified()
            .map_err(|(_, e)| anyhow::anyhow!("{e}"))?;
        output.write_all(&[0; HEADER])?;
        Ok(Self {
            output,
            config,
            info,
            digest: Context::new(16, channels),
            frame: FrameBuf::with_size(channels, BLOCK)?,
            samples: Vec::with_capacity(channels * BLOCK),
            sink: ByteSink::new(),
        })
    }

    pub fn write(&mut self, pcm: &[i16]) -> Result<()> {
        ensure!(
            pcm.len().is_multiple_of(self.info.channels()),
            "incomplete PCM frame"
        );
        for &sample in pcm {
            self.samples.push(i32::from(sample));
            if self.samples.len() == BLOCK * self.info.channels() {
                self.write_block()?;
            }
        }
        Ok(())
    }

    fn write_block(&mut self) -> Result<()> {
        self.frame
            .fill_interleaved(&self.samples)
            .map_err(|e| anyhow::anyhow!("{e}"))?;
        self.digest
            .fill_interleaved(&self.samples)
            .map_err(|e| anyhow::anyhow!("{e}"))?;
        let frame = flacenc::encode_fixed_size_frame(
            &self.config,
            &self.frame,
            self.info.total_samples() / BLOCK,
            &self.info,
        )
        .map_err(|e| anyhow::anyhow!("{e}"))?;
        self.info.update_frame_info(&frame);
        self.sink.clear();
        frame.write(&mut self.sink)?;
        self.output.write_all(self.sink.as_slice())?;
        self.samples.clear();
        Ok(())
    }

    pub fn finish(mut self, repeat: Option<Range<u32>>) -> Result<()> {
        if !self.samples.is_empty() {
            self.write_block()?;
        }
        ensure!(self.info.total_samples() > 0, "empty FLAC recording");
        // A shorter last frame does not change the fixed block size.
        self.info.set_block_sizes(BLOCK, BLOCK)?;
        self.info.set_md5_digest(&self.digest.md5_digest());
        let mut header = Stream::with_stream_info(self.info);
        if let Some(range) = repeat {
            ensure!(
                range.start < range.end
                    && range.end as usize <= header.stream_info().total_samples(),
                "loop outside recording"
            );
            // Vorbis comments store sample frame numbers with an exclusive end.
            let vendor = b"Resonance";
            let mut comments = Vec::new();
            comments.extend_from_slice(&(vendor.len() as u32).to_le_bytes());
            comments.extend_from_slice(vendor);
            comments.extend_from_slice(&2u32.to_le_bytes());
            for tag in [
                format!("LOOPSTART={}", range.start),
                format!("LOOPEND={}", range.end),
            ] {
                comments.extend_from_slice(&(tag.len() as u32).to_le_bytes());
                comments.extend_from_slice(tag.as_bytes());
            }
            header.add_metadata_block(MetadataBlockData::new_unknown(4, &comments)?);
        }
        // Fill the reservation with a FLAC padding block, including its 4-byte header.
        let padding = HEADER - header.count_bits() / 8 - 4;
        header.add_metadata_block(MetadataBlockData::new_unknown(1, &[0; HEADER][..padding])?);
        self.sink.clear();
        header.write(&mut self.sink)?;
        self.output.rewind()?;
        self.output.write_all(self.sink.as_slice())?;
        self.output.flush()?;
        Ok(())
    }
}

pub fn encode(
    channels: u16,
    rate: u32,
    pcm: &[i16],
    repeat: Option<Range<u32>>,
) -> Result<Vec<u8>> {
    let mut output = Cursor::new(Vec::new());
    let mut writer = Writer::new(&mut output, channels, rate)?;
    writer.write(pcm)?;
    writer.finish(repeat)?;
    Ok(output.into_inner())
}
