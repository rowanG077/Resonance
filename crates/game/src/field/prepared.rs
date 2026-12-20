//! Field activation only constructs per-visit state. Captured sessions, probes
//! and checkpoint restores share the same validated definitions and geometry.
use super::*;
use resonance_content::Required;
use resonance_content::skit::SkitCatalog;
use symphonia_constants::EventKind;
use symphonia_script::Program;

/// Validated, specialized code owned by a prepared field, without runtime state.
#[derive(Clone)]
pub struct PreparedProgram(Arc<Program>);
impl PreparedProgram {
    pub fn decode(bytes: &[u8]) -> Result<Self> {
        Ok(Self::new(Program::decode(bytes)?))
    }
    pub fn new(program: Program) -> Self {
        Self(Arc::new(resonance_events::prepare_field_program(program)))
    }
    pub fn for_field(program: Program, definition: &field_doc::Definition) -> Result<Self> {
        Self::check_callbacks(&program, definition)?;
        Ok(Self::new(program))
    }
    pub(crate) fn check_callbacks(
        program: &Program,
        definition: &field_doc::Definition,
    ) -> Result<()> {
        for binding in &definition.interactions {
            for &actor in &binding.actors {
                program
                    .event(EventKind::ActorInteraction.into(), actor as u32)
                    .is_some()
                    .require_with(|| {
                        format!(
                            "field interaction {} has no scenario callback for actor {actor}",
                            binding.task
                        )
                    })?;
            }
        }
        Ok(())
    }
}

#[derive(Clone)]
pub struct Prepared {
    pub assets: FieldAssets,
    pub(super) menu: Resources,
    pub program: PreparedProgram,
    pub(super) resources: Arc<ResourceLibrary>,
    walkmesh: navigation::WalkMesh,
    regions: navigation::WalkMesh,
    palette: resonance_events::effect::Palette,
}

impl Prepared {
    pub fn menu(&self) -> &Resources {
        &self.menu
    }

    pub fn resources(&self) -> &Arc<ResourceLibrary> {
        &self.resources
    }

    pub fn install_skits(&mut self, skits: Arc<SkitCatalog>) {
        Arc::make_mut(&mut self.resources).skits = Some(skits);
    }

    pub fn captured(assets: FieldAssets, menu: Resources) -> Result<Self> {
        let program = resonance_content::scenario::program(&menu.files, &assets.script)?;
        Self::new(
            assets,
            menu,
            PreparedProgram::new(Arc::unwrap_or_clone(program)),
        )
    }

    pub fn new(assets: FieldAssets, content: Resources, program: PreparedProgram) -> Result<Self> {
        // Probes use the same party definitions without activating menu behavior.
        if content.scripts.is_some() {
            let session = &content.session;
            let data = &session.rules;
            data.world_map.validate_field(&assets.key)?;
            let mut techniques = session
                .characters
                .values()
                .flat_map(|c| c.allowed_techniques.iter());
            techniques
                .all(|id| data.techniques.contains_key(id))
                .require("character references an uncooked technique")?;
        }

        assets.validate()?;
        let resources = Arc::new(ResourceLibrary {
            content: content.session.clone().into(),
            ..ResourceLibrary::field(&assets, &content.files)?
        });
        Ok(Self {
            walkmesh: navigation::WalkMesh::new(&assets.ground)?,
            regions: navigation::WalkMesh::new(&assets.regions)?,
            program,
            assets,
            menu: content,
            resources,
            palette: Default::default(),
        })
    }

    /// Extend a private copy of the current field, including resources installed
    /// after entry. Publish this package only after its new models are ready.
    pub fn extend(
        &mut self,
        snapshot: &mut resonance_content::library::Snapshot,
        selection: &field_doc::ResourceSelection,
        mut active: Arc<ResourceLibrary>,
    ) -> Result<Vec<Arc<resonance_content::field::ActorAssets>>> {
        active
            .session()
            .is_some_and(|session| Arc::ptr_eq(session, &self.menu.session))
            .require("active field uses different party definitions")?;
        let changed = self.assets.capture_resource(snapshot, selection)?;
        let files = self.menu.extend(snapshot)?;
        Arc::make_mut(&mut active).extend_field(&self.assets, files, selection, &changed)?;
        snapshot.check()?;
        self.resources = active;
        Ok(changed)
    }

