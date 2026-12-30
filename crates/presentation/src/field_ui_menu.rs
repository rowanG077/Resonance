//! Prepared bitmap menu layers. Coordinates use the authored 640×448 canvas.
use super::bitmap_text::Spacing;
use super::*;
use bevy::camera::visibility::RenderLayers;
use resonance_content::{
    HEIGHT, SCENE_HEIGHT,
    menu::{MenuArt, MenuTexture, Sprite},
    menu_data::{MenuSpan, MenuText},
};
use resonance_game::menu::script::paint::{art as paint_art, menu_label};
use resonance_game::menu::{
    Menu, Page,
    script::{Frame as ScriptFrame, paint::Interpolation},
};

#[path = "field_ui_menu/blit.rs"]
mod blit;
#[path = "field_ui_menu/canvas.rs"]
mod canvas;
use canvas::Canvas;
#[cfg(test)]
#[path = "field_ui_menu/casino.rs"]
mod casino;
#[cfg(test)]
#[path = "field_ui_menu/customize.rs"]
mod customize;
#[cfg(test)]
#[path = "field_ui_menu/ex_skills.rs"]
mod ex_skills;
#[cfg(test)]
#[path = "field_ui_menu/items.rs"]
mod items;
#[path = "field_ui_menu/lettering.rs"]
mod lettering;
#[path = "field_ui_menu/script.rs"]
pub(super) mod script;
#[cfg(test)]
#[path = "field_ui_menu/script_equivalence.rs"]
mod script_equivalence;
#[cfg(test)]
#[path = "field_ui_menu/script_external.rs"]
mod script_external;
#[path = "field_ui_menu/shapes.rs"]
mod shapes;
#[cfg(test)]
#[path = "field_ui_menu/shop.rs"]
mod shop;
#[path = "field_ui_menu/slots.rs"]
mod slots;
#[path = "field_ui_menu/status.rs"]
mod status;
#[cfg(test)]
#[path = "field_ui_menu/strategy_tests.rs"]
mod strategy_tests;
#[path = "field_ui_menu/techniques.rs"]
mod techniques;
#[cfg(test)]
#[path = "field_ui_menu/test_support.rs"]
mod test_support;
#[cfg(test)]
#[path = "field_ui_menu/tests.rs"]
mod tests;
#[cfg(test)]
#[path = "field_ui_menu/unison_tests.rs"]
mod unison_tests;
#[path = "field_ui_menu/world_map.rs"]
mod world_map;

const SCROLL_DOWN: usize = 16;
const SCROLL_UP: usize = 17;
const FONT: MaterialKey = MaterialKey::Font;
pub(super) fn model_preview_depth() -> f32 {
    // Catalogue models are drawn after the page's panel, text and item icons.
    DepthBand::Field.at(1, DrawRole::Content.depth() + 0.5)
}
const ATLAS: MaterialKey = MaterialKey::Texture(MenuArt::ATLAS_TEXTURE);
const PORTRAITS: usize = MenuArt::PORTRAIT_TEXTURES.start;
const WORLD_MAPS: usize = MenuArt::WORLD_MAP_TEXTURES.start;
type WorldHudArt<'a> = (&'a Handle<Surface>, [u32; 2], &'a [[u32; 4]; 7]);

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(super) enum MaterialKey {
    Texture(usize),
    Screenshot(usize),
    Font,
    Cursor,
    InputIcons,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(super) enum DrawRole {
    Background,
    Frame(u8),
    Scroll,
    Text,
    MenuGlyph,
    Content,
    PortraitBadge,
    Script(u16),
    Cursor,
}
impl DrawRole {
    fn depth(self) -> f32 {
        match self {
            Self::Background => 0.,
            Self::Frame(piece) => 1. + f32::from(piece),
            Self::Scroll => 16.,
            Self::Text => 18.,
            // Text also contains solid panels. Keep the second atlas above them.
            Self::MenuGlyph => 18.5,
            Self::Content => 19.,
            Self::PortraitBadge => 19.5,
            Self::Script(step) => 20. + f32::from(step) / 8192.,
            Self::Cursor => 31.,
        }
    }
}
#[derive(Clone, Copy)]
pub(super) enum DepthBand {
    Field,
    Battle,
}
impl DepthBand {
    pub(super) fn at(self, plane: usize, order: f32) -> f32 {
        let base = match self {
            Self::Field => 100.,
            Self::Battle => super::battle_ui::menu_depth(),
        };
        base + plane as f32 * 32. + order
    }
}
const WHITE: usize = 9;
const GOLD: usize = 8;

#[derive(Clone, Copy)]
pub(super) enum Source<'a> {
    Title(Option<&'a Menu>),
    Field(&'a FieldSession),
    World(&'a resonance_game::overworld::Session, Option<&'a str>),
}

impl<'a> Source<'a> {
    fn menu(self) -> Option<&'a Menu> {
        match self {
            Self::Title(menu) => menu,
            Self::Field(field) => field.menu.as_ref(),
            Self::World(world, _) => world.menu.as_ref(),
        }
    }

    fn script(self) -> Option<&'a ScriptFrame> {
        if let Some(menu) = self.menu() {
            return menu.script_frame();
        }
        let Self::Field(field) = self else {
            return None;
        };
        field.events.world.party.as_ref()?;
        field
            .shop
            .as_ref()
            .and_then(|s| s.scripts.as_ref())
            .or_else(|| field.crafting.as_ref()?.scripts.as_ref())
            .or_else(|| field.casino.as_ref()?.scripts.as_ref())?
            .frame()
    }

    fn at_endpoint(self, endpoint: &'a crate::field_view::prediction::Endpoint) -> Option<Self> {
        match self {
            Self::Field(_) => endpoint.field().map(Self::Field),
            Self::World(_, message) => endpoint.world().map(|w| Self::World(&w.session, message)),
            Self::Title(_) => endpoint.menu().map(|m| Self::Title(Some(m))),
        }
    }
}

fn blink_opacity(tick: u32, period: u32, duration: u32) -> f32 {
    let phase = tick % period;
    let mut fade = if phase < duration {
        u64::from(phase) * 512 / u64::from(duration)
    } else {
        0
    };
    if fade >= 256 {
        fade = 511 - fade;
    }
    (255 - fade) as f32 / 255.
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ActivePage {
    Menu(Page),
    Script(u64),
    External,
    Shop,
    Crafting,
    Casino,
    WorldNotice,
}

impl ActivePage {
    fn for_menu(menu: &Menu) -> Self {
        if menu.script_frame().is_some_and(|frame| !frame.themed()) {
            Self::Script(menu.script_instance())
        } else {
            Self::Menu(menu.page())
        }
    }
}

pub(super) fn menu_image(server: &AssetServer, path: String, repeat: bool) -> Handle<Image> {
    server
        .load_builder()
        .with_settings(move |settings: &mut ImageLoaderSettings| {
            let wrap = if repeat {
                ImageAddressMode::Repeat
            } else {
                ImageAddressMode::ClampToEdge
            };
            settings.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
                address_mode_u: wrap,
                address_mode_v: wrap,
                ..ImageSamplerDescriptor::linear()
            });
        })
        .load(crate::texture::model_path(&path))
}

fn menu_repeat(spec: &MenuArt, index: usize, repeat: bool) -> [bool; 2] {
    // Border strips tile along their length, but must not wrap the opaque
    // outer edge into the transparent inner edge across their width.
    for window in spec.windows.values() {
        if let Some(slices) = window.slices {
            if slices[1..=2].contains(&index) {
                return [repeat, false];
            }
            if slices[3..=4].contains(&index) {
                return [false, repeat];
            }
        }
    }
    [repeat; 2]
}

// Paths share pixels, but a border can require different wrapping on each axis.
fn menu_sampler(repeat: [bool; 2]) -> Image {
    let [u, v] = repeat.map(|repeat| {
        if repeat {
            ImageAddressMode::Repeat
        } else {
            ImageAddressMode::ClampToEdge
        }
    });
    Image {
        sampler: ImageSampler::Descriptor(ImageSamplerDescriptor {
            address_mode_u: u,
            address_mode_v: v,
            ..ImageSamplerDescriptor::linear()
        }),
        ..default()
    }
}

#[derive(Resource, Clone, Default, bevy::render::extract_resource::ExtractResource)]
#[extract_app(bevy::render::RenderApp)]
pub(crate) struct MenuDraws(pub std::sync::Arc<std::sync::Mutex<crate::gpu_prepare::Report>>);

pub(crate) fn install(app: &mut App) {
    app.add_plugins(bevy::render::extract_resource::ExtractResourcePlugin::<
        MenuDraws,
    >::default());
    app.sub_app_mut(bevy::render::RenderApp).add_systems(
        bevy::render::Render,
        rendered.in_set(bevy::render::RenderSystems::Cleanup),
    );
}
fn rendered(draws: Option<Res<MenuDraws>>, observer: crate::gpu_prepare::Observer) {
    if let Some(draws) = draws {
        observer.render(&mut draws.0.lock().unwrap(), None);
    }
}
impl MenuDraws {
    fn ready(&self) -> Result<bool> {
        let report = self.0.lock().unwrap();
        if let Some(error) = &report.error {
            anyhow::bail!("menu GPU draw failed: {error}");
        }
        Ok(report.armed && report.completed.load(std::sync::atomic::Ordering::Acquire))
    }
}

#[derive(Clone)]
struct MenuMaterial {
    image: Handle<Image>,
    sampling: Handle<Image>,
    size: [u32; 2],
    material: Handle<Surface>,
}

impl MenuMaterial {
    fn texture(
        surfaces: &mut Assets<Surface>,
        texture: &MenuTexture,
        image: Handle<Image>,
        sampling: Handle<Image>,
        previous: Option<&Self>,
    ) -> Self {
        let surface = Surface {
            source: image.clone(),
            sampling: sampling.clone(),
            frame_mask: image.clone(),
            color_mask: image.clone(),
            coverage: Coverage::default(),
            interpolation: UiInterpolation::Centroid,
            additive: false,
            texture_effect: Default::default(),
            opaque: texture.opaque,
        };
        // Existing canvases in the field and battle both retain this handle.
        let material = if let Some(old) = previous
            && let Some(mut slot) = surfaces.get_mut(&old.material)
        {
            *slot = surface;
            old.material.clone()
        } else {
            surfaces.add(surface)
        };
        Self {
            image,
            sampling,
            size: [texture.width, texture.height],
            material,
        }
    }
}

pub(super) struct MenuAssets<'a> {
    pub server: &'a AssetServer,
    pub materials: &'a mut Assets<Surface>,
    pub font: (&'a Handle<Surface>, [u32; 2]),
    pub cursor: &'a resonance_content::font::UiTexture,
    pub inputs: crate::input_icons::Prepared,
    pub resident: &'a super::resident::Resident,
}

