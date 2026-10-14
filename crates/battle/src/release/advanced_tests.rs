use super::*;
use crate::{
    Actor,
    ActorAvailability::{Active, Dead, Petrified as Stone},
    Side::{Enemy, Party},
    conditions::{Condition, ConditionLabel, Conditions, Layers},
    tests::{self, actor, assert_cue, base_condition as afflicted, heal, recovery},
};
use Condition::{
    AttackDown, AttackUp, DefenseDown, DefenseUp, LongChant, MagicAttackUp, ShortChant, Weak,
};
use RecoveryTargets::*;
use SpellPolicy::Static;

const CASTER: ActorId = ActorId(0);
const SECOND: ActorId = ActorId(1);
const TARGET: ActorId = ActorId(2);
const CAPTURE: SpellPolicy = SpellPolicy::CaptureRecipient { at: 3, radius: 10. };
const CONE: SpellLaunch = SpellLaunch::ForwardCone {
    minimum_dot: 0.5,
    vertical_limit: 0.35,
};
const AREA: RecoveryTargets = Area {
    radius: 10.,
    inclusive: true,
};

fn roster(actors: impl Into<Vec<Actor>>) -> Battle {
    tests::prepared(actors.into(), 100).finish().unwrap()
}

fn battle() -> Battle {
    roster([actor(Party), actor(Enemy), actor(Enemy)])
}

fn stat(condition: Condition, percent: u8, duration: Option<u16>) -> SpellBenefit {
    Recovery(Benefit::Stat {
        condition,
        percent,
        duration,
    })
}

// A release runs on its own clock. Each visit uses the same source and
// retains previous cues so later checks catch duplicate feedback.
struct Scene {
    volley: Volley,
    source: ActionId,
    cues: Vec<Cue>,
}

fn scene(source: u64, policy: SpellPolicy) -> (Battle, Scene) {
    let battle = battle();
    let mut spell = tests::volley();
    spell.policy = policy;
    spell.origin = SpellOrigin::SceneFixed { position: [0.; 3] };
    spell.transition_ticks = 1;
    spell.duration = 10;
    let mut shot = (*spell.projectiles[0].definition).clone();
    shot.velocity = [0.; 3];
    shot.offset = [0.; 3];
    spell.projectiles = [3, 5]
        .map(|at| SpellProjectile::new(at, Arc::new(shot.clone())))
        .into();
    spell.validate().unwrap();
    let volley = Volley::new(&battle, spell.into(), CASTER, TARGET, SpellSlot::Primary);
    (
        battle,
        Scene {
            volley,
            source: ActionId(source),
            cues: vec![],
        },
    )
}

impl Scene {
    fn spell(&mut self) -> &mut PreparedSpell {
        Arc::make_mut(&mut self.volley.definition)
    }

    fn support(&mut self, pulses: impl Into<Vec<SpellRecovery>>) -> &mut PreparedSpell {
        let spell = self.spell();
        spell.projectiles.clear();
        spell.recovery = pulses.into();
        spell
    }

    #[track_caller]
    fn run(&mut self, battle: &mut Battle, ticks: u16) -> Result<()> {
        for _ in 0..ticks {
            let ended = self.volley.step(battle, self.source, &mut self.cues)?;
            assert!(!ended, "release ended early at age {}", self.volley.age);
        }
        Ok(())
    }
}

fn support(pulses: impl Into<Vec<SpellRecovery>>) -> Result<(Battle, Scene)> {
    let (battle, mut scene) = scene(403, Static);
    scene.support(pulses).validate()?;
    Ok((battle, scene))
}

fn apply(battle: &mut Battle, to: ActorId, benefits: &[SpellBenefit]) -> Result<Vec<Cue>> {
    let mut cues = Vec::new();
    SpellBenefit::apply_all(benefits, battle, CASTER, to, &mut cues)?;
    Ok(cues)
}

fn labels(cues: &[Cue]) -> impl Iterator<Item = (ActorId, ConditionLabel)> + '_ {
    cues.iter().filter_map(|cue| match cue {
        Cue::ConditionLabel { actor, kind, .. } => Some((*actor, *kind)),
        _ => None,
    })
}

