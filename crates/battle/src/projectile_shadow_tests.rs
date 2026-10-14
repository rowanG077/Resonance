use super::*;
use crate::{
    Battle, BattleFrame, Side,
    tests::{actor, attack, prepare_actors, scenario::Step::Tick},
};
use std::sync::Arc;

fn battle() -> Battle {
    let mut owner = actor(Side::Party);
    owner.control = crate::Control::Manual;
    owner.equipment.normal_combo_limit = 1;
    let mut target = actor(Side::Enemy);
    target.position[0] = 1000.;
    let mut prepared = prepare_actors(vec![owner, target], 1);
    let mut controls = prepared.controls(5., attack(200));
    for normal in &mut Arc::make_mut(&mut controls).normals {
        normal.reach = 100.;
    }
    prepared.resources.actor_setup[0].control = Some(controls);
    prepared.finish().unwrap()
}

fn launch(
    battle: &mut Battle,
    height: f32,
    [vx, vy]: [f32; 2],
    offset: f32,
    lifetime: Option<u32>,
) -> Result<ProjectileId> {
    let mut shot = ProjectileDefinition {
        offset: [offset, 0., 0.],
        lifetime,
        velocity: [vx, vy, 0.],
        ..Default::default()
    };
    shot.effects.shadow = Some(ProjectileShadow {
        color: [128, 32, 32, 128],
        additive: true,
        radius: 25.,
    });
    let origin = [0., height, 0.];
    battle.emit(Arc::new(shot), ActionId(0), ActorId(0), ActorId(1), origin)
}

#[track_caller]
fn observe(frame: &BattleFrame, id: ProjectileId) -> f32 {
    let shot = &frame.projectiles[0];
    let shadow = &frame.projectile_shadows[0];
    let [x, y, z] = shot.position;
    assert_eq!(shot.id, id);
    assert_eq!(shadow.projectile, id);
    assert_eq!((y, z), (10., 0.));
    assert_eq!(shadow.position, [x, 1.1, z]);
    x
}

#[test]
fn projectile_shadow_draw_birth_and_expiry_keep_current_simulation() -> Result<()> {
    for hit_stop in [0, 20] {
        let mut battle = battle();
        battle.actors[0].hit_stop = hit_stop;
        let id = launch(&mut battle, 10., [2., 0.], 3., Some(1))?;
        assert_eq!(observe(&battle.idle()?, id), 5.);
        let last = battle.idle()?;
        assert_eq!(last.projectile_shadows.len(), 1);
        assert_eq!(observe(&last, id), 7.);
        assert!(battle.projectiles[&id].retiring);
        assert_eq!(
            battle.snapshot().projectile_shadows,
            last.projectile_shadows
        );
        let removed = battle.idle()?;
        assert!(removed.projectiles.is_empty());
        assert!(removed.projectile_shadows.is_empty());
        assert!(battle.idle()?.projectile_shadows.is_empty());
    }
    Ok(())
}

#[test]
fn projectile_shadow_draw_pause_entry_hold_and_resume_sample_without_motion() -> Result<()> {
    for selecting in [false, true] {
        let mut battle = battle();
        let id = launch(&mut battle, 10., [2., 0.], 0., None)?;
        battle.idle()?;
        let current = battle.projectiles[&id].frame.position;
        let random = battle.random_state();
        for _ in 0..3 {
            let frame = if selecting {
                battle.target_selector = Some(ActorId(0));
                let mut control = crate::ControlInput::neutral(ActorId(0));
                control.target.held = true;
                battle.step(control.into())?
            } else {
                battle.step_paused()?
            };
            assert_eq!(observe(&frame, id), current[0]);
            assert_eq!(frame.projectiles[0].position, current);
            assert_eq!(battle.random_state(), random);
        }
        battle.target_selector = None;
        let x = current[0];
        battle.trace([(Tick, x + 2.), (Tick, x + 4.)], |_, frame| {
            observe(frame, id)
        })?;
    }
    Ok(())
}

#[test]
fn projectile_shadow_draw_ground_admission_uses_completed_record() -> Result<()> {
    for (height, velocity, visible) in [
        (3., -2., [true, false]),
        (2., -2., [true, false]),
        (-3., 2., [false, true]),
    ] {
        let mut battle = battle();
        launch(&mut battle, height, [0., velocity], 0., None)?;
        battle.trace(
            visible.map(|shown| (Tick, shown.then_some(1.1))),
            |_, frame| {
                frame
                    .projectile_shadows
                    .first()
                    .map(|shadow| shadow.position[1])
            },
        )?;
    }
    Ok(())
}

#[test]
fn projectiles_and_shadows_have_no_shared_object_capacity() -> Result<()> {
    let mut battle = battle();
    for _ in 0..500 {
        launch(&mut battle, 10., [0.; 2], 0., None)?;
    }
    let frame = battle.idle()?;
    assert_eq!(frame.projectiles.len(), 500);
    assert_eq!(frame.projectile_shadows.len(), 500);
    assert!(
        frame
            .projectiles
            .iter()
            .all(|projectile| projectile.shadow.is_some())
    );
    Ok(())
}
