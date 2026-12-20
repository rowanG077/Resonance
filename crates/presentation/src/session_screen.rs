//! Terminal session screens use captured artwork and the shared save browser.
use super::*;
use crate::input::Controls as PlayerInput;
use crate::materials::TitleOutput;
use crate::native::DistanceFog;
use crate::{Events, Menu, PendingAudio, audio, new_game, saves};
use crate::{game_over, loading};
use resonance_events::session_screen::Target;
use std::sync::atomic::Ordering;

#[derive(Resource)]
pub(crate) struct Title {
    pub events: Option<resonance_events::EventRuntime>,
    pub audio: Option<audio::PlaybackAssets>,
    pub files: Option<Arc<Files>>,
    pub menu_scripts: Arc<resonance_game::menu::script::Catalog>,
}

#[derive(Resource)]
pub(crate) struct GameOver {
    selected: usize,
    choices: [UiDraw; 2],
    #[cfg(test)]
    art: resonance_content::game_over::Art,
    entity: Entity,
}

impl GameOver {
    pub(crate) fn diagnostic(&self) -> serde_json::Value {
        serde_json::json!({ "selected": self.selected })
    }
}

pub(crate) fn install(app: &mut App) {
    app.add_systems(FixedUpdate, advance.in_set(crate::timing::Tick::Screen));
}

pub(crate) fn update(world: &mut World) {
    super::credits::retire_cancelled(world);
    let Some(target) = world
        .get_resource::<new_game::Session>()
        .and_then(|session| session.events.world.screen_request.as_ref())
        .map(|request| request.target)
    else {
        return;
    };
    if target != Target::Title && !new_game::scene_ready(world) {
        return;
    }
    let result = match target {
        Target::Title => enter_title(world, TitleEntry::Return),
        Target::GameOver => show_game_over(world),
        Target::Credits => super::credits::start(world),
    };
    if let Err(error) = result {
        crate::diagnostics::fatal(world, "Session screen failed", error);
    }
}

pub(crate) fn reset_input(world: &mut World) {
    let mut controls = world.resource_mut::<PlayerInput>();
    controls.title.reset_edges();
    controls.clear_actions();
}

pub(crate) fn cancel_session(world: &mut World) {
    new_game::Request::cancel(world);
    if let Some(mut session) = world.remove_resource::<new_game::Session>() {
        session.events.cancel();
    }
}
fn retire_session(world: &mut World) {
    cancel_session(world);

    world.remove_resource::<new_game::TransitionFailure>();
    saves::title::retire(world);
    crate::field_audio::retire(world);
    TitleOutput::update(&mut world.resource_mut(), |b| *b = Vec4::X);
    let resident = world.resource::<loading::Resident>();
    resident.active.store(false, Ordering::Release);
    resident.files.install(None);
    crate::testing::reset(world);
    reset_input(world);
}

pub(crate) fn retire(world: &mut World) {
    super::credits::retire(world);
    if let Some(game_over) = world.remove_resource::<GameOver>() {
        world.despawn(game_over.entity);
    }
}

#[derive(PartialEq)]
pub(crate) enum TitleEntry {
    Return,
    Load,
    Recover,
}

