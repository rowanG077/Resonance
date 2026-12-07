use super::*;
use crate::test_support::TestApp;
use resonance_content::menu_data::ItemView;
use resonance_events::input::Button;
use resonance_game::menu::{
    Resources,
    script::{Catalog, Draw, UiState, paint},
};
use std::sync::Arc;

pub(super) use crate::menu_fixture::{inputs, tap};

fn stock_paint(screen: &str) -> Result<resonance_game::menu::script::Paint> {
    let key = resonance_content::menu_screen::Key::new(screen)?;
    Catalog::stock()?.screens[&key]
        .paint
        .clone()
        .context("missing stock paint task")
}

pub(super) fn walk(field: &mut FieldSession, buttons: &[Button], wait: usize) -> Result<()> {
    inputs(buttons, wait).try_for_each(|input| field.step(input))
}

pub(super) fn press(menu: &mut Menu, buttons: &[Button], wait: usize) -> Result<()> {
    for input in inputs(buttons, wait) {
        menu.step(input);
        if let Some(error) = menu.take_failure() {
            return Err(error);
        }
    }
    Ok(())
}

// Exercise stock paint programs with no cooked textures or font. A battle
// inventory can read item data but must never depend on a field session.
#[derive(Default)]
pub(super) struct Observed {
    pub cursors: Vec<[i32; 3]>,
    pub trails: Vec<[i32; 5]>,
    pub lines: Vec<f32>,
    pub offsets: Vec<[i32; 2]>,
    pub bonuses: Vec<(String, i32)>,
}
#[derive(Default)]
pub(super) struct Probe<'a> {
    owner: Owner<'a>,
    pub prediction: Option<Interpolation<'a>>,
    strings: symphonia_script::stdlib::TextStore,
    plane: i32,
    opacity: i32,
    shift: f32,
    output: Observed,
}

impl<'a> Probe<'a> {
    pub fn field(menu: &'a Menu) -> Self {
        Self {
            owner: Owner::Menu(menu),
            ..Default::default()
        }
    }

    pub fn interpolating(owner: Owner<'a>, other: &'a UiState, reverse: bool) -> Self {
        Self {
            owner,
            prediction: Some(Interpolation {
                other,
                alpha: 0.5,
                reverse,
            }),
            ..Default::default()
        }
    }

    pub fn run(mut self, ui: &UiState, screen: Page) -> Result<Observed> {
        stock_paint(screen.screen())?.run(ui, &mut self)?;
        Ok(self.output)
    }
}
impl paint::query::View for Probe<'_> {
    fn frame(&mut self) -> Result<paint::query::Frame> {
        Ok(paint::query::Frame {
            battle: self.owner.is_battle(),
            opacity: self.opacity,
            ..Default::default()
        })
    }
    fn item_text(&mut self, _: i32) -> Result<paint::query::ItemText> {
        Ok(Default::default())
    }
    fn rich_text(&mut self, source: paint::query::RichText) -> Result<i32> {
        anyhow::ensure!(
            matches!(source, paint::query::RichText::GroupPrompt),
            "unexpected rich text"
        );
        Ok(0)
    }
    fn sprite_size(&mut self, _: i32, _: i32) -> Result<paint::query::SpriteSize> {
        Ok(Default::default())
    }
}

impl paint::Canvas for Probe<'_> {
    fn text_store(&mut self) -> Option<&mut symphonia_script::stdlib::TextStore> {
        Some(&mut self.strings)
    }
    fn caption_override(&self, key: &str) -> Option<String> {
        Some(key.to_owned())
    }
    fn prediction(&self) -> Option<Interpolation<'_>> {
        self.prediction
    }
    fn scene(&self) -> Owner<'_> {
        self.owner
    }
    fn draw(&mut self, cmd: Draw) -> Result<()> {
        use paint_art::Cursor;
        match cmd {
            Draw::Cursor([x, y], style) => {
                let (x, y) = (x as i32, y as i32);
                let alpha = match style {
                    Cursor::Animated => 255,
                    Cursor::Fixed(a) => a,
                    Cursor::Trail(a) => {
                        self.output
                            .trails
                            .push([x, y, a.into(), self.plane, self.opacity]);
                        a
                    }
                };
                self.output.cursors.push([x, y, alpha.into()]);
            }
            Draw::Text {
                text,
                at: [x, y],
                size,
                color,
            } => {
                if x == 72. && size == [16., 24.] {
                    self.output.lines.push(y + self.shift);
                }
                if text.starts_with('+') {
                    self.output.bonuses.push((text, color as i32));
                }
            }
            Draw::EndClip => self.shift = 0.,
            _ => {}
        }
        Ok(())
    }
    fn call(&mut self, op: paint::Operation) -> Result<i32> {
        use paint::Operation::*;
        let float = |bits| f32::from_bits(bits as u32);
        match op {
            Plane([n]) => self.plane = n,
            Opacity([a]) => self.opacity = a,
            Scroll([_, _, dy]) => self.shift = float(dy),
            HeadingMark([x, y, _]) | Offset([x, y]) => {
                self.output.offsets.push([float(x) as i32, float(y) as i32])
            }
            _ => {}
        }
        Ok(0)
    }
}

