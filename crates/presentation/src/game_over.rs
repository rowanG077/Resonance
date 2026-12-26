//! Fatal defeat owns the retained caller until loading a save or returning to title.
use super::{audio, battle_audio, field_ui::GameOverArt, loading, new_game, saves};
use crate::native::DistanceFog;
use anyhow::{Result, ensure};
use bevy::{camera::visibility::RenderLayers, prelude::*};
use resonance_game::game_over::{Cue, Destination, Screen};
use std::sync::atomic::Ordering;
use symphonia_constants::EffectId;

#[derive(Resource)]
pub(super) struct Active {
    screen: Screen,
    art: GameOverArt,
    loading: bool,
}
impl Active {
    pub(super) fn loading(&self) -> bool {
        self.loading
    }

    pub(super) fn diagnostic(&self) -> serde_json::Value {
        serde_json::json!({
            "selected": self.screen.selected,
            "alpha": self.screen.alpha,
            "closing": self.screen.closing(),
            "loading": self.loading,
            "destination": self.screen.destination().map(|destination| match destination {
                Destination::Load => "load",
                Destination::Title => "title",
            }),
        })
    }
}
#[derive(Resource)]
pub(super) struct Returning(Option<audio::PlaybackAssets>);
/// Fatal defeat shares the retained title resources with ordinary session returns.
pub(super) fn install(app: &mut App) -> Result<()> {
    app.add_systems(FixedUpdate, advance.after(super::timing::advance_clock))
        .add_systems(Update, (transition, render).chain().after(super::layout))
        .add_systems(
            Update,
            finish_return
                .after(super::timing::prepare)
                .before(super::loading::black_hold),
        );
    Ok(())
}

/// Called only with battle-warmed surfaces, after its cameras have retired.
pub(super) fn enter(world: &mut World, art: GameOverArt) -> Result<()> {
    ensure!(
        !world.contains_resource::<Active>(),
        "game-over screen already active"
    );
    ensure!(
        art.ready(world.resource::<Assets<Image>>()),
        "game-over artwork is not ready"
    );
    ensure!(
        world.contains_resource::<new_game::Session>(),
        "fatal defeat has no retained caller"
    );
    for entity in art.entities() {
        world.entity_mut(entity).insert(RenderLayers::default());
    }
    for mut camera in world
        .query_filtered::<&mut Camera, With<super::FieldCamera>>()
        .iter_mut(world)
    {
        camera.is_active = false;
    }
    for mut camera in world
        .query_filtered::<&mut Camera, With<super::FieldOverlayCamera>>()
        .iter_mut(world)
    {
        camera.is_active = true;
        camera.clear_color = ClearColorConfig::Custom(Color::BLACK);
    }
    super::materials::TitleOutput::update(&mut world.resource_mut(), |b| {
        *b = Vec4::new(1., 0., 0., 0.)
    });
    world
        .resource_mut::<super::field_view::Controls>()
        .clear_actions();
    clear_title_input(world);
    world.insert_resource(Active {
        screen: Screen::default(),
        art,
        loading: false,
    });
    Ok(())
}