#[test]
fn timed_refresh_keeps_a_battle_buff_until_cancellation() -> Result<()> {
    for (up, down) in [(AttackUp, AttackDown), (DefenseUp, DefenseDown)] {
        let mut battle = battle();
        for (percent, duration) in [(15, None), (10, Some(1800))] {
            let buff = stat(up, percent, duration);
            assert!(buff.valid());
            apply(&mut battle, CASTER, &[buff])?;
            let actor = &mut battle.actors[0];
            for _ in 0..=1800 {
                actor.advance_conditions(true);
            }
            assert_eq!(actor.conditions.magnitude(up), 15);
            assert_eq!(actor.conditions.remaining(up), None);
        }
        let conditions = &mut battle.actors[0].conditions;
        assert!(!conditions.apply_stat_condition(down, 10, 0, false));
        assert!(!conditions.base().contains(up));
        assert!(!conditions.base().contains(down));
        assert!(conditions.apply_stat_condition(up, 10, 0, false));
        assert_eq!(conditions.remaining(up), Some(1800));
    }
    Ok(())
}

#[test]
fn opposing_defense_pulse_preserves_signed_strength_and_recipient_rules() -> Result<()> {
    let vitals = |battle: &Battle| {
        battle
            .actors
            .iter()
            .map(|a| (a.hp, a.tp))
            .collect::<Vec<_>>()
    };
    for retained in [0, -25] {
        let (_, mut scene) = scene(402, Static);
        let actors = [Enemy, Enemy, Party, Party, Party, Party].map(actor);
        let mut battle = roster(actors);
        battle.actors[3]
            .conditions
            .apply_stat_condition(DefenseUp, 20, 900, false);
        battle.actors[4].conditions = Conditions::new(Layers {
            immunity: DefenseDown.into(),
            ..Default::default()
        });
        battle.actors[5].availability = Stone;
        if retained != 0 {
            battle.actors[2]
                .conditions
                .apply_stat_condition(DefenseDown, retained, 900, false);
        }
        let conditions: Vec<_> = battle
            .actors
            .iter()
            .map(|actor| actor.conditions.clone())
            .collect();
        let before = vitals(&battle);
        let mut expected = battle.random;
        // Each living opponent rolls, including the ordinarily immune actor.
        for _ in 0..3 {
            expected.next_u16();
        }
        let penalty = Benefit::DefenseDown {
            chance: 100,
            amount: 15,
            duration: None,
            tint: [32; 3],
        };
        scene
            .support([recovery(3, LivingOpponents, penalty)])
            .validate()?;
        scene.run(&mut battle, 3)?;
        assert!(battle.actors.iter().map(|a| &a.conditions).eq(&conditions));
        assert!(battle.model_requests.is_empty());
        scene.run(&mut battle, 3)?;
        let recipient = &battle.actors[2].conditions;
        assert_eq!(recipient.magnitude(DefenseDown), retained);
        assert!(recipient.base().contains(DefenseDown));
        assert_eq!(recipient.remaining(DefenseDown), None);
        let cancelled = battle.actors[3].conditions.effective();
        assert!(!cancelled.contains(DefenseUp));
        assert!(!cancelled.contains(DefenseDown));
        for index in [0, 1, 4, 5] {
            assert_eq!(battle.actors[index].conditions, conditions[index]);
        }
        let tinted: Vec<_> = battle
            .model_requests
            .iter()
            .filter_map(|request| match request {
                crate::ModelRequest::Tint { actor, color } => {
                    assert_eq!(*color, [32; 3]);
                    Some(actor.index())
                }
                _ => None,
            })
            .collect();
        assert_eq!(tinted, [2, 3, 4]);
        use ConditionLabel::{StatusCancel, StatusDown};
        assert!(labels(&scene.cues).eq([(TARGET, StatusDown), (ActorId(3), StatusCancel)]));
        assert_eq!(vitals(&battle), before);
        assert_eq!(battle.random.state(), expected.state());
        assert!(battle.projectiles.is_empty());
    }
    Ok(())
}

