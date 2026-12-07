//! Resident effects use the same programs, RGBA atlases and models as GC.
use super::*;
use crate::battle_effect_media::effect_model;
use resonance_content::battle_effect::{
    self, ActorColors, AdmissionColors, Tints,
    document::{COMMON, TECHNIQUES},
};

pub(crate) fn cook(source: &Source, library: &Path) -> Result<()> {
    let image = source.executable.as_ref();
    let atlases = Atlases::read(source, library)?;
    let package = source.battle()?;
    let directory = package.nested(6, "missing resident effect models")?;
    requirements!("resident effect model directory changed" => directory.len() == 13);
    let mut models = BTreeMap::new();
    for index in 0..directory.len() {
        let slot = u8::try_from(index + 1)?;
        let name = directory.name(index, "missing resident effect model")?;
        let owner = format!("battle/effects/common/models/model-{slot}");
        let (mut scene, mut native, _) = source.model(library, &owner).cook(name, "body")?;
        super::normalize_model_color(library, &scene, &mut native)?;
        scene.autoplay = false;
        models.insert(slot, effect_model([scene]));
    }
    for (member, name, document) in [(2, "common", COMMON), (3, "techniques", TECHNIQUES)] {
        let bank = package.data(member, "missing resident effect bank")?;
        let include: &[u8] = if member == 2 { &[19] } else { &[] };
        let mut definition = decode(bank, &[], include)
            .with_context(|| format!("resident {name} effect programs"))?;
        if member == 2 {
            // The port kept selector 52 in its stun actor, but installed the
            // three colored bird frames under palette 17 of resident bank 0.
            let index = definition
                .template_names
                .iter()
                .position(|n| n == battle_effect::document::STUN_BIRD)
                .context("missing stun bird")?;
            let Declaration::Particle { template, visual } = &mut definition.actors[index] else {
                bail!("stun actor is not a particle")
            };
            requirements!("resident stun bird binding changed" =>
                visual.texture.slot() == Some(0), template.state.palettes[0] == 52
            );
            template.state.palettes[0] = 17;
            // Recycling the inset grayscale cell for the first update flashes
            // white. Start on the same colored frame as the animation.
            ensure!(template.state.uv == [1, 65, 30, 30], "stun bird UV changed");
            template.state.uv = [0, 64, 32, 32];
        }
        let owner = format!("battle/effects/{name}");
        for (index, program) in definition.programs.iter().enumerate() {
            for event in program {
                if let EffectOperation::Unsupported { reason } = &event.operation {
                    eprintln!("  Unavailable resident {name} program {index}: {reason}");
                }
            }
        }
        for (name, declaration) in definition.template_names.iter().zip(&definition.actors) {
            if let Declaration::Unsupported { reason } = declaration {
                eprintln!("  Unavailable resident template {name}: {reason}");
            }
        }
        let kind = if member == 2 {
            AtlasBank::Common
        } else {
            AtlasBank::Techniques
        };
        let textures = atlases.textures(&owner, &mut definition, kind)?;
        let images = textures
            .values()
            .flatten()
            .map(|texture| texture.images.len())
            .sum::<usize>();
        definition.art = Some(Artwork {
            textures,
            models: models.clone(),
        });
        super::bind_scene_opacity(&mut definition)?;
        library.save(document, &definition)?;
        eprintln!(
            "  Resident {name} effects: {} programs, {} templates, {images} images",
            definition.programs.len(),
            definition.actors.len()
        );
    }
    let tints = feedback_tints(image)?;
    let common = package.data(2, "missing common effect bank")?;
    requirements!("contact feedback selects an absent common program" =>
        tints
            .contact_effects
            .iter()
            .all(|&member| member < common[4])
    );
    library.save(battle_effect::TINTS_PATH, &tints)?;
    Ok(())
}