fn advance(world: &mut World) {
    let Some(mut active) = world.remove_resource::<Active>() else {
        return;
    };
    if !active.loading {
        let input = world
            .resource_mut::<super::field_view::Controls>()
            .consume();
        if let Some(mut scenario) = world.get_resource_mut::<saves::ScenarioInput>() {
            scenario.acknowledge_input();
        }
        let result = active
            .screen
            .step(input, world.resource::<super::Clock>().0.tick());
        if let Some(cue) = result.cue
            && let Some(audio) = world.get_resource::<battle_audio::Playback>()
        {
            let result = (|| -> Result<()> {
                if cue == Cue::Confirm {
                    audio.music(None, 0)?;
                }
                audio.system_cue(
                    if cue == Cue::Navigate {
                        EffectId::Navigate
                    } else {
                        EffectId::Confirm
                    }
                    .raw(),
                )
            })();
            if !audio_result(world, result) {
                world.insert_resource(active);
                return;
            }
        }
        match result.destination {
            Some(Destination::Load) => {
                let server = world.resource::<AssetServer>().clone();
                let ui_resident = world
                    .get_resource::<super::field_ui::Resident>()
                    .cloned()
                    .unwrap_or_default();
                let menu = active.art.load_menu(
                    &server,
                    &mut world.resource_mut::<Assets<super::field_ui::Surface>>(),
                    &ui_resident,
                );
                let menu = menu.and_then(|art| {
                    Ok((
                        art,
                        saves::title::TitleMenu::open(world, resonance_game::TitleAction::Load)?,
                    ))
                });
                let (overlay, menu) = match menu {
                    Ok(menu) => menu,
                    Err(error) => {
                        world.insert_resource(active);
                        fail(world, error);
                        return;
                    }
                };
                // Never complete the suspended battle operation with a success code.
                discard_field(world);
                active.art.hide(&mut world.commands());
                world.insert_resource(overlay);
                world.insert_resource(menu);
                active.loading = true;
                clear_title_input(world);
            }
            Some(Destination::Title) => {
                world.insert_resource(active);
                if let Err(error) = return_to_title(world) {
                    fail(world, error);
                }
                return;
            }
            None => {}
        }
    }
    world.insert_resource(active);
}
fn transition(world: &mut World) {
    if world
        .get_resource::<Active>()
        .is_some_and(|active| active.loading)
        && !world.contains_resource::<saves::title::TitleMenu>()
        && let Err(error) = return_to_title(world)
    {
        fail(world, error);
    }
}
fn render(world: &mut World) {
    let Some(mut active) = world.remove_resource::<Active>() else {
        return;
    };
    if !active.loading {
        let fraction = world
            .get_resource::<super::field_view::Prediction>()
            .map_or(0., |prediction| prediction.alpha);
        let result = active
            .art
            .render(&active.screen, fraction, &mut world.commands());
        if let Err(error) = result {
            world.insert_resource(active);
            fail(world, error);
            return;
        }
    }
    world.insert_resource(active);
}

