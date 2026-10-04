//! Field atlases, sprite recipes and localized notices from Steam.
use crate::{output, package::Package, pe, source::Source, texture};
use anyhow::{Context, Result, ensure};
use resonance_content::{
    effect::{self, BlinkCycle, FieldEffects, FlutterRecipe, RefractionRecipe, SpriteRecipe},
    field::{
        ContactShadow,
        settings::{SavePointText, Settings},
    },
    font::{SystemText, TextSpan},
};
use resonance_importer::field_settings::{self, path};
use std::{collections::BTreeMap, path::Path};

fn sprite(image: &pe::Image, id: u16) -> Result<SpriteRecipe> {
    field_settings::decode_sprite(image.slice(0x8e060c, 0x3f8)?, id)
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
        &resonance_asset_writer::ktx2::encode_rgba8(256, 32, &pixels)?,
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
        let table = pe::word(image.slice(table + slot * 4, 4)?, 0)?;
        Ok(SystemText(
            bank.system(pe::word(image.slice(table, 4)?, 0)?)?,
        ))
    };
    let tutorial = text(0x8d7e10)?;
    let unlock = text(0x8d7e40)?;
    let mut no_gem = text(0x8d7e70)?;
    let names = pe::word(image.slice(0x8ced28 + slot * 4, 4)?, 0)?;
    let item = pe::word(image.slice(0x8d73dc, 4)?, 0)?;
    let name = bank.menu(
        pe::word(image.slice(names + item * 4, 4)?, 0)?,
        encoding_rs::WINDOWS_1252,
    )?;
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
    let mut settings: Settings = resonance_importer::authoring::read_json(english, path)?;
    settings.save_point = save_point(source, &source.executable)?;
    output::json(&stage.join(path), &settings)
}

pub(crate) fn cook(source: &Source, library: &Path) -> Result<()> {
    let image = source.executable.as_ref();
    let effect = source.require("EFFECT.PAC")?;
    let effect = Package::parse(&effect)?;
    let mut dimensions = BTreeMap::new();
    for (slot, role) in field_settings::ATLASES.into_iter().enumerate() {
        let name = effect.reference(slot)?.context("missing field atlas")?;
        dimensions.insert(role, atlas(source, library, role, name)?);
    }
    let system = source.require("SYSTEM.PAC")?;
    let system = Package::parse(&system)?;
    for (role, name) in [
        (
            "status",
            system.reference(0)?.context("missing status atlas")?,
        ),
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
        // The column writes a counter of 1 (0x491b76, 0x499995). The port
        // decrements twice after drawing it (0x4db3d0, 0x4db3db).
        single_tick_column_stacks: true,
        // Field model submission (0x4cf937, 0x4d6c5b) reads only the depth
        // flag from actor byte 0x9c. Emitters (0x48ff8d) use its blend bits.
        particle_only_actor_blend: true,
        // 0x5610c6..0x561181 halves RGB on assignment. The renderer still
        // uses 64 as neutral (0x57c010), including for untouched channels.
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
