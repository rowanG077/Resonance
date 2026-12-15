//! Field atlas names and sprite table layout.
use anyhow::{Context, Result};
use resonance_content::effect::{SpriteFrame, SpriteRecipe};

const IMAGE_ROOT: &str = "effects/field/textures";

pub const ATLASES: [&str; 9] = [
    "particles",
    "emotes",
    "field-effects",
    "air-refraction",
    "sparks-and-rays",
    "refraction",
    "heat-haze",
    "lightning-and-flames",
    "flashback-mask",
];

pub fn path(role: &str) -> String {
    format!("{IMAGE_ROOT}/{role}.ktx2")
}

fn sprite_offset(id: u16) -> Result<(usize, bool)> {
    Ok(match id {
        0 => (0x028, false),
        1 => (0x000, false),
        4 => (0x0a0, true),
        5 | 6 | 41 => (0x0b8, true),
        7 | 8 => (0x0c4, true),
        9 => (0x358, false),
        10 => (0x0d0, true),
        11 => (0x0dc, true),
        12 => (0x0e8, true),
        13 => (0x0f4, true),
        14 => (0x100, true),
        18 => (0x118, true),
        21 => (0x14c, true),
        22 => (0x158, true),
        23 => (0x164, true),
        25 => (0x170, false),
        27 => (0x364, false),
        42 => (0x1dc, true),
        44 => (0x220, true),
        52 => (0x04c, false),
        53 => (0x058, false),
        54 => (0x064, false),
        68 => (0x214, true),
        69 => (0x244, true),
        70 => (0x1ac, true),
        74 => (0x28c, true),
        75 => (0x250, true),
        76 => (0x25c, true),
        77 => (0x268, true),
        78 => (0x274, true),
        80 => (0x298, true),
        82 => (0x2b0, true),
        95 => (0x34c, true),
        _ => anyhow::bail!("unknown field sprite {id}"),
    })
}

/// The sprite table stores the last tick of each frame, including tick zero.
pub fn decode_sprite(table: &[u8], id: u16) -> Result<SpriteRecipe> {
    let (offset, additive) = sprite_offset(id)?;
    let rows = table
        .get(offset..)
        .context("field sprite offset exceeds table")?;
    let header = rows.get(..4).context("field sprite lacks header")?;
    let texture = match i16::from_le_bytes([header[2], header[3]]) {
        0 => 0,
        1 => 2,
        3 => 4,
        4 => 3,
        5 => 5,
        6 => 6,
        15 => 7,
        _ => anyhow::bail!("unsupported field sprite atlas"),
    };
    let mut frames = Vec::new();
    let mut repeat = false;
    for row in rows[4..].as_chunks::<4>().0 {
        let duration = i16::from_le_bytes([row[2], row[3]]);
        if !frames.is_empty() && matches!(duration, -1 | 0) {
            repeat = duration == -1;
            break;
        }
        let uv = [
            row[0],
            row[1],
            row[0].wrapping_add(header[0].wrapping_sub(1)),
            row[1].wrapping_add(header[1].wrapping_sub(1)),
        ]
        .map(|v| f32::from(v) / 256.);
        frames.push(SpriteFrame {
            uv,
            ticks: u16::try_from(i32::from(duration) + 1)?,
        });
    }
    let uv = frames.first().context("field sprite lacks frames")?.uv;
    if frames.len() == 1 {
        frames.clear();
    }
    let repeat = repeat && !frames.is_empty();
    let sprite = SpriteRecipe {
        texture: path(ATLASES[texture]),
        uv,
        additive,
        frames,
        repeat,
    };
    sprite.validate()?;
    Ok(sprite)
}
