//! Steam's wider effect records stop at the shared effect compiler boundary.
use crate::battle_effect_media::intern;
use crate::{
    audio_effects,
    battle_effect_recipes::{Command, NativeBank, Pools, Row, modifier_layout},
    effect_atlas, model, monsters,
    prelude::*,
};
use resonance_content::{
    battle_effect::{
        EffectOperation,
        declaration::Declaration,
        document::{Artwork, Definition},
        visual::ParticleTexture,
    },
    battle_model::document::Model,
};
use symphonia_constants::MonsterId;

mod atlases;
pub(crate) use atlases::{AtlasBank, Atlases};
mod embedded_outline;
mod fixed_atlas;
pub(crate) use fixed_atlas::Cell;
mod model_artwork;
mod model_color;
mod opacity;
mod resident;
pub(crate) use model_color::normalize as normalize_model_color;
pub(crate) use opacity::bind as bind_scene_opacity;
pub(crate) use resident::cook as cook_resident;

/// Modifier targets address the unexpanded declaration. Floating point operands
/// use whole words; the remaining operands are independent halfwords.
fn modifier(bytes: &[u8], mut at: usize, result: &mut Vec<u8>) -> Result<u32> {
    let mut render_flags = 0;
    loop {
        let opcode = half(bytes, at)?;
        if opcode == 0xffff {
            result.extend(opcode.to_be_bytes());
            return Ok(render_flags);
        }
        let (size, wide) = modifier_layout(opcode)?;
        let row = lookup!(bytes[at..at + size] => "truncated Steam halfword")?;
        let target = match (opcode, half(row, 2)?) {
            (21, _) => 0x14,
            (22, _) => 0x5c,
            (26 | 27, _) => 0x40,
            (_, target @ (0..=0x13 | 0x7ff8..=0x7fff)) => target,
            (_, target @ 0x20..=0x167) => target - 8,
            (_, target) => bail!("Steam particle destination {target:#x} is not converted"),
        };
        result.extend(opcode.to_be_bytes());
        result.extend(target.to_be_bytes());
        let (words, halves) = row[4..].split_at(wide * 4);
        for bytes in words.as_chunks::<4>().0 {
            let mut value = u32::from_le_bytes(*bytes);
            if opcode == 21 {
                // These constructor ORs select an already supported static visual
                // and actor ordering. Intern a declaration variant at the call
                // site rather than adding mutable pipeline state to the runtime.
                const STATIC_RENDER_FLAGS: u32 = 0x80000 | 0x2000;
                render_flags |= value & STATIC_RENDER_FLAGS;
                value &= !STATIC_RENDER_FLAGS;
            }
            result.extend(value.to_be_bytes());
        }
        for &[lo, hi] in halves.as_chunks::<2>().0 {
            result.extend([hi, lo]);
        }
        at += size;
    }
}

fn pools(bytes: &[u8]) -> Result<Pools<'_>> {
    requirements!("invalid Steam effect bank" => bytes.len() >= 40, bytes.starts_with(b"ef1\0"));
    let offsets: &[[u8; 4]; 6] = bytes[8..32].as_chunks::<4>().0.try_into()?;
    let pools = Pools::split(
        bytes,
        offsets.map(|raw| u32::from_le_bytes(raw) as usize),
        40,
    )
    .context("effect section outside bank")?;
    ensure!(
        pools.actors.len().is_multiple_of(360),
        "misaligned Steam effect actor pool"
    );
    Ok(pools)
}

