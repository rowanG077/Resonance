//! Party HUD composed on bitmap UI surfaces.
use super::*;
use crate::battle::Notice;
use resonance_battle::{Activity, ActorId, BattleFrame, Side};
use resonance_content::{Required, battle_ui::Art, input::StandardAction};
use std::collections::BTreeMap;
use symphonia_constants::PartyCharacterId as Character;

fn hide_hud(frame: &BattleFrame) -> bool {
    frame.summon.as_ref().is_some_and(|s| s.hide_hud)
        || frame
            .enemy_presentation
            .as_ref()
            .is_some_and(|s| s.hide_hud)
}
fn show_combat_indicators(frame: &BattleFrame) -> bool {
    frame.recognized_result.is_none()
        && frame
            .enemy_presentation
            .as_ref()
            .is_none_or(|scene| !scene.hide_combat_indicators)
}

const CONTROLLER_COLORS: [[u8; 4]; 4] = [
    [128, 64, 64, 255],
    [64, 64, 128, 255],
    [64, 128, 64, 255],
    [128, 128, 64, 255],
];

const HOURGLASS_FLASH_STEP: u8 = 16;
const HOURGLASS_FLASH_RISE: u8 = u8::MAX.div_ceil(HOURGLASS_FLASH_STEP);
const HOURGLASS_FLASH_PEAK: u8 = 6;
const HOURGLASS_FLASH_DURATION: u8 = 2 * HOURGLASS_FLASH_RISE + HOURGLASS_FLASH_PEAK - 1;

#[path = "battle_ui/layers.rs"]
mod layers;
use layers::{Depth, HudLayer, Palette, UiLayers};

pub(super) fn game_over_depth() -> f32 {
    Depth::GameOver.value()
}

pub(super) fn menu_depth() -> f32 {
    Depth::Menus.value()
}

#[path = "battle_ui/combat.rs"]
mod combat;
#[path = "battle_ui/combat_numbers.rs"]
mod combat_numbers;
#[path = "battle_ui/command_strip.rs"]
mod command_strip;
#[path = "battle_ui/cutin.rs"]
mod cutin;
#[cfg(test)]
#[path = "battle_ui/fixtures.rs"]
mod fixtures;
#[path = "battle_ui/items.rs"]
mod items;
#[path = "battle_ui/meters.rs"]
mod meters;
#[path = "battle_ui/notice.rs"]
mod notice;
#[path = "battle_ui/overlays.rs"]
mod overlays;
#[path = "battle_ui/party.rs"]
mod party;
#[path = "battle_ui/results.rs"]
mod results;
#[path = "battle_ui/ribbons.rs"]
mod ribbons;
pub(crate) use ribbons::Input as RibbonInput;
#[path = "battle_ui/text.rs"]
mod text;
#[path = "battle_ui/unison.rs"]
mod unison;
/// Prepared enemy-group artwork; loaded before the battle's GPU warmup.
#[derive(Clone)]
pub(crate) struct EnemyHud {
    pub actor: ActorId,
    pub group: u8,
    pub name: String,
    pub icon: Option<EnemyIcon>,
}

impl EnemyHud {
    fn alive(&self, frame: &BattleFrame) -> bool {
        let actor = &frame.actors[self.actor];
        actor.available() && actor.hp > 0
    }
}

#[derive(Clone)]
pub(crate) struct EnemyIcon {
    texture: resonance_content::font::UiTexture,
    roster_uv: [f32; 4],
    notice_uv: [f32; 4],
}

