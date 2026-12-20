//! Steam equipment attachment and trail metadata.
use crate::prelude::*;
use resonance_content::{
    animation::Skeleton,
    battle_model::{
        AttachmentAnimation, AttachmentTextureAnimation, TrailMaterial, TrailTexture,
        document::{TrailDefinition, TrailStyle},
    },
};
use std::num::NonZeroU16;

/// Decode a trail material independently of geometry.
pub fn material(bytes: &[u8]) -> Result<TrailMaterial> {
    let bytes = bytes.get(..0x1c).context("short equipment metadata")?;
    (bytes[0x0f] <= 1).require("unsupported equipment trail blend")?;
    Ok(TrailMaterial {
        smooth: false,
        fixed_variant: false,
        texture: match bytes[0x0d] as i8 {
            ..0 => None,
            2 => Some(TrailTexture::Enemy { slot: 2 }),
            slot => Some(TrailTexture::Common { slot: slot as u8 }),
        },
        palette: bytes[0x0e],
        additive: bytes[0x0f] == 1,
        color: std::array::from_fn(|i| f32::from(bytes[0x10 + i]) / 128.),
        uv: std::array::from_fn(|i| i16::from_le_bytes([bytes[0x14 + i * 2], bytes[0x15 + i * 2]])),
    })
}

pub fn trail_on_rig(skeleton: &Skeleton, metadata: &[u8]) -> Result<Option<TrailDefinition>> {
    trail(
        skeleton.bones.iter().map(|bone| bone.name.as_str()),
        metadata,
    )
}

/// The model writer and an installed GLB both provide indexed joint names.
pub fn trail<'a>(
    bones: impl Iterator<Item = &'a str>,
    metadata: &[u8],
) -> Result<Option<TrailDefinition>> {
    // Native endpoint indices start at zero; repeated KI slots leave an
    // unassigned endpoint at the root rather than removing that trail point.
    let mut bones = bones.peekable();
    let mut markers = [bones.peek().copied().unwrap_or_default(); 3];
    let mut count = 0;
    for bone in bones {
        let name = bone.as_bytes();
        if name.len() < 2 || !name[..2].eq_ignore_ascii_case(b"KI") {
            continue;
        }
        (name.len() >= 4 && (b'0'..=b'2').contains(&name[3]))
            .require("invalid equipment trail endpoint")?;
        (count < 3).require("too many equipment trail endpoints")?;
        markers[usize::from(name[3] - b'0')] = bone;
        count += 1;
    }
    if count < 2 {
        return Ok(None);
    }
    let joints = map_rows(&markers[..count], |&name| name.to_owned());
    Ok(Some(TrailDefinition {
        joints,
        material: TrailStyle::Inline(material(metadata)?),
    }))
}

/// Both inventory and carried weapons use these controls. Only carried
/// weapons can specify an effect interval in addition to the UV channels.
pub fn texture_animation(bytes: &[u8]) -> Result<Option<AttachmentAnimation>> {
    (bytes.len() == 64).require("invalid equipment metadata size")?;
    (bytes[12] == 0).require("unsupported equipment appearance controls")?;
    let channel = |index: usize| -> Result<Option<AttachmentTextureAnimation>> {
        let mode = bytes[4 + index];
        if bytes[index] == 0 || mode == 0 {
            return Ok(None);
        }
        (bytes[index] == 1).require("equipment animation uses multiple textures")?;
        let texture = u16::try_from(bytes[2 + index] as i8)?;
        let parameter = bytes[6 + index] as i8;
        Ok(Some(match mode {
            2 | 5 => {
                let axis = usize::from(mode == 2);
                let mut offset_milli_uv = [0; 2];
                let mut step_milli_uv = [0; 2];
                offset_milli_uv[axis] =
                    i16::from_le_bytes([bytes[28 + index * 2], bytes[29 + index * 2]]);
                step_milli_uv[axis] = i16::from(parameter);
                AttachmentTextureAnimation::Scroll {
                    texture,
                    step_milli_uv,
                    offset_milli_uv,
                }
            }
            1 | 4 => {
                native!(rows = u8::try_from(parameter)? => rows > 0, "empty equipment atlas");
                let ticks_per_frame = NonZeroU16::new(u16::try_from(bytes[8 + index] as i8)? + 1)
                    .context("empty equipment frame duration")?;
                let mut frames = if mode == 4 {
                    native!(length = usize::from(bytes[11]) =>
                        (1..=36).contains(&length), "invalid equipment frame sequence");
                    bytes[28..28 + length].to_vec()
                } else {
                    Vec::new()
                };
                frames
                    .iter()
                    .all(|&frame| frame < rows)
                    .require("equipment frame exceeds atlas")?;
                if frames.iter().copied().eq(0..rows) {
                    frames.clear();
                }
                AttachmentTextureAnimation::Atlas {
                    texture,
                    rows,
                    ticks_per_frame,
                    frames,
                }
            }
            _ => bail!("unsupported equipment animation mode {mode}"),
        }))
    };
    let animation = AttachmentAnimation {
        primary: channel(0)?,
        independent: channel(1)?,
        effect_every_ticks: match bytes[10] {
            0 => None,
            interval => NonZeroU16::new(u16::from(interval) + 1),
        },
    };
    Ok((!animation.is_empty()).then_some(animation))
}
