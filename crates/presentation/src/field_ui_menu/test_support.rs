use super::*;

pub(super) struct Fixture {
    pub(super) art: MenuArt,
    pub(super) font: BitmapFont,
    pub(super) dialogue: DialogueArt,
    pub(super) session: std::sync::Arc<resonance_content::session::SessionData>,
    pub(super) data: std::sync::Arc<resonance_content::menu_data::MenuData>,
    pub(super) files: resonance_content::prepared::Files,
    pub(super) party: resonance_events::party::Party,
    pub(super) root: std::path::PathBuf,
    field: resonance_content::field::document::Key,
}
impl Fixture {
    pub(super) fn load() -> Result<Self> {
        let root = std::env::var_os("RESONANCE_TEST_ASSETS").map_or_else(
            || std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../local/steam-assets"),
            Into::into,
        );
        let library = resonance_content::library::Library::open(&root, &[])?;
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
        art.prepare_resources(&read, &library)?;
        let dialogue: DialogueArt = serde_json::from_slice(&read("ui/dialogue.jsonc")?)?;
        dialogue.prepare_images(&read)?;
        let font = serde_json::from_slice(&read(&dialogue.font)?)?;
        let mut snapshot = view.into_inner();
        resonance_content::preparation::ui(&mut snapshot, &diagnostics, &|| false)?;
        resonance_content::preparation::gameplay(&mut snapshot, &diagnostics, &|| false)?;
        let files =
            resonance_content::prepared::Files::from_snapshot(snapshot, || false, diagnostics)?;
        let session_data = resonance_content::session::SessionData::load(&files)?;
        let data = session_data.rules.clone().unwrap();
        art.validate(
            data.items.len(),
            data.cooking.recipes.len(),
            library
                .catalogue::<resonance_content::characters::Entry>()?
                .len(),
        )?;
        let session = std::sync::Arc::new(session_data);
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
            member.shortcuts =
                std::array::from_fn(|slot| Some(definition.allowed_techniques[slot].clone()));
            member.unison_arte = definition
                .allowed_techniques
                .iter()
                .find(|key| data.techniques[*key].unison_usable)
                .cloned();
            for technique in member.shortcuts.iter().flatten() {
                member.technique_uses.insert(technique.clone(), 17);
            }
        }
        Ok(Self {
            art,
            font,
            dialogue,
            session,
            data,
            files,
            party,
            field,
            root,
        })
    }
    pub(super) fn native_key<T: resonance_content::resources::Resource>(
        &self,
        original: u32,
    ) -> Result<resonance_content::resources::Key<T>> {
        self.files
            .library()
            .context("menu fixture needs its library")?
            .native_key::<T>(original)
    }
    pub(super) fn native_costume(
        &self,
        owner: &resonance_content::characters::Key,
        original: u32,
    ) -> Result<resonance_content::costumes::Key> {
        Ok(self
            .files
            .library()
            .context("menu fixture needs its library")?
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
            self.files
                .library()
                .context("menu fixture needs its captured library")?,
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
    pub(super) fn drawing(&self, tick: u32) -> Drawing<'_> {
        Drawing {
            library: self
                .files
                .library()
                .expect("menu fixture needs its captured library"),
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
            scroll: Default::default(),
            batches: BTreeMap::new(),
        }
    }
    pub(super) fn export_drawing(&self, drawing: &Drawing<'_>, variable: &str) -> Result<()> {
        if let Ok(output) = std::env::var(variable) {
            let batches: Vec<_> = drawing.batches.iter().map(|((plane, role, key), batch)| {
                let texture = match key {
                    MaterialKey::Font => self.font.texture.clone(),
                    MaterialKey::Cursor => self.dialogue.cursor.path.clone(),
                    MaterialKey::InputIcons => resonance_content::input_prompts::IMAGE_PATH.into(),
                    MaterialKey::Texture(i) => self.art.textures[i].path.clone(),
                };
                serde_json::json!({"plane":plane,"role":format!("{role:?}"),"texture":texture,"positions":batch.positions,"uv":batch.uv,"colors":batch.colors})
            }).collect();
            std::fs::write(output, serde_json::to_vec(&batches)?)?;
        }
        Ok(())
    }
    pub(super) fn field_menu(&self) -> Menu {
        let mut menu = Menu::new(
            resonance_game::menu::Page::Main,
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
                        script_globals: vec![0; 256],
                        script_assets: Default::default(),
                        script_state: Default::default(),
                        party: self.party.clone(),
                        event_flags: Default::default(),
                        event_records: Default::default(),
                        random_state: 0,
                        gameplay_random: Default::default(),
                        tick: 17,
                    },
                },
            )),
            false,
        );
        menu.main_fade = 0;
        menu.resources = Some(std::sync::Arc::new(resonance_game::menu::Resources {
            session: self.session.clone(),
            data: self.data.clone(),
            files: std::sync::Arc::new(self.files.clone()),
        }));
        menu
    }
}
