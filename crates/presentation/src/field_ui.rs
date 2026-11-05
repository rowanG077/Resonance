//! Bitmap dialogue composition from cooked images and high-level text state.
use crate::native::MeshMaterial2d;
#[path = "battle_ui.rs"]
mod battle_ui;
mod bitmap_text;
#[path = "field_ui_coverage.rs"]
mod coverage;
#[path = "credits.rs"]
pub(crate) mod credits;
#[path = "field_ui_damage.rs"]
mod damage;
#[path = "field_ui_failure.rs"]
mod failure;
#[path = "session_screen.rs"]
pub(crate) mod session_screen;
pub(super) use failure::update as transition_failure;
#[path = "field_ui_fade.rs"]
mod fade;
pub(super) use battle_ui::{
    ActorMarkers, Artwork as BattleHud, EnemyHud as BattleEnemyHud, EnemyIcon, HudTime,
    PartyHudInput, RibbonInput, TransitionPrediction,
};
#[path = "game_over_ui.rs"]
mod game_over_ui;
pub(super) use game_over_ui::Artwork as GameOverArt;
#[path = "field_ui_menu.rs"]
mod menu;
pub(crate) mod resident;
#[cfg(test)]
pub(super) use menu::MenuDraws;
pub(crate) use resident::Resident;
static DEFAULT_UI: std::sync::LazyLock<resonance_content::menu_data::CustomizeSettings> =
    std::sync::LazyLock::new(Default::default);

fn party_keymap(world: &resonance_events::GameWorld) -> &resonance_content::input::Keymap {
    world
        .party
        .as_ref()
        .map_or(&DEFAULT_UI.keymap, |p| &p.settings.preferences.keymap)
}

pub(super) fn install(app: &mut App) {
    app.init_resource::<Resident>()
        .add_systems(PreStartup, resident::init_texture_formats);
    crate::native::init_material::<Surface>(app);
    crate::input_icons::install(app);
    skit::install(app);
    app.add_systems(
        PreUpdate,
        crate::input_icons::track_device.after(bevy::input::InputSystems),
    );
    menu::install(app);
}
#[path = "field_ui_overlay.rs"]
mod overlay;
pub(super) use overlay::Change as OverlayChange;
pub(super) fn model_preview_depth() -> f32 {
    menu::model_preview_depth()
}
pub(super) fn script_scene_depth(panel: bool, command: usize) -> f32 {
    menu::script::scene_depth(menu::DepthBand::Field, panel, command)
}
pub(super) fn battle_script_scene_depth(panel: bool, command: usize) -> f32 {
    menu::script::scene_depth(menu::DepthBand::Battle, panel, command)
}
#[path = "field_ui_pause.rs"]
pub(crate) mod pause;
#[path = "field_ui_prompt.rs"]
mod prompt;
#[path = "field_ui_skit.rs"]
mod skit;
pub use skit::preview_skit;
#[path = "field_ui_world.rs"]
mod world;
use anyhow::{Context as ContextExt, Result};
use bevy::{
    asset::RenderAssetUsages,
    image::{ImageAddressMode, ImageLoaderSettings, ImageSampler, ImageSamplerDescriptor},
    mesh::VertexBufferLayout,
    prelude::*,
    render::render_resource::{
        BlendComponent, BlendFactor, BlendOperation, BlendState, VertexAttribute, VertexFormat,
        VertexStepMode,
    },
};
use coverage::Coverage;
use resonance_content::font::{BitmapFont, DialogueArt, DialogueLayout};
use resonance_events::dialogue::{
    DIALOGUE_SLOTS, Dialogue, DialogueAnchor, Selection, TextToken, flags,
};
use resonance_game::{dialogue::DialoguePlayer, field::FieldSession};
use std::collections::{BTreeMap, BTreeSet};
#[cfg(test)]
use std::fs;
pub(super) use world::Artwork as WorldArtwork;

const FONT_ATLAS: usize = layer::TEXTURES[layer::FONT];
const CURSOR_ATLAS: usize = layer::TEXTURES[layer::CURSOR];

pub(super) struct Language {
    spec: std::sync::Arc<DialogueArt>,
    font: std::sync::Arc<BitmapFont>,
    input_atlas: std::sync::Arc<crate::input_icons::Atlas>,
    dialogue_images: BTreeMap<usize, Image>,
    menu: resonance_content::menu::MenuArt,
    menu_images: menu::MenuImages,
    game_over: resonance_game::game_over::Assets,
    game_over_atlas: Option<Image>,
    game_over_background: Option<Image>,
    credits: Option<credits::Prepared>,
}

impl Language {
    pub(super) fn prepare(
        previous: &resonance_content::library::Library,
        library: &resonance_content::library::Library,
        changed_media: &BTreeSet<String>,
        files: &resonance_content::prepared::Files,
        field: Option<&resonance_content::prepared::Files>,
        formats: bevy::image::CompressedImageFormats,
        resident: Option<&Resident>,
    ) -> Result<Self> {
        use resonance_content::{font::Key, game_over};
        let mut menu = library
            .document::<resonance_content::menu::MenuArt>("ui/menu.jsonc")?
            .clone();
        let retained = resident.and_then(|resident| {
            let inventory = resident.0.lock().unwrap();
            Some(inventory.menu.as_ref()?.retained_images(changed_media))
        });
        let menu_images = menu::prepare_menu_art(
            &mut menu,
            library,
            files.diagnostics(),
            formats,
            retained,
            |path| files.read(path),
        )?;
        let game_over = resonance_game::game_over::Assets::from_prepared(files.clone())?;
        let (spec, font) = dialogue_art(library, &|path| files.read(path))?;
        let changed = |old: &str, new: &str| old != new || changed_media.contains(new);
        let (old_spec, old_font) = DialogueArt::select(previous, |_| Ok(()))?;
        let mut dialogue_images = BTreeMap::new();
        for (index, ((old, _), (path, size))) in dialogue_textures(&old_spec, old_font)
            .zip(dialogue_textures(&spec, &font))
            .enumerate()
        {
            if changed(old, path) {
                let image = dialogue_image(index, path, size, formats, &|path| {
                    Ok(files.read(path)?.to_vec())
                })?;
                dialogue_images.insert(index, image);
            }
        }
        let old_art = previous.document::<game_over::Art>(game_over::document::PATH)?;
        let old_game_over = previous
            .catalogue::<BitmapFont>()?
            .get(&Key::from_entry_path(&old_art.font)?)?;
        let game_over_atlas = changed(&old_game_over.texture, &game_over.font.texture)
            .then(|| {
                ui_image(
                    &game_over.font.texture,
                    [game_over.font.width, game_over.font.height],
                    false,
                    formats,
                    &|path| Ok(files.read(path)?.to_vec()),
                )
            })
            .transpose()?;
        let game_over_background =
            changed(&old_art.background.path, &game_over.art.background.path)
                .then(|| GameOverArt::background(&game_over, formats))
                .transpose()?;
        Ok(Self {
            credits: match field {
                Some(field) => credits::Prepared::load(field, &font, &spec.glyph_widths, formats)?,
                None => None,
            },
            spec,
            font,
            input_atlas: library.document_arc(resonance_content::input_prompts::MANIFEST_PATH)?,
            dialogue_images,
            menu,
            menu_images,
            game_over,
            game_over_atlas,
            game_over_background,
        })
    }

    /// The live and retained menus have separate metadata and share their canvases.
    pub(super) fn install(
        self,
        world: &mut World,
        library: &resonance_content::library::Library,
        overlays: &[OverlayChange],
    ) {
        let Some(resident) = world.get_resource::<Resident>().cloned() else {
            return;
        };
        let mut lock = resident.0.lock().unwrap();
        let inventory = &mut *lock;
        // Keep path-bound images intact for other consumers and pending loads.
        let dialogue_images = self
            .dialogue_images
            .into_iter()
            .map(|(index, image)| (index, world.resource_mut::<Assets<Image>>().add(image)))
            .collect::<BTreeMap<_, _>>();
        if let Some(art) = &mut inventory.menu {
            art.change_language(
                world,
                library,
                self.menu,
                self.menu_images,
                (&self.font, &self.spec, self.input_atlas.clone()),
                &dialogue_images,
            );
        }
        let update_menu = |art: &mut menu::MenuArtwork| {
            if let Some(common) = &inventory.menu {
                art.copy_language(common);
            }
        };
        world.resource_scope(|world, mut materials: Mut<Assets<Surface>>| {
            if let Some(dialogue) = &mut inventory.dialogue {
                dialogue.refresh(&dialogue_images, &mut materials);
            }
            let mut update_field = |field: &mut Artwork| {
                field.font = self.font.clone();
                field.spec = self.spec.clone();
                if let Some(atlas) = &mut field.overlays.input_atlas {
                    atlas.clone_from(&self.input_atlas);
                }
                field.dialogue.refresh(&dialogue_images, &mut materials);
                if !dialogue_images.is_empty() {
                    field.refresh_prompt(&mut materials);
                }
                update_menu(&mut field.menu);
            };
            if let Some(field) = &mut inventory.field {
                update_field(field);
            }
            if let Some(mut field) = world.get_resource_mut::<Artwork>() {
                update_field(&mut field);
            }
            if let Some(mut ui) = super::overworld::active_menu(world) {
                update_field(&mut ui);
            }
        });
        if let Some(art) = &mut inventory.game_over {
            if let Some(mut images) = world.get_resource_mut::<Assets<Image>>() {
                for (handle, image) in [
                    (art.font_image(), self.game_over_atlas),
                    (art.background_image(), self.game_over_background),
                ] {
                    if let Some(image) = image
                        && let Some(mut old) = images.get_mut(handle)
                    {
                        *old = image;
                    }
                }
            }
            art.data = self.game_over;
        }
        if let Some(mut panel) = world.get_resource_mut::<pause::Panel>() {
            panel.font = self.font.clone();
            panel.input_atlas = self.input_atlas;
        }
        if let Some(mut title) = world.get_resource_mut::<MenuOverlay>() {
            update_menu(&mut title);
        }
        if (!overlays.is_empty() || self.credits.is_some()) && world.contains_resource::<Artwork>()
        {
            world.resource_scope(|world, mut field: Mut<Artwork>| {
                world.resource_scope(|world, mut surfaces: Mut<Assets<Surface>>| {
                    if !overlays.is_empty() {
                        let server = world.resource::<AssetServer>().clone();
                        field.overlays.change_language(
                            overlays,
                            &server,
                            &mut surfaces,
                            &mut world.resource_mut::<Assets<Image>>(),
                        );
                    }
                    if let Some(prepared) = self.credits {
                        field.retire_credits(world);
                        let mut credits = prepared.install(
                            &field,
                            &mut surfaces,
                            &mut world.resource_mut::<Assets<Image>>(),
                        );
                        credits.prepare(&mut world.commands());
                        field.credits = Some(credits);
                    }
                });
            });
        }
    }
}

fn font_image(world: &World, texture: &str) -> Result<Handle<Image>> {
    if let Some(resident) = world.get_resource::<Resident>() {
        let inventory = resident.0.lock().unwrap();
        if let Some(field) = &inventory.field
            && field.font.texture == texture
        {
            return Ok(field.font_image().clone());
        }
        if let Some(art) = &inventory.game_over
            && art.data.font.texture == texture
        {
            return Ok(art.font_image().clone());
        }
    }
    world
        .resource::<AssetServer>()
        .get_handle::<Image>(texture.to_owned())
        .context("scene font is not resident")
}

fn dialogue_art<B>(
    library: &resonance_content::library::Library,
    read: &impl Fn(&str) -> Result<B>,
) -> Result<(std::sync::Arc<DialogueArt>, std::sync::Arc<BitmapFont>)> {
    let (art, font) = DialogueArt::select(library, read)?;
    Ok((art, std::sync::Arc::new(font.clone())))
}

/// Decode before activation. Callers decide whether failure is fatal or optional.
fn validate_ui_size(path: &str, size: [u32; 2]) -> Result<()> {
    anyhow::ensure!(
        size.iter().all(|v| (1..=4096).contains(v)),
        "invalid UI image coordinates: {path}"
    );
    Ok(())
}

// A shared image can serve several roles with independent axis wrapping.
fn ui_sampler(repeat: [bool; 2], nearest: bool) -> ImageSampler {
    let [address_mode_u, address_mode_v] = repeat.map(|repeat| {
        if repeat {
            ImageAddressMode::Repeat
        } else {
            ImageAddressMode::ClampToEdge
        }
    });
    ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u,
        address_mode_v,
        ..if nearest {
            ImageSamplerDescriptor::nearest()
        } else {
            ImageSamplerDescriptor::linear()
        }
    })
}

fn ui_image(
    path: &str,
    size: [u32; 2],
    repeat: bool,
    formats: bevy::image::CompressedImageFormats,
    read: &impl Fn(&str) -> Result<Vec<u8>>,
) -> Result<Image> {
    validate_ui_size(path, size)?;
    let bytes = read(path)?;
    let image = crate::texture::decode(
        path,
        &ImageLoaderSettings {
            sampler: ui_sampler([repeat; 2], false),
            asset_usage: RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
            ..default()
        },
        formats,
        bytes,
    )
    .with_context(|| format!("UI image {path}"))?;
    Ok(image)
}

/// Retained dialogue text may outlive its visible window or request owner.
pub(super) fn displayed_dialogue<'a>(
    player: &DialoguePlayer,
    request: Option<&'a Dialogue>,
) -> Option<&'a Dialogue> {
    request.filter(|request| {
        request.operation.id() == player.operation.id()
            && player.operation.is_pending()
            && player.window_visible()
    })
}

// Explicit compositing order keeps text underneath the cursor and its shadow.
mod layer {
    pub const FILL: usize = 0;
    pub const BEVEL: usize = 1;
    pub const FRAME: usize = 2;
    pub const POINTER_FILL: usize = 3;
    pub const POINTER: usize = 4;
    pub const CORNERS: usize = 5;
    pub const SPEAKER_FILL: usize = 6;
    pub const TOP_FRAME: usize = 7; // Speaker tab and advance icon.
    pub const FONT: usize = 8;
    // Cooked atlas indices: fill, frame, color overlay, font and cursor.
    pub const INPUT: usize = 9;
    pub const CURSOR: usize = 10;
    pub const TEXTURES: [usize; 11] = [7, 7, 0, 1, 0, 0, 1, 0, 9, 9, 10];
}

