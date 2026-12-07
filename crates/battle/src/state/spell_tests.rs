use super::*;
use crate::{
    Activity,
    ActorAvailability::*,
    Control, EffectAppearance,
    EffectFollow::{Actor as Root, Center},
    PreparedSpell, RecoveryBenefit,
    RecoveryTargets::{LivingAllies, Target},
    Side::{Enemy, Party},
    SpellOrigin, SpellProjectile, SpellRecovery,
    SpellSlot::{Primary, Secondary},
    SpellStartup,
    conditions::{Condition, ConditionLabel, Layers},
    tests::{
        assert_cue, count_cues, cue_values, heal, launch_projectile, model_definition,
        prepare_actors, prepared, recovery, salvo,
        scenario::Step::{Interrupt, Pause, Tick},
        volley as spell,
    },
};
use resonance_content::observe;

const CASTER: ActorId = ActorId(0);
const OPPONENT: ActorId = ActorId(1);
const ALLY: ActorId = ActorId(2);
const ARTE: ActionKey = ActionKey(0);
const ROSTER: [Side; 3] = [Party, Enemy, Party];

fn battle() -> Battle {
    prepared(ROSTER, 30).finish().unwrap()
}

fn request() -> BattleInput {
    CASTER.request(ARTE, OPPONENT).into()
}

fn volley(definition: PreparedSpell, battle: &Battle) -> crate::release::Volley {
    crate::release::Volley::new(battle, definition.into(), CASTER, OPPONENT, Primary)
}

impl Battle {
    fn bind_scene(&mut self, resident: ActionId, emit_release: bool) {
        self.volleys.get_mut(&resident).unwrap().scene_action = Some(crate::release::SceneAction {
            key: ARTE,
            emit_release,
        });
    }

    fn release(
        &mut self,
        spell: PreparedSpell,
        actor: ActorId,
        target: ActorId,
        parent: Option<ActionId>,
    ) -> ActionId {
        self.release_volley(spell.into(), actor, target, Primary, parent, &mut vec![])
            .unwrap()
            .expect("vacant primary spell slot")
    }
}

fn stat_labels(cues: &[Cue], actor: Option<ActorId>, condition: Condition) -> usize {
    count_cues!(cues, Cue::ConditionLabel {actor:id, kind: ConditionLabel::StatUp(stat),..}
                if actor.is_none_or(|a| a == *id) && *stat == condition)
}

fn effect(member: u16) -> EffectAppearance {
    EffectAppearance::fixture(2, member)
}

fn casting_action(
    duration: u32,
    cost: u16,
    release: Arc<PreparedSpell>,
) -> Arc<crate::ActionDefinition> {
    let mut action = crate::tests::cast(duration, cost);
    let definition = crate::tests::cast_mut(&mut action);
    definition.recovery = 90;
    definition.release = release;
    Arc::new(action)
}

fn recovery_with_effect(
    at: u16,
    targets: crate::RecoveryTargets,
    benefit: RecoveryBenefit,
    effect: EffectAppearance,
) -> SpellRecovery {
    SpellRecovery {
        effect: Some((effect, Default::default())),
        ..recovery(at, targets, benefit)
    }
}

fn deferred_effects(frame: &BattleFrame) -> Vec<&crate::EffectRequest> {
    cue_values!(frame.cues, Cue::DeferredEffect(request) => request).collect()
}

