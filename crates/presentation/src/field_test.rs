//! Field scenes with production event and audio stepping, without devices.
use crate::new_game;
use anyhow::{Context as ContextExt, Result};
use resonance_content::library::Library;
use resonance_events::input::{Button, Buttons};
use resonance_game::field::{FieldEntry, FieldInput, FieldSession};
use std::sync::Arc;

/// Bind the same installed scenery and GLB as the field renderer, without
/// constructing a script session or preparing unrelated party resources.
pub(crate) fn scenery(
    map: u32,
    select: impl Fn(&resonance_content::ScenePart) -> bool,
) -> Result<(
    resonance_content::ScenePart,
    resonance_content::animation::Skeleton,
)> {
    let installed = crate::test_support::Install::new()?;
    let key = installed.base.native_key(map)?;
    let mut snapshot = installed.base.snapshot();
    let (_, field) =
        resonance_content::field::document::capture_scene(&mut snapshot, &key, || false)?;
    let part = field
        .parts
        .into_iter()
        .find(select)
        .context("missing scenery fixture")?;
    let bytes = std::fs::read(installed.root.join(&part.mesh))?;
    Ok((
        part,
        resonance_content::animation::Skeleton::from_glb(&bytes)?,
    ))
}

pub(crate) fn model_entry(package: &new_game::FieldPackage) -> Result<FieldEntry> {
    Ok(FieldEntry {
        persistent: new_game::initial_progress(&package.menu.session, None)?,
        ..Default::default()
    })
}

pub(crate) fn model_content(
    package: &new_game::FieldPackage,
) -> Arc<resonance_game::menu::Resources> {
    let menu = &package.menu;
    resonance_game::menu::Resources::prepared(menu.files.clone(), menu.session.clone(), None)
}

pub(crate) fn unscripted(
    package: &new_game::FieldPackage,
    entry: FieldEntry,
) -> Result<FieldSession> {
    FieldSession::enter(
        crate::test_support::EMPTY_SCRIPT,
        &package.assets,
        model_content(package),
        entry,
    )
}

/// Assemble the production pose systems' resident data without a renderer.
pub(crate) fn pose_app(
    root: &std::path::Path,
    package: &new_game::FieldPackage,
) -> Result<bevy::prelude::App> {
    use crate::{materials::TitleSurface, test_support::TestApp};
    use bevy::prelude::*;
    let mut app = crate::test_support::image_app(root);
    let mut meshes = Assets::<Mesh>::default();
    let mut surfaces = Assets::<TitleSurface>::default();
    let effects = crate::field_effects::Artwork::load(
        package,
        app.read_resource::<AssetServer>(),
        &mut meshes,
        &mut surfaces,
        None,
    )?;
    app.init_resource::<crate::sparse_animation::affine::Locals>()
        .init_resource::<crate::field_audit::Applied>()
        .insert_resource(effects)
        .insert_resource(meshes)
        .insert_resource(surfaces);
    Ok(app)
}

pub(crate) const SCENE_TIMEOUT: usize = 18_000;
pub(crate) fn dialogue_input() -> FieldInput {
    FieldInput {
        pressed_buttons: [Button::Accept].into(),
        held_buttons: Buttons::default().with(Button::Accept, true),
        ..Default::default()
    }
}

pub(crate) struct Scene {
    pub(crate) field: FieldSession,
    pub(crate) audio: crate::field_audio::validation::Playback,
    files: Arc<resonance_content::prepared::Files>,
}

impl std::ops::Deref for Scene {
    type Target = FieldSession;
    fn deref(&self) -> &FieldSession {
        &self.field
    }
}
impl std::ops::DerefMut for Scene {
    fn deref_mut(&mut self) -> &mut FieldSession {
        &mut self.field
    }
}
impl new_game::FieldPackage {
    /// Resolve fixture edits and gameplay against the same admitted namespace.
    pub(crate) fn story(
        &self,
        story: i32,
        configure: impl FnOnce(&mut FieldEntry, &Library) -> Result<()>,
    ) -> Result<Scene> {
        let data = &self.menu.session;
        let mut entry = FieldEntry {
            persistent: new_game::story_progress(data, story)?,
            available_fields: self.menu.files.catalogue()?.clone(),
            ..Default::default()
        };
        configure(&mut entry, &data.namespace)?;
        Scene::enter(self, entry)
    }
}

impl Scene {
    pub(crate) fn namespace(&self) -> Result<&Library> {
        self.events
            .resources()
            .namespace()
            .map_err(anyhow::Error::msg)
    }