pub(crate) fn enter_title(world: &mut World, entry: TitleEntry) -> Result<()> {
    // Build the new event lifetime before cancelling the failed field.
    let recovery = entry == TitleEntry::Recover;
    let title = world.resource::<Title>();
    let session = resonance_game::TitleSession {
        has_saves: saves::has_saves(world),
        reveal_requested: !recovery,
        sound_test: recovery && world.resource::<Menu>().0.sound_test,
        ..default()
    };
    let ui = crate::battle::MenuMemory::retained(world);
    let selector = saves::title::Selector::open(title.menu_scripts.clone(), session, ui)?;
    let events = title
        .events
        .as_ref()
        .map(resonance_events::EventRuntime::fresh)
        .transpose();
    let audio = title.audio.clone();
    let files = title.files.clone();
    let events = if recovery {
        let events = crate::diagnostics::policy(world)
            .attempt("title return script", events)?
            .flatten();
        game_over::retire_defeat(world, audio);
        events
    } else {
        let events = events?;
        retire_session(world);
        retire(world);
        world.insert_resource(PendingAudio(audio));
        events
    };
    let resident = world.resource::<loading::Resident>();
    resident.files.install(files);
    resident.active.store(false, Ordering::Release);
    world.insert_resource(selector);
    world.insert_resource(Menu(session));
    if let Some(events) = events {
        world.insert_resource(Events(events));
    }
    crate::scene::resume_title(world);
    use crate::{TitleQuad, glow::GlowMesh, scene::PartRoot};
    if recovery {
        type Roots = Or<(With<TitleQuad>, With<PartRoot>, With<GlowMesh>)>;
        for mut visibility in world
            .query_filtered::<&mut Visibility, Roots>()
            .iter_mut(world)
        {
            *visibility = Visibility::Inherited;
        }
    } else {
        let mut titles = world.query_filtered::<Entity, Or<(With<TitleQuad>, With<PartRoot>)>>();
        for entity in titles.iter(world).collect::<Vec<_>>() {
            world.entity_mut(entity).insert(Visibility::Inherited);
        }
    }
    if recovery || world.contains_resource::<crate::title_field::Scene>() {
        let projection =
            crate::title_field::projection(world.resource::<crate::display::Display>().0.aspect());
        for (mut camera, mut fog) in world
            .query_filtered::<(&mut Projection, &mut DistanceFog), With<crate::FieldCamera>>()
            .iter_mut(world)
        {
            *camera = projection.clone();
            *fog = DistanceFog::default();
        }
    }
    if entry == TitleEntry::Load {
        world.insert_resource(saves::title::TitleMenu::open(
            world,
            resonance_game::TitleAction::Load,
        )?);
    }
    Ok(())
}

fn game_over_text(
    font: &BitmapFont,
    art: &resonance_content::game_over::Art,
    selected: usize,
    image: Handle<Image>,
) -> Result<UiDraw> {
    let mut batch = Batch::default();
    for (i, text) in art.choices.iter().enumerate() {
        skit::centered(
            &mut batch,
            font,
            text,
            240. + i as f32 * 36.,
            24.,
            if i == selected { 1. } else { 0.35 },
            false,
        )?;
    }
    skit::centered(&mut batch, font, &art.caption, 416., 20., 1., false)?;
    Ok(UiDraw::new(
        19.,
        Surface::new(image, [font.width, font.height]),
        batch,
    ))
}

fn show_game_over(world: &mut World) -> Result<()> {
    let resident = world.resource::<loading::Resident>();
    let files = resident
        .files
        .get()
        .as_deref()
        .context("game-over needs prepared scene resources")?
        .clone();
    let data = resonance_game::game_over::Assets::from_prepared(files)?;
    let background = if let Some(art) = world
        .get_resource::<Resident>()
        .and_then(Resident::game_over)
    {
        art.background_image().clone()
    } else {
        let formats = world
            .get_resource::<bevy::image::CompressedImageFormatSupport>()
            .map_or(CompressedImageFormats::NONE, |formats| formats.0);
        let image = GameOverArt::background(&data, formats)?;
        world.resource_mut::<Assets<Image>>().add(image)
    };
    let font = data.font;
    let art = data.art;
    let image = font_image(world, &font.texture)?;
    // A session request has two static choices, unlike a battle fade.
    let choices = [
        game_over_text(&font, &art, 0, image.clone())?,
        game_over_text(&font, &art, 1, image)?,
    ];
    retire_session(world);
    let entity = world
        .spawn(UiCanvas::with(vec![
            UiDraw::new(18., Surface::plain(background), Batch::screen(1.)),
            choices[0].clone(),
        ]))
        .id();
    world.insert_resource(GameOver {
        selected: 0,
        choices,
        #[cfg(test)]
        art,
        entity,
    });
    Ok(())
}

