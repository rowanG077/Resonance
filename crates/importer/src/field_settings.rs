//! Field atlases, sprite recipes and localized notices from Steam.
use crate::{output, pe, source::Source, texture};
use anyhow::{Context, Result, ensure};
use resonance_content::{
    effect::{
        self, BlinkCycle, FieldEffects, FlutterRecipe, RefractionRecipe, SpriteFrame, SpriteRecipe,
    },
    field::{
        ContactShadow,
        settings::{SavePointText, Settings},
    },
    font::{SystemText, TextSpan},
};
use std::{collections::BTreeMap, path::Path};

fn sprite(image: &pe::Image, id: u16) -> Result<SpriteRecipe> {
    decode_sprite(image.slice(0x8e060c, 0x3f8)?, id)
}

fn atlas(source: &Source, library: &Path, role: &str, name: &str) -> Result<[f32; 2]> {
    let descriptor = texture::Descriptor::read(&source.require(name)?)?;
    let mut image = descriptor.decode(&source.require(&descriptor.payload)?)?;
    for level in &mut image.levels {
        for pixel in level.rgba.as_chunks_mut::<4>().0 {
            restore(role, pixel);
        }
    }
    output::write(&library.join(path(role)), &image.ktx2()?)?;
    Ok([descriptor.width as f32, descriptor.height as f32])
}

fn restore(role: &str, pixel: &mut [u8; 4]) {
    let [_, _, blue, alpha] = *pixel;
    match role {
        // Indirect maps use A and B as signed offsets centered at 128.
        // Heat carries two independent signs. Local pulses encode one wave
        // in both channels, with A one unit below B.
        "heat-haze" => {
            pixel[3] = if alpha < 128 { 125 } else { 130 };
            pixel[2] = if blue < 120 { 126 } else { 129 };
        }
        "refraction" | "air-refraction" => {
            let amplitude = if role == "refraction" { 3 } else { 1 };
            let wave = if alpha >= 128 {
                128 + amplitude
            } else if blue < 120 {
                128 - amplitude
            } else {
                128
            };
            pixel[2] = wave;
            pixel[3] = wave - 1;
        }
        "particles" | "dust" | "field-effects" | "sparks-and-rays" | "lightning-and-flames" => {
            // Steam reduced intensity and alpha to four and three bits.
            // Reconstruct the center of each bin, tapering the correction
            // near zero so compressed transparent edges stay clear.
            let intensity = if matches!(role, "particles" | "dust") {
                255
            } else {
                blue.saturating_add(8.min(blue / 4))
            };
            *pixel = [
                intensity,
                intensity,
                intensity,
                alpha.saturating_add(16.min(alpha / 4)),
            ];
        }
        _ => {}
    }
}

fn toon_ramp(library: &Path) -> Result<()> {
    // Use the GameCube shade and bright colors directly. The transition
    // falls between texels 83 and 84.
    let mut row = [[0, 255, 0, 255]; 256];
    row[..84].fill([255, 0, 0, 255]);
    let pixels = row.as_flattened().repeat(32);
    output::write(
        &library.join(path("toon-ramp")),
        &resonance_formats::ktx2::encode_rgba8(256, 32, &pixels)?,
    )
}

fn face_cycle(bytes: &[u8], limit: u8) -> Result<Vec<u8>> {
    ensure!(
        bytes.len() >= 8 && bytes.len().is_multiple_of(4),
        "invalid face cycle"
    );
    let end = bytes.len() - 4;
    ensure!(
        bytes[end..] == [0xfd, 0, 1, 0],
        "invalid face cycle terminator"
    );
    let mut frames = Vec::new();
    for row in bytes[..end].chunks_exact(4) {
        let duration = u16::from_le_bytes([row[2], row[3]]);
        ensure!(
            row[0] < limit && row[1] == 0 && duration <= 1022,
            "invalid face frame"
        );
        frames.extend(std::iter::repeat_n(
            row[0],
            (usize::from(duration) / 2 + 1) * 2,
        ));
        ensure!(frames.len() <= 1024, "face cycle exceeds frame budget");
    }
    Ok(frames)
}

fn save_point(source: &Source, image: &pe::Image) -> Result<SavePointText> {
    let bank = source.text()?;
    let slot = source.language.slot();
    let text = |table| -> Result<SystemText> {
        let table = image.word(table + slot * 4)?;
        Ok(SystemText(bank.system(image.word(table)?)?))
    };
    let tutorial = text(0x8d7e10)?;
    let unlock = text(0x8d7e40)?;
    let mut no_gem = text(0x8d7e70)?;
    let names = image.word(0x8ced28 + slot * 4)?;
    let item = image.word(0x8d73dc)?;
    let name = bank.menu(image.word(names + item * 4)?, encoding_rs::WINDOWS_1252)?;
    no_gem.0.extend([
        TextSpan::Text {
            text: " ".into(),
            color: 0,
        },
        TextSpan::Text {
            text: name,
            color: 5,
        },
        TextSpan::Text {
            text: ".".into(),
            color: 0,
        },
    ]);
    Ok(SavePointText {
        tutorial,
        unlock,
        no_gem,
    })
}