#[test]
fn recovery_captures_the_fallen_ally_and_charges_the_caster_only_once() -> Result<()> {
    let (mut battle, mut scene) = scene(1, Static);
    let ally = &mut battle.actors[1];
    ally.side = Party;
    ally.hp = 0;
    ally.availability = Dead;
    scene.volley.target = CASTER;
    let mut pulse = recovery(3, SceneTarget, Benefit::Resurrect { percent: 30 });
    pulse.duration = 2;
    pulse.benefits.push(stat(AttackUp, 5, None));
    let spell = scene.support([pulse]);
    spell.defeat_caster_at = Some(3);
    spell.validate()?;
    // Without a fallen ally this pulse must neither heal nor buff.
    let mut living = battle.clone();
    let mut missed = scene.volley.clone();
    missed.target = SECOND;
    tests::revive(&mut living, SECOND, 20, &mut scene.cues)?;
    for _ in 0..5 {
        missed.step(&mut living, scene.source, &mut scene.cues)?;
    }
    assert_eq!(living.actors[1].hp, 20);
    assert!(!living.actors[1].conditions.effective().contains(AttackUp));
    scene.run(&mut battle, 3)?;
    assert_eq!(scene.volley.target, SECOND);
    assert!(battle.actors[0].available());
    // Petrification after release cannot waive the cost.
    battle.enter_petrified(CASTER, &mut scene.cues);
    scene.run(&mut battle, 1)?;
    assert_eq!(battle.actors[0].availability, Dead);
    assert_eq!(battle.actors[1].hp, 30);
    tests::revive(&mut battle, CASTER, 25, &mut scene.cues)?;
    scene.run(&mut battle, 1)?;
    assert!(battle.actors[0].available());
    assert_eq!(battle.actors[0].hp, 25);
    assert_eq!(battle.actors[1].hp, 60);
    Ok(())
}

fn sacrifice(spell: &mut PreparedSpell, at: u16) {
    spell.defeat_caster_at = Some(at);
    let mut pulse = recovery(at, OtherAllies, Benefit::CureAll);
    pulse
        .benefits
        .push(Recovery(Benefit::ReviveByDistance(DistanceRecovery {
            percent: 50,
            distance_step: 36,
            threshold: 25,
            far_percent: 30,
        })));
    spell.recovery = vec![pulse];
}

#[test]
fn sacrifice_revives_allies_and_keeps_the_later_contact() -> Result<()> {
    let (_, mut scene) = scene(1, Static);
    let mut actors = [Party, Party, Party, Enemy].map(actor);
    actors[0].position = [0., 120., 0.];
    for (index, distance) in [(1, 935.), (2, 936.)] {
        actors[index].equipment.max_hp = 1000;
        actors[index].position = [distance, 0., 0.];
    }
    actors[1].hp = 100;
    actors[1].equipment.recovery.lucky = true;
    actors[2].hp = 0;
    actors[2].availability = Dead;
    let mut battle = roster(actors);
    battle.enter_petrified(SECOND, &mut Vec::new());
    let rng = battle.random.state();
    let tp = |battle: &Battle| battle.actors.iter().map(|a| a.tp).collect::<Vec<_>>();
    let before = tp(&battle);
    scene.volley.target = ActorId(3);
    let definition = scene.spell();
    definition.effects = [
        SpellEffectPlacement::CasterGround,
        SpellEffectPlacement::CasterCenter,
        SpellEffectPlacement::EnemyCenters,
    ]
    .into_iter()
    .map(|placement| SpellEffect {
        at: 2,
        appearance: EffectAppearance {
            resource: ResourceId(2),
            member: 3,
        },
        placement,
        deferred: false,
        captured_heading_offset: None,
    })
    .collect();
    sacrifice(definition, 3);
    scene.run(&mut battle, 6)?;
    assert_eq!(battle.actors[0].hp, 0);
    assert_eq!(battle.actors[0].availability, Dead);
    assert_eq!(battle.random.state(), rng);
    assert!(battle.actors[1].available());
    assert_eq!(battle.actors[1].hp, 350);
    assert_eq!(battle.actors[2].hp, 300);
    assert_eq!(battle.actors[2].availability, Active);
    assert_eq!(tp(&battle), before);
    assert_eq!(battle.projectiles.len(), 2);
    assert_cue!(scene.cues, Cue::Effect(effect)
        if effect.appearance.member == 3 && effect.origin == [0.; 3] && effect.follow.is_none());
    for actor in [CASTER, ActorId(3)] {
        let follow = Some(crate::EffectFollow::Center(actor));
        assert_cue!(scene.cues, Cue::Effect(effect) if effect.follow == follow);
    }
    assert_cue!(scene.cues, Cue::IncidentalDamage { actor: CASTER, .. });
    Ok(())
}

