use super::*;
use crate::{
    Activity,
    tests::{check_steps, effect_frame, particle_definition},
};

fn fixture() -> Result<(Effects, BattleFrame)> {
    let birds = (ResourceId(77), Arc::new(particle_definition(19)));
    let head = crate::HeadAnchor {
        bone: 0,
        offset: [0., 100., 0.],
    };
    let effects = Effects::new(vec![], None, 7, Default::default())?
        .with_stun_particle(Some(birds))?
        .with_head_anchors(vec![head]);
    let mut frame = effect_frame();
    frame.actors.remove(0);
    let enemy = &mut frame.actors[0];
    enemy.position = [10., 0., 20.];
    enemy.body.collider = Some(crate::Collider::standing(20., 100.));
    enemy.effect_center = enemy.effect_origin();
    enemy.activity = Activity::Stunned;
    enemy.stun_remaining = 180;
    let model = crate::ModelFrame::fixture(ActorId(0), ResourceId(1), enemy.position, [0.; 3]);
    frame.models.push(model);
    Ok((effects, frame))
}

resonance_content::scenarios! {
    setup { let (mut effects, mut frame) = fixture()?; }

    stun_birds_follow_actor_and_controller_countdown_without_restarting {
        let mut id = None;
        let counts = [
            (180, 4),
            (135, 4),
            (90, 4),
            (89, 2),
            (45, 2),
            (44, 1),
            (1, 1),
        ];
        check_steps(&mut effects, counts, |effects, &remaining| {
            let actor = &mut frame.actors[0];
            actor.stun_remaining = remaining;
            actor.position[0] += 3.;
            let x = actor.position[0];
            frame.models[0].world[3][0] = x;
            let particle = &effects.draw(&mut frame, 1)?[0];
            assert_eq!(particle.member, 19);
            assert_eq!(particle.origin, [x, 100., 20.]);
            assert_eq!(particle.id, *id.get_or_insert(particle.id));
            Ok(particle.state.geometry_count)
        })?;
        effects.freeze(&frame, 1)?;
        frame.actors[0].activity = Activity::Idle;
        frame.actors[0].stun_remaining = 0;
        effects.draw(&mut frame, 0)?;
    }

    paralysis_does_not_spawn_stun_birds {
        frame.actors[0].activity = Activity::Hurt;
        frame.actors[0].stun_remaining = 0;
        frame.actors[0].conditions = crate::conditions::Conditions::new(crate::conditions::Layers {
            intrinsic: crate::conditions::Condition::Paralysis.into(),
            ..Default::default()
        });
        effects.draw(&mut frame, 0)?;
    }
}

#[test]
fn stun_birds_end_on_interruption_death_results_and_paused_event_clear() -> Result<()> {
    for case in 0..4 {
        let (mut effects, mut frame) = fixture()?;
        effects.draw(&mut frame, 1)?;
        match case {
            0 => frame.actors[0].activity = Activity::Hurt,
            1 => frame.actors[0].hp = 0,
            2 => frame.recognized_result = Some(crate::BattleResult::Victory),
            _ => frame.cues.push(Cue::ClearEffects),
        }
        effects.advance(&frame, true)?;
        assert!(effects.frames().is_empty());
        frame.cues.clear();
        effects.advance(&frame, true)?;
        assert!(
            effects.frames().is_empty(),
            "held event must not recreate birds"
        );
    }

    let (mut effects, mut frame) = fixture()?;
    frame.cues.push(Cue::Hit {
        source: crate::ContactSource::Melee {
            actor: ActorId(0),
            action: crate::ActionId(1),
        },
        owner: ActorId(0),
        actor: ActorId(0),
        position: [0.; 3],
        element: None,
        contact_sound: None,
        suppress_guard_sound: false,
        defender_voice: None,
        attacker_voice: None,
        overlimit: false,
        stunned: true,
        defeated: false,
        repeated: false,
        result: crate::damage::damage_result(1),
    });
    let mut previous = None;
    for _ in 0..2 {
        effects.advance(&frame, false)?;
        assert!(effects.frames().is_empty());
        assert_eq!(effects.particles.len(), 1);
        let (&id, particle) = effects.particles.first_key_value().unwrap();
        assert_eq!(particle.age, 0);
        assert_ne!(previous, Some(id));
        previous = Some(id);
    }
    frame.cues.clear();
    frame.actors[0].activity = Activity::Hurt;
    effects.advance(&frame, false)?;
    assert!(effects.particles.is_empty());
    Ok(())
}
