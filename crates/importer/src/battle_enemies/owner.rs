//! Bind and publish the actions, presentation and artwork of each enemy.
use super::*;
use crate::monsters;
use resonance_content::{
    AtlasChannel, Required,
    animation::{Skeleton, Transform, euler_rotation},
    battle_enemy::{
        EntryRow,
        document::{self as enemy, Entry, Rules},
        rules::Execution,
    },
    battle_model::{
        AttachedModel, AttachmentPlacement,
        document::{
            Model,
            enemy::{Definition as Artwork, Secondary},
        },
    },
    battle_profile::{ExpressionTexture, StandingCollider},
    model_preview::{self, ModelPreview},
};
use symphonia_constants::MonsterId;

#[path = "rig_names.rs"]
mod rig_names;
#[path = "stage.rs"]
mod stage;

/// Focused updates must recover names from the installed GLB. The full
/// converter still owns the same indexed names from the freshly built scene.
fn installed_preview(
    library: output::Inputs<'_>,
    key: &model_preview::Key,
) -> Result<ModelPreview> {
    let mut preview: ModelPreview = library.entry(key)?;
    preview.validate_definition()?;
    let scene = &mut preview.parts[0].scene;
    let body = library.bytes(&scene.mesh)?;
    scene.bone_names = Skeleton::from_glb(&body)?.names().cloned().collect();
    Ok(preview)
}

fn artwork(
    enemy: &Enemy<'_>,
    model: model_preview::Key,
    preview: &mut ModelPreview,
    nodes: &[String],
) -> Result<Artwork> {
    let metadata = enemy.metadata;
    let owner = format!("meshes/monsters/{}", enemy.name);
    let mut attachment_nodes = BTreeMap::new();
    for name in nodes {
        if let Some(slot) = attachment_slot(name) {
            (slot < 8).require("enemy carried anchor exceeds directory")?;
            declare!(attachment_nodes, slot => name.clone(), "duplicate enemy carried anchor");
        }
    }
    use crate::battle_effect_media::layered;
    let mut secondary_layers = Vec::new();
    let mut attachments = BTreeMap::<u8, Model>::new();
    for part in preview.parts.drain(2.min(preview.parts.len())..) {
        if part.scene.mesh.starts_with(&format!("{owner}/secondary/")) {
            secondary_layers.push(part);
            continue;
        }
        let node = part
            .attached_to
            .as_ref()
            .context("enemy carried layer has no anchor")?;
        let slot = *attachment_nodes
            .iter()
            .find(|(_, name)| *name == node)
            .context("enemy carried anchor has no slot")?
            .0;
        let model = attachments
            .entry(slot)
            .or_insert_with(|| layered(Vec::new()));
        if !model.layers.is_empty() {
            model.independent_layers.insert(part.scene.resource);
        }
        model.layers.push(part);
    }
    let secondary_body = (!secondary_layers.is_empty()).then(|| Secondary {
        model_slot: metadata[0xc0],
        motion_offset: metadata[0xc1].into(),
        model: layered(secondary_layers),
    });
    let mut attached_models = Vec::new();
    let model_scale = f32::from_bits(word(metadata, 0x84)?);
    for row in enemy.attachments()? {
        (matches!(row[3], 0 | 0x10 | 0x70 | 0x80) && row[0] < 6 && row[1] < 80)
            .require("unsupported attached-model controller")?;
        let vector = |at| read_array(|i| float(row, at + i * 4));
        let mut transform = Transform {
            translation: vector(4)?,
            rotation: euler_rotation(vector(16)?),
            scale: vector(28)?.map(|value| value * model_scale),
        };
        let placement = if row[3] & 0x80 != 0 {
            (byte(enemy.section(12)?, 8)? == 16)
                .require("unsupported independent attached model")?;
            transform.translation = [0.; 3];
            transform.rotation = euler_rotation([-90., 0., 0.]);
            AttachmentPlacement::Independent
        } else {
            AttachmentPlacement::Bone(row[2])
        };
        transform.validate()?;
        attached_models.push(AttachedModel {
            model_slot: row[0],
            motion_slot: (row[1] != 0).then_some(row[1]),
            placement,
            visible: row[2] != 0,
            additive: row[3] & 0x10 != 0,
            inherit_tint: row[3] & 0x20 == 0,
            wing_layers: row[3] & 0x40 != 0,
            transform,
        });
    }
    Ok(Artwork {
        preview: model,
        body: attachment_nodes,
        secondary_body,
        attached_models,
        attachments,
        body_variant: (metadata[0xf3] != 0).then_some(AtlasChannel {
            texture: usize::from(metadata[0xf2]),
            frames: metadata[0xf3],
        }),
        uv_animation: Default::default(),
        weapon_variants: Default::default(),
        trails: Default::default(),
    })
}

