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
    let image = descriptor.decode(&source.require(&descriptor.payload)?)?;
    output::write(&library.join(path(role)), &image.ktx2()?)?;
    Ok([descriptor.width as f32, descriptor.height as f32])
}

pub(super) fn toon_ramp(library: &Path, first_lit: usize, shade: [u8; 4]) -> Result<()> {
    let mut row = [[0, 255, 0, 255]; 256];
    row[..first_lit.min(256)].fill(shade);
    let pixels = row.as_flattened().repeat(32);
    output::write(
        &library.join(path("toon-ramp")),
        &resonance_asset_writer::ktx2::encode_rgba8(256, 32, &pixels)?,
    )
}

fn steam_toon_ramp(source: &Source, library: &Path) -> Result<()> {
    // Program 195 is the single-texture toon pixel shader. DEF c2.x scales
    // both the threshold and the amount subtracted from the dark band.
    let shaders = source.require("TL_SHADER.TOSHDB")?;
    let entry = 24 + pe::word(&shaders, 24)? as usize + 195 * 8;
    let program = entry + pe::word(&shaders, entry)? as usize;
    ensure!(
        pe::word(&shaders, program + 0x290)? == 0x05000051
            && pe::word(&shaders, program + 0x294)? == 0xa00f0002,
        "missing field toon constant"
    );
    let scale = resonance_importer::le::float(&shaders, program + 0x298)?;
    // Steam negates the light vector (0x57c16f) and sets mToonParam to
    // (1, 0.4) for field models (0x4cf8e9, 0x57c24a). At default strength
    // 192, diffuse <= -0.5 maps through the vertex shader to texels 0..72.
    let intensity = 192. - (192. * scale).round();
    let first_lit = (192. * intensity / 256.) as usize + 1;
    // Approximate the subtractive shader with the renderer's two palette
    // endpoints. The default shade is 25% below the bright color.
    let weight = (scale * source.executable.float(0x882e3c)? * 4. * 255.).round() as u8;
    toon_ramp(library, first_lit, [weight, 255 - weight, 0, 255])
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
    steam_toon_ramp(source, library)?;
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
    let effects = FieldEffects {
        emote_texture: path("emotes"),
        emote_placements: Vec::new(),
        status_texture: path("status"),
        flashback_mask: path("flashback-mask"),
        palette,
        sprites: effect::sprite::all()
            .map(|id| Ok((id, sprite(image, id)?)))
            .collect::<Result<_>>()?,
        refraction: RefractionRecipe {
            sprite: sprite(image, 27)?,
            // Steam keeps the distortion atlases but omits their draw calls.
            displacement: [0.; 2],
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
        environment: crate::field_scene::environment::defaults(
            image,
            dimensions["particles"],
            dimensions["dust"],
        )?,
    };
    for recipe in settings.resolve_particles(None).values() {
        recipe.validate()?;
    }
    output::json(
        &library.join(resonance_content::field::settings::PATH),
        &settings,
    )
}
