//! Bind effect declarations from both native sources to authored models and artwork.
mod native;
use crate::{effect_atlas, model, monsters, prelude::*};
pub(crate) use native::{DiscAtlas, NativeBank};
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

pub(crate) fn decode(bytes: &[u8], bones: &[String], include: &[u8]) -> Result<Definition> {
    NativeBank::steam(bytes)?.decode(bones, include)
}

fn models(
    job: Import<'_>,
    enemy: &monsters::Enemy<'_>,
    owner: &str,
) -> Result<BTreeMap<u8, Model>> {
    let package = enemy.bytes;
    let metadata = enemy.metadata;
    let count = usize::from(metadata[0x1f4]);
    (count <= 6).require("enemy effect model count exceeds directory")?;
    let mut attached = BTreeMap::<u8, Vec<u16>>::new();
    let mut wings = BTreeSet::new();
    for row in enemy.attachments()? {
        if row[3] & 0x40 != 0 {
            (usize::from(row[0]) < count && row[3] == 0x70)
                .require("layered wing attachment source recipe changed")?;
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
                (motion < 80).require("attached effect motion exceeds directory")?;
                if let Some(name) = monsters::reference(package, 0x20 + usize::from(motion) * 4)? {
                    if !motions.iter().any(|(slot, _)| *slot == motion) {
                        motions.push((motion, name));
                    }
                }
            }
        }
        let model_owner = format!("{owner}/models/model-{slot}");
        let layered_wing = wings.contains(&(slot as u8));
        let writer = job.model(&model_owner);
        let (mut layers, mut native) = if layered_wing {
            // These source-declared additive wing layers have no outline or
            // character depth pass. Other effect models retain their existing
            // source-shell classification and rendering recipe.
            (outline.is_empty()
                && matches!(
                    body.to_ascii_lowercase().as_str(),
                    "bh00_obj003.tomdlb_d" | "bh22_obj004.tomdlb_d" | "ba03_obj001.tomdlb_d"
                ))
            .require("layered wing source body or outline changed")?;
            let (scene, native, _) = writer.part(body, "body", &motions)?;
            (vec![crate::battle_effect_media::layer(scene)], native)
        } else {
            let (preview, native) =
                writer.preview_with_outline([body, outline], &motions, |model, scene| {
                    Ok(!embedded_outline::present_with_clips(
                        model, job.output, scene,
                    )?)
                })?;
            (preview.parts, native)
        };
        normalize_model_color(job.output, &layers[0].scene, &mut native)?;
        if layered_wing {
            (outline.is_empty()
                    && native.materials.textures.len() == 1
                    && native.materials.records.iter().all(|material| {
                        matches!(material.textures.as_slice(), [slot] if slot.kind == 0 && slot.texture == 0)
                    })).require("layered wing source no longer has one body color atlas")?;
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
fn localize(
    job: Import<'_>,
    enemy: &monsters::Enemy<'_>,
    path: &str,
    definition: &Definition,
) -> Result<()> {
    let library = job.output;
    use std::ffi::CStr;
    let package = monsters::package(job.source.image(), enemy.id)?;
    let base = std::sync::OnceLock::new();
    for language in Language::ALL.into_iter().skip(1) {
        let translated = job.source.localized(language);
        if !translated.has_localized(package) {
            continue;
        }
        let bytes = translated.require(package)?;
        let Some(bank) = monsters::member(&bytes, 0x1cc)? else {
            continue;
        };
        let native = monsters::member(enemy.bytes, 0x1cc)?.context("missing base effect bank")?;
        let before = native::steam_pools(native)?[0];
        let after = native::steam_pools(bank)?[0];
        (before.len() == after.len())
            .require_with(|| format!("changed effect actor count in {package}"))?;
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
            (!new.is_empty() && !new.chars().any(char::is_control))
                .require_with(|| format!("invalid notice in {package}"))?;
            labels
                .insert(old, new.clone())
                .is_none_or(|prior| prior == new)
                .require_with(|| format!("ambiguous effect notice in {package}"))?;
        }
        if labels.is_empty() {
            continue;
        }
        let mut effects = definition.clone();
        for event in effects.programs.iter_mut().flatten() {
            if let EffectOperation::Notice { text } = &mut event.operation
                && let Some(label) = labels.get(text.as_str())
            {
                label.as_ref().clone_into(text);
            }
        }
        let english = crate::source::cached(&base, || Ok(serde_json::to_value(definition)?))?;
        crate::translations::publish_json(
            language,
            library,
            path,
            english,
            &serde_json::to_value(&effects)?,
        )?;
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
/// A focused effect refresh reads source rigs without needing a model cook.
pub(crate) fn cook_enemies(job: Import<'_>, selected: Option<&[u16]>) -> Result<()> {
    let atlases = Atlases::read(job)?;
    monsters::visit(job.source, selected, "effects", |enemy| {
        atlases.enemy(enemy, None).map(drop)
    })
}

impl Atlases<'_> {
    pub(crate) fn enemy(
        &self,
        enemy: &monsters::Enemy<'_>,
        prepared: Option<(
            &[String],
            &resonance_content::battle_model::document::enemy::Definition,
        )>,
    ) -> Result<Definition> {
        let source = self.job.source;
        let library = self.job.output;
        let mut definition = if let Some(bank) = monsters::member(enemy.bytes, 0x1cc)? {
            let from_source;
            let bones = if let Some((nodes, _)) = prepared {
                nodes
            } else {
                from_source = model::Rig::read(&source.require(enemy.body()?)?)?.joint_names();
                &from_source
            };
            decode(bank, bones, &[])?
        } else {
            Definition::default()
        };
        let owner = format!("battle/enemies/{}/effects", enemy.name);
        let textures = self.textures(&owner, &mut definition, AtlasBank::Enemy(enemy.bytes))?;
        let models = models(self.job, enemy, &owner)?;
        definition.art = Some(Artwork { textures, models });
        crate::battle_enemies::bind_carried_effects(
            self.job,
            enemy,
            prepared.map(|(_, art)| art),
            &mut definition,
        )?;
        bind_scene_opacity(&mut definition)?;
        if let Some(enemy) = monsters::known(enemy.id) {
            match enemy {
                MonsterId::LivingArmor => restore_boost(&mut definition)?,
                _ => crate::corrections::wings::enemy(
                    self.job.inputs(),
                    library,
                    enemy,
                    &mut definition,
                )?,
            }
        }
        let path = format!("{owner}/effects.jsonc");
        library.save(&path, &definition)?;
        localize(self.job, enemy, &path, &definition)?;
        Ok(definition)
    }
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

    scenarios! {
        setup {
            let actor = particle(14, 0x40000);
            // Retain the first birth and apply the edit stream to it at tick two.
            let mut commands = vec![(0, 0, 0, 0), (2, 253, 0, 400)];
        }
        retained_angle_addition_updates_later_birth_scratch_without_a_runtime_register {
            let mut edits = scalar_edits(&[(8, 0x68, -30., 0), (8, 0x7ffb, -30., 0)]);
            let copy = 400 + edits.len() as u32;
            edits.extend(scalar_edits(&[(7, 0x68, 0., 0x7ffb)]));
            commands.extend([(3, 0, 0, copy), (4, 254, 0, 0)]);
            let bank = compile(&actor, &edits, &commands)?;
        } => [
            delayed(&bank).angles_add => Some([0., 0., -30.]),
            spawn(&bank, 2).1.angles[2] => Some(ValueRange::fixed(-30.)),
        ];
        retained_angular_velocity_addition_keeps_its_axis_and_prior_assignment {
            let edits = scalar_edits(&[(7, 0x70, 2.5, 0), (8, 0x70, -2.5, 0)]);
            commands.push((3, 254, 0, 0));
            let bank = compile(&actor, &edits, &commands)?;
            let motion = delayed(&bank);
        } => [
            motion.angular_velocity => [None, Some(2.5), None],
            motion.angular_velocity_add => Some([0., -2.5, 0.]),
        ];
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
        assert_eq!(NativeBank::steam(&bank)?.actor_count(), 2);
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
            } => [NativeBank::steam(&bytes)?.actor_count() * 360 > usize::from(u16::MAX)];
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
        let native = NativeBank::steam(&bank)?;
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