#[test]
fn summon_keeps_arrival_and_heading_and_visits_each_ally_once() -> Result<()> {
    use crate::{
        PreparedSummon, SummonBlessing, SummonContact, SummonEffect, SummonHeading, SummonOrigin,
        SummonPoint,
    };
    let mut battle = battle();
    battle.actors[0].position = [0.; 3];
    battle.actors[0].heading = 90.;
    battle.actors[1].position = [200., 40., 100.];
    battle.actors[2].position = [1000., 0., 0.];
    battle.actors[0]
        .conditions
        .apply_stat_condition(Condition::AttackDown, 10, 100, false);
    let effect = effect(1);
    let mut definition = PreparedSpell::new(SpellOrigin::Caster, 100);
    let scene = crate::ArteScene::Form { arte: 7, owner: 2 };
    definition.cutin = Some(crate::SpellCutin {
        scene,
        at: 0,
        duration: 10,
        hold_ticks: 0,
        enemy_image: None,
        reveal: None,
        deferred_notice: None,
    });
    definition.summon = Some(Arc::new(PreparedSummon {
        scale: 1.,
        timeline: resonance_content::battle_scene::SummonSpell {
            entry_effect: effect,
            entry_sound: None,
            origin: SummonOrigin::TargetGround {
                height: 0.,
                nudge: 0.,
                direction_threshold: 0.5,
            },
            effects: vec![SummonEffect {
                tick: 0,
                member: effect,
                point: SummonPoint::Arrival([0.; 3]),
                heading: SummonHeading::Captured(0.),
            }],
            contacts: vec![SummonContact {
                tick: 5,
                projectile: launch_projectile(),
                hit_variant: None,
                point: SummonPoint::Arrival([0., 0., 20.]),
                heading: SummonHeading::Captured(45.),
            }],
            voices: vec![],
            sounds: vec![],
            title: "Summon".into(),
            focus_distance: 1850.,
            focus_ticks: 20,
            focus_world: false,
            blessing: SummonBlessing::Attack(15),
            blessing_ticks: [12, 40],
            blessing_radius: 500.,
            blessing_flash: [112, 40, 40],
        },
    }));
    definition.validate()?;
    let mut volley = volley(definition, &battle);
    let mut cues = Vec::new();
    volley.step(&mut battle, ActionId(42), &mut cues)?;
    assert_cue!(cues, Cue::Cutin { scene: actual, action: ActionId(42), duration: 10, image: 0 }
            if *actual == scene);
    assert_eq!(battle.timed_hold_remaining(), None);
    assert_cue!(cues, Cue::DeferredEffect(e) if e.origin == [200., 0., 100.] && e.heading == 90.);
    battle.actors[0].heading = 0.;
    battle.actors[1].position = [900., 0., 900.];
    for age in 1..=100 {
        if age == 13 {
            let caster = &battle.actors[0].conditions;
            assert!(!caster.effective().contains(Condition::AttackDown));
            battle.actors[0]
                .conditions
                .apply_stat_condition(Condition::AttackDown, 10, 100, false);
        }
        if age == 40 {
            battle.actors[2].position = [10., 0., 0.];
        }
        assert_eq!(
            volley.step(&mut battle, ActionId(42), &mut cues)?,
            age == 100
        );
        if age == 5 {
            let flight = battle.projectiles.values().next().unwrap();
            observe!(flight.frame.heading => 135., flight.frame.position => [220., 0., 100.]);
            let shot = Arc::clone(&flight.definition);
            crate::tests::fire(&mut battle, shot, 43, 0, [0.; 3])?;
        }
    }
    let [caster, enemy, ally] = [0, 1, 2].map(|i| &battle.actors[i].conditions);
    observe!("summon blessing";
        caster.effective().contains(Condition::AttackDown);
        ally.magnitude(Condition::AttackUp) => 15;
        ally.remaining(Condition::AttackUp) => None;
        enemy.magnitude(Condition::AttackUp) => 0;
    );
    let labels = stat_labels(&cues, None, Condition::AttackUp);
    let notices = cue_values!(cues, Cue::EffectNotice { actor, text, duration }
        => (*actor, text.as_str(), *duration));
    observe!("dismissed summon";
        notices.collect::<Vec<_>>() => [(CASTER, "Summon", 100)];
        battle.projectiles.len() => 1;
        battle.projectiles.values().next().unwrap().action => ActionId(43);
    );
    let clears =
        count_cues!(cues, Cue::ClearEffectBank { actor: CASTER, resource } if resource.0 == 2);
    assert_eq!((labels, clears), (2, 1));

    // Over Limit admits the cast; its expiry cannot undo an already accepted chant.
    let mut casting = self::battle();
    let mut model = model_definition(7, [0, 3, 12].map(|clip| (clip, 500.)));
    model.reactions.chant = Some(0);
    model.reactions.chant_rate = 0.5;
    model.reactions.cast = Some(12);
    let model = Arc::new(model);
    // An invisible target still participates in spirit entry and restoration.
    casting.show_models([(CASTER, model.clone()), (ALLY, model)])?;
    casting.prepared.actions.entries[0] = casting_action(8, 7, Arc::clone(&volley.definition));
    observe!("summon before Over Limit";
        !casting.technique_queue_admitted(CASTER, ARTE);
        casting.action_candidate(CASTER, ARTE, [0., 1000.]) => Err(crate::Rejection::Unavailable);
    );
    let actor = &mut casting.actors[CASTER];
    actor.equipment.casting = crate::CastingTraits {
        speed_cast: true,
        angel_song: true,
        rhythm: true,
        spell_save: true,
        reprise: true,
        quick: true,
        random: true,
        ..Default::default()
    };
    actor.casting_state.previous_spell = Some(ARTE);
    actor.casting_state.interrupted = Some((ARTE, 1));
    actor.conditions.reload_layers(Layers {
        intrinsic: Condition::CastingSpeed.into(),
        ..Default::default()
    });
    actor.overlimit = crate::OverLimit::active(1000)?;
    assert!(casting.technique_queue_admitted(CASTER, ARTE));
    casting.step(request())?;
    assert_eq!(casting.casting_remaining(CASTER), Some(8));
    casting.actors[0].overlimit = Default::default();
    casting.trace((0..8).rev().map(|left| (Tick, Some(left))), |battle, _| {
        assert!(!battle.summon_entry.active());
        battle.casting_remaining(CASTER)
    })?;
    casting.idle()?;
    observe!(casting.summon_entry.active(), casting.actors[0].tp => 33);
    for _ in 0..160 {
        casting.advance_summon_entry(&mut Vec::new())?;
    }
    observe!(!casting.summon_entry.active(), casting.volleys.len() => 1);
    Ok(())
}

#[track_caller]
fn check_position(origin: SpellOrigin, point: [f32; 3], expected: [f32; 3]) {
    assert!(
        point
            .into_iter()
            .zip(expected)
            .all(|(a, b)| (a - b).abs() < 0.0001),
        "{origin:?}: {point:?} != {expected:?}"
    );
}

