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
    pub requests: BTreeSet<Request>,
    loading: BTreeMap<Request, Instant>,
    armed: bool,
    expected: BTreeSet<Request>,
}
impl Applied {
    pub fn model_particles_ready(&self, tick: u32) -> Result<bool> {
        let ready = self
            .expected
            .iter()
            .filter(|request| matches!(request, Request::ModelParticle(..)))
            .all(|request| self.requests.contains(request));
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
        self.requests.insert(request);
    }
    pub fn loading(&mut self, request: Request) {
        self.loading.entry(request).or_insert_with(Instant::now);
    }
}
pub(super) fn begin(state: State, art: Res<Art>, mut applied: ResMut<Applied>) {
    applied.requests.clear();
    applied.armed = art.ready
        && state
            .live
            .as_ref()
            .is_none_or(|s| s.ready_for_field && art.belongs_to(s));
    let field = state.get();
    let world = &field.events.world;
    let applied = &mut *applied;
    applied.expected = expected(
        world,
        |r| art.models.get(&r).map_or(1, Vec::len),
        Some((&art, field)),
    );
    let expected = &mut applied.expected;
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
pub(super) fn actor_requests(
    id: i32,
    part: usize,
    actor: &resonance_events::Actor,
) -> impl Iterator<Item = Request> + '_ {
    let animations = actor
        .field_model_animation()
        .into_iter()
        .chain(actor.scenery_animations.values())
        .map(move |a| Request::Animation {
            actor: id,
            part,
            resource: a.resource,
            slot: a.slot,
        });
    let attached = actor
        .attachment
        .as_ref()
        .map(|_| Request::Attachment(id, part));
    let joints = actor
        .appearance
        .bone_adjustments
        .keys()
        .map(move |&slot| Request::Bone(id, part, slot));
    std::iter::once(Request::Actor(id, part))
        .chain(animations)
        .chain(attached)
        .chain(joints)
}

fn expected(
    world: &resonance_events::GameWorld,
    parts: impl Fn(u32) -> usize,
    scene: Option<(&Art, &resonance_game::field::FieldSession)>,
) -> BTreeSet<Request> {
    let mut expected = BTreeSet::new();
    for (&id, actor) in world.field_model_actors() {
        let pose = actor.field_model_pose();
        if !pose.visible() {
            continue;
        }
        let resource = actor.model_resource();
        for part in 0..resource.map_or(0, &parts).max(1) {
            expected.extend(actor_requests(id, part, actor));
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
        world
            .billboards
            .iter()
            .filter(|(_, effect)| world.tick >= effect.born)
            .map(|(id, _)| Request::Billboard(*id)),
    );
    expected.extend(world.model_particles.iter().flat_map(|(&id, p)| {
        (0..parts(p.resource).max(1)).map(move |part| Request::ModelParticle(id, part))
    }));
    expected.extend(world.refractions.keys().map(|id| Request::Refraction(*id)));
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
        .expected
        .difference(&applied.requests)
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
    assert_applied(state.get().events.tick(), &applied);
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
        applied.expected.insert(Request::Billboard(8));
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
        let mut applied = Applied {
            expected: expected(&world, |_| 1, None),
            ..Default::default()
        };
        applied.ack(Request::Actor(1, 0));
        assert!(
            validate(0, &applied, Instant::now())
                .unwrap_err()
                .to_string()
                .contains("Emote(0)")
        );
        applied.requests.insert(Request::Emote(0));
        validate(0, &applied, Instant::now()).unwrap();
        world.save_points.push(resonance_events::SavePoint {
            actor: 0,
            position: [0.; 3],
            resource: resonance_content::field::SAVE_POINT_RESOURCE,
            born: 0,
            active: false,
            unlock_flag: None,
            glow_scale: 0.08,
        });
        applied.expected = expected(&world, |_| 1, None);
        assert!(
            validate(0, &applied, Instant::now())
                .unwrap_err()
                .to_string()
                .contains("SavePoint(0, 0)")
        );
        applied.ack(Request::SavePoint(0, 0));
        applied.ack(Request::SavePoint(0, 1));
        world.actors.get_mut(&1).unwrap().visible = false;
        applied.requests.remove(&Request::Actor(1, 0));
        applied.expected = expected(&world, |_| 1, None);
        validate(0, &applied, Instant::now()).unwrap();
        let pulse = world
            .emit_refraction(resonance_events::effect::RefractionPulse {
                draw_order: 0,
                operation: None,
                owner: None,
                image: resonance_events::effect::RefractionImage::Ripple,
                palette: resonance_events::effect::NEUTRAL_PALETTE,
                tint: [None; 3],
                orientation: resonance_events::effect::SpriteOrientation::World,
                angular_velocity: [0.; 3],
                rotation: [0.; 3],
                rotation_order: Default::default(),
                position: [0.; 3],
                velocity: [0.; 3],
                speed: 0.,
                normalize_velocity: false,
                born: 0,
                lifetime: 30,
                size: 20.,
                growth: 40.,
                alpha: 224.,
                fade: resonance_events::effect::Fade::Tail { after: 0 },
            })
            .unwrap();
        applied.expected = expected(&world, |_| 1, None);
        assert!(validate(0, &applied, Instant::now()).is_err());
        applied.ack(Request::Refraction(pulse));
        validate(0, &applied, Instant::now()).unwrap();
    }
    #[test]
    fn loading_is_bounded_and_acknowledgements_expire_each_frame() {
        let mut applied = Applied::default();
        let request = Request::ModelParticle(1, 0);
        applied.expected.insert(request.clone());
        applied.loading(request.clone());
        assert!(!applied.model_particles_ready(4).unwrap());
        let since = applied.loading[&request];
        validate(4, &applied, since).unwrap();
        assert!(validate(4, &applied, since + LOAD_TIMEOUT).is_err());
        applied.ack(request);
        validate(4, &applied, since + LOAD_TIMEOUT).unwrap();
        applied.expected.insert(Request::Dialogue(0));
        assert!(applied.model_particles_ready(4).unwrap());
        applied.requests.clear();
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
            expected: expected(&world, |_| 2, None),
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
