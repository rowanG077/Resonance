//! Session-owned equipment assets and their explicit content preparation.
use crate::{
    field_view::{Failures, Part},
    loading::{Resident, Task},
};
use anyhow::{Context as ContextExt, Result, ensure};
use bevy::prelude::*;
use resonance_content::{
    ScenePart,
    battle_model::{AttachmentAnimation, AttachmentTextureAnimation},
    items::Key as ItemKey,
    model_preview::PreviewPart,
    prepared::Files,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{Arc, atomic::Ordering},
    time::Instant,
};
use symphonia_constants::EquipmentClass;
use symphonia_constants::EquipmentSlot;
use symphonia_constants::ItemCategory;

#[derive(Resource, Default)]
pub(crate) struct EquipmentCache {
    pub(super) equipment: BTreeMap<ItemKey, Equipment>,
    pub(super) props: super::props::Bindings,
    pending: Option<(ItemKey, Task<Captured>)>,
}

impl EquipmentCache {
    pub(super) fn assets_ready(&self, world: &resonance_events::GameWorld) -> bool {
        equipped(world).all(|item| self.equipment.get(&item).is_some_and(|model| model.ready))
    }
}

pub(super) fn equipped(world: &resonance_events::GameWorld) -> impl Iterator<Item = ItemKey> + '_ {
    world.party.iter().flat_map(|party| {
        party
            .members
            .iter()
            .flat_map(|member| {
                member.equipment[EquipmentSlot::Weapon.index()]
                    .iter()
                    .chain(member.equipment[EquipmentSlot::Arm.index()].iter())
            })
            .cloned()
    })
}

pub(super) struct Equipment {
    pub(super) shield: bool,
    pub(super) layers: Vec<Layer>,
    pub(super) ready: bool,
    pub(super) started: Instant,
    pub(super) _loads: crate::loading::LoadTasks,
}

#[cfg(test)]
impl Equipment {
    pub(super) fn ready(layers: Vec<Layer>) -> Self {
        Self {
            shield: false,
            layers,
            ready: true,
            started: Instant::now(),
            _loads: Default::default(),
        }
    }
}

pub(super) struct Layer {
    pub(super) part: u8,
    pub(super) rig_layer: usize,
    pub(super) clip: Option<usize>,
    pub(super) additive: bool,
    pub(super) uv_offsets: Vec<[f32; 4]>,
    pub(super) animation: Option<AttachmentTextureAnimation>,
    pub(super) art: Part,
}

pub(super) struct Captured {
    pub(super) shield: bool,
    pub(super) layers: Vec<CapturedLayer>,
    files: Files,
}

pub(super) struct CapturedLayer {
    part: u8,
    pub(super) rig_layer: usize,
    pub(super) preview: PreviewPart,
    clip: Option<usize>,
    pub(super) animation: Option<AttachmentTextureAnimation>,
}

impl CapturedLayer {
    pub(super) fn load(self, server: &AssetServer, loads: &crate::loading::LoadTasks) -> Layer {
        Layer {
            part: self.part,
            rig_layer: self.rig_layer,
            art: Part::load(self.preview.scene, server, loads),
            clip: self.clip,
            additive: self.preview.additive,
            uv_offsets: self.preview.uv_offsets,
            animation: self.animation,
        }
    }
}

