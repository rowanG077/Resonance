use super::*;
use resonance_content::menu_data::ItemView;
use resonance_events::input::Button;
use resonance_game::{
    field::FieldInput,
    menu::{Slot, script::Catalog},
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

#[derive(Clone)]
pub(super) struct Fixture {
    pub(super) art: MenuArt,
    pub(super) font: BitmapFont,
    pub(super) dialogue: DialogueArt,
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
        let view = std::cell::RefCell::new(library.snapshot());
        let read = |path: &str| -> Result<Vec<u8>> {
            Ok(view
                .borrow_mut()
                .read(path, resonance_content::preparation::ASSET_LIMIT)?
                .to_vec())
        };
        let diagnostics = resonance_content::diagnostics::Diagnostics::new(true);
        let mut art = view
            .borrow_mut()
            .document::<MenuArt>("ui/menu.jsonc")?
            .clone();
        art.prepare_resources(&read, &library, &diagnostics)?;
        let dialogue: DialogueArt = serde_json::from_slice(&read("ui/dialogue.jsonc")?)?;
        dialogue.prepare_images(&read)?;
        let font = serde_json::from_slice(&read(&dialogue.font)?)?;
        let mut snapshot = view.into_inner();
        resonance_content::preparation::ui(&mut snapshot, &diagnostics, &|| false)?;
        resonance_content::preparation::gameplay(&mut snapshot, &diagnostics, &|| false)?;
        let files =
            resonance_content::prepared::Files::from_snapshot(snapshot, || false, diagnostics)?;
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
    pub(super) fn artwork(&self, world: &mut World) -> Result<MenuArtwork> {
        self.artwork_with(world, None)
    }
    pub(super) fn artwork_with(
        &self,
        world: &mut World,
        menu: Option<&resonance_content::menu::document::Definition>,
    ) -> Result<MenuArtwork> {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Image>();
        let mut materials = Assets::<Surface>::default();
        let shared = materials.add(Surface {
            source: Handle::default(),
            sampling: Handle::default(),
            frame_mask: Handle::default(),
            color_mask: Handle::default(),
            coverage: Coverage::default(),
            interpolation: UiInterpolation::Center,
            additive: false,
            texture_effect: Default::default(),
            opaque: false,
        });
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
                font: (&shared, [self.font.width, self.font.height]),
                cursor: &self.dialogue.cursor,
                inputs: crate::input_icons::prepare(
                    &|path| Ok(self.files.read(path)?.to_vec()),
                    app.world().resource::<AssetServer>(),
                )?,
                resident: &crate::field_ui::Resident::default(),
            },
        )?;
        world.insert_resource(app.world_mut().remove_resource::<Assets<Image>>().unwrap());
        world.insert_resource(materials);
        Ok(artwork)
    }
    pub(super) fn field_draw(
        &self,
        art: &MenuArtwork,
        field: &FieldSession,
        tick: u32,
    ) -> Result<DrawBatches> {
        let (_, batches, _) = art.sample(
            Source::Field(field),
            &self.font,
            &self.dialogue,
            MenuFrame {
                tick,
                ..Default::default()
            },
            &MenuAnimation::default(),
        )?;
        Ok(batches)
    }

    pub(super) fn render(
        &self,
        art: &mut MenuArtwork,
        world: &mut World,
        menu: Option<&Menu>,
        tick: u32,
        prediction: Option<&mut crate::field_view::Prediction>,
    ) -> Result<()> {
        art.render(
            Source::Title(menu),
            &self.font,
            &self.dialogue,
            tick,
            Default::default(),
            None,
            prediction,
            &mut world.commands(),
        )?;
        world.flush();
        Ok(())
    }

    pub(super) fn battle(
        &self,
        art: &mut MenuArtwork,
        world: &mut World,
        page: BattlePage<'_>,
        tick: u32,
        (command, editor): (Option<&ScriptFrame>, Option<&ScriptFrame>),
        prediction: Option<(&ScriptFrame, f32)>,
    ) -> Result<()> {
        let future = prediction.map(|(_, alpha)| (page, alpha));
        art.render_battle_page_with_script(
            page,
            future,
            &self.font,
            &self.dialogue,
            &self.party.settings.preferences,
            tick,
            BattleScripts {
                viewer: None,
                command,
                editor,
                next_editor: prediction.map(|(frame, _)| frame),
            },
            &mut world.commands(),
        )?;
        world.flush();
        Ok(())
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
        let mut menu = Menu::new(
            page,
            Some(resonance_game::Checkpoint::Field(
                resonance_game::field::FieldCheckpoint {
                    field: self.field.clone(),
                    new_game_plus: false,
                    position: [0.; 3],
                    heading: 0.,
                    camera: {
                        let mut rig = resonance_events::camera::CameraRig::default();
                        *rig.current_mut() =
                            resonance_events::camera::EntryCamera::following(1).camera;
                        Some(rig.settings(1).unwrap())
                    },
                    played_ticks: 17,
                    allow_incomplete_scripts: false,
                    progress: resonance_events::SavedProgress {
                        tick: 17,
                        ..resonance_events::SavedProgress::new(self.party.clone())
                    },
                },
            )),
            false,
        );
        menu.resources = Some(Arc::new(resonance_game::menu::Resources {
            session: self.session.clone(),
            data: self.data.clone(),
            files: Arc::new(self.files.clone()),
            scripts: Some(self.scripts.clone()),
        }));
        if page == Page::Unison {
            let story = symphonia_script::scenario::known_global_address(
                symphonia_constants::GlobalId::Story,
            );
            menu.checkpoint
                .as_mut()
                .unwrap()
                .progress_mut()
                .script_globals[usize::from(story / 4)] =
                resonance_game::menu::unison::UNLOCK_STORY;
        }
        // Some drawing tests inspect the header before the first update.
        menu.prepare_scripts().unwrap();
        menu
    }
}