#[test]
fn stored_origins_capture_position_and_heading_before_later_placements() -> Result<()> {
    let target = SpellOrigin::SceneTarget {
        minimum_height: 176.,
    };
    let ground = SpellOrigin::SceneGround { toward_caster: 1. };
    let ahead = SpellOrigin::SceneCasterAhead {
        distance: 80.,
        height: 100.,
    };
    for transition_ticks in [0, 2] {
        for (origin, target_height, expected) in [
            (target, 20., [10., 176., 20.]),
            (target, 200., [10., 270., 20.]),
            (SpellOrigin::SceneAboveTarget, 0., [0., 140., 0.]),
            (SpellOrigin::SceneAboveTarget, 200., [0., 740., 0.]),
            (ground, 20., [-0.6, 0., -0.8]),
            (ahead, 20., [84., 100., -9.]),
        ] {
            let mut battle = battle();
            let at = transition_ticks + 3;
            let mut definition = salvo(origin, at + 1, [at]);
            let projectile = &mut definition.projectiles[0];
            projectile.origin_offset = [0., 30., 40.];
            projectile.launch = crate::SpellLaunch::AtHeight(64.);
            Arc::make_mut(&mut projectile.definition).offset = [0., 0., 10.];
            definition.effects = [(2, [0., 30., 40.], Some(20.)), (3, [0.; 3], None)]
                .map(|(member, offset, heading_offset)| crate::SpellEffect {
                    tick: at,
                    deferred: false,
                    member: effect(member),
                    placement: crate::SpellEffectPlacement::Scene(offset),
                    heading_offset,
                })
                .into();
            definition.transition_ticks = transition_ticks;
            definition
                .startup
                .push((transition_ticks + 1, SpellStartup::Effect(effect(1))));
            definition.validate()?;
            let mut volley = volley(definition, &battle);
            let mut cues = Vec::new();
            for _ in 0..=transition_ticks {
                assert!(!volley.step(&mut battle, ActionId(0), &mut cues)?);
                assert!(volley.origin.is_none() && cues.is_empty());
            }
            battle.actors[0].position = [-3., 25., -4.];
            battle.actors[0].body.center_offset = [5., 30., 7.];
            battle.actors[0].heading = if matches!(origin, SpellOrigin::SceneCasterAhead { .. }) {
                90.
            } else {
                0.
            };
            battle.actors[1].position = [0., target_height, 0.];
            battle.actors[1].body.center_offset = [10., 70., 20.];
            battle.actors[1].heading = 0.;
            volley.step(&mut battle, ActionId(0), &mut cues)?;
            let captured = volley.origin.unwrap();
            check_position(origin, captured, expected);
            assert_cue!(cues, Cue::Effect(request) if request.origin == captured);
            let heading = battle.actors[0].heading;
            battle.actors[0].position = [500., 500., 500.];
            battle.actors[0].heading = 180.;
            battle.actors[1].position = [900., 900., 900.];
            cues.clear();
            volley.step(&mut battle, ActionId(0), &mut cues)?;
            assert!(cues.is_empty() && battle.projectiles.is_empty());
            volley.step(&mut battle, ActionId(0), &mut cues)?;
            observe!(volley.origin => Some(captured), volley.heading => heading);
            let offset = if heading == 90. {
                [40., 30., 0.]
            } else {
                [0., 30., 40.]
            };
            let point: [f32; 3] = std::array::from_fn(|axis| captured[axis] + offset[axis]);
            let [Cue::Effect(placed), Cue::Effect(world)] = cues.as_slice() else {
                panic!("unexpected delayed spell effects: {cues:?}");
            };
            check_position(origin, placed.origin, point);
            assert_eq!(placed.heading, heading + 20.);
            assert_eq!(world.origin, captured);
            assert_eq!(world.heading, 0.);
            let projectile = battle.projectiles.values().next().unwrap();
            let expected_birth = [point[0], point[1], point[2] - 10.];
            check_position(origin, projectile.frame.position, expected_birth);
            assert_eq!(projectile.frame.heading, 180.);
            assert_eq!(projectile.target_point, [captured[0], 64., captured[2]]);
        }
    }
    Ok(())
}

#[track_caller]
fn check_center(battle: &Battle, request: &crate::EffectRequest) {
    assert_eq!(request.origin, battle.actors[request.owner].effect_origin());
    assert_eq!(request.follow, Some(Center(request.owner)));
}

fn wound(actor: &mut Actor) {
    actor.control = Control::Manual;
    actor.hp = 100;
    actor.equipment.max_hp = 1000;
}