impl<'a> Drawing<'a> {
    /// Menus under test may have just opened. Prime a copy to retain their
    /// configured UI state while resolving the actual paint task.
    pub(super) fn paint_menu_test(&mut self, menu: &'a Menu) -> Result<()> {
        let mut frame = if let Some(frame) = menu.script_frame() {
            frame.clone()
        } else {
            let mut initial = menu.clone();
            initial.prime_page()?;
            initial
                .script_frame()
                .context("missing initial menu frame")?
                .clone()
        };
        frame.ui = menu.ui.clone();
        Canvas::new(self, &frame, Owner::Menu(menu)).run()
    }
}

pub(super) use crate::test_support::Overlay as Mod;
impl Mod {
    pub(super) fn fixture(&self) -> Result<Fixture> {
        Fixture::load_with_mods(&[self.path()])
    }
}

#[derive(Clone)]
pub(super) struct Fixture {
    pub(super) art: MenuArt,
    pub(super) skin: Skin,
    pub(super) resources: Arc<Resources>,
    pub(super) party: resonance_events::party::Party,
    field: resonance_content::field::document::Key,
}
impl Fixture {
    pub(super) fn load() -> Result<Self> {
        // The cooked stock data are immutable. Reuse one prepared import
        // across the replay tests, with an independent party for each test.
        static STOCK: std::sync::LazyLock<Result<Fixture>> =
            std::sync::LazyLock::new(|| Fixture::load_with_mods(&[]));
        STOCK
            .as_ref()
            .cloned()
            .map_err(|e| anyhow::anyhow!("{e:#}"))
    }

    pub(super) fn load_with_mods(mods: &[std::path::PathBuf]) -> Result<Self> {
        let install =
            crate::test_support::Install::layered(crate::test_support::asset_root(), mods)?;
        let files = install.prepare_ui()?;
        let library = install.base;
        let field = library.native_key::<resonance_content::field::document::Definition>(330)?;
        let art = PreparedMenu::read(
            files.document::<MenuArt>("ui/menu.jsonc")?.clone(),
            &library,
            files.diagnostics(),
            bevy::image::CompressedImageFormats::NONE,
            None,
            |path| files.read(path),
        )?
        .spec;
        let (dialogue, font) = dialogue_art(&library, &|path| files.read(path))?;
        let scripts = Arc::new(Catalog::prepare(&files)?);
        let session = Arc::new(resonance_content::session::SessionData::load(&files)?);
        let data = &session.rules;
        art.validate(
            data.items.len(),
            data.cooking.recipes.len(),
            library
                .catalogue::<resonance_content::characters::Entry>()?
                .len(),
        )?;
        let mut party = crate::menu_fixture::formation(&session, 4)?;
        party.members[0].name = Some("Aster".into());
        for member in party.members.iter_mut().take(4) {
            let definition = &session.characters[&member.character];
            member.techniques = definition.allowed_techniques.iter().cloned().collect();
            member.set_active_shortcuts(std::array::from_fn(|slot| {
                Some(definition.allowed_techniques[slot].clone())
            }));
            member.unison_arte = definition
                .allowed_techniques
                .iter()
                .find(|key| data.techniques[*key].unison_usable)
                .cloned();
            for technique in member.active_shortcuts().into_iter().flatten() {
                member.technique_uses.insert(technique, 17);
            }
        }
        Ok(Self {
            art,
            skin: Skin {
                font,
                dialogue,
                inputs: input_icons::Prepared {
                    atlas: Arc::new(input_icons::default_atlas().clone()),
                    image: default(),
                },
            },
            resources: Resources::prepared(Arc::new(files), session, Some(scripts)),
            party,
            field,
        })
    }

