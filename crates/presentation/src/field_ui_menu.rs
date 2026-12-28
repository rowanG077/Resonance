//! Prepared bitmap menu layers. Coordinates use the authored 640×448 canvas.
use super::bitmap_text::{LINE_SPACING, Spacing};
use super::*;
use GaugeLayout::{Compact, Full, Stacked, Unlabelled};
use bevy::camera::visibility::RenderLayers;
use resonance_content::{
    HEIGHT, SCENE_HEIGHT,
    menu::{MenuArt, MenuTexture, Sprite},
    menu_data::{MenuSpan, MenuText},
};
use resonance_game::menu::{
    ConfirmationKind, MAIN_COLUMNS, MAIN_ENTRIES, Menu, Mode, Page, PopupContent, SLOTS_PER_BANK,
    Slot, SlotFocus, VISIBLE_SLOTS, cooking::Focus as CookingFocus,
    customize::Focus as CustomizeFocus, equipment::Focus as EquipmentFocus,
    ex_skills::Focus as ExFocus, items::Focus as ItemFocus, strategy::Focus as StrategyFocus,
    techniques::Focus as TechFocus, world_map::Focus as WorldMapFocus,
};
#[path = "field_ui_menu/casino.rs"]
mod casino;
#[path = "field_ui_menu/collection.rs"]
mod collection;
#[path = "field_ui_menu/cooking.rs"]
mod cooking;
#[path = "field_ui_menu/crafting.rs"]
mod crafting;
#[path = "field_ui_menu/customize.rs"]
mod customize;
#[path = "field_ui_menu/equipment.rs"]
mod equipment;
#[path = "field_ui_menu/ex_skills.rs"]
mod ex_skills;
#[path = "field_ui_menu/figurines.rs"]
mod figurines;
#[path = "field_ui_menu/grade_shop.rs"]
mod grade_shop;
#[path = "field_ui_menu/items.rs"]
mod items;
#[path = "field_ui_menu/manual.rs"]
mod manual;
#[path = "field_ui_menu/monsters.rs"]
mod monsters;
#[path = "field_ui_menu/rename.rs"]
mod rename;
#[path = "field_ui_menu/scroll.rs"]
mod scroll;
use scroll::{ListScroll, ScrollMotion};
#[path = "field_ui_menu/shop.rs"]
mod shop;
#[path = "field_ui_menu/status.rs"]
mod status;
#[path = "field_ui_menu/strategy.rs"]
mod strategy;
#[path = "field_ui_menu/synopsis.rs"]
mod synopsis;
#[path = "field_ui_menu/techniques.rs"]
mod techniques;
#[cfg(test)]
#[path = "field_ui_menu/test_support.rs"]
mod test_support;
#[cfg(test)]
#[path = "field_ui_menu/tests.rs"]
mod tests;
#[path = "field_ui_menu/unison.rs"]
mod unison;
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
    Content,
    Cursor,
}
impl DrawRole {
    fn depth(self) -> f32 {
        match self {
            Self::Background => 0.,
            Self::Frame(piece) => 1. + f32::from(piece),
            Self::Scroll => 16.,
            Self::Text => 18.,
            Self::Content => 19.,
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
const DISABLED: usize = 7;
const TICKS_PER_MINUTE: u64 = 60 * 60;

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

    fn at_endpoint(self, endpoint: &'a crate::field_view::prediction::Endpoint) -> Option<Self> {
        match self {
            Self::Field(_) => endpoint.field().map(Self::Field),
            Self::World(_, message) => endpoint.world().map(|w| Self::World(&w.session, message)),
            Self::Title(_) => endpoint.menu().map(|m| Self::Title(Some(m))),
        }
    }
}

fn menu_label<'a>(labels: &'a BTreeMap<String, String>, key: &str) -> Result<&'a str> {
    labels
        .get(key)
        .map(String::as_str)
        .with_context(|| format!("menu label {key:?} was not prepared"))
}

/// Lloyd and doll wearers can use both attack stats. Show both sides of a doll preview.
fn show_thrust(
    lloyd: bool,
    member: &resonance_events::party::Member,
    preview_slot: Option<usize>,
) -> bool {
    lloyd
        || member.narikiri_doll.is_some()
        || preview_slot == Some(resonance_content::session::NARIKIRI_SLOT)
}

/// Once the retained content has faded out, the current content follows its page.
fn crossfade_opacity(blend: u8, page: u8) -> u8 {
    if blend == 255 { page } else { blend }
}

fn blink_opacity(tick: u32, period: u32, duration: u32) -> f32 {
    let phase = tick % period;
    let mut fade = if phase < duration {
        phase * 512 / duration
    } else {
        0
    };
    if fade >= 256 {
        fade = 511 - fade;
    }
    (255 - fade) as f32 / 255.
}