#[test]
fn healing_cast_pays_once_and_recovers_a_living_ally_at_its_current_position() -> Result<()> {
    for target_dies in [false, true] {
        let mut prepared = prepared(ROSTER, 30);
        for index in [0, 2] {
            wound(&mut prepared.actors[index]);
        }
        let effect = effect(20);
        let release = PreparedSpell {
            sounds: vec![
                (0, crate::Sound::Cue(0)),
                (10, crate::Sound::Cue(7)),
                (89, crate::Sound::Cue(8)),
            ],
            recovery: vec![recovery_with_effect(10, Target, heal(30), effect)],
            ..PreparedSpell::new(SpellOrigin::Target, 90)
        };
        release.validate()?;
        prepared.resources.actions.entries[0] = casting_action(1, 8, Arc::new(release));
        prepared.resources.actor_setup[0].techniques[0]
            .capabilities
            .target = crate::TechniqueTarget::Ally;
        let mut battle = prepared.finish()?;
        let tp = battle.actors[0].tp;
        let enemy_hp = battle.actors[1].hp;
        let mut frame = battle.step(CASTER.request(ARTE, ALLY).into())?;
        let mut released = None;
        let mut recovered = None;
        let mut sounds = Vec::new();
        for tick in 0..120 {
            sounds.extend(
                cue_values!(frame.cues, Cue::Sound {sound: crate::Sound::Cue(id), ..}
                if [0,7,8].contains(id) => (tick, *id)),
            );
            if frame.has_cue(|cue| matches!(cue, Cue::Released { .. })) {
                assert!(released.replace(tick).is_none());
                battle.actors[2].position[0] += 100.;
                if target_dies {
                    battle.actors[2].hp = 0;
                    battle.actors[2].availability = Dead;
                }
            }
            if let Some(recipient) = cue_values!(frame.cues,
                Cue::Recovered {actor, nominal: 300, applied: 300, ..} => *actor)
            .next()
            {
                assert!(recovered.replace(tick).is_none());
                assert_eq!(recipient, if target_dies { CASTER } else { ALLY });
                let appearance = deferred_effects(&frame)
                    .into_iter()
                    .find(|request| request.appearance == effect)
                    .unwrap();
                assert_eq!(
                    (appearance.owner, appearance.target),
                    (recipient, recipient)
                );
                check_center(&battle, appearance);
            }
            observe!(format_args!("healing cast tick {tick}");
                frame.projectiles.is_empty();
                battle.actors[0].tp => tp - if released.is_some() { 8 } else { 0 };
                battle.actors[1].hp => enemy_hp;
            );
            frame = battle.idle()?;
        }
        assert_eq!(recovered.unwrap() - released.unwrap(), 10);
        let released = released.unwrap();
        observe!(format_args!("healing cast, ally dies {target_dies}");
            sounds => vec![(released, 0), (released + 10, 7), (released + 89, 8)];
            battle.actors[2].hp => if target_dies { 0 } else { 400 };
            !battle.spell_active(CASTER, Primary);
        );
    }
    Ok(())
}

#[test]
fn delayed_volley_preserves_shot_spacing() -> Result<()> {
    for (side, hold_ticks, enemy_image) in [
        (Party, 0, None),
        (Party, 71, None),
        (Enemy, 71, None),
        (Enemy, 49, Some(1)),
    ] {
        let mut battle = battle();
        battle.actors[0].side = side;
        battle.actors[1].side = if side == Party { Enemy } else { Party };
        battle.actors[0].position = [500., 0., 500.];
        battle.actors[0].heading = 0.;
        battle.actors[0].body.center_offset = [0., 12., 0.];
        let trail = EffectAppearance::fixture(37, 25);
        let mut volley = salvo(SpellOrigin::Caster, 20, [4, 12, 20]);
        for projectile in &mut volley.projectiles {
            projectile.launch = crate::SpellLaunch::CasterAbove {
                center_height_scale: 2.,
                height_offset: 5.,
            };
            let definition = Arc::make_mut(&mut projectile.definition);
            definition.velocity = [1., 2., 3.];
            definition.effects.trail = Some((trail, 1));
        }
        if hold_ticks > 0 {
            volley.cutin = Some(crate::SpellCutin {
                at: 8,
                enemy_image,
                scene: crate::ArteScene::Spell(251),
                duration: 71,
                hold_ticks,
                reveal: enemy_image
                    .is_none()
                    .then(|| (12, "Holy Judgment".into(), 90)),
                deferred_notice: enemy_image.map(|_| (12, 150)),
            });
        }
        let resident = battle.release(volley, CASTER, OPPONENT, None);
        if enemy_image.is_some() {
            battle.bind_scene(resident, false);
        }
        let reveal = if enemy_image.is_some() {
            Cue::Notice {
                actor: CASTER,
                action: ARTE,
                duration: 150,
            }
        } else {
            Cue::EffectNotice {
                actor: CASTER,
                text: "Holy Judgment".into(),
                duration: 90,
            }
        };
        let mut paused = 0;
        let hold_ticks = if side == Party || enemy_image.is_some() {
            hold_ticks
        } else {
            0
        };
        for elapsed in 0..=20 + hold_ticks {
            let frame = battle.idle()?;
            paused += u16::from(frame.clock.paused());
            let shot = frame.first_projectile(resident);
            if let Some(projectile) = shot {
                let first = &battle.projectiles[&projectile];
                observe!(format_args!("projectile birth {elapsed}");
                    first.frame.position => [501., 31., 503.];
                    !first.frame.contact_active, "birth does not submit a contact";
                );
                assert_cue!(frame.cues, Cue::InitializedEffect(effect)
                    if effect.appearance == trail && effect.origin == first.frame.position);
            }
            let portrait = frame.has_cue(|cue| {
                matches!(cue, Cue::Cutin { action, scene: crate::ArteScene::Spell(251), image, .. }
                    if *action == resident && *image == enemy_image.unwrap_or_default())
            });
            observe!(format_args!("{side:?} hold={hold_ticks} image={enemy_image:?} tick={elapsed}");
                shot.is_some() => [4, 12 + hold_ticks, 20 + hold_ticks].contains(&elapsed);
                portrait => hold_ticks > 0 && elapsed == 8;
                frame.cues.contains(&reveal) => hold_ticks > 0 && elapsed == 12 + hold_ticks;
            );
        }
        observe!(paused => hold_ticks, !battle.spell_active(CASTER, Primary));
    }
    Ok(())
}

