//! Fixed UI graphics. Views borrow canvases; controllers own no cache policy.
use super::*;
use crate::{battle_view::LAYER, field_view::image_ready, native::MeshMaterial2d};
use bevy::camera::visibility::RenderLayers;
#[cfg(test)]
#[path = "resident_menu_mods.rs"]
mod menu_mods;
#[cfg(all(test, feature = "preparation-trace"))]
#[path = "resident_probe.rs"]
mod probe;
#[cfg(test)]
#[path = "resident_scenario.rs"]
mod scenario;
use std::{
    collections::HashMap,
    sync::{Arc, Mutex, Weak},
};

#[derive(Component)]
pub(super) struct Canvas;

#[derive(Resource, Clone, Default)]
pub(crate) struct Resident(pub(super) Arc<Mutex<Inventory>>);

#[derive(Default)]
pub(super) struct Inventory {
    pub texture_formats: bevy::image::CompressedImageFormats,
    pub menu: Option<Arc<menu::MenuSheets>>,
    pub field: Option<Artwork>,
    pub world: Option<super::world::Graphics>,
    pub hud: HashMap<battle_ui::GraphicsKey, Vec<Layer>>,
    pub dialogue: Option<DialogueOverlay>,
    pub game_over: Option<GameOverArt>,
    images: Option<[Handle<Image>; 2]>,
}

// The title's Load and Customize menus may open before common UI warm-up.
pub(super) fn init_texture_formats(
    resident: Res<Resident>,
    formats: Option<Res<bevy::image::CompressedImageFormatSupport>>,
) {
    if let Some(formats) = formats {
        resident.0.lock().unwrap().texture_formats = formats.0;
    }
}

impl Resident {
    pub(super) fn downgrade(&self) -> Weak<Mutex<Inventory>> {
        Arc::downgrade(&self.0)
    }

    pub(super) fn images(&self, images: &mut Assets<Image>) -> [Handle<Image>; 2] {
        self.0
            .lock()
            .unwrap()
            .images
            .get_or_insert_with(|| {
                [ImageSampler::linear(), ImageSampler::nearest()].map(|sampler| {
                    let mut image = pixel([255; 4]);
                    image.sampler = sampler;
                    images.add(image)
                })
            })
            .clone()
    }

    pub(crate) fn game_over(&self) -> Option<GameOverArt> {
        self.0.lock().unwrap().game_over.clone()
    }

    pub(crate) fn check(&self, world: &World) -> Result<()> {
        for entity in self.entities() {
            anyhow::ensure!(
                world.get::<Canvas>(entity).is_some(),
                "common UI canvas was released"
            );
            world
                .get::<UiGeometry>(entity)
                .context("common UI geometry missing")?;
            let material = world
                .get::<MeshMaterial2d<Surface>>(entity)
                .context("common UI material binding missing")?;
            let surface = world
                .resource::<Assets<Surface>>()
                .get(&material.0)
                .context("common UI material missing")?;
            anyhow::ensure!(
                surface.images_ready(world.resource::<Assets<Image>>()),
                "common UI image missing"
            );
        }
        Ok(())
    }

    pub(super) fn entities(&self) -> Vec<Entity> {
        self.canvases()
            .into_iter()
            .map(|(entity, _)| entity)
            .collect()
    }
    fn canvases(&self) -> Vec<(Entity, bool)> {
        let i = self.0.lock().unwrap();
        // Menu canvases and the subtitle carry their own render layer.
        let prepared = i
            .menu
            .iter()
            .flat_map(|m| m.layers())
            .chain(i.field.iter().flat_map(Artwork::common_layers))
            .chain(i.world.iter().flat_map(|scene| scene.layers()))
            .map(|layer| (layer.entity, false));
        let battle = i
            .hud
            .values()
            .flatten()
            .map(|layer| layer.entity)
            .chain(i.dialogue.iter().flat_map(DialogueOverlay::entities))
            .chain(i.game_over.iter().flat_map(GameOverArt::entities))
            .map(|entity| (entity, true));
        prepared.chain(battle).collect()
    }
}

pub(super) fn retire(world: &mut World, entity: Entity) {
    if world.get::<Canvas>(entity).is_some() {
        world.entity_mut(entity).insert(Visibility::Hidden);
    } else {
        world.despawn(entity);
    }
}

pub(crate) struct Warm {
    shared: crate::gpu_prepare::Shared,
    pending: Option<(Artwork, BattleHud)>,
}

