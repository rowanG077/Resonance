//! Bind and publish the actions, presentation and artwork of each enemy.
use super::*;
use crate::{monsters, package::Package, source::Source};
use resonance_content::{
    AtlasChannel, action,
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
use resonance_importer::{authoring, output};
use symphonia_constants::MonsterId;

#[path = "rig_names.rs"]
mod rig_names;
#[path = "stage.rs"]
mod stage;

fn body_nodes(library: &Path, preview: &ModelPreview) -> Result<Vec<String>> {
    preview.validate_definition()?;
    let body = authoring::read_document(library, &preview.parts[0].scene.mesh)?;
    Ok(Skeleton::from_glb(&body)?
        .bones
        .into_iter()
        .map(|bone| bone.name)
        .collect())
}

fn artwork(
    bytes: &[u8],
    name: &str,
    model: model_preview::Key,
    preview: ModelPreview,
    nodes: &[String],
) -> Result<Artwork> {
    let metadata = monsters::metadata(bytes)?;
    let owner = format!("meshes/monsters/{name}");
    let mut attachment_nodes = BTreeMap::new();
    for name in nodes {
        if let Some(slot) = attachment_slot(name) {
            ensure!(slot < 8, "enemy carried anchor exceeds directory");
            ensure!(
                attachment_nodes.insert(slot, name.clone()).is_none(),
                "duplicate enemy carried anchor"
            );
        }
    }
    let mut secondary_layers = Vec::new();
    let mut attachments = BTreeMap::<u8, Model>::new();
    for part in preview.parts.into_iter().skip(2) {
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
        let model = attachments.entry(slot).or_insert_with(|| Model {
            layers: Vec::new(),
            attachment_nodes: Default::default(),
            independent_layers: Default::default(),
        });
        if !model.layers.is_empty() {
            model.independent_layers.insert(part.scene.resource);
        }
        model.layers.push(part);
    }
    let secondary_body = if secondary_layers.is_empty() {
        None
    } else {
        Some(Secondary {
            model_slot: metadata[0xc0],
            motion_offset: u16::from(metadata[0xc1]),
            model: Model {
                layers: secondary_layers,
                attachment_nodes: Default::default(),
                independent_layers: Default::default(),
            },
        })
    };
    let mut attached_models = Vec::new();
    let model_scale = f32::from_bits(pe::word(metadata, 0x84)?);
    if metadata[0x1f2] != 0 {
        let rows =
            crate::preview_model::member(bytes, 0x1d8)?.context("missing attached-model table")?;
        for row in rows
            .get(..usize::from(metadata[0x1f2]) * 40)
            .context("truncated attached-model table")?
            .chunks_exact(40)
        {
            ensure!(
                matches!(row[3], 0 | 0x10 | 0x70 | 0x80) && row[0] < 6 && row[1] < 80,
                "unsupported attached-model controller"
            );
            let vector = |at| -> Result<[f32; 3]> {
                Ok([
                    f32::from_bits(pe::word(row, at)?),
                    f32::from_bits(pe::word(row, at + 4)?),
                    f32::from_bits(pe::word(row, at + 8)?),
                ])
            };
            let mut transform = Transform {
                translation: vector(4)?,
                rotation: euler_rotation(vector(16)?),
                scale: vector(28)?.map(|value| value * model_scale),
            };
            let placement = if row[3] & 0x80 != 0 {
                ensure!(
                    section(bytes, 12)?[8] == 16,
                    "unsupported independent attached model"
                );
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
    }
    Ok(Artwork {
        model,
        attachment_nodes,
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

fn action_key(owner: &str, index: usize) -> Result<action::Key> {
    action::Key::new(format!("battle/artes/enemies/{owner}/action-{}", index + 1))
}

/// Spells follow the named arte. All other rows own an editable track.
fn publish_actions(
    library: &Path,
    id: u16,
    actions: EnemyActions<rules::Execution>,
    spell_actions: &BTreeMap<u16, arte::document::Key>,
    mut audio: impl FnMut(Sound) -> Result<resonance_content::sound::Key>,
) -> Result<EnemyActions<Execution, resonance_content::sound::Key, enemy::Key>> {
    let name = monsters::symbol(id);
    let mut rows = Vec::new();
    for (index, row) in actions.rows.into_iter().enumerate() {
        rows.push(row.try_map(
            |execution| {
                let track = match execution {
                    rules::Execution::Spell(magic) => {
                        let spell = spell_actions
                            .get(&magic)
                            .cloned()
                            .with_context(|| format!("enemy {name} spell {magic} has no arte"))?;
                        return Ok(Execution::Spell { spell });
                    }
                    rules::Execution::Track(track) => track,
                };
                let key = action_key(&name, index)?;
                output::resource(
                    library,
                    &key,
                    &action::Definition {
                        motions: BTreeMap::new(),
                        execution: action::Execution::Enemy { track },
                    },
                )?;
                Ok(Execution::Action(key))
            },
            &mut audio,
            monsters::enemy_key,
        )?);
    }

    Ok(EnemyActions {
        rows,
        policy: actions.policy,
    })
}

/// A focused update installs individual files from staging. Retire only this
/// owner's generated actions that disappeared or became references to spells.
fn retired_actions(inputs: &Path, stage: &Path, id: u16, retired: &mut Vec<String>) -> Result<()> {
    let path = monsters::enemy_key(id)?.entry_path();
    let Some(previous) = authoring::optional_json::<Entry>(inputs, &path)? else {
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
        let old: action::Definition = authoring::read_json(inputs, &path)?;
        if old.enemy().is_some() {
            retired.push(path);
        }
    }
    Ok(())
}

/// `selected` is only for focused repairs; the full cook always visits all owners.
pub(crate) fn cook(
    source: &Source,
    inputs: &Path,
    library: &Path,
    selected: Option<&[u16]>,
) -> Result<Vec<String>> {
    let image = source.executable.as_ref();
    presentation::verify(image)?;
    let count = monsters::count(image)?;
    ensure!(
        selected.is_none_or(|ids| ids.iter().all(|&id| usize::from(id) < count)),
        "enemy selection exceeds catalogue"
    );
    let usual = source.require("btlusual.pac")?;
    let package = Package::parse(&usual)?;
    let common = Package::parse(package.member(8)?.context("missing common enemy actions")?)?;
    let artes = Artes {
        martial: crate::battle_martial::read(source)?,
        keys: primary_artes(image)?,
    };
    let durations = package
        .member(12)?
        .context("missing enemy presentation durations")?;
    let durations = battle_voices::Durations::read(image, durations)?;
    // Enemy profiles share the first ten voice roles with the party.
    let voice_roles = battle_voices::selectors(image)?;
    let enemy_roles = &voice_roles[..10];
    let defeat_role = battle_voices::requested_role(image, enemy_roles, 0x401049)?;
    if selected.is_none() {
        crate::output::json(
            &library.join(resonance_content::battle_rules::ENEMY_AI),
            &rules::engagement(image)?,
        )?;
    }
    let defaults = crate::recoil::strategy_defaults(image)?;
    let guard_recovery = crate::recoil::guard_recovery(image)?;
    let spells = crate::techniques::spell_actions(image)?;
    let mut audio = resonance_importer::battle_audio::sound_keys(inputs)?;
    let mut retired = Vec::new();
    let mut failures = Vec::new();
    let mut prepared = 0;
    let mut pending_presentation = Vec::new();
    let palette = resonance_importer::battle_trails::Palette::read(inputs)?;
    let mut carried_counts = [0usize; 3];
    for id in 0..count as u16 {
        if selected.is_some_and(|ids| !ids.contains(&id)) {
            continue;
        }
        let result = (|| -> Result<()> {
            let bytes = source.require(monsters::package(image, id)?)?;
            let name = monsters::symbol(id);
            let model = monsters::preview_key(id)?;
            let preview: ModelPreview = authoring::read_json(inputs, &model.entry_path())?;
            let metadata = monsters::metadata(&bytes)?;
            let nodes = body_nodes(inputs, &preview)?;
            let mut profile = battle_profiles::enemy(metadata, &nodes, enemy_roles)?;
            battle_profiles::bind_marker_radii(image, id, &nodes, &mut profile)?;
            // Duelist and Harpy retain older palette indices. Only replace a
            // blinking face pair, as other channels can target a separate layer.
            if let [eyes, mouth] = profile.expressions.as_mut_slice()
                && eyes.blink.is_some()
            {
                let body =
                    crate::preview_model::reference(&bytes, 0x18)?.context("enemy has no body")?;
                if let Some([eye_slot, mouth_slot]) = crate::model::face_textures(source, &body)? {
                    eyes.texture = ExpressionTexture::Slot(eye_slot);
                    mouth.texture = ExpressionTexture::Slot(mouth_slot);
                }
            }
            let callbacks = rules::callbacks(image, &bytes)?;
            let rules::Decoded {
                mut actions,
                weapon_visibility,
            } = rules::decode(&bytes, &common, inputs, id, source, &artes, callbacks)?;
            rig_names::bind(&mut actions.policy, &nodes)?;
            let strategy = section(&bytes, 6)?
                .get(..3)
                .context("truncated enemy strategy")?;
            let entry_row = match strategy[2] {
                0 => EntryRow::Random,
                1 => EntryRow::Front,
                2 => EntryRow::Middle,
                3 => EntryRow::Back,
                other => anyhow::bail!("enemy entry strategy {other} is not decoded"),
            };
            let position = if strategy[2] == 0 {
                defaults[19]
            } else {
                strategy[2]
            };
            let count = pe::word(&bytes, 0x14)?.max(31) as usize;
            ensure!(count <= 80, "enemy motion count exceeds directory");
            let null_motions = bytes[0x20..0x20 + count * 4]
                .chunks_exact(4)
                .enumerate()
                .filter_map(|(slot, offset)| (offset == [0; 4]).then_some(slot as u16))
                .collect();
            let (presentation, deferred) = presentation::read_package(
                image,
                &bytes,
                durations,
                defeat_role,
                &mut profile,
                callbacks,
            )?;
            let mut artwork = artwork(&bytes, &name, model, preview, &nodes)?;
            super::carried::bind(source, inputs, library, &bytes, id, &mut artwork)?;
            palette.assign(
                artwork.trails.values_mut().chain(
                    artwork
                        .weapon_variants
                        .values_mut()
                        .filter_map(|variant| variant.trail.as_mut()),
                ),
            );
            carried_counts[0] += artwork.trails.len()
                + artwork
                    .weapon_variants
                    .values()
                    .filter(|variant| variant.trail.is_some())
                    .count();
            carried_counts[1] += artwork.uv_animation.len()
                + artwork
                    .weapon_variants
                    .values()
                    .filter(|variant| variant.animation.is_some())
                    .count();
            carried_counts[2] += artwork.weapon_variants.len();
            // These existing source controllers still need media/choreography
            // owners. Keep the omissions visible while the importer is a WIP.
            if deferred {
                pending_presentation.push(id);
            }
            let bank = enemy::EffectsKey::new(format!("battle/enemies/{name}/effects"))?;
            let presentation = presentation
                .map(|value| {
                    value.try_map(
                        &mut |id| resonance_importer::characters::source_key(u32::from(id)),
                        &mut audio,
                        &mut |program| {
                            Ok(enemy::Effect {
                                bank: bank.clone(),
                                program,
                            })
                        },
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
                    .then(|| stage::periodic_spell(image, &spells))
                    .transpose()?,
                body_collider: StandingCollider { radius, height },
                null_motions,
                profile: profile.try_map(&mut audio)?,
                weapon_visibility,
                actions: publish_actions(library, id, actions, &spells, &audio)?,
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
            output::resource(library, &monsters::enemy_key(id)?, &entry)?;
            if inputs != library {
                retired_actions(inputs, library, id, &mut retired)?;
            }
            prepared += 1;
            Ok(())
        })();
        if let Err(error) = result {
            eprintln!("  Enemy {id} owner: {error:#}");
            failures.push(id);
        }
    }
    eprintln!("  Enemy owners: {prepared}");
    eprintln!("  Pending enemy entrance choreography: {pending_presentation:?}");
    eprintln!(
        "  Enemy carried artwork: {} trails, {} UV/effect controllers, {} alternate weapons",
        carried_counts[0], carried_counts[1], carried_counts[2]
    );
    ensure!(
        failures.is_empty(),
        "enemy owners remain unconverted: {failures:?}"
    );
    Ok(retired)
}