/// Move the recipient again after startup. Stored origins must retain the
/// earlier position, whereas a following spell must use the current center.
fn target_flight(origin: SpellOrigin, owner: ActorId, target: ActorId, height: f32) -> Result<()> {
    let mut battle = battle();
    battle.actors[target].body.center_offset = [0., 80., 0.];
    let following = origin == SpellOrigin::FollowingTarget;
    let (last, shots) = if following { (8, [4, 6]) } else { (6, [2, 4]) };
    let mut spell = salvo(origin, last, shots);
    if following {
        spell.transition_ticks = 2;
        spell.startup.push((3, SpellStartup::Effect(effect(1))));
    } else {
        Arc::make_mut(&mut spell.projectiles[1].definition).offset = [0., 12., 0.];
    }
    let resident = battle.release(spell, owner, target, None);
    let mut seen = std::collections::BTreeSet::new();
    let mut births = Vec::new();
    for tick in 0..=last {
        let actor = &mut battle.actors[target];
        if following {
            actor.position = [100. + 100. * f32::from(tick), 0., 50.];
        } else if tick == 1 || tick == 2 {
            actor.position[0] += if tick == 1 { 100. } else { 500. };
        }
        let frame = battle.idle()?;
        let actor = &battle.actors[target];
        if tick == 0 || following && tick < 3 {
            assert!(battle.volleys[&resident].origin.is_none());
        } else if tick == 1 {
            let at = [actor.position[0], height, 0.];
            assert_eq!(battle.volleys[&resident].origin, Some(at));
        }
        let center = actor.effect_origin();
        if following {
            let effects = cue_values!(frame.cues, Cue::Effect(r) => (r.origin,r.follow));
            let expected = (tick == 3).then_some((center, Some(Center(target))));
            assert_eq!(
                effects.collect::<Vec<_>>(),
                expected.as_slice(),
                "tick {tick}"
            );
        }
        for shot in frame.projectiles.iter().filter(|p| seen.insert(p.id)) {
            if following {
                assert_eq!(shot.position, center);
            } else {
                let x = if tick == 2 { 100. } else { 600. };
                assert_eq!(battle.projectiles[&shot.id].target_point, [x, 80., 0.]);
            }
            births.push((tick, shot.position));
        }
        assert_eq!(
            battle.spell_active(owner, Primary),
            tick < last,
            "tick {tick}"
        );
    }
    let positions = if following {
        [[500., 80., 50.], [700., 80., 50.]]
    } else {
        [[100., height, 0.], [100., height + 12., 0.]]
    };
    assert_eq!(births, [(shots[0], positions[0]), (shots[1], positions[1])]);
    Ok(())
}

#[test]
fn target_spells_retain_the_next_update_origin_through_the_authored_duration() -> Result<()> {
    for (origin, height) in [(SpellOrigin::Target, 80.), (SpellOrigin::TargetGround, 0.)] {
        target_flight(origin, CASTER, OPPONENT, height)?;
        target_flight(origin, OPPONENT, CASTER, height)?;
    }
    Ok(())
}

#[test]
fn following_spell_keeps_its_visual_target_and_samples_each_pulse_center() -> Result<()> {
    target_flight(SpellOrigin::FollowingTarget, CASTER, OPPONENT, 80.)
}

resonance_content::scenarios! {
    released_volley_aim_uses_the_prior_center_in_both_roster_orders(
        b = battle(); (owner, target) in [(CASTER, OPPONENT), (OPPONENT, CASTER)]
    ) {
        {
            b.actors[target].body.center_offset = [0., 80., 0.];
            b.actors[target].position = [100., 0., 200.];
            b.actors[owner].position = [-500., 0., 0.];
            b.idle()?;

            let mut definition = salvo(SpellOrigin::SceneFixed { position: [0.; 3] }, 4, [2]);
            let projectile = Arc::make_mut(&mut definition.projectiles[0].definition);
            projectile.motion.aim_at_target = true;
            projectile.contact = None;
            let resident = b.release(definition, owner, target, None);
            b.idle()?;
            b.actors[target].position = [200., 0., 300.];
            b.actors[owner].hit_stop = 3;
            let age = b.volleys[&resident].age;
            let aim = b.volleys[&resident].projectile_target;
            let centers = b.actor_start_centers.clone();
            b.play(Pause)?;
        } => [
            b.volleys[&resident].age => age,
            b.volleys[&resident].projectile_target => aim,
            b.actor_start_centers => centers,
        ];
        {
            b.idle()?;
            b.actors[target].position = [300., 0., 400.];
            let id = b.idle()?.first_projectile(resident).unwrap();
            let projectile = &b.projectiles[&id];
        } => [
            projectile.target_point => [200., 80., 300.],
            projectile.velocity => crate::distance::normalize([200., 80., 300.]),
            b.actors[owner].hit_stop > 0,
        ];
    }
}