impl EnemyIcon {
    pub(crate) fn prepare(
        page: &resonance_content::battle_effect::EffectImage,
        bytes: &[u8],
    ) -> Result<Self> {
        page.validate()?;
        let [w, h] = page.size;
        (w >= 32 && h >= 32).require("enemy HUD icon is too small")?;
        // The roster uses the first 32×32 logical units. Action notices use
        // the entire page, even when a replacement changes its resolution.
        let [width, height] = if page.region.is_some() {
            resonance_formats::texture::dimensions(bytes)?
        } else {
            page.size
        };
        let [x, y, dx, dy] = page.region.unwrap_or([0, 0, w, h]).map(|v| v as f32);
        Ok(Self {
            texture: resonance_content::font::UiTexture {
                path: page.path.clone(),
                width,
                height,
            },
            roster_uv: [x, y, x + dx * 32. / w as f32, y + dy * 32. / h as f32],
            notice_uv: [x, y, x + dx, y + dy],
        })
    }
}

fn enemy_group_count(enemies: &[EnemyHud]) -> usize {
    enemies
        .iter()
        .map(|enemy| usize::from(enemy.group) + 1)
        .max()
        .unwrap_or(0)
}

/// One committed visit and its displayed pose. Every HUD pass sees the same
/// command owner, character roster, actor anchors and interpolation clocks.
#[derive(Clone, Copy)]
pub(crate) struct HudInput<'a> {
    pub projection: Option<crate::battle::ScreenProjection>,
    pub committed: &'a BattleFrame,
    pub frame: &'a BattleFrame,
    pub characters: &'a [resonance_content::characters::Key],
    pub markers: &'a [ActorMarkers],
    pub command: Option<&'a resonance_game::battle::command::Frame>,
    pub time: HudTime<'a>,
}

impl<'a> HudInput<'a> {
    pub(crate) fn new(frame: &'a BattleFrame) -> Self {
        Self {
            frame,
            committed: frame,
            projection: crate::battle::ScreenProjection::new(frame),
            characters: &[],
            markers: &[],
            command: None,
            time: default(),
        }
    }

    fn party(&self) -> impl Iterator<Item = (usize, &'a resonance_battle::ActorFrame)> + Clone {
        self.frame
            .actors
            .iter()
            .enumerate()
            .filter(|(_, actor)| actor.side == Side::Party)
    }

    fn marker_visible(&self, index: usize) -> bool {
        let actor = &self.frame.actors[index];
        actor.available()
            && actor.hp > 0
            && !self
                .frame
                .models
                .iter()
                .any(|m| m.actor.index() == index && !m.visible)
    }

    fn command_target(self) -> Option<(ActorId, ActorId)> {
        let command = self.command?;
        Some((command.actor, command.view.target()?))
    }

    pub(crate) fn inspection_target(self) -> Option<ActorId> {
        if self.frame.recognized_result.is_some() {
            return None;
        }
        let (_, target) = if self.command.is_some() {
            self.command_target()?
        } else {
            manual_target(self.frame)?
        };
        Some(target)
    }
}

fn manual_target(frame: &BattleFrame) -> Option<(ActorId, ActorId)> {
    let owner = frame.target_selector?;
    Some((owner, frame.actors.get(owner.index())?.target?))
}

#[derive(Clone, Copy, Default)]
pub(crate) struct ActorMarkers {
    pub queued: bool,
    pub target: Option<[f32; 3]>,
    pub presented_target: Option<[f32; 3]>,
    pub head: Option<[f32; 3]>,
    pub effect_tick: u16,
}

#[derive(Resource)]
pub(crate) struct Artwork {
    resolution: crate::Resolution,
    art: Art,
    ui: UiLayers,
    canvas: Option<DrawList>,
    font: std::sync::Arc<BitmapFont>,
    dialogue: std::sync::Arc<DialogueArt>,
    session: std::sync::Arc<resonance_content::session::SessionData>,
    pub(crate) windows: menu::MenuArtwork,
    pub(crate) settings: resonance_content::menu_data::CustomizeSettings,
    results: Option<results::Results>,
    spoken_line: Option<results::SpokenLine>,
    notices: notice::Notices,
    labels: BTreeMap<ActorId, overlays::ActorLabel>,
    tp_warnings: BTreeMap<ActorId, overlays::TpWarning>,
    combat: combat::Hud,
    numbers: combat_numbers::Numbers,
    scan: Option<items::Scan>,
    hourglass_remaining: u16,
    hourglass_flash_age: Option<u8>,
    unison: unison::State,
    cutin: cutin::State,
    command_motion: command_strip::Motion,
    ribbon_motion: ribbons::State,
    pending_images: Vec<PendingImage>,
}