#[derive(Asset, TypePath, Debug, Clone)]
pub(super) struct Surface {
    source: Handle<Image>,
    /// Reuse another prepared image's sampler without duplicating its pixels.
    sampling: Handle<Image>,
    frame_mask: Handle<Image>,
    color_mask: Handle<Image>,
    coverage: Coverage,
    interpolation: UiInterpolation,
    opaque: bool,
    additive: bool,
    texture_effect: TextureEffect,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum UiInterpolation {
    /// Retain pixel-center lookups for bitmap text.
    Center,
    /// Keep artwork lookups inside the primitive and its atlas cell.
    Centroid,
    /// Evaluate dialogue textures and clipping masks at matching MSAA samples.
    Sample,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(super) enum TextureEffect {
    #[default]
    Plain,
    /// Channel swap: both texture and raster become [R,R,R,A].
    RedChannel,
    /// A translucent atlas pattern clipped by the glyph's alpha.
    GlyphPattern,
    /// A portrait staged inside the authored skit frame.
    SkitPortrait,
}
impl Surface {
    fn plain(image: Handle<Image>) -> Self {
        Self {
            source: image.clone(),
            sampling: image.clone(),
            frame_mask: image.clone(),
            color_mask: image,
            coverage: Coverage::default(),
            interpolation: UiInterpolation::Center,
            additive: false,
            texture_effect: Default::default(),
            opaque: false,
        }
    }

    /// Source, sampler source, frame mask and color mask images; the pipeline
    /// key; and the coverage table when it masks anything.
    pub(crate) fn native(&self) -> ([AssetId<Image>; 4], SurfaceKey) {
        (
            [
                self.source.id(),
                self.sampling.id(),
                self.frame_mask.id(),
                self.color_mask.id(),
            ],
            SurfaceKey::from(self),
        )
    }
    pub(super) fn images_ready(&self, images: &Assets<Image>) -> bool {
        [
            &self.source,
            &self.sampling,
            &self.frame_mask,
            &self.color_mask,
        ]
        .into_iter()
        .all(|image| images.contains(image.id()))
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) struct SurfaceKey(bool, bool, TextureEffect, UiInterpolation);
/// Pipeline state of a UI surface for the native display-list renderer.
pub(crate) struct NativeUiState {
    pub defs: Vec<&'static str>,
    pub layout: VertexBufferLayout,
    pub blend: BlendState,
}

impl SurfaceKey {
    /// The shader definitions and blending this surface draws with.
    pub(crate) fn native_state(self, samples: u32) -> NativeUiState {
        let mut defs = Vec::new();
        if samples > 1 {
            match self.3 {
                UiInterpolation::Center => {}
                UiInterpolation::Centroid => defs.push("CENTROID_UI"),
                UiInterpolation::Sample => defs.push("MULTISAMPLED_UI"),
            }
        }
        if self.2 == TextureEffect::SkitPortrait {
            defs.push("SKIT_PORTRAIT");
        }
        if self.2 == TextureEffect::RedChannel {
            defs.push("RED_CHANNEL");
        }
        if self.2 == TextureEffect::GlyphPattern {
            defs.push("GLYPH_PATTERN");
        }
        if self.3 != UiInterpolation::Center {
            defs.push("CLAMP_UI_ATLAS");
        }
        if self.0 {
            defs.push("OPAQUE_IMAGE");
        }
        let additive = BlendComponent {
            src_factor: BlendFactor::SrcAlpha,
            dst_factor: BlendFactor::One,
            operation: BlendOperation::Add,
        };
        NativeUiState {
            defs,
            layout: UiVertex::layout(),
            blend: if self.1 {
                BlendState {
                    color: additive,
                    alpha: additive,
                }
            } else {
                BlendState::ALPHA_BLENDING
            },
        }
    }
}

impl From<&Surface> for SurfaceKey {
    fn from(surface: &Surface) -> Self {
        Self(
            surface.opaque,
            surface.additive,
            surface.texture_effect,
            surface.interpolation,
        )
    }
}

#[derive(Resource)]
pub(super) struct Artwork {
    pub(super) resolution: super::Resolution,
    pub(super) attached_positions: BTreeMap<i32, Vec3>,
    pub font: std::sync::Arc<BitmapFont>,
    spec: std::sync::Arc<DialogueArt>,
    dialogue: DialogueOverlay,
    hud: Option<FieldLayers>,
    fade_surface: Handle<Surface>,
    overlays: overlay::Artwork,
    menu: menu::MenuArtwork,
    skits: skit::Artwork,
    credits: Option<credits::Artwork>,
}
// These canvases are prepared and retired together. Damage digits and
// prompts share one filtered system atlas throughout a language change.
#[derive(Clone)]
struct FieldLayers {
    prompts: [Layer; 3],
    damage: Layer,
    fade: Layer,
    subtitle: Layer,
}
impl FieldLayers {
    fn iter(&self) -> impl Iterator<Item = &Layer> {
        [&self.subtitle, &self.fade, &self.damage]
            .into_iter()
            .chain(&self.prompts)
    }
}
#[derive(Clone)]
struct Layer {
    entity: Entity,
    geometry: UiGeometry,
    material: Handle<Surface>,
    populated: bool,
    #[cfg(test)]
    uploaded: Option<(Batch, [u32; 2])>,
    visible: bool,
}

// Title, field, world and battle use the same prepared renderer.
pub(crate) use menu::MenuArtwork as MenuOverlay;
impl MenuOverlay {
    pub fn load_with(
        read: impl Fn(&str) -> Result<Vec<u8>>,
        library: &resonance_content::library::Library,
        server: &AssetServer,
        materials: &mut Assets<Surface>,
        diagnostics: &resonance_content::diagnostics::Diagnostics,
        resident: &Resident,
    ) -> Result<Self> {
        let (dialogue, font) = dialogue_art(library, &read)?;
        let image = menu::menu_image(server, font.texture.clone(), true);
        let surface = materials.add(Surface::plain(image));
        let inputs = crate::input_icons::prepare(&read, server)?;
        Self::load(
            read,
            library,
            Default::default(),
            diagnostics,
            menu::MenuAssets {
                server,
                materials,
                font: (&surface, &font),
                dialogue: &dialogue,
                inputs,
                resident,
            },
        )
    }
    pub fn render(
        &mut self,
        menu: Option<&resonance_game::menu::Menu>,
        presentation_tick: u32,
        resolution: super::Resolution,
        prediction: Option<&mut crate::field_view::Prediction>,
        commands: &mut Commands,
    ) -> Result<()> {
        self.render_scene(
            menu::Source::Title(menu),
            presentation_tick,
            resolution,
            None,
            prediction,
            commands,
        )
    }
    pub fn despawn(self, world: &mut World) {
        for layer in self.layers.into_values() {
            resident::retire(world, layer.entity);
        }
    }
    pub fn hide(&mut self, commands: &mut Commands) {
        self.clear_page(commands);
    }
}
impl Layer {
    fn new(material: Handle<Surface>, depth: f32, commands: &mut Commands) -> Self {
        Self::with_batch(material, depth, Batch::default(), [1, 1], commands)
    }
    fn with_batch(
        material: Handle<Surface>,
        depth: f32,
        batch: Batch,
        size: [u32; 2],
        commands: &mut Commands,
    ) -> Self {
        let geometry = batch.geometry(size);
        let transform = Transform::from_xyz(0., 0., depth);
        let entity = commands
            .spawn((
                geometry.clone(),
                MeshMaterial2d(material.clone()),
                transform,
                GlobalTransform::from(transform),
                Visibility::Hidden,
            ))
            .id();
        Self {
            entity,
            geometry,
            material,
            populated: !batch.is_empty(),
            #[cfg(test)]
            uploaded: Some((batch, size)),
            visible: false,
        }
    }
    fn bind(&mut self, material: &Handle<Surface>, commands: &mut Commands) {
        if self.material != *material {
            self.material.clone_from(material);
            commands
                .entity(self.entity)
                .insert(MeshMaterial2d(material.clone()));
        }
    }
    fn update(&mut self, batch: Batch, size: [u32; 2]) {
        self.write(&batch, size);
    }
    fn write(&mut self, batch: &Batch, size: [u32; 2]) {
        self.populated = !batch.is_empty();
        self.geometry.replace_if_changed(batch.vertices(size));
        #[cfg(test)]
        {
            self.uploaded = Some((batch.clone(), size));
        }
    }
    fn publish_ref(&mut self, batch: &Batch, size: [u32; 2], commands: &mut Commands) {
        self.write(batch, size);
        self.show(true, commands);
    }
    fn show(&mut self, visible: bool, commands: &mut Commands) {
        let visible = visible && self.populated;
        if self.visible != visible {
            self.visible = visible;
            commands.entity(self.entity).insert(if visible {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            });
        }
    }
}

impl Artwork {
    pub(super) fn font_image(&self) -> &Handle<Image> {
        &self.dialogue.images[FONT_ATLAS]
    }

    fn common_layers(&self) -> impl Iterator<Item = &Layer> {
        self.dialogue
            .layers
            .values()
            .chain(self.hud.iter().flat_map(FieldLayers::iter))
            .chain(&self.skits.layers)
            .chain(&self.skits.warm)
    }
    pub(crate) fn set_prompt_device(&mut self, device: crate::input_icons::PromptDevice) {
        self.menu.set_prompt_device(device);
    }
    fn retire_credits(&mut self, world: &mut World) {
        if let Some(credits) = self.credits.take() {
            for layer in credits.layers {
                world.despawn(layer.entity);
            }
        }
    }
    pub fn despawn(&mut self, world: &mut World) {
        self.retire_credits(world);
        self.overlays.despawn(world);
        std::mem::take(&mut self.dialogue).despawn(world);
        if let Some(hud) = self.hud.take() {
            for layer in hud.iter() {
                resident::retire(world, layer.entity);
            }
        }
        for layer in std::mem::take(&mut self.menu.layers)
            .into_values()
            .chain(self.skits.layers.drain(..))
            .chain(self.skits.warm.drain(..))
        {
            resident::retire(world, layer.entity);
        }
        self.attached_positions.clear();
    }
    pub fn load_with(
        field: &resonance_content::field::FieldAssets,
        server: &AssetServer,
        materials: &mut Assets<Surface>,
        image_assets: &mut Assets<Image>,
        formats: bevy::image::CompressedImageFormats,
        files: &resonance_content::prepared::Files,
        resident: &Resident,
    ) -> Result<Self> {
        let mut art = Self::load_shared(
            files,
            &field.overlays,
            server,
            materials,
            image_assets,
            resident,
        )?;
        if let Some(prepared) =
            credits::Prepared::load(files, &art.font, &art.spec.glyph_widths, formats)?
        {
            art.credits = Some(prepared.install(&art, materials, image_assets));
        }
        if resident.0.lock().unwrap().game_over.is_none() {
            let game_over = resonance_game::game_over::Assets::from_prepared(files.clone())?;
            art.dialogue
                .images
                .push(server.load(game_over.font.texture));
        }
        Ok(art)
    }
    fn load_shared(
        files: &resonance_content::prepared::Files,
        overlays: &BTreeMap<i32, String>,
        server: &AssetServer,
        materials: &mut Assets<Surface>,
        image_assets: &mut Assets<Image>,
        resident: &Resident,
    ) -> Result<Self> {
        if let Some(art) = resident.field(files, overlays, server, materials, image_assets)? {
            return Ok(art);
        }
        let read = |path: &str| -> Result<Vec<u8>> { Ok(files.read(path)?.to_vec()) };
        let library = files
            .library()
            .context("field UI needs a captured namespace")?;
        let (spec, font) = dialogue_art(library, &|path| files.read(path))?;
        let mut images: Vec<Handle<Image>> = dialogue_textures(&spec, &font)
            .enumerate()
            .map(|(index, (path, _))| {
                server
                    .load_builder()
                    .with_settings(move |s: &mut ImageLoaderSettings| {
                        s.sampler = dialogue_sampler(index);
                    })
                    .load(path.to_owned())
            })
            .collect();
        let surfaces = dialogue_surfaces(&images, materials);
        let inputs = crate::input_icons::prepare(&read, server)?;
        let menu = menu::MenuArtwork::load(
            read,
            library,
            files
                .document::<resonance_content::session::PartyRules>(
                    resonance_content::session::PARTY_RULES,
                )?
                .experience
                .clone()
                .into(),
            files.diagnostics(),
            menu::MenuAssets {
                server,
                materials,
                font: (&surfaces[FONT_ATLAS], &font),
                dialogue: &spec,
                inputs: inputs.clone(),
                resident,
            },
        )?;
        let skits = skit::Artwork::new(materials, &surfaces[FONT_ATLAS], image_assets);
        let [fade_image, _] = resident.images(image_assets);
        let fade_surface = materials.add(Surface::plain(fade_image.clone()));
        images.push(fade_image);
        images.push(menu.input_image().clone());
        Ok(Self {
            skits,
            credits: None,
            resolution: Default::default(),
            attached_positions: BTreeMap::new(),
            font,
            spec,
            dialogue: DialogueOverlay {
                images,
                surfaces,
                ..Default::default()
            },
            hud: None,
            fade_surface,
            overlays: overlay::Artwork::load(
                overlays,
                read,
                server,
                materials,
                image_assets,
                &inputs,
            )?,
            menu,
        })
    }
    pub fn ready(&self, images: &Assets<Image>) -> bool {
        self.dialogue
            .images
            .iter()
            .all(|image| images.contains(image.id()))
            && self.overlays.ready(images)
            && self
                .credits
                .as_ref()
                .is_none_or(|credits| credits.ready(images))
    }
    pub(super) fn essential_ready(
        &self,
        images: &Assets<Image>,
        server: &AssetServer,
    ) -> Result<bool> {
        let mut ready = true;
        for image in self.dialogue.images.iter().chain(self.overlays.images()) {
            ready &= crate::field_view::image_ready(server, images, image)?;
        }
        Ok(ready)
    }
    pub(super) fn menu_published(&self, session: &FieldSession) -> bool {
        self.menu.published(session)
    }
    pub(super) fn skit_ready(
        &mut self,
        playback: Option<&resonance_game::skit::Playback>,
        images: &Assets<Image>,
        server: &AssetServer,
    ) -> Result<bool> {
        self.skits.ready_for_update(playback, images, server)
    }
    #[allow(clippy::too_many_arguments)]
    pub(super) fn render_menu(
        &mut self,
        session: &FieldSession,
        tick: u32,
        viewer: Option<&crate::menu_scene::Viewer>,
        prediction: Option<&mut crate::field_view::Prediction>,
        commands: &mut Commands,
        images: &Assets<Image>,
        server: &AssetServer,
    ) -> Result<bool> {
        let result = self
            .menu
            .render_scene(
                menu::Source::Field(session),
                tick,
                self.resolution,
                viewer,
                prediction,
                commands,
            )
            .and_then(|()| self.menu.drawn_images_ready(images, server));
        if result.is_err() {
            self.menu.clear_page(commands);
        }
        result
    }
    pub(super) fn render_skit(
        &mut self,
        session: &FieldSession,
        prediction: Option<&crate::field_view::Prediction>,
        commands: &mut Commands,
        images: &mut Assets<Image>,
        materials: &mut Assets<Surface>,
        server: &AssetServer,
    ) -> Result<bool> {
        self.skits.render(
            session.active_skit.as_ref(),
            prediction.and_then(|p| p.field()?.active_skit.as_ref().map(|s| (s, p.alpha))),
            &self.font,
            self.resolution,
            commands,
            images,
            materials,
            server,
        )
    }
    pub fn menu_settled(&self, menu: &resonance_game::menu::Menu, tick: u32) -> bool {
        self.menu.menu_settled(menu, tick)
    }
    /// Allocate every supported dialogue slot/layer before its first request.
    pub(super) fn prepare(&mut self, commands: &mut Commands, materials: &mut Assets<Surface>) {
        self.skits.prepare(commands);
        if let Some(credits) = &mut self.credits {
            credits.prepare(commands);
        }
        self.overlays.prepare(commands);
        self.dialogue.prepare(commands, materials);
        if self.hud.is_none() {
            let font = &self.dialogue.surfaces[FONT_ATLAS];
            let atlas = materials.add(self.prompt_surface(materials));
            let subtitle = Layer::new(font.clone(), 1., commands);
            commands
                .entity(subtitle.entity)
                .insert(bevy::camera::visibility::RenderLayers::layer(3));
            self.hud = Some(FieldLayers {
                prompts: [
                    Layer::new(atlas.clone(), 3., commands),
                    Layer::new(font.clone(), 3.03, commands),
                    Layer::new(self.menu.input_material(), 3.02, commands),
                ],
                damage: Layer::new(atlas, damage::DEPTH, commands),
                fade: Layer::new(self.fade_surface.clone(), fade::DEPTH, commands),
                subtitle,
            });
        }
    }
    pub(super) fn damage_visible(&self) -> bool {
        self.hud.as_ref().is_some_and(|hud| hud.damage.visible)
    }

    pub(super) fn prepared_layers(&self) -> impl Iterator<Item = (&Handle<Surface>, bool)> {
        self.dialogue
            .layers
            .values()
            .chain(self.hud.iter().flat_map(FieldLayers::iter))
            .chain(&self.overlays.layers)
            .chain(&self.overlays.warm)
            .chain(self.credits.iter().flat_map(|credits| &credits.layers))
            .map(|layer| (&layer.material, true))
            .chain(
                self.menu
                    .layers
                    .values()
                    .chain(&self.skits.layers)
                    .chain(&self.skits.warm)
                    .map(|layer| (&layer.material, false)),
            )
    }

    pub fn diagnostic_layouts(&self, session: &FieldSession) -> Vec<serde_json::Value> {
        session
            .events
            .world
            .dialogue
            .iter()
            .map(|(slot, request)| {
                let height = self
                    .dialogue
                    .head_heights
                    .get(&request.operation.id())
                    .copied();
                let player = session
                    .dialogue
                    .get(slot)
                    .filter(|p| p.operation.id() == request.operation.id());
                let rect = player.and_then(|p| {
                    layout(
                        &self.font,
                        request,
                        p,
                        &session.events.world,
                        &self.attached_positions,
                        height,
                        DialogueViewport {
                            resolution: self.resolution,
                            layout: self.spec.layout,
                            widths: &self.spec.glyph_widths,
                        },
                    )
                    .ok()
                });
                serde_json::json!({
                    "slot":slot, "operation":request.operation.id(),
                    "opening_actor":request.opening_actor, "attachment_height":height,
                    "body_rect":rect.map(|r|r.0), "pointer":rect.and_then(|r|r.1),
                    "opening_fraction":player.and_then(DialoguePlayer::opening_fraction),
                    "window_visible":player.is_some_and(DialoguePlayer::window_visible)
                })
            })
            .collect()
    }
    pub fn render_overlays(
        &mut self,
        world: &resonance_events::GameWorld,
        prediction: Option<&mut crate::field_view::Prediction>,
        commands: &mut Commands,
    ) -> Result<Vec<i32>> {
        self.overlays.render(
            world,
            prediction,
            commands,
            self.menu.prompt_device(),
            self.spec.layout.widescreen,
        )
    }
    pub fn render(
        &mut self,
        session: &FieldSession,
        playback: Option<&mut credits::Playback>,
        mut prediction: Option<&mut crate::field_view::Prediction>,
        heads: &BTreeMap<i32, Vec3>,
        commands: &mut Commands,
        materials: &mut Assets<Surface>,
    ) -> Result<()> {
        if let Some(credits) = &mut self.credits {
            credits.render(
                session.events.world.screen_request.as_ref(),
                playback,
                self.resolution,
                prediction.as_ref().map_or(0., |p| p.alpha),
                commands,
            );
        }
        self.render_fade(&session.events.world, prediction.as_deref(), commands)?;
        self.render_prompt(session, prediction.as_deref_mut(), commands)?;
        self.render_damage(session, prediction.as_deref(), commands);
        let (world, dialogue) = session.dialogue_scene();
        self.render_dialogue(
            world,
            dialogue,
            &session.events.world,
            prediction.as_deref(),
            world.tick,
            heads,
            commands,
            materials,
        )
    }
    #[allow(clippy::too_many_arguments)]
    fn render_dialogue(
        &mut self,
        world: &resonance_events::GameWorld,
        dialogue: &BTreeMap<u8, DialoguePlayer>,
        camera_world: &resonance_events::GameWorld,
        prediction: Option<&crate::field_view::Prediction>,
        presentation_tick: u32,
        heads: &BTreeMap<i32, Vec3>,
        commands: &mut Commands,
        materials: &mut Assets<Surface>,
    ) -> Result<()> {
        let future = prediction.and_then(|p| {
            let players = p
                .field()
                .map(|f| f.dialogue_scene().1)
                .or_else(|| p.world()?.session.active_skit.as_ref().map(|s| &s.dialogue))?;
            let next_world = p.field().map_or(camera_world, |f| &f.events.world);
            let continuous = camera_world
                .field_camera
                .as_ref()
                .is_none_or(|c| p.camera(c).is_some());
            Some(DialogueEndpoint {
                players,
                camera: continuous.then(|| DialogueCamera::field(next_world)),
                alpha: p.alpha,
            })
        });
        DialogueDraw {
            resolution: self.resolution,
            attached_positions: &self.attached_positions,
            font: &self.font,
            spec: &self.spec,
            overlay: &mut self.dialogue,
            ui: DialogueUi::Menu(&self.menu),
        }
        .render(
            world,
            dialogue,
            DialogueCamera::field(camera_world),
            future,
            presentation_tick,
            heads,
            commands,
            materials,
        )
    }
}

/// Scene-owned dialogue surfaces using the same layout and drawing as fields.
/// Battle borrows no retained field entities or attachment history.
#[derive(Clone, Default)]
pub(super) struct DialogueOverlay {
    images: Vec<Handle<Image>>,
    surfaces: Vec<Handle<Surface>>,
    layers: BTreeMap<(u8, usize), Layer>,
    head_heights: BTreeMap<u64, f32>,
    choice_trail: super::choice_cursor::Trail,
}

fn dialogue_textures<'a>(
    spec: &'a DialogueArt,
    font: &'a BitmapFont,
) -> impl Iterator<Item = (&'a str, [u32; 2])> {
    spec.textures
        .iter()
        .map(|texture| (texture.path.as_str(), [texture.width, texture.height]))
        .chain([
            (font.texture.as_str(), [font.width, font.height]),
            (
                spec.cursor.path.as_str(),
                [spec.cursor.width, spec.cursor.height],
            ),
        ])
}

fn dialogue_sampler(index: usize) -> ImageSampler {
    // Tiled backgrounds use nearest sampling. Frame slices use linear
    // sampling within their atlas bounds, including the coverage pass.
    ui_sampler([true; 2], (2..FONT_ATLAS).contains(&index))
}

fn dialogue_image(
    index: usize,
    path: &str,
    size: [u32; 2],
    formats: bevy::image::CompressedImageFormats,
    read: &impl Fn(&str) -> Result<Vec<u8>>,
) -> Result<Image> {
    let mut image = ui_image(path, size, true, formats, read)?;
    image.sampler = dialogue_sampler(index);
    Ok(image)
}

fn dialogue_surfaces(
    images: &[Handle<Image>],
    materials: &mut Assets<Surface>,
) -> Vec<Handle<Surface>> {
    images
        .iter()
        .map(|source| {
            materials.add(Surface {
                frame_mask: images[0].clone(),
                color_mask: images[1].clone(),
                ..Surface::plain(source.clone())
            })
        })
        .collect()
}

impl DialogueOverlay {
    fn refresh(
        &mut self,
        changes: &BTreeMap<usize, Handle<Image>>,
        materials: &mut Assets<Surface>,
    ) {
        let Self {
            images,
            surfaces,
            layers,
            ..
        } = self;
        for (&index, image) in changes {
            images[index] = image.clone();
            if let Some(mut surface) = materials.get_mut(&surfaces[index]) {
                surface.source = image.clone();
                surface.sampling = image.clone();
            }
        }
        // Draws pick the source per layer. Masks are shared by every layer,
        // including the materials cloned from these templates before the switch.
        if changes.contains_key(&0) || changes.contains_key(&1) {
            for id in surfaces
                .iter()
                .chain(layers.values().map(|layer| &layer.material))
            {
                if let Some(mut surface) = materials.get_mut(id) {
                    surface.frame_mask = images[0].clone();
                    surface.color_mask = images[1].clone();
                }
            }
        }
    }
    fn load(
        spec: &DialogueArt,
        font: &BitmapFont,
        files: &resonance_content::prepared::Files,
        materials: &mut Assets<Surface>,
        image_assets: &mut Assets<Image>,
        formats: bevy::image::CompressedImageFormats,
    ) -> Result<Self> {
        let read = |path: &str| Ok(files.read(path)?.to_vec());
        let images = dialogue_textures(spec, font)
            .enumerate()
            .map(|(index, (path, size))| {
                Ok(image_assets.add(dialogue_image(index, path, size, formats, &read)?))
            })
            .collect::<Result<Vec<_>>>()?;
        let surfaces = dialogue_surfaces(&images, materials);
        Ok(Self {
            images,
            surfaces,
            ..Default::default()
        })
    }
    pub(super) fn prepare(&mut self, commands: &mut Commands, materials: &mut Assets<Surface>) {
        let Self {
            surfaces, layers, ..
        } = self;
        for slot in 0..DIALOGUE_SLOTS {
            for (index, texture) in layer::TEXTURES.into_iter().enumerate() {
                if layers.contains_key(&(slot, index)) {
                    continue;
                }
                let mut template = materials.get(&surfaces[texture]).unwrap().clone();
                // Only sliced windows need sample-frequency masking. Bitmap text
                // and cursors retain pixel-center sampling, even on MSAA UI cameras.
                template.interpolation = if index < layer::FONT {
                    UiInterpolation::Sample
                } else {
                    UiInterpolation::Center
                };
                let material = materials.add(template);
                layers.insert(
                    (slot, index),
                    Layer::new(
                        material,
                        10. + f32::from(slot) * 20. + index as f32,
                        commands,
                    ),
                );
            }
        }
    }
    pub(super) fn entities(&self) -> impl Iterator<Item = Entity> + '_ {
        self.layers.values().map(|layer| layer.entity)
    }

    pub(super) fn hide(&mut self, commands: &mut Commands) {
        for layer in self.layers.values_mut() {
            layer.show(false, commands);
        }
        self.head_heights.clear();
        self.choice_trail = Default::default();
    }
    pub(super) fn despawn(self, world: &mut World) {
        for entity in self.entities() {
            resident::retire(world, entity);
        }
    }
}

struct DialogueEndpoint<'a> {
    players: &'a BTreeMap<u8, DialoguePlayer>,
    camera: Option<DialogueCamera<'a>>,
    alpha: f32,
}

