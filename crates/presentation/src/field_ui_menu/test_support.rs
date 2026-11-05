use super::*;
use resonance_content::menu_data::{ItemView, MenuData};
use resonance_events::input::Button;
use resonance_events::party::Party;
use resonance_game::{
    field::FieldInput,
    menu::{
        Slot,
        items::ItemRow,
        script::{Catalog, Draw, UiState, paint},
    },
};
use std::sync::Arc;

pub(super) fn inputs(buttons: &[Button], wait: usize) -> impl Iterator<Item = FieldInput> {
    buttons
        .iter()
        .copied()
        .map(tap)
        .chain(std::iter::repeat_n(FieldInput::default(), wait))
}

pub(super) fn tap(button: Button) -> FieldInput {
    FieldInput {
        pressed_buttons: [button].into(),
        ..Default::default()
    }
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
    pub menu: Option<&'a Menu>,
    pub inventory: Option<&'a [ItemRow]>,
    pub battle_data: Option<&'a MenuData>,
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
            menu: Some(menu),
            ..Default::default()
        }
    }

    pub fn inventory(rows: &'a [ItemRow], other: &'a UiState, reverse: bool) -> Self {
        Self {
            inventory: Some(rows),
            prediction: Some(Interpolation {
                other,
                alpha: 0.5,
                reverse,
            }),
            ..Default::default()
        }
    }

    pub fn run(mut self, ui: &UiState, screen: Page) -> Result<Observed> {
        let key = resonance_content::menu_screen::Key::new(screen.screen())?;
        Catalog::stock()?.paints[&key].run(ui, &mut self)?;
        Ok(self.output)
    }
}
impl paint::query::View for Probe<'_> {
    fn frame(&mut self) -> Result<paint::query::Frame> {
        Ok(paint::query::Frame {
            battle: self.battle_data.is_some(),
            opacity: self.opacity,
            ..Default::default()
        })
    }
    fn item_text(&mut self, _: i32) -> Result<paint::query::ItemText> {
        Ok(Default::default())
    }
    fn group_prompt(&mut self) -> Result<i32> {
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
    fn battle_items(&self) -> Option<&[ItemRow]> {
        self.inventory
    }
    fn menu(&self) -> Result<&Menu> {
        self.menu.context("no player menu")
    }
    fn party(&self) -> Result<&Party> {
        Ok(self.menu()?.party())
    }
    fn data(&self) -> Result<&MenuData> {
        match self.battle_data {
            Some(data) => Ok(data),
            None => Ok(&self.menu()?.resources.as_ref().unwrap().data),
        }
    }
    fn strategy_page(&self) -> Result<resonance_game::menu::strategy::Page<'_>> {
        Ok(resonance_game::menu::strategy::Page {
            party: self.party()?,
            data: self.data()?,
            draft_name: "",
        })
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

// Keep the overlay alive for as long as a fixture may lazily read a page.
pub(super) struct Mod(tempfile::TempDir);
impl Mod {
    pub fn new() -> Result<Self> {
        let root = tempfile::tempdir()?;
        resonance_content::library::init_mod(root.path())?;
        Ok(Self(root))
    }
    pub fn write(&self, path: impl AsRef<std::path::Path>, bytes: impl AsRef<[u8]>) -> Result<()> {
        let path = self.0.path().join(path);
        std::fs::create_dir_all(path.parent().unwrap())?;
        Ok(std::fs::write(path, bytes)?)
    }
    pub fn path(&self) -> std::path::PathBuf {
        self.0.path().to_owned()
    }
    pub fn fixture(&self) -> Result<Fixture> {
        Fixture::load_with_mods(&[self.path()])
    }
}

#[derive(Clone)]
pub(super) struct Fixture {
    pub(super) art: MenuArt,
    pub(super) font: Arc<BitmapFont>,
    pub(super) dialogue: Arc<DialogueArt>,
    pub(super) session: Arc<resonance_content::session::SessionData>,
    pub(super) data: Arc<resonance_content::menu_data::MenuData>,
    pub(super) files: resonance_content::prepared::Files,
    pub(super) scripts: Arc<Catalog>,
    pub(super) party: resonance_events::party::Party,
    pub(super) root: std::path::PathBuf,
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
        let root = crate::test_support::asset_root();
        let library = resonance_content::library::Library::open_paths(&root, mods)?;
        let field = library.native_key::<resonance_content::field::document::Definition>(330)?;
        let mut snapshot = library.snapshot();
        let diagnostics = resonance_content::diagnostics::Diagnostics::new(true);
        resonance_content::preparation::ui(&mut snapshot, &diagnostics, &|| false)?;
        resonance_content::preparation::gameplay(&mut snapshot, &diagnostics, &|| false)?;
        let files =
            resonance_content::prepared::Files::from_snapshot(snapshot, || false, diagnostics)?;
        let mut art = files.document::<MenuArt>("ui/menu.jsonc")?.clone();
        prepare_menu_art(
            &mut art,
            &library,
            files.diagnostics(),
            bevy::image::CompressedImageFormats::NONE,
            None,
            |path| files.read(path),
        )?;
        let (dialogue, font) = dialogue_art(&library, &|path| files.read(path))?;
        let scripts = Arc::new(Catalog::prepare(&files)?);
        let session_data = resonance_content::session::SessionData::load(&files)?;
        let data = session_data.rules.clone().unwrap();
        art.validate(
            data.items.len(),
            data.cooking.recipes.len(),
            library
                .catalogue::<resonance_content::characters::Entry>()?
                .len(),
        )?;
        let session = Arc::new(session_data);
        let mut party = resonance_events::party::Party::new(&session, Default::default())?;
        party.formation = party
            .members
            .iter()
            .take(4)
            .map(|member| member.character.clone())
            .collect();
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
            font,
            dialogue,
            session,
            data,
            files,
            scripts,
            party,
            field,
            root,
        })
    }
    pub(super) fn library(&self) -> &resonance_content::library::Library {
        self.files
            .library()
            .expect("menu fixture needs its library")
    }
    pub(super) fn native_costume(
        &self,
        owner: &resonance_content::characters::Key,
        original: u32,
    ) -> Result<resonance_content::costumes::Key> {
        Ok(self
            .library()
            .document::<BTreeMap<
                resonance_content::characters::Key,
                resonance_content::resources::NativeBindings<resonance_content::costumes::Entry>,
            >>("bindings/costumes.jsonc")?
            .get(owner)
            .context("fixture has no costume owner")?
            .target(original)?
            .clone())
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
        let shared = materials.add(Surface::plain(Handle::default()));
        let artwork = MenuArtwork::load(
            |path| {
                if path == "ui/menu.jsonc"
                    && let Some(menu) = menu
                {
                    return Ok(serde_json::to_vec(menu)?);
                }
                Ok(self.files.read(path)?.to_vec())
            },
            self.library(),
            self.session.experience.clone().into(),
            &resonance_content::diagnostics::Diagnostics::new(true),
            MenuAssets {
                server: app.world().resource::<AssetServer>(),
                materials: &mut materials,
                font: (&shared, &self.font),
                dialogue: &self.dialogue,
                inputs: crate::input_icons::prepare(
                    &|path| Ok(self.files.read(path)?.to_vec()),
                    app.world().resource::<AssetServer>(),
                )?,
                resident: &crate::field_ui::Resident::default(),
            },
        )?;
        // Flush the AssetServer's queued in-memory images before moving the store.
        app.update();
        let mut world = World::new();
        world.insert_resource(app.world_mut().remove_resource::<Assets<Image>>().unwrap());
        world.insert_resource(materials);
        Ok(Stage {
            art: artwork,
            world,
            settings: self.party.settings.preferences.clone(),
        })
    }

    pub(super) fn drawing(&self, tick: u32) -> Drawing<'_> {
        Drawing {
            viewer: None,
            library: self.library(),
            screen: [0., 0., 640., 448.],
            spec: &self.art,
            font: &self.font,
            selection: &self.dialogue.selection,
            cursor_texture: &self.dialogue.cursor,
            trail: Default::default(),
            interpolating: false,
            preferences: Some(&self.party.settings.preferences),
            experience: &self.session.experience,
            input_atlas: crate::input_icons::default_atlas(),
            prompt_device: Default::default(),
            tick,
            stats: Default::default(),
            plane: 1,
            opacity: 255,
            offset: [0.; 2],
            prediction: None,
            batches: BTreeMap::new(),
        }
    }
    pub(super) fn paint<'a>(&'a self, menu: &'a Menu) -> Result<Drawing<'a>> {
        let mut draw = self.drawing(0);
        draw.paint_menu_test(menu)?;
        Ok(draw)
    }

    pub(super) fn monster_book(&self, scanned: bool) -> Result<Menu> {
        let mut menu = self.menu(Page::Monsters);
        let party = &mut menu.checkpoint.as_mut().unwrap().progress_mut().party;
        party.monsters.insert(
            self.library().native_key(187)?,
            resonance_events::party::MonsterKnowledge {
                seen: true,
                scanned,
                ..Default::default()
            },
        );
        Ok(menu)
    }

    pub(super) fn saved_slot(&self, played_ticks: u64) -> Slot {
        Slot::Saved {
            location: "Iselia".into(),
            saved_at: None,
            synopsis: "The Chosen".into(),
            screenshot: None,
            played_ticks,
            party: self.party.clone().into(),
        }
    }

    // The books load their resource documents when opened from inventory.
    pub(super) fn prepare_item(&self, menu: &mut Menu, view: ItemView) -> Result<()> {
        let (key, _) = self
            .data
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
            .change_item(&self.session, key, 1)
            .map_err(anyhow::Error::msg)?;
        party.recent_items = vec![key.clone()];
        Ok(())
    }

    pub(super) fn export_drawing(&self, drawing: &Drawing<'_>, variable: &str) -> Result<()> {
        if let Ok(output) = std::env::var(variable) {
            let batches: Vec<_> = drawing.batches.iter().map(|((plane, role, key), batch)| {
                let texture = match key {
                    MaterialKey::Font => self.font.texture.clone(),
                    MaterialKey::Cursor => self.dialogue.cursor.path.clone(),
                    MaterialKey::InputIcons => resonance_content::input_prompts::IMAGE_PATH.into(),
                    MaterialKey::Texture(i) => self.art.textures[i].path.clone(),
                    MaterialKey::Screenshot(row) => format!("slot-{:03}", row + 1),
                };
                serde_json::json!({"plane":plane,"role":format!("{role:?}"),"texture":texture,"positions":batch.positions,"uv":batch.uv,"colors":batch.colors})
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
        let mut menu = crate::menu_fixture::field_menu(
            page,
            self.session.clone(),
            self.data.clone(),
            self.party.clone(),
        );
        let resources = Arc::get_mut(menu.resources.as_mut().unwrap()).unwrap();
        resources.files = Arc::new(self.files.clone());
        resources.scripts = Some(self.scripts.clone());
        let Some(resonance_game::Checkpoint::Field(checkpoint)) = menu.checkpoint.as_mut() else {
            unreachable!()
        };
        checkpoint.field.clone_from(&self.field);
        checkpoint.played_ticks = 17;
        checkpoint.progress.tick = 17;
        let mut rig = resonance_events::camera::CameraRig::default();
        *rig.current_mut() = resonance_events::camera::EntryCamera::following(1).camera;
        checkpoint.camera = Some(rig.settings(1).unwrap());
        if page == Page::Unison {
            let story = symphonia_script::scenario::known_global_address(
                symphonia_constants::GlobalId::Story,
            );
            checkpoint.progress.script_globals[usize::from(story / 4)] =
                resonance_game::menu::unison::UNLOCK_STORY;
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
            .map(|(&key, layer)| (key, &layer.uploaded.as_ref().unwrap().0))
    }
    pub fn alpha(&self, plane: usize, role: DrawRole) -> f32 {
        self.art.layers[&(plane, role, FONT)]
            .uploaded
            .as_ref()
            .unwrap()
            .0
            .colors[0][3]
    }
}
