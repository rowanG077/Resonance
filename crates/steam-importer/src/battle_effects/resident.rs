//! Resident effects use the same programs, RGBA atlases and models as GC.
use super::*;
use crate::package::Package;
use resonance_content::battle_effect::{
    self, ActorColors, AdmissionColors, Tints,
    document::{COMMON, TECHNIQUES},
};
use resonance_importer::battle_effect_media::effect_model;

pub(crate) fn cook(source: &Source, library: &Path) -> Result<()> {
    let image = source.executable.as_ref();
    let atlases = effect_atlas::Directory::read(image)?;
    let residents = effect_atlas::residents(source, image)?;
    let bytes = source.require("BTLusual.pac")?;
    let package = Package::parse(&bytes)?;
    let directory = Package::parse(
        package
            .member(6)?
            .context("missing resident effect models")?,
    )?;
    ensure!(
        directory.len() == 13,
        "resident effect model directory changed"
    );
    let mut models = BTreeMap::new();
    for index in 0..directory.len() {
        let slot = u8::try_from(index + 1)?;
        let name = directory
            .reference(index)?
            .context("missing resident effect model")?;
        let (mut scene, mut native) = model::cook(
            source,
            library,
            name,
            &format!("battle/effects/common/models/model-{slot}"),
            "body",
        )?;
        super::normalize_model_color(library, &scene, &mut native)?;
        scene.autoplay = false;
        models.insert(slot, effect_model([scene]));
    }
    for (member, name, document) in [(2, "common", COMMON), (3, "techniques", TECHNIQUES)] {
        let bank = package
            .member(member)?
            .context("missing resident effect bank")?;
        let include: &[u8] = if member == 2 { &[19] } else { &[] };
        let mut definition = decode_including(bank, &[], include, bind_stride)
            .with_context(|| format!("resident {name} effect programs"))?;
        if member == 2 {
            // The port kept selector 52 in its stun actor, but installed the
            // three colored bird frames under palette 17 of resident bank 0.
            let index = definition
                .template_names
                .iter()
                .position(|n| n == battle_effect::document::STUN_BIRD)
                .context("missing stun bird")?;
            let Declaration::Particle { template, visual } = &mut definition.templates[index]
            else {
                anyhow::bail!("stun actor is not a particle")
            };
            ensure!(
                visual.texture.slot() == Some(0) && template.state.palettes[0] == 52,
                "resident stun bird binding changed"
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
        for (name, declaration) in definition.template_names.iter().zip(&definition.templates) {
            if let Declaration::Unsupported { reason } = declaration {
                eprintln!("  Unavailable resident template {name}: {reason}");
            }
        }
        let slots = definition
            .templates
            .iter()
            .filter_map(|declaration| declaration.particle_visual().ok()?.texture.slot())
            .collect::<BTreeSet<_>>();
        let mut textures = BTreeMap::new();
        let mut sheets = effect_atlas::Sheets::new(&owner);
        for slot in slots {
            let resource = residents
                .get(&slot)
                .with_context(|| format!("unbound resident effect atlas {slot}"))?;
            let mut texture = effect_atlas::cook(
                source,
                &mut sheets,
                &mut definition,
                resource,
                atlases.get(resource),
                slot,
                effect_atlas::Layer::Color,
            )?;
            if member == 2 && slot == 0 {
                super::fixed_atlas::append(
                    source,
                    library,
                    resource,
                    atlases.get(resource),
                    &owner,
                    &mut texture,
                )?;
            }
            textures.insert(slot, vec![texture]);
        }
        sheets.write(library)?;
        let images = textures
            .values()
            .flatten()
            .map(|texture| texture.images.len())
            .sum::<usize>();
        definition.artwork = Some(Artwork::from_models(textures, models.clone())?);
        super::bind_scene_opacity(&mut definition)?;
        output::json(&library.join(document), &definition)?;
        eprintln!(
            "  Resident {name} effects: {} programs, {} templates, {images} images",
            definition.programs.len(),
            definition.templates.len()
        );
    }
    let tints = feedback_tints(image)?;
    let common = package.member(2)?.context("missing common effect bank")?;
    ensure!(
        tints
            .contact_effects
            .iter()
            .all(|&member| member < common[4]),
        "contact feedback selects an absent common program"
    );
    output::json(&library.join(battle_effect::TINTS_PATH), &tints)?;
    Ok(())
}

fn feedback_tints(image: &pe::Image) -> Result<Tints> {
    let operand = |at, opcode: &[u8], size| {
        image
            .slice(at, opcode.len() + size)?
            .strip_prefix(opcode)
            .with_context(|| format!("battle tint instruction changed at {at:#x}"))
    };
    let stack_word = |at, slot: u8| -> Result<[u8; 4]> {
        let bytes = if slot < 0x80 {
            operand(at, &[0xc7, 0x44, 0x24, slot], 4)?
        } else {
            operand(at, &[0xc7, 0x84, 0x24, slot, 0, 0, 0], 4)?
        };
        Ok(bytes.try_into()?)
    };

    // The element selects both a palette and a color. The last two
    // palette indices share a 16-bit word.
    let mut palettes = [0; 10];
    palettes[..4].copy_from_slice(&stack_word(0x4576a6, 0x98)?);
    palettes[4..8].copy_from_slice(&stack_word(0x4576b1, 0x9c)?);
    palettes[8..].copy_from_slice(operand(
        0x4576bc,
        &[0x66, 0xc7, 0x84, 0x24, 0xa0, 0, 0, 0],
        2,
    )?);
    let mut colors = [[0; 4]; 10];
    let mut at = 0x4576c6;
    for (slot, color) in (0x70..0x98).step_by(4).zip(&mut colors) {
        *color = stack_word(at, slot)?;
        at += if slot < 0x80 { 8 } else { 11 };
    }

    let effects = pe::word(operand(0x465647, &[0x8a, 0x82], 4)?, 0)?;
    ensure!(
        effects == pe::word(operand(0x465748, &[0x8a, 0x80], 4)?, 0)?,
        "contact feedback callbacks select different tables"
    );
    let flashes = pe::word(operand(0x4657ff, &[0x8b, 0x04, 0x95], 4)?, 0)?;
    // Technique admission writes only RGB to the actor. Keep the unused
    // alpha channel opaque in the editable document.
    let admission = |at| -> Result<_> {
        let rg = operand(at, &[0x66, 0xc7, 0x87, 0xdc, 1, 0, 0], 2)?;
        let b = operand(at + 9, &[0xc6, 0x87, 0xde, 1, 0, 0], 1)?;
        Ok([rg[0], rg[1], b[0], 255])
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
        contact_effects: image.slice(effects, 10)?.try_into()?,
        contact_colors: image.slice(flashes, 40)?.as_chunks::<4>().0.try_into()?,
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
    use resonance_importer::authoring::{read_document, read_json};

    #[test]
    #[ignore = "requires RESONANCE_TEST_STEAM pointing to an installed Steam copy"]
    fn martial_effect_members_match_steam_callbacks() -> Result<()> {
        use crate::battle_martial::Binding;
        use resonance_content::battle_martial::Seal;
        use symphonia_constants::TechniqueEffect;

        let source = crate::tests::english_source()?;
        let bytes = source.require("BTLusual.pac")?;
        let package = Package::parse(&bytes)?;
        let bank = package
            .member(3)?
            .context("missing technique effect bank")?;
        let definition = decode(bank, &[], bind_stride)?;
        // The GameCube indices also resolve to valid programs. Check the
        // selector pushed by each Steam callback on both sides of the shift.
        let image = source.executable.as_ref();
        let martial = crate::battle_martial::read(source)?;
        let seal = |member| {
            martial
                .variant(Binding::enemy(member))?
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
                0x68 => crate::pe::word(image.slice(address + 1, 4)?, 0)?,
                _ => anyhow::bail!("missing effect selector at {address:#x}"),
            };
            assert_eq!(u32::from(effect), member, "{effect:?}");
            assert!(
                !definition.programs[member as usize].is_empty(),
                "{effect:?}"
            );
        }
        Ok(())
    }

    #[test]
    #[ignore = "requires RESONANCE_TEST_STEAM pointing to an installed Steam copy"]
    fn lightning_tiger_keeps_the_color_only_flare_and_masked_arc() -> Result<()> {
        let source = crate::tests::english_source()?;
        let output = tempfile::tempdir()?;
        cook(source, output.path())?;
        let bank: Definition = read_json(output.path(), TECHNIQUES)?;
        let artwork = bank.artwork.as_ref().context("missing technique artwork")?;
        for (name, opaque) in [("additive-ring-7", true), ("additive-ring-11", false)] {
            let index = bank
                .template_names
                .iter()
                .position(|n| n == name)
                .context("missing sword arc")?;
            let particle = &bank.templates[index];
            let binding = &particle.particle_visual()?.texture;
            let texture =
                &artwork.textures[&binding.slot().context("missing arc texture slot")?][0];
            let image = texture.palette_image(
                binding.palette_set(),
                particle.template()?.state.palettes[0],
            )?;
            let page = resonance_importer::media::read(output.path(), &texture.images[image].path)?;
            let levels = resonance_asset_writer::texture::ktx2(&read_document(
                output.path(),
                page.source.as_str(),
            )?)?;
            let p = &levels[0];
            let rgba = resonance_asset_writer::texture::rgba_region(
                [p.width, p.height],
                &p.rgba,
                page.region().unwrap_or([0, 0, p.width, p.height]),
            )?;
            assert_eq!(rgba.chunks_exact(4).all(|p| p[3] == 255), opaque, "{name}");
            assert!(rgba.chunks_exact(4).any(|p| p[3] > 128), "{name}");
        }
        Ok(())
    }
}