    pub(super) fn rules(&self) -> &Arc<resonance_content::menu_data::MenuData> {
        &self.resources.session.rules
    }
    pub(super) fn rules_mut(&mut self) -> &mut resonance_content::menu_data::MenuData {
        crate::menu_fixture::rules_mut(&mut Arc::make_mut(&mut self.resources).session)
    }
    pub(super) fn scripts(&self) -> Arc<Catalog> {
        self.resources.scripts.clone().unwrap()
    }

    pub(super) fn library(&self) -> &resonance_content::library::Library {
        self.resources
            .files
            .library()
            .expect("menu fixture needs its library")
    }
    pub(super) fn stage(&self) -> Result<Stage> {
        self.stage_with(None)
    }
    pub(super) fn battle_stage(&self) -> Result<Stage> {
        let mut stage = self.stage()?;
        stage.art.prepare_windows(Default::default());
        Ok(stage)
    }
    pub(super) fn stage_with(
        &self,
        menu: Option<&resonance_content::menu::document::Definition>,
    ) -> Result<Stage> {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Image>();
        let mut materials = Assets::<Surface>::default();
        let artwork = MenuOverlay::load_with(
            |path| {
                if path == "ui/menu.jsonc"
                    && let Some(menu) = menu
                {
                    return Ok(serde_json::to_vec(menu)?);
                }
                Ok(self.resources.files.read(path)?.to_vec())
            },
            self.library(),
            app.read_resource::<AssetServer>(),
            &mut materials,
            self.resources.files.diagnostics(),
            &Resident::default(),
        )?;
        // Flush the AssetServer's queued in-memory images before rendering.
        app.update();
        let mut world = std::mem::take(app.world_mut());
        world.insert_resource(materials);
        Ok(Stage {
            art: artwork,
            world,
            settings: self.party.settings.preferences.clone(),
        })
    }