pub(super) struct MenuArtwork {
    server: AssetServer,
    screenshots: BTreeMap<usize, std::sync::Arc<[u8]>>,
    pending_screenshots: bool,
    library: resonance_content::library::Library,
    resolution: super::super::Resolution,
    spec: MenuArt,
    draws: MenuDraws,
    resident_motion: bool,
    experience: std::sync::Arc<[u32]>,
    materials: BTreeMap<MaterialKey, MenuMaterial>,
    input_atlas: std::sync::Arc<crate::input_icons::Atlas>,
    prompt_device: crate::input_icons::PromptDevice,
    pub layers: BTreeMap<(usize, DrawRole, MaterialKey), Layer>,
    band: DepthBand,
    active_page: Option<ActivePage>,
    animation: MenuAnimation,
    resident: std::sync::Weak<std::sync::Mutex<super::resident::Inventory>>,
}

#[cfg(test)]
impl super::Artwork {
    pub(crate) fn input_sprite(&self, key: &str) -> ([u32; 4], [u32; 2]) {
        (
            self.menu.input_atlas().icons[key],
            self.menu.materials[&MaterialKey::InputIcons].size,
        )
    }

    pub(crate) fn item_sprite(&self, key: &str) -> Result<([u32; 4], Handle<Image>)> {
        use resonance_content::{items, menu_data::ui_handle};
        let items = self.menu.library.catalogue::<items::Entry>()?;
        let slot = ui_handle(items.resolve(&items::Key::new(key)?)?)?;
        let (rect, index) = self
            .menu
            .spec
            .sprite_with_texture(Sprite::ItemImages, slot.into())?
            .context("missing item icon")?;
        Ok((
            rect,
            self.menu.materials[&MaterialKey::Texture(index)]
                .image
                .clone(),
        ))
    }
}

#[derive(Clone, Copy)]
pub(super) enum BattlePage<'a> {
    // The controller has returned its draft to the battle. All editor reads
    // borrow that same roster, regardless of which script is painting it.
    Editor(&'a Menu, resonance_game::menu::techniques::Page<'a>),
    Items(
        &'a resonance_game::battle::command::ListFrame,
        &'a resonance_content::menu_data::MenuData,
    ),
}

#[derive(Default)]
pub(super) struct BattleScripts<'a> {
    pub viewer: Option<&'a crate::menu_scene::Viewer>,
    pub command: Option<&'a ScriptFrame>,
    pub editor: Option<&'a ScriptFrame>,
    pub next_editor: Option<&'a ScriptFrame>,
}

impl BattlePage<'_> {
    fn kind(&self) -> Page {
        match self {
            Self::Editor(menu, _) => menu.page(),
            Self::Items(..) => Page::Items,
        }
    }
}

fn interpolate_batches(batches: &mut DrawBatches, next: &DrawBatches, alpha: f32) {
    for (key, batch) in batches {
        if let Some(target) = next.get(key) {
            batch.interpolate(target, alpha);
        }
    }
}

fn interpolation<'a, 'b>(
    from: Option<&'a ScriptFrame>,
    to: Option<&'b ScriptFrame>,
    alpha: f32,
) -> (Option<Interpolation<'b>>, Option<Interpolation<'a>>) {
    let Some((a, b)) = from
        .zip(to)
        .filter(|(a, b)| a.instance == b.instance && a.paint.is_some() && a.paint == b.paint)
    else {
        return (None, None);
    };
    (
        Some(Interpolation {
            other: &b.ui,
            alpha,
            reverse: false,
        }),
        Some(Interpolation {
            other: &a.ui,
            alpha,
            reverse: true,
        }),
    )
}

#[derive(Clone, Copy, Default)]
struct MenuFrame<'a> {
    viewer: Option<&'a crate::menu_scene::Viewer>,
    previous_page: Option<ActivePage>,
    interpolating: bool,
    tick: u32,
    prediction: Option<Interpolation<'a>>,
    // The last System tick closes its panel as the shared main page starts sliding.
    closing_system: bool,
}

#[derive(Clone, Default)]
struct MenuAnimation {
    world_notice: WorldNotice,
    ship_notice: WorldNotice,
    trail: super::super::choice_cursor::Trail,
}
/// Native world notices slide down from the top while their alpha approaches 255.
#[derive(Clone, Default)]
struct WorldNotice {
    message: Option<(String, bool)>,
    opacity: u8,
    tick: Option<u32>,
}
impl WorldNotice {
    fn step(&mut self, tick: u32, message: Option<(&str, bool)>) {
        let elapsed = self
            .tick
            .map_or(1, |last| tick.saturating_sub(last))
            .min(16);
        self.tick = Some(tick);
        if let Some((text, acknowledgement)) = message {
            if self.message.as_ref().is_none_or(|(old, _)| old != text) {
                self.message = Some((text.to_owned(), acknowledgement));
                self.opacity = 0;
            }
            self.opacity = self.opacity.saturating_add((elapsed * 16).min(255) as u8);
        } else {
            self.opacity = self.opacity.saturating_sub((elapsed * 16).min(255) as u8);
        }
    }

    fn value(&self) -> Option<(&str, bool, u8)> {
        self.message
            .as_ref()
            .filter(|_| self.opacity > 0)
            .map(|(message, acknowledgement)| (message.as_str(), *acknowledgement, self.opacity))
    }
}
impl MenuAnimation {
    fn advance(&mut self, source: Source<'_>, labels: &BTreeMap<String, String>) {
        if let Source::World(session, message) = source {
            let acknowledgement = matches!(
                session.prompt(),
                Some(
                    resonance_game::overworld::Prompt::Item { .. }
                        | resonance_game::overworld::Prompt::Guidepost { .. }
                )
            );
            self.world_notice
                .step(session.events.tick(), message.map(|s| (s, acknowledgement)));
            let label = session.ship_action().map(|action| {
                use resonance_game::overworld::travel::ShipAction;
                let (key, fallback) = match action {
                    ShipAction::Embark => ("world_embark", "Embark"),
                    ShipAction::Disembark => ("world_disembark", "Disembark"),
                };
                labels.get(key).map_or(fallback, String::as_str)
            });
            self.ship_notice
                .step(session.events.tick(), label.map(|s| (s, false)));
        }
    }
}
// A sheet can have several logical coordinate systems, but only one upload.
// Material slots own the crop dimensions and samplers.
pub(super) struct MenuImages {
    retained: BTreeMap<String, Handle<Image>>,
    decoded: BTreeMap<String, Image>,
}

impl MenuImages {
    fn prepare<'a, B: AsRef<[u8]>>(
        art: &mut MenuArt,
        items: impl Iterator<
            Item = (
                &'a resonance_content::items::Key,
                &'a resonance_content::items::Entry,
            ),
        >,
        diagnostics: &resonance_content::diagnostics::Diagnostics,
        formats: bevy::image::CompressedImageFormats,
        retained: Option<RetainedImages>,
        read: impl Fn(&str) -> Result<B>,
    ) -> Result<Self> {
        let loaded: BTreeMap<_, _> = retained
            .iter()
            .flat_map(|slots| slots.values())
            .filter(|(_, image)| image.path().is_none())
            .map(|(texture, image)| (texture.path.clone(), image.clone()))
            .collect();
        let mut decoded = BTreeMap::new();
        let mut decode = |path: &str| -> Result<()> {
            if !loaded.contains_key(path) && !decoded.contains_key(path) {
                let bytes = read(path)?.as_ref().to_vec();
                decoded.insert(
                    path.to_owned(),
                    crate::texture::decode(path, &default(), formats, bytes)
                        .with_context(|| format!("UI image {path}"))?,
                );
            }
            Ok(())
        };
        art.prepare_doll_portraits(items, diagnostics, &mut decode)?;
        // At startup the AssetServer loads the remaining sheets. Redirects need
        // the same optional-page policy even when a doll no longer uses a sheet.
        if let Some(retained) = retained {
            let mut failed = Vec::new();
            for (&slot, texture) in &art.textures {
                let prior = retained
                    .get(&slot)
                    .filter(|(old, _)| old.path == texture.path);
                if !MenuArt::optional_image(slot) {
                    if prior.is_none_or(|(old, _)| {
                        old.width != texture.width || old.height != texture.height
                    }) {
                        validate_ui_size(&texture.path, [texture.width, texture.height])?;
                    }
                    if prior.is_none() {
                        decode(&texture.path)?;
                    }
                } else if prior.is_none()
                    && let Err(error) = art.texture(slot).and_then(|_| decode(&texture.path))
                {
                    diagnostics.report("menu texture", error)?;
                    failed.push(slot);
                }
            }
            for slot in failed {
                art.textures.remove(&slot);
                art.font.take_if(|(index, _)| *index == slot);
            }
        }
        Ok(MenuImages {
            retained: loaded,
            decoded,
        })
    }

    fn upload(
        mut self,
        mut add: impl FnMut(Image) -> Handle<Image>,
    ) -> BTreeMap<String, Handle<Image>> {
        self.retained.extend(
            self.decoded
                .into_iter()
                .map(|(path, image)| (path, add(image))),
        );
        self.retained
    }
}

// Only a matching slot can keep an asynchronous AssetServer binding.
// A path by itself is no guarantee that another slot has loaded it.
type RetainedImages = BTreeMap<usize, (MenuTexture, Handle<Image>)>;

pub(super) fn prepare_menu_art<B: AsRef<[u8]>>(
    art: &mut MenuArt,
    library: &resonance_content::library::Library,
    diagnostics: &resonance_content::diagnostics::Diagnostics,
    formats: bevy::image::CompressedImageFormats,
    retained: Option<RetainedImages>,
    read: impl Fn(&str) -> Result<B>,
) -> Result<MenuImages> {
    art.prepare_resources(&read, library)?;
    art.validate_structure()?;
    let items = library.catalogue::<resonance_content::items::Entry>()?;
    MenuImages::prepare(art, items.iter(), diagnostics, formats, retained, read)
}

impl MenuArtwork {
    pub(super) fn retained_images(&self, changed_media: &BTreeSet<String>) -> RetainedImages {
        self.spec
            .textures
            .iter()
            .filter_map(|(&slot, texture)| {
                let material = self.materials.get(&MaterialKey::Texture(slot))?;
                // Preserve pending and live path-bound images for the language loader.
                let image = &material.image;
                (!changed_media.contains(&texture.path)
                    || (image.path().is_some()
                        && !matches!(
                            self.server.get_load_state(image.id()),
                            Some(bevy::asset::LoadState::Failed(_))
                        )))
                .then(|| (slot, (texture.clone(), image.clone())))
            })
            .collect()
    }

