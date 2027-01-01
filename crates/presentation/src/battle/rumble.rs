//! Exactly one scene may drive a controller. The field stays resident during
//! combat, so a missing field request alone does not mean it owns the device.
use super::{Owner, loading, new_game};
use crate::display::OutputStage;
use bevy::{
    input::gamepad::{GamepadRumbleIntensity, GamepadRumbleRequest},
    prelude::*,
};
use resonance_events::rumble::Rumble;
use std::{sync::atomic::Ordering, time::Duration};

type Ports = [Option<Entity>; 4];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Motors {
    Field(Entity, Rumble),
    Battle(Ports),
}

impl Motors {
    fn devices(self) -> Ports {
        match self {
            Self::Field(pad, _) => [Some(pad), None, None, None],
            Self::Battle(pads) => pads,
        }
    }

    fn battle(motors: [bool; 4], pads: Ports, enabled: bool) -> Self {
        Self::Battle(std::array::from_fn(|i| {
            (enabled && motors[i]).then_some(pads[i]).flatten()
        }))
    }
}

#[derive(Resource, Default)]
pub(super) struct State {
    current: Option<Motors>,
    refresh: f64,
}

impl State {
    fn update(
        &mut self,
        output: OutputStage,
        now: f64,
        requested: Option<(Motors, Duration)>,
    ) -> Vec<GamepadRumbleRequest> {
        let mut requests = Vec::new();
        let requested = requested.filter(|_| output != OutputStage::Framebuffer);
        let next = requested.map(|(motors, _)| motors);
        if matches!(next, Some(Motors::Field(..))) && self.current == next && now < self.refresh {
            return requests;
        }
        let devices = next.map(Motors::devices).unwrap_or_default();
        let overlap = matches!(
            (self.current, next),
            (Some(Motors::Battle(_)), Some(Motors::Battle(_)))
        );
        // Stop affects the entire device. Retire old leases before starting
        // new ones, even when the same controller changes scene. A pad still
        // vibrating after a battle port change can keep its overlapping lease.
        if let Some(current) = self.current {
            for gamepad in current.devices().into_iter().flatten() {
                if !overlap || !devices.contains(&Some(gamepad)) {
                    requests.push(GamepadRumbleRequest::Stop { gamepad });
                }
            }
        }
        self.current = next;
        if let Some((_, duration)) = requested {
            self.refresh = now + duration.as_secs_f64() * 0.5;
            for gamepad in devices.into_iter().flatten() {
                requests.push(GamepadRumbleRequest::Add {
                    gamepad,
                    intensity: GamepadRumbleIntensity::STRONG_MAX,
                    duration,
                });
            }
        }
        requests
    }
}

#[derive(bevy::ecs::system::SystemParam)]
pub(super) struct Sources<'w, 's> {
    owner: Option<Res<'w, Owner>>,
    session: Option<Res<'w, new_game::Session>>,
    resident: Option<Res<'w, loading::Resident>>,
    controls: Res<'w, crate::input::Controls>,
    pads: Query<'w, 's, Entity, With<Gamepad>>,
}

impl Sources<'_, '_> {
    fn desired(&self, tick: Duration) -> Option<(Motors, Duration)> {
        if let Some(owner) = &self.owner {
            // Loading, revealing, failure and completion silence both scenes.
            let scene = owner.scene()?;
            if scene.state != super::SceneState::Active
                || scene.failure.is_some()
                || scene.sim.lifecycle.completed().is_some()
            {
                return None;
            }
            // Short overlapping leases preserve binary motors but expire on a stall.
            let motors = scene
                .sim
                .feedback
                .motors(scene.frame.clock.feedback_paused());
            return Some((
                Motors::battle(
                    motors,
                    self.controls.battle.devices(),
                    scene.hud.settings.rumble,
                ),
                tick * 2,
            ));
        }
        let session = self.session.as_ref()?;
        if !session.is_field()
            || !session.ready_for_field
            || session.audio.is_some()
            || self.resident.as_ref().is_some_and(|r| {
                r.battle.load(Ordering::Acquire) || !r.active.load(Ordering::Acquire)
            })
        {
            return None;
        }
        let field = session.field();
        let world = &field.events.world;
        let effect = world.rumble?;
        let remaining = effect.remaining(world.tick);
        if remaining == Some(0)
            || field.menu_is_open()
            || field.active_skit.is_some()
            || world
                .party
                .as_ref()
                .is_some_and(|p| !p.settings.preferences.rumble)
            || world.blocked_by_movie()
            || world.battle_request.is_some()
            || field.events.battle_pending()
            || world.field_transition.is_some()
            || world.world_transition.is_some()
        {
            return None;
        }
        // Field ports are sorted by device ID. Combat ports are claimed on input.
        let mut pads: Vec<_> = self.pads.iter().collect();
        pads.sort();
        let pad = *pads.get(usize::from(effect.port))?;
        let seconds = remaining.map_or(1., |ticks| {
            (f64::from(ticks) / resonance_content::ANIMATION_HZ as f64).min(1.)
        });
        Some((Motors::Field(pad, effect), Duration::from_secs_f64(seconds)))
    }
}