#[derive(PartialEq, Eq)]
enum GaugeLayout {
    Unlabelled,
    Compact,
    Full,
    Stacked,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ActivePage {
    Menu(Page),
    Shop,
    Crafting,
    Casino,
    WorldNotice,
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

#[derive(Clone)]
pub(super) enum BattlePage<'a> {
    Items(
        &'a resonance_game::battle::command::ListFrame,
        &'a resonance_content::menu_data::MenuData,
    ),
    Strategy(resonance_game::menu::strategy::Page<'a>),
    Tech(resonance_game::menu::techniques::Page<'a>),
    Equipment(resonance_game::menu::equipment::Page<'a>),
    Unison(resonance_game::menu::unison::Page<'a>),
}

impl BattlePage<'_> {
    fn viewport(&self) -> (Page, (usize, i8)) {
        match self {
            Self::Items(list, _) => (Page::Items, (list.first, list.scroll)),
            Self::Strategy(p) => (Page::Strategy, (p.state.first, p.state.scroll)),
            Self::Equipment(p) => (Page::Equip, (p.state.first, p.state.scroll)),
            Self::Tech(_) => (Page::Tech, (0, 0)),
            Self::Unison(_) => (Page::Unison, (0, 0)),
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

#[derive(Clone, Copy)]
struct MenuFrame {
    previous_page: Option<ActivePage>,
    interpolating: bool,
    tick: u32,
    scroll: ScrollMotion,
    // The last System tick closes its panel as the shared main page starts sliding.
    closing_system: Option<usize>,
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
impl MenuArtwork {
    pub(super) fn changed_images(
        &self,
        menu: &MenuArt,
        localized: impl Fn(&str) -> bool,
    ) -> Vec<usize> {
        menu.textures
            .iter()
            .filter_map(|(&index, texture)| {
                let old = self.spec.textures.get(&index);
                let material = self.materials.get(&MaterialKey::Texture(index));
                // The language switch already refreshes path-bound images. An
                // image decoded on a previous switch has no AssetServer path.
                (old.is_none_or(|old| old.path != texture.path)
                    || material
                        .is_none_or(|m| m.image.path().is_none() && localized(&texture.path)))
                .then_some(index)
            })
            .collect()
    }

    pub(super) fn change_language(
        &mut self,
        world: &mut World,
        library: &resonance_content::library::Library,
        menu: MenuArt,
        mut images: BTreeMap<usize, Image>,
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
        for (&index, texture) in &menu.textures {
            let key = MaterialKey::Texture(index);
            let prior = self.materials.get_mut(&key);
            let previous = self.spec.textures.get(&index);
            let repeat = menu_repeat(&menu, index, texture.repeat);
            let same_sampler =
                previous.is_some_and(|old| menu_repeat(&self.spec, index, old.repeat) == repeat);
            let replacement = images.remove(&index);
            if replacement.is_none()
                && same_sampler
                && previous.is_some_and(|old| old.opaque == texture.opaque)
                && let Some(material) = prior
            {
                material.size = [texture.width, texture.height];
                continue;
            }
            let mut assets = world.resource_mut::<Assets<Image>>();
            let image = replacement
                .map(|image| assets.add(image))
                .unwrap_or_else(|| prior.as_ref().expect("new image prepared").image.clone());
            let sampling = prior.as_ref().filter(|_| same_sampler).map_or_else(
                || assets.add(menu_sampler(repeat)),
                |old| old.sampling.clone(),
            );
            let material = MenuMaterial::texture(
                &mut world.resource_mut::<Assets<Surface>>(),
                texture,
                image,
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
        if let Some(common) = &resident.0.lock().unwrap().menu {
            return Ok(common.fresh(experience));
        }
        let mut spec = MenuArt::selected(read("ui/menu.jsonc")?, library, diagnostics)?;
        spec.prepare_resources(&read, library)?;
        spec.validate_structure()?;
        let mut samplers = BTreeMap::new();
        let mut sampler = |repeat| {
            samplers
                .entry(repeat)
                .or_insert_with(|| server.add(menu_sampler(repeat)))
                .clone()
        };
        let mut prepared = BTreeMap::new();
        for (&index, texture) in &spec.textures {
            let image = menu_image(server, texture.path.clone(), texture.repeat);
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
        {
            return true;
        }
        (self.active_page.is_none() || self.can_animate())
            && self.active_page
                == session
                    .menu
                    .as_ref()
                    .map(|menu| ActivePage::Menu(menu.page))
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
        if self.active_page != Some(ActivePage::Menu(menu.page))
            || !self.draws.ready().unwrap_or(false)
            || menu.busy
            || menu.main_animating()
        {
            return false;
        }
        match menu.page {
            Page::Items => {
                !menu.inventory.page_closing
                    && menu.inventory.page_fade == 0
                    && menu.inventory.scroll == 0
                    && !menu.inventory.target_closing
                    && (!matches!(
                        menu.inventory.focus,
                        resonance_game::menu::items::Focus::Target
                            | resonance_game::menu::items::Focus::Transform(_)
                    ) || menu.inventory.target_opacity == 255)
            }
            Page::Equip => {
                !menu.equipment.transition.animating()
                    && menu.equipment.scroll == 0
                    && menu.equipment.description_opacity == 255
            }
            Page::Strategy => {
                let state = &menu.strategy;
                !state.transition.animating()
                    && state.scroll == 0
                    && !state.preset_closing
                    && state.preset_opacity == if state.focus.preset() { 255 } else { 0 }
                    && state.rename_opacity
                        == if state.focus == StrategyFocus::Rename {
                            255
                        } else {
                            0
                        }
                    && (menu.strategy_page().description().is_none()
                        || state.description_opacity == 255)
            }
            Page::Status | Page::Titles => {
                !menu.status.animating() && menu.status.portrait_fade == 0
            }
            Page::Cooking => {
                let state = &menu.cooking;
                !state.transition.animating()
                    && state.scroll == 0
                    && state.description_fade == 0
                    && state
                        .popup
                        .as_ref()
                        .is_none_or(|popup| popup.active && popup.opacity == 255)
            }
            Page::Customize => {
                !menu.customize.transition.animating()
                    && menu.customize.scroll == 0
                    && menu.customize.color_scroll == 0
            }
            Page::Slots(_) => menu.popup.as_ref().is_none_or(|popup| popup.opacity == 255),
            _ => menu.foreground_fade() == 0,
        }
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
            if page.is_none() {
                self.animation.trail = Default::default();
            }
            self.resident_motion = page.is_some() && self.can_animate();
            *self.draws.0.lock().unwrap() = Default::default();
            self.active_page = page;
        }
    }

    pub(crate) fn close_page(&mut self) {
        self.set_page(None);
    }

    pub(crate) fn clear_page(&mut self, commands: &mut Commands) {
        self.close_page();
        for layer in self.layers.values_mut() {
            layer.show(false, commands);
            layer.uploaded = None;
        }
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
            scroll: Default::default(),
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

    fn submit_drawing(&mut self, batches: DrawBatches, commands: &mut Commands) -> Result<()> {
        for (key, layer) in &mut self.layers {
            if batches
                .get(key)
                .is_none_or(|batch| batch.indices.is_empty())
            {
                layer.show(false, commands);
            }
        }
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
    pub(super) fn render_battle_page(
        &mut self,
        page: BattlePage<'_>,
        future: Option<(BattlePage<'_>, f32)>,
        font: &BitmapFont,
        dialogue: &DialogueArt,
        preferences: &resonance_content::menu_data::CustomizeSettings,
        tick: u32,
        commands: &mut Commands,
    ) -> Result<()> {
        let (kind, position) = page.viewport();
        self.set_page(Some(ActivePage::Menu(kind)));
        let future = future.filter(|(p, _)| p.viewport().0 == kind);
        let interpolating = future.is_some();
        let scroll = future.as_ref().map_or_default(|(next, alpha)| {
            ListScroll::between(position, next.viewport().1, *alpha)
        });
        let sample = |page: BattlePage, tick, trail| -> Result<_> {
            let mut draw = self.begin_drawing(font, dialogue, Some(preferences), tick)?;
            draw.trail = trail;
            draw.interpolating = interpolating;
            draw.scroll.primary = scroll;
            match page {
                BattlePage::Items(list, data) => draw.battle_items(list, data)?,
                BattlePage::Strategy(page) => draw.battle_strategy(page)?,
                BattlePage::Tech(page) => draw.battle_tech(page)?,
                BattlePage::Equipment(page) => draw.battle_equipment(page)?,
                BattlePage::Unison(page) => draw.battle_unison(page)?,
            }
            Ok((draw.batches, draw.trail))
        };
        let (mut batches, trail) = sample(page, tick, self.animation.trail)?;
        if let Some((next, alpha)) = future
            && let Ok((next, _)) = sample(next, tick.wrapping_add(1), trail)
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
        frame: MenuFrame,
        animation: &MenuAnimation,
    ) -> Result<PageDrawing> {
        let menu = source.menu();
        let casino = match source {
            Source::Field(session) => session
                .casino
                .as_ref()
                .zip(session.events.world.party.as_ref()),
            _ => None,
        };
        let shop = match source {
            Source::Field(session) => session
                .shop
                .as_ref()
                .zip(session.events.world.party.as_ref()),
            _ => None,
        };
        let crafting = match source {
            Source::Field(session) => session
                .crafting
                .as_ref()
                .zip(session.events.world.party.as_ref()),
            _ => None,
        };
        let notice = if let Source::World(session, _) = source {
            animation
                .world_notice
                .value()
                .filter(|_| session.active_skit.is_none() && session.menu.is_none())
        } else {
            None
        };
        let ship_notice = if let Source::World(session, _) = source {
            animation
                .ship_notice
                .value()
                .filter(|_| session.player_has_control())
        } else {
            None
        };
        if menu.is_none()
            && casino.is_none()
            && shop.is_none()
            && crafting.is_none()
            && notice.is_none()
            && ship_notice.is_none()
        {
            return Ok((None, DrawBatches::new(), animation.trail));
        }
        let system = menu.and_then(|m| match m.page {
            Page::System => Some(m.selected),
            Page::Main => frame.closing_system,
            _ => None,
        });
        let page = menu
            .map(|menu| {
                ActivePage::Menu(if system.is_some() {
                    Page::System
                } else {
                    menu.page
                })
            })
            .or_else(|| shop.map(|_| ActivePage::Shop))
            .or_else(|| crafting.map(|_| ActivePage::Crafting))
            .or_else(|| casino.map(|_| ActivePage::Casino))
            .or_else(|| {
                notice
                    .as_ref()
                    .or(ship_notice.as_ref())
                    .map(|_| ActivePage::WorldNotice)
            });
        let item_visual = menu
            .filter(|menu| menu.page == Page::Items)
            .map(items::Visual::from_menu);
        let preferences = menu
            .and_then(Menu::preferences)
            .or_else(|| shop.map(|(_, party)| &party.settings.preferences))
            .or_else(|| crafting.map(|(_, party)| &party.settings.preferences))
            .or_else(|| casino.map(|(_, party)| &party.settings.preferences))
            .or_else(|| match source {
                Source::World(session, _) => session
                    .events
                    .world
                    .party
                    .as_ref()
                    .map(|party| &party.settings.preferences),
                _ => None,
            });
        let mut draw = self.begin_drawing(font, dialogue, preferences, frame.tick)?;
        draw.trail = if page == frame.previous_page {
            animation.trail
        } else {
            Default::default()
        };
        draw.scroll = frame.scroll;
        draw.interpolating = frame.interpolating;
        let stat_source = menu
            .and_then(|menu| menu.checkpoint.as_ref())
            .map(|checkpoint| {
                let progress = checkpoint.progress();
                (&progress.party, &progress.event_flags)
            })
            .or_else(|| match source {
                Source::Field(session) => session
                    .events
                    .world
                    .party
                    .as_ref()
                    .map(|party| (party, &session.events.world.event_flags)),
                Source::World(session, _) => session
                    .events
                    .world
                    .party
                    .as_ref()
                    .map(|party| (party, &session.events.world.event_flags)),
                Source::Title(_) => None,
            });
        if let Some((party, flags)) = stat_source {
            draw.stats = resonance_game::menu::stats::Projection::new(
                flags.contains(&0x3fa),
                &party.battles.kills,
            );
        }

        draw.opacity = menu.map_or_else(
            || {
                shop.map(|(s, _)| 255 - s.fade)
                    .or_else(|| crafting.map(|(c, _)| 255 - c.fade))
                    .unwrap_or(255)
            },
            |m| 255 - m.background_fade(),
        );
        if let Some(menu) = menu {
            if menu.checkpoint.is_none() {
                draw.quad_role(
                    DrawRole::Background,
                    FONT,
                    draw.screen,
                    [0.5; 4],
                    [0., 0., 0., 1.],
                );
            }
            draw.shade(draw.screen);
            draw.opacity = 255 - menu.foreground_fade();
            draw.plane = 1;
            let anchor = match menu.page {
                Page::Slots(mode) => draw.slots(menu, mode)?,
                Page::Main | Page::Party | Page::System | Page::Character(_) => {
                    draw.main(menu, system)?
                }
                Page::Status | Page::Titles => draw.status(menu)?,
                Page::Rename => draw.rename(menu)?,
                Page::Items => draw.items(menu, item_visual.unwrap())?,
                Page::Collection => draw.collection(menu)?,
                Page::WorldMap => draw.world_map(menu)?,
                Page::Monsters => draw.monsters(menu)?,
                Page::Figurines => draw.figurines(menu)?,
                Page::Manual => draw.manual(menu)?,
                Page::Equip => draw.equipment(menu)?,
                Page::Tech => draw.techniques(menu)?,
                Page::Unison => draw.unison(menu.unison_page(), menu.at_save_point)?,
                Page::ExSkills => draw.ex_skills(menu)?,
                Page::Strategy => draw.strategy(menu.strategy_page())?,
                Page::Synopsis => draw.synopsis(menu)?,
                Page::Cooking => draw.cooking(menu)?,
                Page::Customize => draw.customize(menu)?,
                Page::GradeShop => draw.grade_shop(menu)?,
            };
            let modal = menu.popup.is_some()
                || match menu.page {
                    Page::ExSkills => matches!(menu.ex_skills.focus, ExFocus::Confirm { .. }),
                    Page::Cooking => menu.cooking.popup.is_some(),
                    Page::Synopsis => menu.synopsis.reading,
                    Page::Strategy => {
                        menu.strategy.focus.preset()
                            && (menu.strategy.focus == StrategyFocus::Rename
                                || menu.strategy.rename_opacity != 0)
                    }
                    Page::Tech => matches!(
                        menu.tech.focus,
                        TechFocus::CannotForget | TechFocus::Forget { .. }
                    ),
                    _ => false,
                };
            draw.plane = if modal { 1 } else { draw.plane.max(2) };
            match menu.page {
                Page::Equip if menu.equipment.focus != EquipmentFocus::Character => {
                    let fade = u32::from(menu.equipment.transition.page_fade);
                    draw.cursor(
                        [32. - (fade * 308 / 256) as f32, 68.],
                        ((255 - fade) / 2) as u8,
                    );
                }
                Page::Items
                    if matches!(
                        menu.inventory.focus,
                        ItemFocus::Target | ItemFocus::Discard(_)
                    ) =>
                {
                    let row = menu.inventory.row - menu.inventory.first;
                    draw.plane = 2;
                    draw.cursor(
                        [48. + (row % 2) as f32 * 296., 96. + (row / 2) as f32 * 26.],
                        127,
                    );
                    draw.plane = 3;
                }
                Page::Tech => draw.tech_cursors(menu),
                Page::ExSkills => draw.ex_cursors(menu),
                Page::Strategy => draw.strategy_cursors(menu.strategy_page()),
                Page::Cooking if menu.cooking.focus != CookingFocus::Header => draw.cursor(
                    menu.cooking.header_cursor(),
                    (255 - menu.cooking.transition.page_fade) >> 1,
                ),
                Page::Customize
                    if matches!(
                        menu.customize.focus,
                        CustomizeFocus::Colors | CustomizeFocus::Volume
                    ) =>
                {
                    draw.cursor(
                        menu.customize.options_cursor(),
                        (255 - menu.customize.transition.page_fade) >> 1,
                    )
                }
                _ => {}
            }
            let list = matches!(menu.page, Page::Slots(_)) && menu.focus == SlotFocus::List;
            if !menu.busy {
                if list {
                    draw.cursor([336. + menu.bank as f32 * 144., 30.], 127);
                }
                let alpha = match menu.page {
                    Page::Rename if menu.rename.pending => 0,
                    Page::Rename => 255 - menu.rename.fade,
                    Page::Items if !modal => 255 - item_visual.unwrap().fade,
                    Page::Collection => 255 - menu.collection.page_fade,
                    Page::Manual => 255 - menu.manual.page_fade,
                    Page::Monsters => 255 - menu.monsters.view.page_fade,
                    Page::Figurines => 255 - menu.figurines.view.page_fade,
                    Page::Equip => 255 - menu.equipment.transition.page_fade,
                    Page::Customize => 255 - menu.customize.transition.page_fade,
                    _ if system.is_some() => menu.system_opacity,
                    Page::Cooking => (255 - menu.cooking.transition.page_fade) >> u8::from(modal),
                    Page::ExSkills => {
                        (255 - menu.ex_skills.transition.page_fade) >> u8::from(modal)
                    }
                    Page::Unison => 255,
                    Page::Tech if !modal => 255,
                    Page::WorldMap => match menu.world_map.focus {
                        WorldMapFocus::Locations => 255 - menu.world_map.page_fade,
                        WorldMapFocus::Shops => menu.world_map.shops_opacity,
                        WorldMapFocus::Items => menu.world_map.items_opacity,
                    },
                    Page::Titles => menu.status.title_opacity,
                    Page::Status => 255 - menu.status.page_fade,
                    Page::Strategy if menu.strategy.focus == StrategyFocus::Rename => 127,
                    Page::Strategy => 255,
                    // The list regains its active cursor while the popup fades away.
                    Page::Slots(_) if menu.confirmation.is_none() && menu.notice.is_none() => 255,
                    _ if modal || menu.confirmation.is_some() || menu.notice.is_some() => 127,
                    _ => 255,
                };
                let group_target = match menu.page {
                    Page::Tech => menu.tech_target_visible() && menu.tech_targets_all(),
                    Page::Items => {
                        menu.inventory.focus == ItemFocus::Target && menu.inventory.target_all
                    }
                    _ => false,
                };
                if group_target {
                    // Simultaneous party targets have no shared movement path.
                    draw.trail = Default::default();
                    for slot in 0..menu.party().formation.len() {
                        let at = if menu.page == Page::Items {
                            items::target_cursor(menu, slot, item_visual.unwrap())
                        } else {
                            techniques::target_cursor(menu, slot)
                        };
                        draw.cursor(draw.cursor_position(at, 255), 255);
                    }
                } else {
                    draw.cursor_trail(anchor, alpha);
                }
            }
            let anchor = if let Some(popup) = &menu.popup {
                match &popup.content {
                    PopupContent::Confirmation { kind, bank, yes } => {
                        let keys = match kind {
                            ConfirmationKind::Save => ["confirm_save_a", "confirm_save_b"],
                            ConfirmationKind::Overwrite => {
                                ["confirm_overwrite_a", "confirm_overwrite_b"]
                            }
                            ConfirmationKind::Load => ["confirm_load_a", "confirm_load_b"],
                        };
                        draw.popup(
                            menu_label(&self.spec.labels, keys[*bank])?,
                            Some(*yes),
                            popup.opacity,
                        )?
                    }
                    PopupContent::Notice(notice) => {
                        draw.popup(&wrap(notice, 32), None, popup.opacity)?
                    }
                }
            } else {
                match menu.page {
                    Page::Tech => draw.tech_popup(menu)?,
                    Page::ExSkills => draw.ex_popup(menu)?,
                    Page::Strategy => draw.strategy_rename(menu.strategy_page())?,
                    Page::Synopsis => {
                        draw.synopsis_text(menu)?;
                        None
                    }
                    Page::Cooking => {
                        draw.cooking_popup(menu)?;
                        None
                    }
                    _ => None,
                }
            };
            if let Some(anchor) = anchor.filter(|_| !menu.busy) {
                draw.cursor_trail(
                    anchor,
                    menu.popup.as_ref().map_or_else(
                        || match menu.page {
                            Page::ExSkills => menu.ex_skills.popup_opacity,
                            _ => 255,
                        },
                        |popup| popup.opacity,
                    ),
                );
            }
        } else if let Some((shop, party)) = shop {
            draw.shade(draw.screen);
            draw.plane = 1;
            let anchor = draw.shop(shop, party)?;
            draw.plane = 4;
            draw.cursor_trail(anchor, 255 - shop.fade);
        } else if let Some((crafting, party)) = crafting {
            draw.shade(draw.screen);
            draw.plane = 1;
            let anchor = draw.crafting(crafting, party)?;
            draw.plane = 4;
            draw.cursor_trail(anchor, 255 - crafting.fade);
        } else if let Some((game, _)) = casino {
            draw.casino(game)?;
        } else if let (Source::World(_, _), Some((message, acknowledgement, opacity))) =
            (source, notice)
        {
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
        Ok((page, draw.batches, draw.trail))
    }

    fn sample_prediction(
        &self,
        source: Source<'_>,
        font: &BitmapFont,
        dialogue: &DialogueArt,
        mut frame: MenuFrame,
        prediction: &mut crate::field_view::Prediction,
    ) -> Result<Option<PageDrawing>> {
        let Some(next) = prediction.endpoint().and_then(|e| source.at_endpoint(e)) else {
            return Ok(None);
        };
        frame.interpolating = true;
        frame.scroll = ScrollMotion::between(source, next, prediction.alpha).unwrap_or_default();
        let (page, mut batches, trail) =
            self.sample(source, font, dialogue, frame, &self.animation)?;
        frame.previous_page = page;
        frame.tick = frame.tick.wrapping_add(1);
        frame.closing_system = source
            .menu()
            .filter(|m| m.page == Page::System && m.system_closing)
            .map(|m| m.selected);
        let next = prediction.scratch_scene(|endpoint, alpha| {
            let next = source.at_endpoint(endpoint).expect("same menu endpoint");
            let mut animation = self.animation.clone();
            animation.trail = trail;
            animation.advance(next, &self.spec.labels);
            self.sample(next, font, dialogue, frame, &animation)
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
        prediction: Option<&mut crate::field_view::Prediction>,
        commands: &mut Commands,
    ) -> Result<()> {
        self.resolution = resolution;
        self.animation.advance(source, &self.spec.labels);
        let frame = MenuFrame {
            previous_page: self.active_page,
            interpolating: false,
            tick: presentation_tick,
            scroll: Default::default(),
            closing_system: None,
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
            .and_then(|(page, batches, trail)| {
                self.animation.trail = trail;
                self.set_page(page);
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
    scroll: ScrollMotion,
}
impl<'a> Drawing<'a> {
    /// Older libraries use the English abbreviations on every party panel.
    fn stat_label(&self, key: &str, fallback: &'static str) -> &'a str {
        self.spec.labels.get(key).map_or(fallback, String::as_str)
    }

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
    fn heading(&mut self, text: &str) -> Result<()> {
        let x = if let Some(index) = self.window().heading {
            self.spec.texture(index)?;
            self.quad_role(
                DrawRole::Frame(0),
                MaterialKey::Texture(index),
                [16., 16., 48., 48.],
                [0., 0., 32., 32.],
                [1.; 4],
            );
            48.
        } else {
            let width = self.text_width(text, 32.)?;
            self.quad(
                FONT,
                [7., 40., 25. + width, 49.],
                [0.5; 4],
                rgba([0, 0, 0, 128]),
            );
            self.quad(
                FONT,
                [8., 41., 24. + width, 48.],
                [0.5; 4],
                rgba(self.menu_color()),
            );
            16.
        };
        self.shadowed_text(text, [x, 16.], 32., 4.)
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
    fn shade(&mut self, rect: [f32; 4]) {
        let start = self.batch_role(DrawRole::Background, FONT).colors.len();
        let colors = self.preferences.map_or(self.spec.shade, |s| {
            [s.colors.shade_top, s.colors.shade_bottom]
        });
        self.quad_role(DrawRole::Background, FONT, rect, [0.5; 4], rgba(colors[0]));
        let lower = self.alpha(rgba(colors[1]));
        self.batch_role(DrawRole::Background, FONT).colors[start + 2..start + 4].fill(lower);
    }
    /// Fit the message and choices to the canvas, with a dimmed menu below.
    fn popup(
        &mut self,
        message: &str,
        choice: Option<bool>,
        opacity: u8,
    ) -> Result<Option<[f32; 2]>> {
        self.popup_layout(message, choice, opacity, None, None)
    }
    fn popup_layout(
        &mut self,
        message: &str,
        choice: Option<bool>,
        opacity: u8,
        choice_layout: Option<[f32; 3]>,
        choice_labels: Option<[&str; 2]>,
    ) -> Result<Option<[f32; 2]>> {
        const FONT_SIZE: f32 = 24.;
        const PADDING: f32 = 12.;
        let choice_spacing = choice_layout.map_or(FONT_SIZE, |layout| layout[2]);
        let mut width: f32 = 0.;
        let mut height = 0.;
        for line in message.split('\n') {
            width = width.max(self.text_width(line, FONT_SIZE)?);
            height += FONT_SIZE + 2.;
        }
        let choices = if choice.is_some() {
            choice_labels.unwrap_or([
                menu_label(&self.spec.labels, "yes")?,
                menu_label(&self.spec.labels, "no")?,
            ])
        } else {
            [""; 2]
        };
        if choice.is_some() {
            height += choice_spacing * 2.;
            for text in choices {
                width = width.max(self.text_width(text, FONT_SIZE)?);
            }
        }
        let [x, y] = [
            ((640. - width) / 2.).trunc(),
            ((448. - height) / 2.).trunc(),
        ];
        self.plane = 2;
        self.quad(
            FONT,
            self.screen,
            [0.5; 4],
            [0., 0., 0., f32::from(opacity >> 1) / 255.],
        );
        self.opacity = opacity;
        self.shade([
            x - PADDING,
            y - PADDING,
            x + width + PADDING,
            y + height + PADDING,
        ]);
        self.plane = 3;
        self.colored_frame(
            [
                x - PADDING,
                y - PADDING,
                width + PADDING * 2.,
                height + PADDING * 2.,
            ],
            false,
            self.popup_color(),
        )?;
        self.text_size(message, [x, y], [FONT_SIZE; 2], WHITE)?;
        let Some(yes) = choice else {
            self.opacity = 255;
            return Ok(None);
        };
        let left = choice_layout.map_or(
            x + ((width - self.text_width(choices[0], FONT_SIZE)?) / 2.).trunc(),
            |layout| layout[0],
        );
        let top = y + height - choice_spacing * 2.;
        let selected = usize::from(!yes);
        let selected_y = top + selected as f32 * choice_spacing;
        self.highlight(
            [
                left,
                selected_y,
                choice_layout.map_or(self.text_width(choices[selected], FONT_SIZE)?, |layout| {
                    layout[1]
                }),
                FONT_SIZE,
            ],
            255,
        );
        for (index, text) in choices.into_iter().enumerate() {
            self.text_size(
                text,
                [left, top + index as f32 * choice_spacing],
                [FONT_SIZE; 2],
                WHITE,
            )?;
        }
        self.opacity = 255;
        Ok(Some([left, selected_y + 8.]))
    }
    fn frame(&mut self, rect: [f32; 4]) -> Result<()> {
        self.framed(rect, false)
    }
    fn framed(&mut self, rect: [f32; 4], ornament: bool) -> Result<()> {
        self.colored_frame(rect, ornament, self.menu_color())
    }
    fn party_color(&self, slot: usize) -> [u8; 4] {
        let mut color = self.menu_color();
        if slot >= resonance_game::menu::VISIBLE_PARTY {
            color[..3].iter_mut().for_each(|channel| *channel /= 2);
        }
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
    fn chord_icons(
        &mut self,
        chord: &resonance_content::input::InputChord,
        [x, y]: [f32; 2],
        size: f32,
        right: f32,
    ) -> Result<()> {
        self.binding_icons(chord.0.iter(), "+", [x, y], size, right)
    }
    fn binding_icons<'b>(
        &mut self,
        inputs: impl IntoIterator<Item = &'b resonance_content::input::PhysicalInput>,
        separator: &str,
        [mut x, y]: [f32; 2],
        maximum_size: f32,
        right: f32,
    ) -> Result<()> {
        let inputs: Vec<_> = inputs.into_iter().collect();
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
    fn input_hint(
        &mut self,
        map: &resonance_content::input::Keymap,
        action: resonance_content::input::StandardAction,
        label: &str,
        [x, y]: [f32; 2],
        right: f32,
    ) -> Result<()> {
        if let Some(input) = crate::input_icons::action_input(map, action, self.prompt_device) {
            self.physical_icon(input, [x, y], 24.)?;
        }
        self.fitted_text(label, [x + 26., y + 2.], [14., 20.], right - x - 26., GOLD)
    }
    fn fitted_width(&self, text: &str, width: f32, maximum: f32) -> Result<f32> {
        let measured = self.text_width(text, width)? + width;
        Ok(width * (maximum / measured.max(1.)).min(1.))
    }
    fn fitted_text(
        &mut self,
        text: &str,
        position: [f32; 2],
        [width, height]: [f32; 2],
        maximum: f32,
        color: usize,
    ) -> Result<()> {
        self.text_size(
            text,
            position,
            [self.fitted_width(text, width, maximum)?, height],
            color,
        )
    }
    fn stat_caption(
        &mut self,
        label: &str,
        [x, y]: [f32; 2],
        [width, height]: [f32; 2],
        value_left: f32,
    ) -> Result<()> {
        // Keep the number in its column. Measure at the native cell width
        // before scaling so fractional advances are rounded down only once.
        let available = (value_left - x - 2.).max(1.);
        let natural = self.text_width(label, 24.)?.max(1.);
        let width = width.min(24. * available / natural);
        self.text_size(label, [x, y], [width, height], GOLD)
    }
    fn stat_row(
        &mut self,
        label: &str,
        value: i32,
        [x, y]: [f32; 2],
        right: f32,
        size: [f32; 2],
    ) -> Result<()> {
        let text = value.to_string();
        self.stat_caption(label, [x, y], size, right - 16. * text.len() as f32)?;
        self.number_text(&text, [right, y], [16., size[1]], WHITE)
    }
    fn menu_text(&mut self, text: &MenuText, [x, y]: [f32; 2]) -> Result<()> {
        for (row, line) in text.lines.iter().enumerate() {
            self.menu_line(line, [x, y + row as f32 * 26.], 20.)?;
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
    fn item_sprite(&self, category: symphonia_constants::ItemCategory) -> Result<Option<[u32; 4]>> {
        category
            .index()
            .checked_sub(1)
            .map(|index| self.spec.sprite(Sprite::Items, index))
            .transpose()
    }
    fn sprite(&mut self, rect: [u32; 4], [x, y]: [f32; 2]) {
        self.sprite_color(rect, [x, y], [1.; 4]);
    }
    fn catalogue_sprite(
        &mut self,
        group: Sprite,
        index: usize,
        rect: [f32; 4],
        color: [f32; 4],
    ) -> Result<()> {
        if let Some((sprite, texture)) = self.spec.sprite_with_texture(group, index)? {
            self.quad_role(
                DrawRole::Content,
                MaterialKey::Texture(texture),
                rect,
                glyph_uv(sprite),
                color,
            );
        }
        Ok(())
    }
    fn sprite_rect(&mut self, sprite: [u32; 4], rect: [f32; 4], color: [f32; 4]) {
        self.quad_role(DrawRole::Content, ATLAS, rect, glyph_uv(sprite), color);
    }
    fn item_category_icon(&mut self, rect: [u32; 4], [x, y]: [f32; 2]) {
        let [w, h] = self
            .spec
            .sprites
            .item_category_size
            .unwrap_or([rect[2], rect[3]]);
        self.sprite_rect(rect, [x, y, x + w as f32, y + h as f32], [1.; 4]);
    }

    fn sprite_color(&mut self, rect: [u32; 4], [x, y]: [f32; 2], color: [f32; 4]) {
        self.sprite_rect(rect, [x, y, x + rect[2] as f32, y + rect[3] as f32], color);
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
        } else if status.ailments.paralysis {
            let frame = if self.tick % 40 < 20 { 8 } else { 10 };
            self.sprite(self.spec.sprite(Sprite::ConditionIcons, frame)?, [x, y]);
            self.sprite(
                self.spec.sprite(Sprite::ConditionIcons, frame + 1)?,
                [x + 40., y],
            );
        } else if poisoned {
            let frame_ticks = if status.ailments.poison.has_severe() {
                4
            } else {
                8
            };
            let frame = (self.tick / frame_ticks % 4) as usize;
            self.sprite(
                self.spec.sprite(Sprite::ConditionIcons, frame)?,
                [x + 48., y],
            );
        }
        Ok(())
    }
    fn wrap_notice(&self, text: &str, cell: f32, maximum: f32) -> Result<Vec<String>> {
        let mut lines = Vec::new();
        for paragraph in text.lines() {
            let mut line = String::new();
            for word in paragraph.split_whitespace() {
                let candidate = if line.is_empty() {
                    word.to_owned()
                } else {
                    format!("{line} {word}")
                };
                if self.text_width(&candidate, cell)? + cell <= maximum {
                    line = candidate;
                    continue;
                }
                if !line.is_empty() {
                    lines.push(std::mem::take(&mut line));
                }
                for c in word.chars() {
                    let mut candidate = line.clone();
                    candidate.push(c);
                    if !line.is_empty() && self.text_width(&candidate, cell)? + cell > maximum {
                        lines.push(std::mem::take(&mut line));
                    }
                    line.push(c);
                }
            }
            lines.push(line);
        }
        Ok(lines)
    }
    fn text_width(&self, text: &str, width: f32) -> Result<f32> {
        bitmap_text::width(self.font, text, width, Spacing::Menu)
    }
    fn number(
        &mut self,
        value: u32,
        position: [f32; 2],
        size: [f32; 2],
        color: usize,
    ) -> Result<()> {
        self.number_text(&value.to_string(), position, size, color)
    }
    fn number_text(
        &mut self,
        text: &str,
        [right, y]: [f32; 2],
        size: [f32; 2],
        color: usize,
    ) -> Result<()> {
        for (i, c) in text.chars().rev().enumerate() {
            self.text_size(
                &c.to_string(),
                [right - (i + 1) as f32 * size[0], y],
                size,
                color,
            )?;
        }
        Ok(())
    }
    fn currency(
        &mut self,
        value: u32,
        [right, y]: [f32; 2],
        width: f32,
        advance: f32,
    ) -> Result<()> {
        for (i, digit) in value.to_string().chars().rev().enumerate() {
            let x = right - (i + 1) as f32 * advance - (i / 3) as f32 * advance / 2.;
            self.text(&digit.to_string(), [x, y], width, WHITE)?;
            if i > 0 && i.is_multiple_of(3) {
                self.text(",", [x + advance, y], width, WHITE)?;
            }
        }
        Ok(())
    }
    fn time(
        &mut self,
        ticks: u64,
        [x, y]: [f32; 2],
        size: [f32; 2],
        color: usize,
        colon: bool,
    ) -> Result<()> {
        let minutes = ticks / TICKS_PER_MINUTE;
        self.number((minutes / 60) as u32, [x + size[0] * 3., y], size, color)?;
        // Keep the clock glyphs in place as the panel slides through a blink.
        let opacity = self.opacity;
        if !colon {
            self.opacity = 0;
        }
        self.text_size(":", [x + size[0] * 3., y], size, color)?;
        self.opacity = opacity;
        self.number((minutes % 60) as u32, [x + size[0] * 6., y], size, color)?;
        if minutes % 60 < 10 {
            self.text_size("0", [x + size[0] * 4., y], size, color)?;
        }
        Ok(())
    }
    fn slanted(
        &mut self,
        role: DrawRole,
        texture: MaterialKey,
        rect: [f32; 4],
        uv: [f32; 4],
        colors: [[u8; 4]; 4],
        inset: f32,
    ) {
        self.quad_role(role, texture, rect, uv, [1.; 4]);
        let colors = colors.map(|color| self.alpha(rgba(color)));
        let batch = self.batch_role(role, texture);
        let start = batch.positions.len() - 4;
        batch.positions[start][0] += inset;
        batch.positions[start + 1][0] += inset;
        for (out, color) in batch.colors[start..].iter_mut().zip(colors) {
            *out = color;
        }
    }
    fn gauge_digit(
        &mut self,
        tile: u32,
        [x, y]: [f32; 2],
        [w, h]: [f32; 2],
        color: usize,
    ) -> Result<()> {
        let [u, v, _, th] = self.spec.sprite(Sprite::Numbers, 0)?;
        let [mut top, mut bottom] = *self
            .spec
            .sprites
            .number_colors
            .get(color)
            .context("missing menu number colors")?;
        top[3] = ((u16::from(top[3]) * 255) >> 8) as u8;
        bottom[3] = top[3];
        self.slanted(
            DrawRole::Content,
            ATLAS,
            [x, y + 1., x + w, y + h - 1.],
            [
                u as f32 + tile as f32 * 16.,
                v as f32,
                u as f32 + tile as f32 * 16. + 15.,
                v as f32 + th as f32,
            ],
            [top, top, bottom, bottom],
            8.,
        );
        Ok(())
    }
    fn gauge_number(
        &mut self,
        value: u16,
        [right, y]: [f32; 2],
        size: [f32; 2],
        color: usize,
    ) -> Result<()> {
        for (i, digit) in value.to_string().bytes().rev().enumerate() {
            self.gauge_digit(
                u32::from(digit - b'0'),
                [right - (i + 1) as f32 * size[0], y],
                size,
                color,
            )?;
        }
        Ok(())
    }
    fn gauge(
        &mut self,
        tp: bool,
        [x, y]: [f32; 2],
        [w, h]: [f32; 2],
        value: u16,
        maximum: u16,
        layout: GaugeLayout,
    ) -> Result<()> {
        let compact = layout != Full;
        let stacked = layout == Stacked;
        let shift = if stacked { (h / 2.).trunc() } else { 0. };
        let digits = [w, (h * 22. / 24.).trunc()];
        let top = y + h - digits[1] - shift;
        let left = if layout == Unlabelled { x } else { x + w * 2. };
        let width = w * if compact { 4. } else { 9. };
        let bar = [
            left,
            y + h - shift - 8.,
            left + width * f32::from(value) / f32::from(maximum.max(1)),
            y + h - shift,
        ];
        let mut shadow = *self
            .spec
            .sprites
            .bar_colors
            .get(2)
            .context("missing menu bar colors")?;
        for color in &mut shadow {
            color[3] = ((u16::from(color[3]) * 127) >> 8) as u8;
        }
        self.slanted(
            DrawRole::Text,
            FONT,
            [
                left + 1.,
                y + h - shift - 7.,
                left + width + 1.,
                y + h - shift + 1.,
            ],
            [0.5; 4],
            shadow,
            8.,
        );
        let mut colors = *self
            .spec
            .sprites
            .bar_colors
            .get(usize::from(tp))
            .context("missing menu bar colors")?;
        for color in &mut colors {
            color[3] = ((u16::from(color[3]) * 255) >> 8) as u8;
        }
        self.slanted(DrawRole::Text, FONT, bar, [0.5; 4], colors, 8.);
        let color = if value == 0 {
            15
        } else if u32::from(value) * 4 <= u32::from(maximum) {
            14
        } else {
            12
        };
        self.gauge_number(value, [left + w * 4. + 1., top], digits, 17)?;
        self.gauge_number(value, [left + w * 4., top], digits, color)?;
        if !compact {
            self.gauge_digit(11, [x + w * 6., top], digits, 11)?;
            self.gauge_number(maximum, [x + w * 11. + 1., top], digits, 17)?;
            self.gauge_number(maximum, [x + w * 11., top], digits, 12)?;
        }
        if stacked {
            let bottom = top + shift * 2. + if tp { 2. } else { 1. };
            self.quad(
                FONT,
                [left - 1., y + shift - 0.5, x + w * 6. + 9., y + shift + 2.5],
                [0.5; 4],
                [0., 0., 0., 1.],
            );
            self.quad(
                FONT,
                [left, y + shift + 0.5, x + w * 6. + 8., y + shift + 1.5],
                [0.5; 4],
                [1.; 4],
            );
            self.gauge_number(maximum, [left + w * 4. + 1., bottom], digits, 17)?;
            self.gauge_number(maximum, [left + w * 4., bottom], digits, 12)?;
        }
        if layout == Unlabelled {
            Ok(())
        } else {
            let label = if tp {
                self.stat_label("tp", "TP")
            } else {
                self.stat_label("hp", "HP")
            };
            self.text_size(label, [x, y], [w, h], GOLD)
        }
    }
    fn technique(&mut self, [x, y]: [f32; 2], balance: i8) -> Result<()> {
        self.sprite(self.spec.sprite(Sprite::Technique, 0)?, [x + 52., y]);
        self.sprite(
            self.spec
                .sprite(Sprite::Technique, if balance <= 0 { 4 } else { 2 })?,
            [x - 6., y],
        );
        self.sprite(
            self.spec
                .sprite(Sprite::Technique, if balance > 0 { 1 } else { 3 })?,
            [x + 114., y],
        );
        for i in 0..10 {
            let active = i <= usize::from(balance.unsigned_abs() / 10);
            let color = if !active { 3 } else { (i / 3).min(2) };
            let (left, right) = if balance <= 0 {
                (9 + color, 8)
            } else {
                (12, 5 + color)
            };
            self.sprite(
                self.spec.sprite(Sprite::Technique, left)?,
                [x + 50. - i as f32 * 5., y],
            );
            self.sprite(
                self.spec.sprite(Sprite::Technique, right)?,
                [x + 62. + i as f32 * 5., y],
            );
        }
        Ok(())
    }
    /// Standard menu glyphs are 24 pixels tall; width controls their proportions.
    fn text(&mut self, text: &str, position: [f32; 2], width: f32, color: usize) -> Result<()> {
        self.text_size(text, position, [width, 24.], color)
    }
    fn shadowed_text(
        &mut self,
        text: &str,
        [x, y]: [f32; 2],
        size: f32,
        shadow: f32,
    ) -> Result<()> {
        let opacity = self.opacity;
        self.opacity >>= 1;
        self.text_size(text, [x + shadow, y + shadow], [size; 2], 0)?;
        self.opacity = opacity;
        self.text_size(text, [x, y], [size; 2], WHITE)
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
        bitmap_text::draw(
            self.font,
            text,
            position,
            size,
            Spacing::Menu,
            |rect, uv| self.quad(FONT, rect, uv, color),
        )
    }
    fn highlight(&mut self, [x, y, width, height]: [f32; 4], alpha: u8) {
        let selected = self
            .preferences
            .map_or(self.selection.color, |s| s.colors.selection);
        let mut color = rgba(selected);
        color[3] = f32::from(u16::from(selected[3]) * u16::from(alpha) / 255) / 255.;
        if self.preferences.map_or(self.selection.mode, |s| s.window) == 0 {
            self.quad(
                FONT,
                [x, y + height - 1., x + width, y + height + 1.],
                [0.5; 4],
                color,
            );
        } else if height <= 32. {
            for (row, offset) in self.selection.row_offsets.into_iter().enumerate() {
                let top = y + ((height - 9.) / 2.).trunc() + 2. + row as f32 - 0.5;
                let offset = f32::from(offset);
                self.quad(
                    FONT,
                    [x + 8. - offset, top, x + width - 8. + offset, top + 1.],
                    [0.5; 4],
                    color,
                );
            }
        }
    }
    fn scroll_arrow(&mut self, texture: usize, [x, y]: [f32; 2]) -> Result<()> {
        let tick = self.tick;
        let image = self.spec.texture(texture)?;
        let (w, h) = (image.width as f32, image.height as f32);
        self.quad_role(
            DrawRole::Scroll,
            MaterialKey::Texture(texture),
            [x, y, x + w, y + h],
            [0., 0., w, h],
            [1., 1., 1., blink_opacity(tick, 40, 15)],
        );
        Ok(())
    }
    fn slot_message(&mut self, key: &str, x: f32, width: f32, color: usize) -> Result<()> {
        self.fitted_text(
            menu_label(&self.spec.labels, key)?,
            [x, 201.],
            [width, 24.],
            608. - x,
            color,
        )
    }
    fn slots(&mut self, menu: &Menu, mode: Mode) -> Result<[f32; 2]> {
        self.heading(menu_label(
            &self.spec.labels,
            if mode == Mode::Save { "save" } else { "load" },
        )?)?;
        self.frame([324., 18., 296., 32.])?;
        for (bank, (key, x)) in [("slot_a", 336.), ("slot_b", 480.)].into_iter().enumerate() {
            if bank == menu.bank {
                self.highlight(
                    [x, 22., 120., 24.],
                    if menu.focus == SlotFocus::Bank {
                        255
                    } else {
                        127
                    },
                );
            }
            self.fitted_text(
                menu_label(&self.spec.labels, key)?,
                [x, 22.],
                [24.; 2],
                120.,
                if bank == menu.bank { WHITE } else { DISABLED },
            )?;
        }
        if menu.slots.is_empty() {
            self.frame([120., 60., 500., 306.])?;
            let key = if menu.busy { "slot_wait" } else { "slot_retry" };
            self.slot_message(key, 160., 20., WHITE)?;
            return Ok([336. + menu.bank as f32 * 144., 30.]);
        }
        let filled = !menu.busy
            && menu.focus == SlotFocus::List
            && matches!(menu.slots[menu.index()], Slot::Saved { .. });
        if !filled {
            self.frame([120., 60., 500., 306.])?;
        }
        for row in 0..VISIBLE_SLOTS {
            let y = 86. + row as f32 * 48.;
            self.frame([16., y, 92., 39.])?;
            self.text_size(
                &(menu.first_slot + row + 1).to_string(),
                [24., y + 2.],
                [16.; 2],
                GOLD,
            )?;
            if let Slot::Saved { played_ticks, .. } =
                &menu.slots[menu.bank * SLOTS_PER_BANK + menu.first_slot + row]
            {
                self.text_size(
                    &format!(
                        "{}:{:02}",
                        played_ticks / (60 * TICKS_PER_MINUTE),
                        played_ticks / TICKS_PER_MINUTE % 60
                    ),
                    [32., y + 18.],
                    [12., 20.],
                    WHITE,
                )?;
            }
        }
        self.frame([16., 376., 604., 56.])?;
        let bank = &menu.slots[menu.bank * SLOTS_PER_BANK..(menu.bank + 1) * SLOTS_PER_BANK];
        let total = bank
            .iter()
            .filter(|slot| matches!(slot, Slot::Saved { .. }))
            .count();
        let before = bank[..=menu.slot]
            .iter()
            .filter(|slot| matches!(slot, Slot::Saved { .. }))
            .count();
        let counter = if total == 0 {
            "-/-".into()
        } else {
            format!("{before}/{total}")
        };
        let width = counter
            .chars()
            .map(|c| {
                self.font
                    .glyphs
                    .get(&c)
                    .map_or(0., |g| (g.advance as f32 * 14. / 24.).trunc())
            })
            .sum::<f32>();
        self.text_size(&counter, [112. - width, 60.], [14., 16.], WHITE)?;
        if menu.first_slot > 0 {
            self.scroll_arrow(SCROLL_UP, [50., 70.])?;
        }
        if menu.first_slot + VISIBLE_SLOTS < SLOTS_PER_BANK {
            self.scroll_arrow(SCROLL_DOWN, [50., 358.])?;
        }
        if menu.busy {
            self.slot_message("slot_wait", 264., 24., WHITE)?;
        } else if menu.focus == SlotFocus::List {
            match &menu.slots[menu.index()] {
                Slot::Empty => self.slot_message("empty", 310., 24., WHITE)?,
                Slot::Invalid(_) => self.slot_message("slot_cannot_load", 236., 24., DISABLED)?,
                Slot::Saved {
                    played_ticks,
                    party,
                    vitals,
                    ..
                } => {
                    self.party(party, true, 0, None, Some(vitals))?;
                    // Reserve space for the right-aligned values in both columns.
                    for (key, position, width) in [
                        ("gald", [32., 380.], 92.),
                        ("play_time", [32., 406.], 140.),
                        ("encounters", [320., 380.], 144.),
                        ("max_combo", [320., 406.], 144.),
                    ] {
                        self.fitted_text(
                            menu_label(&self.spec.labels, key)?,
                            position,
                            [20., 24.],
                            width,
                            GOLD,
                        )?;
                    }
                    self.currency(party.gald, [268., 380.], 16., 16.)?;
                    self.time(*played_ticks, [172., 406.], [16., 24.], WHITE, true)?;
                    for (value, y) in [
                        (party.battles.total, 380.),
                        (party.battles.maximum_combo, 406.),
                    ] {
                        self.number(u32::from(value), [544., y], [16., 24.], WHITE)?;
                    }
                }
            }
        }
        Ok(if menu.focus == SlotFocus::Bank {
            [336. + menu.bank as f32 * 144., 30.]
        } else {
            [32., 110. + (menu.slot - menu.first_slot) as f32 * 48.]
        })
    }
    fn main(&mut self, menu: &Menu, system: Option<usize>) -> Result<[f32; 2]> {
        let slide = |distance: u32| f32::from((u32::from(menu.main_fade) * distance / 256) as u16);
        let header_offset = [0., -slide(84)];
        self.offset = header_offset;
        self.frame([16., 16., 604., 60.])?;
        let mut anchor = [0.; 2];
        if menu.page == Page::Party {
            self.party_controls(menu)?;
        } else {
            for (index, (page, key)) in MAIN_ENTRIES.into_iter().enumerate() {
                let label = menu_label(&self.spec.labels, key)?;
                let position = [
                    76. + (index % MAIN_COLUMNS) as f32 * 120.
                        - (self.text_width(label, 23.)? / 2.).trunc(),
                    20. + (index / MAIN_COLUMNS) as f32 * 28.,
                ];
                if system.is_none()
                    && index == menu.selected
                    && matches!(menu.page, Page::Main | Page::Character(_))
                {
                    self.highlight(
                        [position[0], position[1], self.text_width(label, 23.)?, 24.],
                        255,
                    );
                    anchor = [
                        76. + (index % MAIN_COLUMNS) as f32 * 120.
                            - (self.text_width(label, 22.)? / 2.).trunc(),
                        position[1] + 8.,
                    ];
                }
                self.text(
                    label,
                    position,
                    23.,
                    if menu.main_entry_available(page) {
                        WHITE
                    } else {
                        DISABLED
                    },
                )?;
            }
        }
        if let Some(checkpoint) = &menu.checkpoint {
            self.offset = [-slide(440), 0.];
            let statistics = menu
                .resources
                .as_ref()
                .filter(|_| menu.party_statistics)
                .map(|r| r.data.as_ref());
            self.party(
                &checkpoint.progress().party,
                false,
                menu.first_character,
                statistics,
                None,
            )?;
            if menu.first_character > 0 {
                self.scroll_arrow(SCROLL_UP, [226., 77.])?;
            }
            if menu.first_character + resonance_game::menu::VISIBLE_PARTY
                < checkpoint.progress().party.formation.len()
            {
                self.scroll_arrow(SCROLL_DOWN, [226., 413.])?;
            }
            self.offset = [slide(170), 0.];
            self.framed([470., 85., 150., 335.], true)?;
            self.text(
                menu_label(&self.spec.labels, "gald")?,
                [478., 89.],
                20.,
                GOLD,
            )?;
            self.currency(checkpoint.progress().party.gald, [604., 113.], 14., 14.)?;
            self.text(
                menu_label(&self.spec.labels, "time")?,
                [478., 171.],
                20.,
                GOLD,
            )?;
            for (ticks, y, size, color) in [
                (menu.play_time.total(), 199., [16., 24.], WHITE),
                (menu.play_time.session(), 227., [16., 16.], 6),
            ] {
                self.time(ticks, [478., y], size, color, ticks % 60 > 30)?;
            }
            let battles = &checkpoint.progress().party.battles;
            for (key, value, y) in [
                ("encounter", battles.total, 257.),
                ("combo", battles.maximum_combo, 343.),
            ] {
                self.text(menu_label(&self.spec.labels, key)?, [478., y], 20., GOLD)?;
                self.number(u32::from(value), [574., y + 28.], [16., 24.], WHITE)?;
            }
        }
        self.offset = header_offset;
        if let Some(selected) = system {
            let x = 444 + u32::from(255 - menu.system_opacity) * 196 / 256;
            let x = x + (640 - x) * u32::from(menu.main_fade) / 256;
            self.offset = [x as f32 - 444., 0.];
            self.opacity = if menu.system_closing || menu.system_opacity != 255 {
                menu.system_opacity
            } else {
                255 - menu.main_fade
            };
            self.plane = 2;
            self.shade([444., 48., 620., 136.]);
            self.plane = 3;
            self.frame([444., 48., 176., 88.])?;
            for (index, key) in ["save", "load", "customize"].into_iter().enumerate() {
                let label = menu_label(&self.spec.labels, key)?;
                let y = 52. + index as f32 * 28.;
                if index == selected {
                    self.highlight([460., y, self.text_width(label, 24.)?, 24.], 255);
                }
                self.text(
                    label,
                    [460., y],
                    24.,
                    if index == 1
                        || index == 0 && menu.at_save_point
                        || index == 2 && menu.resources.is_some() && menu.checkpoint.is_some()
                    {
                        WHITE
                    } else {
                        DISABLED
                    },
                )?;
            }
            self.offset = [0.; 2];
            self.opacity = 255;
            Ok([x as f32 + 8., 52. + selected as f32 * 28.])
        } else if matches!(menu.page, Page::Party | Page::Character(_)) {
            if matches!(menu.page, Page::Character(_)) {
                self.cursor(anchor, 127);
            }
            Ok([
                32.,
                133. + (menu.character - menu.first_character) as f32 * 86.,
            ])
        } else {
            Ok(anchor)
        }
    }
    fn party_level(&mut self, level: u8, [x, y]: [f32; 2], width: f32) -> Result<()> {
        let label = self.stat_label("level", "Lv");
        // The level and its caption share five cells in both layouts.
        let label_width = if level >= 100 && label.chars().count() > 2 {
            self.fitted_width(label, width, width * 2.)?
        } else {
            width
        };
        self.text(label, [x, y], label_width, GOLD)?;
        self.number(u32::from(level), [x + width * 5., y], [width, 24.], WHITE)
    }

    fn party(
        &mut self,
        party: &resonance_events::party::Party,
        compact: bool,
        first: usize,
        statistics: Option<&resonance_content::menu_data::MenuData>,
        preview_vitals: Option<
            &std::collections::BTreeMap<resonance_content::characters::Key, [u16; 2]>,
        >,
    ) -> Result<()> {
        let visible = if compact {
            party.formation.len()
        } else {
            resonance_game::menu::VISIBLE_PARTY
        };
        for (index, id) in party.formation.iter().enumerate().skip(first).take(visible) {
            let member = party
                .member(id)
                .context("formation character is absent from party")?;
            let characters = self
                .library
                .catalogue::<resonance_content::characters::Entry>()?;
            let character_index = characters.resolve(id)?;
            let dual_weapon = member.battle_form().is_some()
                || characters.get(id)?.native_role
                    == Some(resonance_content::overworld::PartyCharacter::Lloyd);
            let [max_hp, max_tp] = match preview_vitals {
                Some(vitals) => *vitals.get(id).context("missing saved member vitals")?,
                None => member.maximum_vitals(),
            };
            let name = member
                .saved_name(self.font)
                .or_else(|| {
                    self.spec
                        .sprites
                        .names
                        .get(character_index)
                        .map(|name| name.as_str().into())
                })
                .context("missing menu party name")?;
            let [x, y, w, h] = if compact {
                let slot = index - first;
                [
                    120. + (slot / resonance_game::menu::VISIBLE_PARTY) as f32 * 255.,
                    60. + (slot % resonance_game::menu::VISIBLE_PARTY) as f32 * 79.,
                    245.,
                    69.,
                ]
            } else {
                [16., 85. + (index - first) as f32 * 86., 444., 77.]
            };
            let color = if compact {
                self.menu_color()
            } else {
                self.party_color(index)
            };
            self.colored_frame([x, y, w, h], false, color)?;
            self.portrait(member, [x + 16., y + if compact { 3. } else { 5. }])?;
            self.number(
                index as u32 + 1,
                [x + 16., y + if compact { 21. } else { 27. }],
                [16., 24.],
                if Some(id) == party.field_leader.as_ref() {
                    2
                } else if index < 4 {
                    WHITE
                } else {
                    DISABLED
                },
            )?;
            if Some(id) == party.field_leader.as_ref() {
                self.sprite(
                    self.spec.sprite(Sprite::Leader, 0)?,
                    [x, y - if compact { 2. } else { 0. }],
                );
            }
            if compact {
                self.text(&name, [x + 80., y + 2.], 16., WHITE)?;
                self.party_level(member.level, [x + 176., y + 2.], 12.)?;
                self.gauge(
                    false,
                    [x + 148., y + 26.],
                    [14., 20.],
                    member.hp,
                    max_hp,
                    Compact,
                )?;
                self.gauge(
                    true,
                    [x + 148., y + 46.],
                    [14., 20.],
                    member.tp,
                    max_tp,
                    Compact,
                )?;
            } else {
                self.text(&name, [x + 80., y], 24., WHITE)?;
                if let Some(data) = statistics {
                    let technique_type = if member.active_balance() > 0 {
                        &data.status_text()?.strike_type
                    } else {
                        &data.status_text()?.technical_type
                    };
                    self.text(technique_type, [x + 80., y + 26.], 16., WHITE)?;
                    let stats = self.stats.member(data, member);
                    for (row, columns) in [
                        [
                            (
                                if dual_weapon {
                                    "party_slash"
                                } else {
                                    "party_attack"
                                },
                                stats.slash,
                            ),
                            ("party_thrust", stats.thrust),
                        ],
                        [("party_defense", stats.defense), ("party_luck", stats.luck)],
                        [
                            ("party_evasion", stats.evasion),
                            ("party_accuracy", stats.accuracy),
                        ],
                    ]
                    .into_iter()
                    .enumerate()
                    {
                        for (col, (label, value)) in columns.into_iter().enumerate() {
                            if label == "party_thrust" && !dual_weapon {
                                continue;
                            }
                            let y = y + 2. + row as f32 * 24.;
                            self.stat_row(
                                data.label(label)?,
                                value.into(),
                                [x + 236. + col as f32 * 96., y],
                                x + 324. + col as f32 * 104.,
                                [16., 24.],
                            )?;
                        }
                    }
                    continue;
                }
                self.party_level(member.level, [x + 80., y + 50.], 16.)?;
                self.text(
                    menu_label(&self.spec.labels, "next")?,
                    [x + 204., y + 50.],
                    16.,
                    GOLD,
                )?;
                let next = self
                    .experience
                    .get(usize::from(member.level) + 1)
                    .copied()
                    .unwrap_or(member.experience)
                    .saturating_sub(member.experience);
                self.number(next, [x + 428., y + 50.], [16., 24.], WHITE)?;
                self.gauge(
                    false,
                    [x + 252., y + 2.],
                    [16., 24.],
                    member.hp,
                    max_hp,
                    Full,
                )?;
                self.gauge(
                    true,
                    [x + 252., y + 26.],
                    [16., 24.],
                    member.tp,
                    max_tp,
                    Full,
                )?;
                self.technique([x + 88., y + 26.], member.active_balance())?;
            }
        }
        Ok(())
    }

    fn party_controls(&mut self, menu: &Menu) -> Result<()> {
        let party = &menu
            .checkpoint
            .as_ref()
            .context("party menu has no checkpoint")?
            .progress()
            .party;
        let labels = &menu
            .resources
            .as_ref()
            .context("party menu data is missing")?
            .data
            .presentation
            .labels;
        if let Some(origin) = menu.swap_character {
            let id = &party.formation[origin];
            self.number(
                origin as u32 + 1,
                [32., 34.],
                [16., 24.],
                if Some(id) == party.field_leader.as_ref() {
                    2
                } else if origin < 4 {
                    WHITE
                } else {
                    DISABLED
                },
            )?;
            self.portrait(
                party
                    .member(id)
                    .context("swap character is absent from party")?,
                [32., 14.],
            )?;
            self.text(
                menu_label(labels, "party_swap_target")?,
                [112., 34.],
                24.,
                WHITE,
            )?;
        } else {
            let width = self
                .text_width(menu_label(labels, "party_leader")?, 24.)?
                .max(self.text_width(menu_label(labels, "party_swap")?, 24.)?);
            let x = 588. - width;
            for (label, button, y, color) in [
                (
                    "party_leader",
                    if party.leader_locked { 5 } else { 6 },
                    20.,
                    if party.leader_locked { DISABLED } else { WHITE },
                ),
                ("party_swap", 12, 48., WHITE),
            ] {
                self.button(button, [x, y])?;
                self.text(menu_label(labels, label)?, [x + 24., y], 24., color)?;
            }
        }
        Ok(())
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

impl Drawing<'_> {
    fn battle_tech(&mut self, page: resonance_game::menu::techniques::Page<'_>) -> Result<()> {
        self.opacity = 255;
        self.shade(self.screen);
        self.plane = 1;
        let anchor = self.techniques_page(page)?;
        self.tech_cursors_page(page);
        let modal = matches!(
            page.state.focus,
            TechFocus::CannotForget | TechFocus::Forget { .. }
        );
        let alpha = if modal { 127 } else { 255 };
        self.cursor_trail(anchor, alpha);
        if let Some(anchor) = self.tech_popup_page(page)? {
            self.cursor_trail(anchor, 255);
        }
        Ok(())
    }
}
