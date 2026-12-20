//! Fatal defeat owns the retained caller until loading a save or returning to title.
use super::{audio, battle_audio, field_ui::GameOverArt, loading, new_game, saves};
use crate::{field_ui::Resident, field_view, materials::TitleOutput, session_screen};
use anyhow::Result;
use bevy::{camera::visibility::RenderLayers, prelude::*};
use resonance_content::Required;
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
    app.add_systems(FixedUpdate, advance.in_set(super::timing::Tick::Defeat))
        .add_systems(Update, render.after(super::layout))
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
    (!world.contains_resource::<Active>()).require("game-over screen already active")?;
    art.ready(world.resource::<Assets<Image>>())
        .require("game-over artwork is not ready")?;
    (world.contains_resource::<new_game::Session>())
        .require("fatal defeat has no retained caller")?;
    for entity in art.entities() {
        world.entity_mut(entity).insert(RenderLayers::default());
    }
    set_cameras(world, true);
    TitleOutput::update(&mut world.resource_mut(), |b| *b = Vec4::X);
    session_screen::reset_input(world);
    world.insert_resource(Active {
        screen: Screen::default(),
        art,
        loading: false,
    });
    Ok(())
}

fn advance(world: &mut World) {
    if world.get_resource::<Active>().is_none_or(Active::loading) {
        return;
    }
    let mut controls = world.resource_mut::<crate::input::Controls>();
    controls.accept();
    let input = controls.consume();
    let tick = world.resource::<super::Clock>().0.tick();
    let result = world.resource_mut::<Active>().screen.step(input, tick);
    if let Some(cue) = result.cue
        && let Some(audio) = world.get_resource::<battle_audio::Playback>()
    {
        let played = match cue {
            Cue::Confirm => audio
                .music(None, 0)
                .and_then(|_| audio.system_cue(EffectId::Confirm.raw())),
            Cue::Navigate => audio.system_cue(EffectId::Navigate.raw()),
        };
        if !audio_result(world, played) {
            return;
        }
    }
    let result = match result.destination {
        Some(Destination::Load) => open_load(world),
        Some(Destination::Title) => return_to_title(world),
        None => return,
    };
    if let Err(error) = result {
        fail(world, error);
    }
}

fn open_load(world: &mut World) -> Result<()> {
    let resident = world
        .get_resource::<Resident>()
        .cloned()
        .unwrap_or_default();
    let overlay = world
        .resource::<Active>()
        .art
        .load_menu(world.resource(), &resident)?;
    let menu = saves::title::TitleMenu::open(world, resonance_game::TitleAction::Load)?;
    // Never complete the suspended battle operation with a success code.
    discard_field(world);
    world.resource_scope(|world, mut active: Mut<Active>| {
        active.art.hide(&mut world.commands());
        active.loading = true;
    });
    world.insert_resource(overlay);
    world.insert_resource(menu);
    session_screen::reset_input(world);
    Ok(())
}
pub(super) fn load_closed(world: &mut World) {
    if world.get_resource::<Active>().is_some_and(Active::loading)
        && let Err(error) = return_to_title(world)
    {
        fail(world, error);
    }
}

fn render(world: &mut World) {
    if world.get_resource::<Active>().is_none_or(Active::loading) {
        return;
    }
    let fraction = world
        .get_resource::<field_view::Prediction>()
        .map_or(0., |p| p.alpha);
    let result = world.resource_scope(|world, mut active: Mut<Active>| {
        let Active { art, screen, .. } = &mut *active;
        art.render(screen, fraction, &mut world.commands())
    });
    if let Err(error) = result {
        fail(world, error);
    }
}

/// The save loader calls this only after its complete replacement is validated.
pub(super) fn loaded(world: &mut World) {
    if !world.contains_resource::<Active>() {
        return;
    }
    retire(world);
}
fn discard_field(world: &mut World) {
    session_screen::cancel_session(world);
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
    world
        .resource::<loading::Resident>()
        .battle
        .store(false, Ordering::Release);
    set_cameras(world, false);
}
fn set_cameras(world: &mut World, defeat: bool) {
    use crate::{FieldCamera, FieldOverlayCamera};
    type Cameras = Or<(With<FieldCamera>, With<FieldOverlayCamera>)>;
    let mut cameras = world.query_filtered::<(&mut Camera, Has<FieldOverlayCamera>), Cameras>();
    for (mut camera, overlay) in cameras.iter_mut(world) {
        camera.is_active = overlay || !defeat;
        if overlay {
            camera.clear_color = if defeat {
                ClearColorConfig::Custom(Color::BLACK)
            } else {
                ClearColorConfig::None
            };
        }
    }
}

pub(super) fn return_to_title(world: &mut World) -> Result<()> {
    session_screen::enter_title(world, session_screen::TitleEntry::Recover)
}

pub(super) fn retire_defeat(world: &mut World, audio: Option<audio::PlaybackAssets>) {
    discard_field(world);
    retire(world);
    if let Some(mut old) = world.remove_resource::<super::Events>() {
        old.0.cancel();
    }
    world.resource_mut::<super::timing::Ready>().0 = false;
    TitleOutput::update(&mut world.resource_mut(), |b| *b = Vec4::X);
    session_screen::reset_input(world);
    world.insert_resource(Returning(audio));
}
fn finish_return(world: &mut World) {
    if !world.resource::<super::timing::Ready>().0 {
        return;
    }
    let Some(Returning(audio)) = world.remove_resource::<Returning>() else {
        return;
    };
    if let Some(audio) = audio {
        let (source, control) = audio.session(false);
        world.resource_mut::<audio::MenuSounds>().control = Some(control);
        world.spawn(super::audio_output::Player::new(source));
    }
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
            resonance_content::observe!(
                audio_result(&mut world, Err(anyhow::anyhow!("missing cue"))) => !paranoid,
                diagnostics.has_errors(),
                world.resource::<Messages<AppExit>>().is_empty() => !paranoid,
            );
        }
    }
}