enum DialogueUi<'a> {
    Menu(&'a menu::MenuArtwork),
    // Use the dialogue document's own cursor and motion without loading the entire menu.
    Standalone(&'a crate::input_icons::Prepared),
}

struct DialogueDraw<'a> {
    resolution: super::Resolution,
    attached_positions: &'a BTreeMap<i32, Vec3>,
    font: &'a BitmapFont,
    spec: &'a DialogueArt,
    overlay: &'a mut DialogueOverlay,
    ui: DialogueUi<'a>,
}
// Menu and dialogue cursors use the same canvas pixels and shadow.
enum Cursor {
    Hand(u8),
    Trail(f32),
}
impl Cursor {
    fn draw(
        self,
        [x, y]: [f32; 2],
        [w, h]: [f32; 2],
        mut quad: impl FnMut([f32; 4], [f32; 4], [f32; 4]),
    ) {
        let uv = [0., 0., w, h];
        let alpha = match self {
            Self::Trail(alpha) => alpha,
            Self::Hand(alpha) => {
                quad(
                    [x + 8. - w, y + 12., x + 8., y + 12. + h],
                    uv,
                    [0., 0., 0., f32::from(alpha >> 1) / 255.],
                );
                f32::from(alpha) / 255.
            }
        };
        quad(
            [x + 4. - w, y + 8., x + 4., y + 8. + h],
            uv,
            [1., 1., 1., alpha],
        );
    }
}

fn speaker(request: &Dialogue) -> impl Iterator<Item = char> + '_ {
    request
        .speaker
        .tokens
        .iter()
        .filter_map(|token| match token {
            TextToken::Text { text } => Some(text.as_str()),
            _ => None,
        })
        .flat_map(str::chars)
}

type DialogueBatches = [Batch; layer::TEXTURES.len()];

struct Placement {
    committed_rect: [f32; 4],
    next_rect: [f32; 4],
    rect: [f32; 4],
    pointer: Option<[f32; 2]>,
    above: bool,
}