pub(super) fn capture(
    library: &resonance_content::library::Library,
    item: &ItemKey,
    diagnostics: &resonance_content::diagnostics::Diagnostics,
    cancelled: &impl Fn() -> bool,
) -> Result<Captured> {
    ensure!(!cancelled(), "field equipment preparation cancelled");
    let mut snapshot = library.snapshot();
    let definition = snapshot.capture_resource(item)?;
    let shield = definition.category.equipment_kind() == Some(EquipmentClass::Arm);
    let kendama = definition.category == ItemCategory::Kendama;
    let mut layers = Vec::new();
    if let Some(model) = definition.model {
        let weapon = resonance_content::battle_model::document::capture_equipment(
            &mut snapshot,
            &model,
            diagnostics,
            cancelled,
        )?;
        ensure!(
            !weapon.parts.is_empty(),
            "field equipment {item} has no model parts"
        );
        for (slot, model) in weapon.parts {
            let controls = weapon.uv_animation.get(&slot);
            let primary = layers.len();
            for mut preview in model.layers {
                // Kendamas carry combat-linked motion banks rather than an
                // autoplay selection. Field scenes use their authored idle.
                if kendama
                    && preview.animation.is_none()
                    && preview
                        .scene
                        .clips
                        .iter()
                        .any(|clip| clip.resource_slot == 60)
                {
                    preview.animation = Some(60);
                }
                let clip = preview.selected_clip()?.map(|(index, _)| index);
                let independent = model.layer_skeletons.contains_key(&preview.scene.resource);
                let animation = layer_texture_animation(&preview.scene, independent, controls)?;
                layers.push(CapturedLayer {
                    part: slot,
                    rig_layer: if independent { layers.len() } else { primary },
                    preview,
                    clip,
                    animation,
                });
            }
        }
    }
    Ok(Captured {
        shield,
        layers,
        files: Files::from_snapshot(snapshot, cancelled, diagnostics.clone())?.without_library(),
    })
}

fn layer_texture_animation(
    scene: &ScenePart,
    independent: bool,
    controls: Option<&AttachmentAnimation>,
) -> Result<Option<AttachmentTextureAnimation>> {
    let animation = controls
        .and_then(|controls| controls.texture_for_layer(scene, independent))
        .cloned();
    if let Some(animation) = &animation {
        validate_texture_animation(animation, scene.textures.len())?;
    }
    Ok(animation)
}

