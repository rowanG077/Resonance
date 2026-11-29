//! Prepared bitmap menu layers. Coordinates use the authored 640×448 canvas.
use super::bitmap_text::Spacing;
use super::*;
use crate::choice_cursor::overlay_rect;
use DrawRole::{Background, Content, Frame, MenuGlyph, PortraitBadge, Scroll};
use MaterialKey::{InputIcons, Screenshot, Texture};
use bevy::camera::visibility::RenderLayers;
use paint_art::WindowStyle;
use resonance_content::{
    HEIGHT, SCENE_HEIGHT,
    diagnostics::Diagnostics,
    input::PhysicalInput,
    items::{Entry as Item, Key as ItemKey},
    menu::{MenuArt, MenuTexture, Sprite, WindowArt},
    menu_data::{MenuSpan, MenuText},
};
use resonance_game::menu::script::paint::{art as paint_art, menu_label};
use resonance_game::menu::stats::Projection as Stats;
use resonance_game::menu::{
    Menu, Page,
    script::{Frame as ScriptFrame, paint::Interpolation},
};

#[path = "field_ui_menu/blit.rs"]
mod blit;
#[path = "field_ui_menu/canvas.rs"]
mod canvas;
use canvas::{Canvas, Owner};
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
    DepthBand::Field.at(1, Content.depth() + 0.5)
}
const ATLAS: MaterialKey = Texture(MenuArt::ATLAS_TEXTURE);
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
pub(crate) enum Source<'a> {
    Title(Option<&'a Menu>),
    Field(&'a FieldSession),
    World(&'a resonance_game::overworld::Session, Option<&'a str>),
}

impl<'a> Source<'a> {
    pub(super) fn menu(self) -> Option<&'a Menu> {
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

    pub(super) fn at_endpoint(
        self,
        endpoint: &'a crate::field_view::prediction::Endpoint,
    ) -> Option<Self> {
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
            settings.sampler = ui_sampler([repeat; 2], false);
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
    Image {
        sampler: ui_sampler(repeat, false),
        ..default()
    }
}

#[derive(Resource, Clone, Default, bevy::render::extract_resource::ExtractResource)]
#[extract_app(bevy::render::RenderApp)]
pub(crate) struct MenuDraws(pub Arc<std::sync::Mutex<crate::gpu_prepare::Report>>);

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
    fn canvas(
        &self,
        band: DepthBand,
        plane: usize,
        role: DrawRole,
        commands: &mut Commands,
    ) -> Layer {
        let layer = Layer::new(
            self.material.clone(),
            band.at(plane, role.depth()),
            commands,
        );
        // Sliding pages must submit their initially offscreen layers before
        // the draw fence lets the opening animation advance.
        let layers = match band {
            DepthBand::Field => RenderLayers::default(),
            DepthBand::Battle => RenderLayers::layer(crate::battle_view::LAYER),
        };
        commands
            .entity(layer.entity)
            .insert((layers, bevy::camera::visibility::NoFrustumCulling));
        layer
    }

    fn bind(surface: &Surface, size: [u32; 2], material: Handle<Surface>) -> Self {
        Self {
            image: surface.source.clone(),
            sampling: surface.sampling.clone(),
            size,
            material,
        }
    }

    fn install(
        surfaces: &mut Assets<Surface>,
        surface: Surface,
        size: [u32; 2],
        previous: Option<&Self>,
    ) -> Self {
        // Existing canvases in the field and battle both retain this handle.
        let material = if let Some(old) = previous
            && let Some(mut slot) = surfaces.get_mut(&old.material)
        {
            *slot = surface;
            old.material.clone()
        } else {
            surfaces.add(surface)
        };
        Self::bind(surfaces.get(&material).unwrap(), size, material)
    }
}

pub(super) struct MenuAssets<'a> {
    pub server: &'a AssetServer,
    pub materials: &'a mut Assets<Surface>,
    pub font: (&'a Handle<Surface>, &'a Arc<BitmapFont>),
    pub dialogue: &'a Arc<DialogueArt>,
    pub inputs: input_icons::Prepared,
    pub resident: &'a super::resident::Resident,
}

// All scenes use the same prepared language. Only the screenshot rows and
// live animation state belong to an individual menu.
#[derive(Clone)]
struct MenuSheets {
    font: Arc<BitmapFont>,
    dialogue: Arc<DialogueArt>,
    library: Library,
    spec: MenuArt,
    materials: BTreeMap<MaterialKey, MenuMaterial>,
    input_atlas: Arc<Atlas>,
}

type Screenshots = BTreeMap<usize, (Arc<[u8]>, MenuMaterial)>;