fn canonical(bytes: &[u8]) -> Result<NativeBank<'_>> {
    let pools = pools(bytes)?;
    let mut actors = read_rows(pools.actors.as_chunks::<360>().0, |bytes| {
        requirements!("expanded particle flags are not converted" => word(bytes, 28)? == 0);
        Ok(Row::Actor(bytes, word(bytes, 24)?))
    })?;
    let (rows, tail) = pools.commands.as_chunks::<8>();
    ensure!(tail.is_empty(), "misaligned Steam effect commands");
    let (tracks, tail) = pools.uv.as_chunks::<12>();
    ensure!(tail.is_empty(), "misaligned Steam effect UV pool");

    // Zero denotes no edits. Keep the original modifier base for diagnostics
    // that report a program's failing offset.
    let mut modifiers = vec![0; 20];
    let mut edits = BTreeMap::new();
    let mut variants = BTreeMap::new();
    let commands = read_rows(rows, |row| {
        let mut opcode = row[2];
        let value = word(row, 4)?;
        let operand = match opcode {
            252 => audio_effects::id(value as u16)?,
            253 | 0..=251 if value != 0 => {
                let &(offset, flags) = intern(&mut edits, value as usize, |pointer| {
                    let start = pointer
                        .checked_sub(pools.modifier_offset)
                        .filter(|&at| at < pools.modifiers.len())
                        .context("effect modifier outside pool")?;
                    let offset = u16::try_from(modifiers.len())
                        .context("effect bank exceeds canonical offset range")?;
                    Ok((offset, modifier(pools.modifiers, start, &mut modifiers)?))
                })?;
                if flags != 0 {
                    ensure!(
                        opcode < 252,
                        "static render flags cannot change a retained particle"
                    );
                    opcode = *intern(&mut variants, (opcode, flags), |&(id, flags)| {
                        ensure!(actors.len() < 252, "too many effect declaration variants");
                        let slot = usize::from(id);
                        let actor = lookup!(actors[slot] => "modifier actor exceeds pool")?;
                        let Row::Actor(bytes, original) = *actor else {
                            unreachable!()
                        };
                        let variant = actors.len() as u8;
                        actors.push(Row::Actor(bytes, original | flags));
                        Ok(variant)
                    })?;
                }
                offset
            }
            _ if (value as i32) < 0 => {
                i16::try_from(value as i32).context("expanded negative effect operand")? as u16
            }
            _ => u16::try_from(value).context("expanded effect command operand")?,
        };
        Ok(Command {
            age: signed(row, 0)?,
            opcode,
            argument: row[3],
            operand,
        })
    })?;
    let uv = map_rows(tracks, Row::Uv);
    let roots = read_rows(0..usize::from(bytes[4]), |index| {
        let root = half(pools.roots, index * 2)? as i16;
        let root = usize::try_from(root).context("negative effect program root")?;
        requirements!("effect root outside commands" =>
            root.is_multiple_of(8), root < pools.commands.len()
        );
        Ok(root / 8)
    })?;
    for index in 0..usize::from(bytes[5]) {
        native!(root = usize::from(half(pools.uv_roots, index * 2)?) =>
            root.is_multiple_of(12) && root < pools.uv.len(), "effect UV root outside pool");
    }
    Ok(NativeBank {
        actors,
        modifiers: modifiers.into(),
        uv,
        commands,
        roots,
    })
}

pub(crate) fn decode(bytes: &[u8], bones: &[String], include: &[u8]) -> Result<Definition> {
    canonical(bytes)?.decode(bones, include)
}

fn models(
    source: &Source,
    library: &Path,
    package: &[u8],
    owner: &str,
) -> Result<BTreeMap<u8, Model>> {
    let metadata = monsters::metadata(package)?;
    let count = usize::from(metadata[0x1f4]);
    ensure!(count <= 6, "enemy effect model count exceeds directory");
    let mut attached = BTreeMap::<u8, Vec<u16>>::new();
    let mut wings = BTreeSet::new();
    for row in monsters::attachments(package, metadata)? {
        if row[3] & 0x40 != 0 {
            requirements!("layered wing attachment source recipe changed" =>
                usize::from(row[0]) < count, row[3] == 0x70
            );
            wings.insert(row[0]);
        }
        if row[1] != 0 {
            attached.entry(row[0]).or_default().push(u16::from(row[1]));
        }
    }
    let mut models = BTreeMap::new();
    for slot in 0..count {
        let Some(body) = monsters::reference(package, 0x180 + slot * 4)? else {
            continue;
        };
        let outline = monsters::reference(package, 0x198 + slot * 4)?.unwrap_or_default();
        let mut motions = Vec::new();
        if let Some(motion) = monsters::reference(package, 0x1b0 + slot * 4)? {
            motions.push((0, motion));
        }
        if let Some(slots) = attached.get(&(slot as u8)) {
            for &motion in slots {
                ensure!(motion < 80, "attached effect motion exceeds directory");
                if let Some(name) = monsters::reference(package, 0x20 + usize::from(motion) * 4)? {
                    if !motions.iter().any(|(slot, _)| *slot == motion) {
                        motions.push((motion, name));
                    }
                }
            }
        }
        let model_owner = format!("{owner}/models/model-{slot}");
        let layered_wing = wings.contains(&(slot as u8));
        let writer = source.model(library, &model_owner);
        let (mut layers, mut native) = if layered_wing {
            // These source-declared additive wing layers have no outline or
            // character depth pass. Other effect models retain their existing
            // source-shell classification and rendering recipe.
            requirements!("layered wing source body or outline changed" =>
                outline.is_empty(),
                matches!(
                    body.to_ascii_lowercase().as_str(),
                    "bh00_obj003.tomdlb_d" | "bh22_obj004.tomdlb_d" | "ba03_obj001.tomdlb_d"
                )
            );
            let (scene, native, _) = writer.part(body, "body", &motions)?;
            (vec![crate::battle_effect_media::layer(scene)], native)
        } else {
            let (preview, native) =
                writer.preview_with_outline([body, outline], &motions, |model, scene| {
                    Ok(!embedded_outline::present_with_clips(
                        model, library, scene,
                    )?)
                })?;
            (preview.parts, native)
        };
        normalize_model_color(library, &layers[0].scene, &mut native)?;
        if layered_wing {
            ensure!(
                outline.is_empty()
                    && native.materials.textures.len() == 1
                    && native.materials.records.iter().all(|material| {
                        matches!(material.textures.as_slice(), [slot] if slot.kind == 0 && slot.texture == 0)
                    }),
                "layered wing source no longer has one body color atlas"
            );
            model_artwork::wing_color_slot(&mut layers[0].scene)?;
        }
        for part in &mut layers {
            part.animation = None;
            part.scene.autoplay = false;
        }
        models.insert(slot as u8, crate::battle_effect_media::layered(layers));
    }
    Ok(models)
}