#[test]
fn sacrifice_preserves_the_lift_pose_until_landing() -> Result<()> {
    let mut battle = roster([Party, Party, Enemy].map(actor));
    let mut model = tests::model_definition(7, [(0, 1.), (3, 10.), (7, 10.), (80, 60.)]);
    model.idle_motions = [Some(0); 2];
    model.reactions.hurt = [Some(3); 2];
    model.reactions.defeated = Some(7);
    battle.set_models(tests::models(
        battle.actors(),
        [Some(Arc::new(model)), None, None],
    )?);
    let (_, mut scene) = scene(
        1,
        SpellPolicy::CasterPose {
            at: 2,
            pose: Some(crate::AttackPose {
                repeat: true,
                ..tests::attack_pose(7, 80, 0.5, 0)
            }),
            lift: Some(SpellLift {
                height: 2.,
                rise_until: 4,
                fall_at: 5,
            }),
        },
    );
    let definition = scene.support([]);
    sacrifice(definition, 4);
    battle.release_volley(
        scene.volley.definition,
        CASTER,
        CASTER,
        SpellSlot::Primary,
        None,
        &mut vec![],
    )?;
    for (age, height) in [0., 0., 0., 1., 2., 2., 1., 0., 0.].into_iter().enumerate() {
        let mut frame = battle.idle()?;
        let clock = frame.clock;
        battle.advance_models(&mut frame, clock, true)?;
        assert_eq!(frame.actors[0].position[1], height, "lift age {age}");
        if age >= 4 {
            assert_eq!(frame.actors[0].availability, Dead);
        }
        if age >= 2 {
            assert_eq!(
                frame.models[0].clip,
                if age < 8 { 80 } else { 7 },
                "pose age {age}"
            );
        }
    }
    Ok(())
}
#[test]
fn caster_above_offsets_follow_the_live_caster_with_the_retained_heading() -> Result<()> {
    let (mut battle, mut scene) = scene(400, Static);
    let shot = &mut scene.spell().projectiles[0];
    shot.launch = SpellLaunch::CasterAbove {
        center_height_scale: 2.,
        height_offset: 7.,
    };
    shot.origin_offset = [2., 3., 5.];
    battle.actors[0].heading = 90.;
    scene.run(&mut battle, 3)?;
    battle.actors[0].position = [10., 20., 30.];
    battle.actors[0].body.center_offset[1] = 4.;
    battle.actors[0].heading = 0.;
    scene.run(&mut battle, 1)?;
    let shot = battle.projectiles.values().next().unwrap();
    tests::assert_vector_close(shot.frame.position, [15., 38., 28.], 0.0001);
    Ok(())
}

#[test]
fn consecutive_and_simultaneous_contacts_each_sound_one_tick_before_launch() -> Result<()> {
    let (mut battle, mut scene) = scene(400, Static);
    let definition = scene.spell();
    definition.contact_sound = Some((Sound::Named(7), 3));
    definition.projectiles[1].at = 4;
    definition
        .projectiles
        .push(definition.projectiles[1].clone());
    definition.validate()?;
    let expected = Cue::Sound {
        actor: CASTER,
        sound: Sound::Named(7),
        position: battle.actors[0].position,
        priority: 3,
    };
    let sounds = [0, 0, 1, 2, 0, 0].into_iter().enumerate();
    battle.check_steps(sounds, |battle, _age| {
        scene.cues.clear();
        scene.run(battle, 1)?;
        Ok(scene.cues.iter().filter(|cue| **cue == expected).count())
    })?;
    assert_eq!(battle.projectiles.len(), 3);
    Ok(())
}

#[test]
fn tracking_moves_the_anchor_and_existing_contacts_only_inside_its_window() -> Result<()> {
    let policy = SpellPolicy::TrackGround {
        start: 4,
        end: 6,
        speed: 1.25,
    };
    let (mut battle, mut scene) = scene(400, policy);
    battle.actors[2].position = [100., 900., 0.];
    for (ticks, effect, anchor) in [(5, 0., 1.25), (1, 1.25, 2.5)] {
        scene.run(&mut battle, ticks)?;
        assert_eq!(scene.volley.effect_origin, Some([effect, 0., 0.]));
        assert_eq!(scene.volley.origin, Some([anchor, 0., 0.]));
    }
    scene.run(&mut battle, 1)?;
    let volley = &scene.volley;
    assert_eq!(volley.origin, Some([2.5, 0., 0.]));
    assert_eq!(battle.projectiles.len(), 2);
    for shot in battle.projectiles.values() {
        assert_eq!(shot.frame.position, [2.5, 0., 0.]);
    }
    let mut frame = battle.frame(vec![], None);
    frame
        .spell_origins
        .push((scene.source, volley.effect_origin.unwrap()));
    assert_eq!(
        crate::EffectFollow::Spell(scene.source).position(&frame),
        volley.origin
    );
    Ok(())
}