impl MenuSheets {
    /// Startup and language changes bind the same logical slots. Only startup
    /// leaves image decoding to the AssetServer. Reuse a live canvas's handle
    /// when a replacement needs a different texture or sampling mode.
    fn install(
        &mut self,
        images: MenuImages,
        previous: Option<&MenuArt>,
        server: &AssetServer,
        surfaces: &mut Assets<Surface>,
        mut add: impl FnMut(Image) -> Handle<Image>,
    ) {
        let images = images.upload(&mut add);
        let mut samplers = BTreeMap::from([(
            [true; 2],
            self.materials[&MaterialKey::Cursor].sampling.clone(),
        )]);
        self.materials.retain(
            |key, _| !matches!(key, Texture(index) if !self.spec.textures.contains_key(index)),
        );
        for (&index, texture) in &self.spec.textures {
            let key = Texture(index);
            let mut prior = self.materials.get_mut(&key);
            let repeat = menu_repeat(&self.spec, index, texture.repeat);
            let old = previous.and_then(|spec| Some((spec, spec.textures.get(&index)?)));
            let same_sampler =
                old.is_some_and(|(spec, old)| menu_repeat(spec, index, old.repeat) == repeat);
            let replacement = images.get(&texture.path);
            if same_sampler
                && old.is_some_and(|(_, old)| old.opaque == texture.opaque)
                && let Some(material) = prior.as_mut()
                && replacement.is_none_or(|image| *image == material.image)
            {
                material.size = [texture.width, texture.height];
                continue;
            }
            let image = replacement
                .or_else(|| prior.as_ref().map(|old| &old.image))
                .cloned()
                .unwrap_or_else(|| {
                    assert!(previous.is_none(), "new image was not prepared");
                    menu_image(server, texture.path.clone(), texture.repeat)
                });
            let sampling = match prior.as_ref().filter(|_| same_sampler) {
                Some(old) => old.sampling.clone(),
                None => samplers
                    .entry(repeat)
                    .or_insert_with(|| add(menu_sampler(repeat)))
                    .clone(),
            };
            let surface = Surface {
                sampling,
                opaque: texture.opaque,
                interpolation: UiInterpolation::Centroid,
                ..Surface::plain(image)
            };
            let material = MenuMaterial::install(
                surfaces,
                surface,
                [texture.width, texture.height],
                prior.as_deref(),
            );
            self.materials.insert(key, material);
        }
    }

    fn material<'a>(
        &'a self,
        key: MaterialKey,
        screenshots: &'a Screenshots,
    ) -> Option<&'a MenuMaterial> {
        match key {
            Screenshot(row) => screenshots.get(&row).map(|(_, m)| m),
            _ => self.materials.get(&key),
        }
    }
}