    pub(crate) fn relative_to_camera(
        &self,
        [x, y]: [f32; 2],
        quantize: impl FnOnce(f32) -> f32,
    ) -> [f32; 2] {
        let c = self.events.world.field_camera.as_ref().unwrap();
        let angle = quantize(-(c.target[0] - c.position[0]).atan2(c.target[1] - c.position[1]));
        [
            angle.cos() * x + angle.sin() * y,
            -angle.sin() * x + angle.cos() * y,
        ]
    }
    pub(crate) fn walking(&self, direction: [f32; 2]) -> FieldInput {
        FieldInput {
            direction: self.relative_to_camera(direction, |a| a.to_degrees().trunc().to_radians()),
            ..Default::default()
        }
    }
    pub(crate) fn actor(&self, id: i32) -> &resonance_events::Actor {
        &self.events.world.actors[&id]
    }
    pub(crate) fn actor_mut(&mut self, id: i32) -> &mut resonance_events::Actor {
        self.events.world.actors.get_mut(&id).unwrap()
    }
    pub(crate) fn party(&self) -> &resonance_events::party::Party {
        self.events.world.party.as_ref().unwrap()
    }
    pub(crate) fn party_mut(&mut self) -> &mut resonance_events::party::Party {
        self.events.world.party.as_mut().unwrap()
    }
    pub(crate) fn step(&mut self, input: FieldInput) -> Result<()> {
        if let Some(request) = self.field.pending_skit() {
            let selected = new_game::PreparedSkit::capture(
                self.files.clone(),
                self.field.events.resources().clone(),
                request.key.clone(),
                self.audio.assets(),
                self.field.events.skit_assets()?,
                || false,
            )?;
            self.field.activate_skit(selected.prepared)?;
            self.audio.enter(selected.audio, &mut self.field)?;
        }
        self.field.step(input)?;
        self.audio.step(&mut self.field)
    }
    pub(crate) fn ticks(&mut self, count: usize, input: FieldInput) -> Result<()> {
        for _ in 0..count {
            self.step(input)?;
        }
        Ok(())
    }
    /// Evaluate movement against the current camera on each frame and
    /// inspect the committed state, including any audio or scene handoff.
    pub(crate) fn drive(
        &mut self,
        limit: usize,
        mut input: impl FnMut(&Self, usize) -> FieldInput,
        mut ready: impl FnMut(&mut Self) -> Result<bool>,
    ) -> Result<bool> {
        for tick in 0..limit {
            self.step(input(self, tick))?;
            if ready(self)? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    pub(crate) fn until(
        &mut self,
        input: FieldInput,
        ready: impl FnMut(&mut Self) -> Result<bool>,
    ) -> Result<()> {
        let keys = |_: &Self, tick| FieldInput {
            pressed_buttons: input.pressed_buttons.with(
                Button::Accept,
                input.pressed(Button::Accept) && tick % 2 == 0,
            ),
            ..input
        };
        if self.drive(SCENE_TIMEOUT, keys, ready)? {
            return Ok(());
        }
        anyhow::bail!(
            "field {} timed out; control={}, waits={:?}",
            self.field.field,
            self.player_has_control(),
            self.events.pending_operations()
        )
    }
    pub(crate) fn advance_until(
        &mut self,
        mut ready: impl FnMut(&FieldSession) -> bool,
    ) -> Result<()> {
        self.until(dialogue_input(), |scene| Ok(ready(scene)))
    }
    /// Play dialogue and complete fixture battles and movies through their normal handoffs.
    pub(crate) fn replay(
        &mut self,
        mut finished: impl FnMut(&mut Self) -> Result<bool>,
    ) -> Result<usize> {
        let mut battles = 0;
        self.until(dialogue_input(), |scene| {
            battles += usize::from(
                scene
                    .events
                    .skip_battle_as_victory()
                    .map_err(anyhow::Error::msg)?,
            );
            if let Some(movie) = &scene.events.world.movie
                && movie.operation.is_pending()
            {
                movie.operation.complete(None).map_err(anyhow::Error::msg)?;
            }
            finished(scene)
        })?;
        Ok(battles)
    }
    pub(crate) fn replay_to_control(&mut self) -> Result<usize> {
        self.replay(|scene| {
            anyhow::ensure!(
                scene.events.exploration_error.is_none(),
                "{:?}",
                scene.events.exploration_error
            );
            if scene.events.world.field_transition.is_some() {
                scene.follow_transition()?;
                return Ok(false);
            }
            Ok(scene.player_has_control())
        })
    }
    pub(crate) fn follow_transition(&mut self) -> Result<()> {
        let request = self
            .events
            .world
            .field_transition
            .as_ref()
            .context("field transition")?;
        let package = crate::test_support::capture_field(
            self.namespace()?,
            &request.map,
            &mut Default::default(),
        )?;
        let mut field = package.transition(&self.field)?;
        self.audio.enter(package.audio.clone(), &mut field)?;
        self.files = package.menu.files.clone();
        self.field.events.cancel();
        self.field = field;
        Ok(())
    }
    pub(crate) fn skip_event_step(&mut self) -> Result<bool> {
        let done = self.field.skip_event_step()?;
        if !done {
            self.audio.step(&mut self.field)?;
        }
        Ok(done)
    }
    pub(crate) fn enter(package: &new_game::FieldPackage, entry: FieldEntry) -> Result<Self> {
        let kind = entry.kind;
        let mut field = package.enter(entry)?;
        package.queue_entry(&mut field, kind);
        let audio =
            crate::field_audio::validation::Playback::new(package.audio.clone(), &mut field);
        Ok(Self {
            field,
            audio,
            files: package.menu.files.clone(),
        })
    }
}
