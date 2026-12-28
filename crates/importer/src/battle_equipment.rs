//! Steam equipment attachment and trail metadata.
use anyhow::{Context, Result, ensure};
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
    ensure!(bytes[0x0f] <= 1, "unsupported equipment trail blend");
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

/// Decode a blade ribbon using the cooked joint names.
pub fn trail(glb: &[u8], metadata: &[u8]) -> Result<Option<TrailDefinition>> {
    trail_on_rig(&Skeleton::from_glb(glb)?, metadata)
}

pub fn trail_on_rig(skeleton: &Skeleton, metadata: &[u8]) -> Result<Option<TrailDefinition>> {
    // Native endpoint indices start at zero; repeated KI slots leave an
    // unassigned endpoint at the root rather than removing that trail point.
    let mut markers = [0; 3];
    let mut count = 0;
    for (index, bone) in skeleton.bones.iter().enumerate() {
        let name = bone.name.as_bytes();
        if name.len() < 2 || !name[..2].eq_ignore_ascii_case(b"KI") {
            continue;
        }
        ensure!(
            name.len() >= 4 && (b'0'..=b'2').contains(&name[3]),
            "invalid equipment trail endpoint"
        );
        ensure!(count < 3, "too many equipment trail endpoints");
        markers[usize::from(name[3] - b'0')] = index;
        count += 1;
    }
    if count < 2 {
        return Ok(None);
    }
    let joints = markers[..count]
        .iter()
        .map(|&index| skeleton.bones[index].name.clone())
        .collect();
    Ok(Some(TrailDefinition {
        joints,
        material: TrailStyle::Inline(material(metadata)?),
    }))
}

/// Both inventory and carried weapons use these controls. Only carried
/// weapons can specify an effect interval in addition to the UV channels.
pub fn texture_animation(bytes: &[u8]) -> Result<Option<AttachmentAnimation>> {
    ensure!(bytes.len() == 64, "invalid equipment metadata size");
    ensure!(bytes[12] == 0, "unsupported equipment appearance controls");
    let channel = |index: usize| -> Result<Option<AttachmentTextureAnimation>> {
        let mode = bytes[4 + index];
        if bytes[index] == 0 || mode == 0 {
            return Ok(None);
        }
        ensure!(
            bytes[index] == 1,
            "equipment animation uses multiple textures"
        );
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
                let rows = u8::try_from(parameter)?;
                ensure!(rows > 0, "empty equipment atlas");
                let ticks_per_frame = NonZeroU16::new(u16::try_from(bytes[8 + index] as i8)? + 1)
                    .context("empty equipment frame duration")?;
                let mut frames = if mode == 4 {
                    let length = usize::from(bytes[11]);
                    ensure!(
                        (1..=36).contains(&length),
                        "invalid equipment frame sequence"
                    );
                    bytes[28..28 + length].to_vec()
                } else {
                    Vec::new()
                };
                ensure!(
                    frames.iter().all(|&frame| frame < rows),
                    "equipment frame exceeds atlas"
                );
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
            _ => anyhow::bail!("unsupported equipment animation mode {mode}"),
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
