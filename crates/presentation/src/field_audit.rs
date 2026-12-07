//! Fail closed when the presentation layer drops a live visual request.
use super::field_view::{Art, State};
use anyhow::{Result, ensure};
use bevy::prelude::*;
use std::{
    collections::{BTreeMap, BTreeSet},
    time::{Duration, Instant},
};

const LOAD_TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Request {
    Actor(i32, usize),
    Animation {
        actor: i32,
        part: usize,
        resource: u32,
        slot: u16,
    },
    Attachment(i32, usize),
    Bone(i32, usize, u8),
    Mouth(i32),
    Eyes(i32),
    SecondaryMotion(i32, usize),
    Shadow(i32),
    Emote(usize),
    FieldDamage,
    Paralysis,
    Billboard(i32),
    ModelParticle(i32, usize),
    Refraction(i32),
    SavePoint(usize, u8),
    Dialogue(u8),
    Choice(u8),
    Overlay(i32),
    Camera,
    Fade,
    Menu,
    Skit,
}

#[derive(Resource, Default)]
pub(super) struct Applied {
    loading: BTreeMap<Request, Instant>,
    armed: bool,
    /// An acknowledgement consumes its frame-local obligation. Only loading
    /// timestamps survive to the next frame, for bounded deferral.
    pending: BTreeSet<Request>,
}
impl Applied {
    pub fn model_particles_ready(&self, tick: u32) -> Result<bool> {
        let ready = !self
            .pending
            .iter()
            .any(|request| matches!(request, Request::ModelParticle(..)));
        if !ready {
            validate(tick, self, Instant::now())?;
        }
        Ok(ready)
    }