/// A program can reuse a notice actor or leave it unused. Match the native
/// slots first, then replace only notices reached by the cooked programs.
pub(crate) fn localized(source: &Source, english: &Path, stage: &Path) -> Result<()> {
    use crate::authoring;
    use std::ffi::CStr;

    let image = source.executable.as_ref();
    let base = source.localized(Language::English);
    for id in 0..u16::try_from(monsters::count(image)?)? {
        let package = monsters::package(image, id)?;
        let path = format!(
            "battle/enemies/{}/effects/effects.jsonc",
            monsters::symbol(id)
        );
        if !source.has_localized(package) {
            continue;
        }
        let Some(document) = authoring::optional_document(english, &path)? else {
            continue;
        };
        let bytes = source.enemy(id)?;
        let Some(bank) = monsters::member(&bytes, 0x1cc)? else {
            continue;
        };
        let original = base.enemy(id)?;
        let native = monsters::member(&original, 0x1cc)?.context("missing base effect bank")?;
        let before = pools(native)?.actors;
        let after = pools(bank)?.actors;
        requirements!("changed effect actor count in {package}" => before.len() == after.len());
        let mut labels = BTreeMap::new();
        for (old, new) in before.chunks_exact(360).zip(after.chunks_exact(360)) {
            if old[0] != 25 || new[0] != 25 {
                continue;
            }
            let old = CStr::from_bytes_until_nul(&old[184..])?.to_bytes();
            let new = CStr::from_bytes_until_nul(&new[184..])?.to_bytes();
            // Unchanged notices include Japanese text in the original code page.
            if old == new {
                continue;
            }
            let old = encoding_rs::SHIFT_JIS
                .decode_without_bom_handling_and_without_replacement(old)
                .context("invalid base effect notice")?;
            let new = encoding_rs::WINDOWS_1252
                .decode_without_bom_handling_and_without_replacement(new)
                .context("invalid localized effect notice")?;
            requirements! {
                "invalid notice in {package}" =>
                    !new.is_empty(), !new.chars().any(char::is_control);
                "ambiguous effect notice in {package}" =>
                    labels
                        .insert(old, new.clone())
                        .is_none_or(|prior| prior == new);
            }
        }
        if labels.is_empty() {
            continue;
        }
        let mut effects: Definition = resonance_content::library::decode(&document)
            .with_context(|| format!("decode cooked {path}"))?;
        for event in effects.programs.iter_mut().flatten() {
            if let EffectOperation::Notice { text } = &mut event.operation
                && let Some(label) = labels.get(text.as_str())
            {
                label.as_ref().clone_into(text);
            }
        }
        stage.save(path, &effects)?;
    }
    Ok(())
}