struct PendingImage {
    image: Handle<Image>,
    required: bool,
}

pub(crate) type TransitionPrediction<'a> = (&'a crate::battle::prediction::Endpoint, f32);

#[derive(Clone, Copy, Default)]
pub(crate) struct HudTime<'a> {
    pub tick: u32,
    pub viewer: Option<&'a crate::menu_scene::Viewer>,
    pub next: Option<&'a crate::battle::prediction::Endpoint>,
    pub visit: f32,
    pub update: f32,
    pub feedback: f32,
}

fn hit_feedback_time<T>(clock: resonance_battle::BattleClock, visit: T, feedback: T) -> T {
    if clock == resonance_battle::BattleClock::DefeatHold {
        visit
    } else {
        feedback
    }
}

impl HudTime<'_> {
    fn hit_feedback(self) -> f32 {
        self.next.map_or(self.feedback, |next| {
            hit_feedback_time(next.frame.clock, self.visit, self.feedback)
        })
    }
}

fn prompt(
    windows: &menu::MenuArtwork,
    keymap: &resonance_content::input::Keymap,
    action: StandardAction,
    pressed: bool,
) -> [f32; 4] {
    glyph_uv(crate::input_icons::action_rect_state(
        windows.input_atlas(),
        keymap,
        action,
        pressed,
        windows.prompt_device(),
    ))
}

fn character_role(
    session: &resonance_content::session::SessionData,
    key: &resonance_content::characters::Key,
) -> Result<Option<Character>> {
    Ok(session
        .catalogue::<resonance_content::characters::Entry>()?
        .get(key)?
        .native_role)
}

impl Artwork {
    pub(crate) fn displayed_vitals(&self, actor: usize) -> Option<[i32; 2]> {
        self.numbers
            .actors
            .get(actor)
            .and_then(|numbers| numbers.vitals)
    }

    pub(crate) fn party_portrait(
        &self,
        frame: &BattleFrame,
        actor: usize,
        future: Option<(&resonance_battle::ActorFrame, f32)>,
    ) -> party::Portrait {
        party::portrait(
            &frame.actors[actor],
            frame.victory_results_active,
            self.numbers.presentation_tick,
            future,
        )
    }

