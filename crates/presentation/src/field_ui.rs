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
    ActorMarkers, Artwork as BattleHud, EnemyHud as BattleEnemyHud, EnemyIcon, HudInput, HudTime,
    RibbonInput, TransitionPrediction,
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
static DEFAULT_UI: std::sync::LazyLock<CustomizeSettings> =
    std::sync::LazyLock::new(Default::default);

fn party_keymap(world: &GameWorld) -> &resonance_content::input::Keymap {
    world
        .party
        .as_ref()
        .map_or(&DEFAULT_UI.keymap, |p| &p.settings.preferences.keymap)
}

pub(super) fn install(app: &mut App) {
    app.init_resource::<Resident>()
        .add_systems(PreStartup, resident::init_texture_formats);
    input_icons::install(app);
    skit::install(app);
    menu::install(app);
}
#[path = "field_ui_overlay.rs"]
mod overlay;
pub(crate) use menu::{DepthBand, model_preview_depth};
pub(super) use overlay::Change as OverlayChange;
#[path = "field_ui_pause.rs"]
pub(crate) mod pause;
#[path = "field_ui_prompt.rs"]
mod prompt;
#[path = "field_ui_skit.rs"]
mod skit;
pub use skit::preview_skit;
#[path = "field_ui_world.rs"]
mod world;
use crate::prelude::*;
use crate::{
    Resolution,
    choice_cursor::Trail,
    field_view::Prediction,
    input_icons::{self, Atlas, PromptDevice},
};
use anyhow::{Context as ContextExt, Result};
use bevy::image::CompressedImageFormats;
use bevy::{
    asset::RenderAssetUsages,
    image::{ImageAddressMode, ImageLoaderSettings, ImageSampler, ImageSamplerDescriptor},
    mesh::VertexBufferLayout,
    prelude::*,
    render::render_resource::{
        BlendComponent, BlendFactor, BlendOperation, BlendState, VertexStepMode,
    },
};
use coverage::Coverage;
pub(crate) use menu::Source;
use resonance_content::font::{BitmapFont, DialogueArt, DialogueLayout};
use resonance_content::menu_data::CustomizeSettings;
use resonance_content::prepared::Files;
use resonance_events::GameWorld;
use resonance_events::dialogue::{
    DIALOGUE_SLOTS, Dialogue, DialogueAnchor, Selection, TextToken, flags,
};
use resonance_game::{dialogue::DialoguePlayer, field::FieldSession};
use std::array::from_fn;
#[cfg(test)]
use std::fs;
pub(super) use world::Artwork as WorldArtwork;

const FONT_ATLAS: usize = layer::TEXTURES[layer::FONT];
const CURSOR_ATLAS: usize = layer::TEXTURES[layer::CURSOR];

pub(super) struct Language {
    spec: Arc<DialogueArt>,
    font: Arc<BitmapFont>,
    input_atlas: Arc<Atlas>,
    dialogue_images: BTreeMap<usize, Image>,
    menu: menu::PreparedMenu,
    game_over: resonance_game::game_over::Assets,
    game_over_atlas: Option<Image>,
    game_over_background: Option<Image>,
    credits: Option<credits::Prepared>,
}

impl Language {
    pub(super) fn prepare(
        previous: &Library,
        library: &Library,
        changed_media: &BTreeSet<String>,
        files: &Files,
        field: Option<&Files>,
        formats: CompressedImageFormats,
        resident: Option<&Resident>,
    ) -> Result<Self> {
        use resonance_content::{font::Key, game_over};
        let read = |path: &str| Ok(files.read(path)?.to_vec());
        let menu = library
            .document::<resonance_content::menu::MenuArt>("ui/menu.jsonc")?
            .clone();
        let current = resident.and_then(|resident| resident.0.lock().unwrap().menu.clone());
        let menu = menu::PreparedMenu::read(
            menu,
            library,
            files.diagnostics(),
            formats,
            current
                .as_ref()
                .map(|sheets| sheets.retained_images(changed_media)),
            |path| files.read(path),
        )?;
        let game_over = resonance_game::game_over::Assets::from_prepared(files.clone())?;
        let (spec, font) = dialogue_art(library, &|path| files.read(path))?;
        let changed = |old: &str, new: &str| old != new || changed_media.contains(new);
        let (old_spec, old_font) = DialogueArt::select(previous, |_| Ok(()))?;
        let mut dialogue_images = BTreeMap::new();
        for index in 0..=CURSOR_ATLAS {
            let (old, _) = dialogue_texture(&old_spec, old_font, index);
            let (path, size) = dialogue_texture(&spec, &font, index);
            if changed(old, path) {
                let image = dialogue_image(index, path, size, formats, &read)?;
                dialogue_images.insert(index, image);
            }
        }
        let old_art = previous.document::<game_over::Art>(game_over::document::PATH)?;
        let old_game_over = previous
            .catalogue::<BitmapFont>()?
            .get(&Key::from_entry_path(&old_art.font)?)?;
        let game_over_atlas = changed(&old_game_over.texture, &game_over.font.texture)
            .then(|| GameOverArt::font(&game_over, formats))
            .transpose()?;
        let game_over_background =
            changed(&old_art.background.path, &game_over.art.background.path)
                .then(|| GameOverArt::background(&game_over, formats))
                .transpose()?;
        Ok(Self {
            credits: field
                .map(|field| credits::Prepared::load(field, &font, &spec.glyph_widths, formats))
                .transpose()?
                .flatten(),
            spec,
            font,
            input_atlas: library.document_arc(resonance_content::input_prompts::MANIFEST_PATH)?,
            dialogue_images,
            menu,
            game_over,
            game_over_atlas,
            game_over_background,
        })
    }

    /// The live and retained menus have separate metadata and share their canvases.
    pub(super) fn install(self, world: &mut World, library: &Library, overlays: &[OverlayChange]) {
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
            *art = art.change_language(
                world,
                library,
                self.menu,
                (&self.font, &self.spec, self.input_atlas.clone()),
                &dialogue_images,
            );
        }
        let update_menu = |art: &mut menu::MenuArtwork| {
            if let Some(common) = &inventory.menu {
                art.use_sheets(common);
            }
        };
        // Scene-specific canvases keep their attachment history while all
        // live and retained dialogue shares one updated atlas.
        let mut atlas = None;
        let mut refresh = |dialogue: &mut DialogueOverlay| {
            if let Some(shared) = &atlas {
                dialogue.surfaces.clone_from(shared);
            } else {
                dialogue.refresh(&self.spec, &self.font, &dialogue_images);
                atlas = Some(dialogue.surfaces.clone());
            }
        };
        if let Some(dialogue) = &mut inventory.dialogue {
            refresh(dialogue);
        }
        let mut update_field = |field: &mut Artwork| {
            if let Some(atlas) = &mut field.overlays.input_atlas {
                atlas.clone_from(&self.input_atlas);
            }
            refresh(&mut field.dialogue);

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
            art.surfaces[1].size = [self.game_over.font.width, self.game_over.font.height];
            art.data = self.game_over;
        }
        if let Some(mut panel) = world.get_resource_mut::<pause::Panel>() {
            panel.font = self.font.clone();
            panel.input_atlas = self.input_atlas;
            if let Some(field) = &inventory.field {
                panel.surfaces[1] = field.menu.input_material().clone();
                panel.surfaces[2] = field.dialogue.font().clone();
            }
        }
        if let Some(mut title) = world.get_resource_mut::<MenuOverlay>() {
            update_menu(&mut title);
        }
        if (!overlays.is_empty() || self.credits.is_some()) && world.contains_resource::<Artwork>()
        {
            world.resource_scope(|world, mut field: Mut<Artwork>| {
                if !overlays.is_empty() {
                    let server = world.resource::<AssetServer>().clone();
                    field
                        .overlays
                        .change_language(overlays, &server, &mut world.resource_mut());
                }
                if let Some(prepared) = self.credits {
                    field.retire_credits(world);
                    let mut credits = prepared.install(&field, &mut world.resource_mut());
                    credits.prepare(&mut world.commands());
                    field.credits = Some(credits);
                }
            });
        }
    }
}

fn pixel(rgba: [u8; 4]) -> Image {
    use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
    Image::new_fill(
        Extent3d::default(),
        TextureDimension::D2,
        &rgba,
        TextureFormat::Rgba8Unorm,
        RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
    )
}