#[test]
fn sampled_emitters_follow_the_spell_clock_and_initialize_once() -> Result<()> {
    let (mut battle, mut scene) = scene(400, Static);
    let appearance = EffectAppearance {
        resource: ResourceId(8),
        member: 3,
    };
    scene.spell().effect_paths = vec![SpellEffectPath {
        at: 2,
        appearance,
        positions: vec![[0.; 3], [10., 20., 30.], [15., 25., 35.]].into(),
    }];
    scene.spell().validate()?;
    scene.run(&mut battle, 4)?;
    let mut frame = battle.frame(vec![], None);
    let action = scene.source;
    frame.spell_effect_positions.extend(
        scene
            .volley
            .effect_positions
            .iter()
            .map(|&(i, p)| (action, i, p)),
    );
    let path = crate::EffectFollow::SpellPath { action, path: 0 };
    assert_eq!(path.position(&frame), Some([10., 20., 30.]));
    scene.run(&mut battle, 1)?;
    let births = scene.cues.iter().filter(
        |cue| matches!(cue, Cue::DeferredEffect(request) if request.appearance == appearance),
    );
    assert_eq!(births.count(), 1);
    Ok(())
}

#[test]
fn recovery_order_and_optional_cure_change_the_healing_cap() -> Result<()> {
    let heal = Recovery(tests::heal(75));
    let cleanse = Recovery(Benefit::Cleanse);
    for (benefits, hp, weak) in [
        (vec![heal], 50, true),
        (vec![heal, cleanse], 50, false),
        (vec![cleanse, heal], 100, false),
    ] {
        let mut battle = battle();
        battle.actors[0].hp = 25;
        battle.actors[0].conditions = afflicted(Weak);
        apply(&mut battle, CASTER, &benefits)?;
        assert_eq!(battle.actors[0].hp, hp);
        assert_eq!(battle.actors[0].conditions.effective().contains(Weak), weak);
    }
    Ok(())
}

#[test]
fn fairy_circle_heals_before_curing_and_shows_one_label_per_recipient() -> Result<()> {
    let (mut battle, mut scene) = scene(400, Static);
    battle.actors[0].hp = 25;
    battle.actors[0].conditions = afflicted(Weak);
    let ally = &mut battle.actors[1];
    ally.side = Party;
    ally.hp = 25;
    ally.equipment.recovery.boost = true;
    ally.conditions = afflicted(Condition::Petrified);
    ally.availability = Stone;
    let mut pulse = recovery(3, LivingAllies, heal(75));
    pulse.benefits.extend([
        Recovery(Benefit::Cleanse),
        stat(AttackUp, 10, Some(1800)),
        stat(DefenseUp, 15, Some(1800)),
        stat(MagicAttackUp, 10, Some(1800)),
    ]);
    pulse.flash = Some([40, 112, 40]);
    scene.spell().recovery = vec![pulse];
    scene.run(&mut battle, 4)?;
    assert_eq!(battle.actors[0].hp, 50);
    assert!(!battle.actors[0].conditions.effective().contains(Weak));
    assert_eq!(battle.actors[1].hp, 100);
    assert!(battle.actors[1].available());
    assert!(!battle.actors[1].is_petrified());
    for target in [CASTER, SECOND] {
        let actor = &battle.actors[target.index()];
        for (stat, amounts) in [
            (AttackUp, [10, 12]),
            (DefenseUp, [15, 18]),
            (MagicAttackUp, [10, 12]),
        ] {
            assert_eq!(actor.conditions.magnitude(stat), amounts[target.index()]);
        }
        let applied = labels(&scene.cues).filter(|(who, _)| *who == target);
        assert!(applied.eq([(target, ConditionLabel::Applied)]));
        let flashes = scene.cues.iter().filter_map(|cue| match cue {
            Cue::DeferredFlash { actor, color, .. } if *actor == target => Some(*color),
            _ => None,
        });
        assert!(flashes.eq([[40, 112, 40]]));
    }
    Ok(())
}

fn opponent_spell(
    targets: RecoveryTargets,
    benefit: impl Into<SpellBenefit>,
) -> Result<(Battle, Scene)> {
    let (battle, mut scene) = scene(400, Static);
    let definition = scene.support([recovery(0, targets, benefit)]);
    definition.origin = SpellOrigin::Caster;
    definition.transition_ticks = 0;
    definition.validate()?;
    assert!(!definition.provides_support());
    Ok((battle, scene))
}