    /// Build surfaces from the artwork and menu catalogue admitted by battle preparation.
    #[expect(
        clippy::too_many_arguments,
        reason = "Preparation borrows independently owned content and runtime resources."
    )]
    pub fn load(
        art: Art,
        session: std::sync::Arc<resonance_content::session::SessionData>,
        read: impl Fn(&str) -> Result<Vec<u8>>,
        enemies: &[EnemyHud],
        stack_enemies: bool,
        server: &AssetServer,
        image_assets: &mut Assets<Image>,
        diagnostics: &resonance_content::diagnostics::Diagnostics,
        resident: &Resident,
    ) -> Result<Self> {
        let [white, nearest] = resident.images(image_assets);
        let library = &session.namespace;
        let skin = menu::Skin::read(library, &read, server)?;
        let font = skin.font.clone();
        let dialogue = skin.dialogue.clone();
        art.validate_required_dialogue(&font)?;
        command_strip::validate_font(&art.commands, &font)?;
        for enemy in enemies {
            font.validate_text(&enemy.name)?;
        }
        art.font.validate_text("XX +0123456789.")?;
        let inputs = &skin.inputs;
        let mut textures = BTreeMap::new();
        let mut load_image = |path: String, repeat, required| {
            let pending = textures
                .entry((path, repeat))
                .or_insert_with_key(|(path, repeat)| PendingImage {
                    image: menu::menu_image(server, path.clone(), *repeat),
                    required: false,
                });
            pending.required |= required;
            pending.image.clone()
        };
        let mut font_layer = |font: &BitmapFont| {
            let image = load_image(font.texture.clone(), false, true);
            // Bitmap glyphs retain pixel-center lookups under MSAA.
            Surface::new(image, [font.width, font.height])
        };
        let mut palette = Palette {
            nearest,
            solid: Surface::sprite(white, [1; 2]),
            font: font_layer(&art.font),
            main_font: font_layer(&font),
            prompt: Surface::sprite(inputs.image.clone(), inputs.atlas.size),
            load: &mut load_image,
        };
        let ui = UiLayers::load(&mut palette, &art, enemies);
        let combat = combat::Hud::load(&art, enemies, stack_enemies, &mut palette)?;
        let mut pending_images: Vec<_> = textures.into_values().collect();
        pending_images.push(PendingImage {
            image: inputs.image.clone(),
            required: true,
        });
        let windows = menu::MenuArtwork::load(
            &read,
            library,
            diagnostics,
            (skin, Some(&ui.results[1].material)),
            (server, resident),
        )?;
        Ok(Self {
            resolution: Default::default(),
            art,
            ui,
            canvas: None,
            font,
            dialogue,
            session,
            windows,
            settings: Default::default(),
            results: None,
            spoken_line: None,
            notices: Default::default(),
            labels: BTreeMap::new(),
            tp_warnings: BTreeMap::new(),
            combat,
            numbers: Default::default(),
            scan: None,
            hourglass_remaining: 0,
            hourglass_flash_age: None,
            unison: Default::default(),
            cutin: Default::default(),
            command_motion: Default::default(),
            ribbon_motion: Default::default(),
            pending_images,
        })
    }

    /// Complete the same required image checks before the HUD enters GPU warmup.
    pub(crate) fn images_ready(
        &mut self,
        server: &AssetServer,
        images: &mut Assets<Image>,
        diagnostics: &resonance_content::diagnostics::Diagnostics,
    ) -> Result<bool> {
        let mut pending = Vec::new();
        let mut omitted = Vec::new();
        for image in self.pending_images.drain(..) {
            match crate::field_view::image_ready(server, images, &image.image) {
                Ok(true) => {}
                Ok(false) => pending.push(image),
                Err(error) if image.required => return Err(error),
                Err(error) => {
                    diagnostics.report("optional battle HUD artwork", error)?;
                    omitted.push(image.image);
                }
            }
        }
        self.pending_images = pending;
        if !omitted.is_empty() {
            // Cut-ins are optional only during boot prewarming. A live
            // encounter still requires its selected portrait.
            self.cutin
                .layers
                .retain(|_, layer| !omitted.contains(&layer.material.source));
            for (portrait, layer) in self.art.portraits.iter_mut().zip(&self.ui.portraits) {
                if omitted.contains(&layer.material.source) {
                    *portrait = None;
                }
            }
            for layer in self.layers_mut() {
                layer.omitted |= omitted.contains(&layer.material.source);
            }
        }
        Ok(self.pending_images.is_empty())
    }

    /// Call before activation; the scene loader owns GPU readiness and warmup.
    pub fn prepare(&mut self, commands: &mut Commands, resolution: crate::Resolution) {
        self.resolution = resolution;
        self.canvas.get_or_insert_with(|| {
            self.windows
                .resident()
                .and_then(|r| r.0.lock().unwrap().hud_canvas.clone())
                .unwrap_or_else(|| DrawList::new(commands, menu::DepthBand::Battle.layers()))
        });
        self.windows.prepare_windows(resolution);
    }

    pub(super) fn surfaces(&self) -> impl Iterator<Item = &Surface> {
        self.layers().map(|layer| &layer.material)
    }

    pub(crate) fn publish(&self, commands: &mut Commands) -> Result<()> {
        self.canvas
            .as_ref()
            .context("battle HUD was not prepared")?
            .paint(commands, |draw| {
                for layer in self.layers() {
                    draw(layer.depth, &layer.material, layer);
                }
            });
        Ok(())
    }

    fn layers(&self) -> impl Iterator<Item = &HudLayer> {
        self.ui
            .iter()
            .chain(&self.combat.layers)
            .chain(self.cutin.layers.values())
            .filter(|layer| !layer.omitted)
    }
    fn layers_mut(&mut self) -> impl Iterator<Item = &mut HudLayer> {
        self.ui
            .iter_mut()
            .chain(&mut self.combat.layers)
            .chain(self.cutin.layers.values_mut())
    }
    pub fn entities(&self) -> impl Iterator<Item = Entity> + '_ {
        self.canvas
            .iter()
            .map(|pass| pass.entity)
            .chain(self.windows.entities())
    }

    /// Model visibility intentionally does not hide this separate HUD pass.
    pub fn render(
        &mut self,
        input: HudInput,
        inspection: Option<(ActorId, [f32; 3])>,
        commands: &mut Commands,
    ) -> Result<()> {
        let HudInput {
            committed,
            frame,
            time,
            ..
        } = input;
        if hide_hud(frame) {
            self.hide_for_event(commands);
            // Boss introductions hide the combat HUD, but keep the spoken line.
            // Without a results page these layers contain only its caption.
            if self.spoken_line.is_some() && self.results.is_none() {
                self.render_results(time.feedback, commands)?;
            }
            return Ok(());
        }
        self.render_party(input)?;
        self.render_results(time.feedback, commands)?;
        self.render_overlays((committed, frame), time)?;
        if self.results.is_some() {
            layers::clear(&mut self.ui.numbers);
        } else {
            self.render_numbers(input)?;
        }
        self.render_notices(frame, input.characters, time.feedback)?;
        self.combat.draw(input, &self.art)?;
        self.render_scan(input, inspection, commands)?;
        self.render_unison_attack(input)?;
        self.cutin.render(time.update);
        Ok(())
    }

    pub(crate) fn render_command_page(
        &mut self,
        page: resonance_game::battle::command::Page<'_>,
        core: &resonance_battle::Battle,
        time: HudTime,
        commands: &mut Commands,
    ) -> Result<()> {
        if !page.themed_editor() {
            return self.windows.render_commands(
                Some(page.script),
                Some(&self.settings),
                time.tick,
                commands,
            );
        };
        use resonance_game::battle::command::View;
        let candidate = page.candidate;
        let future = time
            .next
            .and_then(|n| n.menu.as_deref())
            .filter(|n| n.command.actor == page.frame.actor);
        let [current, next] =
            [Some(page.frame), future.map(|n| &n.command)].map(|command| -> Result<_> {
                let Some(command) = command else {
                    return Ok(None);
                };
                let page = match &command.view {
                    View::Inventory(list, _) => {
                        return Ok(Some(menu::BattlePage::Items(list, &self.session.rules)));
                    }
                    View::Editor(page) => *page,
                    _ => return Ok(None),
                };
                let Some(menu) = candidate.editor().filter(|m| m.page() == page) else {
                    return Ok(None);
                };
                Ok(Some(menu::BattlePage::Editor(
                    menu,
                    candidate.editor_roster(&command.connected, core)?,
                )))
            });
        let (command, editor) = page.layers();
        self.windows.render_battle_page_with_script(
            current?.context("missing shared battle page")?,
            next?.map(|p| (p, time.visit)),
            &self.settings,
            time.tick,
            menu::BattleScripts {
                viewer: time.viewer,
                command,
                editor,
                next_editor: future.and_then(|n| n.editor.as_ref()),
            },
            commands,
        )
    }

    pub(crate) fn render_ribbons(
        &mut self,
        frame: &BattleFrame,
        input: RibbonInput,
        preset_name: Option<&str>,
    ) -> Result<()> {
        layers::paint(&mut self.ui.ribbons, |ribbons| {
            if hide_hud(frame) {
                return Ok(());
            }
            self.ribbon_motion.draw(
                input,
                &self.font,
                &self.combat.enemies,
                frame,
                preset_name.unwrap_or(&self.art.captions.cancel_orders),
                self.resolution.ui_rect(),
                ribbons,
            )
        })
    }

    pub(crate) fn load_event_dialogue(
        &self,
        files: &resonance_content::prepared::Files,
        images: &mut Assets<Image>,
        formats: bevy::image::CompressedImageFormats,
    ) -> Result<DialogueOverlay> {
        if let Some(resident) = self.windows.resident()
            && let Some(dialogue) = &resident.0.lock().unwrap().dialogue
        {
            return Ok(dialogue.clone());
        }
        DialogueOverlay::load(&self.dialogue, &self.font, files, images, formats)
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn render_event_dialogue(
        &self,
        overlay: &mut DialogueOverlay,
        world: &resonance_events::GameWorld,
        dialogue: &BTreeMap<u8, DialoguePlayer>,
        frame: &BattleFrame,
        next: Option<(&crate::battle::prediction::Endpoint, f32)>,
        resolution: crate::Resolution,
        commands: &mut Commands,
    ) -> Result<()> {
        let future = if let Some((endpoint, alpha)) = next
            && let Some(event) = &endpoint.event
            && event.events.tick() == world.tick.wrapping_add(1)
        {
            let continuous = crate::battle::continuous_camera(frame, &endpoint.frame).is_some();
            Some(DialogueEndpoint {
                players: &event.dialogue,
                camera: continuous
                    .then(|| DialogueCamera::battle(&event.events.world, &endpoint.frame))
                    .transpose()?,
                alpha,
            })
        } else {
            None
        };
        self.windows.dialogue_style(world, resolution).render(
            overlay,
            world,
            dialogue,
            DialogueCamera::battle(world, frame)?,
            future,
            world.tick,
            // Battle dialogue uses a fixed attachment height plus scripted offsets.
            &BTreeMap::new(),
            commands,
        )
    }

    pub(crate) fn hide_for_event(&mut self, commands: &mut Commands) {
        for layer in self.layers_mut() {
            layer.clear();
        }
        self.windows.clear_page(commands);
    }

    pub(crate) fn set_prompt_device(&mut self, device: crate::input_icons::PromptDevice) -> bool {
        self.windows.set_prompt_device(device)
    }

    fn next_flash_age(&self, remaining: u16) -> Option<u8> {
        if remaining > self.hourglass_remaining {
            return Some(0);
        }
        self.hourglass_flash_age
            .map(|age| age + 1)
            .filter(|&age| age < HOURGLASS_FLASH_DURATION)
    }

    pub fn render_transition(
        &mut self,
        frame: Option<&resonance_battle::TransitionFrame>,
        victory_fade: bool,
        letterbox: u16,
        prediction: Option<TransitionPrediction<'_>>,
    ) -> Result<()> {
        let flash_at = |age| {
            let peak_end = HOURGLASS_FLASH_RISE + HOURGLASS_FLASH_PEAK;
            resonance_battle::TransitionFrame {
                color: [255; 3],
                wipe: None,
                alpha: if age < HOURGLASS_FLASH_RISE {
                    age * HOURGLASS_FLASH_STEP
                } else if age < peak_end {
                    255
                } else {
                    255 - (age - peak_end + 1) * HOURGLASS_FLASH_STEP
                },
            }
        };
        let flash = self.hourglass_flash_age.map(flash_at);
        // Event, summon and departure fades retain ownership of the screen.
        let frame = frame.or(flash.as_ref());
        let rgba = |frame: &resonance_battle::TransitionFrame| {
            let [r, g, b] = frame.color;
            Vec4::from_array([r, g, b, frame.alpha].map(f32::from)) / 255.
        };
        let mut cover = frame.map(rgba);
        let mut letterbox = f32::from(letterbox);
        if let Some((next, alpha)) = prediction {
            let flash = self
                .next_flash_age(next.frame.hourglass_remaining)
                .map(flash_at);
            let future = next.cover.as_ref().or(flash.as_ref());
            let same_color = frame.zip(future).is_none_or(|(a, b)| a.color == b.color);
            if same_color {
                cover = match (cover, future.map(rgba)) {
                    (Some(a), Some(b)) => Some(a.lerp(b, alpha)),
                    (Some(mut a), None) => {
                        a.w *= 1. - alpha;
                        Some(a)
                    }
                    (None, Some(mut b)) => {
                        b.w *= alpha;
                        Some(b)
                    }
                    _ => None,
                };
            }
            let future_height = next
                .frame
                .enemy_presentation
                .as_ref()
                .map_or(0, |opening| opening.letterbox);
            letterbox += (f32::from(future_height) - letterbox) * alpha;
        }
        let layer = &mut self.ui.transition;
        // Technical Smash keeps its own fade over the white victory transition.
        let depth = if victory_fade {
            Depth::VictoryFade
        } else {
            Depth::Transition
        };
        layer.depth = depth.value();
        layer.clear();
        if letterbox != 0. {
            let [left, top, right, bottom] = self.resolution.ui_rect();
            let height = letterbox.min((bottom - top) * 0.5);
            for bounds in [
                [left, top, right, top + height],
                [left, bottom - height, right, bottom],
            ] {
                layer.quad(bounds, [0.5; 4], [0., 0., 0., 1.]);
            }
        }
        if let Some(wipe) = frame
            .filter(|frame| frame.alpha != 0)
            .and_then(|frame| frame.wipe.as_ref())
        {
            let [left, top, right, bottom] = self.resolution.ui_rect();
            let row_height = (bottom - top) / 480.;
            for (row, offset) in wipe.offsets.iter().enumerate() {
                let width = f32::from(wipe.progress.saturating_sub(*offset));
                if width > 0. {
                    let y = top + row as f32 * row_height;
                    // Rows fade to clear at the moving endpoint, even offscreen.
                    let end = left + width / 640. * (right - left);
                    let solid = [0., 0., 0., 1.];
                    layer.gradient(
                        [left, y, end, y + row_height],
                        [0.5; 4],
                        [solid, [0.; 4], [0.; 4], solid],
                        0.,
                    );
                }
            }
        }
        if let Some(color) = cover.filter(|color| color.w > 0.) {
            layer.quad(self.resolution.ui_rect(), [0.5; 4], color.to_array());
        }
        Ok(())
    }

    pub fn despawn(self, world: &mut World) {
        for entity in self.entities() {
            resident::retire(world, entity);
        }
    }
}