struct DialoguePaint<'a> {
    viewport: DialogueViewport<'a>,
    attached: &'a BTreeMap<i32, Vec3>,
    font: &'a BitmapFont,
    spec: &'a DialogueArt,
    menu: Option<&'a menu::MenuArtwork>,
    input: &'a crate::input_icons::Atlas,
    preferences: Option<&'a resonance_content::menu_data::CustomizeSettings>,
    window: u8,
    cursor_size: [f32; 2],
    tick: u32,
    fraction: f32,
}
impl DialoguePaint<'_> {
    fn placement(
        &self,
        request: &Dialogue,
        player: &DialoguePlayer,
        camera: &DialogueCamera,
        next: Option<(&DialoguePlayer, &DialogueCamera)>,
        height: Option<f32>,
    ) -> Result<Placement> {
        let sample = |player: &DialoguePlayer, camera: &DialogueCamera| -> Result<_> {
            let (rect, pointer, above) = layout_with_camera(
                self.font,
                request,
                player,
                camera,
                self.attached,
                height,
                self.viewport,
            )?;
            let rect = player.opening_fraction().map_or(rect, |fraction| {
                let origin = pointer.unwrap_or([
                    rect[0] + ((rect[2] - rect[0]) / 2.).trunc(),
                    rect[1] + ((rect[3] - rect[1]) / 2.).trunc(),
                ]);
                expanding_rect(rect, origin, fraction)
            });
            Ok((rect, pointer, above))
        };
        let (committed_rect, mut pointer, above) = sample(player, camera)?;
        let mut next_rect = committed_rect;
        let mut rect = committed_rect;
        if let Some((next, next_camera)) = next
            && request
                .speaker_actor
                .is_none_or(|id| camera.continuous_speaker(next_camera, id))
        {
            let (target, target_pointer, target_above) = sample(next, next_camera)?;
            if above == target_above {
                next_rect = target;
                rect = std::array::from_fn(|i| rect[i].lerp(next_rect[i], self.fraction));
                if let (Some(from), Some(to)) = (pointer, target_pointer) {
                    pointer = Some(std::array::from_fn(|i| {
                        from[i] + (to[i] - from[i]) * self.fraction
                    }));
                }
            }
        }

        Ok(Placement {
            committed_rect,
            next_rect,
            rect,
            pointer,
            above,
        })
    }
    fn text(
        &self,
        batches: &mut DialogueBatches,
        request: &Dialogue,
        player: &DialoguePlayer,
        next: Option<&DialoguePlayer>,
        rect: [f32; 4],
        selection: Option<&Selection>,
    ) -> Result<()> {
        let [left, top, ..] = rect;
        let (mut x, mut y) = (left, top);
        let mut number_highlight = None;
        for (index, glyph) in player
            .current()
            .glyphs
            .iter()
            .take(player.visible)
            .enumerate()
        {
            if glyph.character == '\n' {
                x = left;
                y += 25.;
                continue;
            }
            let alpha = f32::from(player.glyph_alpha(index));
            let opacity = next.map_or(alpha, |next| {
                alpha + (f32::from(next.glyph_alpha(index)) - alpha) * self.fraction
            }) / 255.;
            if let Some(id) = glyph.input_glyph {
                let keymap = self.preferences.map_or(&DEFAULT_UI.keymap, |p| &p.keymap);
                for prompt in crate::input_icons::controller_quads(
                    self.input,
                    keymap,
                    usize::from(id),
                    [x, y, x + DIALOGUE_INPUT_SIZE, y + DIALOGUE_INPUT_SIZE],
                    self.tick % 40 < 20,
                    self.menu
                        .map_or(crate::input_icons::PromptDevice::Keyboard, |m| {
                            m.prompt_device()
                        }),
                )? {
                    batches[layer::INPUT].quad(
                        prompt.rect,
                        glyph_uv(prompt.uv),
                        [1., 1., 1., opacity],
                    );
                }
                x += DIALOGUE_INPUT_SIZE;
                continue;
            }
            let spec = self
                .font
                .glyphs
                .get(&glyph.character)
                .with_context(|| format!("uncooked dialogue glyph {:?}", glyph.character))?;
            let crop = self.viewport.widths.get(&glyph.character).copied();
            let advance = body_advance(glyph.character, spec.advance, crop);
            let width = if crop.is_some() {
                advance
            } else {
                body_glyph_width(glyph.character)
            };
            if let Some(Selection::Number(number)) = selection
                && let Some(range) = &player.current().number
                && index + 1 + usize::from(number.place) == range.end
            {
                number_highlight = Some([x, y, x + advance, y + 25.]);
            }
            let [r, g, b] = glyph.color.map(|c| f32::from(c) / 255.);
            batches[layer::FONT].quad(
                [x, y, x + width, y + 25.],
                dialogue_uv(spec.rect, crop),
                [r, g, b, opacity],
            );
            x += advance;
        }
        let [inset, rise, name_height] = match self.viewport.canvas_scale() {
            Some([sx, sy]) => [7. / sx, 28. / sy, 21. / sy],
            None => [6., 24., 18.],
        };
        x = left - inset;
        let name_top = self.viewport.frame_rect(rect)[1] - rise;
        for character in speaker(request).filter(|_| player.opening_fraction().is_none()) {
            let spec = self
                .font
                .glyphs
                .get(&character)
                .context("uncooked speaker-name glyph")?;
            let crop = self.viewport.widths.get(&character).copied();
            let scale = self.spec.layout.speaker_width;
            let (width, advance) = match crop {
                Some(w) => {
                    let width = proportional_width(w, scale);
                    (width, width)
                }
                None => (
                    spec.advance as f32 * scale,
                    (spec.advance as f32 - 3.) * scale,
                ),
            };
            batches[layer::FONT].quad(
                [x, name_top, x + width, name_top + name_height],
                dialogue_uv(spec.rect, crop),
                [1.; 4],
            );
            x += advance;
        }
        if let Some(rect) = number_highlight {
            batches[layer::FONT].quad(rect, [0.5; 4], [0.5, 0.625, 1., 0.5]);
        }
        Ok(())
    }
    fn line_selection(
        &self,
        batches: &mut DialogueBatches,
        choice_trail: &mut crate::choice_cursor::Trail,
        line: u8,
        placement: Placement,
    ) {
        use crate::choice_cursor::{drawing_y, overlay_rect as overlay};
        let Placement {
            committed_rect,
            next_rect,
            rect,
            ..
        } = placement;
        let fraction = self.fraction;
        let [left, top, ..] = rect;
        let row = f32::from(line) * 25.;
        let y = drawing_y(top + row);
        let highlight = &mut batches[layer::FONT];
        let mut style = self.spec.selection.clone();
        style.mode = self.window;
        let cursor = self.menu.map(|m| m.cursor_style(self.window));
        if let Some(cursor) = cursor {
            [style.bob_amplitude, style.bob_step] = cursor.cursor_motion;
        }
        style.color = self.preferences.map_or(style.color, |p| p.colors.selection);
        let mut color = style.color.map(|v| f32::from(v) / 255.);
        color[3] = f32::from(u16::from(style.color[3]) * 128 / 255) / 255.;
        if style.mode == 0 {
            highlight.quad(overlay([left, y + 24., rect[2], y + 26.]), [0.5; 4], color);
        } else {
            // Draw nine one-pixel highlight rows over the text.
            for (row, offset) in style.row_offsets.into_iter().enumerate() {
                let offset = f32::from(offset);
                let top = y + 10. + row as f32 - 0.5;
                highlight.quad(
                    overlay([left + 8. - offset, top, rect[2] - 8. + offset, top + 1.]),
                    [0.5; 4],
                    color,
                );
            }
        }

        let position = |rect: [f32; 4], tick| {
            let bob = super::choice_cursor::bob(&style, tick);
            let y = drawing_y(rect[1] + row);
            Vec2::new(rect[0] + bob, y - bob)
        };
        let current = position(committed_rect, self.tick);
        let next_tick = self.tick.wrapping_add(1);
        let next = position(next_rect, next_tick);
        let mut image = |kind: Cursor, at| {
            kind.draw(at, self.cursor_size, |rect, uv, color| {
                batches[layer::CURSOR].quad(overlay(rect), uv, color);
            });
        };
        let strength = cursor.map_or(0, |c| c.cursor_trail_alpha);
        let slots = choice_trail.slots(self.tick, current.as_ivec2().to_array(), strength);
        let mut predicted_trail = *choice_trail;
        let next_slots = predicted_trail.slots(next_tick, next.as_ivec2().to_array(), strength);
        for ((from, a), (to, b)) in slots.into_iter().zip(next_slots) {
            let alpha = a.lerp(b, fraction);
            if alpha == 0. {
                continue;
            }
            let at = std::array::from_fn(|i| (from[i] as f32).lerp(to[i] as f32, fraction));
            image(Cursor::Trail(alpha), at);
        }
        image(Cursor::Hand(255), current.lerp(next, fraction).to_array());
    }
}

impl DialogueDraw<'_> {
    #[allow(clippy::too_many_arguments)]
    fn render(
        &mut self,
        world: &resonance_events::GameWorld,
        dialogue: &BTreeMap<u8, DialoguePlayer>,
        camera: DialogueCamera,
        future: Option<DialogueEndpoint>,
        presentation_tick: u32,
        heads: &BTreeMap<i32, Vec3>,
        commands: &mut Commands,
        materials: &mut Assets<Surface>,
    ) -> Result<()> {
        let DialogueOverlay {
            images,
            layers,
            head_heights,
            choice_trail,
            ..
        } = &mut *self.overlay;
        let (menu, input_atlas, input_image) = match self.ui {
            DialogueUi::Menu(menu) => (Some(menu), menu.input_atlas(), menu.input_image()),
            DialogueUi::Standalone(inputs) => (None, inputs.atlas.as_ref(), &inputs.image),
        };
        let viewport = DialogueViewport {
            resolution: self.resolution,
            layout: self.spec.layout,
            widths: &self.spec.glyph_widths,
        };
        let preferences = world.party.as_ref().map(|p| &p.settings.preferences);
        let window = preferences.map_or(self.spec.selection.mode, |p| p.window);
        // Framed widescreen windows tile a continuous backing at one
        // texel per pixel on the 1280×720 canvas.
        let fill_scale = viewport.canvas_scale().filter(|_| window != 0);
        let fill = preferences.map_or(7, |p| {
            if p.window == 0 && p.background == 5 {
                8
            } else {
                usize::from(p.background) + 2
            }
        });
        let cursor = menu.and_then(|m| m.choice_cursor(window));
        let cursor_size = cursor.map_or(
            [self.spec.cursor.width, self.spec.cursor.height],
            |(_, size)| size,
        );

        let paint = DialoguePaint {
            viewport,
            attached: self.attached_positions,
            font: self.font,
            spec: self.spec,
            menu,
            input: input_atlas,
            preferences,
            window,
            cursor_size: cursor_size.map(|n| n as f32),
            tick: presentation_tick,
            fraction: future.as_ref().map_or(0., |f| f.alpha),
        };
        // Reuse the same CPU buffers for every speaker in this frame.
        let mut batches = DialogueBatches::default();
        let mut used = [[false; layer::TEXTURES.len()]; DIALOGUE_SLOTS as usize];
        head_heights.retain(|operation, _| {
            world
                .dialogue
                .values()
                .any(|d| d.operation.id() == *operation)
        });
        for request in world.dialogue.values() {
            if let Some(id) = request.speaker_actor
                && let Some(head) = heads.get(&id)
                && let Some(position) = camera.speaker_position(id, self.attached_positions)
            {
                // Measure once so animated head motion does not move the box.
                head_heights
                    .entry(request.operation.id())
                    .or_insert(((*head - position).dot(camera.up)).trunc() + HEAD_ANCHOR_PADDING);
            }
        }
        for (&slot, player) in dialogue {
            let Some(request) = displayed_dialogue(player, world.dialogue.get(&slot)) else {
                continue;
            };
            // Glyph opacity can interpolate across a camera cut. The box itself
            // must also remain attached to the same actor on the same side.
            let next = future.as_ref().and_then(|endpoint| {
                let next = endpoint.players.get(&slot)?;
                (next.operation.id() == player.operation.id() && next.page == player.page)
                    .then_some((next, endpoint))
            });

            let placement = paint.placement(
                request,
                player,
                &camera,
                next.and_then(|(player, endpoint)| Some((player, endpoint.camera.as_ref()?))),
                head_heights.get(&request.operation.id()).copied(),
            )?;
            let Placement {
                rect,
                pointer,
                above,
                ..
            } = placement;
            let opening = player.opening_fraction();
            let frame_rect = viewport.frame_rect(rect);
            for batch in &mut batches {
                batch.clear();
            }
            if request.flags & flags::FRAMELESS == 0 {
                let name_width = speaker(request).next().map(|_| {
                    speaker(request)
                        .filter_map(|c| {
                            let glyph = self.font.glyphs.get(&c)?;
                            Some(match viewport.widths.get(&c) {
                                Some(width) => f32::from(width / 3),
                                None => (glyph.advance as f32 - 3.) * viewport.layout.speaker_width,
                            })
                        })
                        .sum()
                });
                frame(
                    &mut batches,
                    frame_rect,
                    name_width,
                    pointer.filter(|_| opening.is_none()),
                    (request.flags & !flags::PLACEMENT)
                        | if above { flags::ABOVE } else { flags::BELOW },
                    preferences,
                    fill_scale,
                );
            }
            // Cut out the underlying layers for windows whose translucent
            // ornaments own their pixels.
            let mask = Coverage::masks(&batches, self.spec, opening.is_some())?;
            let choice = world.choices.get(&slot);
            let selection = choice
                .filter(|choice| {
                    player.fully_revealed()
                        && (player.accepts_input() || !choice.operation.is_pending())
                })
                .map(|choice| &choice.selection);
            paint.text(
                &mut batches,
                request,
                player,
                next.map(|(p, _)| p),
                rect,
                selection,
            )?;
            if let Some(Selection::Lines(lines)) = selection
                && player.page + 1 == player.pages.len()
            {
                paint.line_selection(&mut batches, choice_trail, lines.selected_line, placement);
            }
            if !player.persistent
                && player.fully_revealed()
                && player.accepts_input()
                && request.flags & flags::FRAMELESS == 0
                && (player.page + 1 < player.pages.len()
                    || request.flags & flags::TIMED == 0
                        && !choice.is_some_and(|c| c.operation.is_pending()))
            {
                // Add the pulsing icon after the frame masks so the tail shows through it.
                let bottom = frame_rect[3];
                let pulse = |tick| {
                    let phase = (tick % 90) as f32 * 4.0f32.to_radians();
                    (phase.sin().abs() * 255.).trunc() / 255.
                };
                let opacity = pulse(presentation_tick);
                let opacity = future.as_ref().map_or(opacity, |endpoint| {
                    opacity + (pulse(presentation_tick.wrapping_add(1)) - opacity) * endpoint.alpha
                });
                batches[layer::TOP_FRAME].quad(
                    [rect[2] - 28., bottom, rect[2] - 4., bottom + 24.],
                    if preferences.is_some_and(|s| s.window == 2) {
                        [112., 176., 136., 200.]
                    } else {
                        [224., 120., 248., 144.]
                    },
                    [1., 1., 1., opacity],
                );
            }
            for (index, batch) in batches.iter_mut().enumerate() {
                if opening.is_some() {
                    for color in &mut batch.colors {
                        color[3] = (color[3] * 128.).trunc() / 255.;
                    }
                }
                if batch.positions.is_empty() {
                    continue;
                }
                let key = (slot, index);
                // Cutting away the widescreen backing under filtered edges exposes the scene.
                let coverage = if fill_scale.is_some() {
                    Coverage::default()
                } else {
                    mask(index)
                };
                let (source, size) = match index {
                    layer::CURSOR => cursor.unwrap_or((&images[CURSOR_ATLAS], cursor_size)),
                    layer::INPUT => (input_image, input_atlas.size),
                    layer::FONT => (&images[FONT_ATLAS], [self.font.width, self.font.height]),
                    _ => {
                        let atlas = if matches!(index, layer::FILL | layer::BEVEL) {
                            fill
                        } else {
                            layer::TEXTURES[index]
                        };
                        let texture = &self.spec.textures[atlas];
                        (&images[atlas], [texture.width, texture.height])
                    }
                };
                let layer = layers
                    .get_mut(&key)
                    .context("dialogue layer was not prepared")?;
                used[usize::from(slot)][index] = true;
                let material = materials
                    .get(&layer.material)
                    .context("dialogue layer material was removed")?;
                let sampling = if index == layer::FILL && fill_scale.is_some() {
                    // The frame atlas already uses linear repeat sampling.
                    &images[layer::TEXTURES[layer::FRAME]]
                } else {
                    source
                };
                if material.coverage != coverage
                    || material.source != *source
                    || material.sampling != *sampling
                {
                    let mut material = materials.get_mut(&layer.material).unwrap();
                    material.coverage = coverage;
                    material.source = source.clone();
                    material.sampling = sampling.clone();
                }
                for position in &mut batch.positions {
                    position[0] *= self.spec.layout.scale[0];
                    position[1] *= self.spec.layout.scale[1];
                }
                layer.publish_ref(batch, size, commands);
            }
        }
        for (&(slot, index), layer) in layers.iter_mut() {
            if !used[usize::from(slot)][index] {
                layer.show(false, commands);
            }
        }
        Ok(())
    }
}

struct DialogueCamera<'a> {
    world: &'a resonance_events::GameWorld,
    transform: Option<Transform>,
    fov_degrees: f32,
    up: Vec3,
}
impl<'a> DialogueCamera<'a> {
    fn continuous_speaker(&self, next: &Self, id: i32) -> bool {
        match (self.world.actors.get(&id), next.world.actors.get(&id)) {
            (Some(a), Some(b)) => crate::field_view::prediction::continuous_actor(a, b),
            (None, None) => true,
            _ => false,
        }
    }

    fn speaker_position(&self, id: i32, attached: &BTreeMap<i32, Vec3>) -> Option<Vec3> {
        let actor = self.world.field_model_actor(id)?;
        Some(attached.get(&id).copied().unwrap_or_else(|| {
            if self.world.battle_event.is_some() {
                Vec3::from_array(resonance_events::battle_event::actor_position(actor))
            } else {
                Vec3::from_array(actor.field_model_pose().position)
            }
        }))
    }

    fn field(world: &'a resonance_events::GameWorld) -> Self {
        Self {
            world,
            transform: world
                .field_camera
                .as_ref()
                .map(super::field_view::camera_transform),
            fov_degrees: world
                .field_camera
                .as_ref()
                .map_or(0., |camera| camera.fov_degrees()),
            up: Vec3::Z,
        }
    }
    fn battle(
        world: &'a resonance_events::GameWorld,
        frame: &resonance_battle::BattleFrame,
    ) -> Result<Self> {
        let camera = frame.camera.context("battle dialogue has no camera")?;
        Ok(Self {
            world,
            transform: Some(crate::battle::camera_transform(camera)),
            fov_degrees: frame.vertical_fov_degrees(),
            up: Vec3::Y,
        })
    }
}