fn advance(world: &mut World) {
    if !world.contains_resource::<GameOver>() {
        return;
    }
    let clock = world.resource::<crate::Clock>().0;
    let mut controls = world.resource_mut::<PlayerInput>();
    controls.accept();
    let input = controls.title.consume(clock);
    controls.clear_actions();
    if input.up || input.down {
        let mut game_over = world.resource_mut::<GameOver>();
        game_over.selected ^= 1;
        let entity = game_over.entity;
        let choice = game_over.choices[game_over.selected].clone();
        world.get::<UiCanvas>(entity).unwrap().draws()[1] = choice;
    }
    if input.accept {
        let entry = match world.resource::<GameOver>().selected {
            0 => TitleEntry::Load,
            _ => TitleEntry::Return,
        };
        if let Err(error) = enter_title(world, entry) {
            crate::diagnostics::fatal(world, "Title return failed", error);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::prelude::*;

    #[test]
    #[ignore = "requires RESONANCE_TEST_ASSETS; runs with edited game-over text and no output devices"]
    fn game_over_load_and_quit_restore_the_title_and_release_the_field() -> Result<()> {
        use crate::loading::Resident;
        use resonance_content::game_over::{Art, document};
        let install = crate::test_support::Install::new()?;
        let mut edited = install.base.document::<Art>(document::PATH)?.clone();
        let layer = crate::test_support::Overlay::new()?;
        edited.caption = "Try again?".into();
        edited.choices = ["Load a save".into(), "Back to title".into()];
        layer.save(document::PATH, &edited)?;
        let library = layer.open(&install.root)?;
        let (files, title_art) = crate::test_support::capture(&library, |snapshot| {
            let (title, _) = resonance_content::startup::capture(snapshot, false)?;
            resonance_content::preparation::ui(snapshot)?;
            resonance_content::preparation::scripts(snapshot)?;
            Ok(title.artwork)
        })?;
        let title_files = Arc::new(files);
        let mut app = App::new();
        saves::install(
            &mut app,
            &saves::SaveOptions {
                directory: Some(install.path("slots")),
                ..default()
            },
            false,
        )?;
        fixture::images(&mut app, &install.root)
            .init_resource::<Assets<Mesh>>()
            .init_resource::<Assets<crate::materials::TitleText>>()
            .init_resource::<Assets<TitleOutput>>()
            .init_resource::<crate::loading::Resident>()
            .init_resource::<PlayerInput>()
            .init_resource::<crate::audio::MenuSounds>()
            .init_resource::<crate::display::Display>()
            .init_resource::<crate::Clock>()
            .insert_resource(PendingAudio(None))
            .insert_resource(Title {
                events: None,
                audio: None,
                files: Some(title_files.clone()),
                menu_scripts: Arc::new(resonance_game::menu::script::Catalog::prepare(
                    &title_files,
                )?),
            })
            .insert_resource(crate::Art::new(&title_art, vec![default(); 17]));
        let output = fixture::title_output(&mut app);
        let world = app.world_mut();
        let files = |world: &World| world.resource::<Resident>().files.get();
        let check_reset = |world: &mut World, change: fn(&mut World) -> Result<()>| -> Result<()> {
            world.edit_asset(&output).brightness = Vec4::Y;
            change(world)?;
            assert_eq!(world.asset(&output).brightness, Vec4::X);
            Ok(())
        };
        let title = world.spawn_node((
            crate::scene::PartRoot,
            crate::model_asset::Root,
            crate::model_asset::Batch::<crate::TitleSurface>::fixture(
                Arc::new(crate::model_asset::Data::fixture([0])),
                &[default()],
            ),
            Visibility::Inherited,
        ));
        for selected in [0, 1] {
            let session = new_game::Session::start(&library, None)?;
            let data =
                resonance_game::game_over::Assets::from_prepared(session.files().as_ref().clone())?;
            let _prepared = world
                .resource::<AssetServer>()
                .load::<Image>(data.font.texture);
            new_game::activate(world, session);
            assert!(world.get::<crate::model_asset::Batch>(title).is_none());
            assert_eq!(*world.get::<Visibility>(title).unwrap(), Visibility::Hidden);
            check_reset(world, show_game_over)?;
            let over = world.resource::<GameOver>();
            observe!("game-over screen";
                over.art.caption => edited.caption;
                over.art.choices => edited.choices;
                !world.contains_resource::<new_game::Session>();
                files(world).is_none();
            );
            let entity = over.entity;
            let mut controls = world.resource_mut::<PlayerInput>();
            controls.accepted = false;
            controls.title.pressed.down = selected == 1;
            controls.title.pressed.accept = true;
            check_reset(world, |world| {
                advance(world);
                Ok(())
            })?;
            let selector = world.resource::<saves::title::Selector>();
            observe!(format_args!("title after game-over choice {selected}");
                !world.contains_resource::<GameOver>();
                world.contains_resource::<crate::TitleActive>();
                world.get::<crate::model_asset::Batch>(title).is_some();
                Arc::ptr_eq(&files(world).unwrap(), &title_files);
                world.get_entity(entity).is_err();
                *world.component::<Visibility>(title) => Visibility::Inherited;
                world.contains_resource::<saves::title::TitleMenu>() => (selected == 0);
                world.resource::<PlayerInput>().accepted;
                !world.resource::<PlayerInput>().title.pressed.accept;
                selector.ui().get("menu::title_state::revealed", 0) => 1;
            );
        }
        Ok(())
    }
}