#[test]
fn scan_spell_reveals_only_its_opponent_without_consuming_an_item() -> Result<()> {
    let (mut battle, mut scene) =
        opponent_spell(OpponentTarget, SpellBenefit::Scan { location: true })?;
    scene.run(&mut battle, 1)?;
    assert!(battle.enemy_scanned(TARGET).unwrap());
    assert!(!battle.enemy_scanned(SECOND).unwrap());
    assert!(battle.ledger.discovered_scans.contains(TARGET));
    assert!(battle.ledger.discovered_locations.contains(TARGET));
    assert_eq!(battle.item_cooldown(), 0);
    assert!(battle.ledger.items.iter().all(|count| *count == 0));
    assert_cue!(scene.cues, Cue::EnemyScanned { actor: TARGET });
    Ok(())
}

#[test]
fn timed_opponent_stop_uses_existing_actor_clocks_without_shortening_a_hold() -> Result<()> {
    let (mut battle, mut scene) = opponent_spell(LivingOpponents, Benefit::Stop { duration: 3 })?;
    battle.entry_remaining = 0;
    battle.actors[2].time_stop = 5;
    scene.run(&mut battle, 1)?;
    for (ticks, expected) in [(0, [0, 3, 5]), (3, [0, 0, 2])] {
        tests::step_idle(&mut battle, ticks)?;
        let remaining: Vec<_> = battle.actors.iter().map(|actor| actor.time_stop).collect();
        assert_eq!(remaining, expected, "after {ticks} updates");
    }
    Ok(())
}

#[test]
fn capturing_an_opponent_keeps_the_ally_for_later_scene_heals() -> Result<()> {
    let (mut battle, mut scene) = scene(401, CAPTURE);
    battle.actors[1].position = [1., 0., 0.];
    battle.actors[2].side = Party;
    battle.actors[2].hp = 10;
    let spell = scene.spell();
    spell.recovery = vec![recovery(5, SceneTarget, heal(15))];
    spell.validate()?;
    scene.run(&mut battle, 6)?;
    assert_eq!(battle.actors[2].hp, 25);
    assert_eq!(battle.projectiles.len(), 2);
    for shot in battle.projectiles.values() {
        assert_eq!(shot.frame.target, SECOND);
    }
    Ok(())
}

#[test]
fn capture_keeps_roster_order_and_cone_aim_keeps_its_vertical_limit() -> Result<()> {
    let (mut battle, mut capture) = scene(401, CAPTURE);
    battle.actors[0].heading = 0.;
    battle.actors[1].position = [3., 1000., 4.];
    battle.actor_start_centers[1] = battle.actors[1].position;
    for shot in &mut capture.spell().projectiles {
        shot.launch = CONE;
    }
    battle.actors[1].hp = 0;
    battle.actors[2].position = [1., 0., 0.];
    capture.run(&mut battle, 4)?;
    battle.actors[1].position = [1000.; 3];
    capture.run(&mut battle, 2)?;
    assert_eq!(capture.volley.recipient, Some(SECOND));
    assert_eq!(battle.projectiles.len(), 2);
    for shot in battle.projectiles.values() {
        assert_eq!(shot.frame.target, SECOND);
        assert_eq!(shot.frame.velocity, [0.6, 0.35, 0.8]);
    }
    assert_eq!(
        cone_direction([0.; 3], [100., 10., 0.], 0., 0.5, 0.35),
        [0., 0., 1.]
    );

    let (mut battle, mut cone) = scene(403, Static);
    battle.actors[0].heading = 0.;
    cone.volley.projectile_target = [0., 1000., 100.];
    cone.spell().projectiles[0].launch = CONE;
    cone.run(&mut battle, 4)?;
    assert_cue!(battle.pending_cues, Cue::ProjectileStarted { velocity, .. }
    if *velocity == [0., 0.35, 1.]);
    let shot = battle.projectiles.values_mut().next().unwrap();
    shot.step()?;
    assert_eq!(shot.frame.position, [0., 0.35, 1.]);
    Ok(())
}

#[test]
fn missed_capture_skips_opponent_benefits_but_still_heals_the_caster() -> Result<()> {
    let (mut battle, mut capture) = scene(402, CAPTURE);
    battle.actors[1].position = [10., 0., 0.];
    battle.actors[2].position = [11., 0., 0.];
    capture.spell().recovery = vec![
        recovery(4, OpponentTarget, Benefit::Stop { duration: 30 }),
        recovery(4, Caster, heal(10)),
    ];
    capture.run(&mut battle, 6)?;
    assert!(capture.volley.recipient.is_none() && battle.projectiles.is_empty());
    assert_eq!(battle.actors[2].time_stop, 0);
    assert_eq!(battle.actors[0].hp, 60);
    Ok(())
}