fn validate_texture_animation(
    animation: &AttachmentTextureAnimation,
    textures: usize,
) -> Result<()> {
    let texture = match animation {
        AttachmentTextureAnimation::Scroll {
            texture,
            step_milli_uv,
            offset_milli_uv,
        } => {
            ensure!(
                step_milli_uv
                    .iter()
                    .all(|step| (-1000..=1000).contains(step))
                    && offset_milli_uv
                        .iter()
                        .all(|offset| (-999..=999).contains(offset)),
                "invalid field weapon texture scroll"
            );
            *texture
        }
        AttachmentTextureAnimation::Atlas {
            texture,
            rows,
            frames,
            ..
        } => {
            ensure!(
                *rows > 0 && frames.iter().all(|frame| frame < rows),
                "invalid field weapon texture atlas"
            );
            *texture
        }
    };
    ensure!(
        usize::from(texture) < textures,
        "field weapon texture animation binding is missing"
    );
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn prepare(
    mut cache: ResMut<EquipmentCache>,
    art: Option<Res<crate::field_view::Art>>,
    live: Option<Res<crate::new_game::Session>>,
    checkpoint: Option<Res<crate::field_view::Session>>,
    resident: Res<Resident>,
    mut assets: crate::model_asset::ModelAssets,
    mut failures: Failures,
) {
    if resident.battle.load(Ordering::Acquire) {
        return;
    }
    let result = (|| -> Result<()> {
        if let Some((item, task)) = &cache.pending
            && let Some(result) = task.poll()?
        {
            let item = item.clone();
            cache.pending = None;
            let captured = result.with_context(|| format!("field equipment {item}"))?;
            let loads = resident.scope(Arc::new(captured.files));
            let layers = captured
                .layers
                .into_iter()
                .map(|layer| layer.load(&assets.server, &loads))
                .collect();
            cache.equipment.insert(
                item,
                Equipment {
                    shield: captured.shield,
                    layers,
                    ready: false,
                    started: Instant::now(),
                    _loads: loads,
                },
            );
        }
        for (item, equipment) in &mut cache.equipment {
            if equipment.ready {
                continue;
            }
            let resolved = equipment.layers.iter_mut().try_fold(true, |ready, layer| {
                Ok::<_, anyhow::Error>(layer.art.resolve(&mut assets)? && ready)
            });
            match resolved {
                Ok(ready) if ready || equipment.started.elapsed().as_secs() < 30 => {
                    equipment.ready = ready
                }
                Ok(_) => anyhow::bail!("equipment {item} load timed out"),
                Err(error) => return Err(error.context(format!("field equipment {item}"))),
            }
        }
        let field = if let Some(checkpoint) = &checkpoint {
            &checkpoint.0
        } else if let Some(session) = live.as_ref().filter(|s| s.is_field()) {
            session.field()
        } else {
            return Ok(());
        };
        let world = &field.events.world;
        if world.party.is_none() {
            return Ok(());
        }
        if let Some(art) = art {
            cache
                .props
                .refresh(&art.model_revision, field.events.resources());
        }
        // Prepare the whole roster before presentation, including characters
        // that the next cutscene has not created yet.
        let wanted: BTreeSet<_> = equipped(world).collect();
        if cache.pending.is_some() {
            return Ok(());
        }
        let Some(item) = wanted
            .iter()
            .find(|item| !cache.equipment.contains_key(*item))
            .cloned()
        else {
            return Ok(());
        };
        let files = resident.files.read().unwrap().clone();
        let Some(library) = files.as_ref().and_then(|files| files.library()).cloned() else {
            return Ok(());
        };
        let diagnostics = resident.diagnostics.clone();
        cache.pending = Some((
            item.clone(),
            Task::spawn(format!("weapon item {item:?}"), move |stop| {
                capture(&library, &item, &diagnostics, &|| {
                    stop.load(Ordering::Acquire)
                })
            })?,
        ));
        Ok(())
    })();
    if let Err(error) = result {
        failures.fatal("field weapons", error);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::asset::io::{AssetReader, Reader};
    use std::path::Path;

    #[test]
    fn cached_equipment_bytes_remain_scoped_after_field_residency_changes() -> Result<()> {
        let resident = Resident::default();
        let first = Arc::new(Files::default());
        *resident.files.write().unwrap() = Some(first.clone());
        let bytes: Arc<[u8]> = Arc::from([1, 2, 3]);
        let payload = Arc::downgrade(&bytes);
        let mut files = Files::default();
        files.insert("weapon.glb".into(), bytes);
        let files = Arc::new(files);
        let captured = Arc::downgrade(&files);
        let equipment = Equipment {
            shield: false,
            layers: Vec::new(),
            ready: true,
            started: Instant::now(),
            _loads: resident.scope(files),
        };
        let read = || -> Result<Vec<u8>> {
            let mut reader =
                bevy::tasks::block_on(AssetReader::read(&resident, Path::new("weapon.glb")))?;
            let mut bytes = Vec::new();
            bevy::tasks::block_on(reader.read_to_end(&mut bytes))?;
            Ok(bytes)
        };
        assert_eq!(read()?, [1, 2, 3]);
        assert!(Arc::ptr_eq(
            &first,
            resident.files.read().unwrap().as_ref().unwrap()
        ));
        let second = Arc::new(Files::default());
        *resident.files.write().unwrap() = Some(second.clone());
        assert!(!Arc::ptr_eq(&first, &second));
        assert_eq!(read()?, [1, 2, 3]);
        assert!(Arc::ptr_eq(
            &payload.upgrade().context("equipment payload retired")?,
            &captured
                .upgrade()
                .context("equipment inputs retired")?
                .read("weapon.glb")?
        ));
        assert!(!second.contains_key("weapon.glb"));
        assert!(Arc::ptr_eq(
            &second,
            resident.files.read().unwrap().as_ref().unwrap()
        ));
        // Loader tickets retain their captured generation even after the item retires.
        let ticket = equipment._loads.ticket();
        drop(equipment);
        assert!(captured.upgrade().is_some());
        assert_eq!(read()?, [1, 2, 3]);
        drop(ticket);
        assert!(captured.upgrade().is_none());
        assert!(payload.upgrade().is_none());
        Ok(())
    }
}