    pub(super) fn change_language(
        &mut self,
        world: &mut World,
        library: &resonance_content::library::Library,
        menu: MenuArt,
        images: MenuImages,
        (font, cursor, input_atlas): (
            &BitmapFont,
            &resonance_content::font::UiTexture,
            std::sync::Arc<crate::input_icons::Atlas>,
        ),
        dialogue_images: &BTreeMap<usize, Handle<Image>>,
    ) {
        self.library = library.clone();
        self.input_atlas = input_atlas;
        if let Some(material) = self.materials.get_mut(&MaterialKey::InputIcons) {
            material.size = self.input_atlas.size;
        }
        for (key, slot, size) in [
            (FONT, FONT_ATLAS, [font.width, font.height]),
            (
                MaterialKey::Cursor,
                CURSOR_ATLAS,
                [cursor.width, cursor.height],
            ),
        ] {
            let Some(material) = self.materials.get_mut(&key) else {
                continue;
            };
            material.size = size;
            if let Some(image) = dialogue_images.get(&slot) {
                if material.sampling == material.image {
                    material.sampling = image.clone();
                }
                material.image = image.clone();
                if let Some(mut surface) = world
                    .resource_mut::<Assets<Surface>>()
                    .get_mut(&material.material)
                {
                    if surface.frame_mask == surface.source && surface.color_mask == surface.source
                    {
                        surface.frame_mask = image.clone();
                        surface.color_mask = image.clone();
                    }
                    surface.source = image.clone();
                    surface.sampling = material.sampling.clone();
                }
            }
        }
        let images = images.upload(|image| world.resource_mut::<Assets<Image>>().add(image));
        for (&index, texture) in &menu.textures {
            let key = MaterialKey::Texture(index);
            let mut prior = self.materials.get_mut(&key);
            let previous = self.spec.textures.get(&index);
            let repeat = menu_repeat(&menu, index, texture.repeat);
            let same_sampler =
                previous.is_some_and(|old| menu_repeat(&self.spec, index, old.repeat) == repeat);
            let replacement = images.get(&texture.path);
            if same_sampler
                && previous.is_some_and(|old| old.opaque == texture.opaque)
                && let Some(material) = prior.as_mut()
                && replacement.is_none_or(|image| *image == material.image)
            {
                material.size = [texture.width, texture.height];
                continue;
            }
            let image =
                replacement.unwrap_or_else(|| &prior.as_ref().expect("new image prepared").image);
            let mut assets = world.resource_mut::<Assets<Image>>();
            let sampling = prior.as_ref().filter(|_| same_sampler).map_or_else(
                || assets.add(menu_sampler(repeat)),
                |old| old.sampling.clone(),
            );
            let material = MenuMaterial::texture(
                &mut world.resource_mut::<Assets<Surface>>(),
                texture,
                image.clone(),
                sampling,
                prior.as_deref(),
            );
            self.materials.insert(key, material);
        }
        self.materials.retain(|key, _| {
            !matches!(key, MaterialKey::Texture(index) if !menu.textures.contains_key(index))
        });
        self.spec = menu;
    }

    pub(super) fn copy_language(&mut self, common: &Self) {
        self.library = common.library.clone();
        self.spec.clone_from(&common.spec);
        self.input_atlas.clone_from(&common.input_atlas);
        self.materials.clone_from(&common.materials);
        self.screenshots.clone_from(&common.screenshots);
    }

    pub(super) fn warm_canvases(
        &self,
        resident: &super::resident::Resident,
        world: &mut World,
    ) -> Result<bool> {
        let mut unavailable = std::collections::BTreeSet::new();
        {
            let images = world.resource::<Assets<Image>>();
            let server = world.resource::<AssetServer>();
            for (&key, material) in &self.materials {
                match crate::field_view::image_ready(server, images, &material.image) {
                    // Optional pages validate their images when selected. Keep
                    // their declarations, but omit failed preload bindings.
                    Err(_) if matches!(key, MaterialKey::Texture(_)) => {
                        unavailable.insert(key);
                        continue;
                    }
                    Err(error) => return Err(error),
                    Ok(false) => return Ok(false),
                    Ok(true) => {}
                }
                if !images.contains(&material.sampling) {
                    return Ok(false);
                }
            }
        }
        let mut inventory = resident.0.lock().unwrap();
        if !inventory.menus.is_empty() {
            return Ok(true);
        }
        let bindings = self.canvas_bindings();
        for band in [DepthBand::Field, DepthBand::Battle] {
            for &(plane, role, texture) in &bindings {
                if unavailable.contains(&texture) {
                    continue;
                }
                let Some(material) = self.materials.get(&texture) else {
                    continue;
                };
                let layer = Layer::new(
                    material.material.clone(),
                    band.at(plane, role.depth()),
                    &mut world.commands(),
                );
                world.commands().entity(layer.entity).insert((
                    super::resident::Canvas,
                    bevy::camera::visibility::NoFrustumCulling,
                    if matches!(band, DepthBand::Field) {
                        RenderLayers::default()
                    } else {
                        RenderLayers::layer(crate::battle_view::LAYER)
                    },
                ));
                inventory
                    .menus
                    .insert((band as u8, plane, role, texture), layer);
            }
        }
        Ok(true)
    }

    fn canvas_bindings(&self) -> std::collections::BTreeSet<(usize, DrawRole, MaterialKey)> {
        // Text uses the font; sprites and input prompts use their own atlases.
        // Window textures participate only in the roles declared by their recipe.
        let mut roles = std::collections::BTreeSet::from([
            (DrawRole::Text, FONT),
            (DrawRole::Content, ATLAS),
            (DrawRole::Content, MaterialKey::InputIcons),
            (DrawRole::Background, FONT),
            (DrawRole::Frame(0), FONT),
            (DrawRole::Cursor, MaterialKey::Cursor),
        ]);
        if let Some((slot, _)) = &self.spec.font {
            roles.insert((DrawRole::MenuGlyph, MaterialKey::Texture(*slot)));
        }
        for texture in [SCROLL_DOWN, SCROLL_UP] {
            roles.insert((DrawRole::Scroll, MaterialKey::Texture(texture)));
        }
        for window in self.spec.windows.values() {
            for &texture in &window.patterns {
                roles.insert((DrawRole::Background, MaterialKey::Texture(texture)));
            }
            if let Some(texture) = window.heading {
                roles.insert((DrawRole::Frame(0), MaterialKey::Texture(texture)));
            }
            if let Some(texture) = window.cursor {
                roles.insert((DrawRole::Cursor, MaterialKey::Texture(texture)));
            }
            if let Some(slices) = window.slices {
                for (piece, texture) in slices.into_iter().enumerate().skip(1) {
                    roles.insert((DrawRole::Frame(piece as u8), MaterialKey::Texture(texture)));
                }
            }
        }
        let mut bindings: std::collections::BTreeSet<_> = (0..8)
            .flat_map(|plane| {
                roles
                    .iter()
                    .map(move |&(role, texture)| (plane, role, texture))
            })
            .collect();
        // Status crossfades two portraits; world maps appear below their menu text.
        for texture in MenuArt::PORTRAIT_TEXTURES {
            for plane in [1, 2] {
                bindings.insert((plane, DrawRole::Content, MaterialKey::Texture(texture)));
            }
        }
        for texture in MenuArt::WORLD_MAP_TEXTURES {
            for plane in [0, 1] {
                bindings.insert((plane, DrawRole::Content, MaterialKey::Texture(texture)));
            }
        }
        bindings.retain(|(_, _, texture)| self.materials.contains_key(texture));
        bindings
    }

    pub(super) fn fresh(&self, experience: std::sync::Arc<[u32]>) -> Self {
        Self {
            server: self.server.clone(),
            screenshots: Default::default(),
            pending_screenshots: false,
            library: self.library.clone(),
            resolution: Default::default(),
            spec: self.spec.clone(),
            draws: Default::default(),
            resident_motion: false,
            experience,
            materials: self.materials.clone(),
            input_atlas: self.input_atlas.clone(),
            prompt_device: Default::default(),
            layers: Default::default(),
            band: DepthBand::Field,
            active_page: None,
            animation: Default::default(),
            resident: self.resident.clone(),
        }
    }
    pub(super) fn resident(&self) -> Option<super::resident::Resident> {
        self.resident.upgrade().map(super::resident::Resident)
    }
    pub(super) fn experience(&self) -> std::sync::Arc<[u32]> {
        self.experience.clone()
    }
    pub(super) fn prepared_inputs(&self) -> crate::input_icons::Prepared {
        crate::input_icons::Prepared {
            atlas: self.input_atlas.clone(),
            image: self.input_image().clone(),
        }
    }

    pub(super) fn choice_cursor(&self, window: u8) -> Option<(&Handle<Image>, [u32; 2])> {
        let index = self.spec.windows.get(&usize::from(window))?.cursor?;
        let material = self.materials.get(&MaterialKey::Texture(index))?;
        Some((&material.image, material.size))
    }
    pub(super) fn cursor_style(&self, window: u8) -> &resonance_content::menu::WindowArt {
        &self.spec.windows[&usize::from(window)]
    }

    pub(super) fn label(&self, key: &str) -> Result<&str> {
        menu_label(&self.spec.labels, key)
    }

    /// GameCube and earlier menu documents omit the world prompts.
    pub(super) fn world_label(&self, key: &str, fallback: &'static str) -> &str {
        self.spec.labels.get(key).map_or(fallback, String::as_str)
    }

    pub(super) fn world_map_art(&self, world: usize) -> Result<(&Handle<Surface>, [u32; 2])> {
        let material = self
            .materials
            .get(&MaterialKey::Texture(WORLD_MAPS + world))
            .context("missing world map material")?;
        Ok((&material.material, material.size))
    }