    pub(super) fn drawing(&self, tick: u32) -> Drawing<'_> {
        let mut draw = Drawing::new(
            &self.art,
            self.library(),
            &self.skin,
            Some(&self.party.settings.preferences),
            MenuFrame { tick, ..default() },
        );
        draw.plane = 1;
        draw
    }
    /// Compare a complete layer, including the atlas, order and all shadow/trail vertices.
    #[track_caller]
    pub(super) fn expect_layers(
        &self,
        actual: &DrawBatches,
        tick: u32,
        plane: usize,
        paint: impl FnOnce(&mut Drawing<'_>),
    ) {
        let mut expected = self.drawing(tick);
        expected.plane = plane;
        paint(&mut expected);
        assert!(
            !expected.batches.is_empty(),
            "no reference geometry at tick {tick}"
        );
        for (key, batch) in expected.batches {
            assert!(
                actual.get(&key) == Some(&batch),
                "mismatched {key:?} at tick {tick}"
            );
        }
    }

    /// Sample a standalone stock paint task with supplied controller state.
    pub(super) fn stock<'a>(
        &'a self,
        owner: Owner<'a>,
        ui: &UiState,
        tick: u32,
    ) -> Result<Drawing<'a>> {
        let mut draw = self.drawing(tick);
        let screen = match owner {
            Owner::Battle(page) => {
                draw.plane = 0;
                page.kind().screen()
            }
            Owner::Service(FieldService::Casino(_), _) => "menus/casino",
            _ => anyhow::bail!("expected a casino or battle page"),
        };
        let mut frame = ScriptFrame::default();
        frame.paint = Some(stock_paint(screen)?);
        frame.ui = ui.clone();
        Canvas::new(&mut draw, &frame, owner).run()?;
        Ok(draw)
    }

    pub(super) fn paint<'a>(&'a self, menu: &'a Menu) -> Result<Drawing<'a>> {
        self.paint_at(menu, 0)
    }

    pub(super) fn paint_at<'a>(&'a self, menu: &'a Menu, tick: u32) -> Result<Drawing<'a>> {
        let mut draw = self.drawing(tick);
        draw.paint_menu_test(menu)?;
        Ok(draw)
    }

    pub(super) fn preview(&self, menu: &Menu, variable: &str) -> Result<()> {
        self.export_drawing(&self.paint(menu)?, variable)
    }

    pub(super) fn visit_locations(&mut self) {
        let map = &self.resources.session.rules.world_map;
        self.party.travel.visited_locations = map.locations.keys().cloned().collect();
    }
    pub(super) fn monster_book(&self, scanned: bool) -> Result<Menu> {
        let mut menu = self.menu(Page::Monsters);
        self.discover(&mut menu, scanned)?;
        Ok(menu)
    }
    pub(super) fn discover(&self, menu: &mut Menu, scanned: bool) -> Result<()> {
        let party = &mut menu.checkpoint.as_mut().unwrap().progress_mut().party;
        party.monsters.insert(
            self.library().native_key(187)?,
            resonance_events::party::MonsterKnowledge {
                seen: true,
                scanned,
                ..Default::default()
            },
        );
        Ok(())
    }

    // The books load their resource documents when opened from inventory.
    pub(super) fn prepare_item(&self, menu: &mut Menu, view: ItemView) -> Result<()> {
        let (key, _) = self
            .resources
            .session
            .rules
            .items
            .iter()
            .find(|(_, item)| item.view == Some(view))
            .with_context(|| format!("no item for {view:?}"))?;
        menu.start_at(if view == ItemView::NameEditor {
            Page::Status
        } else {
            Page::Items
        });
        menu.ui.set("menu::items_state::category", 0);
        let party = &mut menu.checkpoint.as_mut().unwrap().progress_mut().party;
        party
            .change_item(&self.resources.session, key, 1)
            .map_err(anyhow::Error::msg)?;
        party.recent_items = vec![key.clone()];
        Ok(())
    }

    pub(super) fn export_drawing(&self, drawing: &Drawing<'_>, variable: &str) -> Result<()> {
        if let Ok(output) = std::env::var(variable) {
            let batches: Vec<_> = drawing.batches.iter().map(|((plane, role, key), batch)| {
                let texture = match key {
                    MaterialKey::Font => self.skin.font.texture.clone(),
                    MaterialKey::Cursor => self.skin.dialogue.cursor.path.clone(),
                    MaterialKey::InputIcons => resonance_content::input_prompts::IMAGE_PATH.into(),
                    MaterialKey::Texture(i) => self.art.textures[i].path.clone(),
                    MaterialKey::Screenshot(row) => format!("slot-{:03}", row + 1),
                };
                serde_json::json!({"plane":plane,"role":format!("{role:?}"),"texture":texture,"positions":batch.positions(),"uv":batch.uv(),"colors":batch.colors()})
            }).collect();
            std::fs::write(output, serde_json::to_vec(&batches)?)?;
        }
        Ok(())
    }
    pub(super) fn editor_frame(&self, page: Page, values: &[(&str, i32)]) -> Result<ScriptFrame> {
        let mut menu = self.menu(page);
        menu.prime_page()?;
        let mut frame = menu.script_frame().context("missing editor frame")?.clone();
        for &(key, value) in values {
            frame.ui.set_instance(key, value);
        }
        Ok(frame)
    }

    pub(super) fn menu(&self, page: Page) -> Menu {
        let mut menu = crate::menu_fixture::from_checkpoint(
            self.resources.clone(),
            page,
            resonance_events::SavedProgress::new(self.party.clone()),
            false,
        );
        let Some(resonance_game::Checkpoint::Field(checkpoint)) = menu.checkpoint.as_mut() else {
            unreachable!()
        };
        checkpoint.field.clone_from(&self.field);
        checkpoint.played_ticks = 17;
        checkpoint.progress.tick = 17;
        let mut rig = resonance_events::camera::CameraRig::default();
        *rig.current_mut() = resonance_events::camera::FieldCamera::following(1);
        checkpoint.camera = Some(rig.settings(1).unwrap());
        if page == Page::Unison {
            crate::menu_fixture::set_story(
                &mut checkpoint.progress,
                resonance_game::menu::unison::UNLOCK_STORY,
            );
        }
        // Some drawing tests inspect the header before the first update.
        menu.prepare_scripts().unwrap();
        menu
    }
}

impl MenuArtwork {
    pub(super) fn field_draw(&self, field: &FieldSession, tick: u32) -> Result<DrawBatches> {
        let (_, batches, _) = self.sample(
            Source::Field(field),
            MenuFrame {
                tick,
                ..Default::default()
            },
            &MenuAnimation::default(),
        )?;
        Ok(batches)
    }
}