/// The save loader calls this only after its complete replacement is validated.
pub(super) fn loaded(world: &mut World) {
    if !world.contains_resource::<Active>() {
        return;
    }
    retire(world);
    restore_cameras(world);
    world
        .resource::<loading::Resident>()
        .battle
        .store(false, Ordering::Release);
}
fn discard_field(world: &mut World) {
    crate::overworld::warm::Candidate::abort(world);
    if let Some(mut session) = world.remove_resource::<new_game::Session>() {
        session.events_mut().cancel();
    }
    super::field_view::retire_live(world);
}
fn retire(world: &mut World) {
    if let Some(active) = world.remove_resource::<Active>() {
        active.art.despawn(world);
    }
    saves::title::retire(world);
    // Title/load replacement retires the entire mixer, with no field playback
    // left to resume and no consumer available for a queued End request.
    world.remove_resource::<battle_audio::Playback>();
    super::field_audio::retire(world);
}
fn restore_cameras(world: &mut World) {
    for mut camera in world
        .query_filtered::<&mut Camera, With<super::FieldCamera>>()
        .iter_mut(world)
    {
        camera.is_active = true;
    }
    for mut camera in world
        .query_filtered::<&mut Camera, With<super::FieldOverlayCamera>>()
        .iter_mut(world)
    {
        camera.is_active = true;
        camera.clear_color = ClearColorConfig::None;
    }
}
pub(super) fn return_to_title(world: &mut World) -> Result<()> {
    // Build the new event lifetime before cancelling the failed field.
    let title = world.resource::<super::session_screen::Title>();
    let session = resonance_game::TitleSession {
        has_saves: saves::has_saves(world),
        sound_test: world.resource::<super::Menu>().0.sound_test,
        ..default()
    };
    let ui = crate::battle::MenuMemory::retained(world);
    let selector = saves::title::Selector::open(title.menu_scripts.clone(), session, ui)?;
    let events = title
        .events
        .as_ref()
        .map(resonance_events::EventRuntime::fresh)
        .transpose();
    let events = super::diagnostics::policy(world)
        .attempt("title return script", events)?
        .flatten();
    let audio = title.audio.clone();
    discard_field(world);
    retire(world);
    world.insert_resource(selector);
    let resident = world.resource::<loading::Resident>();
    *resident.files.write().unwrap() = world
        .resource::<super::session_screen::Title>()
        .files
        .clone();
    resident.active.store(false, Ordering::Release);
    resident.battle.store(false, Ordering::Release);
    if let Some(mut old) = world.remove_resource::<super::Events>() {
        old.0.cancel();
    }
    if let Some(events) = events {
        world.insert_resource(super::Events(events));
    }
    world.insert_resource(super::Menu(session));
    super::scene::resume_title(world);
    world.resource_mut::<super::timing::Ready>().0 = false;
    let projection =
        super::title_field::projection(world.resource::<super::display::Display>().0.aspect());
    for (mut camera, mut fog) in world
        .query_filtered::<(&mut Projection, &mut DistanceFog), With<super::FieldCamera>>()
        .iter_mut(world)
    {
        *camera = projection.clone();
        *fog = DistanceFog::default();
    }
    for mut visible in world
        .query_filtered::<&mut Visibility, Or<(
            With<super::TitleQuad>,
            With<super::glow::GlowMesh>,
            With<super::scene::PartRoot>,
        )>>()
        .iter_mut(world)
    {
        *visible = Visibility::Inherited;
    }
    restore_cameras(world);
    super::materials::TitleOutput::update(&mut world.resource_mut(), |b| {
        *b = Vec4::new(1., 0., 0., 0.)
    });
    clear_title_input(world);
    world.insert_resource(Returning(audio));
    Ok(())
}
fn finish_return(world: &mut World) {
    if !world.resource::<super::timing::Ready>().0 {
        return;
    }
    let Some(Returning(audio)) = world.remove_resource::<Returning>() else {
        return;
    };
    if let Some(audio) = audio.filter(|a| !a.is_empty()) {
        let (source, control) = audio.session(false);
        world.resource_mut::<audio::MenuSounds>().control = Some(control);
        let source = world.resource_mut::<Assets<audio::GameAudio>>().add(source);
        world.spawn(super::audio_output::Player(source));
    }
}

fn clear_title_input(world: &mut World) {
    let held = world.resource::<super::PendingInput>().held;
    world.insert_resource(super::PendingInput {
        held,
        ..Default::default()
    });
    world
        .resource_mut::<super::field_view::Controls>()
        .clear_actions();
}
fn fail(world: &mut World, error: anyhow::Error) {
    let diagnostics = super::diagnostics::policy(world);
    if let Err(error) = diagnostics.report("game-over transition", error) {
        crate::diagnostics::fatal(world, "game-over transition", error);
    } else if let Err(error) = return_to_title(world) {
        let _ = diagnostics.report("game-over recovery", error);
    }
}

fn audio_result(world: &mut World, result: Result<()>) -> bool {
    if let Err(error) = result
        && let Err(error) = super::diagnostics::policy(world).report("game-over audio", error)
    {
        crate::diagnostics::fatal(world, "game-over audio", error);
        return false;
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failed_audio_is_optional_only_in_tolerant_mode() {
        for paranoid in [false, true] {
            let mut world = World::new();
            let diagnostics = resonance_content::diagnostics::Diagnostics::new(paranoid);
            world.insert_resource(crate::diagnostics::Diagnostics(diagnostics.clone()));
            world.init_resource::<Messages<AppExit>>();
            assert_eq!(
                audio_result(&mut world, Err(anyhow::anyhow!("missing cue"))),
                !paranoid
            );
            assert!(diagnostics.has_errors());
            assert_eq!(world.resource::<Messages<AppExit>>().is_empty(), !paranoid);
        }
    }
}