fn hud_color(color: [u8; 4]) -> [f32; 4] {
    std::array::from_fn(|channel| {
        f32::from(color[channel]) / 255. * if channel == 3 { 1. } else { 2. }
    })
}

impl Artwork {
    /// Consume a completed update once. Drawing never ages feedback.
    pub fn advance(&mut self, frame: &BattleFrame, paused: bool) -> Result<()> {
        // The screen flash keeps running during command/target holds and after time stop ends.
        self.hourglass_flash_age = self.next_flash_age(frame.hourglass_remaining);
        self.hourglass_remaining = frame.hourglass_remaining;
        let elapsed = u32::from(!paused);
        self.cutin.advance(frame)?;
        self.advance_scan(frame, elapsed);
        self.advance_results(elapsed);
        self.numbers.advance(frame, elapsed);
        self.combat.advance(frame, elapsed)?;
        self.notices.advance(frame, elapsed);
        self.advance_labels(frame.clock, elapsed);
        overlays::advance_tp_warnings(&mut self.tp_warnings, frame, elapsed)?;
        overlays::apply_labels(&mut self.labels, &self.art.captions, frame)
    }

    pub fn overlay_request(
        &mut self,
        kind: resonance_game::battle::lifecycle::Request,
    ) -> Result<()> {
        use resonance_game::battle::lifecycle::Request::*;
        match kind {
            DefeatNotice => {
                self.notices.outcome = Some((resonance_battle::BattleResult::Defeat, 0))
            }
            EscapeNotice => {
                self.notices.outcome = Some((resonance_battle::BattleResult::Escaped, 0))
            }
            // Scene transitions and prepared effects own these outcomes.
            VictoryBanner => {}
            _ => anyhow::bail!("request is not a battle overlay"),
        }
        Ok(())
    }
    fn render_overlays(
        &mut self,
        frames: (&BattleFrame, &BattleFrame),
        time: HudTime,
    ) -> Result<()> {
        layers::paint(&mut self.ui.labels, |[panel, text]| {
            let next = time.next.map(|n| (&n.frame, time.visit));
            for (&owner, label) in &self.labels {
                let Some(projected) =
                    overlays::project_anchor(frames, next, |_| Some(label.position))
                else {
                    continue;
                };
                label.draw(
                    &self.art,
                    if time
                        .next
                        .is_some_and(|n| label.runs_during_hold(owner, n.frame.clock))
                    {
                        time.visit
                    } else {
                        time.feedback
                    },
                    projected,
                    panel,
                    text,
                )?;
            }
            for (&actor, warning) in &self.tp_warnings {
                let Some(projected) = overlays::project_anchor(frames, next, |frame| {
                    Some(frame.actors.get(actor.index())?.condition_label_origin())
                }) else {
                    continue;
                };
                warning.draw(&self.art.font, &self.art.captions.tp, projected, text)?;
            }
            Ok(())
        })
    }
}