// Keep the assets, canvases and pending ECS commands together across page
// changes, including when a test alternates field and battle rendering.
pub(super) struct Stage {
    pub art: MenuArtwork,
    pub world: World,
    settings: resonance_content::menu_data::CustomizeSettings,
}
impl Stage {
    /// Complete the test's healthy image uploads while leaving missing optional art absent.
    pub fn warm(&mut self) -> Result<()> {
        let mut images = self.world.resource_mut::<Assets<Image>>();
        for material in self
            .art
            .sheets
            .materials
            .values()
            .filter(|m| !m.size.contains(&0))
        {
            for image in [&material.image, &material.sampling] {
                images.insert(image.id(), Image::default())?;
            }
        }
        assert!(self.art.warm_canvases(&mut self.world)?);
        self.world.flush();
        Ok(())
    }

    pub fn render(
        &mut self,
        menu: Option<&Menu>,
        tick: u32,
        prediction: Option<&mut crate::field_view::Prediction>,
    ) -> Result<()> {
        self.art.render(
            menu,
            tick,
            Default::default(),
            prediction,
            &mut self.world.commands(),
        )?;
        self.world.flush();
        Ok(())
    }

    pub(super) fn battle(
        &mut self,
        page: BattlePage<'_>,
        tick: u32,
        (command, editor): (Option<&ScriptFrame>, Option<&ScriptFrame>),
        prediction: Option<(&ScriptFrame, f32)>,
    ) -> Result<()> {
        let future = prediction.map(|(_, alpha)| (page, alpha));
        self.art.render_battle_page_with_script(
            page,
            future,
            &self.settings,
            tick,
            BattleScripts {
                viewer: None,
                command,
                editor,
                next_editor: prediction.map(|(frame, _)| frame),
            },
            &mut self.world.commands(),
        )?;
        self.world.flush();
        Ok(())
    }

    pub fn visible(&self) -> impl Iterator<Item = (DrawKey, &Batch)> {
        self.art
            .layers
            .iter()
            .filter(|(_, l)| l.visible)
            .map(|(&key, layer)| (key, layer.batch()))
    }
    pub fn alpha(&self, plane: usize, role: DrawRole) -> f32 {
        self.art.layers[&(plane, role, FONT)].batch()[0].colors[0][3]
    }

    pub fn editor(
        &mut self,
        page: BattlePage<'_>,
        editor: &ScriptFrame,
        tick: u32,
        prediction: Option<(&ScriptFrame, f32)>,
    ) -> Result<()> {
        self.battle(page, tick, (None, Some(editor)), prediction)
    }

    pub fn cursor(&self) -> Result<Batch> {
        self.art
            .layers
            .iter()
            .find_map(|((_, role, _), layer)| {
                (*role == DrawRole::Cursor
                    && layer.visible
                    && *self.world.component::<Visibility>(layer.entity) != Visibility::Hidden)
                    .then(|| layer.batch().clone())
            })
            .context("missing rendered cursor")
    }

    pub fn spec(&mut self) -> &mut MenuArt {
        Arc::make_mut(&mut Arc::make_mut(&mut self.art.sheets).spec)
    }
}

/// A custom cursor can use any atlas. The highest plane owns the active hand.
pub(super) fn cursor(batches: &DrawBatches, plane: impl Into<Option<usize>>) -> Option<&Batch> {
    let plane = plane.into();
    batches.iter().rev().find_map(|(&(p, role, _), batch)| {
        (role == DrawRole::Cursor && plane.is_none_or(|target| p == target)).then_some(batch)
    })
}

pub(super) fn uses(batches: &DrawBatches, texture: MaterialKey) -> bool {
    batches.keys().any(|key| key.2 == texture)
}

impl Drawing<'_> {
    /// Test observations use the 640×448 authoring canvas. Retain the plane,
    /// role and texture so assertions distinguish adjacent layers.
    pub fn vertices(&self) -> impl Iterator<Item = (DrawKey, [f32; 2], f32)> + '_ {
        self.batches.iter().flat_map(|(&key, b)| {
            b.iter()
                .flat_map(|q| q.positions.iter().zip(&q.colors))
                .map(move |(point, color)| (key, menu_point(point), color[3]))
        })
    }

    pub fn cells(&self) -> impl Iterator<Item = (DrawKey, [f32; 4])> + '_ {
        self.batches.iter().flat_map(|(&key, b)| {
            b.iter().map(move |cell| {
                let q = &cell.positions;
                let [left, top] = menu_point(&q[0]);
                let [right, bottom] = menu_point(&q[2]);
                (key, [left, top, right, bottom])
            })
        })
    }
}

pub(super) fn menu_point(&[x, y, _]: &[f32; 3]) -> [f32; 2] {
    [x + 320., (240. - y) * 448. / 480.]
}