#[test]
fn scene_transition_holds_gameplay_while_release_feedback_advances() -> Result<()> {
    let mut battle = battle();
    let parent = battle.step(request())?.actions[0].0;
    let parent_age = battle.action_age(parent);
    let mut definition = salvo(SpellOrigin::Caster, 8, [4]);
    definition.transition_ticks = 3;
    definition.caster_protection =
        Some(resonance_content::battle_scene::CasterProtection::Transition(3));
    definition.reservation = Some(resonance_content::battle_scene::SpellReservation {
        party_protection: 2,
        release_at: 1,
    });
    let tint = crate::StageTint {
        color: [8, 12, 16],
        duration: 20,
    };
    definition.stage_tint = Some(tint);
    let gesture = crate::AttackPose {
        repeat: true,
        ..crate::tests::attack_pose(7, 80, 0.5, 12)
    };
    definition.policy = crate::SpellPolicy::CasterPose {
        tick: 5,
        gesture: Some(gesture),
        lift: None,
    };
    definition.startup.push((
        2,
        SpellStartup::DeferredEffect(EffectAppearance::fixture(1, 1)),
    ));
    let resident = battle.release(definition, CASTER, OPPONENT, Some(parent));
    battle.bind_scene(resident, true);
    let release = Cue::Casting {
        source: Some(resident),
        actor: CASTER,
        action: ARTE,
        phase: crate::CastPhase::Released,
    };
    let positions: Vec<_> = battle.actors().iter().map(|a| a.position).collect();
    // A cast normally visits release age zero at the end of its gameplay update.
    battle.advance_volleys(&mut vec![], VolleyPass::All)?;
    for age in 1..=3 {
        assert!(!battle.command_admission_allowed());
        let frame = battle.idle()?;
        observe!(format_args!("transition age {age}");
            frame.clock => BattleClock::SpellTransition;
            !frame.cues.contains(&release);
            !frame.has_cue(|cue| matches!(cue, Cue::StageTint(_)));
            frame.clock.paused();
            !frame.clock.feedback_paused();
            battle.action_age(parent) => parent_age;
            battle.action_age(resident) => Some(age + 1);
            frame.actors.iter().map(|a| a.position).collect::<Vec<_>>() => positions;
            frame.projectiles.is_empty();
            frame.has_cue(|cue| matches!(cue, Cue::DeferredEffect(_))) => age == 2;
        );
    }
    assert!(battle.command_admission_allowed());
    // The opening volley will claim the scene after this tick's actor visits.
    assert!(battle.martial_finisher_blocked());
    assert_eq!(battle.actors[0].reaction.protection.remaining, 0);
    let frame = battle.idle()?;
    observe!("release";
        frame.clock => BattleClock::Running;
        frame.cues.contains(&release);
        frame.projectiles.len() => 1;
        frame.cues.contains(&Cue::StageTint(tint));
        battle.action_age(parent) > parent_age;
        !battle.command_admission_allowed();
        battle.actors[0].reaction.protection.remaining => 3;
        battle.actors[1].reaction.protection.remaining => 0;
        battle.actors[2].reaction.protection.remaining => 2;
    );
    let mut interrupted = battle.clone();
    interrupted.play(Interrupt(resident))?;
    assert!(interrupted.command_admission_allowed());
    let frame = battle.idle()?;
    assert!(battle.action_scene_blocks(OPPONENT));
    assert!(!frame.cues.contains(&release));
    let gesture = crate::ModelRequest::Play {
        actor: CASTER,
        motion: gesture.clip,
        pose: gesture.playback(),
    };
    assert!(frame.model_requests.contains(&gesture));
    assert!(!frame.has_cue(|cue| matches!(cue, Cue::StageTint(_))));
    for age in 6..=8 {
        let frame = battle.idle()?;
        observe!(format_args!("release age {age}");
            !frame.model_requests.contains(&gesture);
            battle.command_admission_allowed();
            !battle.martial_finisher_blocked();
            battle.spell_active(CASTER, Primary) => age < 8;
            frame.cues.contains(&Cue::Completed { action: resident }) => age == 8;
        );
    }
    assert!(!battle.spell_active(CASTER, Primary));
    Ok(())
}

fn periodic_battle(with_projectile: bool) -> Result<Battle> {
    let mut spell = PreparedSpell::new(SpellOrigin::Caster, 3);
    spell.recovery.push(recovery(0, Target, heal(30)));
    if with_projectile {
        let mut shot = crate::tests::contact_projectile(false, false);
        shot.contact.as_mut().unwrap().hit.kind = crate::DamageKind::Magic;
        spell
            .projectiles
            .push(SpellProjectile::new(0, Arc::new(shot)));
    }
    let mut prepared = prepare_actors([Party, Enemy], 1);
    prepared.resources.actor_setup[1].periodic_spell = Some(crate::PeriodicSpell {
        interval_ticks: 1,
        choices: vec![Arc::new(spell)],
    });
    prepared.finish()
}

crate::tests::scenario::commands! {
    periodic_spells_reset_power_only_when_releasing_projectiles(
        b = periodic_battle(armed)?;
        (armed, initial, expected) in [(true, 0, 100), (true, 150, 100), (false, 150, 150)]
    ) {
        {
            b.idle()?;
            b.actors[OPPONENT].casting_state.power_percent = initial;
        } Tick => [
            b.spell_active(OPPONENT, Secondary),
            b.actors[OPPONENT].casting_state.power_percent => expected,
        ];
        {
            // The next roll finds the secondary slot occupied.
            b.actors[OPPONENT].casting_state.power_percent = 145;
        } Tick => [b.actors[OPPONENT].casting_state.power_percent => 145];
    }

    independent_slots_survive_caster_actions_and_reject_replacement(b = battle()) {
        {
            let mut cues = vec![];
            let primary = b.release_test_spell(OPPONENT, Primary, &mut cues)?.unwrap();
            let secondary = b.release_test_spell(ALLY, Secondary, &mut cues)?.unwrap();
        } => [primary != secondary];
        request() -> frame => [frame.started_actions(CASTER).next().is_some()];
        {
            let age = b.action_age(primary);
            cues.clear();
        } => [
            b.release_test_spell(ALLY, Primary, &mut cues)? => None,
            cues.is_empty(),
            b.volleys[&primary].target => OPPONENT,
            b.volleys[&secondary].target => ALLY,
            b.action_age(primary) => age,
        ];
        Interrupt(primary) => [
            !b.spell_active(CASTER, Primary),
            b.spell_active(CASTER, Secondary),
            b.release_test_spell(OPPONENT, Primary, &mut cues)?.is_some(),
        ];
    }

    released_spell_survives_caster_interruption_hurt_and_death_then_cleans_up(b = battle()) {
        {
            let parent = b.step(request())?.actions[0].0;
            let resident = b.release(spell(), CASTER, OPPONENT, Some(parent));
            let frame = b.step(BattleInput {
                interrupt: vec![parent, parent],
                ..Default::default()
            })?;
        } => [
            frame.count_cues(|cue| *cue == Cue::Interrupted { action: parent }) => 1,
            b.action_age(parent) => None,
            frame.actors[CASTER].activity => Activity::Idle,
            b.spell_active(CASTER, Primary),
        ];
        {
            b.begin_hurt(CASTER, 10, &mut vec![]);
            b.idle()?;
            b.actors[CASTER].hp = 0;
            b.enter_death(CASTER, &mut vec![]);
            let mut completed = false;
            for _ in 0..90 {
                completed |= b.idle()?.cues.contains(&Cue::Completed { action: resident });
            }
        } => [completed, b.actors[CASTER].hp => 0, !b.spell_active(CASTER, Primary)];
    }
}

