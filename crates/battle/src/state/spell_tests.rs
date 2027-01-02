use super::*;
use crate::tests::prelude::*;
use crate::{
    ActorAvailability::*,
    EffectAppearance,
    EffectFollow::{Actor as Root, Center},
    PreparedSpell, RecoveryBenefit,
    RecoveryTargets::{LivingAllies, Target},
    Side::{Enemy, Party},
    SpellOrigin, SpellProjectile, SpellRecovery,
    SpellSlot::{Primary, Secondary},
    SpellStartup,
    attack::PlayPose,
    conditions::{ConditionLabel, Layers},
    tests::{heal, launch_projectile, prepared, recovery, salvo},
};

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
        self.release_volley(spell.into(), actor, target, Primary, parent)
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
) -> crate::ActionDefinition {
    let mut action = crate::tests::cast(duration, cost);
    let definition = crate::tests::cast_mut(&mut action);
    definition.recovery = 90;
    definition.release = release;
    action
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
    battle.actors[0].apply_test_stat(Condition::AttackDown, 10, 100);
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
    volley.step(&mut battle, ActionId(42))?;
    assert_cue!(battle.cues, Cue::Cutin { scene: actual, action: ActionId(42), duration: 10, image: 0 }
            if *actual == scene);
    assert_eq!(battle.timed_hold_remaining(), None);
    assert_cue!(battle.cues, Cue::DeferredEffect(e) if e.origin == [200., 0., 100.] && e.heading == 90.);
    battle.actors[0].heading = 0.;
    battle.actors[1].position = [900., 0., 900.];
    for age in 1..=100 {
        if age == 13 {
            let caster = &battle.actors[0].conditions;
            assert!(!caster.effective().contains(Condition::AttackDown));
            battle.actors[0].apply_test_stat(Condition::AttackDown, 10, 100);
        }
        if age == 40 {
            battle.actors[2].position = [10., 0., 0.];
        }
        assert_eq!(volley.step(&mut battle, ActionId(42))?, age == 100);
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
    let labels = stat_labels(&battle.cues, None, Condition::AttackUp);
    let notices = cue_values!(battle.cues, Cue::EffectNotice { actor, text, duration }
        => (*actor, text.as_str(), *duration));
    observe!("dismissed summon";
        notices.collect::<Vec<_>>() => [(CASTER, "Summon", 100)];
        battle.projectiles.len() => 1;
        battle.projectiles.values().next().unwrap().action => ActionId(43);
    );
    let clears = count_cues!(battle.cues, Cue::ClearEffectBank { actor: CASTER, resource } if resource.0 == 2);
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
    casting.rules_mut().actions.entries[0] = casting_action(8, 7, Arc::clone(&volley.definition));
    observe!("summon before Over Limit";
        !casting.technique_queue_admitted(CASTER, ARTE);
        casting.approach_candidate(CASTER, ARTE, [0., 1000.], false, None) => Err(crate::Rejection::Unavailable);
    );
    let actor = &mut casting.actors[CASTER];
    actor.equipment.ex = [
        Ex::SpeedCast,
        Ex::AngelSong,
        Ex::Rhythm,
        Ex::SpellSave,
        Ex::Reprise,
        Ex::QuickCast,
        Ex::RandomCast,
    ]
    .into();
    actor.casting_state.previous_spell = Some(ARTE);
    actor.casting_state.interrupted = Some((ARTE, 1));
    actor.reload_layers(Layers {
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
        casting.advance_summon_entry()?;
    }
    observe!(!casting.summon_entry.active(), casting.volleys.len() => 1);
    Ok(())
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
            for _ in 0..=transition_ticks {
                assert!(!volley.step(&mut battle, ActionId(0))?);
                assert!(volley.origin.is_none() && battle.cues.is_empty());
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
            volley.step(&mut battle, ActionId(0))?;
            let captured = volley.origin.unwrap();
            crate::tests::assert_vector_close(captured, expected, 0.0001);
            assert_cue!(battle.cues, Cue::Effect(request) if request.origin == captured);
            let heading = battle.actors[0].heading;
            battle.actors[0].position = [500., 500., 500.];
            battle.actors[0].heading = 180.;
            battle.actors[1].position = [900., 900., 900.];
            battle.cues.clear();
            volley.step(&mut battle, ActionId(0))?;
            assert!(battle.cues.is_empty() && battle.projectiles.is_empty());
            volley.step(&mut battle, ActionId(0))?;
            observe!(volley.origin => Some(captured), volley.heading => heading);
            let offset = if heading == 90. {
                [40., 30., 0.]
            } else {
                [0., 30., 40.]
            };
            let point: [f32; 3] = std::array::from_fn(|axis| captured[axis] + offset[axis]);
            let [Cue::Effect(placed), Cue::Effect(world)] = battle.cues.as_slice() else {
                panic!("unexpected delayed spell effects: {:?}", battle.cues);
            };
            crate::tests::assert_vector_close(placed.origin, point, 0.0001);
            assert_eq!(placed.heading, heading + 20.);
            assert_eq!(world.origin, captured);
            assert_eq!(world.heading, 0.);
            let projectile = battle.projectiles.values().next().unwrap();
            let expected_birth = [point[0], point[1], point[2] - 10.];
            crate::tests::assert_vector_close(projectile.frame.position, expected_birth, 0.0001);
            assert_eq!(projectile.frame.heading, 180.);
            assert_eq!(projectile.target_point, [captured[0], 64., captured[2]]);
        }
    }
    Ok(())
}

#[track_caller]
fn wound(actor: &mut Actor) {
    actor.control = Control::Manual;
    actor.set_test_hp(100, 1000);
}

// Match the entire impact, including order and placement. Empty slices
// forbid stray recovery notices and effects on the intervening updates.
#[track_caller]
fn check_healing(
    battle: &Battle,
    frame: &BattleFrame,
    recipients: &[ActorId],
    amount: i32,
    visual: EffectAppearance,
) {
    use crate::RecoveryKind::Hp;
    let notices = cue_values!(frame.cues, Cue::Recovered {actor, kind, nominal, applied, ..} => {
        assert_eq!((*kind, *nominal, *applied), (Hp, amount, amount));
        *actor
    });
    let effects = deferred_effects(frame);
    observe!(format_args!("update {}", frame.update);
        notices.collect::<Vec<_>>() => recipients;
        effects.len() => recipients.len();
    );
    for (&id, r) in recipients.iter().zip(effects) {
        observe!(format_args!("heal {id:?}");
            (r.owner, r.target, r.appearance) => (id, id, visual);
            r.origin => battle.actors[id].effect_origin();
            r.follow => Some(Center(id));
        );
    }
}

#[test]
fn healing_cast_pays_once_and_recovers_a_living_ally_at_its_current_position() -> Result<()> {
    for recipient in [CASTER, ALLY] {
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
        let mut prepared =
            crate::tests::prepared_action(ROSTER, casting_action(1, 8, release.into()));
        wound(&mut prepared.actors[CASTER]);
        wound(&mut prepared.actors[ALLY]);
        let row = prepared.resources.technique_mut(0, ARTE);
        row.capabilities.target = crate::TechniqueTarget::Ally;
        let mut battle = prepared.finish()?;

        // One chant update precedes release. Change the target afterward so
        // cached placement and an early choice of replacement both fail.
        let mut frame = battle.step(CASTER.request(ARTE, ALLY).into())?;
        for tick in 0..120 {
            let sound = match tick {
                2 => Some(0),
                12 => Some(7),
                91 => Some(8),
                _ => None,
            };
            observe!(format_args!("heal {recipient:?}, tick {tick}");
                frame.sounds() => sound.as_slice();
                frame.release_count() => usize::from(tick == 2);
                frame.projectiles.is_empty();
                battle.actors[CASTER].tp => if tick < 2 { 40 } else { 32 };
                battle.actors[OPPONENT].hp => 50;
            );
            let healed = (tick == 12).then_some(recipient);
            check_healing(&battle, &frame, healed.as_slice(), 300, effect);
            if tick == 2 {
                let ally = &mut battle.actors[ALLY];
                ally.position[0] += 100.;
                if recipient == CASTER {
                    ally.mark_dead();
                }
            }
            frame = battle.idle()?;
        }
        observe!("healing complete";
            battle.actors[ALLY].hp => if recipient == ALLY { 400 } else { 0 };
            battle.actors[CASTER].hp => if recipient == CASTER { 400 } else { 100 };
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
        volley.element = (side == Party).then_some(crate::Element::Ice);
        battle.actors[CASTER].elements.action = Some(crate::Element::Ice);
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
        battle.actors[CASTER].elements.action = Some(crate::Element::Fire);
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
            let shot = frame.launches(resident).next();
            if let Some(first) = shot {
                observe!(format_args!("projectile birth {elapsed}");
                    first.position => [501., 31., 503.];
                    !first.contact_active, "birth does not submit a contact";
                );
                assert_cue!(frame.cues, Cue::InitializedEffect(effect)
                    if effect.appearance == trail && effect.origin == first.position
                        && effect.element == Some(crate::Element::Ice));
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

#[test]
fn volley_origin_and_aim_sample_different_visits_in_both_roster_orders() -> Result<()> {
    use SpellOrigin::{FollowingTarget, SceneFixed, Target, TargetGround};
    // An advancing target makes the retained origin, the previous collision
    // center used for aim, and the live visual center all distinguishable.
    for origin in [
        Target,
        TargetGround,
        FollowingTarget,
        SceneFixed { position: [0.; 3] },
    ] {
        let following = origin == FollowingTarget;
        let fixed = matches!(origin, SceneFixed { .. });
        let (last, shots) = if following { (8, [4, 6]) } else { (6, [2, 4]) };
        let mut spell = salvo(origin, last, shots);
        if following {
            spell.transition_ticks = 2;
            spell.startup.push((3, SpellStartup::Effect(effect(1))));
        } else if fixed {
            for shot in &mut spell.projectiles {
                Arc::make_mut(&mut shot.definition).motion.aim_at_target = true;
            }
        } else {
            Arc::make_mut(&mut spell.projectiles[1].definition).offset = [0., 12., 0.];
        }
        let height = if origin == TargetGround { 0. } else { 80. };
        let stored = [200., height, 300.];
        for (owner, target) in [(CASTER, OPPONENT), (OPPONENT, CASTER)] {
            let mut b = battle();
            b.actors[owner].position = [-500., 0., 0.];
            b.actors[target].body.center_offset = [0., 80., 0.];
            b.actors[target].position = [100., 0., 200.];
            b.idle()?;
            let resident = b.release(spell.clone(), owner, target, None);
            for tick in 0..=last {
                let x = 100. * f32::from(tick);
                b.actors[target].position = [x + 100., 0., x + 200.];
                if tick == 1 && fixed {
                    b.actors[owner].hit_stop = 3;
                    let age = b.volleys[&resident].age;
                    let aim = b.volleys[&resident].projectile_target;
                    let geometry = b.runtime.iter().map(|r| r.geometry).collect::<Vec<_>>();
                    b.play(Pause)?;
                    observe!("pause before aiming";
                        b.volleys[&resident].age => age;
                        b.volleys[&resident].projectile_target => aim;
                        b.runtime.iter().map(|r| r.geometry).eq(geometry);
                    );
                }
                let frame = b.idle()?;
                let center = [x + 100., 80., x + 200.];
                let effects = cue_values!(frame.cues, Cue::Effect(r) => (r.origin, r.follow));
                let startup = (following && tick == 3).then_some((center, Some(Center(target))));
                let launches = frame.launches(resident).collect::<Vec<_>>();
                observe!(format_args!("{origin:?} by {owner:?}, tick {tick}");
                    b.spell_active(owner, Primary) => tick < last;
                    effects.collect::<Vec<_>>() => startup.as_slice();
                    launches.len() => usize::from(shots.contains(&tick));
                );
                if !fixed && (tick == 0 || following && tick < 3) {
                    assert!(b.volleys[&resident].origin.is_none());
                } else if !following && !fixed && tick == 1 {
                    assert_eq!(b.volleys[&resident].origin, Some(stored));
                }
                for shot in launches {
                    let projectile = &b.projectiles[&shot.id];
                    let aim = [x, 80., x + 100.];
                    if !following {
                        assert_eq!(projectile.target_point, aim);
                    }
                    if fixed {
                        assert_eq!(projectile.velocity, crate::distance::normalize(aim));
                        if tick == 2 {
                            assert!(b.actors[owner].hit_stop > 0);
                        }
                    } else if following {
                        assert_eq!(shot.position, center);
                    } else {
                        let lift = if tick == shots[0] { 0. } else { 12. };
                        assert_eq!(shot.position, [200., height + lift, 300.]);
                    }
                }
            }
        }
    }
    Ok(())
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
    battle.advance_volleys(VolleyPass::All)?;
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
        shot.volume().hit.kind = crate::DamageKind::Magic;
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
            let primary = b.release_test_spell(OPPONENT, Primary)?.unwrap();
            let secondary = b.release_test_spell(ALLY, Secondary)?.unwrap();
        } => [primary != secondary];
        request() -> frame => [frame.started_actions(CASTER).next().is_some()];
        {
            let age = b.action_age(primary);
            b.cues.clear();
        } => [
            b.release_test_spell(ALLY, Primary)? => None,
            b.cues.is_empty(),
            b.volleys[&primary].target => OPPONENT,
            b.volleys[&secondary].target => ALLY,
            b.action_age(primary) => age,
        ];
        Interrupt(primary) => [
            !b.spell_active(CASTER, Primary),
            b.spell_active(CASTER, Secondary),
            b.release_test_spell(OPPONENT, Primary)?.is_some(),
        ];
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
fn nurse_keeps_roster_models_separate_from_living_recipients() -> Result<()> {
    // The enemy roster overflows the four available models. The party
    // starts with three models, then a reserve joins before impact.
    let enemies = [Party, Enemy, Enemy, Enemy, Enemy, Enemy];
    let party = [Party, Enemy, Party, Party, Party];
    for (owner, roster, ring, final_hp) in [
        (
            OPPONENT,
            &enemies[..],
            4,
            &[100, 500, 500, 500, 500, 500][..],
        ),
        (CASTER, &party, 3, &[500, 100, 500, 0, 100]),
    ] {
        let healed = final_hp
            .iter()
            .enumerate()
            .filter_map(|(i, &hp)| (hp == 500).then_some(ActorId(i as u8)))
            .collect::<Vec<_>>();
        let mut battle = prepared(roster.iter().copied(), 30).finish()?;
        battle.actors.iter_mut().for_each(wound);
        if owner == CASTER {
            battle.actors[3].mark_dead();
            battle.actors[4].availability = Petrified;
            battle.actors[ALLY].availability = Absent;
        }
        battle.actors[owner].heading = 90.;
        battle.release(nurse(), owner, owner, None);
        battle.advance_volleys(VolleyPass::All)?;
        for elapsed in 1..=313 {
            if owner == CASTER && elapsed == 100 {
                battle.actors[ALLY].availability = Active;
                battle.actors[ALLY].position[0] += 100.;
            }
            let frame = battle.idle()?;
            assert_eq!(battle.spell_active(owner, Primary), elapsed < 313);
            let startup =
                cue_values!(frame.cues, Cue::Effect(r) => r.appearance).collect::<Vec<_>>();
            assert_eq!(startup, (elapsed == 61).then(|| effect(1)).as_slice());
            if elapsed == 61 {
                let effects = deferred_effects(&frame);
                assert_eq!(effects.len(), ring);
                for (slot, request) in effects.into_iter().enumerate() {
                    observe!(format_args!("nurse slot {slot}");
                        request.appearance => effect(2 + slot as u16);
                        request.origin => [0.; 3];
                        request.heading => 105. + slot as f32 * 90.;
                    );
                }
            } else {
                let targets = if elapsed == 182 { &healed[..] } else { &[] };
                check_healing(&battle, &frame, targets, 400, effect(6));
            }
        }
        assert_eq!(
            battle.actors.iter().map(|a| a.hp).collect::<Vec<_>>(),
            final_hp
        );
    }
    Ok(())
}

fn support_battle() -> Battle {
    let mut battle = battle();
    for actor in &mut battle.actors {
        actor.control = Control::Manual;
    }
    let ally = &mut battle.actors[2];
    ally.position = [300., 0., 0.];
    ally.set_test_tp(195, 200);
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
    let element = Some(crate::Element::Light);
    let at = |owner, follow, height, heading, scale| {
        effect
            .at(owner, ALLY, [300., height, 0.], heading)
            .tracked(follow, scale)
            .with_element(element)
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
            target.conditions =
                Conditions::from_base([Stone, PoisonMild, AttackUp].into_iter().collect());
        }
        let release = PreparedSpell {
            element,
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