/// A focused update merges staged documents into the enemy's collection.
/// Retire only generated actions that vanished or became references to spells.
fn retired_actions(
    inputs: output::Inputs<'_>,
    stage: &Path,
    id: u16,
    retired: &mut Vec<String>,
) -> Result<()> {
    let path = monsters::enemy_key(id)?.entry_path();
    let Some(previous) = inputs.optional_json::<Entry>(&path)? else {
        return Ok(());
    };
    let name = monsters::symbol(id);
    for (index, row) in previous.rules.actions.rows.into_iter().enumerate() {
        let Some(Execution::Action(key)) = row.execution else {
            continue;
        };
        let path = key.entry_path();
        if key != action_key(&name, index)? || stage.join(&path).try_exists()? {
            continue;
        }
        // An authored replacement may still use the generated key.
        let old: action::Definition = inputs.load(&path)?;
        if old.enemy().is_some() {
            retired.push(path);
        }
    }
    Ok(())
}

/// Full imports build, bind and publish one enemy at a time. Only focused
/// updates consult a prior library for models, effects and retired actions.
pub(crate) fn cook(
    job: Import<'_>,
    selected: Option<&[u16]>,
    audio: &crate::battle_audio::Audio<'_>,
) -> Result<Vec<String>> {
    let source = job.source;
    let library = job.output;
    let previous = job.previous();
    let image = source.image();
    presentation::verify(image)?;
    let inputs = job.inputs();
    let atlases = previous
        .is_none()
        .then(|| crate::battle_effects::Atlases::read(job))
        .transpose()?;
    let package = source.battle()?;
    let mut bindings = ActionBindings {
        job,
        banks: Default::default(),
        martial: source.martial()?,
        artes: source.artes()?,
        audio,
    };
    let durations = package.data(12, "missing enemy presentation durations")?;
    let durations = battle_voices::Durations::read(image, durations)?;
    // Enemy profiles share the first ten voice roles with the party.
    let voice_roles = battle_voices::selectors(image)?;
    let enemy_roles = &voice_roles[..10];
    let defeat_role = battle_voices::requested_role(image, enemy_roles, 0x401049)?;
    if selected.is_none() {
        library.save(
            resonance_content::battle_rules::ENEMY_AI,
            &rules::engagement(image)?,
        )?;
    }
    let defaults = crate::recoil::strategy_defaults(image)?;
    let guard_recovery = crate::recoil::guard_recovery(image)?;
    let mut retired = Vec::new();
    let mut prepared = 0;
    let mut pending_presentation = Vec::new();
    let palette = crate::battle_trails::Palette::read(&inputs)?;
    let mut carried_counts = [0usize; 3];
    monsters::visit(source, selected, "owners", |enemy| {
        let id = enemy.id;
        let name = &enemy.name;
        let model = monsters::preview_key(id)?;
        let metadata = enemy.metadata;
        let mut preview = match previous {
            Some(inputs) => installed_preview(inputs, &model)?,
            None => enemy.model(job).context("enemy model")?,
        };
        let nodes = std::mem::take(&mut preview.parts[0].scene.bone_names);
        let mut artwork = artwork(enemy, model, &mut preview, &nodes)?;
        super::carried::bind(job, enemy, &mut artwork)?;
        let effects = atlases
            .as_ref()
            .map(|atlases| atlases.enemy(enemy, Some((&nodes, &artwork))))
            .transpose()
            .context("enemy effects")?;
        let mut profile = battle_profiles::enemy(metadata, &nodes, enemy_roles)?;
        battle_profiles::bind_marker_radii(image, id, &nodes, &mut profile)?;
        // Duelist and Harpy retain older palette indices. Only replace a
        // blinking face pair, as other channels can target a separate layer.
        if let [eyes, mouth] = profile.expressions.as_mut_slice()
            && eyes.blink.is_some()
        {
            let body = enemy.body()?;
            if let Some([eye_slot, mouth_slot]) = crate::model::face_textures(source, body)? {
                eyes.texture = ExpressionTexture::Slot(eye_slot);
                mouth.texture = ExpressionTexture::Slot(mouth_slot);
            }
        }
        let callbacks = rules::callbacks(image, enemy)?;
        let rules::Decoded {
            mut actions,
            weapon_visibility,
        } = rules::decode(enemy, &mut bindings, callbacks, &preview, effects)?;
        rig_names::bind(&mut actions.policy, &nodes)?;
        let strategy = enemy
            .section(6)?
            .get(..3)
            .context("truncated enemy strategy")?;
        let entry_row = match strategy[2] {
            0 => EntryRow::Random,
            1 => EntryRow::Front,
            2 => EntryRow::Middle,
            3 => EntryRow::Back,
            other => bail!("enemy entry strategy {other} is not decoded"),
        };
        let position = if strategy[2] == 0 {
            defaults[19]
        } else {
            strategy[2]
        };
        let null_motions = enemy
            .motion_table()?
            .iter()
            .enumerate()
            .filter_map(|(slot, offset)| (*offset == [0; 4]).then_some(slot as u16))
            .collect();
        let (presentation, deferred) = presentation::read_package(
            image,
            enemy,
            durations,
            defeat_role,
            &mut profile,
            callbacks,
        )?;
        carried_counts[0] += artwork.trails.len();
        carried_counts[1] += artwork.uv_animation.len();
        carried_counts[2] += artwork.weapon_variants.len();
        let alternates = artwork.weapon_variants.values_mut().filter_map(|variant| {
            carried_counts[0] += usize::from(variant.trail.is_some());
            carried_counts[1] += usize::from(variant.animation.is_some());
            variant.trail.as_mut()
        });
        palette.assign(artwork.trails.values_mut().chain(alternates));
        // These existing source controllers still need media/choreography
        // owners. Keep the omissions visible while the importer is a WIP.
        if deferred {
            pending_presentation.push(id);
        }
        let bank = enemy::EffectsKey::new(format!("battle/enemies/{name}/effects"))?;
        let presentation = presentation
            .map(|value| {
                value.try_map(
                    |id| crate::characters::source_key(u32::from(id)),
                    bindings.audio,
                    |program| {
                        Ok(enemy::Effect {
                            bank: bank.clone(),
                            program,
                        })
                    },
                    Ok,
                    Ok,
                )
            })
            .transpose()?;

        let monster = monsters::known(id);
        // Resonance's fixed envelope for model-less actors and framing.
        // The posed MO and DM markers above supply native collision shapes.
        let (radius, height) = match monster {
            Some(MonsterId::SewerRat34) => (35., 70.),
            Some(MonsterId::PumpkinTree) => (65., 190.),
            _ => (35., 160.),
        };
        let rules = Rules {
            variant_changes: if callbacks.init == 0x401400 {
                stage::changes(image, &nodes)?
            } else {
                Vec::new()
            },
            periodic_spell: (callbacks.update == 0x401610)
                .then(|| stage::periodic_spell(image, &bindings.artes.spells))
                .transpose()?,
            body_collider: StandingCollider { radius, height },
            null_motions,
            profile: profile.try_map(bindings.audio)?,
            weapon_visibility,
            actions,
            target_strategy: Some(crate::battle_party_rules::target_policy(
                image,
                strategy[0],
            )?),
            entry_row,
            guard_recovery_bonus: guard_recovery.bonus(position),
            presentation,
        };
        let entry = Entry {
            monster: monsters::key(id)?,
            rules,
            artwork: Some(artwork),
            effects: Some(bank),
        };
        library.publish(&monsters::enemy_key(id)?, &entry)?;
        if previous.is_some() {
            retired_actions(inputs, library, id, &mut retired)?;
        }
        prepared += 1;
        Ok(())
    })?;
    eprintln!("  Enemy owners: {prepared}");
    eprintln!("  Pending enemy entrance choreography: {pending_presentation:?}");
    eprintln!(
        "  Enemy carried artwork: {} trails, {} UV/effect controllers, {} alternate weapons",
        carried_counts[0], carried_counts[1], carried_counts[2]
    );
    Ok(retired)
}