    pub(super) fn world_hud_art(&self) -> Result<WorldHudArt<'_>> {
        let atlas = self
            .materials
            .get(&ATLAS)
            .context("missing world HUD atlas")?;
        let sprites = self
            .spec
            .sprites
            .group(Sprite::WorldHud)?
            .try_into()
            .context("world HUD artwork is incomplete")?;
        Ok((&atlas.material, atlas.size, sprites))
    }

    pub(super) fn prepare_world_maps(&self) -> Result<Vec<Handle<Image>>> {
        MenuArt::WORLD_MAP_TEXTURES
            .chain([MenuArt::ATLAS_TEXTURE])
            .map(|index| {
                let material = self
                    .materials
                    .get(&MaterialKey::Texture(index))
                    .context("missing world map material")?;
                Ok([material.image.clone(), material.sampling.clone()])
            })
            .collect::<Result<Vec<_>>>()
            .map(|images| images.into_iter().flatten().collect())
    }

    pub fn action_label(&self, action: resonance_game::field::FieldAction) -> Result<&str> {
        use resonance_game::field::FieldAction;
        menu_label(
            &self.spec.labels,
            match action {
                FieldAction::Enter => "go_in",
                FieldAction::Talk => "talk",
                FieldAction::Shop => "shop",
                FieldAction::Examine => "examine",
                FieldAction::Open => "open",
                FieldAction::Push => "push",
                FieldAction::Pull => "pull",
                FieldAction::Operate => "operate",
                FieldAction::Switch => "switch",
                FieldAction::Climb => "climb",
                FieldAction::Descend => "descend",
                FieldAction::Jump => "jump",
                FieldAction::Hit => "hit",
                FieldAction::Read => "read",
                FieldAction::Rest => "rest",
                FieldAction::Eat => "eat",
                FieldAction::Leave => "go_out",
                FieldAction::Move => "move",
                FieldAction::Grab => "grab",
                FieldAction::Question => "question",
                FieldAction::Exclamation => "exclamation",
                FieldAction::Save => "save",
                FieldAction::Warp => "warp",
            },
        )
    }

    pub fn load(
        read: impl Fn(&str) -> Result<Vec<u8>>,
        library: &resonance_content::library::Library,
        experience: std::sync::Arc<[u32]>,
        diagnostics: &resonance_content::diagnostics::Diagnostics,
        MenuAssets {
            server,
            materials,
            font,
            cursor,
            inputs,
            resident,
        }: MenuAssets<'_>,
    ) -> Result<Self> {
        let formats = {
            let inventory = resident.0.lock().unwrap();
            if let Some(common) = &inventory.menu {
                return Ok(common.fresh(experience));
            }
            inventory.texture_formats
        };
        let mut spec = MenuArt::selected(read("ui/menu.jsonc")?, library, diagnostics)?;
        let portraits = prepare_menu_art(&mut spec, library, diagnostics, formats, None, &read)?
            .upload(|image| server.add(image));
        let mut samplers = BTreeMap::new();
        let mut sampler = |repeat| {
            samplers
                .entry(repeat)
                .or_insert_with(|| server.add(menu_sampler(repeat)))
                .clone()
        };
        let mut prepared = BTreeMap::new();
        for (&index, texture) in &spec.textures {
            let image = portraits
                .get(&texture.path)
                .cloned()
                .unwrap_or_else(|| menu_image(server, texture.path.clone(), texture.repeat));
            let sampling = sampler(menu_repeat(&spec, index, texture.repeat));
            prepared.insert(
                MaterialKey::Texture(index),
                MenuMaterial::texture(materials, texture, image, sampling, None),
            );
        }
        let crate::input_icons::Prepared {
            atlas: input_atlas,
            image: prompt_image,
        } = inputs;
        let prompt_material = materials.add(Surface {
            source: prompt_image.clone(),
            sampling: prompt_image.clone(),
            frame_mask: prompt_image.clone(),
            color_mask: prompt_image.clone(),
            coverage: Coverage::default(),
            interpolation: UiInterpolation::Center,
            additive: false,
            texture_effect: Default::default(),
            opaque: false,
        });
        prepared.insert(
            MaterialKey::InputIcons,
            MenuMaterial {
                image: prompt_image.clone(),
                sampling: prompt_image,
                size: input_atlas.size,
                material: prompt_material,
            },
        );
        let cursor_image = menu_image(server, cursor.path.clone(), true);
        let cursor_sampler = sampler([true; 2]);
        let cursor_material = materials.add(Surface {
            source: cursor_image.clone(),
            sampling: cursor_sampler.clone(),
            frame_mask: cursor_image.clone(),
            color_mask: cursor_image.clone(),
            coverage: Coverage::default(),
            interpolation: UiInterpolation::Center,
            additive: false,
            texture_effect: Default::default(),
            opaque: false,
        });
        prepared.insert(
            MaterialKey::Cursor,
            MenuMaterial {
                image: cursor_image,
                sampling: cursor_sampler,
                size: [cursor.width, cursor.height],
                material: cursor_material,
            },
        );
        let (material, size) = font;
        prepared.insert(
            FONT,
            MenuMaterial {
                image: materials
                    .get(material)
                    .context("missing menu font material")?
                    .source
                    .clone(),
                sampling: materials.get(material).unwrap().sampling.clone(),
                size,
                material: material.clone(),
            },
        );
        let menu = Self {
            server: server.clone(),
            screenshots: Default::default(),
            pending_screenshots: false,
            library: library.clone(),
            resolution: Default::default(),
            spec,
            draws: MenuDraws::default(),
            resident_motion: false,
            experience,
            materials: prepared,
            input_atlas,
            prompt_device: Default::default(),
            layers: BTreeMap::new(),
            band: DepthBand::Field,
            active_page: None,
            animation: Default::default(),
            resident: resident.downgrade(),
        };
        resident.0.lock().unwrap().menu = Some(menu.fresh(menu.experience.clone()));
        Ok(menu)
    }
    fn can_animate(&self) -> bool {
        self.draws
            .ready()
            .is_ok_and(|ready| ready || self.resident_motion)
    }
    pub fn ready(&self, images: &Assets<Image>) -> bool {
        self.active_page.is_some()
            && self.can_animate()
            && self.drawn_images().all(|image| images.contains(image.id()))
    }

    pub(super) fn drawn_images(&self) -> impl Iterator<Item = &Handle<Image>> {
        self.layers
            .iter()
            .filter(|(_, layer)| layer.visible)
            .filter_map(|(&(_, _, material), _)| self.materials.get(&material))
            .flat_map(|material| [&material.image, &material.sampling])
    }

    pub(super) fn published(&self, session: &FieldSession) -> bool {
        if session.menu.as_ref().is_some_and(|menu| menu.closed)
            || session.shop.as_ref().is_some_and(|shop| shop.closed)
            || session
                .crafting
                .as_ref()
                .is_some_and(|crafting| crafting.closed)
        {
            return true;
        }
        (self.active_page.is_none() || self.can_animate())
            && self.active_page
                == session
                    .menu
                    .as_ref()
                    .map(ActivePage::for_menu)
                    .or_else(|| session.shop.as_ref().map(|_| ActivePage::Shop))
                    .or_else(|| session.crafting.as_ref().map(|_| ActivePage::Crafting))
                    .or_else(|| session.casino.as_ref().map(|_| ActivePage::Casino))
    }

    /// Only textures referenced by this completed drawing admit the selected page.
    pub(super) fn drawn_images_ready(
        &self,
        images: &Assets<Image>,
        server: &AssetServer,
    ) -> Result<bool> {
        let mut drawn = self.drawn_images().peekable();
        if drawn.peek().is_none() {
            return Ok(true);
        }
        let mut ready = true;
        for image in drawn {
            ready &= crate::field_view::image_ready(server, images, image)?;
        }
        Ok(ready && self.draws.ready()?)
    }

    /// Entrance, panel and selection motion is complete; decorative pulses may continue.
    pub(super) fn visually_settled(&self, menu: &Menu, _tick: u32) -> bool {
        let page = ActivePage::for_menu(menu);
        if self.active_page != Some(page)
            || menu.visible_slots_pending()
            || self.pending_screenshots
            || !self.draws.ready().unwrap_or(false)
        {
            return false;
        }
        if matches!(page, ActivePage::Script(_)) {
            return true;
        }
        menu.settled()
    }

    pub(super) fn prepare_windows(&mut self, resolution: super::super::Resolution) {
        self.resolution = resolution;
        self.band = DepthBand::Battle;
    }
    pub(super) fn input_atlas(&self) -> &crate::input_icons::Atlas {
        &self.input_atlas
    }
    pub(super) fn prompt_device(&self) -> crate::input_icons::PromptDevice {
        self.prompt_device
    }
    pub(super) fn set_prompt_device(&mut self, device: crate::input_icons::PromptDevice) -> bool {
        let changed = self.prompt_device != device;
        self.prompt_device = device;
        changed
    }
    pub(super) fn input_material(&self) -> Handle<Surface> {
        self.materials[&MaterialKey::InputIcons].material.clone()
    }
    pub(super) fn input_image(&self) -> &Handle<Image> {
        &self.materials[&MaterialKey::InputIcons].image
    }
    #[cfg(test)]
    pub(super) fn images(&self) -> impl Iterator<Item = &Handle<Image>> {
        self.materials
            .values()
            .flat_map(|material| [&material.image, &material.sampling])
    }
    fn set_page(&mut self, page: Option<ActivePage>) {
        if self.active_page != page {
            // Returning to the title selector bypasses the file browser's paint pass.
            self.retain_screenshots(&BTreeSet::new());
            if page.is_none() {
                self.animation.trail = Default::default();
            }
            self.resident_motion = page.is_some() && self.can_animate();
            *self.draws.0.lock().unwrap() = Default::default();
            self.active_page = page;
        }
    }

    pub(crate) fn clear_page(&mut self, commands: &mut Commands) {
        self.set_page(None);
        self.layers.retain(|key, layer| {
            if matches!(key.2, MaterialKey::Screenshot(_)) {
                commands.entity(layer.entity).try_despawn();
                return false;
            }
            layer.show(false, commands);
            layer.uploaded = None;
            true
        });
    }

    fn begin_drawing<'a>(
        &'a self,
        font: &'a BitmapFont,
        dialogue: &'a DialogueArt,
        preferences: Option<&'a resonance_content::menu_data::CustomizeSettings>,
        tick: u32,
    ) -> Result<Drawing<'a>> {
        self.spec
            .windows
            .get(&preferences.map_or(1, |settings| usize::from(settings.window)))
            .context("missing selected menu window")?;
        let [left, top, right, bottom] = self.resolution.ui_rect();
        let y_scale = SCENE_HEIGHT as f32 / HEIGHT as f32;
        Ok(Drawing {
            viewer: None,
            library: &self.library,
            screen: [left, top * y_scale, right, bottom * y_scale],
            spec: &self.spec,
            font,
            selection: &dialogue.selection,
            cursor_texture: &dialogue.cursor,
            trail: self.animation.trail,
            interpolating: false,
            preferences,
            input_atlas: &self.input_atlas,
            prompt_device: self.prompt_device,
            experience: &self.experience,
            tick,
            stats: Default::default(),
            plane: 0,
            opacity: 255,
            offset: [0.; 2],
            batches: BTreeMap::new(),
            prediction: None,
        })
    }

    fn visible_canvases_resident(&self) -> bool {
        let Some(resident) = self.resident.upgrade() else {
            return false;
        };
        let inventory = resident.lock().unwrap();
        self.layers.iter().filter(|(_, layer)| layer.visible).all(
            |(&(plane, role, material), layer)| {
                inventory
                    .menus
                    .get(&(self.band as u8, plane, role, material))
                    .is_some_and(|prepared| prepared.entity == layer.entity)
            },
        )
    }

    /// Only the visible rows in this display list keep a GPU texture.
    fn retain_screenshots(&mut self, rows: &BTreeSet<usize>) {
        self.pending_screenshots = false;
        self.screenshots.retain(|row, _| {
            if rows.contains(row) {
                return true;
            }
            self.materials.remove(&MaterialKey::Screenshot(*row));
            false
        });
    }

    fn prepare_screenshots(
        &mut self,
        menu: Option<&Menu>,
        batches: &mut DrawBatches,
    ) -> Result<()> {
        use crate::saves::thumbnail;
        let rows = slots::screenshot_rows(batches)?;
        self.retain_screenshots(&rows);
        for row in rows {
            let Some(resonance_game::menu::Slot::Saved {
                screenshot: Some(source),
                ..
            }) = menu
                .and_then(|m| m.slots.as_ref())
                .map(|slots| slots.get(row))
            else {
                anyhow::bail!("missing screenshot for selected file")
            };
            if self
                .screenshots
                .get(&row)
                .is_some_and(|old| std::sync::Arc::ptr_eq(old, source))
            {
                continue;
            }
            self.screenshots.insert(row, source.clone());
            let source = source.clone();
            let image = self.server.add_async(async move {
                Ok::<_, std::convert::Infallible>(thumbnail::decode(&source).unwrap_or_else(
                    |error| {
                        warn!(
                            "Ignoring damaged screenshot for save {}: {error:#}",
                            row + 1
                        );
                        Image::transparent()
                    },
                ))
            });
            self.materials.insert(
                MaterialKey::Screenshot(row),
                MenuMaterial {
                    material: self.server.add(Surface::plain(image.clone())),
                    sampling: image.clone(),
                    image,
                    size: thumbnail::SIZE,
                },
            );
        }
        // Pending images must not hold up the menu's input fence. Replays
        // still wait for every requested image to reach the display list.
        if !self.screenshots.is_empty() {
            batches.retain(|&(_, _, key), batch| {
                if matches!(key, MaterialKey::Screenshot(_))
                    && !batch.indices.is_empty()
                    && !self.server.is_loaded(self.materials[&key].image.id())
                {
                    self.pending_screenshots = true;
                    return false;
                }
                true
            });
        }
        Ok(())
    }

    fn submit_drawing(&mut self, batches: DrawBatches, commands: &mut Commands) -> Result<()> {
        self.layers.retain(|key, layer| {
            if batches
                .get(key)
                .is_none_or(|batch| batch.indices.is_empty())
            {
                // Dynamic canvases retain their material, including the texture.
                // Drop them when the script stops drawing them.
                if matches!(key.1, DrawRole::Script(_))
                    || matches!(key.2, MaterialKey::Screenshot(_))
                {
                    commands.entity(layer.entity).try_despawn();
                    return false;
                }
                layer.show(false, commands);
            }
            true
        });
        for ((plane, role, texture), batch) in batches
            .into_iter()
            .filter(|(_, batch)| !batch.indices.is_empty())
        {
            if let MaterialKey::Texture(index) = texture {
                self.spec.texture(index)?;
            }
            let prepared = self
                .materials
                .get_mut(&texture)
                .context("missing selected menu material")?;
            let size = prepared.size;
            let layer = self
                .layers
                .entry((plane, role, texture))
                .or_insert_with(|| {
                    if let Some(layer) = self.resident.upgrade().and_then(|shared| {
                        super::resident::Resident(shared)
                            .menu_canvas(self.band as u8, (plane, role, texture))
                    }) {
                        return layer;
                    }
                    let layer = Layer::with_batch(
                        prepared.material.clone(),
                        self.band.at(plane, role.depth()),
                        batch.clone(),
                        size,
                        commands,
                    );
                    commands.entity(layer.entity).insert((
                        match self.band {
                            DepthBand::Field => RenderLayers::default(),
                            DepthBand::Battle => RenderLayers::layer(crate::battle_view::LAYER),
                        },
                        // Sliding pages must submit their initially offscreen layers
                        // before the draw fence lets the opening animation advance.
                        bevy::camera::visibility::NoFrustumCulling,
                    ));
                    layer
                });
            // A language-specific icon slot can disappear and later return
            // while this canvas remains available.
            if layer.material != prepared.material {
                layer.material = prepared.material.clone();
                commands
                    .entity(layer.entity)
                    .insert(MeshMaterial2d(layer.material.clone()));
            }
            layer.update(batch, size);
            layer.show(true, commands);
        }
        let expected: std::collections::HashSet<_> = self
            .layers
            .values()
            .filter(|layer| layer.visible)
            .map(|layer| bevy::render::sync_world::MainEntity::from(layer.entity))
            .collect();
        let mut report = self.draws.0.lock().unwrap();
        if !report.armed || expected != report.expected {
            // The first draw admits this visit. Thereafter startup-resident canvases
            // can animate while the GPU confirms the current page's actual drawing.
            self.resident_motion = self.active_page.is_some()
                && (self.resident_motion
                    || report.completed.load(std::sync::atomic::Ordering::Acquire))
                && self.visible_canvases_resident();
            *report = crate::gpu_prepare::Report {
                armed: true,
                // A script may intentionally submit no UI geometry, including
                // on a service screen that retains its own page identity.
                direct: expected.is_empty() && self.active_page.is_some(),
                expected,
                ..Default::default()
            };
        }
        commands.insert_resource(self.draws.clone());
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn render_battle_scan_panel(
        &mut self,
        [x, y, width, height]: [f32; 4],
        font: &BitmapFont,
        dialogue: &DialogueArt,
        preferences: &resonance_content::menu_data::CustomizeSettings,
        commands: &mut Commands,
    ) -> Result<()> {
        let mut draw = self.begin_drawing(font, dialogue, Some(preferences), 0)?;
        let mut color = preferences.colors.choice;
        color[..3].iter_mut().for_each(|channel| *channel /= 2);
        color[3] = 160;
        // Battle text uses 480 rows; the shared window renderer uses 448.
        draw.colored_frame(
            [x, y * SCENE_HEIGHT as f32 / HEIGHT as f32, width, height],
            false,
            color,
        )?;
        self.submit_drawing(draw.batches, commands)
    }

    pub(crate) fn render_battle_results_panel(
        &mut self,
        panels: impl Iterator<Item = [f32; 4]>,
        font: &BitmapFont,
        dialogue: &DialogueArt,
        preferences: &resonance_content::menu_data::CustomizeSettings,
        commands: &mut Commands,
    ) -> Result<()> {
        let mut draw = self.begin_drawing(font, dialogue, Some(preferences), 0)?;
        for panel in panels {
            draw.colored_frame(panel, false, draw.popup_color())?;
        }
        let mut batches = draw.batches;
        // Results already use the 480-row overlay canvas. Undo the menu's
        // 448-row expansion for this panel, including its frame corners.
        let center = HEIGHT as f32 / 2.;
        let scale = SCENE_HEIGHT as f32 / HEIGHT as f32;
        for position in batches.values_mut().flat_map(|batch| &mut batch.positions) {
            position[1] = center + (position[1] - center) * scale;
        }
        self.submit_drawing(batches, commands)
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn render_battle_page_with_script(
        &mut self,
        page: BattlePage<'_>,
        future: Option<(BattlePage<'_>, f32)>,
        font: &BitmapFont,
        dialogue: &DialogueArt,
        preferences: &resonance_content::menu_data::CustomizeSettings,
        tick: u32,
        scripts: BattleScripts<'_>,
        commands: &mut Commands,
    ) -> Result<()> {
        if scripts.command.is_some_and(|frame| !frame.themed()) {
            return self.render_script(
                scripts.command,
                font,
                dialogue,
                Some(preferences),
                tick,
                commands,
            );
        }
        let kind = page.kind();
        self.set_page(Some(match &page {
            BattlePage::Editor(menu, _) if kind == Page::Main => {
                ActivePage::Script(menu.script_instance())
            }
            _ => ActivePage::Menu(kind),
        }));
        let future = future.filter(|(p, _)| p.kind() == kind);
        let interpolating = future.is_some();
        let (forward, backward) = future.as_ref().map_or((None, None), |(_, alpha)| {
            interpolation(scripts.editor, scripts.next_editor, *alpha)
        });
        let sample = |page: BattlePage,
                      editor: Option<&ScriptFrame>,
                      tick,
                      trail,
                      prediction|
         -> Result<_> {
            let mut draw = self.begin_drawing(font, dialogue, Some(preferences), tick)?;
            draw.viewer = scripts.viewer;
            draw.trail = trail;
            draw.interpolating = interpolating;
            draw.prediction = prediction;
            if let Some(frame) = editor.filter(|f| f.paint.is_some()) {
                Canvas::new(&mut draw, frame).battle(page).run()?;
            }
            draw.battle_overlays(editor, scripts.command)?;
            Ok((draw.batches, draw.trail))
        };
        let (mut batches, trail) =
            sample(page, scripts.editor, tick, self.animation.trail, forward)?;
        if let Some((next, alpha)) = future
            && let Ok((next, _)) = sample(
                next,
                scripts.next_editor,
                tick.wrapping_add(1),
                trail,
                backward,
            )
        {
            interpolate_batches(&mut batches, &next, alpha);
        }
        self.animation.trail = trail;
        self.submit_drawing(batches, commands)
    }

    fn sample(
        &self,
        source: Source<'_>,
        font: &BitmapFont,
        dialogue: &DialogueArt,
        frame: MenuFrame<'_>,
        animation: &MenuAnimation,
    ) -> Result<PageDrawing> {
        let menu = source.menu();
        let (field, world, state) = match source {
            Source::Field(s) => (Some(s), None, Some(&s.events.world)),
            Source::World(s, _) => (None, Some(s), Some(&s.events.world)),
            Source::Title(_) => (None, None, None),
        };
        let party = state.and_then(|s| s.party.as_ref());
        // A shop stays alive under Equip, but only the active script owns the canvas.
        let field = field.filter(|_| menu.is_none());
        let casino = field.and_then(|s| s.casino.as_ref()).zip(party);
        let shop = field.and_then(|s| s.shop.as_ref()).zip(party);
        let crafting = field.and_then(|s| s.crafting.as_ref()).zip(party);
        let notice = world
            .filter(|s| s.active_skit.is_none() && s.menu.is_none())
            .and_then(|_| animation.world_notice.value());
        let ship_notice = animation
            .ship_notice
            .value()
            .filter(|_| world.is_some_and(|s| s.player_has_control()));
        let system = menu.is_some_and(|m| {
            m.page() == Page::System || m.page() == Page::Main && frame.closing_system
        });
        let page = menu
            .map(|menu| match ActivePage::for_menu(menu) {
                ActivePage::Menu(_) if system => ActivePage::Menu(Page::System),
                page => page,
            })
            .or_else(|| shop.map(|_| ActivePage::Shop))
            .or_else(|| crafting.map(|_| ActivePage::Crafting))
            .or_else(|| casino.map(|_| ActivePage::Casino))
            .or_else(|| notice.or(ship_notice).map(|_| ActivePage::WorldNotice));
        if page.is_none() {
            return Ok((None, DrawBatches::new(), animation.trail));
        }
        let preferences = menu.and_then(Menu::preferences).or_else(|| {
            party
                .filter(|_| {
                    world.is_some() || shop.is_some() || crafting.is_some() || casino.is_some()
                })
                .map(|p| &p.settings.preferences)
        });
        let mut draw = self.begin_drawing(font, dialogue, preferences, frame.tick)?;
        draw.viewer = frame.viewer;
        draw.trail = if page == frame.previous_page {
            animation.trail
        } else {
            Default::default()
        };
        draw.prediction = frame.prediction;
        draw.interpolating = frame.interpolating;
        let script = source.script();
        if let Some(script) = script.filter(|script| !script.themed()) {
            draw.script_overlay(&script.commands)?;
            return Ok((page, draw.batches, draw.trail));
        }
        let stat_source = menu
            .and_then(|menu| menu.checkpoint.as_ref())
            .map(|checkpoint| {
                let progress = checkpoint.progress();
                (&progress.party, &progress.event_flags)
            })
            .or_else(|| party.zip(state.map(|s| &s.event_flags)));
        if let Some((party, flags)) = stat_source {
            draw.stats = resonance_game::menu::stats::Projection::new(
                resonance_game::menu::stats::Projection::scaling_unlocked(flags),
                &party.battles.kills,
            );
        }

        if let Some(frame) = script {
            let mut canvas = Canvas::new(&mut draw, frame);
            canvas.menu = menu;
            canvas.system = system;
            canvas.shop = shop;
            canvas.crafting = crafting;
            canvas.casino = casino;
            canvas.run()?;
        } else if let Some((message, acknowledgement, opacity)) = notice {
            draw.plane = 3;
            draw.opacity = opacity;
            let lines = draw.wrap_notice(message, 24., 600.)?;
            let mut width: f32 = 0.;
            for line in &lines {
                width = width.max(draw.text_width(line, 24.)?);
            }
            // A tight top notice, 12-pixel inset, 26-pixel
            // line pitch. Enter/Leave are separate button ribbons below it.
            let height = lines.len() as f32 * 26.;
            let top = 24. - ((height + 48.) * (255 - opacity) as f32 / 255.).trunc();
            let left = ((640. - width) / 2.).trunc();
            draw.colored_frame(
                [left - 12., top - 12., width + 24., height + 24.],
                false,
                draw.popup_color(),
            )?;
            for (index, line) in lines.iter().enumerate() {
                draw.text_size(line, [left, top + index as f32 * 26.], [24., 24.], WHITE)?;
            }
            if !acknowledgement {
                let enter = self.world_label("world_enter", "Enter");
                let leave = self.world_label("world_leave", "Leave");
                let width = draw
                    .text_width(enter, 24.)?
                    .max(draw.text_width(leave, 24.)?);
                // Leave 8 pixels beyond the ribbon's 4-pixel offset and two 16-pixel ends.
                let x = 504_f32.min(596. - width);
                draw.world_button(6, enter, [x, 76.])?;
                draw.world_button(8, leave, [x, 104.])?;
            }
        } else if let Some((label, _, opacity)) = ship_notice {
            draw.opacity = opacity;
            let x = 616. - draw.text_width(label, 24.)? - 24.;
            draw.world_button(8, label, [x, 24.])?;
        }
        if let Some(script) = script.filter(|script| !script.commands.is_empty()) {
            draw.script_overlay(&script.commands)?;
        }
        Ok((page, draw.batches, draw.trail))
    }

    fn sample_prediction(
        &self,
        source: Source<'_>,
        font: &BitmapFont,
        dialogue: &DialogueArt,
        mut frame: MenuFrame<'_>,
        prediction: &mut crate::field_view::Prediction,
    ) -> Result<Option<PageDrawing>> {
        let Some(next) = prediction.endpoint().and_then(|e| source.at_endpoint(e)) else {
            return Ok(None);
        };
        frame.interpolating = true;
        let (forward, backward) = interpolation(source.script(), next.script(), prediction.alpha);
        let (page, mut batches, trail) = self.sample(
            source,
            font,
            dialogue,
            MenuFrame {
                prediction: forward,
                ..frame
            },
            &self.animation,
        )?;
        frame.previous_page = page;
        frame.tick = frame.tick.wrapping_add(1);
        frame.closing_system = source.menu().is_some_and(|m| m.page() == Page::System);
        let next = prediction.scratch_scene(|endpoint, alpha| {
            let next = source.at_endpoint(endpoint).expect("same menu endpoint");
            let mut animation = self.animation.clone();
            animation.trail = trail;
            animation.advance(next, &self.spec.labels);
            self.sample(
                next,
                font,
                dialogue,
                MenuFrame {
                    prediction: backward,
                    ..frame
                },
                &animation,
            )
            .map(|(next_page, batches, _)| (next_page == page).then_some((batches, alpha)))
        });
        let Some(next) = next else { return Ok(None) };
        if let Some((next, alpha)) = next? {
            interpolate_batches(&mut batches, &next, alpha);
        }
        Ok(Some((page, batches, trail)))
    }

    #[allow(clippy::too_many_arguments)]
    pub fn render(
        &mut self,
        source: Source<'_>,
        font: &BitmapFont,
        dialogue: &DialogueArt,
        presentation_tick: u32,
        resolution: super::super::Resolution,
        viewer: Option<&crate::menu_scene::Viewer>,
        prediction: Option<&mut crate::field_view::Prediction>,
        commands: &mut Commands,
    ) -> Result<()> {
        self.resolution = resolution;
        self.animation.advance(source, &self.spec.labels);
        let frame = MenuFrame {
            viewer,
            previous_page: self.active_page,
            tick: presentation_tick,
            ..Default::default()
        };
        let predicted = prediction.and_then(|p| {
            match self.sample_prediction(source, font, dialogue, frame, p) {
                Ok(drawing) => drawing,
                Err(error) => {
                    p.report_error(&error);
                    None
                }
            }
        });
        let result = predicted
            .map_or_else(
                || self.sample(source, font, dialogue, frame, &self.animation),
                Ok,
            )
            .and_then(|(page, mut batches, trail)| {
                self.animation.trail = trail;
                self.set_page(page);
                self.prepare_screenshots(source.menu(), &mut batches)?;
                self.submit_drawing(batches, commands)
            });
        if result.is_err() {
            self.clear_page(commands);
        }
        result
    }
}

type DrawBatches = BTreeMap<(usize, DrawRole, MaterialKey), Batch>;
type PageDrawing = (
    Option<ActivePage>,
    DrawBatches,
    super::super::choice_cursor::Trail,
);

struct Drawing<'a> {
    viewer: Option<&'a crate::menu_scene::Viewer>,
    library: &'a resonance_content::library::Library,
    screen: [f32; 4],
    spec: &'a MenuArt,
    font: &'a BitmapFont,
    selection: &'a resonance_content::font::SelectionArt,
    cursor_texture: &'a resonance_content::font::UiTexture,
    trail: super::super::choice_cursor::Trail,
    interpolating: bool,
    preferences: Option<&'a resonance_content::menu_data::CustomizeSettings>,
    input_atlas: &'a crate::input_icons::Atlas,
    prompt_device: crate::input_icons::PromptDevice,
    experience: &'a [u32],
    tick: u32,
    stats: resonance_game::menu::stats::Projection<'a>,
    plane: usize,
    opacity: u8,
    offset: [f32; 2],
    batches: DrawBatches,
    prediction: Option<Interpolation<'a>>,
}
impl<'a> Drawing<'a> {
    fn batch(&mut self, texture: MaterialKey) -> &mut Batch {
        self.batch_role(DrawRole::Text, texture)
    }
    fn batch_role(&mut self, role: DrawRole, texture: MaterialKey) -> &mut Batch {
        self.batches.entry((self.plane, role, texture)).or_default()
    }

    fn vertex_counts(&self) -> BTreeMap<(usize, DrawRole, MaterialKey), usize> {
        self.batches
            .iter()
            .map(|(&key, batch)| (key, batch.positions.len()))
            .collect()
    }
    /// Clip only newly drawn vertices, in the authored menu coordinates.
    fn clip_rows(
        &mut self,
        starts: BTreeMap<(usize, DrawRole, MaterialKey), usize>,
        [top, bottom]: [f32; 2],
    ) {
        let [_, top, _, bottom] =
            super::super::choice_cursor::overlay_rect([0., top, 640., bottom]);
        let center = resonance_content::HEIGHT as f32 / 2.;
        for (key, batch) in &mut self.batches {
            if key.1 == DrawRole::Cursor {
                continue;
            }
            batch.clip_vertical(
                starts.get(key).copied().unwrap_or(0),
                center - top,
                center - bottom,
            );
        }
    }

    fn window(&self) -> &resonance_content::menu::WindowArt {
        &self.spec.windows[&self.preferences.map_or(1, |s| usize::from(s.window))]
    }
    fn menu_color(&self) -> [u8; 4] {
        self.preferences.map_or(self.spec.fill, |s| s.colors.menu)
    }
    fn popup_color(&self) -> [u8; 4] {
        self.preferences
            .map_or(self.spec.popup_fill, |s| s.colors.popup)
    }
    fn cursor_texture(&self) -> (MaterialKey, [f32; 2]) {
        self.window().cursor.map_or(
            (
                MaterialKey::Cursor,
                [
                    self.cursor_texture.width as f32,
                    self.cursor_texture.height as f32,
                ],
            ),
            |index| {
                let image = &self.spec.textures[&index];
                (
                    MaterialKey::Texture(index),
                    [image.width as f32, image.height as f32],
                )
            },
        )
    }
    fn cursor_position(&self, anchor: [f32; 2], alpha: u8) -> [f32; 2] {
        let bob = if u16::from(alpha) * u16::from(self.opacity) / 255 >= 254 {
            let [amplitude, step] = self.window().cursor_motion;
            (amplitude * (step * 24. * (self.tick % 24) as f32 / 24.).sin()).trunc()
        } else {
            0.
        };
        [anchor[0] + bob, anchor[1] - bob]
    }
    fn cursor_trail(&mut self, anchor: [f32; 2], alpha: u8) {
        let position = self.cursor_position(anchor, alpha);
        if alpha == 255 && self.opacity == 255 {
            let strength = self.window().cursor_trail_alpha;
            let slots = self
                .trail
                .slots(self.tick, position.map(|v| v as i32), strength);
            for ([x, y], alpha) in slots {
                if self.interpolating || alpha != 0. {
                    self.cursor_image([x as f32, y as f32], alpha);
                }
            }
        }
        self.cursor(position, alpha);
    }
    fn cursor(&mut self, [x, y]: [f32; 2], alpha: u8) {
        let (layer, [w, h]) = self.cursor_texture();
        self.quad_role(
            DrawRole::Cursor,
            layer,
            [x + 8. - w, y + 12., x + 8., y + 12. + h],
            [0., 0., w, h],
            [0., 0., 0., f32::from(alpha >> 1) / 255.],
        );
        self.cursor_image([x, y], f32::from(alpha) / 255.);
    }
    fn cursor_image(&mut self, [x, y]: [f32; 2], alpha: f32) {
        let (layer, [w, h]) = self.cursor_texture();
        self.quad_role(
            DrawRole::Cursor,
            layer,
            [x + 4. - w, y + 8., x + 4., y + 8. + h],
            [0., 0., w, h],
            [1., 1., 1., alpha],
        );
    }
    fn alpha(&self, mut color: [f32; 4]) -> [f32; 4] {
        if self.opacity != 255 {
            color[3] = ((color[3] * 255.).round() * f32::from(self.opacity) / 255.).floor() / 255.;
        }
        color
    }
    fn quad(&mut self, texture: MaterialKey, rect: [f32; 4], uv: [f32; 4], color: [f32; 4]) {
        self.quad_role(DrawRole::Text, texture, rect, uv, color);
    }
    fn quad_role(
        &mut self,
        role: DrawRole,
        texture: MaterialKey,
        rect: [f32; 4],
        uv: [f32; 4],
        color: [f32; 4],
    ) {
        let color = self.alpha(color);
        let rect = std::array::from_fn(|i| rect[i] + self.offset[i % 2]);
        self.batch_role(role, texture).quad(
            super::super::choice_cursor::overlay_rect(rect),
            uv,
            color,
        );
    }
    fn frame(&mut self, rect: [f32; 4]) -> Result<()> {
        self.framed(rect, false)
    }
    fn framed(&mut self, rect: [f32; 4], ornament: bool) -> Result<()> {
        self.colored_frame(rect, ornament, self.menu_color())
    }
    fn dim_window_color(&self) -> [u8; 4] {
        let mut color = self.menu_color();
        color[..3].iter_mut().for_each(|channel| *channel /= 2);
        color
    }
    fn colored_frame(
        &mut self,
        [x, y, w, h]: [f32; 4],
        ornament: bool,
        color: [u8; 4],
    ) -> Result<()> {
        self.frame_detail([x, y, w, h], ornament, color, false)
    }
    fn frame_detail(
        &mut self,
        [x, y, w, h]: [f32; 4],
        ornament: bool,
        color: [u8; 4],
        decorated_left: bool,
    ) -> Result<()> {
        let window =
            self.spec.windows[&self.preferences.map_or(1, |s| usize::from(s.window))].clone();
        let pattern = *window
            .patterns
            .get(self.preferences.map_or(5, |s| usize::from(s.background)))
            .context("invalid selected background")?;
        self.spec.texture(pattern)?;
        let pattern = MaterialKey::Texture(pattern);
        let Some(slices) = window.slices else {
            let outset = f32::from(window.outset);
            let rect = [x - outset, y - outset, x + w + outset, y + h + outset];
            let start = self.batch_role(DrawRole::Background, pattern).colors.len();
            self.quad_role(
                DrawRole::Background,
                pattern,
                rect,
                [0., 0., w + outset * 2., h + outset * 2.],
                rgba(color),
            );
            for (index, level) in [4u16, 3, 2, 3].into_iter().enumerate() {
                let tint = std::array::from_fn(|channel| {
                    if channel == 3 {
                        color[3]
                    } else {
                        (u16::from(color[channel]) * level).div_ceil(4) as u8
                    }
                });
                self.batch_role(DrawRole::Background, pattern).colors[start + index] =
                    self.alpha(rgba(tint));
            }
            let [left, top, right, bottom] = rect;
            for (rect, shade) in [
                ([left, top, right, y], 128),
                ([left, top, x, bottom], 128),
                ([x + w, top, right, bottom], 16),
                ([left, y + h, right, bottom], 16),
            ] {
                self.quad_role(
                    DrawRole::Frame(0),
                    FONT,
                    rect,
                    [0.5; 4],
                    rgba([shade, shade, shade, color[3] >> 1]),
                );
            }
            return Ok(());
        };
        self.quad_role(
            DrawRole::Background,
            pattern,
            [x, y, x + w, y + h],
            [0., 0., w, h],
            rgba(color),
        );
        let outset = f32::from(window.outset);
        const JOIN: f32 = 16.;
        let flourish_outset = window.flourish_outset.map(f32::from);
        for texture in 1..=8 {
            if decorated_left && matches!(texture, 3 | 5 | 7) {
                continue;
            }
            let texture = if texture == 8 && ornament { 9 } else { texture };
            let image = self.spec.texture(slices[texture])?;
            let (tw, th) = (image.width as f32, image.height as f32);
            let (rect, uv) = match texture {
                1 | 2 => {
                    let join = if decorated_left {
                        f32::from(window.left_joins[texture - 1])
                    } else {
                        JOIN
                    };
                    let top = if texture == 1 {
                        y - outset
                    } else {
                        y + h + outset - th
                    };
                    (
                        [x + join, top, x + w - JOIN, top + th],
                        [0., 0., w - join - JOIN, th],
                    )
                }
                3 | 4 => {
                    let left = if texture == 3 {
                        x - outset
                    } else {
                        x + w + outset - tw
                    };
                    ([left, y + JOIN, left + tw, y + h - JOIN], [0., 0., tw, h])
                }
                9 => {
                    let [dx, dy] = window.right_flourish_inset.map(f32::from);
                    let (left, top) = (x + w - dx, y + h - dy);
                    ([left, top, left + tw, top + th], [0., 0., tw, th])
                }
                _ => {
                    let left = if texture % 2 == 0 {
                        x + w + outset - tw
                    } else {
                        x - outset
                    };
                    let top = if texture >= 7 {
                        y + h + outset - th
                    } else {
                        y - outset
                    };
                    ([left, top, left + tw, top + th], [0., 0., tw, th])
                }
            };
            self.quad_role(
                DrawRole::Frame(texture as u8),
                MaterialKey::Texture(slices[texture]),
                rect,
                uv,
                [1.; 4],
            );
        }
        if decorated_left {
            for texture in [10, 11] {
                let image = self.spec.texture(slices[texture])?;
                let (tw, th) = (image.width as f32, image.height as f32);
                let top = if texture == 10 {
                    y - flourish_outset[1]
                } else {
                    y + h + outset - th
                };
                let left = x - if texture == 10 {
                    flourish_outset[0]
                } else {
                    f32::from(window.foot_outset)
                };
                self.quad_role(
                    DrawRole::Frame(texture as u8),
                    MaterialKey::Texture(slices[texture]),
                    [left, top, left + tw, top + th],
                    [0., 0., tw, th],
                    [1.; 4],
                );
            }
            let top = y + f32::from(window.left_strip[0]);
            let bottom = y + h - f32::from(window.left_strip[1]);
            if bottom > top {
                self.quad_role(
                    DrawRole::Frame(3),
                    MaterialKey::Texture(slices[3]),
                    [
                        x - outset,
                        top,
                        x - outset + self.spec.texture(slices[3])?.width as f32,
                        bottom,
                    ],
                    [
                        0.,
                        0.,
                        self.spec.texture(slices[3])?.width as f32,
                        bottom - top,
                    ],
                    [1.; 4],
                );
            }
        }
        Ok(())
    }
    fn physical_icon(
        &mut self,
        input: &resonance_content::input::PhysicalInput,
        [x, y]: [f32; 2],
        size: f32,
    ) -> Result<()> {
        self.physical_icon_state(input, [x, y], size, false)
    }
    fn physical_icon_state(
        &mut self,
        input: &resonance_content::input::PhysicalInput,
        [x, y]: [f32; 2],
        size: f32,
        pressed: bool,
    ) -> Result<()> {
        let rect = crate::input_icons::rect_state(self.input_atlas, input, pressed);
        self.quad_role(
            DrawRole::Content,
            MaterialKey::InputIcons,
            [x, y, x + size, y + size],
            glyph_uv(rect),
            [1.; 4],
        );
        if !crate::input_icons::has_specific_icon(self.input_atlas, input) {
            self.plane += 1;
            let label = crate::input_icons::short_label(input);
            let width = (size / label.len().max(1) as f32).min(12.);
            self.text_size(
                &label,
                [x + 3., y + size * 0.3],
                [width, size * 0.4],
                if pressed { 0 } else { WHITE },
            )?;
            self.plane -= 1;
        }
        Ok(())
    }
    fn binding_icons(
        &mut self,
        inputs: Vec<&resonance_content::input::PhysicalInput>,
        separator: &str,
        [mut x, y]: [f32; 2],
        maximum_size: f32,
        right: f32,
    ) -> Result<()> {
        if inputs.is_empty() {
            return self.text_size("-", [x, y + 3.], [14., 20.], WHITE);
        }
        let n = inputs.len() as f32;
        let size = maximum_size.min((right - x) / (n + (n - 1.) * 0.5));
        let top = y + (maximum_size - size) / 2.;
        for (i, input) in inputs.into_iter().enumerate() {
            if i != 0 {
                self.text_size(
                    separator,
                    [x + size * 0.1, top + size * 0.2],
                    [size * 0.3, size * 0.65],
                    GOLD,
                )?;
                x += size * 0.5;
            }
            self.physical_icon(input, [x, top], size)?;
            x += size;
        }
        Ok(())
    }
    fn menu_line_width(&self, line: &[MenuSpan], width: f32) -> Result<f32> {
        line.iter()
            .map(|span| match span {
                MenuSpan::Text { text, .. } => self.text_width(text, width),
                MenuSpan::Button { .. } => Ok(24.),
            })
            .sum()
    }

    fn menu_line(&mut self, line: &[MenuSpan], [mut x, y]: [f32; 2], width: f32) -> Result<()> {
        for span in line {
            match span {
                MenuSpan::Text { text, color } => {
                    self.text(text, [x, y], width, usize::from(*color))?;
                    x += self.text_width(text, width)?;
                }
                MenuSpan::Button { sprite } => {
                    self.button(usize::from(*sprite), [x, y])?;
                    x += 24.;
                }
            }
        }
        Ok(())
    }

    fn button(&mut self, id: usize, [x, y]: [f32; 2]) -> Result<()> {
        if resonance_content::input_prompts::PANEL_GLYPHS.contains(&id) {
            self.sprite(self.spec.sprite(Sprite::Buttons, id)?, [x, y]);
            return Ok(());
        }
        let map = self
            .preferences
            .map(|p| p.keymap.clone())
            .unwrap_or_default();
        for prompt in crate::input_icons::controller_quads(
            self.input_atlas,
            &map,
            id,
            [x, y, x + 24., y + 24.],
            self.tick % 40 < 20,
            self.prompt_device,
        )? {
            if let Some(input) = prompt.input {
                self.physical_icon_state(
                    &input,
                    [prompt.rect[0], prompt.rect[1]],
                    prompt.rect[2] - prompt.rect[0],
                    prompt.pressed,
                )?;
            } else {
                self.quad_role(
                    DrawRole::Content,
                    MaterialKey::InputIcons,
                    prompt.rect,
                    glyph_uv(prompt.uv),
                    [1.; 4],
                );
            }
        }
        Ok(())
    }
    fn world_button(&mut self, button: usize, label: &str, [x, y]: [f32; 2]) -> Result<()> {
        let width = self.text_width(label, 24.)?;
        let left = self.spec.sprite(Sprite::Buttons, 19)?;
        let middle = self.spec.sprite(Sprite::Buttons, 20)?;
        let right = self.spec.sprite(Sprite::Buttons, 21)?;
        let start = x + 4.;
        let center = start + left[2] as f32;
        self.sprite(left, [start, y + 6.]);
        self.sprite_rect(
            middle,
            [center, y + 6., center + width, y + 6. + middle[3] as f32],
            [1.; 4],
        );
        self.sprite(right, [center + width, y + 6.]);
        self.button(button, [x, y])?;
        // Atlas layers follow the font within a plane. Native text is drawn
        // after its ribbon, so put the caption on the next plane.
        self.plane += 1;
        let result = self.text_size(label, [x + 24., y - 2.], [24.; 2], WHITE);
        self.plane -= 1;
        result
    }
    fn sprite(&mut self, rect: [u32; 4], [x, y]: [f32; 2]) {
        self.sprite_color(rect, [x, y], [1.; 4]);
    }
    fn sprite_rect(&mut self, sprite: [u32; 4], rect: [f32; 4], color: [f32; 4]) {
        self.quad_role(DrawRole::Content, ATLAS, rect, glyph_uv(sprite), color);
    }
    fn sprite_color(&mut self, rect: [u32; 4], [x, y]: [f32; 2], color: [f32; 4]) {
        self.sprite_rect(rect, [x, y, x + rect[2] as f32, y + rect[3] as f32], color);
    }
    fn doll_portrait(&mut self, key: &resonance_content::items::Key, rect: [f32; 4]) -> bool {
        // A save preview can refer to a mod that is no longer installed.
        let Some(&(sprite, texture)) = self.spec.sprites.doll_portraits.get(key) else {
            return false;
        };
        self.quad_role(
            DrawRole::PortraitBadge,
            MaterialKey::Texture(texture),
            rect,
            glyph_uv(sprite),
            [1.; 4],
        );
        true
    }
    fn portrait(
        &mut self,
        status: &resonance_events::party::Member,
        [x, y]: [f32; 2],
    ) -> Result<()> {
        let knockout = status.knocked_out();
        let petrified = status.ailments.petrified && !knockout;
        let poisoned = status.ailments.poison.has_mild() || status.ailments.poison.has_severe();
        let role = self
            .library
            .catalogue::<resonance_content::characters::Entry>()?
            .get(&status.character)?
            .native_role;
        let half = 128. / 255.;
        let tint = if knockout {
            [half, half, half, 1.]
        } else if poisoned && !petrified {
            [half, 1., half, 1.]
        } else {
            [1.; 4]
        };
        if let Some(role) = role {
            let group = if petrified {
                Sprite::PetrifiedPortraits
            } else {
                Sprite::Portraits
            };
            self.sprite_color(self.spec.sprite(group, role.index())?, [x, y], tint);
        }
        // Keep the wearer visible, even with separate portrait textures.
        let badged = status
            .narikiri_doll
            .as_ref()
            .is_some_and(|key| self.doll_portrait(key, [x + 40., y, x + 64., y + 24.]));
        if knockout || petrified {
            return Ok(());
        }
        if status.ailments.curse {
            self.sprite(self.spec.sprite(Sprite::ConditionIcons, 12)?, [x, y]);
            self.sprite_color(
                self.spec.sprite(Sprite::ConditionIcons, 13)?,
                [x, y],
                [1., 1., 1., blink_opacity(self.tick, 40, 15)],
            );
            return Ok(());
        }
        let (frame, offset) = if status.ailments.paralysis {
            let frame = if self.tick % 40 < 20 { 8 } else { 10 };
            self.sprite(self.spec.sprite(Sprite::ConditionIcons, frame)?, [x, y]);
            (frame + 1, 40.)
        } else if poisoned {
            let frame_ticks = if status.ailments.poison.has_severe() {
                4
            } else {
                8
            };
            ((self.tick / frame_ticks % 4) as usize, 48.)
        } else {
            return Ok(());
        };
        let icon = self.spec.sprite(Sprite::ConditionIcons, frame)?;
        // The badge and equipment marker occupy the two right corners.
        let at = if badged {
            [x, y + 64. - icon[3] as f32]
        } else {
            [x + offset, y]
        };
        self.sprite(icon, at);
        Ok(())
    }
    fn text_width(&self, text: &str, width: f32) -> Result<f32> {
        bitmap_text::width(self.font, text, width, Spacing::Menu)
    }
    fn slanted(
        &mut self,
        role: DrawRole,
        texture: MaterialKey,
        rect: [f32; 4],
        uv: [f32; 4],
        colors: [[f32; 4]; 4],
        inset: f32,
    ) {
        self.quad_role(role, texture, rect, uv, colors[0]);
        if inset == 0. && colors == [colors[0]; 4] {
            return;
        }
        let colors = colors.map(|color| self.alpha(color));
        let batch = self.batch_role(role, texture);
        let start = batch.positions.len() - 4;
        batch.positions[start][0] += inset;
        batch.positions[start + 1][0] += inset;
        batch.colors[start..].copy_from_slice(&colors);
    }

    /// Resolve artwork, preferences and animation at replay time for both hosts.
    pub(super) fn painted_quad(
        &mut self,
        bounds: Option<[f32; 4]>,
        brush: paint_art::Brush,
        skew: f32,
    ) -> Result<()> {
        use paint_art::Brush;
        let mut rect = bounds.unwrap_or(self.screen);
        let (role, texture, uv, colors) = match brush {
            Brush::Solid(color) => (DrawRole::Text, FONT, [0.5; 4], [color; 4]),
            Brush::Overlay(color) => (DrawRole::Background, FONT, [0.5; 4], [color; 4]),
            Brush::Gradient(colors) => (DrawRole::Text, FONT, [0.5; 4], colors),
            Brush::Shade(reversed) => {
                let mut shade = self.preferences.map_or(self.spec.shade, |s| {
                    [s.colors.shade_top, s.colors.shade_bottom]
                });
                if reversed {
                    shade.reverse();
                }
                let [top, bottom] = shade.map(rgba);
                (
                    DrawRole::Background,
                    FONT,
                    [0.5; 4],
                    [top, top, bottom, bottom],
                )
            }
            Brush::Bar(index, alpha) => {
                let mut colors = *self
                    .spec
                    .sprites
                    .bar_colors
                    .get(index)
                    .context("missing menu bar colors")?;
                for color in &mut colors {
                    color[3] = ((u16::from(color[3]) * u16::from(alpha)) >> 8) as u8;
                }
                (DrawRole::Text, FONT, [0.5; 4], colors.map(rgba))
            }
            Brush::Number(index, tile) => {
                let [u, v, w, h] = self.spec.sprite(Sprite::Numbers, 0)?;
                anyhow::ensure!(
                    u64::from(tile) * 16 + 15 <= u64::from(w),
                    "number tile outside sprite"
                );
                let left = u as f32 + tile as f32 * 16.;
                let uv = [left, v as f32, left + 15., v as f32 + h as f32];
                let [mut top, mut bottom] = *self
                    .spec
                    .sprites
                    .number_colors
                    .get(index)
                    .context("missing menu number colors")?;
                top[3] = ((u16::from(top[3]) * 255) >> 8) as u8;
                bottom[3] = top[3];
                (
                    DrawRole::Content,
                    ATLAS,
                    uv,
                    [top, top, bottom, bottom].map(rgba),
                )
            }
            Brush::Selection(row, alpha) => {
                let mode = self.preferences.map_or(self.selection.mode, |s| s.window);
                if (mode == 0) != (row == -1) {
                    return Ok(());
                }
                if row != -1 {
                    let offset = *self
                        .selection
                        .row_offsets
                        .get(row as usize)
                        .context("invalid selection row")?;
                    rect[0] -= f32::from(offset);
                    rect[2] += f32::from(offset);
                }
                let mut color = self
                    .preferences
                    .map_or(self.selection.color, |s| s.colors.selection);
                color[3] = (u16::from(color[3]) * u16::from(alpha) / 255) as u8;
                (DrawRole::Text, FONT, [0.5; 4], [rgba(color); 4])
            }
            Brush::Texture(slot, period, duration) => {
                let image = self.spec.texture(slot)?;
                let (w, h) = (image.width as f32, image.height as f32);
                if rect[0] == rect[2] && rect[1] == rect[3] {
                    rect[2] += w;
                    rect[3] += h;
                }
                anyhow::ensure!(duration <= period, "invalid blink duration");
                let alpha = if duration == 0 {
                    1.
                } else {
                    blink_opacity(self.tick, period, duration)
                };
                (
                    DrawRole::Scroll,
                    MaterialKey::Texture(slot),
                    [0., 0., w, h],
                    [[1., 1., 1., alpha]; 4],
                )
            }
        };
        self.slanted(role, texture, rect, uv, colors, skew);
        Ok(())
    }
    /// Standard menu glyphs are 24 pixels tall; width controls their proportions.
    fn text(&mut self, text: &str, position: [f32; 2], width: f32, color: usize) -> Result<()> {
        self.text_size(text, position, [width, 24.], color)
    }
    fn text_size(
        &mut self,
        text: &str,
        position: [f32; 2],
        size: [f32; 2],
        color: usize,
    ) -> Result<()> {
        let color = rgba(
            *self
                .spec
                .palette
                .get(color)
                .context("unknown menu text color")?,
        );
        let font = self.font;
        bitmap_text::layout(font, text, position, size, Spacing::Menu, |c, rect| {
            if let Some((slot, atlas)) = &self.spec.font
                && atlas.covers(c)
            {
                self.quad_role(
                    DrawRole::MenuGlyph,
                    MaterialKey::Texture(*slot),
                    rect,
                    glyph_uv(atlas.glyphs[&c].rect),
                    color,
                );
            } else {
                self.quad(FONT, rect, glyph_uv(font.glyphs[&c].rect), color);
            }
        })
    }
}
fn rgba(color: [u8; 4]) -> [f32; 4] {
    color.map(|v| f32::from(v) / 255.)
}
fn wrap(text: &str, width: usize) -> String {
    let mut result = String::new();
    let mut column = 0;
    for word in text.split_whitespace() {
        if column > 0 {
            if column + 1 + word.chars().count() > width {
                result.push('\n');
                column = 0;
            } else {
                result.push(' ');
                column += 1;
            }
        }
        result.push_str(word);
        column += word.chars().count();
    }
    result
}
