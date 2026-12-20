//! Retain the next endpoint while its committed source and inputs are unchanged.
//! It is never promoted, dispatched to services, or used as simulation input.
use crate::battle::prediction::{Branch, Sample};
use crate::sparse_animation::affine::PoseEndpoint;
use bevy::ecs::change_detection::Tick;
use bevy::prelude::*;
use resonance_events::{Fork, OperationFork, camera::CameraRig};
use resonance_game::{
    MenuInput,
    field::{FieldInput, FieldSession},
};

type TitleSample = (
    resonance_game::menu::script::Frame,
    resonance_events::EventRuntime,
);

pub(super) fn install(app: &mut App) {
    app.add_systems(
        Update,
        (reset, title)
            .chain()
            .after(crate::new_game::transition)
            .before(super::FieldPreparation)
            .before(crate::scene::update_materials)
            .before(crate::scene::animate_field),
    );
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Key {
    Battle(Box<Sample>),
    Field(Tick, FieldInput),
    World(Tick, resonance_game::overworld::Input),
    Menu(Tick, FieldInput),
    Title {
        events: Tick,
        selector: Tick,
        menu: Tick,
        clock: u32,
        input: (MenuInput, MenuInput, MenuInput, FieldInput),
    },
}

/// Exactly one scene owns the cached branch and its operation dependencies.
#[allow(clippy::large_enum_variant)] // Keep scene ownership inline; nested data already uses arenas.
pub(crate) enum Endpoint {
    Field(FieldSession),
    Battle(Box<Branch>),
    Hold,
    World(crate::overworld::Scene),
    Title(TitleSample),
    Menu(resonance_game::menu::Menu),
}

impl Endpoint {
    pub(crate) fn field(&self) -> Option<&FieldSession> {
        match self {
            Self::Field(next) => Some(next),
            _ => None,
        }
    }

    pub(crate) fn world(&self) -> Option<&crate::overworld::Scene> {
        match self {
            Self::World(next) => Some(next),
            _ => None,
        }
    }

    pub(crate) fn menu(&self) -> Option<&resonance_game::menu::Menu> {
        match self {
            Self::Field(next) => next.menu(),
            Self::World(next) => next.session.menu.as_ref(),
            Self::Menu(next) => Some(next),
            Self::Title(..) | Self::Battle(..) | Self::Hold => None,
        }
    }
}

#[derive(Resource, Default)]
pub(crate) struct Prediction {
    cached: Option<Cached>,
    active: bool,
    built: u64,
    reused: u64,
    storage: Option<resonance_game::field::PredictionBuffer>,
    pub alpha: f32,
    reported_error: bool,
}

/// The endpoint and its poses are valid for exactly this source and input.
struct Cached {
    key: Key,
    endpoint: Endpoint,
    sources: OperationFork,
    poses: Option<Vec<PoseEndpoint>>,
}

// Persistent system queries avoid constructing allocating QueryStates per frame.
#[derive(bevy::ecs::system::SystemParam)]
pub(super) struct Scene<'w, 's> {
    checkpoint: Option<Res<'w, super::Checkpoint>>,
    resident: Option<Res<'w, crate::loading::Resident>>,
    models: super::Models<'w, 's>,
    ui: Option<Res<'w, crate::field_ui::Artwork>>,
    images: Option<Res<'w, Assets<Image>>>,
    session: Option<Res<'w, crate::new_game::Session>>,
    controls: Option<Res<'w, super::Controls>>,
}

pub(super) fn reset(
    mut prediction: ResMut<Prediction>,
    options: Option<Res<crate::RunOptions>>,
    fixed: Res<Time<Fixed>>,
    testing: Option<Res<crate::testing::Controls>>,
    loading: Option<Res<crate::new_game::Request>>,
    preferences: Option<Res<crate::config::Preferences>>,
    (session, title): (
        Option<Res<crate::new_game::Session>>,
        Option<Res<crate::saves::title::TitleMenu>>,
    ),
) {
    // Shared enablement gate for every scene; scene systems only check readiness.
    // Readiness is rechecked by the owning scene before publishing the cache.
    // A preparation gap can rebuild render entities even if game time is frozen.
    if !prediction.active {
        prediction.clear();
    }
    prediction.active = false;
    let enabled = crate::input::active_menu(
        session.as_ref().and_then(|session| session.menu()),
        title.as_ref().map(|title| &title.0),
    )
    .and_then(|(_, menu)| menu.preferences())
    .or_else(|| {
        preferences
            .as_ref()
            .map(|preferences| &preferences.settings)
    })
    .is_some_and(|settings| settings.experimental_high_fps);
    prediction.alpha = if options.is_some_and(|o| {
        (o.speculative || enabled) && !o.headless() && o.replay.is_none() && o.capture_at.is_none()
    }) && testing.is_none_or(|t| !t.paused && !t.skipping)
        && loading.is_none_or(|r| !r.starting())
        && !prediction.reported_error
    {
        fixed.overstep_fraction().clamp(0., 1.)
    } else {
        0.
    };
    if prediction.alpha <= 0. {
        prediction.clear();
    } else if prediction.storage.is_none()
        && let Err(error) = prediction.reserve()
    {
        prediction.report_error(&error);
    }
}

pub(super) fn update(mut prediction: ResMut<Prediction>, scene: Scene) {
    if prediction.alpha <= 0.
        || scene.checkpoint.is_some()
        || scene
            .resident
            .as_ref()
            .is_none_or(|r| !r.active.load(std::sync::atomic::Ordering::Acquire))
    {
        return;
    }
    let (Some(session), Some(controls)) = (scene.session, scene.controls) else {
        return;
    };
    if !session.ready_for_field
        || session.audio.is_some()
        || !session.is_field()
        || scene.ui.as_ref().is_none_or(|ui| {
            !ui.menu_published(session.field())
                || scene.images.as_ref().is_none_or(|images| !ui.ready(images))
        })
        || !scene.models.ready(&session)
    {
        return;
    }
    let key = Key::Field(session.last_changed(), controls.field);
    let input = controls.field;
    prediction.predict(key, |sources| {
        let _timer = crate::performance::smoothing_profile::Timer::start(0);
        Ok(session
            .field()
            .predict_next(input, sources)?
            .map_or(Endpoint::Hold, Endpoint::Field))
    });
}

impl Prediction {
    fn clear(&mut self) {
        self.cached = None;
        self.active = false;
    }

    /// Reuse an unchanged endpoint, or release it before rebuilding scene storage.
    /// Committed frames also need an endpoint for their remaining fractional tick.
    pub(crate) fn predict(
        &mut self,
        key: Key,
        visit: impl FnOnce(&mut OperationFork) -> anyhow::Result<Endpoint>,
    ) {
        if !self.reuse(|previous| previous == &key) {
            self.build(|sources| Ok((key, visit(sources)?)));
        }
    }

    /// Keep the four-controller sample in scene storage. A hit borrows it
    /// without copying it, including on visits with no drawable endpoint.
    pub(crate) fn predict_battle(
        &mut self,
        sample: Sample,
        visit: impl FnOnce(&Sample, &mut OperationFork) -> anyhow::Result<Option<Box<Branch>>>,
    ) {
        if !self.reuse(|key| matches!(key, Key::Battle(old) if **old == sample)) {
            self.build(|sources| {
                let next = visit(&sample, sources)?.map_or(Endpoint::Hold, Endpoint::Battle);
                Ok((Key::Battle(Box::new(sample)), next))
            });
        }
    }

    fn reuse(&mut self, matches: impl FnOnce(&Key) -> bool) -> bool {
        if self
            .cached
            .as_ref()
            .is_some_and(|cached| matches(&cached.key) && cached.sources.sources_unchanged())
        {
            self.active = true;
            self.reused += 1;
            return true;
        }
        false
    }

    fn build(&mut self, visit: impl FnOnce(&mut OperationFork) -> anyhow::Result<(Key, Endpoint)>) {
        self.clear();
        let Some(storage) = self.storage.as_mut() else {
            return;
        };
        match storage.branch(visit) {
            Ok(((key, endpoint), sources)) => {
                self.built += 1;
                self.active = true;
                self.cached = Some(Cached {
                    key,
                    endpoint,
                    sources,
                    poses: None,
                });
            }
            Err(error) => self.report_error(&error),
        }
    }

    pub(crate) fn counts(&self) -> [u64; 2] {
        [self.built, self.reused]
    }

    pub(crate) fn poses(&self) -> Option<&[PoseEndpoint]> {
        self.cached
            .as_ref()
            .filter(|_| self.active)?
            .poses
            .as_deref()
    }

    pub(crate) fn retain_poses(&mut self, poses: &[PoseEndpoint]) -> anyhow::Result<()> {
        let storage = self
            .storage
            .as_mut()
            .ok_or_else(|| anyhow::anyhow!("smoothing storage is unavailable"))?;
        let cached = self
            .cached
            .as_mut()
            .ok_or_else(|| anyhow::anyhow!("smoothing endpoint is unavailable"))?;
        cached.poses = Some(storage.retain(|| poses.to_vec())?);
        Ok(())
    }

    pub(crate) fn endpoint(&self) -> Option<&Endpoint> {
        Some(&self.cached.as_ref().filter(|_| self.active)?.endpoint)
    }

    /// The branch and all derived render poses expire together. Its build
    /// number distinguishes new endpoints for the view's scenery and trails.
    pub(crate) fn battle(&mut self) -> Option<(&mut Branch, u64)> {
        let cached = self.cached.as_mut().filter(|_| self.active)?;
        match &mut cached.endpoint {
            Endpoint::Battle(branch) => Some((branch, self.built)),
            _ => None,
        }
    }

    pub(crate) fn world(&self) -> Option<&crate::overworld::Scene> {
        self.endpoint()?.world()
    }

    pub(crate) fn menu(&self) -> Option<&resonance_game::menu::Menu> {
        self.endpoint()?.menu()
    }

    pub(crate) fn title(&self) -> Option<&TitleSample> {
        match self.endpoint()? {
            Endpoint::Title(next) => Some(next),
            _ => None,
        }
    }

    /// Sample in the spare arena. Storage or drawing errors disable prediction
    /// and leave the committed drawing available to the caller.
    pub(crate) fn try_scratch<V, T>(
        &mut self,
        select: fn(&Endpoint) -> Option<&V>,
        work: impl FnOnce(&V, f32) -> anyhow::Result<T>,
    ) -> Option<T> {
        if !self.active {
            return None;
        }
        let next = select(&self.cached.as_ref()?.endpoint)?;
        let result = self.storage.as_mut()?.scratch(|| work(next, self.alpha));
        match result.and_then(|value| value) {
            Ok(value) => Some(value),
            Err(error) => {
                self.report_error(&error);
                None
            }
        }
    }

    pub(crate) fn scratch_scene<T>(&mut self, work: impl FnOnce(&Endpoint, f32) -> T) -> Option<T> {
        self.try_scratch(|scene| Some(scene), |scene, alpha| Ok(work(scene, alpha)))
    }

    pub(crate) fn report_error(&mut self, error: &anyhow::Error) {
        self.clear();
        // This session will never predict again. Escaped allocations keep their
        // own region alive until the last owner releases them.
        self.storage = None;
        self.alpha = 0.;
        if !self.reported_error {
            warn!("Smoothing prediction failed; showing committed state: {error:#}");
            self.reported_error = true;
        }
    }
    pub fn field(&self) -> Option<&FieldSession> {
        self.endpoint()?.field()
    }

    pub fn scratch<T>(&mut self, work: impl FnOnce(&FieldSession, f32) -> T) -> Option<T> {
        self.try_scratch(Endpoint::field, |field, alpha| Ok(work(field, alpha)))
    }
    pub fn reserve(&mut self) -> anyhow::Result<()> {
        self.storage = Some(resonance_game::field::PredictionBuffer::new()?);
        Ok(())
    }
    pub(crate) fn camera(&self, current: &CameraRig) -> Option<&CameraRig> {
        let next = self.field()?.events.world.field_camera.as_ref()?;
        (next.selected == current.selected
            && Vec3::from_array(next.position).distance(Vec3::from_array(current.position)) <= 256.
            && Vec3::from_array(next.target).distance(Vec3::from_array(current.target)) <= 256.)
            .then_some(next)
    }

    pub fn future(&self) -> Option<(&resonance_events::GameWorld, f32)> {
        Some((&self.field()?.events.world, self.alpha))
    }
    pub fn camera_transform(&self, current: &CameraRig) -> Transform {
        let from = super::camera_transform(current);
        let Some(next) = self.camera(current) else {
            return from;
        };
        crate::sparse_animation::affine::interpolate(
            from,
            super::camera_transform(next),
            self.alpha,
        )
    }

    pub fn camera_fov(&self, current: &CameraRig) -> f32 {
        let from = current.fov_degrees();
        self.camera(current)
            .map_or(from, |next| from + (next.fov_degrees() - from) * self.alpha)
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn title(
    mut prediction: ResMut<Prediction>,
    menu: Res<crate::Menu>,
    events: Option<Res<crate::Events>>,
    controls: Res<super::Controls>,
    clock: Res<crate::Clock>,
    ready: Res<crate::timing::Ready>,
    movie: Res<crate::movie::Playback>,
    boot: Res<crate::boot::Playback>,
    session: Option<Res<crate::new_game::Session>>,
    loading: Option<Res<crate::new_game::Request>>,
    title_menu: Option<Res<crate::saves::title::TitleMenu>>,
    selector: Option<Res<crate::saves::title::Selector>>,
    game_over: Option<Res<crate::session_screen::GameOver>>,
    overlay: Option<Res<crate::field_ui::MenuOverlay>>,
    images: Res<Assets<Image>>,
) {
    if prediction.alpha <= 0.
        || session.is_some()
        || loading.is_some_and(|r| r.starting())
        || game_over.is_some()
        || !ready.0
        || movie.active
        || boot.active()
    {
        return;
    }
    if let Some(menu) = title_menu {
        if overlay.is_none_or(|a| !a.ready(&images))
            || menu.0.page() == resonance_game::menu::Page::Customize && menu.0.resources.is_none()
        {
            return;
        }
        let input = controls.field.for_menu_prediction();
        let key = Key::Menu(menu.last_changed(), input);
        prediction.predict(key, |_| {
            let mut next = menu.0.clone();
            next.step(input);
            Ok(Endpoint::Menu(next))
        });
    } else if let (Some(events), Some(selector)) = (events, selector) {
        if selector.draws() && overlay.is_none_or(|art| !art.ready(&images)) {
            return;
        }
        let mut time = clock.0;
        time.advance();
        let pending = &controls.title;
        let input = pending.clone().consume(time);
        let key = Key::Title {
            events: events.last_changed(),
            selector: selector.last_changed(),
            menu: menu.last_changed(),
            clock: time.tick(),
            input: (input, pending.pressed, pending.held, controls.field),
        };
        prediction.predict(key, |sources| {
            let mut next = events.0.fork(sources);
            next.step()?;
            let mut state = menu.0;
            let mut selector = (*selector).clone();
            let (action, _) = selector.step(
                &mut state,
                input,
                pending.pressed,
                pending.held,
                controls.field,
            )?;
            Ok(if action.is_none() {
                Endpoint::Title((selector.frame().cloned().unwrap_or_default(), next))
            } else {
                Endpoint::Hold
            })
        });
    }
}

pub(crate) fn view(
    world: &resonance_events::GameWorld,
    prediction: Option<&Prediction>,
) -> Transform {
    let Some(camera) = &world.field_camera else {
        return Transform::IDENTITY;
    };
    prediction.map_or_else(
        || super::camera_transform(camera),
        |p| p.camera_transform(camera),
    )
}
/// Follow short periodic scrolls. Callers must identify scroll channels first:
/// a small delta can also be an atlas-row change and must remain discrete.
pub(crate) fn uv_offsets(from: Vec4, to: Vec4, alpha: f32) -> Vec4 {
    let delta = (to - from)
        .to_array()
        .map(resonance_content::wrapped_scroll_delta);
    from + Vec4::from_array(delta) * alpha
}

pub(crate) fn uv_scrolls(from: Vec4, to: Vec4, scrolls: [bool; 2], alpha: f32) -> Vec4 {
    let smooth = uv_offsets(from, to, alpha);
    Vec4::from_array(std::array::from_fn(|i| {
        if scrolls[i / 2] { smooth[i] } else { from[i] }
    }))
}

/// Material, shadow and pose endpoints must agree about actor discontinuities.
pub(crate) fn continuous_actor(
    from: &resonance_events::Actor,
    to: &resonance_events::Actor,
) -> bool {
    from.instance == to.instance
        && from.model_resource() == to.model_resource()
        && from.field_model_pose().visible() == to.field_model_pose().visible()
        && from.attachment.as_ref().map(|a| (a.actor, &a.bone))
            == to.attachment.as_ref().map(|a| (a.actor, &a.bone))
        && Vec3::from_array(from.field_model_pose().position)
            .distance(Vec3::from_array(to.field_model_pose().position))
            <= 128.
}

pub(crate) fn continuous_pose(
    from: &resonance_events::Actor,
    to: &resonance_events::Actor,
) -> bool {
    from.field_model_pose().secondary_motion_disabled
        == to.field_model_pose().secondary_motion_disabled
        && continuous_actor(from, to)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{input::Controls, test_support::TestApp};

    fn smoothing(app: &mut App, enabled: bool) {
        app.edit_resource::<crate::config::Preferences>()
            .settings
            .experimental_high_fps = enabled;
    }

    #[test]
    fn title_smoothing_follows_fixed_updates_and_preserves_committed_state() {
        use crate::saves::title::{Selector, selector_tests};
        use bevy::time::TimeUpdateStrategy;
        use std::time::Duration;
        const OPACITY: &str = "menu::title_state::opacity";
        let current = |app: &App| app.read_resource::<Selector>().ui().get(OPACITY, -1);
        let step = resonance_game::clock::UPDATE_STEP;
        for frames in [1, 2, 4, 8] {
            let mut app = crate::timing::tests::title(resonance_game::TitleSession {
                reveal_requested: true,
                ..default()
            });
            app.insert_resource(Time::<Fixed>::from_duration(step))
                .insert_resource(crate::test_support::run_options(""))
                .insert_resource(crate::Events(crate::test_support::empty_events()))
                .insert_resource(crate::timing::Ready(true))
                .init_resource::<crate::config::Preferences>()
                .init_resource::<crate::Clock>()
                .init_resource::<crate::diagnostics::Diagnostics>()
                .init_resource::<Assets<Image>>()
                .init_resource::<Assets<crate::TitleText>>()
                .init_resource::<Assets<crate::TitleOutput>>()
                .init_resource::<Prediction>()
                .add_systems(
                    FixedUpdate,
                    (crate::timing::advance_clock, crate::advance).chain(),
                )
                .add_systems(Update, (crate::scene::animate_field, crate::layout).chain());
            install(&mut app);
            let image = app.add_asset(Image::default());
            let art = crate::Art {
                images: vec![image],
                slots: vec![resonance_game::menu::script::paint::query::TitleSlot {
                    count: 1,
                    row: -1,
                    sizes: [[16.; 2]; 2],
                    ..default()
                }],
            };
            let mut quads = art.quads(
                default(),
                &mut app.edit_resource::<Assets<crate::TitleText>>(),
            );
            let quad = quads.pop().unwrap();
            let material = quad.1.0.clone();
            app.insert_resource(art);
            app.world_mut().spawn(quad);
            app.update();
            assert!(app.read_resource::<Prediction>().storage.is_none());
            smoothing(&mut app, true);
            // Offset the render cadence from the simulation boundary, as a
            // window's refresh naturally does, including at one frame per tick.
            let mut elapsed = Duration::from_millis(5);
            app.insert_resource(TimeUpdateStrategy::ManualDuration(elapsed));
            app.update();
            assert_eq!(app.read_resource::<Prediction>().counts(), [1, 0]);
            let frame = step / frames;
            app.insert_resource(TimeUpdateStrategy::ManualDuration(frame));
            for _ in 0..12 * frames {
                let prediction = app.read_resource::<Prediction>();
                let before = prediction.counts();
                let bytes = prediction.storage.as_ref().unwrap().used_bytes();
                let tick = app.read_resource::<crate::Menu>().0.tick;
                app.update();
                elapsed += frame;
                crate::playthrough::check_exit(&app).unwrap();
                let expected_tick = (elapsed.as_nanos() / step.as_nanos()) as u32;
                let world = app.world();
                let prediction = world.resource::<Prediction>();
                let (frame, events) = prediction.title().unwrap();
                let changed = u64::from(expected_tick != tick);
                resonance_content::observe! {format_args!("{frames} frames per tick at {elapsed:?}");
                    world.resource::<crate::Menu>().0.tick => expected_tick;
                    current(&app) => 8 * expected_tick as i32;
                    world.resource::<crate::Events>().0.tick() => expected_tick;
                    world.resource::<crate::Clock>().0.tick() => expected_tick;
                    events.tick() => expected_tick + 1;
                    frame.value(OPACITY) => Some(8 * (expected_tick + 1) as i32);
                    prediction.counts() => [before[0]+changed, before[1]+1-changed];
                }
                if changed == 0 {
                    assert_eq!(prediction.storage.as_ref().unwrap().used_bytes(), bytes);
                }
                // Observe the actual published title material, with a known
                // eight-alpha-units-per-tick fade independent of the sampler.
                let opacity = world.asset(&material).opacity_pulse.x;
                let expected = 8. * elapsed.as_secs_f64() / step.as_secs_f64() / 255.;
                assert!(
                    (f64::from(opacity) - expected).abs() < 0.000001,
                    "{frames} frames per tick at {elapsed:?}: opacity {opacity}, expected {expected}"
                );
            }
            app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::ZERO));
            let tick = app.read_resource::<crate::Menu>().0.tick;
            let before = app.read_resource::<Prediction>().counts();
            let counts = |app: &App| app.read_resource::<Prediction>().counts();
            app.edit_resource::<Controls>().title.pressed.reveal = true;
            app.update();
            assert_eq!(counts(&app), [before[0] + 1, before[1]]);
            assert!(app.read_resource::<Controls>().title.pressed.reveal);
            assert_eq!(app.read_resource::<crate::Menu>().0.tick, tick);
            app.update();
            assert_eq!(counts(&app), [before[0] + 1, before[1] + 1]);
            // A source edit with no simulation tick also invalidates the cache.
            app.edit_resource::<crate::Events>().0.world.random_state = 123;
            app.update();
            assert_eq!(counts(&app), [before[0] + 2, before[1] + 1]);
            // A language switch can replace only the selector at the same tick.
            let committed = current(&app);
            let custom = selector_tests::prepared(
                Some(
                    r#"
                script menu;
                use game::ui;
                use menu::title_state;
                pub task run() {
                    await ui::next_tick();
                    title_state::opacity = 217;
                    await ui::next_tick();
                }
                "#,
                ),
                None,
                app.read_resource::<crate::Menu>().0,
                &[(OPACITY, committed)],
            )
            .unwrap();
            app.insert_resource(custom);
            app.update();
            let prediction = app.read_resource::<Prediction>();
            assert_eq!(prediction.title().unwrap().0.value(OPACITY), Some(217));
            assert_eq!(current(&app), 8 * tick as i32);
            app.edit_resource::<crate::timing::Ready>().0 = false;
            app.update();
            assert!(app.read_resource::<Prediction>().title().is_none());
            app.edit_resource::<crate::timing::Ready>().0 = true;
            smoothing(&mut app, false);
            app.update();
            assert_eq!(app.read_resource::<Prediction>().alpha, 0.);
            assert!(app.read_resource::<Prediction>().cached.is_none());
            smoothing(&mut app, true);
            for mode in 0..3 {
                let mut options = crate::test_support::run_options("");
                match mode {
                    0 => options.capture = Some("capture".into()),
                    1 => options.replay = Some("replay".into()),
                    _ => options.capture_at = Some(crate::CaptureAt::TitleTick(1)),
                }
                app.insert_resource(options);
                app.update();
                assert_eq!(app.read_resource::<Prediction>().alpha, 0.);
                assert!(app.read_resource::<Prediction>().title().is_none());
            }
        }
    }

    fn reserved() -> Prediction {
        let mut prediction = Prediction::default();
        prediction.reserve().unwrap();
        prediction
    }

    fn menu_prediction(prediction: &mut Prediction, tick: u32) -> Key {
        use resonance_game::menu::{Menu, Mode, Page};
        let key = Key::Menu(Tick::new(tick), default());
        prediction.predict(key.clone(), |_| {
            Ok(Endpoint::Menu(Menu::new(
                Page::Slots(Mode::Load),
                None,
                false,
            )))
        });
        key
    }

    #[test]
    fn cached_scene_and_pose_endpoints_share_scene_storage_and_release_before_reuse() {
        let mut prediction = reserved();
        let calls = resonance_game::simulation_memory::system_calls();
        for tick in 0..20 {
            let key = menu_prediction(&mut prediction, tick);
            prediction
                .retain_poses(&[PoseEndpoint {
                    entity: Entity::PLACEHOLDER.into(),
                    poses: crate::sparse_animation::affine::PosePair::new(
                        Transform::IDENTITY.into(),
                        Transform::from_xyz(1., 2., 3.).into(),
                    ),
                    space: crate::sparse_animation::affine::PoseSpace::Local,
                }])
                .unwrap();
            let address = prediction.poses().unwrap().as_ptr();
            for _ in 0..10 {
                prediction.active = false;
                prediction.predict(key.clone(), |_| panic!("unchanged endpoint was rebuilt"));
                assert_eq!(prediction.poses().unwrap().as_ptr(), address);
                // Retained poses must never occupy the transient scratch slot.
                prediction
                    .scratch_scene(|_, _| {
                        use symphonia_script::{Width::S32, vm::Memory};
                        let mut scratch = Memory::default();
                        assert_eq!(scratch.read(0, S32).unwrap(), 0);
                        scratch.write(0, S32, 1).unwrap();
                    })
                    .unwrap();
            }
        }
        prediction.clear();
        assert_eq!(resonance_game::simulation_memory::system_calls(), calls);
    }

    #[test]
    fn escaped_scratch_disables_prediction_without_overwriting_live_storage() {
        let mut prediction = reserved();
        menu_prediction(&mut prediction, 1);
        prediction.alpha = 0.5;
        // Selecting another scene must not enter scratch memory or call the renderer.
        assert_eq!(prediction.scratch(|_, _| panic!("not a field")), None::<()>);
        let retained = prediction.scratch_scene(|_, _| vec![7u8; 128]).unwrap();
        resonance_content::observe!(
            prediction.scratch_scene(|_, _| panic!("arena still in use")) => None::<()>,
            prediction.reported_error,
            prediction.storage.is_none(),
            prediction.endpoint().is_none(),
            prediction.alpha => 0.,
            retained => [7; 128],
        );
        drop(retained);
        assert_eq!(
            prediction.scratch_scene(|_, _| panic!("disabled")),
            None::<()>
        );
    }

    #[test]
    fn small_atlas_steps_never_sample_between_rows_while_scrolls_wrap() {
        assert_eq!(
            uv_scrolls(Vec4::ZERO, Vec4::splat(0.25), [true, false], 0.5),
            Vec4::new(0.125, 0.125, 0., 0.)
        );
        let from = Vec4::new(0., 30. / 32., 0.99, 2.02);
        let to = Vec4::new(0., 31. / 32., 0.01, 0.02);
        for alpha in [0., 0.25, 0.5, 0.75, 0.999] {
            let value = uv_scrolls(from, to, [false, true], alpha);
            assert_eq!(value.y, from.y);
            assert!((value.w - from.w).abs() < 0.00001);
            assert!((value.z - (0.99 + 0.02 * alpha)).abs() < 0.00001);
        }
    }
    #[test]
    fn held_predictions_reuse_dependencies_and_release_their_arena_on_invalidation() {
        use bevy::ecs::change_detection::Tick;
        use std::sync::{
            Arc,
            atomic::{AtomicBool, Ordering},
        };
        let key = Key::Menu(Tick::new(1), Default::default());
        let flag = Arc::new(AtomicBool::new(false));
        let mut prediction = reserved();
        let capture = |sources: &mut OperationFork| {
            sources.fork_flag(&flag);
            Ok(Endpoint::Hold)
        };
        prediction.predict(key.clone(), capture);
        let mut world = World::new();
        let mut options = crate::test_support::run_options("");
        options.speculative = true;
        world.insert_resource(options);
        let mut fixed = Time::<Fixed>::default();
        fixed.accumulate_overstep(std::time::Duration::from_millis(5));
        world.insert_resource(fixed);
        world.insert_resource(prediction);
        for _ in 0..30 {
            world.run_once(reset);
            let mut p = world.resource_mut::<Prediction>();
            p.predict(key.clone(), |_| {
                panic!("unchanged held endpoint was rebuilt")
            });
            assert!(
                p.field().is_none()
                    && p.battle().is_none()
                    && p.menu().is_none()
                    && p.title().is_none()
            );
        }
        assert_eq!(world.resource::<Prediction>().counts(), [1, 30]);
        // A callback can invalidate a held result without mutating the session.
        flag.store(true, Ordering::Release);
        let mut input = resonance_game::field::FieldInput::default();
        input.scroll_pressed[0] = true;
        let input_key = Key::Menu(Tick::new(4), input);
        {
            let mut p = world.resource_mut::<Prediction>();
            p.predict(key.clone(), capture);
            assert_eq!(p.counts(), [2, 30]);
            for tick in 2..5 {
                p.predict(Key::Menu(Tick::new(tick), Default::default()), capture);
                assert_eq!(p.counts(), [u64::from(tick) + 1, 30]);
            }
            p.predict(input_key.clone(), capture);
            assert_eq!(p.counts(), [6, 30]);
        }
        // Readiness must still be checked each frame. A missed visit clears the cache.
        world.run_once(reset);
        world.run_once(reset);
        let mut p = world.resource_mut::<Prediction>();
        assert!(p.cached.is_none());
        p.predict(input_key, capture);
        assert_eq!(p.counts(), [7, 30]);
    }
}
