//! Fixed UI graphics. Views borrow canvases; controllers own no cache policy.
use super::*;
use crate::field_view::image_ready;
use resonance_content::Required;
#[cfg(test)]
#[path = "resident_menu_mods.rs"]
mod menu_mods;
#[cfg(all(test, feature = "preparation-trace"))]
#[path = "resident_probe.rs"]
mod probe;
#[cfg(test)]
#[path = "resident_scenario.rs"]
mod scenario;
use std::sync::{Arc, Mutex, Weak};

#[derive(Component)]
pub(super) struct Canvas;

#[derive(Resource, Clone, Default)]
pub(crate) struct Resident(pub(super) Arc<Mutex<Inventory>>);

#[derive(Default)]
pub(super) struct Inventory {
    pub texture_formats: bevy::image::CompressedImageFormats,
    pub menu: Option<Arc<menu::MenuSheets>>,
    pub field: Option<Artwork>,
    pub world: Option<DrawList>,
    hud_images: std::collections::HashSet<Handle<Image>>,
    pub hud_canvas: Option<DrawList>,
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
            (world.get::<Canvas>(entity).is_some()).require("common UI canvas was released")?;
            (world.get::<UiCanvas>(entity).is_some()).require("common UI geometry missing")?;
        }
        let inventory = self.0.lock().unwrap();
        if let Some(field) = &inventory.field {
            let images = world.resource::<Assets<Image>>();
            inventory
                .hud_images
                .iter()
                .all(|image| images.contains(image))
                .require("battle HUD image missing")?;
            field.ready(images).require("common UI image missing")?;
        }
        if let Some(art) = &inventory.game_over {
            art.ready(world.resource())
                .require("game-over image missing")?;
        }
        Ok(())
    }

    pub(super) fn entities(&self) -> Vec<Entity> {
        let i = self.0.lock().unwrap();
        i.menu
            .iter()
            .flat_map(|m| m.canvases())
            .chain(i.field.iter().flat_map(Artwork::common_layers))
            .chain(&i.world)
            .chain(&i.hud_canvas)
            .map(|pass| pass.entity)
            .chain(i.dialogue.iter().flat_map(DialogueOverlay::entities))
            .chain(i.game_over.iter().flat_map(GameOverArt::entities))
            .collect()
    }
}

pub(super) fn retire(world: &mut World, entity: Entity) {
    if world.get::<Canvas>(entity).is_some() {
        if let Some(canvas) = world.get::<UiCanvas>(entity) {
            canvas.draws().clear();
        }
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
        let files = &common.menu.files;
        let field = Artwork::load_shared(files, &server, &mut world.resource_mut(), &resident)?;
        super::pause::prepare(world, &field);
        let mut hud = BattleHud::load(
            common.battle_ui.clone(),
            common.menu.session.clone(),
            |path| Ok(files.read(path)?.to_vec()),
            &[],
            false,
            &server,
            &mut world.resource_mut(),
            files.diagnostics(),
            &resident,
        )?;
        for (id, texture) in common.cutins.iter().enumerate() {
            hud.add_cutin(
                (resonance_battle::ArteScene::Skill(u16::try_from(id)?), 0),
                texture,
                &server,
                false,
            );
        }

        Ok(Self {
            shared: crate::gpu_prepare::Shared::new(world),
            pending: Some((field, hud)),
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
        for image in field.required_images() {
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
        let diagnostics = common.menu.files.diagnostics();
        let ready = battle.images_ready(&server, &mut world.resource_mut(), diagnostics)?;
        if !ready || !field.menu.warm_canvases(world)? {
            return Ok(false);
        }
        // World UI is speculative here, including its declarations. Live world
        // entry still prepares it normally when this preload leaves a miss.
        let world_images = diagnostics.attempt("startup world UI", field.menu.world_images())?;
        let warm_world = world_images.is_some_and(|mut images| {
            images.all(|image| image_ready(&server, world.resource(), image).unwrap_or(false))
        });
        // Battles need their own canvases and attachment history.
        let mut dialogue = field.dialogue.clone();
        let game_over_data =
            resonance_game::game_over::Assets::from_prepared((*common.menu.files).clone())?;
        let texture_formats = resident.0.lock().unwrap().texture_formats;
        let mut game_over =
            GameOverArt::load(&game_over_data, &mut world.resource_mut(), texture_formats)?;
        let mut commands = world.commands();
        field.prepare(&mut commands);
        dialogue.prepare(&mut commands);
        let hud_canvas = DrawList::new(&mut commands, menu::DepthBand::Battle.layers());
        game_over.prepare(&mut commands);
        let world_graphics = warm_world.then(|| DrawList::new(&mut commands, default()));
        world.flush();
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
        {
            let mut inventory = resident.0.lock().unwrap();
            for surface in inventory
                .menu
                .iter()
                .flat_map(|m| m.warmed())
                .chain(battle.surfaces())
                .chain(field.prepared_layers().map(|(surface, _)| surface))
                .chain(&game_over.surfaces)
            {
                report.images.extend(surface.native().0);
                report.ui(surface, samples);
            }
            inventory.hud_images = battle
                .surfaces()
                .flat_map(Surface::images)
                .cloned()
                .collect();
            inventory.hud_canvas = Some(hud_canvas);
            inventory.world = world_graphics;
            inventory.dialogue = Some(dialogue);
            inventory.game_over = Some(game_over);
            inventory.field = self.pending.take().map(|(field, _)| field);
        }
        for entity in resident.entities() {
            world.entity_mut(entity).insert(Canvas);
        }
        *self.shared.0.lock().unwrap() = report;
        Ok(false)
    }
}

#[cfg(test)]
#[path = "resident_tests.rs"]
mod tests;