fn feedback_tints(image: &PeImage) -> Result<Tints> {
    let code = crate::battle_callbacks::Instructions(image, "battle tint instruction");
    let stack_word = |at, slot: u8| -> Result<[u8; 4]> {
        if slot < 0x80 {
            code.operand(at, &[0xc7, 0x44, 0x24, slot])
        } else {
            code.operand(at, &[0xc7, 0x84, 0x24, slot, 0, 0, 0])
        }
    };

    // The element selects both a palette and a color. The last two
    // palette indices share a 16-bit word.
    let mut palettes = [0; 10];
    palettes[..4].copy_from_slice(&stack_word(0x4576a6, 0x98)?);
    palettes[4..8].copy_from_slice(&stack_word(0x4576b1, 0x9c)?);
    let last = code.operand::<2>(0x4576bc, &[0x66, 0xc7, 0x84, 0x24, 0xa0, 0, 0, 0])?;
    palettes[8..].copy_from_slice(&last);
    let mut colors = [[0; 4]; 10];
    let mut at = 0x4576c6;
    for (slot, color) in (0x70..0x98).step_by(4).zip(&mut colors) {
        *color = stack_word(at, slot)?;
        at += if slot < 0x80 { 8 } else { 11 };
    }

    let effects = code.word(0x465647, &[0x8a, 0x82])?;
    requirements!("contact feedback callbacks select different tables" =>
        effects == code.word(0x465748, &[0x8a, 0x80])?
    );
    let flashes = code.word(0x4657ff, &[0x8b, 0x04, 0x95])?;
    // Technique admission writes only RGB to the actor. Keep the unused
    // alpha channel opaque in the editable document.
    let admission = |at| -> Result<_> {
        let [r, g] = code.operand(at, &[0x66, 0xc7, 0x87, 0xdc, 1, 0, 0])?;
        let b = code.byte(at + 9, &[0xc6, 0x87, 0xde, 1, 0, 0])?;
        Ok([r, g, b, 255])
    };
    Ok(Tints {
        palettes,
        colors,
        actors: ActorColors {
            recovery: stack_word(0x413b96, 0x14)?, // First Aid
            buff: stack_word(0x414c7e, 0x40)?,     // Sharpness
            scan: stack_word(0x466ba0, 0x48)?,     // Magic Lens
            debuff: stack_word(0x40998e, 0x4c)?,   // Power Seal
        },
        contact_effects: *image.bytes::<10>(effects)?,
        contact_colors: image.rows::<4>(flashes, 10)?.try_into()?,
        admission_colors: AdmissionColors {
            basic: admission(0x43f873)?,
            advanced: admission(0x43f8c3)?,
            arcane: admission(0x43f97b)?,
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::authoring::{read_document, read_json};

    resonance_content::scenarios! {
        "requires RESONANCE_TEST_STEAM pointing to an installed Steam copy";
        setup {}
        martial_effect_members_match_steam_callbacks {
            use crate::battle_martial::Binding;
            use resonance_content::battle_martial::Seal;
            use symphonia_constants::TechniqueEffect;

            let source = crate::tests::english_source()?;
            let package = source.battle()?;
            let bank = package
                .member(3)?
                .context("missing technique effect bank")?;
            let definition = decode(bank, &[], &[])?;
            // The GameCube indices also resolve to valid programs. Check the
            // selector pushed by each Steam callback on both sides of the shift.
            let image = source.executable.as_ref();
            let martial = crate::battle_martial::read(source)?;
            let seal = |member| {
                martial
                    .variant(Binding::enemy(member))?
                    .callbacks
                    .seal
                    .context("missing seal")
            };
            let stat = |member| match seal(member)? {
                Seal::Stat { effect, .. } => Ok(effect),
                _ => anyhow::bail!("expected a stat seal"),
            };
            let Seal::Cyclone {
                marker, effects, ..
            } = seal(80)?
            else {
                anyhow::bail!("expected Cyclone Seal")
            };
            for (address, effect) in [
                (0x40c0cc, TechniqueEffect::EagleLanding.raw()),
                (0x407711, TechniqueEffect::ImpactBurst.raw()),
                (0x40aef0, TechniqueEffect::ImpactBurst.raw()),
                (0x40a8a1, marker),
                (0x40a9d1, effects[0]),
                (0x40aa49, effects[1]),
                (0x409930, stat(63)?),
                (0x409d10, stat(66)?),
                (0x40a0f0, stat(69)?),
            ] {
                let member = match image.byte(address)? {
                    0x6a => u32::from(image.byte(address + 1)?),
                    0x68 => image.word(address + 1)?,
                    _ => anyhow::bail!("missing effect selector at {address:#x}"),
                };
                assert_eq!(u32::from(effect), member, "{effect:?}");
                assert!(
                    !definition.programs[member as usize].is_empty(),
                    "{effect:?}"
                );
            }
        }

        lightning_tiger_keeps_the_color_only_flare_and_masked_arc {
            let source = crate::tests::english_source()?;
            let output = tempfile::tempdir()?;
            cook(source, output.path())?;
            let bank: Definition = read_json(output.path(), TECHNIQUES)?;
            let artwork = bank.art.as_ref().context("missing technique artwork")?;
            for (name, opaque) in [("additive-ring-7", true), ("additive-ring-11", false)] {
                let index = bank
                    .template_names
                    .iter()
                    .position(|n| n == name)
                    .context("missing sword arc")?;
                let particle = &bank.actors[index];
                let binding = &particle.particle_visual()?.texture;
                let texture =
                    &artwork.textures[&binding.slot().context("missing arc texture slot")?][0];
                let image = texture.palette_image(
                    binding.palette_set(),
                    particle.template()?.state.palettes[0],
                )?;
                let page = crate::media::read(output.path(), &texture.images[image].path)?;
                let levels = resonance_formats::texture::ktx2(&read_document(
                    output.path(),
                    page.source.as_str(),
                )?)?;
                let p = &levels[0];
                let rgba = resonance_formats::texture::rgba_region(
                    [p.width, p.height],
                    &p.rgba,
                    page.region().unwrap_or([0, 0, p.width, p.height]),
                )?;
                assert_eq!(rgba.chunks_exact(4).all(|p| p[3] == 255), opaque, "{name}");
                assert!(rgba.chunks_exact(4).any(|p| p[3] > 128), "{name}");
            }
        }
    }
}