#[cfg(test)]
pub(super) fn test_tiled_surface(image: Handle<Image>, size: [u32; 2]) -> Surface {
    Surface::sprite(image, size)
}

#[cfg(test)]
use fixtures::{test_artwork, test_artwork_with};

#[test]
#[ignore = "requires current font publications; CPU only"]
fn required_fonts_decode_before_hud_activation() -> Result<()> {
    let root = fixtures::asset_root();
    let read = |path: &str| Ok(std::fs::read(root.join(path))?);
    let decode = |font: &BitmapFont, read: &dyn Fn(&str) -> Result<Vec<u8>>| {
        ui_image(
            &font.texture,
            [font.width, font.height],
            false,
            bevy::image::CompressedImageFormats::NONE,
            &read,
        )
    };
    for mut font in [fixtures::battle_font()?, fixtures::dialogue_font()?] {
        decode(&font, &read)?;
        assert!(decode(&font, &|_| anyhow::bail!("missing font")).is_err());
        assert!(decode(&font, &|_| Ok(b"invalid image".to_vec())).is_err());
        // Authored coordinates may differ from stored image resolution.
        font.width += 1;
        decode(&font, &read)?;
    }
    use resonance_content::{battle_ui::document::FONT, diagnostics::Diagnostics};
    use serde_json::{Value, json};
    let diagnostics = Diagnostics::new(true);
    let load = |edit: &dyn Fn(&mut Value)| test_artwork_with(FONT, edit, &diagnostics);
    assert!(load(&|font| font["texture"] = json!("ui/dialogue.jsonc")).is_err());
    let _ = load(&|font| font["width"] = json!(font["width"].as_u64().unwrap() + 1))?;
    for character in ['X', 'V', 'F'] {
        let missing = load(&|font| {
            let mut bitmap: BitmapFont = serde_json::from_value(font.clone()).unwrap();
            bitmap.glyphs.remove(&character).unwrap();
            *font = serde_json::to_value(bitmap).unwrap();
        });
        let error = missing
            .err()
            .with_context(|| format!("HUD admitted a font missing required glyph {character:?}"))?;
        assert!(
            error
                .to_string()
                .contains(&format!("glyph {character:?} was not prepared"))
        );
    }
    Ok(())
}