fn restore_boost(effects: &mut Definition) -> Result<()> {
    let index = effects
        .template_names
        .iter()
        .position(|key| key == "additive-billboard-ribbon")
        .context("missing enemy ribbon")?;
    // Selector 26 misses the stat boost ribbon. Selector 34 covers it in
    // purple without recoloring the central glow or the ground effect.
    effects.actors[index].template_mut()?.state.palettes[0] = 34;
    Ok(())
}

/// Programs, sprite atlases and models use the ordinary enemy-local effect document.
pub(crate) fn cook_enemies(
    source: &Source,
    inputs: &Path,
    library: &Path,
    selected: Option<&[u16]>,
) -> Result<()> {
    let atlases = Atlases::read(source, library)?;
    let selection =
        monsters::Selection::new(source, selected, "enemy effect selection exceeds catalogue")?;
    let mut prepared = 0;
    let mut model_count = 0;
    let mut image_count = 0;
    let failures = selection.visit("effects", |id, bytes| {
        let mut definition = if let Some(bank) = monsters::member(bytes, 0x1cc)? {
            let body = source.require(
                monsters::reference(bytes, 0x18)?.context("missing enemy effect owner body")?,
            )?;
            let bones = model::Rig::read(&body)?.joint_names();
            decode(bank, &bones, &[])?
        } else {
            Definition {
                programs: Vec::new(),
                template_names: Vec::new(),
                document: None,
                actors: Vec::new(),
                art: None,
            }
        };
        let name = monsters::symbol(id);
        let owner = format!("battle/enemies/{name}/effects");
        let textures = atlases.textures(&owner, &mut definition, AtlasBank::Enemy(bytes))?;
        let images: usize = textures
            .values()
            .flatten()
            .map(|texture| texture.images.len())
            .sum();
        let models = models(source, library, bytes, &owner)?;
        let count = models.len();
        definition.art = Some(Artwork { textures, models });
        crate::battle_enemies::bind_carried_effects(
            source,
            library,
            bytes,
            &name,
            &mut definition,
        )?;
        bind_scene_opacity(&mut definition)?;
        if let Some(enemy) = monsters::known(id) {
            match enemy {
                MonsterId::LivingArmor => restore_boost(&mut definition)?,
                _ => crate::corrections::wings::enemy(inputs, library, enemy, &mut definition)?,
            }
        }
        library.save(Path::new(&owner).join("effects.jsonc"), &definition)?;
        prepared += 1;
        model_count += count;
        image_count += images;
        Ok(())
    });
    eprintln!(
        "  Enemy effects: {prepared} program banks, {model_count} model slots and {image_count} sprite images"
    );
    ensure!(
        failures.is_empty(),
        "enemy effect banks remain unconverted: {failures:?}"
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    use resonance_content::battle_effect::{
        EffectOperation::*,
        ParticleBirth,
        ParticleGeometry::Size,
        ValueRange,
        visual::ParticleShape::{NoDraw, SquareBand},
    };

    fn particle(kind: u8, flags: u32) -> [u8; 360] {
        native_row!(360; 0 => kind, 2 => 255u8, 24 => flags, 58 => 255u8)
    }

    fn scalar_edits(rows: &[(u16, u16, f32, u16)]) -> Vec<u8> {
        let mut edits = Vec::new();
        for &(opcode, target, literal, scratch) in rows {
            edits.extend(native_row!(12; 0 => opcode, 2 => target, 4 => literal, 8 => scratch));
        }
        edits.extend(u16::MAX.to_le_bytes());
        edits
    }

    type Command = (u16, u8, u8, u32);
    fn fixture(actor: &[u8], edits: &[u8], commands: &[Command]) -> Vec<u8> {
        let modifier = 40 + actor.len() as u32;
        let command = modifier + edits.len() as u32;
        let uv = command + commands.len() as u32 * 8;
        let mut bank = native_row!(40;
            0 => u32::from_le_bytes(*b"ef1\0"), 4 => 1u8,
            8 => 40u32, 12 => command, 16 => modifier, 20 => uv, 24 => uv, 28 => uv + 2,
        )
        .to_vec();
        bank.extend(actor);
        bank.extend(edits);
        for &(age, code, arg, value) in commands {
            bank.extend(native_row!(8; 0 => age, 2 => code, 3 => arg, 4 => value));
        }
        bank.extend([0; 2]);
        bank
    }

    fn compile(actor: &[u8], edits: &[u8], commands: &[Command]) -> Result<Definition> {
        decode(&fixture(actor, edits, commands), &[], &[])
    }

    fn spawn(bank: &Definition, index: usize) -> (u8, &ParticleBirth) {
        match &bank.programs[0][index].operation {
            Spawn {
                particle, birth, ..
            } => (*particle, birth),
            _ => panic!("expected particle birth {index}"),
        }
    }

    fn delayed(bank: &Definition) -> &resonance_content::battle_effect::MotionChange {
        match &bank.programs[0][1].operation {
            SetMotion { motion, .. } => motion,
            _ => panic!("expected delayed motion"),
        }
    }

    #[test]
    fn correlated_scratch_addition_keeps_one_draw_and_scales_discrete_steps() -> Result<()> {
        let mut edits = native_row!(8; 0 => 11u16, 2 => 0x7ff8u16, 4 => 300u16).to_vec();
        edits.extend(scalar_edits(&[
            (8, 0x7ff8, 60., 0x7ff8),
            (7, 0xb8, 0., 0x7ff8),
        ]));
        let definition = compile(&particle(5, 0), &edits, &[(0, 0, 0, 400), (1, 254, 0, 0)])?;
        let (_, birth) = spawn(&definition, 0);
        observe!(birth.random_draws => 1, birth.parameters().all(|value| value.as_range().is_some()));
        let range = birth.size[0]
            .as_ref()
            .and_then(|v| v.as_range())
            .context("missing doubled scratch range")?;
        observe!((range.step - 0.2).abs() < f32::EPSILON, range.draw => Some(0));
        let original = ValueRange {
            min: -29.9,
            max: 29.9,
            step: 0.1,
            draw: Some(0),
            reverse: false,
        };
        for unit in [0., 0.1, 0.5, 0.999] {
            assert!((range.sample(unit) - 2. * original.sample(unit)).abs() < 0.0001);
        }
        birth.validate()?;
        Ok(())
    }

    #[test]
    fn retained_angle_addition_updates_later_birth_scratch_without_a_runtime_register() -> Result<()>
    {
        let mut edits = scalar_edits(&[(8, 0x68, -30., 0), (8, 0x7ffb, -30., 0)]);
        let copy = 400 + edits.len() as u32;
        edits.extend(scalar_edits(&[(7, 0x68, 0., 0x7ffb)]));
        let commands = [
            (0, 0, 0, 0),
            (2, 253, 0, 400),
            (3, 0, 0, copy),
            (4, 254, 0, 0),
        ];
        let bank = compile(&particle(14, 0x40000), &edits, &commands)?;
        observe!(
            delayed(&bank).angles_add => Some([0., 0., -30.]),
            spawn(&bank, 2).1.angles[2] => Some(ValueRange::fixed(-30.)),
        );
        Ok(())
    }

    #[test]
    fn retained_angular_velocity_addition_keeps_its_axis_and_prior_assignment() -> Result<()> {
        let edits = scalar_edits(&[(7, 0x70, 2.5, 0), (8, 0x70, -2.5, 0)]);
        let commands = [(0, 0, 0, 0), (2, 253, 0, 400), (3, 254, 0, 0)];
        let bank = compile(&particle(14, 0x40000), &edits, &commands)?;
        let motion = delayed(&bank);
        observe!(
            motion.angular_velocity => [None, Some(2.5), None],
            motion.angular_velocity_add => Some([0., -2.5, 0.]),
        );
        Ok(())
    }

    #[test]
    fn constructor_render_flags_select_an_interned_static_declaration() -> Result<()> {
        let edits = native_row!(18;
            0 => 21u16, 2 => 0x18u16, 4 => 0x80000u32,
            8 => 21u16, 10 => 0x18u16, 12 => 0x2000u32, 16 => u16::MAX,
        );
        let changed = (0, 0, 0, 400);
        let commands = [(0, 0, 0, 0), changed, changed, (1, 254, 0, 0)];
        let bank = fixture(&particle(5, 0), &edits, &commands);
        assert_eq!(canonical(&bank)?.actor_count(), 2);
        let definition = decode(&bank, &[], &[])?;
        let [base, variant, repeat] = [0, 1, 2].map(|i| spawn(&definition, i).0);
        assert_ne!(base, variant);
        assert_eq!(variant, repeat);
        for (particle, enabled) in [(base, true), (variant, false)] {
            let declaration = &definition.actors[usize::from(particle)];
            assert_eq!(declaration.particle_visual()?.depth_test, enabled);
            assert_eq!(declaration.particle_visual()?.after_actor, !enabled);
            assert_eq!(declaration.template()?.draw_after_target, !enabled);
        }
        Ok(())
    }

    scenarios! {
        square_band_controller_and_primary_only_color_flag_keep_the_common_contract(
            actor = particle(20, 0x8000_0008)
        ) {
            {
                actor[48..52].copy_from_slice(&[0, 0, 0, 64]);
                actor[52..56].copy_from_slice(&[3, 3, 3, 16]);
                native_row!(mut actor; 188 => 4f32, 192 => 300f32);
                let bank = compile(actor, &[], &[(0, 0, 0, 0), (1, 254, 0, 0)])?;
                let declaration = &bank.actors[0];
                let template = declaration.template()?;
            } => [
                declaration.particle_visual()?.geometry => SquareBand,
                template.brighten_primary_only,
                template.state.brighten => [0, 0, 0, 64],
                template.fade => [3, 3, 3, 16],
                matches!(template.state.geometry, Size { value: [0., 4., 300.], .. }),
            ];
        }
        no_draw_controller_retains_its_shared_particle_timeline(actor = particle(14, 0)) {
            {
                native_row!(mut actor; 16 => 6u16);
                let bank = compile(actor, &[], &[(0, 0, 0, 0), (6, 254, 0, 0)])?;
                let declaration = &bank.actors[0];
            } => [
                declaration.template()?.lifetime => Some(7),
                declaration.particle_visual()?.geometry => NoDraw,
            ];
        }
        sound_only_bank_keeps_wide_sound_ids_without_an_actor_pool(
            bank = compile(&[], &[], &[(0, 252, 2, 310), (1, 254, 0, 0)])?
        ) {
            {} => [
                bank.actors.is_empty(),
                bank.programs[0][0].operation => Sound { id: 822, priority: 2 },
            ];
            {
                let bytes = resonance_formats::json::encode(&*bank)?;
                let round_trip: Definition = resonance_content::library::decode(&bytes)?;
            } => [round_trip.programs => bank.programs];
        }
        large_actor_pool_decodes_without_truncation(
            actors = native_row!(360; 0 => 22u8, 16 => 8u16, 24 => 0x1234u32).repeat(200)
        ) {
            {
                let bytes = fixture(actors, &[], &[(0, 199, 0, 0), (1, 254, 0, 0)]);
            } => [canonical(&bytes)?.actor_count() * 360 > usize::from(u16::MAX)];
            {
                let bank = decode(&bytes, &[], &[])?;
            } => [bank.programs[0][0].operation => Shake { duration: 8, amplitude: 0x1234 }];
        }
        unavailable_program_does_not_publish_its_valid_sound_prefix(
            bytes = fixture(&[], &[], &[(0, 252, 2, 310)])
        ) {
            {
                let bank = decode(bytes, &[], &[])?;
            } => [
                bank.programs[0].len() => 1,
                bank.programs[0][0].at => 0,
                matches!(bank.programs[0][0].operation, Unsupported { .. }),
            ];
            { bytes[8..12].fill(0); } => [decode(bytes, &[], &[]).is_err()];
        }
    }

    #[test]
    fn model_byte_fields_and_relocated_float_edits_reach_shared_declarations() -> Result<()> {
        let mut actor = particle(3, 0x404);
        native_row!(mut actor;
            2 => 2u8, 6 => 16u8, 184 => 1f32, 188 => 1f32,
            192 => 1f32, 220 => 4u8, 221 => 3u8,
        );
        let edits = scalar_edits(&[(7, 0x3c, 2., 0)]);
        let bank = fixture(&actor, &edits, &[(0, 0, 250, 400), (1, 254, 0, 0)]);
        let native = canonical(&bank)?;
        assert_eq!(native.actor(0)?[6], 16);
        let definition = native.decode(&["root".into(), "EF00_ARM".into()], &[])?;
        let Declaration::ModelParticle { binding, .. } = &definition.actors[0] else {
            anyhow::bail!("model declaration changed kind")
        };
        assert_eq!((binding.slot, binding.animation), (4, Some(3)));
        let (_, birth) = spawn(&definition, 0);
        observe!(birth.origin_bone => Some(1), birth.offset[0] => Some(ValueRange::fixed(2.).into()));
        Ok(())
    }
}