pub(super) fn subtitles(
    mut commands: Commands,
    playback: (
        Res<super::movie::Playback>,
        Option<Res<super::new_game::Session>>,
    ),
    sinks: Query<&super::audio_output::Sink>,
    mut art: Option<ResMut<Artwork>>,
    images: Res<Assets<Image>>,

    mut failures: super::field_view::Failures,
) {
    let (movie, session) = playback;
    let Some(art) = &mut art else {
        return;
    };
    let position = movie
        .audio_sink(&sinks)
        .map(super::audio_output::Sink::position);
    let frame = movie.timeline_frame(position);
    let story = !movie.subtitles.is_empty();
    let enabled = session
        .as_ref()
        .and_then(|s| s.field().events.world.party.as_ref())
        .is_none_or(|p| p.settings.preferences.movie_subtitles);
    let ready = art.ready(&images);
    let Artwork {
        font, spec, hud, ..
    } = &mut **art;
    let subtitle_layer = hud.as_mut().map(|hud| &mut hud.subtitle);
    let cue = frame.filter(|_| story && enabled).and_then(|frame| {
        // Subtitle cue frames are one-based; the decoded movie frame is zero-based.
        movie
            .subtitles
            .iter()
            .rev()
            .find(|cue| cue.frame <= frame + 1)
    });
    if cue.is_none() || !ready {
        if let Some(layer) = subtitle_layer {
            layer.show(false, &mut commands);
        }
        return;
    }
    draw_subtitle(
        cue.unwrap(),
        font,
        &spec.glyph_widths,
        subtitle_layer,
        &mut commands,
        &mut failures,
    );
}

fn draw_subtitle(
    cue: &resonance_content::font::SubtitleCue,
    font: &BitmapFont,
    widths: &std::collections::BTreeMap<char, u16>,
    mut layer: Option<&mut Layer>,
    commands: &mut Commands,
    failures: &mut super::field_view::Failures,
) {
    let result = (|| -> Result<()> {
        let mut batch = Batch::default();
        for line in &cue.lines {
            let [mut x, y] = line.position;
            for character in line.text.chars() {
                let glyph = font
                    .glyphs
                    .get(&character)
                    .with_context(|| format!("uncooked subtitle glyph {character:?}"))?;
                if let Some([width, height]) = line.widescreen_glyph_size {
                    let crop = widths.get(&character).copied();
                    let advance = (f32::from(crop.unwrap_or(48)) * f32::from(width) / 48.).trunc();
                    let left = 320. + (x - 640.) * (2. / 3.);
                    batch.quad(
                        [
                            left,
                            y * (2. / 3.),
                            left + advance * (2. / 3.),
                            (y + f32::from(height)) * (2. / 3.),
                        ],
                        dialogue_uv(glyph.rect, crop),
                        [1.; 4],
                    );
                    x += advance;
                } else {
                    let (width, scale) = if resonance_content::font::is_single_byte(character) {
                        (18., 18. / 17.)
                    } else {
                        (25., 1.)
                    };
                    batch.quad([x, y, x + width, y + 25.], glyph_uv(glyph.rect), [1.; 4]);
                    x += (glyph.advance as f32 * scale).trunc() - 1.;
                }
            }
        }
        if batch.is_empty() {
            if let Some(layer) = layer.as_mut() {
                layer.show(false, commands);
            }
            return Ok(());
        }
        let layer = layer.as_mut().context("subtitle layer was not prepared")?;
        layer.publish_ref(&batch, [font.width, font.height], commands);
        Ok(())
    })();
    if let Err(error) = result {
        if let Some(layer) = layer {
            layer.show(false, commands);
        }
        failures.skip("movie subtitle rendering", error);
    }
}
fn glyph_uv([x, y, width, height]: [u32; 4]) -> [f32; 4] {
    [
        x as f32,
        y as f32,
        x as f32 + width as f32,
        y as f32 + height as f32,
    ]
}
const POINTER_REACH: f32 = 36.;
const FRAME_MARGIN: f32 = 41.;
const HEAD_ANCHOR_PADDING: f32 = 30.;

/// Expand the box from its speaker attachment while keeping frame slices
/// full-size. Text and the speech pointer appear after expansion.
fn expanding_rect(rect: [f32; 4], origin: [f32; 2], fraction: f32) -> [f32; 4] {
    let half = [
        ((rect[2] - rect[0]) / 2.).trunc(),
        ((rect[3] - rect[1]) / 2.).trunc(),
    ];
    let center: [f32; 2] =
        std::array::from_fn(|i| (origin[i] + (rect[i] + half[i] - origin[i]) * fraction).trunc());
    [
        (center[0] - half[0] * fraction).trunc(),
        (center[1] - half[1] * fraction).trunc(),
        (center[0] + half[0] * fraction).trunc(),
        (center[1] + half[1] * fraction).trunc(),
    ]
}

fn scene_ndc(
    camera: &Transform,
    fov_degrees: f32,
    point: Vec3,
    resolution: super::Resolution,
) -> Vec3 {
    let projection =
        bevy::math::proj::perspective(fov_degrees.to_radians(), resolution.aspect(), 100., 40000.);
    projection.project_point3(camera.to_matrix().inverse().transform_point3(point))
}

/// Apply the fixed pixels' rounding error to the continuously projected point.
fn pixel_aligned_position(from: Vec2, to: Vec2, shown: Vec2, fraction: f32) -> Vec2 {
    if fraction <= 0. {
        from.trunc()
    } else if fraction >= 1. {
        to.trunc()
    } else {
        shown + (from.trunc() - from).lerp(to.trunc() - to, fraction)
    }
}

// The 640×448 scene sits inside the 640×480 overlay.
fn scene_ui_point(ndc: Vec3, resolution: super::Resolution) -> Vec2 {
    let ui = resolution.ui_size();
    Vec2::new(
        320. + ui.x * 0.5 * ndc.x,
        240. - ui.y * 0.5 + ui.y * (224. / 480.) * (1. - ndc.y),
    )
}

fn project_dialogue_point(
    camera: &Transform,
    fov_degrees: f32,
    point: Vec3,
    resolution: super::Resolution,
) -> [f32; 2] {
    let ndc = scene_ndc(camera, fov_degrees, point, resolution);
    if resolution == super::Resolution::default() {
        return [
            (320. * (ndc.x + 1.)).round().clamp(0., 640.),
            (224. * (1. - ndc.y)).round().clamp(0., 480.),
        ];
    }
    let [x, y] = scene_ui_point(ndc, resolution).to_array();
    [x.round().clamp(0., 640.), y.round().clamp(0., 480.)]
}

// Map 1280×720 canvas pixels to the centred, Y-up UI mesh. At 16:9 this
// spans the overlay. Other aspects keep the same scale and centre.
fn widescreen_mesh_position([x, y]: [f32; 2]) -> [f32; 2] {
    [(x - 640.) / 1.5, (360. - y) / 1.5]
}

#[derive(Clone, Copy)]
struct DialogueViewport<'a> {
    resolution: super::Resolution,
    layout: DialogueLayout,
    widths: &'a BTreeMap<char, u16>,
}
impl DialogueViewport<'_> {
    fn canvas_scale(self) -> Option<[f32; 2]> {
        self.layout
            .widescreen
            .then(|| self.layout.scale.map(|s| s * 1.5))
    }

    // Center in integer canvas pixels. Recover the original extent before
    // halving it so fractional layout units cannot move the frame a pixel.
    fn half_extent(self, size: f32, axis: usize) -> f32 {
        match self.canvas_scale() {
            Some(scale) => ((size * scale[axis]).round() * 0.5).trunc() / scale[axis],
            None => (size * 0.5).trunc(),
        }
    }

    fn frame_rect(self, [left, top, right, bottom]: [f32; 4]) -> [f32; 4] {
        let minimum = self.canvas_scale().map_or(48., |[_, sy]| 57. / sy);
        let height = bottom - top;
        if height < minimum {
            let y = top + self.half_extent(height, 1) - self.half_extent(minimum, 1);
            [left, y, right, y + minimum]
        } else {
            [left, top, right, bottom]
        }
    }

    fn canvas(self, [x, y]: [f32; 2]) -> [f32; 2] {
        if self.layout.widescreen {
            let [x, y] = widescreen_mesh_position([x, y]);
            self.local([320. + x, 240. - y])
        } else {
            self.local([x, y])
        }
    }

    fn grid(self, grid: i32) -> [f32; 2] {
        if !(0..=8).contains(&grid) {
            return [320., 240.];
        }
        let step = if self.layout.widescreen {
            [213., 120.]
        } else {
            [106., 80.]
        };
        self.canvas([
            step[0] * (2 * (grid % 3) + 1) as f32,
            step[1] * (2 * (grid / 3) + 1) as f32,
        ])
    }

    // The UI mesh origin is the centre of the 640×480 overlay.
    fn local(self, [x, y]: [f32; 2]) -> [f32; 2] {
        [
            320. + (x - 320.) / self.layout.scale[0],
            240. + (y - 240.) / self.layout.scale[1],
        ]
    }

    fn screen(self, [x, y]: [f32; 2]) -> [f32; 2] {
        [
            320. + (x - 320.) * self.layout.scale[0],
            240. + (y - 240.) * self.layout.scale[1],
        ]
    }
}

fn layout(
    font: &BitmapFont,
    request: &Dialogue,
    player: &DialoguePlayer,
    camera_world: &resonance_events::GameWorld,
    attached_positions: &BTreeMap<i32, Vec3>,
    head_height: Option<f32>,
    viewport: DialogueViewport<'_>,
) -> Result<([f32; 4], Option<[f32; 2]>)> {
    layout_with_camera(
        font,
        request,
        player,
        &DialogueCamera::field(camera_world),
        attached_positions,
        head_height,
        viewport,
    )
    .map(|([left, top, right, bottom], pointer, _)| {
        let [left, top] = viewport.screen([left, top]);
        let [right, bottom] = viewport.screen([right, bottom]);
        (
            [left, top, right, bottom],
            pointer.map(|p| viewport.screen(p)),
        )
    })
}

const DIALOGUE_INPUT_SIZE: f32 = 24.;

fn dialogue_dimensions(
    font: &BitmapFont,
    player: &DialoguePlayer,
    widths: &BTreeMap<char, u16>,
) -> Result<[f32; 2]> {
    let mut width = 0f32;
    let mut height = 25f32;
    for page in &player.pages {
        let mut x = 0f32;
        let mut lines = 1.;
        for (index, glyph) in page.glyphs.iter().enumerate() {
            if glyph.character == '\n' {
                width = width.max(x);
                x = 0.;
                // A trailing newline terminates the last row without adding an empty one.
                if index + 1 < page.glyphs.len() {
                    lines += 1.;
                }
            } else if glyph.input_glyph.is_some() {
                x += DIALOGUE_INPUT_SIZE;
            } else if let Some(width) = widths.get(&glyph.character) {
                x += proportional_width(*width, 1.);
            } else {
                // Box sizing retains control boundaries; glyph placement does not.
                let measured =
                    glyph.measured_character(page.glyphs.get(index + 1).map(|next| next.character));
                let advance = font
                    .glyphs
                    .get(&measured)
                    .with_context(|| format!("uncooked dialogue glyph {:?}", measured))?
                    .advance;
                x += body_advance(glyph.character, advance, None);
            }
        }
        width = width.max(x);
        height = height.max(lines * 25.);
    }
    Ok([width, height])
}

fn layout_with_camera(
    font: &BitmapFont,
    request: &Dialogue,
    player: &DialoguePlayer,
    camera: &DialogueCamera,
    attached_positions: &BTreeMap<i32, Vec3>,
    head_height: Option<f32>,
    viewport: DialogueViewport<'_>,
) -> Result<([f32; 4], Option<[f32; 2]>, bool)> {
    let wide = viewport.layout.widescreen;
    let unit_y = 1. / (1.5 * viewport.layout.scale[1]);
    let [width, height] = match request.dimensions {
        Some([w, h]) if wide => [
            f32::from(w) / (1.5 * viewport.layout.scale[0]),
            f32::from(h) * unit_y,
        ],
        Some(size) => size.map(f32::from),
        None => dialogue_dimensions(font, player, viewport.widths)?,
    };
    // Screen anchors remain usable without a scene camera.
    let project = |point, below| {
        camera.transform.as_ref().map_or([320., 240.], |transform| {
            if wide {
                let ndc = scene_ndc(transform, camera.fov_degrees, point, viewport.resolution);
                let pad = if below { 76. } else { 0. };
                return viewport.canvas([
                    (640. * (1. + ndc.x)).ceil().clamp(-pad, 1280. + pad),
                    (360. * (1. - ndc.y)).ceil().clamp(-pad, 720. + pad),
                ]);
            }
            viewport.local(project_dialogue_point(
                transform,
                camera.fov_degrees,
                point,
                viewport.resolution,
            ))
        })
    };
    let actor = request
        .speaker_actor
        .and_then(|id| camera.speaker_position(id, attached_positions));
    let mut pointer = actor
        .filter(|_| {
            request.flags & flags::POINTER != 0
                || matches!(request.anchor, DialogueAnchor::Actor(_))
        })
        .map(|position| project(position + camera.up * 80., false));
    let mut above = if wide && request.flags & flags::AUTO_SIDE != 0 {
        pointer.is_none_or(|[_, y]| y >= viewport.canvas([640., 284.])[1])
    } else {
        box_above_speaker(request.flags, pointer.map(|p| viewport.screen(p)))
    };
    let [left_margin, top_margin] = if wide {
        let [left, top] = viewport.canvas([137., 95.]);
        let edge = 320. - viewport.resolution.ui_size().x / 2.;
        [left.max(viewport.local([edge, 0.])[0] + FRAME_MARGIN), top]
    } else {
        viewport.local([0., 0.]).map(|v| v + FRAME_MARGIN)
    };
    let right_limit = (640. - left_margin - width).max(left_margin);
    let bottom_limit = (480. - top_margin - height).max(top_margin);
    let half_width = viewport.half_extent(width, 0);
    let half_height = viewport.half_extent(height, 1);
    let (mut left, mut top, clamp) = match request.anchor {
        DialogueAnchor::ScreenGrid(grid) => {
            let [x, y] = viewport.grid(grid);
            (x - half_width, y - half_height, true)
        }
        DialogueAnchor::Screen([x, y]) => {
            let [x, y] = if x == 0. && y == 0. {
                [320., 240.]
            } else {
                viewport.canvas([x, y])
            };
            (x - half_width, y - half_height, false)
        }
        DialogueAnchor::Actor(_) => {
            let head = actor.map_or([320., 240.], |position| {
                project(
                    position
                        + camera.up
                            * (head_height.unwrap_or(170.) + f32::from(request.height_offset)),
                    false,
                )
            });
            let mut upper_top = head[1] - height - if wide { 43. * unit_y } else { 24. };
            if above
                && request.flags & flags::FRAMELESS == 0
                && let Some((position, head_height)) = actor.zip(head_height)
            {
                // Keep the intended placement unless the visible tail intrudes
                // into the sampled head's screen-space clearance. Unmeasured
                // anchors, including battle dialogue, retain their placement.
                upper_top = upper_top.clamp(top_margin, bottom_limit);
                let head_y = project(
                    position + camera.up * (head_height - HEAD_ANCHOR_PADDING),
                    false,
                )[1];
                let frame_bottom = |top| viewport.frame_rect([0., top, width, top + height])[3];
                let tip_y = frame_bottom(upper_top) + POINTER_REACH;
                let correction = (tip_y - (head_y - viewport.layout.head_clearance)).max(0.);
                upper_top -= correction;
                // At the upper margin the pointer can reach the speaker.
                // Move below only if the window itself would cover their head.
                if upper_top < top_margin {
                    above = frame_bottom(top_margin) + 16. <= head_y;
                }
            }
            let [x, y] = actor.map_or([320., 240.], |position| {
                if above { head } else { project(position, true) }
            });
            if let Some(pointer) = &mut pointer {
                // Attached pointers share the box anchor's X. The torso-height
                // probe still selects whether the box belongs above or below.
                pointer[0] = x;
            }
            (
                x - half_width,
                if above {
                    upper_top
                } else if wide {
                    y + 38. * unit_y
                } else {
                    y + 32.
                },
                true,
            )
        }
    };
    if clamp {
        left = left.clamp(left_margin, right_limit);
        top = top.clamp(top_margin, bottom_limit);
    } else if wide {
        let [min_x, min_y] = viewport.canvas([96., 54.]);
        left = left.max(min_x);
        top = top.max(min_y);
    }
    if !wide {
        left = left.trunc();
        top = top.trunc();
    }
    Ok(([left, top, left + width, top + height], pointer, above))
}