pub(crate) fn localized(source: &Source, english: &Path, stage: &Path) -> Result<()> {
    let path = resonance_content::field::settings::PATH;
    let mut settings: Settings = crate::authoring::read_json(english, path)?;
    settings.save_point = save_point(source, &source.executable)?;
    output::json(&stage.join(path), &settings)
}

pub(crate) fn cook(source: &Source, library: &Path) -> Result<()> {
    let image = source.executable.as_ref();
    let effect = source.package("EFFECT.PAC")?;
    let mut dimensions = BTreeMap::new();
    for (slot, role) in ATLASES.into_iter().enumerate() {
        let name = effect.name(slot, "missing field atlas")?;
        dimensions.insert(role, atlas(source, library, role, name)?);
    }
    let system = source.system()?;
    for (role, name) in [
        ("status", system.name(0, "missing status atlas")?),
        ("dust", "SAND_PIC000.TOTEXB_D"),
    ] {
        dimensions.insert(role, atlas(source, library, role, name)?);
    }
    toon_ramp(library)?;
    let palette = image
        .slice(0x8e0438, effect::FIELD_PALETTE_COLORS * 4)?
        .chunks_exact(4)
        .map(|row| row.try_into().unwrap())
        .collect::<Vec<[u8; 4]>>();
    let double = |at| -> Result<f32> {
        let value = f64::from_le_bytes(image.slice(at, 8)?.try_into()?) as f32;
        ensure!(value.is_finite(), "invalid field effect constant");
        Ok(value)
    };
    // Fit Steam's 9 × 32 white emote ray into the GameCube stroke's
    // 10 × 16 bounds between rows 9 and 25.
    let half_width = 0.5 * (10.0 / 9.0);
    let effects = FieldEffects {
        emote_texture: path("emotes"),
        emote_placements: vec![effect::EmotePlacement {
            uv: [0.75, 0.6875, 0.875, 0.8125],
            rect: [0.5 - half_width, 0.28125, 0.5 + half_width, 0.78125],
        }],
        status_texture: path("status"),
        flashback_mask: path("flashback-mask"),
        palette,
        sprites: effect::sprite::all()
            .map(|id| Ok((id, sprite(image, id)?)))
            .collect::<Result<_>>()?,
        refraction: RefractionRecipe {
            sprite: sprite(image, 27)?,
            // Each unit of displacement in the restored indirect maps moves
            // the background by one original screen pixel.
            displacement: [1.; 2],
        },
        air_refraction: sprite(image, 9)?,
        mouth_cycle: face_cycle(image.slice(0x8cee58, 12)?, 8)?,
        rising_light_destination: [0., double(0x882f90)?, double(0x882f88)?],
        // The column starts with a counter of one. After the first
        // draw, two decrements exhaust its lifetime.
        single_tick_column_stacks: true,
        // Field models use only the depth flag in the actor's draw settings.
        // The blend flags apply only to particle emitters.
        particle_only_actor_blend: true,
        // Tint writes halve RGB. The renderer still treats 64 as
        // neutral, even for channels that have never been written.
        halve_actor_tint_writes: true,
    };
    effects.validate()?;
    let flutter = sprite(image, 25)?;
    let particles = BTreeMap::from([(
        25,
        FlutterRecipe {
            texture: flutter.texture,
            uv: flutter.uv,
            aspect_ratio: 3.,
            palette: Vec::new(),
            fall_speed: double(0x882fe0)? * 2.,
            fall_variation: 2. / double(0x882968)?,
            spin: double(0x882c30)?,
        },
    )]);
    let blink = BlinkCycle {
        frames: face_cycle(image.slice(0x8cee3c, 20)?, 16)?,
    };
    blink.validate()?;
    let contact_shadow = ContactShadow {
        texture: path("field-effects"),
        uv_size: [0.25; 2],
        half_size: 42.,
        height_offset: 2.,
        alpha: 64,
        anchor_node: 1,
    };
    contact_shadow.validate()?;
    let settings = Settings {
        effects,
        blink,
        contact_shadow,
        toon_ramp: path("toon-ramp"),
        particles,
        save_point: save_point(source, image)?,
        environment: crate::field_scene::environment::defaults(image, dimensions["particles"])?,
    };
    for recipe in settings.resolve_particles(None).values() {
        recipe.validate()?;
    }
    output::json(
        &library.join(resonance_content::field::settings::PATH),
        &settings,
    )
}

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
