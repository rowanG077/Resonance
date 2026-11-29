//! Terminal session screens use captured artwork and the shared save browser.
use super::*;
use crate::materials::TitleOutput;
use crate::native::{DistanceFog, MeshMaterial2d};
use crate::{Events, Menu, PendingAudio, PendingInput, audio, new_game, saves};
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
    font: BitmapFont,
    art: resonance_content::game_over::Art,
    entities: [Entity; 2],
}

pub(crate) fn install(app: &mut App) {
    app.add_systems(
        FixedUpdate,
        advance
            .before(crate::advance)
            .before(crate::field_view::advance_live),
    );
}

pub(crate) fn update(world: &mut World) {
    super::credits::retire_cancelled(world);
    let Some(target) = world
        .get_resource::<new_game::Session>()
        .and_then(|session| session.events().world.screen_request.as_ref())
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

fn reset_input(world: &mut World) {
    let held = world.resource::<PendingInput>().held;
    world.insert_resource(PendingInput { held, ..default() });
    world
        .resource_mut::<crate::field_view::Controls>()
        .consume();
}

pub(crate) fn cancel_session(world: &mut World) {
    crate::overworld::warm::Candidate::abort(world);
    if let Some(mut session) = world.remove_resource::<new_game::Session>() {
        session.events_mut().cancel();
    }
}
fn retire_session(world: &mut World) {
    cancel_session(world);
    world.remove_resource::<loading::Pending>();
    world.remove_resource::<loading::FieldPending>();
    world.remove_resource::<loading::WorldPending>();
    world.remove_resource::<new_game::Request>();
    world.remove_resource::<new_game::TransitionFailure>();
    saves::title::retire(world);
    crate::field_audio::retire(world);
    TitleOutput::update(&mut world.resource_mut(), |b| *b = Vec4::X);
    let resident = world.resource::<loading::Resident>();
    resident.active.store(false, Ordering::Release);
    *resident.files.write().unwrap() = None;
    if let Some(mut controls) = world.get_resource_mut::<crate::testing::Controls>() {
        *controls = default();
        let mut time = world.resource_mut::<Time<Virtual>>();
        time.unpause();
        time.set_relative_speed(1.);
    }
    reset_input(world);
}

pub(crate) fn retire(world: &mut World) {
    super::credits::retire(world);
    if let Some(game_over) = world.remove_resource::<GameOver>() {
        for entity in game_over.entities {
            world.despawn(entity);
        }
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
    *resident.files.write().unwrap() = files;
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
) -> Result<UiGeometry> {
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
    Ok(batch.geometry([font.width, font.height]))
}

fn show_game_over(world: &mut World) -> Result<()> {
    let resident = world.resource::<loading::Resident>();
    let files = resident
        .files
        .read()
        .unwrap()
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
    let geometry = game_over_text(&font, &art, 0)?;
    let mut surfaces = world.resource_mut::<Assets<Surface>>();
    let [back, letters] =
        [background, image].map(|image| MeshMaterial2d(surfaces.add(Surface::plain(image))));
    retire_session(world);
    let background = world
        .spawn((
            Batch::screen(1.).geometry([1; 2]),
            back,
            Transform::from_xyz(0., 0., 18.),
        ))
        .id();
    let text = world
        .spawn((geometry, letters, Transform::from_xyz(0., 0., 19.)))
        .id();
    world.insert_resource(GameOver {
        selected: 0,
        font,
        art,
        entities: [background, text],
    });
    Ok(())
}

fn advance(world: &mut World) {
    if !world.contains_resource::<GameOver>() {
        return;
    }
    let clock = world.resource::<crate::Clock>().0;
    let input = world.resource_mut::<PendingInput>().consume(clock);
    world
        .resource_mut::<crate::field_view::Controls>()
        .consume();
    if input.up || input.down {
        let mut game_over = world.resource_mut::<GameOver>();
        game_over.selected ^= 1;
        match game_over_text(&game_over.font, &game_over.art, game_over.selected) {
            Ok(geometry) => {
                let entity = game_over.entities[1];
                world.entity_mut(entity).insert(geometry);
            }
            Err(error) => {
                crate::diagnostics::fatal(world, "Game over text failed", error);
            }
        }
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
    use std::sync::Arc;

    #[test]
    #[ignore = "requires RESONANCE_TEST_ASSETS; runs with edited game-over text and no output devices"]
    fn game_over_load_and_quit_restore_the_title_and_release_the_field() -> Result<()> {
        use resonance_content::{
            diagnostics::Diagnostics,
            game_over::{Art, document},
            library::Library,
            session,
        };
        let root = crate::test_support::installed_assets()?;
        let mut edited = Library::open(&root, &[])?
            .document::<Art>(document::PATH)?
            .clone();
        let layer = tempfile::tempdir()?;
        resonance_content::library::init_mod(layer.path())?;
        let path = layer.path().join(document::PATH);
        fs::create_dir_all(path.parent().unwrap())?;
        edited.caption = "Try again?".into();
        edited.choices = ["Load a save".into(), "Back to title".into()];
        fs::write(path, serde_json::to_vec_pretty(&edited)?)?;
        let library = Library::open_paths(&root, &[layer.path().to_owned()])?;
        let mut snapshot = library.snapshot();
        let (title, _) = resonance_content::startup::capture(&mut snapshot, false, &|| false)?;
        let title_art = title.artwork;
        resonance_content::preparation::ui(&mut snapshot, &Diagnostics::new(true), &|| false)?;
        resonance_content::preparation::scripts(&mut snapshot, &|| false)?;
        let title_files = Arc::new(resonance_content::prepared::Files::from_snapshot(
            snapshot,
            || false,
            Diagnostics::new(true),
        )?);
        let mut app = App::new();
        let saves = tempfile::tempdir()?;
        saves::install(
            &mut app,
            &saves::SaveOptions {
                directory: Some(saves.path().into()),
                ..default()
            },
            false,
        )?;
        app.add_plugins((
            MinimalPlugins,
            AssetPlugin {
                file_path: root.to_string_lossy().into_owned(),
                ..default()
            },
        ))
        .init_asset::<Image>()
        .init_resource::<Assets<Mesh>>()
        .init_resource::<Assets<Surface>>()
        .init_resource::<Assets<crate::materials::TitleText>>()
        .init_resource::<Assets<TitleOutput>>()
        .init_resource::<crate::loading::Resident>()
        .init_resource::<crate::field_view::Controls>()
        .init_resource::<crate::audio::MenuSounds>()
        .init_resource::<crate::display::Display>()
        .init_resource::<PendingInput>()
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
        .insert_resource(crate::Art {
            manifest: title_art,
            images: vec![crate::TitleImage::default(); 17],
        });
        let world = app.world_mut();
        let output = world
            .resource_mut::<Assets<TitleOutput>>()
            .add(TitleOutput {
                overlay: None,
                source: Handle::default(),
                brightness: Vec4::X,
            });
        let title = world
            .spawn((
                crate::scene::PartRoot,
                WorldAssetRoot(Handle::default()),
                Visibility::Inherited,
            ))
            .id();
        let title_mesh = world.spawn((ChildOf(title), Mesh3d::default())).id();
        let start = &library
            .document::<session::PartyRules>(session::PARTY_RULES)?
            .initial
            .start_field;
        let opening = Arc::new(new_game::FieldPackage::capture(
            &library,
            start,
            &mut Default::default(),
            || false,
            Default::default(),
        )?);
        for selected in [0, 1] {
            let session = new_game::Session::load_prepared(opening.clone(), None, None)?;
            let data =
                resonance_game::game_over::Assets::from_prepared(session.files().as_ref().clone())?;
            let _prepared = world
                .resource::<AssetServer>()
                .load::<Image>(data.font.texture);
            new_game::activate(world, session);
            assert!(world.get::<Mesh3d>(title_mesh).is_none());
            world
                .resource_mut::<Assets<TitleOutput>>()
                .get_mut(&output)
                .unwrap()
                .brightness = Vec4::Y;
            assert_eq!(*world.get::<Visibility>(title).unwrap(), Visibility::Hidden);
            show_game_over(world)?;
            assert_eq!(world.resource::<GameOver>().art.caption, edited.caption);
            assert_eq!(world.resource::<GameOver>().art.choices, edited.choices);
            assert_eq!(
                world
                    .resource::<Assets<TitleOutput>>()
                    .get(&output)
                    .unwrap()
                    .brightness,
                Vec4::X
            );
            assert!(!world.contains_resource::<new_game::Session>());
            assert!(
                world
                    .resource::<crate::loading::Resident>()
                    .files
                    .read()
                    .unwrap()
                    .is_none()
            );
            let entities = world.resource::<GameOver>().entities;
            world.resource_mut::<GameOver>().selected = selected;
            world.resource_mut::<PendingInput>().pressed.accept = true;
            world
                .resource_mut::<Assets<TitleOutput>>()
                .get_mut(&output)
                .unwrap()
                .brightness = Vec4::Y;
            advance(world);
            assert_eq!(
                world
                    .resource::<Assets<TitleOutput>>()
                    .get(&output)
                    .unwrap()
                    .brightness,
                Vec4::X
            );
            assert!(!world.contains_resource::<GameOver>());
            assert!(world.contains_resource::<crate::TitleActive>());
            assert!(world.get::<Mesh3d>(title_mesh).is_some());
            assert!(Arc::ptr_eq(
                world
                    .resource::<crate::loading::Resident>()
                    .files
                    .read()
                    .unwrap()
                    .as_ref()
                    .unwrap(),
                &title_files,
            ));
            assert!(
                entities
                    .iter()
                    .all(|&entity| world.get_entity(entity).is_err())
            );
            assert_eq!(
                *world.get::<Visibility>(title).unwrap(),
                Visibility::Inherited
            );
            assert_eq!(
                world.contains_resource::<saves::title::TitleMenu>(),
                selected == 0
            );
            assert!(!world.resource::<PendingInput>().pressed.accept);
            assert_eq!(
                world
                    .resource::<saves::title::Selector>()
                    .ui()
                    .get("menu::title_state::revealed", 0),
                1
            );
        }
        Ok(())
    }
}