pub(super) fn present(
    sources: Sources,
    output: Res<OutputStage>,
    fixed: Res<Time<Fixed>>,
    time: Res<Time>,
    mut state: ResMut<State>,
    mut messages: MessageWriter<GamepadRumbleRequest>,
) {
    messages.write_batch(state.update(
        *output,
        time.elapsed_secs_f64(),
        sources.desired(fixed.timestep()),
    ));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TestApp;
    use GamepadRumbleRequest::{Add, Stop};
    use OutputStage::{Framebuffer, Scanout};

    #[test]
    fn binary_delivery_uses_input_slots_stops_reassignment_and_never_drives_file_capture() {
        let mut world = World::new();
        let first = world.spawn_empty().id();
        let second = world.spawn_empty().id();
        let mut state = State::default();
        let duration = Duration::from_millis(34);
        let motors = [false, true, false, false];
        let pads = [None, Some(first), None, None];
        let mut drive = |motors, pads, enabled, output| {
            state.update(
                output,
                0.,
                Some((Motors::battle(motors, pads, enabled), duration)),
            )
        };
        assert!(drive(motors, pads, true, Framebuffer).is_empty());
        assert!(drive(motors, [None; 4], true, Scanout).is_empty());
        let requests = drive(motors, pads, true, Scanout);
        assert!(
            matches!(&requests[..], [Add { gamepad, intensity, duration: lease }]
            if *gamepad == first && intensity.strong_motor == 1. && intensity.weak_motor == 0. && *lease == duration)
        );
        let requests = drive(motors, [None, Some(second), None, None], true, Scanout);
        assert!(
            matches!(&requests[..], [Stop { gamepad: previous }, Add { gamepad: current, .. }]
            if *previous == first && *current == second)
        );
        let requests = drive(motors, [None, Some(second), None, None], false, Scanout);
        assert!(matches!(&requests[..], [Stop { gamepad }] if *gamepad == second));
        assert!(drive(motors, pads, false, Scanout).is_empty());
        drive(motors, pads, true, Scanout);
        assert!(
            matches!(&drive([false;4],pads,false,Scanout)[..], [Stop { gamepad }] if *gamepad == first)
        );
    }

    #[test]
    fn changing_owners_replaces_a_lease_even_on_the_same_controller() {
        let mut state = State::default();
        let pad = Entity::PLACEHOLDER;
        let field = Motors::Field(pad, Rumble::new(0, -1, false, 0).unwrap());
        let battle = Motors::Battle([None, Some(pad), None, None]);
        let mut drive = |motors, seconds, duration| {
            state.update(
                Scanout,
                seconds,
                Some((motors, Duration::from_millis(duration))),
            )
        };
        assert_eq!(drive(field, 0., 1000).len(), 1);
        assert!(drive(field, 0.49, 1000).is_empty());
        for (next, seconds, lease) in [(field, 0.5, 1000), (battle, 0.51, 34), (field, 0.52, 1000)]
        {
            assert!(matches!(&drive(next, seconds, lease)[..],
                [Stop { gamepad: old }, Add { gamepad: new, duration, .. }]
                if *old == pad && *new == pad && *duration == Duration::from_millis(lease)
            ));
        }
        assert!(
            matches!(&state.update(Framebuffer, 0.53, Some((field, Duration::from_secs(1))))[..],
                [Stop { gamepad }] if *gamepad == pad
            )
        );
    }

    #[test]
    fn production_presenter_stops_a_retired_owner_without_a_gamepad_plugin() {
        let mut app = App::new();
        app.init_resource::<crate::input::Controls>()
            .init_resource::<Time<Fixed>>()
            .init_resource::<Time>()
            .init_resource::<State>()
            .insert_resource(Scanout)
            .add_message::<GamepadRumbleRequest>()
            .add_systems(PostUpdate, present);
        let pad = app.spawn_node(Gamepad::default());
        app.edit_resource::<State>().current = Some(Motors::Battle([None, None, None, Some(pad)]));
        app.update();
        let requests: Vec<_> = app
            .edit_resource::<Messages<GamepadRumbleRequest>>()
            .drain()
            .collect();
        assert!(matches!(&requests[..], [Stop { gamepad }] if *gamepad == pad));
        app.world_mut().insert_resource(Framebuffer);
        app.update();
        resonance_content::observe!(
            app.read_resource::<Messages<GamepadRumbleRequest>>()
                .is_empty(),
            app.read_resource::<State>().current.is_none(),
        );
    }
}
