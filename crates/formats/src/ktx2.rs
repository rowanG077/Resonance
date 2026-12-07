//! Byte-only texture encoding. No filesystem, process, clock, or thread services.

pub use ktx2::Format;
use ktx2::{Header, Index, LevelIndex, SupercompressionScheme, dfd};
use structured_zstd::encoding::{CompressionLevel, compress_slice_to_vec};

// Every accepted storage format has a linear and an sRGB counterpart.
pub(crate) const RGBA: [Format; 2] = [Format::R8G8B8A8_UNORM, Format::R8G8B8A8_SRGB];
pub(crate) const BC7: [Format; 2] = [Format::BC7_UNORM_BLOCK, Format::BC7_SRGB_BLOCK];
pub(crate) const BLOCK_BYTES: usize = 16;
pub(crate) const ZSTD: Option<SupercompressionScheme> = Some(SupercompressionScheme::Zstandard);

/// Return the storage family and its transfer-function index.
pub(crate) fn profile(format: Option<Format>) -> Option<([Format; 2], usize)> {
    let format = format?;
    let family = [RGBA, BC7]
        .into_iter()
        .find(|pair| pair.contains(&format))?;
    Some((family, usize::from(format == family[1])))
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum EncodeError {
    #[error("texture dimensions must be nonzero")]
    EmptyDimensions,
    #[error("texture dimensions exceed the addressable byte length")]
    SizeOverflow,
    #[error("expected {expected} RGBA8 bytes, got {actual}")]
    PixelLength { expected: usize, actual: usize },
    #[error("invalid original mip level count")]
    LevelCount,
    #[error("invalid texture format or block payload")]
    BlockFormat,
}

/// Encode tightly packed, top-left-first RGBA8 pixels without changing any channel.
///
/// The profile is a single 2D mip, linear transfer, BT.709 primaries, straight alpha,
/// and Zstandard supercompression. KTX2's default orientation is right and down.
/// There is no variable metadata, so identical inputs produce identical bytes.
pub fn encode_rgba8(width: u32, height: u32, pixels: &[u8]) -> Result<Vec<u8>, EncodeError> {
    encode_levels(width, height, &[pixels])
}

/// Declare sampling transfer for an encoded RGBA8/BC7 image. Stored pixel and
/// mip payloads are unchanged; both the Vulkan format and DFD describe the choice.
pub fn with_transfer(mut bytes: Vec<u8>, srgb: bool) -> Result<Vec<u8>, EncodeError> {
    use EncodeError::BlockFormat;
    let chunk = bytes.first_chunk().ok_or(BlockFormat)?;
    let mut header = Header::from_bytes(chunk).map_err(|_| BlockFormat)?;
    let (family, _) = profile(header.format).ok_or(BlockFormat)?;
    let format = family[srgb as usize];
    let descriptor = descriptor(format)?;
    if header.index.dfd_byte_length as usize != descriptor.len() + 4 {
        return Err(EncodeError::BlockFormat);
    }
    let start = header.index.dfd_byte_offset as usize + 4;
    bytes
        .get_mut(start..start + descriptor.len())
        .ok_or(EncodeError::BlockFormat)?
        .copy_from_slice(&descriptor);
    header.format = Some(format);
    bytes[..Header::LENGTH].copy_from_slice(&header.as_bytes());
    Ok(bytes)
}

/// Preserve supplied mip pixels exactly, without filtering or generating levels.
pub fn encode_levels(width: u32, height: u32, pixels: &[&[u8]]) -> Result<Vec<u8>, EncodeError> {
    encode(width, height, pixels, RGBA[0], ZSTD)
}

/// Uncompressed RGBA for an adapter without BC7, including the original mip chain.
pub fn encode_raw_levels(
    width: u32,
    height: u32,
    levels: &[&[u8]],
) -> Result<Vec<u8>, EncodeError> {
    encode(width, height, levels, RGBA[0], None)
}

/// Store GPU-ready BC7 blocks directly, without CPU supercompression.
pub fn encode_bc7(width: u32, height: u32, levels: &[&[u8]]) -> Result<Vec<u8>, EncodeError> {
    encode(width, height, levels, BC7[0], None)
}

fn descriptor(format: Format) -> Result<Vec<u8>, EncodeError> {
    let (basic, _) = dfd::Basic::from_format(format).map_err(|_| EncodeError::BlockFormat)?;
    Ok(dfd::Block::Basic(basic).to_vec())
}

// Validate the chain before encoding any level. Emit each mip directly into
// its final location, retaining at most one compressed payload at a time.
pub(crate) fn encode(
    width: u32,
    height: u32,
    levels: &[&[u8]],
    format: Format,
    scheme: Option<SupercompressionScheme>,
) -> Result<Vec<u8>, EncodeError> {
    use EncodeError::*;
    if width == 0 || height == 0 {
        return Err(EmptyDimensions);
    }
    if levels.is_empty() || levels.len() > (width.max(height).ilog2() + 1) as usize {
        return Err(LevelCount);
    }
    for (index, pixels) in levels.iter().enumerate() {
        let [w, h] = crate::texture::mip(width, height, index);
        if BC7.contains(&format) {
            let blocks = u64::from(w.div_ceil(4)) * u64::from(h.div_ceil(4));
            if blocks.checked_mul(BLOCK_BYTES as u64) != Some(pixels.len() as u64) {
                return Err(BlockFormat);
            }
        } else {
            let expected = (u64::from(w) * u64::from(h))
                .checked_mul(4)
                .and_then(|n| isize::try_from(n).ok())
                .ok_or(SizeOverflow)? as usize;
            if pixels.len() != expected {
                return Err(PixelLength {
                    expected,
                    actual: pixels.len(),
                });
            }
        }
    }
    let descriptor = descriptor(format)?;
    let prefix = Header::LENGTH + levels.len() * LevelIndex::LENGTH;
    let mut bytes = vec![0; prefix];
    bytes.extend_from_slice(&((descriptor.len() + 4) as u32).to_le_bytes());
    bytes.extend_from_slice(&descriptor);
    let header = Header {
        format: Some(format),
        type_size: 1,
        pixel_width: width,
        pixel_height: height,
        pixel_depth: 0,
        layer_count: 0,
        face_count: 1,
        level_count: levels.len() as u32,
        supercompression_scheme: scheme,
        index: Index {
            dfd_byte_offset: prefix as u32,
            dfd_byte_length: (descriptor.len() + 4) as u32,
            kvd_byte_offset: 0,
            kvd_byte_length: 0,
            sgd_byte_offset: 0,
            sgd_byte_length: 0,
        },
    };
    bytes[..Header::LENGTH].copy_from_slice(&header.as_bytes());
    let alignment = match scheme {
        Some(_) => 1,
        None if BC7.contains(&format) => BLOCK_BYTES,
        None => 4,
    };
    for index in (0..levels.len()).rev() {
        bytes.resize(bytes.len().next_multiple_of(alignment), 0);
        let raw = levels[index];
        let compressed;
        let data = if scheme.is_some() {
            compressed = compress_slice_to_vec(raw, CompressionLevel::from_level(9));
            compressed.as_slice()
        } else {
            raw
        };
        let level = LevelIndex {
            byte_offset: bytes.len() as u64,
            byte_length: data.len() as u64,
            uncompressed_byte_length: raw.len() as u64,
        };
        let offset = Header::LENGTH + index * LevelIndex::LENGTH;
        bytes[offset..offset + LevelIndex::LENGTH].copy_from_slice(&level.as_bytes());
        bytes.extend_from_slice(data);
    }
    Ok(bytes)
}
