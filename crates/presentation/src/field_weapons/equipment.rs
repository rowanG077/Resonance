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
    prepared::Files,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{Arc, atomic::Ordering},
    time::Instant,
};
use symphonia_constants::{EquipmentClass, EquipmentSlot, ItemCategory};

#[derive(Resource, Default)]
pub(crate) struct EquipmentCache {
    pub(super) equipment: BTreeMap<ItemKey, Equipment>,
    pub(super) props: super::props::Bindings,
    pending: Option<(ItemKey, Task<Captured>)>,
}

impl EquipmentCache {
    pub(super) fn loaded(&self, item: &ItemKey) -> Option<&Equipment> {
        self.equipment
            .get(item)
            .filter(|m| m.loading_since.is_none())
    }
    pub(super) fn assets_ready(&self, world: &resonance_events::GameWorld) -> bool {
        equipped(world).all(|item| self.loaded(item).is_some())
    }
}

pub(super) fn equipped(world: &resonance_events::GameWorld) -> impl Iterator<Item = &ItemKey> {
    world
        .party
        .iter()
        .flat_map(|party| party.members.iter())
        .flat_map(|member| {
            [EquipmentSlot::Weapon, EquipmentSlot::Arm]
                .into_iter()
                .filter_map(|slot| member.equipment[slot.index()].as_ref())
        })
}

#[derive(Default)]
pub(super) struct Equipment {
    pub(super) shield: bool,
    pub(super) layers: Vec<Layer>,
    loading_since: Option<Instant>,
    _loads: crate::loading::LoadTasks,
}

/// Keep part indices, rig links, clip and texture bindings across the CPU
/// capture and renderer load. Only the scene changes representation.
pub(super) struct Layer<A = Part> {
    pub(super) part: u8,
    pub(super) rig_layer: usize,
    pub(super) clip: Option<usize>,
    pub(super) additive: bool,
    pub(super) uv_offsets: Vec<[f32; 4]>,
    pub(super) animation: Option<AttachmentTextureAnimation>,
    pub(super) art: A,
}

pub(super) struct Captured {
    pub(super) shield: bool,
    pub(super) layers: Vec<Layer<ScenePart>>,
    files: Files,
}

impl Layer<ScenePart> {
    pub(super) fn load(self, server: &AssetServer, loads: &crate::loading::LoadTasks) -> Layer {
        Layer {
            part: self.part,
            rig_layer: self.rig_layer,
            clip: self.clip,
            additive: self.additive,
            uv_offsets: self.uv_offsets,
            animation: self.animation,
            art: Part::load(self.art, server, loads),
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
                let animation = AttachmentAnimation::bind(controls, &preview.scene, independent)
                    .context("field weapon")?;
                layers.push(Layer {
                    part: slot,
                    rig_layer: if independent { layers.len() } else { primary },
                    additive: preview.additive,
                    uv_offsets: preview.uv_offsets,
                    art: preview.scene,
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

#[allow(clippy::too_many_arguments)]
pub(crate) fn prepare(
    mut cache: ResMut<EquipmentCache>,
    art: Option<Res<crate::field_view::Art>>,
    live: Option<Res<crate::new_game::Session>>,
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
                    loading_since: Some(Instant::now()),
                    _loads: loads,
                },
            );
        }
        for (item, equipment) in &mut cache.equipment {
            let Some(started) = equipment.loading_since else {
                continue;
            };
            let mut ready = true;
            for layer in &mut equipment.layers {
                ready &= layer
                    .art
                    .resolve(&mut assets)
                    .with_context(|| format!("field equipment {item}"))?;
            }
            if ready {
                equipment.loading_since = None;
            } else {
                ensure!(
                    started.elapsed().as_secs() < 30,
                    "equipment {item} load timed out"
                );
            }
        }
        let Some(session) = live.as_ref().filter(|s| s.is_field()) else {
            return Ok(());
        };
        let field = session.field();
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
        if cache.pending.is_some() {
            return Ok(());
        }
        let wanted: BTreeSet<_> = equipped(world).collect();
        let Some(item) = wanted
            .into_iter()
            .find(|item| !cache.equipment.contains_key(*item))
            .cloned()
        else {
            return Ok(());
        };
        let files = resident.files.get();
        let Some(library) = files.as_ref().and_then(|files| files.library()).cloned() else {
            return Ok(());
        };
        let diagnostics = resident.diagnostics.clone();
        cache.pending = Some((
            item.clone(),
            Task::spawn(format!("weapon item {item:?}"), move |stop| {
                capture(&library, &item, &diagnostics, &stop)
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
        resident.files.install(first.clone());
        let bytes: Arc<[u8]> = Arc::from([1, 2, 3]);
        let payload = Arc::downgrade(&bytes);
        let mut files = Files::default();
        files.insert("weapon.glb".into(), bytes);
        let files = Arc::new(files);
        let captured = Arc::downgrade(&files);
        let equipment = Equipment {
            _loads: resident.scope(files),
            ..Default::default()
        };
        let read = || -> Result<Vec<u8>> {
            let mut reader =
                bevy::tasks::block_on(AssetReader::read(&resident, Path::new("weapon.glb")))?;
            let mut bytes = Vec::new();
            bevy::tasks::block_on(reader.read_to_end(&mut bytes))?;
            Ok(bytes)
        };
        assert_eq!(read()?, [1, 2, 3]);
        let live = |files: &Arc<Files>| Arc::ptr_eq(files, resident.files.get().as_ref().unwrap());
        assert!(live(&first));
        let second = Arc::new(Files::default());
        resident.files.install(second.clone());
        resonance_content::observe!(!Arc::ptr_eq(&first, &second), read()? => [1, 2, 3]);
        let selected = captured
            .upgrade()
            .context("equipment inputs retired")?
            .read("weapon.glb")?;
        assert!(Arc::ptr_eq(
            &payload.upgrade().context("equipment payload retired")?,
            &selected
        ));
        drop(selected);
        assert!(!second.contains_key("weapon.glb"));
        assert!(live(&second));
        // Loader tickets retain their captured generation even after the item retires.
        let ticket = equipment._loads.ticket();
        drop(equipment);
        resonance_content::observe!(captured.upgrade().is_some(), read()? => [1, 2, 3]);
        drop(ticket);
        assert!(captured.upgrade().is_none());
        assert!(payload.upgrade().is_none());
        Ok(())
    }
}