#[derive(Resource)]
pub(crate) struct MenuArtwork {
    server: AssetServer,
    sheets: Arc<MenuSheets>,
    screenshots: Screenshots,
    pending_screenshots: bool,
    resolution: Resolution,
    draws: MenuDraws,
    resident_motion: bool,
    experience: Arc<[u32]>,
    prompt_device: PromptDevice,
    pub(super) layers: BTreeMap<DrawKey, Layer>,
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
            self.menu.sheets.materials[&InputIcons].size,
        )
    }

    pub(crate) fn item_sprite(&self, key: &str) -> Result<([u32; 4], Handle<Image>)> {
        use resonance_content::menu_data::ui_handle;
        let items = self.menu.sheets.library.catalogue::<Item>()?;
        let slot = ui_handle(items.resolve(&ItemKey::new(key)?)?)?;
        let (rect, index) = self
            .menu
            .sheets
            .spec
            .sprite_with_texture(Sprite::ItemImages, slot.into())?
            .context("missing item icon")?;
        Ok((
            rect,
            self.menu.sheets.materials[&Texture(index)].image.clone(),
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
    trail: Trail,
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
        let last = self.tick.replace(tick);
        let elapsed = last.map_or(1, |last| tick.saturating_sub(last));
        let step = elapsed.saturating_mul(16).min(255) as u8;
        if let Some((text, acknowledgement)) = message {
            if self.message.as_ref().is_none_or(|(old, _)| old != text) {
                self.message = Some((text.to_owned(), acknowledgement));
                self.opacity = 0;
            }
            self.opacity = self.opacity.saturating_add(step);
        } else {
            self.opacity = self.opacity.saturating_sub(step);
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
        items: impl Iterator<Item = (&'a ItemKey, &'a Item)>,
        diagnostics: &Diagnostics,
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
    library: &Library,
    diagnostics: &Diagnostics,
    formats: bevy::image::CompressedImageFormats,
    retained: Option<RetainedImages>,
    read: impl Fn(&str) -> Result<B>,
) -> Result<MenuImages> {
    art.prepare_resources(&read, library)?;
    art.validate_structure()?;
    let items = library.catalogue::<Item>()?;
    MenuImages::prepare(art, items.iter(), diagnostics, formats, retained, read)
}

impl MenuArtwork {
    pub(super) fn retained_images(&self, changed_media: &BTreeSet<String>) -> RetainedImages {
        self.sheets
            .spec
            .textures
            .iter()
            .filter_map(|(&slot, texture)| {
                let material = self.sheets.materials.get(&Texture(slot))?;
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
        library: &Library,
        menu: MenuArt,
        images: MenuImages,
        (font, dialogue, input_atlas): (&Arc<BitmapFont>, &Arc<DialogueArt>, Arc<Atlas>),
        dialogue_images: &BTreeMap<usize, Handle<Image>>,
    ) {
        let cursor = &dialogue.cursor;
        let mut materials = self.sheets.materials.clone();
        if let Some(material) = materials.get_mut(&InputIcons) {
            material.size = input_atlas.size;
        }
        for (key, slot, size) in [
            (FONT, FONT_ATLAS, [font.width, font.height]),
            (
                MaterialKey::Cursor,
                CURSOR_ATLAS,
                [cursor.width, cursor.height],
            ),
        ] {
            let Some(material) = materials.get_mut(&key) else {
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
                    surface.rebind(image, &material.sampling);
                }
            }
        }
        let mut sheets = MenuSheets {
            font: font.clone(),
            dialogue: dialogue.clone(),
            library: library.clone(),
            spec: menu,
            materials,
            input_atlas,
        };
        ui_assets(world, |surfaces, assets| {
            sheets.install(
                images,
                Some(&self.sheets.spec),
                &self.server,
                surfaces,
                |image| assets.add(image),
            );
        });
        self.sheets = Arc::new(sheets);
    }

    pub(super) fn copy_language(&mut self, common: &Self) {
        self.sheets.clone_from(&common.sheets);
        self.screenshots.clone_from(&common.screenshots);
    }

    pub(super) fn warm_canvases(
        &self,
        resident: &super::resident::Resident,
        world: &mut World,
    ) -> Result<bool> {
        let mut unavailable = BTreeSet::new();
        {
            let images = world.resource::<Assets<Image>>();
            let server = world.resource::<AssetServer>();
            for (key, material) in self.materials() {
                match crate::field_view::image_ready(server, images, &material.image) {
                    // Optional pages validate their images when selected. Keep
                    // their declarations, but omit failed preload bindings.
                    Err(_) if matches!(key, Texture(_)) => {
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
                let Some(material) = self.sheets.materials.get(&texture) else {
                    continue;
                };
                let layer = material.canvas(band, plane, role, &mut world.commands());
                world
                    .commands()
                    .entity(layer.entity)
                    .insert(super::resident::Canvas);
                inventory
                    .menus
                    .insert((band as u8, plane, role, texture), layer);
            }
        }
        Ok(true)
    }

    fn canvas_bindings(&self) -> BTreeSet<DrawKey> {
        // Text uses the font; sprites and input prompts use their own atlases.
        // Window textures participate only in the roles declared by their recipe.
        let art = &self.sheets.spec;
        let mut roles = BTreeSet::from([
            (DrawRole::Text, FONT),
            (Content, ATLAS),
            (Content, InputIcons),
            (Background, FONT),
            (Frame(0), FONT),
            (DrawRole::Cursor, MaterialKey::Cursor),
            (Scroll, Texture(SCROLL_UP)),
            (Scroll, Texture(SCROLL_DOWN)),
        ]);
        if let Some((slot, _)) = art.font.as_ref() {
            roles.insert((MenuGlyph, Texture(*slot)));
        }
        for window in art.windows.values() {
            roles.extend(window.patterns.iter().map(|&i| (Background, Texture(i))));
            roles.extend(window.heading.map(|i| (Frame(0), Texture(i))));
            roles.extend(window.cursor.map(|i| (DrawRole::Cursor, Texture(i))));
            if let Some(slices) = window.slices {
                roles.extend(
                    slices
                        .into_iter()
                        .enumerate()
                        .skip(1)
                        .map(|(piece, i)| (Frame(piece as u8), Texture(i))),
                );
            }
        }
        let mut bindings = BTreeSet::new();
        for (role, texture) in roles {
            bindings.extend((0..8).map(|plane| (plane, role, texture)));
        }
        // Status crossfades two portraits; world maps appear below their menu text.
        for (planes, textures) in [
            ([1, 2], MenuArt::PORTRAIT_TEXTURES),
            ([0, 1], MenuArt::WORLD_MAP_TEXTURES),
        ] {
            for texture in textures {
                bindings.extend(planes.map(|plane| (plane, Content, Texture(texture))));
            }
        }
        bindings.retain(|(_, _, texture)| self.sheets.materials.contains_key(texture));
        bindings
    }

    pub(super) fn fresh(&self, experience: Arc<[u32]>) -> Self {
        Self::new(
            self.server.clone(),
            self.sheets.clone(),
            experience,
            self.resident.clone(),
        )
    }
    fn new(
        server: AssetServer,
        sheets: Arc<MenuSheets>,
        experience: Arc<[u32]>,
        resident: std::sync::Weak<std::sync::Mutex<super::resident::Inventory>>,
    ) -> Self {
        Self {
            server,
            sheets,
            experience,
            screenshots: Default::default(),
            pending_screenshots: false,
            resolution: Default::default(),
            draws: Default::default(),
            resident_motion: false,
            prompt_device: Default::default(),
            layers: Default::default(),
            band: DepthBand::Field,
            active_page: None,
            animation: Default::default(),
            resident,
        }
    }
    pub(super) fn resident(&self) -> Option<super::resident::Resident> {
        self.resident.upgrade().map(super::resident::Resident)
    }
    pub(super) fn experience(&self) -> Arc<[u32]> {
        self.experience.clone()
    }
    pub(super) fn prepared_inputs(&self) -> input_icons::Prepared {
        input_icons::Prepared {
            atlas: self.sheets.input_atlas.clone(),
            image: self.input_image().clone(),
        }
    }

    pub(super) fn choice_cursor(&self, window: u8) -> Option<(&Handle<Image>, [u32; 2])> {
        let index = self.sheets.spec.windows.get(&usize::from(window))?.cursor?;
        let material = self.sheets.materials.get(&Texture(index))?;
        Some((&material.image, material.size))
    }
    pub(super) fn cursor_style(&self, window: u8) -> &WindowArt {
        &self.sheets.spec.windows[&usize::from(window)]
    }

    pub(super) fn label(&self, key: &str) -> Result<&str> {
        menu_label(&self.sheets.spec.labels, key)
    }

    /// GameCube and earlier menu documents omit the world prompts.
    pub(super) fn world_label(&self, key: &str, fallback: &'static str) -> &str {
        self.sheets
            .spec
            .labels
            .get(key)
            .map_or(fallback, String::as_str)
    }

    fn map_material(&self, slot: usize) -> Result<&MenuMaterial> {
        self.sheets
            .materials
            .get(&Texture(slot))
            .context("missing world map material")
    }

    pub(super) fn world_map_art(&self, world: usize) -> Result<(&Handle<Surface>, [u32; 2])> {
        let map = self.map_material(WORLD_MAPS + world)?;
        Ok((&map.material, map.size))
    }

    pub(super) fn world_hud_art(&self) -> Result<WorldHudArt<'_>> {
        let atlas = self
            .sheets
            .materials
            .get(&ATLAS)
            .context("missing world HUD atlas")?;
        let sprites = self.sheets.spec.sprites.group(Sprite::WorldHud)?;
        Ok((
            &atlas.material,
            atlas.size,
            sprites
                .try_into()
                .context("world HUD artwork is incomplete")?,
        ))
    }

    pub(super) fn prepare_world_maps(&self) -> Result<Vec<Handle<Image>>> {
        let mut images = Vec::new();
        for slot in MenuArt::WORLD_MAP_TEXTURES.chain([MenuArt::ATLAS_TEXTURE]) {
            let map = self.map_material(slot)?;
            images.extend([map.image.clone(), map.sampling.clone()]);
        }
        Ok(images)
    }

    pub fn action_label(&self, action: resonance_game::field::FieldAction) -> Result<&str> {
        use resonance_game::field::FieldAction;
        self.label(match action {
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
        })
    }

    pub(super) fn load(
        read: impl Fn(&str) -> Result<Vec<u8>>,
        library: &Library,
        experience: Arc<[u32]>,
        diagnostics: &Diagnostics,
        MenuAssets {
            server,
            materials,
            font: (material, font),
            dialogue,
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
        let images = prepare_menu_art(&mut spec, library, diagnostics, formats, None, &read)?;
        let input_atlas = inputs.atlas;
        let input = MenuMaterial::install(
            materials,
            Surface::plain(inputs.image),
            input_atlas.size,
            None,
        );
        let cursor = &dialogue.cursor;
        let surface = Surface {
            sampling: server.add(menu_sampler([true; 2])),
            ..Surface::plain(menu_image(server, cursor.path.clone(), true))
        };
        let cursor = MenuMaterial::install(materials, surface, [cursor.width, cursor.height], None);
        let surface = materials
            .get(material)
            .context("missing menu font material")?;
        let text = MenuMaterial::bind(surface, [font.width, font.height], material.clone());
        let mut sheets = MenuSheets {
            font: font.clone(),
            dialogue: dialogue.clone(),
            library: library.clone(),
            spec,
            materials: BTreeMap::from([
                (InputIcons, input),
                (MaterialKey::Cursor, cursor),
                (FONT, text),
            ]),
            input_atlas,
        };
        sheets.install(images, None, server, materials, |image| server.add(image));
        let menu = Self::new(
            server.clone(),
            Arc::new(sheets),
            experience,
            resident.downgrade(),
        );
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

    fn materials(&self) -> impl Iterator<Item = (MaterialKey, &MenuMaterial)> {
        self.sheets
            .materials
            .iter()
            .map(|(&key, m)| (key, m))
            .chain(
                self.screenshots
                    .iter()
                    .map(|(&row, (_, m))| (Screenshot(row), m)),
            )
    }

    fn material(&self, key: MaterialKey) -> Option<&MenuMaterial> {
        self.sheets.material(key, &self.screenshots)
    }

    pub(crate) fn drawn_images(&self) -> impl Iterator<Item = &Handle<Image>> {
        self.layers
            .iter()
            .filter(|(_, layer)| layer.visible)
            .filter_map(|(&(_, _, material), _)| self.material(material))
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
    pub(crate) fn drawn_images_ready(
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
    pub(crate) fn menu_settled(&self, menu: &Menu, _tick: u32) -> bool {
        let page = ActivePage::for_menu(menu);
        self.active_page == Some(page)
            && !menu.visible_slots_pending()
            && !self.pending_screenshots
            && self.draws.ready().unwrap_or(false)
            && (matches!(page, ActivePage::Script(_)) || menu.settled())
    }

    pub(super) fn prepare_windows(&mut self, resolution: Resolution) {
        self.resolution = resolution;
        self.band = DepthBand::Battle;
    }
    pub(super) fn input_atlas(&self) -> &Atlas {
        &self.sheets.input_atlas
    }
    pub(super) fn prompt_device(&self) -> PromptDevice {
        self.prompt_device
    }
    pub(crate) fn set_prompt_device(&mut self, device: PromptDevice) -> bool {
        let changed = self.prompt_device != device;
        self.prompt_device = device;
        changed
    }
    pub(super) fn input_material(&self) -> Handle<Surface> {
        self.sheets.materials[&InputIcons].material.clone()
    }
    pub(super) fn input_image(&self) -> &Handle<Image> {
        &self.sheets.materials[&InputIcons].image
    }
    #[cfg(test)]
    pub(crate) fn images(&self) -> impl Iterator<Item = &Handle<Image>> {
        self.materials()
            .flat_map(|(_, material)| [&material.image, &material.sampling])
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
        self.retain_canvases(None, commands);
    }

    // Dynamic canvases retain their texture. Screenshots expire on leaving
    // the browser, scripts on replacement by another display list.
    fn retain_canvases(&mut self, display: Option<&DrawBatches>, commands: &mut Commands) {
        self.layers.retain(|key, layer| {
            if display
                .and_then(|b| b.get(key))
                .is_some_and(|b| !b.is_empty())
            {
                return true;
            }
            if matches!(key.2, Screenshot(_))
                || display.is_some() && matches!(key.1, DrawRole::Script(_))
            {
                commands.entity(layer.entity).try_despawn();
                return false;
            }
            layer.show(false, commands);
            #[cfg(test)]
            if display.is_none() {
                layer.uploaded = None;
            }
            true
        });
    }

    fn begin_drawing<'a>(
        &'a self,
        preferences: Option<&'a CustomizeSettings>,
        tick: u32,
    ) -> Result<Drawing<'a>> {
        self.sheets
            .spec
            .windows
            .get(&preferences.map_or(1, |settings| usize::from(settings.window)))
            .context("missing selected menu window")?;
        let [left, top, right, bottom] = self.resolution.ui_rect();
        let y_scale = SCENE_HEIGHT as f32 / HEIGHT as f32;
        Ok(Drawing {
            viewer: None,
            library: &self.sheets.library,
            screen: [left, top * y_scale, right, bottom * y_scale],
            spec: &self.sheets.spec,
            font: &self.sheets.font,
            selection: &self.sheets.dialogue.selection,
            cursor_texture: &self.sheets.dialogue.cursor,
            trail: self.animation.trail,
            interpolating: false,
            preferences,
            input_atlas: &self.sheets.input_atlas,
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
        let Some(resident) = self.resident() else {
            return false;
        };
        let inventory = resident.0.lock().unwrap();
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
        self.screenshots.retain(|row, _| rows.contains(row));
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
                .is_some_and(|(old, _)| Arc::ptr_eq(old, source))
            {
                continue;
            }
            let bytes = source.clone();
            let image = self.server.add_async(async move {
                Ok::<_, std::convert::Infallible>(thumbnail::decode(&bytes).unwrap_or_else(
                    |error| {
                        warn!(
                            "Ignoring damaged screenshot for save {}: {error:#}",
                            row + 1
                        );
                        Image::transparent()
                    },
                ))
            });
            let surface = Surface::plain(image);
            let material = self.server.add(surface.clone());
            self.screenshots.insert(
                row,
                (
                    source.clone(),
                    MenuMaterial::bind(&surface, thumbnail::SIZE, material),
                ),
            );
        }
        // Pending images must not hold up the menu's input fence. Replays
        // still wait for every requested image to reach the display list.
        if !self.screenshots.is_empty() {
            batches.retain(|&(_, _, key), batch| {
                if let Screenshot(row) = key
                    && !batch.is_empty()
                    && !self.server.is_loaded(self.screenshots[&row].1.image.id())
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
        self.retain_canvases(Some(&batches), commands);
        let resident = self.resident();
        for ((plane, role, texture), batch) in
            batches.into_iter().filter(|(_, batch)| !batch.is_empty())
        {
            if let Texture(index) = texture {
                self.sheets.spec.texture(index)?;
            }
            let prepared = self
                .sheets
                .material(texture, &self.screenshots)
                .context("missing selected menu material")?;
            let key = (plane, role, texture);
            let layer = self.layers.entry(key).or_insert_with(|| {
                resident
                    .as_ref()
                    .and_then(|r| r.menu_canvas(self.band as u8, key))
                    .unwrap_or_else(|| prepared.canvas(self.band, plane, role, commands))
            });
            // A language-specific icon slot can disappear and later return
            // while this canvas remains available.
            layer.bind(&prepared.material, commands);
            layer.publish_ref(&batch, prepared.size, commands);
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

    pub(crate) fn render_battle_scan_panel(
        &mut self,
        [x, y, width, height]: [f32; 4],
        preferences: &CustomizeSettings,
        commands: &mut Commands,
    ) -> Result<()> {
        let mut draw = self.begin_drawing(Some(preferences), 0)?;
        let [r, g, b, _] = preferences.colors.choice;
        let color = [r / 2, g / 2, b / 2, 160];
        // Battle text uses 480 rows; the shared window renderer uses 448.
        let y = y * SCENE_HEIGHT as f32 / HEIGHT as f32;
        draw.frame(
            [x, y, width, height],
            WindowStyle::Rgba(color),
            false,
            false,
        )?;
        self.submit_drawing(draw.batches, commands)
    }

    pub(crate) fn render_battle_results_panel(
        &mut self,
        panels: impl Iterator<Item = [f32; 4]>,
        preferences: &CustomizeSettings,
        commands: &mut Commands,
    ) -> Result<()> {
        let mut draw = self.begin_drawing(Some(preferences), 0)?;
        for panel in panels {
            draw.frame(panel, WindowStyle::Popup, false, false)?;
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

    pub(super) fn render_battle_page_with_script(
        &mut self,
        page: BattlePage<'_>,
        future: Option<(BattlePage<'_>, f32)>,
        preferences: &CustomizeSettings,
        tick: u32,
        scripts: BattleScripts<'_>,
        commands: &mut Commands,
    ) -> Result<()> {
        if scripts.command.is_some_and(|frame| !frame.themed()) {
            return self.render_commands(scripts.command, Some(preferences), tick, commands);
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
        let (forward, backward) = future.map_or((None, None), |(_, alpha)| {
            interpolation(scripts.editor, scripts.next_editor, alpha)
        });
        let sample = |page, editor: Option<&ScriptFrame>, tick, trail, prediction| -> Result<_> {
            let mut draw = self.begin_drawing(Some(preferences), tick)?;
            draw.viewer = scripts.viewer;
            draw.trail = trail;
            draw.interpolating = interpolating;
            draw.prediction = prediction;
            if let Some(frame) = editor.filter(|f| f.paint.is_some()) {
                Canvas::new(&mut draw, frame, Owner::Battle(page)).run()?;
            }
            draw.battle_overlays(editor, scripts.command)?;
            Ok((draw.batches, draw.trail))
        };
        let (mut batches, trail) =
            sample(page, scripts.editor, tick, self.animation.trail, forward)?;
        let next_tick = tick.wrapping_add(1);
        if let Some((next, alpha)) = future
            && let Ok((next, _)) = sample(next, scripts.next_editor, next_tick, trail, backward)
        {
            interpolate_batches(&mut batches, &next, alpha);
        }
        self.animation.trail = trail;
        self.submit_drawing(batches, commands)
    }

    fn sample(
        &self,
        source: Source<'_>,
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
        let owner = menu.map(Owner::Menu).or_else(|| {
            let (field, party) = field.zip(party)?;
            field
                .shop
                .as_ref()
                .map(|shop| Owner::Shop(shop, party))
                .or_else(|| Some(Owner::Crafting(field.crafting.as_ref()?, party)))
                .or_else(|| Some(Owner::Casino(field.casino.as_ref()?, party)))
        });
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
        let page = match owner.map(Owner::page) {
            Some(ActivePage::Menu(_)) if system => Some(ActivePage::Menu(Page::System)),
            None => notice.or(ship_notice).map(|_| ActivePage::WorldNotice),
            page => page,
        };
        if page.is_none() {
            return Ok((None, DrawBatches::new(), animation.trail));
        }
        let preferences = menu.and_then(Menu::preferences).or_else(|| {
            party
                .filter(|_| world.is_some() || menu.is_none())
                .map(|p| &p.settings.preferences)
        });
        let mut draw = self.begin_drawing(preferences, frame.tick)?;
        draw.viewer = frame.viewer;
        draw.trail = (page == frame.previous_page)
            .then_some(animation.trail)
            .unwrap_or_default();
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
            draw.stats = Stats::new(Stats::scaling_unlocked(flags), &party.battles.kills);
        }

        if let Some((frame, owner)) = script.zip(owner) {
            let mut canvas = Canvas::new(&mut draw, frame, owner);
            canvas.system = system;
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
            let area = [left - 12., top - 12., width + 24., height + 24.];
            draw.frame(area, WindowStyle::Popup, false, false)?;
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
        mut frame: MenuFrame<'_>,
        prediction: &mut Prediction,
    ) -> Result<Option<PageDrawing>> {
        let Some(next) = prediction.endpoint().and_then(|e| source.at_endpoint(e)) else {
            return Ok(None);
        };
        frame.interpolating = true;
        let (forward, backward) = interpolation(source.script(), next.script(), prediction.alpha);
        let current = MenuFrame {
            prediction: forward,
            ..frame
        };
        let (page, mut batches, trail) = self.sample(source, current, &self.animation)?;
        frame.previous_page = page;
        frame.tick = frame.tick.wrapping_add(1);
        frame.closing_system = source.menu().is_some_and(|m| m.page() == Page::System);
        let future = MenuFrame {
            prediction: backward,
            ..frame
        };
        let next = prediction.scratch_scene(|endpoint, alpha| {
            let next = source.at_endpoint(endpoint).expect("same menu endpoint");
            let mut animation = self.animation.clone();
            animation.trail = trail;
            animation.advance(next, &self.sheets.spec.labels);
            self.sample(next, future, &animation)
                .map(|(next_page, batches, _)| (next_page == page).then_some((batches, alpha)))
        });
        let Some(next) = next else { return Ok(None) };
        if let Some((next, alpha)) = next? {
            interpolate_batches(&mut batches, &next, alpha);
        }
        Ok(Some((page, batches, trail)))
    }

    pub(super) fn render_scene(
        &mut self,
        source: Source<'_>,
        presentation_tick: u32,
        resolution: Resolution,
        viewer: Option<&crate::menu_scene::Viewer>,
        prediction: Option<&mut Prediction>,
        commands: &mut Commands,
    ) -> Result<()> {
        self.resolution = resolution;
        self.animation.advance(source, &self.sheets.spec.labels);
        let frame = MenuFrame {
            viewer,
            previous_page: self.active_page,
            tick: presentation_tick,
            ..Default::default()
        };
        let predicted = prediction.and_then(|p| match self.sample_prediction(source, frame, p) {
            Ok(drawing) => drawing,
            Err(error) => {
                p.report_error(&error);
                None
            }
        });
        let result = predicted
            .map_or_else(|| self.sample(source, frame, &self.animation), Ok)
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

type DrawKey = (usize, DrawRole, MaterialKey);
type DrawBatches = BTreeMap<DrawKey, Batch>;
type PageDrawing = (Option<ActivePage>, DrawBatches, Trail);

struct Drawing<'a> {
    viewer: Option<&'a crate::menu_scene::Viewer>,
    library: &'a Library,
    screen: [f32; 4],
    spec: &'a MenuArt,
    font: &'a BitmapFont,
    selection: &'a resonance_content::font::SelectionArt,
    cursor_texture: &'a resonance_content::font::UiTexture,
    trail: Trail,
    interpolating: bool,
    preferences: Option<&'a CustomizeSettings>,
    input_atlas: &'a Atlas,
    prompt_device: PromptDevice,
    experience: &'a [u32],
    tick: u32,
    stats: Stats<'a>,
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

    fn vertex_counts(&self) -> BTreeMap<DrawKey, usize> {
        self.batches
            .iter()
            .map(|(&key, batch)| (key, batch.positions.len()))
            .collect()
    }
    fn window(&self) -> &'a WindowArt {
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
        let (key, w, h) = match self.window().cursor {
            Some(index) => {
                let image = &self.spec.textures[&index];
                (Texture(index), image.width, image.height)
            }
            None => (
                MaterialKey::Cursor,
                self.cursor_texture.width,
                self.cursor_texture.height,
            ),
        };
        (key, [w as f32, h as f32])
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
            let anchor = position.map(|v| v as i32);
            for ([x, y], alpha) in self.trail.slots(self.tick, anchor, strength) {
                if self.interpolating || alpha != 0. {
                    self.cursor_image([x as f32, y as f32], Cursor::Trail(alpha));
                }
            }
        }
        self.cursor(position, alpha);
    }
    fn cursor(&mut self, at: [f32; 2], alpha: u8) {
        self.cursor_image(at, Cursor::Hand(alpha));
    }
    fn cursor_image(&mut self, at: [f32; 2], cursor: Cursor) {
        let (layer, size) = self.cursor_texture();
        cursor.draw(at, size, |rect, uv, color| {
            self.quad_role(DrawRole::Cursor, layer, rect, uv, color)
        });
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
        self.slanted(role, texture, rect, uv, [color; 4], 0.);
    }
    fn frame(
        &mut self,
        rect @ [x, y, w, h]: [f32; 4],
        style: WindowStyle,
        ornament: bool,
        decorated_left: bool,
    ) -> Result<()> {
        let color = match style {
            WindowStyle::Normal => self.menu_color(),
            WindowStyle::Popup => self.popup_color(),
            WindowStyle::Dim => {
                let [r, g, b, a] = self.menu_color();
                [r / 2, g / 2, b / 2, a]
            }
            WindowStyle::Rgba(color) => color,
            WindowStyle::Backing(alpha) => {
                let [r, g, b, _] = self.menu_color();
                self.quad_role(
                    Background,
                    FONT,
                    bounds(rect),
                    [0.5; 4],
                    rgba([r, g, b, alpha]),
                );
                return Ok(());
            }
        };
        let window = self.window();
        let outset = f32::from(window.outset);
        let pattern = *window
            .patterns
            .get(self.preferences.map_or(5, |s| usize::from(s.background)))
            .context("invalid selected background")?;
        self.spec.texture(pattern)?;
        let pattern = Texture(pattern);
        let Some(slices) = window.slices else {
            let rect = [x - outset, y - outset, x + w + outset, y + h + outset];
            let shades = [4u16, 3, 2, 3].map(|level| {
                let mut tint = color;
                for c in &mut tint[..3] {
                    *c = (u16::from(*c) * level).div_ceil(4) as u8;
                }
                rgba(tint)
            });
            let uv = [0., 0., w + outset * 2., h + outset * 2.];
            self.slanted(Background, pattern, rect, uv, shades, 0.);
            let [left, top, right, bottom] = rect;
            for (rect, shade) in [
                ([left, top, right, y], 128),
                ([left, top, x, bottom], 128),
                ([x + w, top, right, bottom], 16),
                ([left, y + h, right, bottom], 16),
            ] {
                let color = rgba([shade, shade, shade, color[3] >> 1]);
                self.quad_role(Frame(0), FONT, rect, [0.5; 4], color);
            }
            return Ok(());
        };
        self.quad_role(
            Background,
            pattern,
            bounds(rect),
            [0., 0., w, h],
            rgba(color),
        );
        // Decorated windows have their own left corners and strip extents.
        const JOIN: f32 = 16.;
        let [fx, fy] = window.flourish_outset.map(f32::from);
        let [dx, dy] = window.right_flourish_inset.map(f32::from);
        let joins = if decorated_left {
            window.left_joins.map(f32::from)
        } else {
            [JOIN; 2]
        };
        let [strip_top, strip_bottom] = window.left_strip.map(f32::from);
        let strip = (y + strip_top, y + h - strip_bottom);
        let foot = if ornament { 9 } else { 8 };
        let pieces = if decorated_left {
            [1, 2, 4, 6, foot, 10, 11, 3]
        } else {
            [1, 2, 3, 4, 5, 6, 7, foot]
        };
        for part in pieces {
            if part == 3 && decorated_left && strip.1 <= strip.0 {
                continue;
            }
            let texture = slices[part];
            let image = self.spec.texture(texture)?;
            let (tw, th) = (image.width as f32, image.height as f32);
            let (left, top) = (x - outset, y - outset);
            let (right, bottom) = (x + w + outset - tw, y + h + outset - th);
            let corner = |u, v| ([u, v, u + tw, v + th], [0., 0., tw, th]);
            let (rect, uv) = match part {
                1 | 2 => {
                    let join = joins[part - 1];
                    let v = if part == 1 { top } else { bottom };
                    (
                        [x + join, v, x + w - JOIN, v + th],
                        [0., 0., w - join - JOIN, th],
                    )
                }
                3 if decorated_left => (
                    [left, strip.0, left + tw, strip.1],
                    [0., 0., tw, strip.1 - strip.0],
                ),
                3 | 4 => {
                    let u = if part == 3 { left } else { right };
                    ([u, y + JOIN, u + tw, y + h - JOIN], [0., 0., tw, h])
                }
                5 => corner(left, top),
                6 => corner(right, top),
                7 => corner(left, bottom),
                8 => corner(right, bottom),
                9 => corner(x + w - dx, y + h - dy),
                10 => corner(x - fx, y - fy),
                11 => corner(x - f32::from(window.foot_outset), bottom),
                _ => unreachable!(),
            };
            self.quad_role(Frame(part as u8), Texture(texture), rect, uv, [1.; 4]);
        }
        Ok(())
    }
    fn physical_icon(&mut self, input: &PhysicalInput, [x, y]: [f32; 2], size: f32) -> Result<()> {
        let rect = bounds([x, y, size, size]);
        self.icon(
            input_icons::PromptQuad::key(self.input_atlas, input, rect, false),
            size,
        )
    }
    fn icon(&mut self, prompt: input_icons::PromptQuad, size: f32) -> Result<()> {
        let uv = glyph_uv(prompt.uv);
        self.quad_role(Content, InputIcons, prompt.rect, uv, [1.; 4]);
        if let Some((label, position, size)) = prompt.caption(size) {
            let color = if prompt.pressed { 0 } else { WHITE };
            self.plane += 1;
            self.text_size(label, position, size, color)?;
            self.plane -= 1;
        }
        Ok(())
    }
    fn binding_icons(
        &mut self,
        inputs: Vec<&PhysicalInput>,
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
        for prompt in input_icons::controller_quads(
            self.input_atlas,
            self.preferences.map_or(&DEFAULT_UI.keymap, |p| &p.keymap),
            id,
            [x, y, x + 24., y + 24.],
            self.tick % 40 < 20,
            self.prompt_device,
        )? {
            let size = prompt.rect[2] - prompt.rect[0];
            self.icon(prompt, size)?;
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
        self.quad_role(Content, ATLAS, rect, glyph_uv(sprite), color);
    }
    fn sprite_color(&mut self, rect: [u32; 4], [x, y]: [f32; 2], color: [f32; 4]) {
        self.sprite_rect(rect, [x, y, x + rect[2] as f32, y + rect[3] as f32], color);
    }
    fn doll_portrait(&mut self, key: &ItemKey, rect: [f32; 4]) -> bool {
        // A save preview can refer to a mod that is no longer installed.
        let Some(&(sprite, texture)) = self.spec.sprites.doll_portraits.get(key) else {
            return false;
        };
        let uv = glyph_uv(sprite);
        self.quad_role(PortraitBadge, Texture(texture), rect, uv, [1.; 4]);
        true
    }
    fn portrait(
        &mut self,
        status: &resonance_events::party::Member,
        [x, y]: [f32; 2],
    ) -> Result<()> {
        let ailments = &status.ailments;
        let knockout = status.knocked_out();
        let petrified = ailments.petrified && !knockout;
        let poisoned = ailments.poison.has_mild() || ailments.poison.has_severe();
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
        let spec = self.spec;
        let icon = |i| spec.sprite(Sprite::ConditionIcons, i);
        if ailments.curse {
            self.sprite(icon(12)?, [x, y]);
            self.sprite_color(icon(13)?, [x, y], white(blink_opacity(self.tick, 40, 15)));
            return Ok(());
        }
        let (frame, offset) = if ailments.paralysis {
            let frame = if self.tick % 40 < 20 { 8 } else { 10 };
            self.sprite(icon(frame)?, [x, y]);
            (frame + 1, 40.)
        } else if poisoned {
            let frame_ticks = if ailments.poison.has_severe() { 4 } else { 8 };
            ((self.tick / frame_ticks % 4) as usize, 48.)
        } else {
            return Ok(());
        };
        let icon = icon(frame)?;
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
        let colors = colors.map(|color| self.alpha(color));
        let rect = overlay_rect(from_fn(|i| rect[i] + self.offset[i % 2]));
        self.batch_role(role, texture)
            .gradient(rect, uv, colors, inset);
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
        let sprites = &self.spec.sprites;
        let (role, texture, uv, colors) = match brush {
            Brush::Solid(color) => (DrawRole::Text, FONT, [0.5; 4], [color; 4]),
            Brush::Overlay(color) => (Background, FONT, [0.5; 4], [color; 4]),
            Brush::Gradient(colors) => (DrawRole::Text, FONT, [0.5; 4], colors),
            Brush::Shade(reversed) => {
                let mut shade = self.preferences.map_or(self.spec.shade, |s| {
                    [s.colors.shade_top, s.colors.shade_bottom]
                });
                if reversed {
                    shade.reverse();
                }
                let [top, bottom] = shade.map(rgba);
                (Background, FONT, [0.5; 4], [top, top, bottom, bottom])
            }
            Brush::Bar(index, alpha) => {
                let mut colors = *sprites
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
                let [mut top, mut bottom] = *sprites
                    .number_colors
                    .get(index)
                    .context("missing menu number colors")?;
                top[3] = ((u16::from(top[3]) * 255) >> 8) as u8;
                bottom[3] = top[3];
                (Content, ATLAS, uv, [top, top, bottom, bottom].map(rgba))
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
                (Scroll, Texture(slot), [0., 0., w, h], [white(alpha); 4])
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
        let palette = &self.spec.palette;
        let color = rgba(*palette.get(color).context("unknown menu text color")?);
        let font = self.font;
        bitmap_text::layout(font, text, position, size, Spacing::Menu, |c, rect| {
            if let Some((slot, atlas)) = &self.spec.font
                && atlas.covers(c)
            {
                let uv = glyph_uv(atlas.glyphs[&c].rect);
                self.quad_role(MenuGlyph, Texture(*slot), rect, uv, color);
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