    fn bind(
        scene: &mut ResourceLibrary,
        content: &Resources,
        services: Arc<resonance_events::FieldScripts>,
        skits: Arc<SkitCatalog>,
    ) -> Result<()> {
        content
            .scripts
            .as_ref()
            .context("missing field menu scripts")?
            .check_field(&services)?;
        scene.fields = content.files.catalogue()?.clone();
        scene.content = content.session.clone().into();
        scene.skits = Some(skits);
        scene.field_scripts = Some(services);
        Ok(())
    }

    pub fn install(
        &mut self,
        services: Arc<resonance_events::FieldScripts>,
        skits: Arc<SkitCatalog>,
        effects: &resonance_content::effect::FieldEffects,
    ) -> Result<()> {
        let scene = Arc::make_mut(&mut self.resources);
        Self::bind(scene, &self.menu, services, skits)?;
        scene.rising_light_destination = Some(effects.rising_light_destination);
        self.palette = resonance_events::effect::Palette(effects.palette.clone());
        Ok(())
    }

    pub fn queue_entry(&self, field: &mut FieldSession, kind: EntryKind) {
        field.authored_entry = self
            .resources
            .field_scripts
            .as_ref()
            .and_then(|scripts| scripts.entry.as_ref()?.for_entry(kind));
    }
    pub fn change_language(
        &mut self,
        session: &mut FieldSession,
        program: PreparedProgram,
        menu: Resources,
        services: Arc<resonance_events::FieldScripts>,
        skits: Arc<resonance_content::skit::SkitCatalog>,
        notices: resonance_content::field::settings::SavePointText,
    ) -> Result<()> {
        session
            .authored_entry
            .is_none()
            .require("field entry is waiting to start")?;
        session.require_main_menu()?;
        let mut scene = ResourceLibrary {
            memory_circle_text: notices.clone(),
            ..session.events.resources().as_ref().clone()
        };
        Self::bind(&mut scene, &menu, services, skits)?;
        let resources = Arc::new(scene);
        session.switch_language(program.0.clone(), resources.clone(), menu.clone())?;
        session.objects = Default::default();
        session.menu_resources = Some(menu.clone());
        self.assets.save_point = notices;
        self.resources = resources;
        self.program = program;
        self.menu = menu;
        Ok(())
    }

    pub fn enter(&self, entry: FieldEntry) -> Result<FieldSession> {
        // A script-only field has a valid inventory but cannot host a player.
        (!self.assets.ground.is_empty()).require("field has no walkable surface")?;
        let play_time = entry.play_time;
        let allow_incomplete_scripts = entry.allow_incomplete_scripts;
        let effect_clock = crate::clock::PresentationClock::new(entry.persistent.tick);
        let events = self.start(entry)?;
        let mut session = FieldSession {
            allow_incomplete_scripts,
            effect_clock,
            menu_resources: self.menu.scripts.as_ref().map(|_| self.menu.clone()),
            light_regions: self.regions.clone(),
            ..FieldSession::from_events(
                events,
                self.assets.key.clone(),
                self.walkmesh.clone(),
                play_time,
            )
        };
        if let Some(reason) = session.events.exploration_error.clone() {
            session.enter_exploration(reason)?;
        }
        if self.resources.field_scripts.is_some() {
            session.diagnostics = self.menu.files.diagnostics().clone();
        }
        Ok(session)
    }