#[test]
fn opposing_areas_share_a_center_but_filter_each_side_independently() -> Result<()> {
    let foes = OpponentArea {
        radius: 10.,
        inclusive: true,
    };
    let (mut battle, mut scene) = support([
        recovery(3, AREA, stat(ShortChant, 20, Some(60))),
        recovery(3, foes, stat(LongChant, 20, Some(60))),
        recovery(4, AREA, Benefit::CureAll),
    ])?;
    battle.actors[1].position = [10., 0., 0.];
    battle.actors[2].position = [11., 0., 0.];
    scene.run(&mut battle, 4)?;
    for (actor, (short, long)) in battle.actors.iter().zip([(20, 0), (0, -20), (0, 0)]) {
        assert_eq!(actor.conditions.magnitude(ShortChant), short);
        assert_eq!(actor.conditions.magnitude(LongChant), long);
        assert_eq!(actor.time_stop, 0);
    }
    // An area cure_all strips a blessing even when the ally has no ailments.
    scene.run(&mut battle, 1)?;
    assert!(!battle.actors[0].conditions.base().contains(ShortChant));
    assert_eq!(battle.actors[1].conditions.magnitude(LongChant), -20);
    Ok(())
}

#[test]
fn restore_heals_and_revives_without_granting_auto_revival() -> Result<()> {
    let mut battle = battle();
    let restore = Recovery(Benefit::Restore { percent: 50 });
    battle.actors[0].hp = 10;
    battle.actors[1].hp = 0;
    battle.actors[1].availability = Dead;
    for index in [0, 1] {
        assert!(restore.accepts(&battle.actors[index]));
        let heal = Recovery(Benefit::Hp {
            percent: 10,
            lucky: false,
        });
        apply(&mut battle, ActorId(index as u8), &[heal, restore])?;
        let active = battle.actors[index].conditions.effective();
        assert!(!active.contains(Condition::Revive));
    }
    assert_eq!([battle.actors[0].hp, battle.actors[1].hp], [70, 50]);
    Ok(())
}

#[test]
fn recovery_pulses_follow_allies_entering_and_leaving_the_retained_area() -> Result<()> {
    let area = Area {
        radius: 10.,
        inclusive: false,
    };
    let (mut battle, mut scene) = support([3, 5].map(|at| recovery(at, area, heal(15))))?;
    battle.actors[0].hp = 10;
    battle.actors[1].side = Party;
    battle.actors[1].hp = 10;
    for (ticks, locations, expected) in [(4, [0., 20.], [25, 10]), (2, [20., 0.], [25, 25])] {
        for (actor, x) in battle.actors.iter_mut().zip(locations) {
            actor.position = [x, 0., 0.];
        }
        scene.run(&mut battle, ticks)?;
        assert_eq!([battle.actors[0].hp, battle.actors[1].hp], expected);
    }
    assert_eq!(battle.actors[2].hp, 50);
    Ok(())
}

#[test]
fn cure_area_ignores_healthy_allies_and_cures_later_arrivals_until_it_ends() -> Result<()> {
    let mut pulse = recovery(3, AREA, Benefit::Cure { magical: false });
    pulse.duration = 3;
    pulse.effect = Some((
        EffectAppearance {
            resource: ResourceId(0),
            member: 1,
        },
        Default::default(),
    ));
    let (mut battle, mut scene) = support([pulse])?;
    let ally = &mut battle.actors[1];
    ally.side = Party;
    ally.conditions = afflicted(Condition::Curse);
    ally.position = [20., 0., 0.];
    scene.run(&mut battle, 5)?;
    assert_cue!(not scene.cues, Cue::DeferredEffect(_));
    battle.actors[1].position = [10., 0., 0.];
    scene.run(&mut battle, 1)?;
    let cursed = |battle: &Battle| {
        battle.actors[1]
            .conditions
            .effective()
            .contains(Condition::Curse)
    };
    assert!(!cursed(&battle));
    let effects = scene
        .cues
        .iter()
        .filter(|cue| matches!(cue, Cue::DeferredEffect(effect) if effect.target == SECOND));
    assert_eq!(effects.count(), 1);
    battle.actors[1].conditions = afflicted(Condition::Curse);
    scene.run(&mut battle, 1)?;
    assert!(cursed(&battle));
    Ok(())
}