fn box_above_speaker(flags: u16, pointer: Option<[f32; 2]>) -> bool {
    if flags & flags::AUTO_SIDE != 0 {
        pointer.is_none_or(|[_, y]| y >= 176.)
    } else {
        flags & flags::BELOW == 0 && flags & flags::ABOVE != 0
    }
}

/// Saved window style and pattern assembled from prepared frame slices.
fn frame(
    batch: &mut [Batch; layer::TEXTURES.len()],
    [x0, y0, x1, y1]: [f32; 4],
    name_width: Option<f32>,
    pointer: Option<[f32; 2]>,
    flags: u16,
    preferences: Option<&resonance_content::menu_data::CustomizeSettings>,
    fill_scale: Option<[f32; 2]>,
) {
    use layer::*;
    let style = preferences.unwrap_or(&DEFAULT_UI);
    let tint = if flags & flags::GREEN != 0 {
        style.colors.popup
    } else if flags & flags::RED != 0 {
        style.colors.choice
    } else {
        style.colors.dialogue
    };
    let [r, g, b, alpha] = tint;
    let rgb = [r, g, b];
    let color = |[r, g, b]: [u8; 3]| [r, g, b, alpha].map(|c| f32::from(c) / 255.);
    let fill = color(rgb);
    let light = color(rgb.map(|v| v.saturating_add(64)));
    let dark = color(rgb.map(|v| (v / 2).saturating_sub(64)));
    let plain = style.window == 0;
    // Frame styles share an atlas. Each background occupies a 32-pixel row.
    let row = [96., 208., 152.][usize::from(style.window)];
    let pattern = f32::from(style.background) * 32.;
    let white = [1.; 4];
    if let Some(width) = name_width {
        let tab = if plain {
            color(rgb.map(|v| v.saturating_add(128)))
        } else {
            white
        };
        let u = if style.window == 2 { 0. } else { 32. };
        let end = x0 + width;
        for (left, right, outline, overlay) in [
            (x0 - 24., x0 - 8., [80., 96.], [u, u + 16.]),
            (x0 - 8., end, [94., 96.], [u + 14., u + 18.]),
            (end, end + 16., [96., 112.], [u + 16., u + 32.]),
        ] {
            let rect = [left, y0 - 28., right, y0 + 4.];
            batch[TOP_FRAME].quad(rect, [outline[0], row, outline[1], row + 32.], tab);
            if !plain {
                batch[SPEAKER_FILL].quad(
                    rect,
                    [overlay[0], pattern, overlay[1], pattern + 32.],
                    fill,
                );
            }
        }
    }

    // Coverage masks the tab and pointer, including their transparent tips.
    // Corners own their one-pixel overlap with strips to avoid double blending.
    for (top, bottom, v) in [(y0 - 16., y0 + 8., row), (y1 - 8., y1 + 16., row + 24.)] {
        for (left, right, u) in [(x0 - 16., x0 + 8., 0.), (x1 - 8., x1 + 16., 24.)] {
            batch[CORNERS].quad([left, top, right, bottom], [u, v, u + 24., v + 24.], white);
        }
    }
    for (rect, u, v) in [
        ([x0 - 16., y0 + 7., x0, y1 - 8.], 64., row),
        ([x1 + 12., y0 + 7., x1 + 28., y1 - 8.], 64., row + 16.),
        ([x0 + 8., y0 - 16., x1 - 8., y0], 48., row),
        ([x0 + 8., y1 + 12., x1 - 8., y1 + 28.], 48., row + 16.),
    ] {
        batch[FRAME].quad(rect, [u, v, u + 16., v + 16.], white);
    }

    if let Some([x, _]) = pointer.filter(|[x, _]| x - 16. >= x0 && x + 16. <= x1) {
        let above = box_above_speaker(flags, pointer);
        let (top, bottom) = if above {
            (y1 + 12., y1 + POINTER_REACH)
        } else {
            (y0 - POINTER_REACH, y0 - 12.)
        };
        let rect = [x - 16., top, x + 16., bottom];
        let (a, b, tint) = if plain {
            let y = if style.background == 5 { 64. } else { pattern };
            if above {
                (y + 6., y + 30., dark)
            } else {
                (y + 24., y + 2., light)
            }
        } else {
            let (uv, a, b) = if above {
                ([112., row, 144., row + 24.], pattern, pattern + 24.)
            } else {
                ([144., row + 24., 176., row], pattern + 24., pattern)
            };
            batch[POINTER].quad(rect, uv, white);
            (a, b, fill)
        };
        batch[POINTER_FILL].quad(rect, [64., a, 96., b], tint);
    }
    let (w, h) = (x1 - x0, y1 - y0);
    // Widescreen backing includes 16 canvas pixels under each edge.
    let (dx, dy, mut uv) = match fill_scale {
        Some([sx, sy]) => (16. / sx, 16. / sy, [0., 0., w * sx + 32., h * sy + 32.]),
        None => (14., 14., [0., 0., w, h]),
    };
    if plain && style.background == 5 {
        uv = [0., 0., 32., 32.];
    }
    batch[FILL].quad([x0 - dx, y0 - dy, x1 + dx, y1 + dy], uv, fill);
    if plain {
        let [left, top, right, bottom] = [x0 - 14., y0 - 14., x1 + 14., y1 + 14.];
        for (rect, tint) in [
            ([left, top, right, top + 4.], light),
            ([left, bottom - 4., right, bottom], dark),
            ([left, top + 4., left + 4., bottom - 4.], light),
            ([right - 4., top + 4., right, bottom - 4.], dark),
        ] {
            batch[BEVEL].quad(rect, [0., 0., w * 2., h * 2.], tint);
        }
        let mid = color(rgb.map(|v| (u16::from(v) * 3 / 4) as u8));
        batch[FILL]
            .colors
            .copy_from_slice(&[fill, mid, color(rgb.map(|v| v / 2)), mid]);
    }
}

fn body_glyph_width(character: char) -> f32 {
    if resonance_content::font::is_single_byte(character) {
        21.
    } else {
        25.
    }
}

// Western glyphs occupy only the left part of a 48-texel cell. Round each
// advance on the source's 30-pixel line before mapping to the UI's 25 units.
fn proportional_width(width: u16, scale: f32) -> f32 {
    (f32::from(width) * (30. / 48.) * scale).trunc() * (25. / 30.)
}

fn dialogue_uv(rect: [u32; 4], crop: Option<u16>) -> [f32; 4] {
    let mut uv = glyph_uv(rect);
    if let Some(width) = crop {
        uv[2] = uv[0] + rect[2] as f32 * f32::from(width) / 48.;
    }
    uv
}

fn body_advance(character: char, advance: u32, crop: Option<u16>) -> f32 {
    match crop {
        Some(width) => proportional_width(width, 1.),
        None => (advance as f32 * (body_glyph_width(character) / 25.)).trunc(),
    }
}

/// Packed UI vertices retain atlas bounds and glyph coordinates independently of
/// the 3D surface stream. No Mesh asset or render-world repacking is involved.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct UiVertex {
    pub position: [f32; 3],
    pub uv: [f32; 2],
    pub pattern_uv: [f32; 2],
    pub color: [f32; 4],
    pub bounds: [f32; 4],
}
pub(crate) type UiGeometry = crate::materials::GeometryData<UiVertex>;
impl UiVertex {
    fn layout() -> VertexBufferLayout {
        VertexBufferLayout {
            array_stride: std::mem::size_of::<Self>() as u64,
            step_mode: VertexStepMode::Vertex,
            attributes: [
                (
                    0,
                    VertexFormat::Float32x3,
                    std::mem::offset_of!(Self, position),
                ),
                (2, VertexFormat::Float32x2, std::mem::offset_of!(Self, uv)),
                (
                    3,
                    VertexFormat::Float32x2,
                    std::mem::offset_of!(Self, pattern_uv),
                ),
                (
                    4,
                    VertexFormat::Float32x4,
                    std::mem::offset_of!(Self, color),
                ),
                (
                    5,
                    VertexFormat::Float32x4,
                    std::mem::offset_of!(Self, bounds),
                ),
            ]
            .into_iter()
            .map(|(shader_location, format, offset)| VertexAttribute {
                shader_location,
                format,
                offset: offset as u64,
            })
            .collect(),
        }
    }
}

#[derive(Default, Clone, PartialEq)]
struct Batch {
    positions: Vec<[f32; 3]>,
    uv: Vec<[f32; 2]>,
    /// Source cells before geometry clipping, keyed by the quad's first vertex.
    clipped_bounds: BTreeMap<usize, [f32; 4]>,
    pattern_uv: Vec<[f32; 2]>,
    colors: Vec<[f32; 4]>,
}
impl Batch {
    // All UI primitives are four corners in clockwise canvas order.
    const TRIANGLES: [usize; 6] = [0, 2, 1, 0, 3, 2];

    fn is_empty(&self) -> bool {
        self.positions.is_empty()
    }

    fn clear(&mut self) {
        self.positions.clear();
        self.uv.clear();
        self.clipped_bounds.clear();
        self.pattern_uv.clear();
        self.colors.clear();
    }

    fn translate_uv(&mut self, offset: [i16; 2]) {
        if offset != [0, 0] {
            let [x, y] = offset.map(f32::from);
            for uv in self.uv.iter_mut().chain(&mut self.pattern_uv) {
                uv[0] += x;
                uv[1] += y;
            }
            for [left, top, right, bottom] in self.clipped_bounds.values_mut() {
                *left += x;
                *right += x;
                *top += y;
                *bottom += y;
            }
        }
    }

    /// Geometry and color may move; changing glyphs, atlas frames and topology
    /// remain discrete so input speculation cannot morph unrelated UI content.
    fn interpolate(&mut self, next: &Self, alpha: f32) {
        if self.positions.len() != next.positions.len() || self.uv.len() != next.uv.len() {
            return;
        }
        for start in (0..self.positions.len()).step_by(4) {
            let end = (start + 4).min(self.positions.len());
            if self.uv[start..end] != next.uv[start..end] {
                continue;
            }
            for i in start..end {
                for axis in 0..3 {
                    self.positions[i][axis] +=
                        (next.positions[i][axis] - self.positions[i][axis]) * alpha;
                }
                for channel in 0..4 {
                    self.colors[i][channel] +=
                        (next.colors[i][channel] - self.colors[i][channel]) * alpha;
                }
            }
        }
    }

    /// Clip axis-aligned quads after composition, including their gradient colours.
    fn clip_vertical(&mut self, start: usize, top: f32, bottom: f32) {
        self.clip_axis::<1>(start, top, bottom);
    }