    fn start(&self, mut entry: FieldEntry) -> Result<EventRuntime> {
        let assets = &self.assets;
        let menu = self.menu.scripts.as_ref().map(|_| &self.menu);
        if let Some(menu) = menu
            && let Some(party) = &mut entry.persistent.party
        {
            party.bind_rules(&menu.session);
        }
        let mut resources = self.resources.clone();
        // Trace probes can restrict transitions independently of the scene's namespace.
        if !resources.fields.same_selection(&entry.available_fields) {
            Arc::make_mut(&mut resources).fields = entry.available_fields;
        }
        let (mut world, memory) = entry.persistent.into_world();
        world.played_ticks = entry.play_time.total();
        world.effects.palette = self.palette.clone();
        world.current_field = Some(assets.key.clone());
        world.ring_scenery = assets.ring_scenery;
        if let Some((party, menu)) = world.party.as_mut().zip(menu) {
            party
                .travel
                .enter_field(&menu.session.rules.world_map, &assets.key);
        }
        let party = world
            .party
            .as_ref()
            .context("field entry requires a party")?;
        let leader = party
            .field_leader
            .as_ref()
            .context("party has no field leader")?
            .clone();
        let costume = &party
            .member(&leader)
            .context("field leader is missing from the party")?
            .costume;
        let resource = resources
            .costume_model(costume)
            .map_err(anyhow::Error::msg)?;
        world.controlled_actor = world
            .party_actor_slot(&resources, &leader)
            .map_err(anyhow::Error::msg)?;
        let initialize_view = entry.kind == EntryKind::Arrival || entry.camera.is_none();
        let camera = match entry.camera {
            Some(CameraEntry::Entrance(entry)) => Some(entry),
            Some(CameraEntry::Restore(settings)) => Some(
                settings
                    .entry(world.controlled_actor)
                    .map_err(anyhow::Error::msg)?,
            ),
            None => None,
        };
        world.field_camera = Some(CameraRig::for_field_entry(world.controlled_actor, camera));
        let model = resources
            .model(resource)
            .context("field leader is not cooked")?;
        let mut player = resources
            .actor(resource, entry.position, None)
            .map_err(anyhow::Error::msg)?;
        player.character = Some(leader);
        player.party_member = true;
        player.interaction_disabled = true;
        player.autonomy = Some(resonance_events::Autonomy::new(
            resonance_events::Behavior::Player,
            0.,
            [0.; 3],
        ));
        player.face(entry.heading);
        if let Some(binding) = entry.idle_animation {
            let part = assets
                .actors
                .iter()
                .find(|actor| actor.resource == resource)
                .and_then(|actor| actor.parts.first())
                .context("field leader model has no primary part")?;
            part.clips
                .iter()
                .any(|clip| clip.animation_resource.is_none() && binding.matches(clip))
                .require_with(|| {
                    format!(
                        "missing local field entry idle {binding:?} for {:?}",
                        model.key
                    )
                })?;
            player.idle_animation = binding.slot;
        }
        // Field preparation can render before the first locomotion update.
        // Start in the entry pose rather than exposing the skeleton's bind pose.
        player.animation = model
            .clips
            .get(&player.idle_animation)
            .map(|clip| Animation::new(resource, player.idle_animation, *clip, world.tick));
        world.insert_actor(world.controlled_actor, player);
        world.insert_actor(ANCHOR_ACTOR, resonance_events::camera::anchor());
        for part in &assets.parts {
            let resource = resonance_content::field::scenery_handle(part.resource);
            // Reserved script actor IDs address the scenery layers directly.
            let actor = resonance_content::field::scenery_actor(part.resource);
            let mut instance = Actor::new(resource, [0.; 3]);
            instance.cull_outside_view = false;
            instance.grounded = false;
            instance.collidable = false;
            instance.casts_shadow = false;
            if part.autoplay {
                let clip = part
                    .clips
                    .first()
                    .context("field autoplay clip is missing")?;
                instance.scripted_animation = true;
                instance.animation = Some(Animation::new(
                    resource,
                    clip.resource_slot,
                    clip.duration_ticks(),
                    world.tick,
                ));
            }
            world.insert_actor(actor, instance);
        }
        if initialize_view {
            // Script-rebuilt views need their initial anchor before camera commands.
            // Saved follow-camera settings settle after setup and player placement.
            world
                .field_camera
                .as_mut()
                .unwrap()
                .snap_follow_view(&world.actors);
        }
        let mut fall = Default::default();
        EventRuntime::with_state_motion(
            self.program.0.clone(),
            resources,
            world,
            memory,
            entry.allow_incomplete_scripts,
            |world, id, previous| {
                movement::resolve_motion(&self.walkmesh, &mut fall, world, id, previous, None)
            },
        )
    }
}