impl Warm {
    pub(crate) fn new(world: &mut World, common: &crate::loading::startup::Common) -> Result<Self> {
        let resident = world.resource::<Resident>().clone();
        let server = world.resource::<AssetServer>().clone();
        let files = &common.files;
        let field = ui_assets(world, |materials, images| {
            Artwork::load_shared(files, &server, materials, images, &resident)
        })?;
        super::pause::prepare(world, &field);
        let battle = ui_assets(world, |materials, images| {
            let mut hud = BattleHud::load(
                common.battle_ui.clone(),
                common.data.clone(),
                |path| Ok(files.read(path)?.to_vec()),
                &[],
                false,
                &server,
                materials,
                images,
                files.diagnostics(),
                &resident,
            )?;
            for (id, texture) in common.cutins.iter().enumerate() {
                hud.add_cutin(
                    (resonance_battle::ArteScene::Skill(u16::try_from(id)?), 0),
                    texture,
                    materials,
                    &server,
                    false,
                );
            }
            Ok::<_, anyhow::Error>(hud)
        })?;
        Ok(Self {
            shared: crate::gpu_prepare::Shared::new(world),
            pending: Some((field, battle)),
        })
    }

    pub(crate) fn update(&mut self, world: &mut World) -> Result<bool> {
        let resident = world.resource::<Resident>().clone();
        let Some((field, battle)) = self.pending.as_mut() else {
            if !self.shared.0.lock().unwrap().ready("common UI pipeline")? {
                return Ok(false);
            }
            // The title may already be using canvases while the GPU prepares them.
            resident.check(world)?;
            return Ok(true);
        };
        let server = world.resource::<AssetServer>().clone();
        for image in &field.dialogue.images {
            if !image_ready(&server, world.resource(), image)? {
                return Ok(false);
            }
        }
        let common = world
            .resource::<crate::loading::Resident>()
            .common
            .get()
            .unwrap()
            .clone();
        let diagnostics = common.files.diagnostics();
        let ready = ui_assets(world, |materials, images| {
            battle.images_ready(&server, images, materials, diagnostics)
        })?;
        if !ready || !field.menu.warm_canvases(world)? {
            return Ok(false);
        }
        // World UI is speculative here, including its declarations. Live world
        // entry still prepares it normally when this preload leaves a miss.
        let world_images =
            diagnostics.attempt("startup world UI", field.menu.prepare_world_maps())?;
        let warm_world = world_images.is_some_and(|images| {
            images
                .iter()
                .all(|image| image_ready(&server, world.resource(), image).unwrap_or(false))
        });
        // Battles need their own canvases and attachment history.
        let mut dialogue = DialogueOverlay {
            images: field.dialogue.images.clone(),
            font: field.dialogue.font.clone(),
            ..default()
        };
        let game_over_data =
            resonance_game::game_over::Assets::from_prepared((*common.files).clone())?;
        let texture_formats = resident.0.lock().unwrap().texture_formats;
        let mut game_over = ui_assets(world, |materials, images| {
            GameOverArt::load(&game_over_data, materials, images, texture_formats)
        })?;
        let resolution = world.resource::<crate::display::Display>().0;
        world.resource_scope(|world, mut materials: Mut<Assets<Surface>>| {
            let mut commands = world.commands();
            field.prepare(&mut commands, &mut materials);
            dialogue.prepare(&mut commands, &mut materials);
            battle.prepare(&mut commands, resolution);
            game_over.prepare(&mut commands);
        });
        let world_graphics = if warm_world {
            let font = &field.dialogue.font;
            let graphics =
                super::world::Graphics::prepare(&field.menu, font, &mut world.commands());
            diagnostics.attempt("startup world UI", graphics)?
        } else {
            None
        };
        world.flush();
        battle.remember_graphics(&resident);
        {
            let mut i = resident.0.lock().unwrap();
            i.field = self.pending.take().map(|(field, _)| field);
            i.world = world_graphics;
            i.dialogue = Some(dialogue);
            i.game_over = Some(game_over);
        }
        // Prepare the fixed UI pipelines directly. Image uploads are still
        // required without publishing empty canvases as visible geometry.
        let aa = world
            .resource::<crate::anti_aliasing::AntiAliasingSettings>()
            .0;
        let samples = world
            .resource::<crate::anti_aliasing::AntiAliasingCapabilities>()
            .effective(aa)
            .samples();
        let mut report = crate::gpu_prepare::Report {
            armed: true,
            ..default()
        };
        for (entity, battle) in resident.canvases() {
            let mut canvas = world.entity_mut(entity);
            canvas.insert((
                Canvas,
                Visibility::Hidden,
                bevy::camera::visibility::NoFrustumCulling,
            ));
            if battle {
                canvas.insert(RenderLayers::layer(LAYER));
            } else {
                canvas.insert_if_new(RenderLayers::default());
            }
            let binding = world.get::<MeshMaterial2d<Surface>>(entity).unwrap();
            let surface = world
                .resource::<Assets<Surface>>()
                .get(&binding.0)
                .expect("prepared UI canvas material");
            report.images.extend(surface.native().0);
            report.ui(surface, samples);
        }
        *self.shared.0.lock().unwrap() = report;
        Ok(false)
    }
}

#[cfg(test)]
#[path = "resident_tests.rs"]
mod tests;