    pub fn record(&mut self, requests: impl IntoIterator<Item = Request>, ready: bool) {
        for request in requests {
            if ready {
                self.ack(request)
            } else {
                self.loading(request)
            }
        }
    }
    pub fn ack(&mut self, request: Request) {
        self.loading.remove(&request);
        self.pending.remove(&request);
    }
    pub fn loading(&mut self, request: Request) {
        self.loading.entry(request).or_insert_with(Instant::now);
    }
}
pub(super) fn begin(
    state: State,
    capture: Option<Res<crate::field_view::Checkpoint>>,
    art: Res<Art>,
    mut applied: ResMut<Applied>,
) {
    applied.armed =
        art.ready && (capture.is_some() || state.ready_for_field && art.belongs_to(&state));
    let field = state.field();
    let world = &field.events.world;
    let applied = &mut *applied;
    applied.pending = expected(
        world,
        |r| art.models.get(&r).map_or(1, Vec::len),
        Some((&art, field)),
    );
    let expected = &mut applied.pending;
    if field.menu_is_open() {
        expected.insert(Request::Menu);
    }
    if field.active_skit.is_some() {
        expected.insert(Request::Skit);
        for (&slot, request) in &field.dialogue_scene().0.dialogue {
            if request.operation.is_pending() {
                expected.insert(Request::Dialogue(slot));
            }
        }
    }
    applied
        .loading
        .retain(|request, _| expected.contains(request));
}
fn expected(
    world: &resonance_events::GameWorld,
    parts: impl Fn(u32) -> usize,
    scene: Option<(&Art, &resonance_game::field::FieldSession)>,
) -> BTreeSet<Request> {
    let mut expected = BTreeSet::new();
    let effects = &world.effects;
    for (&id, actor) in world.field_model_actors() {
        let pose = actor.field_model_pose();
        if !pose.visible() {
            continue;
        }
        let resource = actor.model_resource();
        for part in 0..resource.map_or(0, &parts).max(1) {
            expected.insert(Request::Actor(id, part));
            for clip in actor
                .field_model_animation()
                .into_iter()
                .chain(actor.scenery_animations.values())
            {
                expected.insert(Request::Animation {
                    actor: id,
                    part,
                    resource: clip.resource,
                    slot: clip.slot,
                });
            }
            if actor.attachment.is_some() {
                expected.insert(Request::Attachment(id, part));
            }
            expected.extend(
                actor
                    .appearance
                    .bone_adjustments
                    .keys()
                    .map(|&slot| Request::Bone(id, part, slot)),
            );
        }
        let Some((art, field)) = scene else { continue };
        if pose.casts_shadow && world.tick >= actor.visible_from {
            expected.insert(Request::Shadow(id));
        }
        let Some(parts) = resource.and_then(|id| art.models.get(&id)) else {
            continue;
        };
        for (index, part) in parts.iter().enumerate() {
            if part.has_eye_material {
                expected.insert(Request::Eyes(id));
            }
            if part.spec.secondary_motion.has_active_chains() {
                expected.insert(Request::SecondaryMotion(id, index));
            }
            if index == 0
                && (pose.mouth.is_some() || field.talking.contains_key(&id))
                && part
                    .spec
                    .appearance
                    .as_ref()
                    .is_some_and(|a| a.mouth.is_some())
            {
                expected.insert(Request::Mouth(id));
            }
        }
    }
    expected.extend(world.emotes.keys().map(|id| Request::Emote(*id)));
    if world.damage_numbers.samples(world.tick).next().is_some() {
        expected.insert(Request::FieldDamage);
    }
    expected.extend(world.paralysis.map(|_| Request::Paralysis));
    expected.extend(
        effects
            .billboards
            .iter()
            .filter(|(_, effect)| world.tick >= effect.born)
            .map(|(id, _)| Request::Billboard(*id)),
    );
    expected.extend(effects.model_particles.iter().flat_map(|(&id, p)| {
        (0..parts(p.resource).max(1)).map(move |part| Request::ModelParticle(id, part))
    }));
    expected.extend(
        effects
            .refractions
            .keys()
            .map(|id| Request::Refraction(*id)),
    );
    expected.extend(
        (0..world.save_points.len())
            .flat_map(|index| (0..2).map(move |pass| Request::SavePoint(index, pass))),
    );
    for (&slot, d) in &world.dialogue {
        if d.operation.is_pending() {
            expected.insert(Request::Dialogue(slot));
        }
    }
    for (&slot, c) in &world.choices {
        if c.operation.is_pending() {
            expected.insert(Request::Choice(slot));
        }
    }
    expected.extend(world.overlays.keys().map(|id| Request::Overlay(*id)));
    if world.field_camera.is_some() {
        expected.insert(Request::Camera);
    }
    if world.fade.is_some() {
        expected.insert(Request::Fade);
    }
    expected
}
fn validate(tick: u32, applied: &Applied, now: Instant) -> Result<()> {
    let missing: Vec<_> = applied
        .pending
        .iter()
        .filter(|r| {
            applied
                .loading
                .get(*r)
                .is_none_or(|since| now.saturating_duration_since(*since) >= LOAD_TIMEOUT)
        })
        .collect();
    ensure!(
        missing.is_empty(),
        "unapplied VM presentation requests at tick {tick}: {missing:?}"
    );
    Ok(())
}
pub(super) fn check(state: State, applied: Res<Applied>) {
    if !cfg!(debug_assertions) || !applied.armed {
        return;
    }
    assert_applied(state.events.tick(), &applied);
}
fn assert_applied(tick: u32, applied: &Applied) {
    let result = validate(tick, applied, Instant::now());
    debug_assert!(
        result.is_ok(),
        "Field presentation contract failed: {}",
        result.unwrap_err()
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[cfg(debug_assertions)]
    #[should_panic(expected = "unapplied VM presentation requests at tick 549: [Billboard(8)]")]
    fn missing_effect_triggers_the_debug_assertion() {
        let mut applied = Applied::default();
        applied.pending.insert(Request::Billboard(8));
        assert_applied(549, &applied);
    }
    #[test]
    fn dropped_requests_fail_even_when_other_actors_are_present() {
        let mut world = resonance_events::GameWorld::default();
        world
            .actors
            .insert(1, resonance_events::Actor::new(1, [0.; 3]));
        world.emotes.insert(
            0,
            resonance_events::Emote {
                id: -100,
                phase: 0,
                actor: 1,
                kind: resonance_events::emote::Kind::Blush,
                offset: [0.; 3],
                start_tick: 0,
                duration: None,
            },
        );
        use Request::*;
        let frame = |world: &resonance_events::GameWorld, draws: &[Request]| {
            let mut applied = Applied {
                pending: expected(world, |_| 1, None),
                ..default()
            };
            applied.record(draws.iter().cloned(), true);
            validate(0, &applied, Instant::now())
        };
        let actor = Actor(1, 0);
        let emote = Emote(0);
        let error = frame(&world, std::slice::from_ref(&actor)).unwrap_err();
        assert!(error.to_string().contains("Emote(0)"), "{error}");
        let ready = [actor, emote.clone()];
        frame(&world, &ready).unwrap();
        world.save_points.push(resonance_events::SavePoint {
            actor: 0,
            position: [0.; 3],
            resource: resonance_content::field::SAVE_POINT_RESOURCE,
            born: 0,
            active: false,
            unlock_flag: None,
            glow_scale: 0.08,
        });
        let error = frame(&world, &ready).unwrap_err();
        assert!(error.to_string().contains("SavePoint(0, 0)"), "{error}");
        world.actors.get_mut(&1).unwrap().visible = false;
        let mut ready = vec![emote, SavePoint(0, 0), SavePoint(0, 1)];
        frame(&world, &ready).unwrap();
        let pulse = world
            .effects
            .emit_refraction(resonance_events::effect::RefractionPulse {
                palette: resonance_events::effect::NEUTRAL_PALETTE,
                size: 20.,
                growth: 40.,
                alpha: 224.,
                fade: resonance_events::effect::Fade::Tail { after: 0 },
                ..resonance_events::effect::RefractionPulse::ripple([0.; 3], 0, 30)
            })
            .unwrap();
        let error = frame(&world, &ready).unwrap_err();
        assert!(
            error.to_string().contains(&format!("Refraction({pulse})")),
            "{error}"
        );
        ready.push(Refraction(pulse));
        frame(&world, &ready).unwrap();
    }
    #[test]
    fn loading_is_bounded_and_acknowledgements_expire_each_frame() {
        let mut applied = Applied::default();
        let request = Request::ModelParticle(1, 0);
        applied.pending.insert(request.clone());
        applied.loading(request.clone());
        assert!(!applied.model_particles_ready(4).unwrap());
        let since = applied.loading[&request];
        validate(4, &applied, since).unwrap();
        assert!(validate(4, &applied, since + LOAD_TIMEOUT).is_err());
        applied.ack(request.clone());
        validate(4, &applied, since + LOAD_TIMEOUT).unwrap();
        applied.pending.insert(Request::Dialogue(0));
        assert!(applied.model_particles_ready(4).unwrap());
        applied.pending.insert(request);
        assert!(applied.model_particles_ready(5).is_err());
        assert!(validate(5, &applied, since + LOAD_TIMEOUT).is_err());
    }
    #[test]
    fn each_part_needs_its_requested_animation() {
        let mut world = resonance_events::GameWorld::default();
        let mut actor = resonance_events::Actor::new(7, [0.; 3]);
        actor.animation = Some(resonance_events::Animation {
            repeat: false,
            ..resonance_events::Animation::new(24, 6, 10, 0)
        });
        world.actors.insert(2, actor);
        let mut applied = Applied {
            pending: expected(&world, |_| 2, None),
            ..Default::default()
        };
        for part in 0..2 {
            applied.ack(Request::Actor(2, part));
        }
        applied.ack(Request::Animation {
            actor: 2,
            part: 0,
            resource: 24,
            slot: 6,
        });
        let error = validate(12, &applied, Instant::now())
            .unwrap_err()
            .to_string();
        assert!(error.contains("part: 1, resource: 24, slot: 6"), "{error}");
    }
}