    fn clip_axis<const AXIS: usize>(&mut self, start: usize, first: f32, last: f32) {
        // Vertices run left to right in X and top to bottom (decreasing) in Y.
        let (low, high, edges) = if AXIS == 0 {
            (first, last, [(0, 1), (3, 2)])
        } else {
            (last, first, [(0, 3), (1, 2)])
        };
        for i in (start..self.positions.len()).step_by(4) {
            let from = self.positions[i][AXIS];
            let to = self.positions[i + 2][AXIS];
            if (AXIS == 1 && from <= to) || (AXIS == 0 && from >= to) {
                continue;
            }
            if from.min(to) < low || from.max(to) > high {
                self.clipped_bounds
                    .entry(i)
                    .or_insert_with(|| Self::uv_bounds(&self.uv[i..i + 4]));
            }
            for (a, b) in edges {
                let (uv0, uv1) = (self.uv[i + a], self.uv[i + b]);
                let (c0, c1) = (self.colors[i + a], self.colors[i + b]);
                for j in [i + a, i + b] {
                    let value = self.positions[j][AXIS].clamp(low, high);
                    let t = ((from - value) / (from - to)).clamp(0., 1.);
                    self.positions[j][AXIS] = value;
                    self.uv[j] = std::array::from_fn(|c| uv0[c] + (uv1[c] - uv0[c]) * t);
                    self.colors[j] = std::array::from_fn(|c| c0[c] + (c1[c] - c0[c]) * t);
                }
            }
        }
    }
    fn append(&mut self, other: Self) {
        let offset = self.positions.len();
        self.positions.extend(other.positions);
        self.uv.extend(other.uv);
        self.clipped_bounds.extend(
            other
                .clipped_bounds
                .into_iter()
                .map(|(first, bounds)| (first + offset, bounds)),
        );
        self.pattern_uv.extend(other.pattern_uv);
        self.colors.extend(other.colors);
    }
    fn quad(
        &mut self,
        [left, top, right, bottom]: [f32; 4],
        [u0, v0, u1, v1]: [f32; 4],
        color: [f32; 4],
    ) {
        self.positions.extend([
            [left - 320., 240. - top, 0.],
            [right - 320., 240. - top, 0.],
            [right - 320., 240. - bottom, 0.],
            [left - 320., 240. - bottom, 0.],
        ]);
        self.uv.extend([[u0, v0], [u1, v0], [u1, v1], [u0, v1]]);
        self.colors.extend([color; 4]);
    }
    fn uv_bounds(quad: &[[f32; 2]]) -> [f32; 4] {
        let lower: [f32; 2] = std::array::from_fn(|axis| {
            quad.iter().map(|uv| uv[axis]).fold(f32::INFINITY, f32::min)
        });
        let upper: [f32; 2] = std::array::from_fn(|axis| {
            quad.iter()
                .map(|uv| uv[axis])
                .fold(f32::NEG_INFINITY, f32::max)
        });
        [lower[0], lower[1], upper[0], upper[1]]
    }
    fn vertices(&self, [width, height]: [u32; 2]) -> impl Iterator<Item = UiVertex> + '_ {
        let normalize = move |uv: [f32; 2]| [uv[0] / width as f32, uv[1] / height as f32];
        debug_assert_eq!(self.positions.len() % 4, 0);
        self.positions
            .chunks_exact(4)
            .enumerate()
            .flat_map(move |(cell, positions)| {
                let first = cell * 4;
                // Keep the original UV bounds when clipping, so fragments never
                // sample an adjacent cell or change the slope of a glyph.
                let [left, top, right, bottom] = self
                    .clipped_bounds
                    .get(&first)
                    .copied()
                    .unwrap_or_else(|| Self::uv_bounds(&self.uv[first..first + 4]));
                let bounds = [
                    left / width as f32,
                    top / height as f32,
                    right / width as f32,
                    bottom / height as f32,
                ];
                let corners: [_; 4] = std::array::from_fn(|i| UiVertex {
                    position: positions[i],
                    uv: normalize(self.uv[first + i]),
                    pattern_uv: normalize(
                        self.pattern_uv.get(first + i).copied().unwrap_or_default(),
                    ),
                    color: self.colors[first + i],
                    bounds,
                });
                Self::TRIANGLES.map(|i| corners[i])
            })
    }

    fn geometry(&self, size: [u32; 2]) -> UiGeometry {
        let geometry = UiGeometry::default();
        geometry.replace(self.vertices(size));
        geometry
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        field_view::{Controls, RecoverField, advance_live},
        field_warm, menu_backdrop as backdrop,
        new_game::{FieldPackage, PreparedSkit, Session},
    };
    use bevy::ecs::system::RunSystemOnce;
    use resonance_content::{diagnostics::Diagnostics, library::Library};
    use resonance_game::{menu::Page, skit::Playback};
    use std::{
        path::Path,
        sync::{Arc, atomic::Ordering},
        time::Instant,
    };

    const UNUSED: &str = "missing-unused-menu-portrait.ktx2";
    const SELECTED: &str = "missing-selected-world-map.ktx2";
    const ESSENTIAL: &str = "missing-essential-dialogue.ktx2";
    const PORTRAIT: &str = "missing-active-skit.ktx2";

    // CPU preparation sees healthy pixels in the overlay. The AssetServer
    // opens only the base directory so each image fails independently.
    fn failure_overlay(root: &Path, overlay: &Path) -> Result<Library> {
        use resonance_content::preparation::JSON_LIMIT;
        resonance_content::library::init_mod(overlay)?;
        let base = Library::open(root, &[])?;
        let redirect = |path: &mut String, missing: &str| -> Result<()> {
            fs::copy(root.join(&*path), overlay.join(missing))?;
            *path = missing.to_owned();
            Ok(())
        };
        let mut menu: resonance_content::menu::document::Definition =
            base.snapshot().json("ui/menu.jsonc", JSON_LIMIT)?;
        for (role, missing) in [("sylvarant_map", SELECTED), ("kratos_portrait", UNUSED)] {
            redirect(&mut menu.images.get_mut(role).unwrap().image, missing)?;
        }
        let mut dialogue = base.document::<DialogueArt>(DialogueArt::PATH)?.clone();
        redirect(&mut dialogue.textures[0].path, ESSENTIAL)?;
        // Skit 600 opens with Lloyd's neutral pose.
        let portrait_path = "portraits/lloyd/neutral/portrait.jsonc";
        let mut portrait: serde_json::Value = base.snapshot().json(portrait_path, JSON_LIMIT)?;
        let image = &mut portrait["images"][0]["image"];
        let serde_json::Value::String(path) = image else {
            anyhow::bail!("missing portrait base")
        };
        redirect(path, PORTRAIT)?;
        for (path, bytes) in [
            ("ui/menu.jsonc", serde_json::to_vec(&menu)?),
            (DialogueArt::PATH, serde_json::to_vec(&dialogue)?),
            (portrait_path, serde_json::to_vec(&portrait)?),
        ] {
            let path = overlay.join(path);
            fs::create_dir_all(path.parent().unwrap())?;
            fs::write(path, bytes)?;
        }
        Library::open_paths(root, &[overlay.to_owned()])
    }

    fn failure_session(
        library: &Library,
        paranoid: bool,
    ) -> Result<(Session, Playback, resonance_events::Operation)> {
        let field = library.native_key::<resonance_content::field::document::Definition>(332)?;
        let package = Arc::new(FieldPackage::capture(
            library,
            &field,
            &mut Default::default(),
            || false,
            Diagnostics::new(paranoid),
        )?);
        let checkpoint = crate::test_support::field_checkpoint(&package.files)?;
        let mut session = Session::load_prepared(package, Some(checkpoint.clone()), None)?;
        session.audio = None;
        // Obtain the completion token of an actual script-owned preview.
        let words = [
            4u16, 0, 0, 0, 0x0200, 600, 0, 0x3000, 0x4000, 0x20ee, 0x20ff,
        ];
        let bytes = words
            .into_iter()
            .flat_map(u16::to_be_bytes)
            .collect::<Vec<_>>();
        let mut caller = resonance_events::EventRuntime::new(
            Arc::new(symphonia_script::Program::decode(&bytes)?),
            Arc::new(session.events().resources().clone()),
        )?;
        let request = caller
            .world
            .skit_request
            .take()
            .context("preview did not request skit")?;
        let completion = request.operation.clone();
        let selected = PreparedSkit::capture(
            session.files(),
            session.events().resources().clone(),
            request.key.clone(),
            session.audio_assets().clone(),
            session.events().skit_assets()?,
            || false,
        )?;
        let field = session.field_mut();
        field.events.world.skit_request = Some(request);
        field.activate_skit(selected.prepared)?;
        for _ in 0..300 {
            field.step(Default::default())?;
            let Some(playback) = &field.active_skit else {
                continue;
            };
            let Some(scene) = &playback.events.world.skit else {
                continue;
            };
            let Some(portrait) = scene.portraits.values().next() else {
                continue;
            };
            let catalog = playback.events.resources().skits.as_ref().unwrap();
            assert_eq!(
                catalog.portraits[&portrait.resource].images[0].image,
                PORTRAIT
            );
            let playback = field.active_skit.take().unwrap();
            session.reload(checkpoint)?;
            session.audio = None;
            return Ok((session, playback, completion));
        }
        anyhow::bail!("skit did not publish a portrait")
    }

    fn failure_app(root: &Path, session: Session) -> Result<(App, Handle<Image>, Handle<Image>)> {
        use crate::materials::TitleSurface;
        use bevy::image::CompressedImageFormats;
        let mut app = App::new();
        crate::texture::decoded_files(&mut app, root);
        app.add_plugins((
            MinimalPlugins,
            AssetPlugin {
                file_path: root.to_string_lossy().into_owned(),
                ..Default::default()
            },
        ))
        .init_asset::<Image>()
        .init_asset::<Mesh>()
        .init_asset::<Surface>()
        .init_asset::<WorldAsset>()
        .init_asset::<TitleSurface>()
        .init_asset::<backdrop::Material>()
        .register_asset_loader(crate::texture::Loader(CompressedImageFormats::NONE))
        .init_resource::<Controls>()
        .init_resource::<crate::display::Display>()
        .init_resource::<crate::scene::SampledImages>()
        .init_resource::<field_warm::Shared>()
        .init_resource::<crate::loading::Resident>()
        .add_message::<AppExit>();
        let world = app.world_mut();
        let mesh = world
            .resource_mut::<Assets<Mesh>>()
            .add(Rectangle::new(640., 480.));
        let image = world.resource_mut::<Assets<Image>>().add(Image::default());
        let material = world
            .resource_mut::<Assets<backdrop::Material>>()
            .add(backdrop::Material::visible(image));
        world.spawn((backdrop::Quad, Mesh2d(mesh), MeshMaterial2d(material)));
        let server = world.resource::<AssetServer>().clone();
        let field_art = crate::field_view::prepared_live_test_art(&session, &server);
        let files = session.files();
        let effects = world.resource_scope(|world, mut meshes: Mut<Assets<Mesh>>| {
            crate::field_effects::Artwork::load(
                session.field_assets(),
                &server,
                &mut meshes,
                &mut world.resource_mut::<Assets<TitleSurface>>(),
                &files,
                None,
            )
        })?;
        let mut images = world.remove_resource::<Assets<Image>>().unwrap();
        let mut materials = world.remove_resource::<Assets<Surface>>().unwrap();
        let mut art = Artwork::load_with(
            session.field_assets(),
            &server,
            &mut materials,
            &mut images,
            CompressedImageFormats::NONE,
            &files,
            &Resident::default(),
        )?;
        let [unused, map, skit] =
            [UNUSED, SELECTED, PORTRAIT].map(|path| server.load::<Image>(path));
        let essential = art.dialogue.images[0].clone();
        // Inject publication for the remaining images. Failures come from the real loader.
        for image in art
            .dialogue
            .images
            .iter()
            .chain(art.overlays.images())
            .chain(art.menu.images())
            .chain([&effects.flashback_mask])
        {
            if ![&unused, &essential, &map].contains(&image) {
                images.insert(image.id(), Image::default())?;
            }
        }
        art.prepare(&mut world.commands(), &mut materials);
        world.flush();
        world.insert_resource(images);
        world.insert_resource(materials);
        world.insert_resource(art);
        world.insert_resource(effects);
        world.insert_resource(field_art);
        world.insert_resource(session);
        crate::field_weapons::without_models_for_test(world);
        let start = Instant::now();
        while [&unused, &skit, &essential, &map].into_iter().any(|image| {
            !matches!(
                server.get_load_state(image.id()),
                Some(bevy::asset::LoadState::Failed(_))
            )
        }) {
            anyhow::ensure!(
                start.elapsed().as_secs() < 10,
                "missing image did not finish failing"
            );
            app.update();
            std::thread::yield_now();
        }
        Ok((app, essential, unused))
    }

    fn diagnostics(world: &mut World, paranoid: bool) -> Diagnostics {
        let log = Diagnostics::new(paranoid);
        world.insert_resource(crate::diagnostics::Diagnostics(log.clone()));
        log
    }
    fn field(world: &World) -> &FieldSession {
        world.resource::<Session>().field()
    }
    fn menu_art(world: &World) -> &menu::MenuArtwork {
        &world.resource::<Artwork>().menu
    }
    fn check_policy(world: &World, paranoid: bool) {
        assert_eq!(world.resource::<Messages<AppExit>>().is_empty(), !paranoid);
        assert_eq!(world.contains_resource::<RecoverField>(), !paranoid);
    }

    fn check_cold_start(
        world: &mut World,
        paranoid: bool,
        essential: Handle<Image>,
        unused: Handle<Image>,
    ) -> Result<Diagnostics> {
        let active = |world: &World| {
            world
                .resource::<crate::loading::Resident>()
                .active
                .load(Ordering::Acquire)
        };
        // Diagnose essential art before waiting for a GPU, then restore it.
        let log = diagnostics(world, paranoid);
        assert!(!field_warm::begin_test_startup(world));
        assert!(!active(world));
        check_policy(world, paranoid);
        world.remove_resource::<RecoverField>();
        assert_eq!(log.entries().len(), 1);
        assert_eq!(log.entries()[0].scope, "field essential artwork");
        world.resource_mut::<Messages<AppExit>>().clear();
        world
            .resource_mut::<Assets<Image>>()
            .insert(essential.id(), Image::default())?;
        let log = diagnostics(world, paranoid);
        assert!(
            !menu_art(world).ready(world.resource()),
            "fixture must fail the old global menu image gate"
        );
        assert!(field_warm::begin_test_startup(world));
        let draws: Vec<_> = world
            .query_filtered::<&MeshMaterial2d<Surface>, With<UiGeometry>>()
            .iter(world)
            .map(|material| material.0.clone())
            .collect();
        assert!(!draws.is_empty(), "startup must prepare actual UI draws");
        for (material, essential) in world.resource::<Artwork>().prepared_layers() {
            assert!(
                !essential || draws.contains(material),
                "startup must retain every essential UI material"
            );
        }
        let surfaces = world.resource::<Assets<Surface>>();
        for material in draws {
            let surface = surfaces.get(&material).unwrap();
            assert_ne!(surface.source.id(), unused.id());
            assert!(surface.images_ready(world.resource()));
        }
        assert!(!active(world));
        field_warm::complete_test_startup(world);
        assert!(active(world));
        Ok(log)
    }

    fn draw_menu(
        mut commands: Commands,
        mut art: ResMut<Artwork>,
        mut live: ResMut<Session>,
        images: Res<Assets<Image>>,
        server: Res<AssetServer>,
        mut failures: crate::field_view::Failures,
    ) {
        if let Err(error) = art.render_menu(
            live.field(),
            100,
            None,
            None,
            &mut commands,
            &images,
            &server,
        ) {
            failures.menu_page(live.field_mut(), error);
        }
    }

    fn check_optional_art(world: &mut World, paranoid: bool, log: &Diagnostics) -> Result<()> {
        let ready =
            |world: &World| menu_art(world).drawn_images_ready(world.resource(), world.resource());
        let draw = |world: &mut World| {
            world.run_system_once(draw_menu).unwrap();
            world.flush();
        };
        let advance = |world: &mut World| {
            world.run_system_once(advance_live).unwrap();
        };
        let before = field(world).events.tick();
        advance(world);
        assert!(field(world).events.tick() > before);
        assert!(
            log.entries().is_empty(),
            "unused optional image was diagnosed"
        );
        world
            .resource_mut::<Session>()
            .field_mut()
            .step(resonance_game::field::FieldInput {
                pressed_buttons: [resonance_events::input::Button::Menu].into(),
                ..Default::default()
            })?;
        draw(world);
        assert!(!ready(world)?);
        // Publish only the images selected by the drawing.
        let images = menu_art(world).drawn_images().cloned().collect::<Vec<_>>();
        for image in images {
            world
                .resource_mut::<Assets<Image>>()
                .insert(image.id(), Image::default())?;
        }
        let report = &world.resource::<MenuDraws>().0;
        report
            .lock()
            .unwrap()
            .completed
            .store(true, Ordering::Release);
        assert!(ready(world)?);
        assert!(menu_art(world).layers.values().any(|layer| layer.visible));
        let retained = {
            let mut session = world.resource_mut::<Session>();
            let menu = session.field_mut().menu.as_mut().unwrap();
            let party = serde_json::to_value(menu.party())?;
            menu.start_at(Page::WorldMap);
            menu.prime_page()?;
            party
        };
        advance(world);
        draw(world);
        for layer in menu_art(world).layers.values() {
            assert!(!layer.visible);
            assert_eq!(
                world.get::<Visibility>(layer.entity),
                Some(&Visibility::Hidden)
            );
        }
        assert_eq!(world.resource::<Messages<AppExit>>().is_empty(), !paranoid);
        let menu = field(world).menu.as_ref().unwrap();
        assert_eq!(
            menu.page(),
            if paranoid { Page::WorldMap } else { Page::Main }
        );
        assert_eq!(serde_json::to_value(menu.party())?, retained);
        assert_eq!(log.entries().len(), 1);
        assert!(log.entries()[0].message.contains(SELECTED));
        if !paranoid {
            draw(world);
            world.resource_mut::<Session>().menu_mut().unwrap().closed = true;
            advance(world);
            assert!(field(world).menu.is_none());
            world.run_system_once(draw_menu).unwrap();
            advance(world);
            assert!(field(world).events.tick() > before + 1);
        }
        Ok(())
    }

    #[test]
    #[ignore = "requires locally cooked field/menu assets; CPU field advancement and image failure only"]
    fn optional_images_do_not_freeze_field_and_failed_page_recovers_by_policy() -> Result<()> {
        let root = crate::test_support::asset_root();
        let overlay = tempfile::tempdir()?;
        let library = failure_overlay(&root, overlay.path())?;
        for paranoid in [false, true] {
            let (session, playback, completion) = failure_session(&library, paranoid)?;
            let (mut app, essential, unused) = failure_app(&root, session)?;
            let world = app.world_mut();
            let log = check_cold_start(world, paranoid, essential, unused)?;
            check_optional_art(world, paranoid, &log)?;

            world.resource_mut::<Messages<AppExit>>().clear();
            let mut session = world.resource_mut::<Session>();
            let live = session.field_mut();
            live.menu = None;
            live.active_skit = Some(playback);
            let before_skit = live.events.tick();
            let before_failure = log.entries().len();
            let start = Instant::now();
            loop {
                let world = app.world_mut();
                world.run_system_once(advance_live).unwrap();
                world.flush();
                if log.entries().len() > before_failure {
                    break;
                }
                let session = world.resource::<Session>();
                let state = &session.field().events.world;
                anyhow::ensure!(
                    start.elapsed().as_secs() < 10,
                    "selected portrait did not report its failure (ready={}, capturing={}, pending mixer={}, transition={}, resources={}, movie={}, battle={})",
                    session.ready_for_field,
                    session.media_capturing(),
                    session.audio.is_some(),
                    state.field_transition.is_some(),
                    state.resource_requests.len(),
                    state.blocked_by_movie(),
                    session.field().events.battle_pending(),
                );
                app.update();
                std::thread::yield_now();
            }
            // A required portrait stops this scene without completing the script.
            let world = app.world();
            check_policy(world, paranoid);
            assert!(completion.is_pending());
            assert!(field(world).active_skit.is_some());
            assert_eq!(field(world).events.tick(), before_skit);
            assert_eq!(log.entries().last().unwrap().scope, "field skit artwork");
        }
        Ok(())
    }

    #[test]
    fn invalid_subtitles_hide_stale_text_and_honor_error_policy() {
        use bevy::ecs::system::RunSystemOnce;
        use resonance_content::font::{Glyph, SubtitleCue, SubtitleLine};
        for paranoid in [false, true] {
            for unprepared in [false, true] {
                let mut world = World::new();
                let diagnostics = resonance_content::diagnostics::Diagnostics::new(paranoid);
                world.insert_resource(crate::diagnostics::Diagnostics(diagnostics.clone()));
                world.init_resource::<Messages<AppExit>>();
                let entity = world.spawn(Visibility::Inherited).id();
                world
                    .run_system_once(
                        move |mut commands: Commands, mut failures: crate::field_view::Failures| {
                            let font = BitmapFont {
                                texture: "font.png".into(),
                                width: 1,
                                height: 1,
                                line_height: 1,
                                glyphs: if unprepared {
                                    [(
                                        'A',
                                        Glyph {
                                            rect: [0, 0, 1, 1],
                                            advance: 1,
                                        },
                                    )]
                                    .into()
                                } else {
                                    Default::default()
                                },
                            };
                            let cue = SubtitleCue {
                                frame: 1,
                                lines: vec![SubtitleLine {
                                    position: [0.; 2],
                                    widescreen_glyph_size: None,
                                    text: "A".into(),
                                }],
                            };
                            let mut layer = (!unprepared).then(|| Layer {
                                entity,
                                geometry: UiGeometry::default(),
                                material: Handle::default(),
                                populated: false,
                                uploaded: None,
                                visible: true,
                            });
                            draw_subtitle(
                                &cue,
                                &font,
                                &Default::default(),
                                layer.as_mut(),
                                &mut commands,
                                &mut failures,
                            );
                        },
                    )
                    .unwrap();
                world.flush();
                if !unprepared {
                    assert_eq!(world.get::<Visibility>(entity), Some(&Visibility::Hidden));
                }
                assert_eq!(world.resource::<Messages<AppExit>>().is_empty(), !paranoid);
                assert!(diagnostics.entries()[0].message.contains(if unprepared {
                    "subtitle layer was not prepared"
                } else {
                    "uncooked subtitle glyph"
                }));
            }
        }
    }

    #[test]
    fn empty_layer_hides_and_can_show_again_without_mesh_assets() {
        let mut world = World::new();
        let mut layer = Layer::new(Handle::default(), 0., &mut world.commands());
        world.flush();
        let mut batch = Batch::default();
        batch.quad([20., 30., 60., 90.], [0., 0., 8., 16.], [0.5; 4]);
        for _ in 0..2 {
            layer.publish_ref(&batch, [8, 16], &mut world.commands());
            world.flush();
            assert_eq!(
                world.get::<Visibility>(layer.entity),
                Some(&Visibility::Inherited)
            );
            let mut frame = crate::materials::GeometryFrame::default();
            world
                .get::<UiGeometry>(layer.entity)
                .unwrap()
                .append_to(&mut frame);
            frame.finish();
            assert_eq!(frame.vertices.len(), 6);
            assert_eq!(frame.vertices[0].position, [-300., 210., 0.]);
            assert_eq!(frame.vertices[1].uv, [1., 1.]);
            for (size, copied) in [([8, 16], 0), ([16, 16], 6)] {
                layer.publish_ref(&batch, size, &mut world.commands());
                frame.begin();
                layer.geometry.append_to(&mut frame);
                frame.finish();
                assert_eq!(frame.copied_vertices, copied);
                assert_eq!(frame.vertices[1].uv[0], 8. / size[0] as f32);
            }
            layer.publish_ref(&Batch::default(), [1, 1], &mut world.commands());
            world.flush();
            assert_eq!(
                world.get::<Visibility>(layer.entity),
                Some(&Visibility::Hidden)
            );
            frame.begin();
            world
                .get::<UiGeometry>(layer.entity)
                .unwrap()
                .append_to(&mut frame);
            frame.finish();
            assert!(frame.vertices.is_empty());
        }
    }

    #[test]
    fn clipped_cells_retain_source_bounds_after_reclipping_and_append() {
        let mut clipped = Batch::default();
        clipped.quad([0., 0., 4., 4.], [4., 4., 0., 0.], [1.; 4]);
        clipped.clip_vertical(0, 239., 237.);
        clipped.clip_vertical(0, 238.5, 237.5);
        assert_eq!(clipped.uv[0], [4., 2.5]);
        assert_eq!(clipped.uv[2], [0., 1.5]);

        let mut batch = Batch::default();
        batch.quad([0., 0., 1., 1.], [0.5; 4], [1.; 4]);
        batch.append(clipped);
        batch.quad([0., 0., 1., 1.], [1., 1., 2., 2.], [1.; 4]);
        let vertices = batch.vertices([4, 4]).collect::<Vec<_>>();
        let bounds = vertices.iter().map(|v| v.bounds).collect::<Vec<_>>();
        assert_eq!(bounds[..6], [[0.125; 4]; 6]);
        assert_eq!(bounds[6..12], [[0., 0., 1., 1.]; 6]);
        assert_eq!(bounds[12..], [[0.25, 0.25, 0.5, 0.5]; 6]);
        assert_eq!(vertices.len(), 18);
    }

    #[test]
    fn streamed_ui_keeps_uvs_and_pattern_coordinates_independent() {
        let mut batch = Batch::default();
        batch.quad(
            [10., 20., 30., 40.],
            [2., 4., 6., 8.],
            [0.25, 0.5, 0.75, 1.],
        );
        let vertices = batch.vertices([8, 16]).collect::<Vec<_>>();
        assert!(vertices.iter().all(|v| v.pattern_uv == [0.; 2]));
        let uv = vertices.iter().map(|v| v.uv).collect::<Vec<_>>();
        assert_eq!(
            uv,
            [
                [0.25, 0.25],
                [0.75, 0.5],
                [0.75, 0.25],
                [0.25, 0.25],
                [0.25, 0.5],
                [0.75, 0.5]
            ]
        );
        batch.pattern_uv = vec![[4., 8.], [8., 8.], [8., 16.], [4., 16.]];
        let pattern_uv = batch
            .vertices([8, 16])
            .map(|v| v.pattern_uv)
            .collect::<Vec<_>>();
        assert_eq!(
            pattern_uv,
            [
                [0.5, 0.5],
                [1., 1.],
                [1., 0.5],
                [0.5, 0.5],
                [0.5, 1.],
                [1., 1.]
            ]
        );
        let image = Handle::<Image>::default();
        let surface = Surface::plain(image);
        assert_eq!(
            SurfaceKey::from(&surface),
            SurfaceKey(false, false, TextureEffect::Plain, UiInterpolation::Center)
        );
    }

    #[test]
    fn distant_speaker_gets_an_outlined_pointer_above_the_box() {
        let pointer = Some([312., 167.]);
        assert!(!box_above_speaker(0x40, pointer));
        assert!(box_above_speaker(0x40, Some([312., 176.])));
        assert!(box_above_speaker(0x80, pointer));
        assert!(!box_above_speaker(0x100, pointer));
        let mut batches = std::array::from_fn(|_| Batch::default());
        frame(
            &mut batches,
            [173., 240., 451., 290.],
            None,
            pointer,
            0x40,
            None,
            None,
        );
        // The upper outline uses atlas rows 232 → 208; row 184 is transparent.
        assert_eq!(
            &batches[layer::POINTER].uv[batches[layer::POINTER].uv.len() - 4..],
            &[[144., 232.], [176., 232.], [176., 208.], [144., 208.]]
        );
        let p = &batches[layer::POINTER].positions[batches[layer::POINTER].positions.len() - 4..];
        assert_eq!(p[0][1], 36.);
        assert_eq!(p[2][1], 12.);
    }

    #[test]
    fn dialogue_layout_sizes_mixed_text_and_clears_actor_heads() -> Result<()> {
        use resonance_events::{Actor, GameWorld, dialogue::ResolvedMessage};
        let mut world = GameWorld::default();
        let mut speaker = Actor::new(0, [0.; 3]);
        speaker.sample_field_model(false);
        // The script moves its speaker after the model and its head were sampled.
        speaker.position = [0., 400., 400.];
        world.actors.insert(0, speaker);
        world
            .show_notice(
                ResolvedMessage {
                    tokens: vec![TextToken::Text {
                        text: "A“".into()
                    }],
                },
                flags::ABOVE,
            )
            .unwrap();
        let mut request = world.dialogue[&0].clone();
        request.anchor = DialogueAnchor::Actor(0);
        request.speaker_actor = Some(0);
        let player = DialoguePlayer::new(&request, 0)?;
        let mut font = BitmapFont {
            texture: String::new(),
            width: 24,
            height: 24,
            line_height: 25,
            glyphs: BTreeMap::new(),
        };
        for resolution in ["640x480", "1920x1080"] {
            let resolution = resolution.parse().unwrap();
            let viewport = DialogueViewport {
                resolution,
                layout: Default::default(),
                widths: &BTreeMap::new(),
            };
            for up in [Vec3::Z, Vec3::Y] {
                let camera = DialogueCamera {
                    world: &world,
                    transform: Some(
                        Transform::from_translation(Vec3::X * 1600.).looking_at(Vec3::ZERO, up),
                    ),
                    fov_degrees: 45.,
                    up,
                };
                let measure = |request: &Dialogue, view, head| {
                    layout_with_camera(
                        &font,
                        request,
                        &player,
                        &camera,
                        &BTreeMap::new(),
                        head,
                        view,
                    )
                };
                for height in [25, 50, 75] {
                    request.dimensions = Some([250, height]);
                    for (flags, offset) in [
                        (flags::ABOVE, 0),
                        (flags::ABOVE, 100),
                        (flags::BELOW, 0),
                        (flags::ABOVE | flags::FRAMELESS, 0),
                    ] {
                        request.flags = flags;
                        request.height_offset = offset;
                        let baseline = measure(&request, viewport, None)?;
                        let (rect, pointer, above) = measure(&request, viewport, Some(170.))?;
                        if flags != flags::ABOVE || offset != 0 {
                            assert_eq!((rect, pointer, above), baseline);
                            continue;
                        }
                        assert!(above);
                        assert!(rect[1] < baseline.0[1]);
                        let mut batches = std::array::from_fn(|_| Batch::default());
                        let frame_rect = viewport.frame_rect(rect);
                        frame(&mut batches, frame_rect, None, pointer, flags, None, None);
                        let tip_y = 240. - batches[layer::POINTER].positions[2][1];
                        let projected = project_dialogue_point(
                            camera.transform.as_ref().unwrap(),
                            45.,
                            up * 140.,
                            resolution,
                        );
                        assert_eq!(
                            tip_y,
                            projected[1] - DialogueLayout::default().head_clearance
                        );
                    }
                }
                request.height_offset = 0;
                let wide = DialogueViewport {
                    layout: DialogueLayout {
                        widescreen: true,
                        scale: [0.8; 2],
                        head_clearance: 2.,
                        ..Default::default()
                    },
                    ..viewport
                };
                for (view, side, margin) in [
                    (viewport, flags::ABOVE, FRAME_MARGIN),
                    (wide, flags::AUTO_SIDE, wide.canvas([640., 95.])[1]),
                ] {
                    request.flags = side;
                    let draw = |height| measure(&request, view, Some(height));
                    let (rect, _, above) = draw(300.)?;
                    assert!(above, "a clamped pointer may reach the speaker");
                    assert_eq!(rect[1], margin);
                    assert!(!draw(400.)?.2, "an overlapping box must fit below instead");
                }
                request.flags = flags::ABOVE;
                request.dimensions = Some([250, 50]);
                for (anchor, [x, y]) in [
                    (DialogueAnchor::Screen([200., 200.]), [200., 200.]),
                    (DialogueAnchor::ScreenGrid(4), [318., 240.]),
                    (DialogueAnchor::ScreenGrid(200), [320., 240.]),
                    (DialogueAnchor::ScreenGrid(-1), [320., 240.]),
                ] {
                    request.anchor = anchor;
                    let draw = |head| measure(&request, viewport, head);
                    assert_eq!(draw(Some(170.))?, draw(None)?);
                    assert_eq!(draw(None)?.0, [x - 125., y - 25., x + 125., y + 25.]);
                }
                request.anchor = DialogueAnchor::Actor(0);
            }
        }
        // Fixed-size windows above need no metrics. For an automatically sized
        // window A measures the lead byte as a space (8 pixels), and “ uses all 15.
        for (character, advance) in [(' ', 10), ('“', 15)] {
            font.glyphs.insert(
                character,
                resonance_content::font::Glyph {
                    rect: [0, 0, 24, 24],
                    advance,
                },
            );
        }
        assert_eq!(
            dialogue_dimensions(&font, &player, &BTreeMap::new())?,
            [23., 25.]
        );
        assert_eq!(body_glyph_width('“'), 25.);

        // Steam buttons occupy one 24-pixel cell before the art scale is applied.
        request.body.tokens.push(TextToken::Control {
            opcode: symphonia_constants::MessageControl::InputGlyph.raw(),
            value: 5,
        });
        request.dimensions = None;
        request.anchor = DialogueAnchor::Screen([208., 160.]);
        let player = DialoguePlayer::new(&request, 0)?;
        assert_eq!(
            dialogue_dimensions(&font, &player, &BTreeMap::new())?,
            [47., 25.]
        );
        let viewport = DialogueViewport {
            resolution: Default::default(),
            widths: &BTreeMap::new(),
            layout: DialogueLayout {
                scale: [0.875, 0.8],
                ..Default::default()
            },
        };
        let (rect, _) = layout(
            &font,
            &request,
            &player,
            &world,
            &BTreeMap::new(),
            None,
            viewport,
        )?;
        assert_eq!(rect, [187.875, 150.4, 229., 170.4]);
        Ok(())
    }

    #[test]
    fn opening_starts_at_the_attachment_and_preserves_integer_half_dimensions() {
        let rect = [169., 120., 492., 145.];
        assert_eq!(
            expanding_rect(rect, [330., 220.], 0.),
            [330., 220., 330., 220.]
        );
        assert_eq!(
            expanding_rect(rect, [330., 220.], 1.),
            [169., 120., 491., 144.]
        );
    }
}

#[cfg(test)]
mod interpolation_tests {
    use super::*;
    #[test]
    fn ui_motion_and_fades_interpolate_but_glyph_changes_are_discrete() {
        let mut start = Batch::default();
        start.quad([10., 20., 30., 40.], [0., 0., 1., 1.], [1.; 4]);
        let mut next = Batch::default();
        next.quad([20., 30., 40., 50.], [0., 0., 1., 1.], [0.; 4]);
        let mut middle = start.clone();
        middle.interpolate(&next, 0.5);
        for (a, b) in start.positions.iter().zip(&middle.positions) {
            assert_eq!(b[0], a[0] + 5.);
            assert_eq!(b[1], a[1] - 5.);
        }
        assert_eq!(middle.colors, vec![[0.5; 4]; 4]);
        next.uv[0][0] = 0.25;
        let mut unchanged = start.clone();
        unchanged.interpolate(&next, 0.5);
        assert!(unchanged == start);
    }
}