fn nurse() -> PreparedSpell {
    let definition = PreparedSpell {
        recovery: vec![recovery_with_effect(182, LivingAllies, heal(40), effect(6))],
        transition_ticks: 60,
        startup: vec![
            (61, SpellStartup::Effect(effect(1))),
            (
                61,
                SpellStartup::AllyRing {
                    effects: [2, 3, 4, 5].map(effect),
                    first_heading: 15.,
                    heading_step: 90.,
                },
            ),
        ],
        ..PreparedSpell::new(SpellOrigin::Caster, 313)
    };
    definition.validate().unwrap();
    definition
}

#[test]
fn enemy_nurse_heals_more_allies_than_the_ring_has_models() -> Result<()> {
    let mut battle = prepared([Party, Enemy, Enemy, Enemy, Enemy, Enemy], 30).finish()?;
    battle.release(nurse(), OPPONENT, OPPONENT, None);
    let mut cues = Vec::new();
    for age in 0..=182 {
        cues.clear();
        battle.advance_volleys(&mut cues, VolleyPass::All)?;
        if age == 61 {
            let ring = cue_values!(cues, Cue::DeferredEffect(request) => request.appearance.member)
                .collect::<Vec<_>>();
            assert_eq!(ring, [2, 3, 4, 5]);
        }
    }
    observe!(battle.actors[0].hp => 50, battle.actors[1..].iter().all(|enemy| enemy.hp == 90));
    Ok(())
}

#[test]
fn party_recovery_keeps_roster_models_separate_from_living_recipients() -> Result<()> {
    let mut battle = prepared([Party, Enemy, Party, Party, Party], 30).finish()?;
    battle.actors.iter_mut().for_each(wound);
    battle.actors[3].hp = 0;
    battle.actors[3].availability = Dead;
    battle.actors[4].availability = Petrified;
    battle.actors[2].availability = Absent;
    battle.actors[0].heading = 90.;
    battle.release(nurse(), CASTER, CASTER, None);
    battle.advance_volleys(&mut vec![], VolleyPass::All)?;
    let mut recovered = Vec::new();
    for elapsed in 1..=313 {
        if elapsed == 100 {
            // This reserve joins after the model ring starts, before recovery.
            battle.actors[2].availability = Active;
            battle.actors[2].position[0] += 100.;
        }
        let frame = battle.idle()?;
        let effects = cue_values!(frame.cues,
            Cue::Effect(request) | Cue::DeferredEffect(request) => request)
        .collect::<Vec<_>>();
        if elapsed == 61 {
            assert_eq!(effects.len(), 4);
            assert_eq!(effects[0].appearance, effect(1));
            assert_eq!(count_cues!(frame.cues, Cue::DeferredEffect(_)), 3);
            for (slot, request) in effects[1..].iter().enumerate() {
                observe!(format_args!("nurse slot {slot}");
                    request.appearance => effect(2 + slot as u16);
                    request.origin => [0.; 3];
                    request.heading => 105. + slot as f32 * 90.;
                );
            }
        } else if elapsed == 182 {
            assert_eq!(effects.len(), 2);
            for request in effects {
                check_center(&battle, request);
            }
        } else {
            assert!(effects.is_empty());
        }
        for actor in cue_values!(frame.cues,
            Cue::Recovered { actor, nominal: 400, applied: 400, .. } => *actor
        ) {
            assert_eq!(elapsed, 182);
            recovered.push(actor);
        }
        assert_eq!(battle.spell_active(CASTER, Primary), elapsed < 313);
    }
    observe!("after party recovery";
        recovered => [CASTER, ALLY];
        battle.actors[1].hp => 100;
        battle.actors[3].hp => 0;
        battle.actors[4].hp => 100;
    );
    Ok(())
}

fn support_battle() -> Battle {
    let mut battle = battle();
    for actor in &mut battle.actors {
        actor.control = Control::Manual;
    }
    let ally = &mut battle.actors[2];
    ally.position = [300., 0., 0.];
    ally.equipment.max_tp = 200;
    ally.tp = 195;
    battle
}