#[test]
fn distance_healing_uses_horizontal_steps_and_keeps_minimum_recovery() -> Result<()> {
    let mut battle = battle();
    battle.actors[0].position = [100., 800., 30.];
    battle.actors[1].side = Party;
    for (percent, offset, recovered) in [
        (25, [199., 800., 0.], 25),
        (25, [200., 0., 0.], 20),
        (25, [399., 0., 399.], 15),
        (25, [1000., 0., 0.], 1),
        (25, [2400., 0., 0.], 1),
        (45, [1000., 0., 0.], 20),
    ] {
        battle.actors[1].position =
            std::array::from_fn(|axis| battle.actors[0].position[axis] + offset[axis]);
        battle.actors[1].hp = 1;
        let benefit = Recovery(Benefit::HpByDistance {
            percent,
            distance_step: 200,
            penalty_per_step: 5,
            maximum_penalty: 25,
        });
        assert!(benefit.valid());
        apply(&mut battle, SECOND, &[benefit])?;
        assert_eq!(battle.actors[1].hp, 1 + recovered);
    }
    Ok(())
}

#[test]
fn enchantment_uses_caster_prolong_before_recipient_duration_bonus() -> Result<()> {
    use crate::conditions::Traits;
    let mut battle = battle();
    let seal = SpellBenefit::Enchant {
        element: crate::Element::Ice,
        duration: resonance_content::battle_conditions::Duration {
            ticks: 400,
            prolonged: 900,
        },
    };
    for (prolong, expected) in [(false, 500), (true, 1125)] {
        battle.actors[0].equipment.contact.prolong = prolong;
        let recipient = &mut battle.actors[1];
        recipient.equipment.contact.prolong = !prolong;
        recipient.conditions = Conditions::default().with_traits(Traits {
            extended_duration: true,
            ..Default::default()
        });
        apply(&mut battle, SECOND, &[seal])?;
        let recipient = &battle.actors[1];
        assert_eq!(recipient.elements.enchantment, Some(crate::Element::Ice));
        assert_eq!(
            recipient.conditions.remaining(Condition::Quartz),
            Some(expected)
        );
    }
    Ok(())
}

#[test]
fn revive_uses_the_selected_allys_state_at_impact() -> Result<()> {
    for fallen in [false, true] {
        let (mut battle, mut scene) = scene(402, Static);
        battle.actors[2].side = Party;
        battle.actors[2].equipment.recovery.lucky = true;
        let revive = Benefit::Revive { fallen_hp: 75 };
        scene.support([recovery(2, SceneTarget, revive)]).origin =
            SpellOrigin::SceneTarget { minimum_height: 0. };
        scene.run(&mut battle, 1)?;
        if fallen {
            battle.actors[2].hp = 0;
            battle.enter_death(TARGET, &mut scene.cues);
        }
        let random = battle.random.state();
        scene.run(&mut battle, 2)?;
        let recipient = &battle.actors[2];
        assert!(recipient.available());
        assert_eq!(recipient.hp, if fallen { 75 } else { 50 });
        assert_eq!(
            recipient.conditions.effective().contains(Condition::Revive),
            !fallen
        );
        assert_eq!(battle.random.state(), random);
    }
    Ok(())
}

#[test]
fn zero_hp_revival_uses_prepared_pose_and_allows_followup_healing() -> Result<()> {
    let mut battle = battle();
    let target = SECOND;
    battle.actors[1].side = Party;
    battle.actors[1].hp = 0;
    battle.enter_death(target, &mut Vec::new());
    let ticks = 12;
    battle.prepared.actor_setup[1].revival = Some((tests::attack_pose(0, 9, 0.5, 4), ticks));
    let revive = Recovery(Benefit::Resurrect { percent: 0 });
    assert!(revive.accepts(&battle.actors[1]));
    let mut cues = apply(&mut battle, target, &[revive])?;
    assert!(battle.actors[1].available());
    assert_eq!(battle.actors[1].hp, 0);
    assert_cue!(not cues, Cue::Recovered { .. });
    let heal = Recovery(heal(15));
    assert!(heal.accepts(&battle.actors[1]));
    SpellBenefit::apply_all(&[heal], &mut battle, CASTER, target, &mut cues)?;
    assert_eq!(battle.actors[1].hp, 15);
    tests::step_idle(&mut battle, ticks - 1)?;
    assert_eq!(battle.activity(target), crate::Activity::Recovering);
    battle.idle()?;
    assert_eq!(battle.activity(target), crate::Activity::Idle);
    Ok(())
}
