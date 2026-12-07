use super::*;
use crate::field_view::prediction::{Endpoint, Key};
use resonance_events::Fork;

#[allow(clippy::too_many_arguments)] // Scene endpoints and independent Bevy presentation resources.
pub(super) fn update(
    owner: State,
    art: Option<Res<Art>>,
    controls: Res<Controls>,
    menu_controls: Res<crate::field_view::Controls>,
    resident: Res<crate::loading::Resident>,
    mut prediction: ResMut<crate::field_view::Prediction>,
) {
    if prediction.alpha <= 0.
        || owner.candidate.is_some()
        || owner.capture.is_some()
        || resident.battle.load(Ordering::Acquire)
        || owner.live.as_ref().is_some_and(|s| s.audio.is_some())
        || !resident.active.load(Ordering::Acquire)
        || art.is_none_or(|a| !a.ready || !a.spawned)
    {
        return;
    }
    let Some((scene, source)) = owner.scene_with_tick() else {
        return;
    };
    if scene.session.events.battle_pending() {
        return;
    }
    let mut input = scene.player_input(controls.0, menu_controls.current());
    if scene.session.menu.is_some() {
        input.menu = input.menu.for_menu_prediction();
    }
    let key = Key::World(source, input);
    prediction.predict(key, |sources| {
        let _timer = crate::performance::smoothing_profile::Timer::start(0);
        let mut next = Scene {
            session: scene.session.fork(sources),
            package: scene.package.clone(),
            selected_models: scene.selected_models.clone(),
            alternates: scene.alternates.clone(),
            sky: scene.sky,
            landmarks: scene.landmarks.clone(),
            pending_step: None,
            animation: scene.animation.clone(),
            effects: scene.effects.clone(),
        };
        next.step(input)?;
        Ok(
            if next.pending_step.is_none()
                && !next.session.events.battle_pending()
                && next.session.events.world.field_transition.is_none()
                && next.session.events.world.world_transition.is_none()
                && next.session.world_destination().is_none()
            {
                Endpoint::World(next)
            } else {
                Endpoint::Hold
            },
        )
    });
}