// Count only exact recovery notices. Visit every intervening tick as well as
// the impact, so repeated effects, early changes and lingering slots fail.
fn support_timeline(
    mut battle: Battle,
    release: PreparedSpell,
    moving: bool,
    check: impl Fn(&Actor, u32, &BattleFrame),
) {
    release.validate().unwrap();
    let duration = u32::from(release.duration);
    battle.release(release, CASTER, ALLY, None);
    for tick in 0..=duration {
        if moving {
            battle.actors[ALLY].position[0] += 10.;
        }
        let frame = battle.idle().unwrap();
        check(&battle.actors[ALLY], tick, &frame);
    }
    assert!(!battle.spell_active(CASTER, Primary));
}

fn check_tp(frame: &BattleFrame, target: &Actor, tick: u32, impact: u32, must_float: bool) {
    let count = count_cues!(frame.cues, Cue::Recovered { actor: ALLY, kind: crate::RecoveryKind::Tp,
        nominal: 15, applied: 5, floating } if !must_float || *floating);
    observe!(format_args!("TP pulse at {impact}, tick {tick}");
        target.tp => if tick < impact { 195 } else { 200 };
        count => usize::from(tick == impact);
    );
}

#[test]
fn support_pulses_cap_tp_apply_buffs_and_cure_petrified_recipients_once() {
    use crate::RecoveryEffectPlacement::*;
    use crate::conditions::Conditions;
    use Condition::{AttackUp, DefenseUp, Petrified as Stone, PoisonMild};
    let effect = EffectAppearance::fixture(0, 1);
    let tp = RecoveryBenefit::Tp { amount: 15 };
    let boost = RecoveryBenefit::Stat {
        condition: DefenseUp,
        percent: 10,
        duration: Some(1800),
    };
    let cure = RecoveryBenefit::from(crate::conditions::Cure::Physical);
    let center = Center(ALLY);
    let at = |owner, follow, height, heading, scale| {
        effect
            .at(owner, ALLY, [300., height, 0.], heading)
            .tracked(follow, scale)
    };
    let target_facing = at(CASTER, center, 80., 180., 1.);
    for (benefit, placement, expected) in [
        (tp, RecipientCenter, at(ALLY, center, 80., 0., 1.25)),
        (
            boost,
            RecipientFacingCenter,
            at(CASTER, center, 80., 180., 1.25),
        ),
        (tp, RecipientFacingCenterUnscaled, target_facing),
        (cure, RecipientRoot, at(ALLY, Root(ALLY), 0., 180., 1.)),
        (tp, CasterFacingCenter, at(CASTER, center, 80., 90., 1.)),
    ] {
        let mut battle = support_battle();
        battle.actors[0].heading = 90.;
        battle.actors[0].facing_direction = [1., 0., 0.];
        let target = &mut battle.actors[2];
        target.body.center_offset = [0., 80., 0.];
        target.heading = 180.;
        target.facing_direction = [0., 0., -1.];
        target.effect_scale = 1.25;
        if benefit == cure {
            target.availability = Petrified;
            target.conditions = Conditions::new(Layers {
                base: [Stone, PoisonMild, AttackUp].into_iter().collect(),
                ..Default::default()
            });
        }
        let release = PreparedSpell {
            recovery: vec![SpellRecovery {
                effect_placement: placement,
                ..recovery_with_effect(3, Target, benefit, effect)
            }],
            ..PreparedSpell::new(SpellOrigin::Caster, 6)
        };
        support_timeline(battle, release, false, |target, tick, frame| {
            let impact = tick == 3;
            assert_eq!(
                deferred_effects(frame),
                impact.then_some(&expected).as_slice(),
                "{placement:?} at tick {tick}"
            );
            let conditions = &target.conditions;
            match benefit {
                RecoveryBenefit::Tp { .. } => check_tp(frame, target, tick, 3, true),
                RecoveryBenefit::Stat { .. } => {
                    let labels = stat_labels(&frame.cues, Some(ALLY), DefenseUp);
                    observe!(format_args!("buff tick {tick}");
                        conditions.magnitude(DefenseUp) => if tick < 3 { 0 } else { 10 };
                        labels => usize::from(impact);
                    );
                    if tick >= 3 {
                        assert_eq!(conditions.remaining(DefenseUp), Some(1800 - (tick - 3)));
                    }
                }
                RecoveryBenefit::Cure { .. } => {
                    observe!(format_args!("cure tick {tick}");
                        target.is_petrified() => tick < 3;
                        conditions.base().contains(PoisonMild) => tick < 3;
                        conditions.base().contains(AttackUp);
                    );
                }
                _ => unreachable!(),
            }
        });
    }

    let mut battle = support_battle();
    battle.actors[CASTER].body.center_offset = [0., 40., 0.];
    let mut transfer = PreparedSpell::new(SpellOrigin::Caster, 14);
    transfer.policy = crate::SpellPolicy::TransferRecovery {
        appearance: effect,
        apex: 120.,
        speed: 20.,
        benefit: tp,
    };
    support_timeline(battle, transfer, true, |target, tick, frame| {
        let expected = match tick {
            1..=4 => Some([0., 40. + tick as f32 * 20., 0.]),
            5..=9 => Some([target.position[0], 120. - (tick - 4) as f32 * 20., 0.]),
            _ => None,
        };
        let observed = deferred_effects(frame)
            .into_iter()
            .map(|r| (r.origin, r.owner, r.target, r.follow))
            .collect::<Vec<_>>();
        let expected = expected.map(|p| (p, CASTER, ALLY, None));
        assert_eq!(observed, expected.as_slice(), "transfer tick {tick}");
        check_tp(frame, target, tick, 9, false);
    });
}