fn font_image(world: &World, texture: &str) -> Result<Handle<Image>> {
    if let Some(resident) = world.get_resource::<Resident>() {
        let inventory = resident.0.lock().unwrap();
        if let Some(field) = &inventory.field
            && field.font().texture == texture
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
    library: &Library,
    read: &impl Fn(&str) -> Result<B>,
) -> Result<(Arc<DialogueArt>, Arc<BitmapFont>)> {
    let (art, font) = DialogueArt::select(library, read)?;
    Ok((art, Arc::new(font.clone())))
}

/// Decode before activation. Callers decide whether failure is fatal or optional.
fn validate_ui_size(path: &str, size: [u32; 2]) -> Result<()> {
    size.iter()
        .all(|v| (1..=4096).contains(v))
        .require_with(|| format!("invalid UI image coordinates: {path}"))
}

// A shared image can serve several roles with independent axis wrapping.
pub(crate) fn ui_sampler(repeat: [bool; 2], nearest: bool) -> ImageSampler {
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
    formats: CompressedImageFormats,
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

#[derive(Debug, Clone, PartialEq)]
pub(super) struct Surface {
    /// Logical UV extent, independent of the stored image resolution.
    size: [u32; 2],
    /// A packed atlas region is addressed in logical units, including clipped glyphs.
    offset: [i16; 2],
    source: Handle<Image>,
    /// Reuse another prepared image's sampler without duplicating its pixels.
    sampling: Option<Handle<Image>>,
    /// Shared frame and shading atlases for dialogue clipping.
    masks: Option<Arc<[Handle<Image>; 2]>>,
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
impl Default for Surface {
    fn default() -> Self {
        Self::plain(default())
    }
}
impl Surface {
    fn plain(image: Handle<Image>) -> Self {
        Self::new(image, [1; 2])
    }
    fn new(image: Handle<Image>, size: [u32; 2]) -> Self {
        Self {
            size,
            offset: [0; 2],
            source: image,
            sampling: None,
            masks: None,
            coverage: Coverage::default(),
            interpolation: UiInterpolation::Center,
            additive: false,
            texture_effect: Default::default(),
            opaque: false,
        }
    }

    /// Only the renderer needs a complete bind group for unmasked draws.
    pub(crate) fn native(&self) -> ([AssetId<Image>; 4], SurfaceKey) {
        let id = self.source.id();
        let sampler = self.sampling.as_ref().map_or(id, Handle::id);
        let [frame, shading] = self
            .masks
            .as_deref()
            .map_or([id; 2], |m| m.each_ref().map(Handle::id));
        ([id, sampler, frame, shading], SurfaceKey::from(self))
    }
    pub(super) fn images_ready(&self, images: &Assets<Image>) -> bool {
        self.images().all(|image| images.contains(image))
    }
    fn images(&self) -> impl Iterator<Item = &Handle<Image>> {
        std::iter::once(&self.source)
            .chain(&self.sampling)
            .chain(self.masks.iter().flat_map(|m| m.iter()))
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
        match self.2 {
            TextureEffect::Plain => {}
            TextureEffect::SkitPortrait => defs.push("SKIT_PORTRAIT"),
            TextureEffect::RedChannel => defs.push("RED_CHANNEL"),
            TextureEffect::GlyphPattern => defs.push("GLYPH_PATTERN"),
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
    pub(super) resolution: Resolution,
    pub(super) attached_positions: BTreeMap<i32, Vec3>,
    dialogue: DialogueOverlay,
    hud: Option<FieldLayers>,
    fade_surface: Surface,
    game_over_font: Option<Handle<Image>>,
    overlays: overlay::Artwork,
    menu: menu::MenuArtwork,
    skits: skit::Artwork,
    credits: Option<credits::Artwork>,
}
// These canvases are prepared and retired together. Damage digits and
// prompts share one filtered system atlas throughout a language change.
#[derive(Clone)]
struct FieldLayers {
    notifications: DrawList,
    damage_visible: bool,
    fade: DrawList,
    subtitle: DrawList,
}
impl FieldLayers {
    fn iter(&self) -> [&DrawList; 3] {
        [&self.notifications, &self.fade, &self.subtitle]
    }
}

/// A UI pass has one scene entity. Its draw order and material are local to
/// the pass. Only visible quads enter the native frame's vertex stream.
#[derive(Component, Clone, Default)]
#[require(Transform, Visibility)]
pub(crate) struct UiCanvas(Arc<std::sync::Mutex<Vec<UiDraw>>>);

#[derive(Clone)]
pub(crate) struct UiDraw {
    pub pose: Transform,
    pub material: Surface,
    revision: u64,
    batch: Batch,
}

impl UiDraw {
    fn new(depth: f32, material: Surface, batch: Batch) -> Self {
        Self {
            pose: Transform::from_xyz(0., 0., depth),
            revision: crate::materials::geometry_revision(),
            material,
            batch,
        }
    }

    pub(crate) fn append_to(
        &self,
        frame: &mut crate::materials::GeometryFrame<UiVertex>,
    ) -> std::ops::Range<u32> {
        frame.append(self.revision, self.batch.triangles(&self.material))
    }
}
impl UiCanvas {
    pub(crate) fn draws(&self) -> std::sync::MutexGuard<'_, Vec<UiDraw>> {
        self.0.lock().unwrap()
    }
    fn with(draws: Vec<UiDraw>) -> Self {
        Self(Arc::new(std::sync::Mutex::new(draws)))
    }
    #[cfg(test)]
    pub(crate) fn screen(image: Handle<Image>) -> Self {
        Self::with(vec![UiDraw::new(
            0.,
            Surface::plain(image),
            Batch::screen(1.),
        )])
    }
}
#[derive(Clone)]
struct DrawList {
    entity: Entity,
    data: UiCanvas,
}

impl DrawList {
    fn new(commands: &mut Commands, layers: bevy::camera::visibility::RenderLayers) -> Self {
        let data = UiCanvas::default();
        let entity = commands
            .spawn((
                data.clone(),
                Visibility::Hidden,
                layers,
                bevy::camera::visibility::NoFrustumCulling,
            ))
            .id();
        Self { entity, data }
    }
    fn clear(&self, commands: &mut Commands) {
        self.data.draws().clear();
        commands.entity(self.entity).insert(Visibility::Hidden);
    }
    /// One lock and one ordered submission, including partial submissions
    /// on a recoverable drawing error. Empty layers never occupy a slot.
    fn paint<R>(
        &self,
        commands: &mut Commands,
        render: impl FnOnce(&mut dyn FnMut(f32, &Surface, &[UiQuad])) -> R,
    ) -> R {
        let mut draws = self.data.draws();
        let mut count = 0;
        let result = render(&mut |depth, material, batch| {
            if batch.is_empty() {
                return;
            }
            if let Some(slot) = draws.get_mut(count) {
                slot.pose = Transform::from_xyz(0., 0., depth);
                // Depth and image changes leave normalized vertices intact.
                if slot.batch.as_slice() != batch
                    || slot.material.size != material.size
                    || slot.material.offset != material.offset
                {
                    batch.clone_into(&mut slot.batch.0);
                    slot.revision = crate::materials::geometry_revision();
                }
                if slot.material != *material {
                    slot.material.clone_from(material);
                }
            } else {
                draws.push(UiDraw::new(depth, material.clone(), Batch(batch.to_vec())));
            }
            count += 1;
        });
        draws.truncate(count);
        self.show(count != 0, commands);
        result
    }
    fn show(&self, visible: bool, commands: &mut Commands) {
        commands.entity(self.entity).insert(if visible {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    }
}
// Title, field, world and battle use the same prepared renderer.
pub(crate) use menu::MenuArtwork as MenuOverlay;
impl MenuOverlay {
    pub fn load_with(
        read: impl Fn(&str) -> Result<Vec<u8>>,
        library: &Library,
        server: &AssetServer,
        diagnostics: &resonance_content::diagnostics::Diagnostics,
        resident: &Resident,
    ) -> Result<Self> {
        let skin = menu::Skin::read(library, &read, server)?;
        Self::load(read, library, diagnostics, (skin, None), (server, resident))
    }
    pub fn render(
        &mut self,
        menu: Option<&resonance_game::menu::Menu>,
        presentation_tick: u32,
        resolution: Resolution,
        prediction: Option<&mut Prediction>,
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
        for entity in self.entities() {
            resident::retire(world, entity);
        }
    }
    pub fn hide(&mut self, commands: &mut Commands) {
        self.clear_page(commands);
    }
}
impl Artwork {
    pub(super) fn font(&self) -> &Arc<BitmapFont> {
        &self.menu.skin().font
    }
    #[cfg(test)]
    pub(crate) fn cursor_surface(&self) -> Surface {
        self.dialogue.surfaces[CURSOR_ATLAS].clone()
    }

    pub(super) fn font_image(&self) -> &Handle<Image> {
        &self.dialogue.font().source
    }

    fn common_layers(&self) -> impl Iterator<Item = &DrawList> {
        self.dialogue
            .canvas
            .iter()
            .chain(self.hud.iter().flat_map(FieldLayers::iter))
            .chain(&self.skits.canvas)
    }

    pub(crate) fn set_prompt_device(&mut self, device: PromptDevice) {
        self.menu.set_prompt_device(device);
    }
    fn retire_credits(&mut self, world: &mut World) {
        if let Some(canvas) = self.credits.take().and_then(|credits| credits.canvas) {
            world.despawn(canvas.entity);
        }
    }
    pub fn despawn(&mut self, world: &mut World) {
        self.retire_credits(world);
        self.overlays.despawn(world);
        self.skits.retire(world);
        for entity in self
            .common_layers()
            .map(|l| l.entity)
            .chain(self.menu.entities())
        {
            resident::retire(world, entity);
        }
        self.dialogue = default();
        self.hud = None;
        self.menu.release();
        self.attached_positions.clear();
    }
    pub fn load_with(
        field: &resonance_content::field::FieldAssets,
        server: &AssetServer,
        image_assets: &mut Assets<Image>,
        formats: CompressedImageFormats,
        files: &Files,
        resident: &Resident,
    ) -> Result<Self> {
        let mut art = Self::load_shared(files, server, image_assets, resident)?;
        art.overlays = overlay::Artwork::load(
            &field.overlays,
            |path| Ok(files.read(path)?.to_vec()),
            server,
            image_assets,
            &art.menu.skin().inputs,
        )?;
        if let Some(prepared) = credits::Prepared::load(
            files,
            art.font(),
            &art.menu.skin().dialogue.glyph_widths,
            formats,
        )? {
            art.credits = Some(prepared.install(&art, image_assets));
        }
        if resident.0.lock().unwrap().game_over.is_none() {
            let game_over = resonance_game::game_over::Assets::from_prepared(files.clone())?;
            art.game_over_font = Some(server.load(game_over.font.texture));
        }
        Ok(art)
    }
    fn load_shared(
        files: &Files,
        server: &AssetServer,
        image_assets: &mut Assets<Image>,
        resident: &Resident,
    ) -> Result<Self> {
        if let Some(common) = &resident.0.lock().unwrap().field {
            return Ok(Self {
                resolution: default(),
                attached_positions: default(),
                dialogue: common.dialogue.clone(),
                hud: common.hud.clone(),
                fade_surface: common.fade_surface.clone(),
                game_over_font: None,
                overlays: default(),
                menu: common.menu.fresh(),
                skits: common.skits.clone(),
                credits: None,
            });
        }
        let read = |path: &str| -> Result<Vec<u8>> { Ok(files.read(path)?.to_vec()) };
        let library = files
            .library()
            .context("field UI needs a captured namespace")?;
        let skin = menu::Skin::read(library, &read, server)?;
        let dialogue =
            DialogueOverlay::from_atlas(&skin.dialogue, &skin.font, |index, path, _| {
                Ok(server
                    .load_builder()
                    .with_settings(move |s: &mut ImageLoaderSettings| {
                        s.sampler = dialogue_sampler(index)
                    })
                    .load(path.to_owned()))
            })?;
        let font_layer = dialogue.font();
        let menu = menu::MenuArtwork::load(
            read,
            library,
            files.diagnostics(),
            (skin, Some(font_layer)),
            (server, resident),
        )?;
        let [fade_image, _] = resident.images(image_assets);
        let skits = skit::Artwork::new(fade_image.clone());
        let fade_surface = Surface::plain(fade_image);
        Ok(Self {
            skits,
            credits: None,
            resolution: Default::default(),
            attached_positions: BTreeMap::new(),
            dialogue,
            hud: None,
            fade_surface,
            game_over_font: None,
            overlays: default(),
            menu,
        })
    }
    fn required_images(&self) -> impl Iterator<Item = &Handle<Image>> {
        self.dialogue
            .surfaces
            .iter()
            .map(|s| &s.source)
            .chain([
                &self.fade_surface.source,
                &self.menu.input_material().source,
            ])
            .chain(&self.game_over_font)
            .chain(self.overlays.images())
    }
    pub fn ready(&self, images: &Assets<Image>) -> bool {
        self.required_images()
            .all(|image| images.contains(image.id()))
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
        for image in self.required_images() {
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
        prediction: Option<&mut Prediction>,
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
        source: Source,
        prediction: Option<&Prediction>,
        commands: &mut Commands,
        images: &mut Assets<Image>,
        server: &AssetServer,
    ) -> Result<bool> {
        fn playback(source: Source<'_>) -> Option<&resonance_game::skit::Playback> {
            source.live()?.active_skit.as_ref()
        }
        let future =
            prediction.and_then(|p| Some((playback(source.at_endpoint(p.endpoint()?)?)?, p.alpha)));
        self.skits.render(
            playback(source),
            future,
            &self.menu.skin().font,
            self.resolution,
            commands,
            images,
            self.dialogue.font(),
            server,
        )
    }
    pub fn menu_settled(&self, menu: &resonance_game::menu::Menu, tick: u32) -> bool {
        self.menu.menu_settled(menu, tick)
    }
    pub(super) fn prepare(&mut self, commands: &mut Commands) {
        self.skits.prepare(commands);
        if let Some(credits) = &mut self.credits {
            credits.prepare(commands);
        }
        self.overlays.prepare(commands);
        self.dialogue.prepare(commands);
        if self.hud.is_none() {
            self.hud = Some(FieldLayers {
                notifications: DrawList::new(commands, default()),
                damage_visible: false,
                fade: DrawList::new(commands, default()),
                subtitle: DrawList::new(commands, bevy::camera::visibility::RenderLayers::layer(3)),
            });
        }
    }

    pub(super) fn damage_visible(&self) -> bool {
        self.hud.as_ref().is_some_and(|hud| hud.damage_visible)
    }

    pub(super) fn prepared_layers(&self) -> impl Iterator<Item = (&Surface, bool)> {
        self.dialogue
            .surfaces
            .iter()
            .chain([&self.fade_surface, self.menu.input_material()])
            .chain(self.overlays.surfaces())
            .chain(self.credits.iter().flat_map(credits::Artwork::surfaces))
            .map(|s| (s, true))
            .chain(
                self.menu
                    .drawn_materials()
                    .chain([&self.skits.portrait])
                    .map(|s| (s, false)),
            )
    }

    pub fn diagnostic_layouts(&self, session: &FieldSession) -> Vec<serde_json::Value> {
        let mut viewport =
            DialogueViewport::new(&self.menu.skin().dialogue, self.font(), self.resolution);
        let world = &session.events.world;
        viewport.attached = &self.attached_positions;
        world
            .dialogue
            .iter()
            .map(|(slot, request)| {
                let id = request.operation.id();
                let height = self.dialogue.head_heights.get(&id).copied();
                let player = session
                    .dialogue
                    .get(slot)
                    .filter(|p| p.operation.id() == id);
                let rect =
                    player.and_then(|p| viewport.screen_layout(request, p, world, height).ok());
                serde_json::json!({
                    "slot":slot, "operation":id,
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
        world: &GameWorld,
        prediction: Option<&mut Prediction>,
        commands: &mut Commands,
    ) -> Result<Vec<i32>> {
        self.overlays.render(
            world,
            prediction,
            commands,
            self.menu.prompt_device(),
            self.menu.skin().dialogue.layout.widescreen,
        )
    }
    pub fn render(
        &mut self,
        session: &FieldSession,
        playback: Option<&mut credits::Playback>,
        mut prediction: Option<&mut Prediction>,
        heads: &BTreeMap<i32, Vec3>,
        commands: &mut Commands,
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
        let source = Source::Field(session);
        self.render_prompt(source, prediction.as_deref_mut(), commands)?;
        self.render_dialogue(source, prediction.as_deref(), heads, commands)
    }
    fn render_dialogue(
        &mut self,
        source: Source,
        prediction: Option<&Prediction>,
        heads: &BTreeMap<i32, Vec3>,
        commands: &mut Commands,
    ) -> Result<()> {
        let empty = BTreeMap::new();
        let (world, dialogue, camera_world, tick) = match source {
            Source::Field(session) => {
                let (world, dialogue) = session.dialogue_scene();
                (world, dialogue, &session.events.world, world.tick)
            }
            Source::World(session, _) => {
                let (events, players) = session
                    .active_skit
                    .as_ref()
                    .map_or((&session.events, &empty), |skit| {
                        (&skit.events, &skit.dialogue)
                    });
                (&events.world, players, &events.world, events.tick())
            }
            Source::Title(_) => return Ok(()),
        };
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
        let mut style = self.menu.dialogue_style(world, self.resolution);
        style.viewport.attached = &self.attached_positions;
        style.render(
            &mut self.dialogue,
            world,
            dialogue,
            DialogueCamera::field(camera_world),
            future,
            tick,
            heads,
            commands,
        )
    }
}

/// Scene-owned dialogue surfaces using the same layout and drawing as fields.
/// Battle borrows no retained field entities or attachment history.
#[derive(Clone, Default)]
pub(super) struct DialogueOverlay {
    surfaces: Arc<[Surface]>,
    canvas: Option<DrawList>,
    head_heights: BTreeMap<u64, f32>,
    choice_trail: Trail,
}

// The nine validated drawing roles precede the font and cursor. Loading,
// language replacement and drawing use exactly the same slot dimensions.
fn dialogue_texture<'a>(
    spec: &'a DialogueArt,
    font: &'a BitmapFont,
    slot: usize,
) -> (&'a str, [u32; 2]) {
    let image = match slot {
        FONT_ATLAS => return (&font.texture, [font.width, font.height]),
        CURSOR_ATLAS => &spec.cursor,
        _ => &spec.textures[slot],
    };
    (&image.path, [image.width, image.height])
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
    formats: CompressedImageFormats,
    read: &impl Fn(&str) -> Result<Vec<u8>>,
) -> Result<Image> {
    let mut image = ui_image(path, size, true, formats, read)?;
    image.sampler = dialogue_sampler(index);
    Ok(image)
}

impl DialogueOverlay {
    fn font(&self) -> &Surface {
        &self.surfaces[FONT_ATLAS]
    }
    fn refresh(
        &mut self,
        spec: &DialogueArt,
        font: &BitmapFont,
        changes: &BTreeMap<usize, Handle<Image>>,
    ) {
        let surfaces = Arc::make_mut(&mut self.surfaces);
        for (&index, image) in changes {
            surfaces[index].source.clone_from(image);
        }
        let masks = Arc::new([0, 1].map(|i| surfaces[i].source.clone()));
        for (index, surface) in surfaces.iter_mut().enumerate() {
            surface.size = dialogue_texture(spec, font, index).1;
            surface.masks = Some(masks.clone());
        }
    }

    fn load(
        spec: &DialogueArt,
        font: &BitmapFont,
        files: &Files,
        image_assets: &mut Assets<Image>,
        formats: CompressedImageFormats,
    ) -> Result<Self> {
        let read = |path: &str| Ok(files.read(path)?.to_vec());
        Self::from_atlas(spec, font, |index, path, size| {
            Ok(image_assets.add(dialogue_image(index, path, size, formats, &read)?))
        })
    }

    fn from_atlas(
        spec: &DialogueArt,
        font: &BitmapFont,
        mut texture: impl FnMut(usize, &str, [u32; 2]) -> Result<Handle<Image>>,
    ) -> Result<Self> {
        let surfaces = (0..=CURSOR_ATLAS)
            .map(|slot| {
                let (path, size) = dialogue_texture(spec, font, slot);
                Ok::<_, anyhow::Error>(Surface {
                    interpolation: if slot < FONT_ATLAS {
                        UiInterpolation::Sample
                    } else {
                        UiInterpolation::Center
                    },
                    ..Surface::new(texture(slot, path, size)?, size)
                })
            })
            .collect::<Result<_>>()?;
        let mut atlas = Self {
            surfaces,
            ..default()
        };
        atlas.refresh(spec, font, &BTreeMap::new());
        Ok(atlas)
    }
    pub(super) fn prepare(&mut self, commands: &mut Commands) {
        self.canvas
            .get_or_insert_with(|| DrawList::new(commands, default()));
    }
    pub(super) fn entities(&self) -> impl Iterator<Item = Entity> + '_ {
        self.canvas.iter().map(|pass| pass.entity)
    }
    pub(super) fn hide(&mut self, commands: &mut Commands) {
        if let Some(canvas) = &self.canvas {
            canvas.clear(commands);
        }
        self.head_heights.clear();
        self.choice_trail = default();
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
        quad([x + 4. - w, y + 8., x + 4., y + 8. + h], uv, white(alpha));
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

/// One displayed request owns its page, selection and glyph interpolation.
/// Camera cuts may detach the window while the glyph fade keeps advancing.
#[derive(Clone, Copy)]
struct DialogueWindow<'a> {
    request: &'a Dialogue,
    player: &'a DialoguePlayer,
    next: Option<&'a DialoguePlayer>,
    choice: Option<&'a resonance_events::dialogue::Choice>,
}

struct DialogueDraw<'a> {
    viewport: DialogueViewport<'a>,
    skin: &'a menu::Skin,
    menu: Option<&'a menu::MenuArtwork>,
    preferences: Option<&'a CustomizeSettings>,
    window: u8,
    cursor: Option<(&'a Handle<Image>, [u32; 2])>,
    tick: u32,
    fraction: f32,
}
impl<'a> DialogueDraw<'a> {
    fn new(
        world: &'a GameWorld,
        resolution: Resolution,
        skin: &'a menu::Skin,
        menu: Option<&'a menu::MenuArtwork>,
    ) -> Self {
        let preferences = world.party.as_ref().map(|p| &p.settings.preferences);
        let window = preferences.map_or(skin.dialogue.selection.mode, |p| p.window);
        Self {
            viewport: DialogueViewport::new(&skin.dialogue, &skin.font, resolution),
            skin,
            menu,
            preferences,
            window,
            cursor: menu.and_then(|m| m.choice_cursor(window)),
            tick: world.tick,
            fraction: 0.,
        }
    }

    fn placement(
        &self,
        state: DialogueWindow<'_>,
        camera: &DialogueCamera,
        next: Option<&DialogueCamera>,
        height: Option<f32>,
    ) -> Result<Placement> {
        let DialogueWindow {
            request, player, ..
        } = state;
        let sample = |player: &DialoguePlayer, camera: &DialogueCamera| -> Result<_> {
            let (rect, pointer, above) = self.viewport.layout(request, player, camera, height)?;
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
        if let Some((next, next_camera)) = state.next.zip(next)
            && request
                .speaker_actor
                .is_none_or(|id| camera.continuous_speaker(next_camera, id))
        {
            let (target, target_pointer, target_above) = sample(next, next_camera)?;
            if above == target_above {
                next_rect = target;
                rect = from_fn(|i| rect[i].lerp(next_rect[i], self.fraction));
                if let (Some(from), Some(to)) = (pointer, target_pointer) {
                    pointer = Some(lerp_components(from, to, self.fraction));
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
    fn window(
        &self,
        batches: &mut DialogueBatches,
        state: DialogueWindow<'_>,
        placement: Placement,
        trail: &mut Trail,
        fill_scale: Option<[f32; 2]>,
    ) -> Result<impl Fn(usize) -> Coverage + use<>> {
        let DialogueWindow {
            request,
            player,
            choice,
            ..
        } = state;
        let rect = placement.rect;
        let frame_rect = self.viewport.frame_rect(rect);
        let opening = player.opening_fraction().is_some();
        let framed = request.flags & flags::FRAMELESS == 0;
        for batch in &mut *batches {
            batch.clear();
        }
        if framed {
            let mut name = speaker(request).peekable();
            let name_width = name.peek().is_some().then(|| {
                name.filter_map(|c| {
                    let advance = self.viewport.font.glyphs.get(&c)?.advance as f32;
                    Some(match self.viewport.widths.get(&c) {
                        Some(w) => f32::from(w / 3),
                        None => (advance - 3.) * self.viewport.layout.speaker_width,
                    })
                })
                .sum()
            });
            let side = if placement.above {
                flags::ABOVE
            } else {
                flags::BELOW
            };
            frame(
                batches,
                frame_rect,
                name_width,
                placement.pointer.filter(|_| !opening),
                (request.flags & !flags::PLACEMENT) | side,
                self.preferences,
                fill_scale,
            );
        }
        // The pulse shares the top frame layer, but never masks the backing.
        let ornaments = batches[layer::TOP_FRAME].len();
        let revealed = player.fully_revealed();
        let pending = choice.is_some_and(|c| c.operation.is_pending());
        let selection = choice
            .filter(|_| revealed && (player.accepts_input() || !pending))
            .map(|c| &c.selection);
        self.text(batches, state, rect, selection)?;
        let last = player.page + 1 == player.pages.len();
        if last && let Some(Selection::Lines(lines)) = selection {
            self.line_selection(batches, trail, lines.selected_line, placement);
        }
        if framed
            && !player.persistent
            && revealed
            && player.accepts_input()
            && (player.page + 1 < player.pages.len()
                || request.flags & flags::TIMED == 0 && !pending)
        {
            let pulse = |tick| {
                let phase = (tick % 90) as f32 * 4.0f32.to_radians();
                (phase.sin().abs() * 255.).trunc() / 255.
            };
            let opacity = pulse(self.tick);
            let tint =
                white(opacity + (pulse(self.tick.wrapping_add(1)) - opacity) * self.fraction);
            let uv = if self.preferences.is_some_and(|s| s.window == 2) {
                [112., 176., 136., 200.]
            } else {
                [224., 120., 248., 144.]
            };
            let bottom = frame_rect[3];
            batches[layer::TOP_FRAME].quad(
                [rect[2] - 28., bottom, rect[2] - 4., bottom + 24.],
                uv,
                tint,
            );
        }
        let [sx, sy] = self.viewport.layout.scale;
        for batch in &mut *batches {
            if opening {
                for color in batch.iter_mut().flat_map(|q| &mut q.colors) {
                    color[3] = (color[3] * 128.).trunc() / 255.;
                }
            }
            for [x, y, _] in positions_mut(batch) {
                *x *= sx;
                *y *= sy;
            }
        }
        // Coverage reads the very same projected vertices and opening alpha as the GPU.
        Coverage::masks(batches, &self.skin.dialogue, ornaments)
    }
    fn text(
        &self,
        batches: &mut DialogueBatches,
        state: DialogueWindow<'_>,
        rect: [f32; 4],
        selection: Option<&Selection>,
    ) -> Result<()> {
        let DialogueWindow {
            request,
            player,
            next,
            ..
        } = state;
        let [left, top, ..] = rect;
        let (mut x, mut y) = (left, top);
        let mut number_highlight = None;
        let page = player.current();
        for (index, glyph) in page.glyphs.iter().take(player.visible).enumerate() {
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
                let device = self
                    .menu
                    .map_or(PromptDevice::Keyboard, menu::MenuArtwork::prompt_device);
                let area = bounds([x, y, DIALOGUE_INPUT_SIZE, DIALOGUE_INPUT_SIZE]);
                let pressed = self.tick % 40 < 20;
                let prompts = input_icons::controller_quads(
                    &self.skin.inputs.atlas,
                    keymap,
                    id.into(),
                    area,
                    pressed,
                    device,
                )?;
                for prompt in prompts {
                    batches[layer::INPUT].quad(prompt.rect, glyph_uv(prompt.uv), white(opacity));
                }
                x += DIALOGUE_INPUT_SIZE;
                continue;
            }
            let spec = self.viewport.glyph(glyph.character)?;
            let crop = self.viewport.widths.get(&glyph.character).copied();
            let advance = body_advance(glyph.character, spec.advance, crop);
            let width = if crop.is_some() {
                advance
            } else {
                body_glyph_width(glyph.character)
            };
            if let Some(Selection::Number(number)) = selection
                && let Some(range) = &page.number
                && index + 1 + usize::from(number.place) == range.end
            {
                number_highlight = Some([x, y, x + advance, y + 25.]);
            }
            let [r, g, b] = glyph.color.map(|c| f32::from(c) / 255.);
            let uv = dialogue_uv(spec.rect, crop);
            batches[layer::FONT].quad(bounds([x, y, width, 25.]), uv, [r, g, b, opacity]);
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
                .viewport
                .font
                .glyphs
                .get(&character)
                .context("uncooked speaker-name glyph")?;
            let crop = self.viewport.widths.get(&character).copied();
            let scale = self.skin.dialogue.layout.speaker_width;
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
            let rect = bounds([x, name_top, width, name_height]);
            batches[layer::FONT].quad(rect, dialogue_uv(spec.rect, crop), [1.; 4]);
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
        choice_trail: &mut Trail,
        line: u8,
        placement: Placement,
    ) {
        use crate::choice_cursor::{drawing_y, overlay_rect as overlay};
        let fraction = self.fraction;
        let [left, top, right, _] = placement.rect;
        let row = f32::from(line) * 25.;
        let y = drawing_y(top + row);
        let highlight = &mut batches[layer::FONT];
        let mut style = self.skin.dialogue.selection.clone();
        style.mode = self.window;
        let cursor = self.menu.map(|m| m.cursor_style(self.window));
        if let Some(cursor) = cursor {
            [style.bob_amplitude, style.bob_step] = cursor.cursor_motion;
        }
        style.color = self.preferences.map_or(style.color, |p| p.colors.selection);
        let mut color = style.color.map(|v| f32::from(v) / 255.);
        color[3] = f32::from(u16::from(style.color[3]) * 128 / 255) / 255.;
        if style.mode == 0 {
            highlight.quad(overlay([left, y + 24., right, y + 26.]), [0.5; 4], color);
        } else {
            // Draw nine one-pixel highlight rows over the text.
            for (row, offset) in style.row_offsets.into_iter().enumerate() {
                let offset = f32::from(offset);
                let top = y + 10. + row as f32 - 0.5;
                highlight.quad(
                    overlay([left + 8. - offset, top, right - 8. + offset, top + 1.]),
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
        let current = position(placement.committed_rect, self.tick);
        let next_tick = self.tick.wrapping_add(1);
        let next = position(placement.next_rect, next_tick);
        let mut image = |kind: Cursor, at| {
            let size = self.cursor.map_or(
                [
                    self.skin.dialogue.cursor.width,
                    self.skin.dialogue.cursor.height,
                ],
                |(_, size)| size,
            );
            kind.draw(at, size.map(|n| n as f32), |rect, uv, color| {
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
            let at = from_fn(|i| (from[i] as f32).lerp(to[i] as f32, fraction));
            image(Cursor::Trail(alpha), at);
        }
        image(Cursor::Hand(255), current.lerp(next, fraction).to_array());
    }
    #[allow(clippy::too_many_arguments)]
    fn render(
        mut self,
        overlay: &mut DialogueOverlay,
        world: &GameWorld,
        dialogue: &BTreeMap<u8, DialoguePlayer>,
        camera: DialogueCamera,
        future: Option<DialogueEndpoint>,
        presentation_tick: u32,
        heads: &BTreeMap<i32, Vec3>,
        commands: &mut Commands,
    ) -> Result<()> {
        let DialogueOverlay {
            surfaces,
            canvas,
            head_heights,
            choice_trail,
            ..
        } = overlay;
        if dialogue.is_empty() && world.dialogue.is_empty() {
            head_heights.clear();
            if let Some(canvas) = canvas {
                canvas.clear(commands);
            }
            return Ok(());
        }
        self.tick = presentation_tick;
        self.fraction = future.as_ref().map_or(0., |f| f.alpha);
        // Framed widescreen windows tile a continuous backing at one
        // texel per pixel on the 1280×720 canvas.
        let fill_scale = self.viewport.canvas_scale().filter(|_| self.window != 0);
        let mut slots = layer::TEXTURES;
        if let Some(p) = self.preferences {
            let fill = if p.window == 0 && p.background == 5 {
                8
            } else {
                usize::from(p.background) + 2
            };
            slots[layer::FILL] = fill;
            slots[layer::BEVEL] = fill;
        }
        let mut bindings = slots.map(|slot| surfaces[slot].clone());
        let inputs = &self.skin.inputs;
        bindings[layer::INPUT] = Surface::new(inputs.image.clone(), inputs.atlas.size);
        if let Some((source, size)) = self.cursor {
            bindings[layer::CURSOR] = Surface::new(source.clone(), size);
        }
        if fill_scale.is_some() {
            // The frame atlas already uses linear repeat sampling.
            bindings[layer::FILL].sampling = Some(surfaces[0].source.clone());
        }
        // Reuse the same CPU buffers for every speaker in this frame.
        let mut batches = DialogueBatches::default();
        head_heights.retain(|operation, _| {
            world
                .dialogue
                .values()
                .any(|d| d.operation.id() == *operation)
        });
        for request in world.dialogue.values() {
            if let Some(id) = request.speaker_actor
                && let Some(head) = heads.get(&id)
                && let Some(position) = camera.speaker_position(id, self.viewport.attached)
            {
                // Measure once so animated head motion does not move the box.
                head_heights
                    .entry(request.operation.id())
                    .or_insert(((*head - position).dot(camera.up)).trunc() + HEAD_ANCHOR_PADDING);
            }
        }
        let future = future.as_ref();
        let visible = dialogue.iter().filter_map(|(&slot, player)| {
            let request = displayed_dialogue(player, world.dialogue.get(&slot))?;
            let next = future.and_then(|e| e.players.get(&slot));
            Some((
                usize::from(slot),
                DialogueWindow {
                    request,
                    player,
                    next: next.filter(|n| {
                        n.operation.id() == player.operation.id() && n.page == player.page
                    }),
                    choice: world.choices.get(&slot),
                },
            ))
        });
        canvas
            .as_ref()
            .context("dialogue layer was not prepared")?
            .paint(commands, |draw| {
                for (slot, state) in visible {
                    (slot < usize::from(DIALOGUE_SLOTS))
                        .require("dialogue layer was not prepared")?;
                    let base = 10. + slot as f32 * 20.;
                    let height = head_heights.get(&state.request.operation.id()).copied();
                    let placement = self.placement(
                        state,
                        &camera,
                        future.and_then(|e| e.camera.as_ref()),
                        height,
                    )?;
                    let mask =
                        self.window(&mut batches, state, placement, choice_trail, fill_scale)?;
                    for (index, batch) in batches.iter().enumerate() {
                        if batch.is_empty() {
                            continue;
                        }
                        // Cutting away the widescreen backing under filtered edges exposes the scene.
                        let surface = &mut bindings[index];
                        if fill_scale.is_none() {
                            surface.coverage = mask(index);
                        }
                        draw(base + index as f32, surface, batch);
                    }
                }
                Ok(())
            })
    }
}

struct DialogueCamera<'a> {
    world: &'a GameWorld,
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

    fn field(world: &'a GameWorld) -> Self {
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
    fn battle(world: &'a GameWorld, frame: &resonance_battle::BattleFrame) -> Result<Self> {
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
    let Some(art) = art.as_deref_mut() else {
        return;
    };
    let enabled = session
        .as_ref()
        .and_then(|s| s.field().events.world.party.as_ref())
        .is_none_or(|p| p.settings.preferences.movie_subtitles);
    let position = movie
        .audio_sink(&sinks)
        .map(super::audio_output::Sink::position);
    let cue = movie
        .timeline_frame(position)
        .filter(|_| enabled && art.ready(&images))
        .and_then(|frame| {
            // Subtitle cue frames are one-based; the decoded movie frame is zero-based.
            movie
                .subtitles
                .iter()
                .rev()
                .find(|cue| cue.frame <= frame + 1)
        });
    let subtitle_layer = art.hud.as_ref().map(|hud| &hud.subtitle);
    let Some(cue) = cue else {
        if let Some(layer) = subtitle_layer {
            layer.show(false, &mut commands);
        }
        return;
    };
    let skin = art.menu.skin();
    draw_subtitle(
        cue,
        &skin.font,
        &skin.dialogue.glyph_widths,
        subtitle_layer,
        art.dialogue.font(),
        &mut commands,
        &mut failures,
    );
}

fn draw_subtitle(
    cue: &resonance_content::font::SubtitleCue,
    font: &BitmapFont,
    widths: &BTreeMap<char, u16>,
    layer: Option<&DrawList>,
    surface: &Surface,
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
            if let Some(layer) = layer {
                layer.show(false, commands);
            }
            return Ok(());
        }
        let layer = layer.context("subtitle layer was not prepared")?;
        layer.paint(commands, |draw| draw(1., surface, &batch));
        Ok(())
    })();
    if let Err(error) = result {
        if let Some(layer) = layer {
            layer.show(false, commands);
        }
        failures.skip("movie subtitle rendering", error);
    }
}
fn horizontal_extent(quads: &[UiQuad]) -> (f32, f32) {
    quads.iter().flat_map(|q| &q.positions).fold(
        (f32::INFINITY, f32::NEG_INFINITY),
        |(left, right), &[x, ..]| (left.min(x), right.max(x)),
    )
}
fn inset_uv(rect: [u32; 4]) -> [f32; 4] {
    let [u, v, w, h] = rect.map(|n| n as f32);
    [u, v, u + w * 255. / 256., v + h * 255. / 256.]
}

fn centered([x, y]: [f32; 2], [w, h]: [f32; 2]) -> [f32; 4] {
    [x - w * 0.5, y - h * 0.5, x + w * 0.5, y + h * 0.5]
}

fn glyph_uv(rect: [u32; 4]) -> [f32; 4] {
    bounds(rect.map(|v| v as f32))
}
pub(in crate::field_ui) fn bounds([x, y, w, h]: [f32; 4]) -> [f32; 4] {
    [x, y, x + w, y + h]
}
fn white(alpha: f32) -> [f32; 4] {
    [1., 1., 1., alpha]
}
fn tint(alpha: u8) -> [f32; 4] {
    white(f32::from(alpha) / 255.)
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
        from_fn(|i| (origin[i] + (rect[i] + half[i] - origin[i]) * fraction).trunc());
    [
        (center[0] - half[0] * fraction).trunc(),
        (center[1] - half[1] * fraction).trunc(),
        (center[0] + half[0] * fraction).trunc(),
        (center[1] + half[1] * fraction).trunc(),
    ]
}

fn scene_ndc(camera: &Transform, fov_degrees: f32, point: Vec3, resolution: Resolution) -> Vec3 {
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
fn scene_ui_point(ndc: Vec3, resolution: Resolution) -> Vec2 {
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
    resolution: Resolution,
) -> [f32; 2] {
    let ndc = scene_ndc(camera, fov_degrees, point, resolution);
    if resolution == Resolution::default() {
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
    font: &'a BitmapFont,
    attached: &'a BTreeMap<i32, Vec3>,
    resolution: Resolution,
    layout: DialogueLayout,
    widths: &'a BTreeMap<char, u16>,
}
impl<'a> DialogueViewport<'a> {
    fn new(spec: &'a DialogueArt, font: &'a BitmapFont, resolution: Resolution) -> Self {
        static EMPTY: BTreeMap<i32, Vec3> = BTreeMap::new();
        Self {
            font,
            attached: &EMPTY,
            resolution,
            layout: spec.layout,
            widths: &spec.glyph_widths,
        }
    }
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
    /// Diagnostics expose resolved screen positions without transient opening motion.
    fn screen_layout(
        self,
        request: &Dialogue,
        player: &DialoguePlayer,
        world: &GameWorld,
        height: Option<f32>,
    ) -> Result<([f32; 4], Option<[f32; 2]>)> {
        let ([left, top, right, bottom], pointer, _) =
            self.layout(request, player, &DialogueCamera::field(world), height)?;
        let [left, top] = self.screen([left, top]);
        let [right, bottom] = self.screen([right, bottom]);
        Ok(([left, top, right, bottom], pointer.map(|p| self.screen(p))))
    }

    fn glyph(self, c: char) -> Result<&'a resonance_content::font::Glyph> {
        self.font
            .glyphs
            .get(&c)
            .with_context(|| format!("uncooked dialogue glyph {c:?}"))
    }

    fn dimensions(self, player: &DialoguePlayer) -> Result<[f32; 2]> {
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
                } else if let Some(width) = self.widths.get(&glyph.character) {
                    x += proportional_width(*width, 1.);
                } else {
                    // Box sizing retains control boundaries; glyph placement does not.
                    let measured = glyph
                        .measured_character(page.glyphs.get(index + 1).map(|next| next.character));
                    let advance = self.glyph(measured)?.advance;
                    x += body_advance(glyph.character, advance, None);
                }
            }
            width = width.max(x);
            height = height.max(lines * 25.);
        }
        Ok([width, height])
    }

    fn layout(
        self,
        request: &Dialogue,
        player: &DialoguePlayer,
        camera: &DialogueCamera,
        head_height: Option<f32>,
    ) -> Result<([f32; 4], Option<[f32; 2]>, bool)> {
        let wide = self.layout.widescreen;
        let unit_y = 1. / (1.5 * self.layout.scale[1]);
        let [width, height] = match request.dimensions {
            Some([w, h]) if wide => [
                f32::from(w) / (1.5 * self.layout.scale[0]),
                f32::from(h) * unit_y,
            ],
            Some(size) => size.map(f32::from),
            None => self.dimensions(player)?,
        };
        let actor = request
            .speaker_actor
            .and_then(|id| camera.speaker_position(id, self.attached));
        // Screen anchors remain usable without a scene camera.
        let project = |offset: f32, below| {
            let Some((position, transform)) = actor.zip(camera.transform.as_ref()) else {
                return [320., 240.];
            };
            let point = position + camera.up * offset;
            if wide {
                let ndc = scene_ndc(transform, camera.fov_degrees, point, self.resolution);
                let pad = if below { 76. } else { 0. };
                return self.canvas([
                    (640. * (1. + ndc.x)).ceil().clamp(-pad, 1280. + pad),
                    (360. * (1. - ndc.y)).ceil().clamp(-pad, 720. + pad),
                ]);
            }
            self.local(project_dialogue_point(
                transform,
                camera.fov_degrees,
                point,
                self.resolution,
            ))
        };
        let mut pointer = actor
            .filter(|_| {
                request.flags & flags::POINTER != 0
                    || matches!(request.anchor, DialogueAnchor::Actor(_))
            })
            .map(|_| project(80., false));
        let mut above = if wide && request.flags & flags::AUTO_SIDE != 0 {
            pointer.is_none_or(|[_, y]| y >= self.canvas([640., 284.])[1])
        } else {
            box_above_speaker(request.flags, pointer.map(|p| self.screen(p)))
        };
        let [left_margin, top_margin] = if wide {
            let [left, top] = self.canvas([137., 95.]);
            let edge = 320. - self.resolution.ui_size().x / 2.;
            [left.max(self.local([edge, 0.])[0] + FRAME_MARGIN), top]
        } else {
            self.local([0., 0.]).map(|v| v + FRAME_MARGIN)
        };
        let right_limit = (640. - left_margin - width).max(left_margin);
        let bottom_limit = (480. - top_margin - height).max(top_margin);
        let half_width = self.half_extent(width, 0);
        let half_height = self.half_extent(height, 1);
        let (mut left, mut top, clamp) = match request.anchor {
            DialogueAnchor::ScreenGrid(grid) => {
                let [x, y] = self.grid(grid);
                (x - half_width, y - half_height, true)
            }
            DialogueAnchor::Screen([x, y]) => {
                let [x, y] = if x == 0. && y == 0. {
                    [320., 240.]
                } else {
                    self.canvas([x, y])
                };
                (x - half_width, y - half_height, false)
            }
            DialogueAnchor::Actor(_) => {
                let head = project(
                    head_height.unwrap_or(170.) + f32::from(request.height_offset),
                    false,
                );
                let mut upper_top = head[1] - height - if wide { 43. * unit_y } else { 24. };
                if above
                    && request.flags & flags::FRAMELESS == 0
                    && actor.is_some()
                    && let Some(head_height) = head_height
                {
                    // Keep the intended placement unless the visible tail intrudes
                    // into the sampled head's screen-space clearance. Unmeasured
                    // anchors, including battle dialogue, retain their placement.
                    upper_top = upper_top.clamp(top_margin, bottom_limit);
                    let head_y = project(head_height - HEAD_ANCHOR_PADDING, false)[1];
                    let frame_bottom = |top| self.frame_rect([0., top, width, top + height])[3];
                    let tip_y = frame_bottom(upper_top) + POINTER_REACH;
                    let correction = (tip_y - (head_y - self.layout.head_clearance)).max(0.);
                    upper_top -= correction;
                    // At the upper margin the pointer can reach the speaker.
                    // Move below only if the window itself would cover their head.
                    if upper_top < top_margin {
                        above = frame_bottom(top_margin) + 16. <= head_y;
                    }
                }
                let [x, y] = if above { head } else { project(0., true) };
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
            let [min_x, min_y] = self.canvas([96., 54.]);
            left = left.max(min_x);
            top = top.max(min_y);
        }
        if !wide {
            left = left.trunc();
            top = top.trunc();
        }
        Ok(([left, top, left + width, top + height], pointer, above))
    }
}

const DIALOGUE_INPUT_SIZE: f32 = 24.;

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
    preferences: Option<&CustomizeSettings>,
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
    let colors = if plain {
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
        [fill, mid, color(rgb.map(|v| v / 2)), mid]
    } else {
        [fill; 4]
    };
    batch[FILL].gradient([x0 - dx, y0 - dy, x1 + dx, y1 + dy], uv, colors, 0.);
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
#[derive(Clone, Copy, Debug, Default, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct UiVertex {
    pub position: [f32; 3],
    pub uv: [f32; 2],
    pub pattern_uv: [f32; 2],
    pub color: [f32; 4],
    pub bounds: [f32; 4],
}
impl UiVertex {
    fn layout() -> VertexBufferLayout {
        VertexBufferLayout {
            array_stride: std::mem::size_of::<Self>() as u64,
            step_mode: VertexStepMode::Vertex,
            // UiVertex is Pod, so these attributes are tightly packed.
            attributes: wgpu::vertex_attr_array![
                0 => Float32x3, 2 => Float32x2, 3 => Float32x2, 4 => Float32x4, 5 => Float32x4
            ]
            .into(),
        }
    }
}

/// A complete clockwise cell. Geometry, glyph and gradient cannot become
/// misaligned when batches are clipped, concatenated or reused next frame.
#[derive(Clone, PartialEq)]
struct UiQuad {
    positions: [[f32; 3]; 4],
    uv: [[f32; 2]; 4],
    colors: [[f32; 4]; 4],
    pattern: Option<[[f32; 2]; 4]>,
    /// Original source cell for clipped quads and authored subregions.
    source: Option<[f32; 4]>,
}

impl UiQuad {
    /// Clip the final corners and gradient, retaining the original sampling cell.
    fn clip_axis<const AXIS: usize>(&mut self, first: f32, last: f32) {
        // Vertices run left to right in X and top to bottom (decreasing) in Y.
        let (low, high, edges) = if AXIS == 0 {
            (first, last, [(0, 1), (3, 2)])
        } else {
            (last, first, [(0, 3), (1, 2)])
        };
        let from = self.positions[0][AXIS];
        let to = self.positions[2][AXIS];
        if (AXIS == 1 && from <= to) || (AXIS == 0 && from >= to) {
            return;
        }
        if from.min(to) < low || from.max(to) > high {
            self.source
                .get_or_insert_with(|| Batch::uv_bounds(&self.uv));
        }
        for (a, b) in edges {
            let (uv0, uv1) = (self.uv[a], self.uv[b]);
            let (c0, c1) = (self.colors[a], self.colors[b]);
            for j in [a, b] {
                let value = self.positions[j][AXIS].clamp(low, high);
                let t = ((from - value) / (from - to)).clamp(0., 1.);
                self.positions[j][AXIS] = value;
                self.uv[j] = lerp_components(uv0, uv1, t);
                self.colors[j] = lerp_components(c0, c1, t);
            }
        }
    }
}

#[derive(Default, Clone, PartialEq, Deref, DerefMut)]
struct Batch(Vec<UiQuad>);

fn positions_mut(quads: &mut [UiQuad]) -> impl Iterator<Item = &mut [f32; 3]> {
    quads.iter_mut().flat_map(|q| &mut q.positions)
}

fn lerp_components<const N: usize>(from: [f32; N], to: [f32; N], alpha: f32) -> [f32; N] {
    from_fn(|i| from[i] + (to[i] - from[i]) * alpha)
}

impl Batch {
    // All UI primitives are four corners in clockwise canvas order.
    const TRIANGLES: [usize; 6] = [0, 2, 1, 0, 3, 2];

    fn single(rect: [f32; 4], uv: [f32; 4], color: [f32; 4]) -> Self {
        let mut batch = Self::default();
        batch.quad(rect, uv, color);
        batch
    }
    fn screen(alpha: f32) -> Self {
        Self::single([0., 0., 640., 480.], [0., 0., 1., 1.], white(alpha))
    }

    /// Geometry and color may move; changing glyphs, atlas frames and topology
    /// remain discrete so input speculation cannot morph unrelated UI content.
    fn interpolate(&mut self, next: &Self, alpha: f32) {
        if self.len() != next.len() {
            return;
        }
        for (cell, target) in self.iter_mut().zip(next.iter()) {
            if cell.uv != target.uv {
                continue;
            }
            for i in 0..4 {
                cell.positions[i] = lerp_components(cell.positions[i], target.positions[i], alpha);
                cell.colors[i] = lerp_components(cell.colors[i], target.colors[i], alpha);
            }
        }
    }

    fn quad(&mut self, rect: [f32; 4], uv: [f32; 4], color: [f32; 4]) -> &mut UiQuad {
        self.gradient(rect, uv, [color; 4], 0.)
    }
    fn gradient(
        &mut self,
        [left, top, right, bottom]: [f32; 4],
        [u0, v0, u1, v1]: [f32; 4],
        colors: [[f32; 4]; 4],
        skew: f32,
    ) -> &mut UiQuad {
        self.push_mut(UiQuad {
            positions: [
                [left - 320. + skew, 240. - top, 0.],
                [right - 320. + skew, 240. - top, 0.],
                [right - 320., 240. - bottom, 0.],
                [left - 320., 240. - bottom, 0.],
            ],
            uv: [[u0, v0], [u1, v0], [u1, v1], [u0, v1]],
            colors,
            source: None,
            pattern: None,
        })
    }
    fn uv_bounds(quad: &[[f32; 2]]) -> [f32; 4] {
        let lower: [f32; 2] =
            from_fn(|axis| quad.iter().map(|uv| uv[axis]).fold(f32::INFINITY, f32::min));
        let upper: [f32; 2] = from_fn(|axis| {
            quad.iter()
                .map(|uv| uv[axis])
                .fold(f32::NEG_INFINITY, f32::max)
        });
        [lower[0], lower[1], upper[0], upper[1]]
    }
    fn triangles(&self, surface: &Surface) -> impl ExactSizeIterator<Item = [UiVertex; 6]> + '_ {
        let size = surface.size.map(|v| v as f32);
        let offset = surface.offset.map(f32::from);
        let normalize = move |value: f32, i: usize| {
            let packed = if offset == [0.; 2] {
                value
            } else {
                value + offset[i]
            };
            packed / size[i]
        };
        let uv = move |at: [f32; 2]| from_fn(|i| normalize(at[i], i));
        self.iter().map(move |quad| {
            let cell = quad.source.unwrap_or_else(|| Self::uv_bounds(&quad.uv));
            let bounds = from_fn(|i| normalize(cell[i], i % 2));
            let corners: [_; 4] = from_fn(|i| UiVertex {
                position: quad.positions[i],
                uv: uv(quad.uv[i]),
                pattern_uv: quad
                    .pattern
                    .as_ref()
                    .map_or([0.; 2], |pattern| uv(pattern[i])),
                color: quad.colors[i],
                bounds,
            });
            Self::TRIANGLES.map(|i| corners[i])
        })
    }
}

#[cfg(test)]
impl Batch {
    fn only(&self) -> &UiQuad {
        let [quad] = self.as_slice() else {
            panic!("expected one quad, got {}", self.len())
        };
        quad
    }

    // The reference archive and JSON previews store flat columns.
    fn positions(&self) -> Vec<[f32; 3]> {
        self.iter().flat_map(|q| q.positions).collect()
    }
    fn uv(&self) -> Vec<[f32; 2]> {
        self.iter().flat_map(|q| q.uv).collect()
    }
    fn colors(&self) -> Vec<[f32; 4]> {
        self.iter().flat_map(|q| q.colors).collect()
    }
}
#[cfg(test)]
pub(crate) mod fixture;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::prelude::*;
    use crate::{
        field_view::{RecoverField, advance_live},
        field_warm,
        input::Controls,
        menu_backdrop as backdrop,
        new_game::{PreparedSkit, Session},
    };
    use resonance_game::{menu::Page, skit::Playback};
    use std::sync::atomic::Ordering;

    const UNUSED: &str = "missing-unused-menu-portrait.ktx2";
    const SELECTED: &str = "missing-selected-world-map.ktx2";
    const ESSENTIAL: &str = "missing-essential-dialogue.ktx2";
    const PORTRAIT: &str = "missing-active-skit.ktx2";

    // CPU preparation sees healthy pixels in the overlay. The AssetServer
    // opens only the base directory so each image fails independently.
    fn failure_overlay(root: &Path, overlay: &crate::test_support::Overlay) -> Result<Library> {
        use resonance_content::preparation::JSON_LIMIT;
        let base = crate::test_support::Install::at(root.to_owned())?.base;
        let redirect = |path: &mut String, missing: &str| -> Result<()> {
            fs::copy(root.join(&*path), overlay.path().join(missing))?;
            *path = missing.to_owned();
            Ok(())
        };
        let mut menu: resonance_content::menu::document::Definition =
            base.snapshot().json("ui/menu.jsonc", JSON_LIMIT)?;
        for (role, missing) in [("sylvarant_map", SELECTED), ("kratos_portrait", UNUSED)] {
            redirect(&mut menu.images.get_mut(role).unwrap().path, missing)?;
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
        overlay.save("ui/menu.jsonc", &menu)?;
        overlay.save(DialogueArt::PATH, &dialogue)?;
        overlay.save(portrait_path, &portrait)?;
        overlay.open(root)
    }

    fn failure_session(
        library: &Library,
        paranoid: bool,
    ) -> Result<(Session, Playback, resonance_events::EventRuntime)> {
        let (package, checkpoint) =
            crate::test_support::iselia(library, Diagnostics::new(paranoid))?;
        let mut session = Arc::new(package).resume(&checkpoint)?;
        session.audio = None;
        // The script owns the preview. Dropping its world cancels the request.
        let bytes = fixture::call(symphonia_script::NativeCall::PreviewSkit, &[600]);
        let caller = resonance_events::EventRuntime::new(
            Arc::new(symphonia_script::Program::decode(&bytes)?),
            session.events.resources().clone(),
        )?;
        let request = caller
            .world
            .skit_request
            .as_ref()
            .context("preview did not request skit")?;
        let selected = PreparedSkit::capture(
            session.files(),
            session.events.resources(),
            request.key.clone(),
            session.audio_assets().clone(),
            session.events.skit_assets()?,
            || false,
        )?;
        let field = session.field_mut();
        field.events.world.skit_request = Some(request.clone());
        field.activate_skit(selected.prepared)?;
        for _ in 0..300 {
            field.step(Default::default())?;
            let Some(active) = field.active_skit.as_ref() else {
                continue;
            };
            let Some(portrait) = active
                .events
                .world
                .skit
                .as_ref()
                .and_then(|s| s.portraits.values().next())
            else {
                continue;
            };
            let catalog = active.events.resources().skits.as_ref().unwrap();
            assert_eq!(
                catalog.portrait(portrait.resource).unwrap().images[0].image,
                PORTRAIT
            );
            let playback = field.active_skit.take().unwrap();
            session.reload(checkpoint)?;
            session.audio = None;
            return Ok((session, playback, caller));
        }
        anyhow::bail!("skit did not publish a portrait")
    }

    fn failure_app(root: &Path, session: Session) -> Result<(App, Handle<Image>, Handle<Image>)> {
        use crate::materials::TitleSurface;
        use bevy::image::CompressedImageFormats;
        let mut app = crate::test_support::image_app(root);
        app.init_asset::<Mesh>()
            .init_asset::<TitleSurface>()
            .init_asset::<backdrop::Material>()
            .init_resource::<Controls>()
            .init_resource::<crate::display::Display>()
            .init_resource::<crate::scene::SampledImages>()
            .init_resource::<field_warm::Shared>()
            .init_resource::<crate::loading::Resident>()
            .add_message::<AppExit>();
        let world = app.world_mut();
        let mesh = TestApp::add_asset(world, Mesh::from(Rectangle::new(640., 480.)));
        let image = TestApp::add_asset(world, Image::default());
        let material = TestApp::add_asset(world, backdrop::Material::visible(image));
        world.spawn((backdrop::Quad, Mesh2d(mesh), MeshMaterial2d(material)));
        let server = world.resource::<AssetServer>().clone();
        let field_art = crate::field_view::prepared_live_test_art(&session, &server);
        let files = session.files();
        let effects = crate::field_effects::Artwork::load(
            session.field_package(),
            &crate::model_asset::Loader::new(&server, Default::default()),
            &mut world.resource_mut::<Assets<TitleSurface>>(),
            None,
        )?;
        let mut art = Artwork::load_with(
            session.field_assets(),
            &server,
            &mut world.resource_mut(),
            CompressedImageFormats::NONE,
            &files,
            &Resident::default(),
        )?;
        let [unused, map, skit] =
            [UNUSED, SELECTED, PORTRAIT].map(|path| server.load::<Image>(path));
        let essential = art.dialogue.surfaces[0].source.clone();
        // Inject publication for the remaining images. Failures come from the real loader.
        let mut images = world.resource_mut::<Assets<Image>>();
        for image in art
            .dialogue
            .surfaces
            .iter()
            .map(|s| &s.source)
            .chain(art.overlays.images())
            .chain(art.menu.images())
            .chain([&effects.flashback_mask])
        {
            if ![&unused, &essential, &map].contains(&image) {
                images.insert(image.id(), Image::default())?;
            }
        }
        art.prepare(&mut world.commands());
        world.flush();
        world.insert_resource(art);
        world.insert_resource(effects);
        world.insert_resource(field_art);
        world.insert_resource(session);
        crate::field_weapons::without_models_for_test(world);
        app.wait(
            10,
            "missing image did not finish failing",
            |_| {
                [&unused, &skit, &essential, &map].into_iter().all(|image| {
                    matches!(
                        server.get_load_state(image.id()),
                        Some(bevy::asset::LoadState::Failed(_))
                    )
                })
            },
            App::update,
        );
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
        observe!(format_args!("strict policy {paranoid}");
            world.resource::<Messages<AppExit>>().is_empty() => !paranoid;
            world.contains_resource::<RecoverField>() => !paranoid;
        );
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
        let art = world.resource::<Artwork>();
        assert!(
            art.common_layers()
                .all(|l| world.get::<UiCanvas>(l.entity).is_some())
        );
        let mut prepared = 0;
        for (surface, essential) in art.prepared_layers() {
            if essential || surface.images_ready(world.resource()) {
                assert_ne!(surface.source.id(), unused.id());
                assert!(surface.images_ready(world.resource()));
                prepared += 1;
            }
        }
        assert!(prepared > 0, "startup must prepare actual UI draws");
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
            world.run_once(draw_menu);
            world.flush();
        };
        let before = field(world).events.tick();
        world.run_once(advance_live);
        assert!(field(world).events.tick() > before);
        assert!(
            log.entries().is_empty(),
            "unused optional image was diagnosed"
        );
        let tap = fixture::tap(resonance_events::input::Button::Menu);
        world.resource_mut::<Session>().field_mut().step(tap)?;
        draw(world);
        assert!(!ready(world)?);
        world.resource_scope(|world, mut images: Mut<Assets<Image>>| {
            menu_art(world).upload(&mut images)
        })?;
        world.resource::<MenuDraws>().complete();
        assert!(ready(world)?);
        assert!(!menu_art(world).layers.is_empty());
        let retained = {
            let mut session = world.resource_mut::<Session>();
            let menu = session.field_mut().menu.as_mut().unwrap();
            let party = serde_json::to_value(menu.party())?;
            menu.start_at(Page::WorldMap);
            menu.prime_page()?;
            party
        };
        world.run_once(advance_live);
        draw(world);
        menu_art(world).assert_hidden(world);
        let menu = field(world).menu.as_ref().unwrap();
        let fallback = if paranoid { Page::WorldMap } else { Page::Main };
        observe!("failed world map";
            world.resource::<Messages<AppExit>>().is_empty() => !paranoid;
            menu.page() => fallback;
            serde_json::to_value(menu.party())? => retained;
            log.entries().len() => 1;
            log.entries()[0].message.contains(SELECTED);
        );
        if !paranoid {
            draw(world);
            world.resource_mut::<Session>().menu_mut().unwrap().closed = true;
            world.run_once(advance_live);
            assert!(field(world).menu.is_none());
            world.run_once(draw_menu);
            world.run_once(advance_live);
            assert!(field(world).events.tick() > before + 1);
        }
        Ok(())
    }

    #[test]
    #[ignore = "requires locally cooked field/menu assets; CPU field advancement and image failure only"]
    fn optional_images_do_not_freeze_field_and_failed_page_recovers_by_policy() -> Result<()> {
        let root = crate::test_support::asset_root();
        let overlay = crate::test_support::Overlay::new()?;
        let library = failure_overlay(&root, &overlay)?;
        for paranoid in [false, true] {
            let (session, playback, caller) = failure_session(&library, paranoid)?;
            let completion = &caller.world.skit_request.as_ref().unwrap().operation;
            assert!(completion.is_pending());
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
            let failure =
                crate::test_support::until(10, 0, "portrait did not report failure", || {
                    app.run_once(advance_live);
                    app.world_mut().flush();
                    if log.entries().len() > before_failure {
                        return Ok(Some(()));
                    }
                    app.update();
                    std::thread::yield_now();
                    Ok(None)
                });
            failure.with_context(|| {
                let session = app.read_resource::<Session>();
                let state = &session.events.world;
                format!(
                    "skit ready={}, capturing={}, pending mixer={}, transition={}, resources={}, movie={}, battle={}",
                    session.ready_for_field,
                    session.media_capturing(),
                    session.audio.is_some(),
                    state.field_transition.is_some(),
                    state.resource_requests.len(),
                    state.blocked_by_movie(),
                    session.events.battle_pending()
                )
            })?;
            // A required portrait stops this scene without completing the script.
            let world = app.world();
            check_policy(world, paranoid);
            observe!("failed skit";
                completion.is_pending();
                field(world).active_skit.is_some();
                field(world).events.tick() => before_skit;
                log.entries().last().unwrap().scope => "field skit artwork";
            );
        }
        Ok(())
    }

    #[test]
    fn invalid_subtitles_hide_stale_text_and_honor_error_policy() {
        use resonance_content::font::{SubtitleCue, SubtitleLine};
        for paranoid in [false, true] {
            for (unprepared, reason) in [
                (true, "subtitle layer was not prepared"),
                (false, "uncooked subtitle glyph"),
            ] {
                let mut world = World::new();
                let log = diagnostics(&mut world, paranoid);
                world.init_resource::<Messages<AppExit>>();
                let font = fixture::font(1, [0, 0, 1, 1], unprepared.then_some(('A', 1)));
                let cue = SubtitleCue {
                    frame: 1,
                    lines: vec![SubtitleLine {
                        position: [0.; 2],
                        widescreen_glyph_size: None,
                        text: "A".into(),
                    }],
                };
                let layer = (!unprepared).then(|| {
                    let mut commands = world.commands();
                    let layer = DrawList::new(&mut commands, default());
                    layer.paint(&mut commands, |draw| {
                        draw(0., &Surface::default(), &Batch::screen(1.))
                    });
                    layer
                });
                world.flush();
                let entity = layer.as_ref().map(|l| l.entity);
                let draw =
                    move |mut commands: Commands, mut failures: crate::field_view::Failures| {
                        draw_subtitle(
                            &cue,
                            &font,
                            &Default::default(),
                            layer.as_ref(),
                            &Surface::default(),
                            &mut commands,
                            &mut failures,
                        );
                    };
                world.run_once(draw);
                world.flush();
                if let Some(entity) = entity {
                    assert_eq!(*world.component::<Visibility>(entity), Visibility::Hidden);
                }
                observe!(reason;
                    world.resource::<Messages<AppExit>>().is_empty() => !paranoid;
                    log.entries()[0].message.contains(reason);
                );
            }
        }
    }

    #[test]
    fn empty_layer_hides_and_can_show_again_without_mesh_assets() {
        let mut world = World::new();
        let layer = DrawList::new(&mut world.commands(), default());
        let mut surface = Surface::default();
        world.flush();
        let batch = Batch::single([20., 30., 60., 90.], [0., 0., 8., 16.], [0.5; 4]);
        for _ in 0..2 {
            let mut frame = crate::materials::GeometryFrame::default();
            for (size, copied) in [([8, 16], 6), ([8, 16], 0), ([16, 16], 6)] {
                surface.size = size;
                layer.paint(&mut world.commands(), |draw| draw(0., &surface, &batch));
                world.flush();
                frame.begin();
                world.component::<UiCanvas>(layer.entity).draws()[0].append_to(&mut frame);
                frame.finish();
                observe!(format_args!("visible at {size:?}");
                    *world.component::<Visibility>(layer.entity) => Visibility::Inherited;
                    frame.vertices.len() => 6;
                    frame.vertices[0].position => [-300.,210.,0.];
                    frame.vertices[1].uv => [8./size[0] as f32,1.];
                    frame.copied_vertices => copied;
                );
            }
            layer.paint(&mut world.commands(), |draw| draw(0., &surface, &[]));
            world.flush();
            assert_eq!(
                *world.component::<Visibility>(layer.entity),
                Visibility::Hidden
            );
            frame.begin();
            assert!(world.component::<UiCanvas>(layer.entity).draws().is_empty());
            frame.finish();
            assert!(frame.vertices.is_empty());
        }
    }

    #[test]
    fn clipped_cells_retain_source_bounds_after_reclipping_and_append() {
        let mut clipped = Batch::default();
        clipped.quad([0., 0., 4., 4.], [4., 4., 0., 0.], [1.; 4]);
        clipped[0].clip_axis::<1>(239., 237.);
        clipped[0].clip_axis::<1>(238.5, 237.5);
        resonance_content::observe!(clipped[0].uv[0] => [4., 2.5], clipped[0].uv[2] => [0., 1.5]);

        let mut batch = Batch::default();
        batch.quad([0., 0., 1., 1.], [0.5; 4], [1.; 4]);
        batch.append(&mut clipped);
        batch.quad([0., 0., 1., 1.], [1., 1., 2., 2.], [1.; 4]);
        let vertices = batch
            .triangles(&Surface::new(default(), [4, 4]))
            .flatten()
            .collect::<Vec<_>>();
        let bounds = vertices.iter().map(|v| v.bounds).collect::<Vec<_>>();
        assert_eq!(bounds[..6], [[0.125; 4]; 6]);
        assert_eq!(bounds[6..12], [[0., 0., 1., 1.]; 6]);
        assert_eq!(bounds[12..], [[0.25, 0.25, 0.5, 0.5]; 6]);
        assert_eq!(vertices.len(), 18);
    }

    #[test]
    fn streamed_ui_keeps_uvs_and_pattern_coordinates_independent() {
        let mut batch = Batch::single(
            [10., 20., 30., 40.],
            [2., 4., 6., 8.],
            [0.25, 0.5, 0.75, 1.],
        );
        // Each quad is streamed as two triangles, with independent UV channels.
        let corners = |[l, t, r, b]: [f32; 4]| [[l, t], [r, b], [r, t], [l, t], [l, b], [r, b]];
        for patterned in [false, true] {
            if patterned {
                batch[0].pattern = Some([[4., 8.], [8., 8.], [8., 16.], [4., 16.]]);
            }
            let expected = if patterned {
                corners([0.5, 0.5, 1., 1.])
            } else {
                [[0.; 2]; 6]
            };
            let (uv, pattern): (Vec<_>, Vec<_>) = batch
                .triangles(&Surface::new(default(), [8, 16]))
                .flatten()
                .map(|v| (v.uv, v.pattern_uv))
                .unzip();
            assert_eq!(uv, corners([0.25, 0.25, 0.75, 0.5]));
            assert_eq!(pattern, expected);
        }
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
            &batches[layer::POINTER].last().unwrap().uv,
            &[[144., 232.], [176., 232.], [176., 208.], [144., 208.]]
        );
        let p = &batches[layer::POINTER].last().unwrap().positions;
        resonance_content::observe!(p[0][1] => 36., p[2][1] => 12.);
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
            .show_notice(ResolvedMessage::from(String::from("A“")), flags::ABOVE)
            .unwrap();
        let mut request = world.dialogue[&0].clone();
        request.anchor = DialogueAnchor::Actor(0);
        request.speaker_actor = Some(0);
        let player = DialoguePlayer::new(&request, 0)?;
        let font = fixture::font(24, [0, 0, 24, 25], []);
        let attached = &BTreeMap::new();
        let widths = &BTreeMap::new();
        for resolution in ["640x480", "1920x1080"] {
            let resolution = resolution.parse().unwrap();
            let viewport = DialogueViewport {
                font: &font,
                attached,
                resolution,
                layout: default(),
                widths,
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
                let measure = |request: &Dialogue, view: DialogueViewport, head| {
                    view.layout(request, &player, &camera, head)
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
                        let tip_y = 240. - batches[layer::POINTER][0].positions[2][1];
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
        let font = fixture::font(24, [0, 0, 24, 24], [(' ', 10), ('“', 15)]);
        let mut viewport = DialogueViewport {
            font: &font,
            attached,
            widths,
            resolution: default(),
            layout: default(),
        };
        assert_eq!(viewport.dimensions(&player)?, [23., 25.]);
        assert_eq!(body_glyph_width('“'), 25.);

        // Steam buttons occupy one 24-pixel cell before the art scale is applied.
        request.body.tokens.push(TextToken::Control {
            opcode: symphonia_constants::MessageControl::InputGlyph.raw(),
            value: 5,
        });
        request.dimensions = None;
        request.anchor = DialogueAnchor::Screen([208., 160.]);
        let player = DialoguePlayer::new(&request, 0)?;
        assert_eq!(viewport.dimensions(&player)?, [47., 25.]);
        viewport.layout.scale = [0.875, 0.8];
        let (rect, _) = viewport.screen_layout(&request, &player, &world, None)?;
        assert_eq!(rect, [187.875, 150.4, 229., 170.4]);
        Ok(())
    }

    #[test]
    fn opening_starts_at_the_attachment_and_preserves_integer_half_dimensions() {
        let rect = [169., 120., 492., 145.];
        resonance_content::observe!(
            expanding_rect(rect, [330., 220.], 0.) => [330., 220., 330., 220.],
            expanding_rect(rect, [330., 220.], 1.) => [169., 120., 491., 144.],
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
        for (a, b) in start[0].positions.iter().zip(&middle[0].positions) {
            resonance_content::observe!(b[0] => a[0] + 5., b[1] => a[1] - 5.);
        }
        assert_eq!(middle[0].colors, [[0.5; 4]; 4]);
        next[0].uv[0][0] = 0.25;
        let mut unchanged = start.clone();
        unchanged.interpolate(&next, 0.5);
        assert!(unchanged == start);
    }
}
