use super::*;
use crate::{
    SpellSlot::{Primary, Secondary},
    TechniqueId,
};

const SPELL: TechniqueId = TechniqueId(213);

fn prepared_fixture(mode: Control, enabled: bool) -> PreparedBattle {
    let mut prepared = shared_prepared(mode);

    let command = prepared.resources.technique_mut(0, ActionKey(8));
    command.capabilities = crate::TechniqueCapabilities {
        family: Some(crate::ArteFamily::Basic),
        spell: true,
        offensive: true,
        target: crate::TechniqueTarget::Enemy,
        ..Default::default()
    };
    command.catalogue = SPELL;
    prepared = prepared
        .trained(PLAYER, &[1, 213, 34, 4], &[(1, 49), (213, 49), (34, 49)])
        .unwrap();
    let cast = Arc::make_mut(&mut prepared.resources.actions.entries[8]);
    cast.tp_cost = 7;
    cast.execution = crate::ActionExecution::Casting(Arc::new(crate::CastingDefinition {
        release_voice: Some(crate::Sound::Cue(0)),
        ..crate::CastingDefinition::new(
            crate::TechniqueTarget::Enemy,
            Arc::new(crate::tests::volley()),
        )
    }));
    prepared.resources.actor_setup[0].spell_charge = None;
    prepared.resources.actor_setup[0].aerial_spells = enabled;
    prepared.resources.actor_setup[0].arte_chain_limit = Some(3);
    prepared
}

fn fixture(mode: Control, enabled: bool) -> Battle {
    prepared_fixture(mode, enabled).finish().unwrap()
}

fn aerial_normal(battle: &mut Battle) -> Result<ActionId> {
    battle.actors[0].position[1] = 200.;
    battle.actors[0].movement.vertical = 0.;
    battle.actors[0].movement.gravity = 0.;
    martial(battle, ActionKey(5))
}

fn pending_spell(mode: Control, enabled: bool) -> Result<(Battle, ActionId)> {
    let mut battle = fixture(mode, enabled);
    let parent = aerial_normal(&mut battle)?;
    queue_spell(&mut battle)?;
    Ok((battle, parent))
}

fn spell_input(pressed: bool) -> BattleInput {
    player_arte(pressed.then_some(SPELL), [0, 80])
}

fn queue_spell(battle: &mut Battle) -> Result<()> {
    battle.step(spell_input(true))?;

    until_age(battle, 15)
}

#[test]
fn secondary_release_keeps_aerial_parent_and_counts_without_learning() -> Result<()> {
    for (mode, pending) in [(Manual, false), (SemiAuto, true)] {
        let (mut battle, parent) = pending_spell(mode, true)?;
        let before_tp = battle.actors[0].tp;
        battle.runtime[0].free_arte_pending = pending;
        battle.actors[0].equipment.free_arte_chance = 100;

        battle.actors[0].attack_power = 70;
        if mode == SemiAuto {
            battle.actors[0].casting_state.power_percent = 150;
        }
        battle.actors[0].stored_spell = Some(ActionKey(8));
        let frame = battle.idle()?;
        assert_eq!(battle.technique_uses(PLAYER, SPELL), Some(50));
        assert_eq!(battle.actors[0].tp, before_tp - if pending { 0 } else { 7 });
        assert_eq!(battle.free_arte_pending(PLAYER), !pending);
        assert_eq!(battle.actors[0].attack_power, 100);
        assert_eq!(battle.actors[0].casting_state.power_percent, 100);
        assert_eq!(battle.actors[0].stored_spell, Some(ActionKey(8)));
        assert_eq!(actor_sequence(&battle).0, parent);

        assert_cue!(frame.cues, Cue::Released { parent: Some(owner), slot: Secondary, .. } if *owner == parent);
        assert_cue!(frame.cues, Cue::Voice { action: Some(owner), sound: crate::Sound::Cue(0), .. } if *owner == parent);
        assert_cue!(not frame.cues, Cue::Completed { action } if *action == parent);
        assert!(!battle.spell_active(PLAYER, Primary));
        assert!(battle.spell_active(PLAYER, Secondary));
    }
    Ok(())
}

#[test]
fn aerial_spell_checks_activation_at_the_link_before_payment() -> Result<()> {
    let actor = PLAYER;
    for (hp, active, released) in [(49, false, false), (50, true, false), (49, true, true)] {
        let mut battle = fixture(Manual, true);
        let spell = battle.prepared.actor_setup[0]
            .techniques
            .iter_mut()
            .find(|row| row.catalogue == SPELL)
            .unwrap();
        spell.capabilities.requires_overlimit = true;
        spell.capabilities.hp_below_percent = Some(50);
        aerial_normal(&mut battle)?;
        queue_spell(&mut battle)?;
        let tp = battle.actors[0].tp;
        battle.actors[0].hp = hp;
        if active {
            battle.actors[0].overlimit = crate::OverLimit::active(100)?;
        }
        battle.idle()?;
        assert_eq!(battle.spell_active(actor, Secondary), released);
        assert_eq!(battle.actors[0].tp, tp - if released { 7 } else { 0 });
        assert_eq!(
            battle.technique_uses(actor, SPELL),
            Some(if released { 50 } else { 49 })
        );
        assert_eq!(battle.actors[0].overlimit.is_active(), active && !released);
    }
    Ok(())
}

#[test]
fn touchdown_releases_a_buffered_or_fresh_spell_from_an_open_aerial_link() -> Result<()> {
    for buffered in [true, false] {
        let mut battle = fixture(Manual, true);
        let parent = aerial_normal(&mut battle)?;
        if buffered {
            queue_spell(&mut battle)?;
        } else {
            until_age(&mut battle, 15)?;
        }
        let tp = battle.actors[0].tp;
        battle.actors[0].position[1] = 1.;
        battle.actors[0].movement.vertical = -2.;
        let frame = battle.step(spell_input(!buffered))?;
        assert_eq!(frame.actors[0].activity, Activity::Recovering);
        assert_cue!(frame.cues, Cue::Released { parent: Some(owner), slot: Secondary, .. } if *owner == parent);
        assert_eq!(battle.actors[0].tp, tp - 7);
    }
    Ok(())
}

#[test]
fn secondary_busy_rejects_without_payment_while_primary_remains_independent() -> Result<()> {
    for slot in [Primary, Secondary] {
        let (mut battle, parent) = pending_spell(Manual, true)?;
        battle.release_volley(
            Arc::new(crate::tests::volley()),
            PLAYER,
            ActorId(1),
            slot,
            Some(parent),
            &mut vec![],
        )?;
        let before_tp = battle.actors[0].tp;
        let frame = battle.idle()?;
        let released = slot == Primary;
        assert_eq!(
            battle.actors[0].tp,
            before_tp - if released { 7 } else { 0 }
        );
        assert_eq!(
            battle.technique_uses(PLAYER, SPELL),
            Some(if released { 50 } else { 49 })
        );
        assert_eq!(actor_sequence(&battle).0, parent);
        assert_eq!(
            frame.count_cues(|cue| matches!(
                cue,
                Cue::Released {
                    slot: Secondary,
                    ..
                }
            )),
            usize::from(slot == Primary)
        );
    }
    Ok(())
}

#[test]
fn quote_rejection_disabled_ex_and_holds_preserve_count_payment_and_dispatch() -> Result<()> {
    for (enabled, tp, hit_stop) in [(false, Some(40), 0), (true, Some(6), 0), (true, None, 3)] {
        let (mut battle, _) = pending_spell(Manual, enabled)?;
        let tp = tp.unwrap_or(battle.actors[0].tp);
        battle.actors[0].tp = tp;
        battle.actors[0].hit_stop = hit_stop;
        battle.idle()?;
        assert_eq!(battle.actors[0].tp, tp);
        assert_eq!(battle.technique_uses(PLAYER, SPELL), Some(49));
        assert!(!battle.spell_active(PLAYER, Secondary));
    }
    Ok(())
}

#[test]
fn preparation_and_secondary_release_require_eligible_spells_and_casters() -> Result<()> {
    for (spell, offensive) in [(false, true), (true, false)] {
        let mut prepared = prepared_fixture(Manual, true);
        let command = prepared.resources.technique_mut(0, ActionKey(8));
        command.capabilities.spell = spell;
        command.capabilities.offensive = offensive;
        assert!(prepared.finish().is_err());
    }
    for (mode, height, offensive) in [
        (Manual, 0.1, true),
        (Auto, 200., true),
        (Manual, 200., false),
    ] {
        let mut battle = fixture(mode, true);
        let command = battle.prepared.technique_mut(0, ActionKey(8));
        command.capabilities.offensive = offensive;
        battle.actors[0].casting_state.power_percent = 150;
        let tp = battle.actors[0].tp;
        let mut cues = vec![];
        battle.try_aerial_spell_selection(PLAYER, ActionKey(8), height, None, &mut cues)?;
        assert_eq!(battle.actors[0].tp, tp);
        assert_eq!(battle.actors[0].casting_state.power_percent, 150);
        assert_eq!(battle.technique_uses(PLAYER, SPELL), Some(49));
        assert!(cues.is_empty());
    }
    Ok(())
}

#[test]
fn menu_holds_release_and_interrupting_the_parent_preserves_its_resident() -> Result<()> {
    let (mut battle, parent) = pending_spell(Manual, true)?;
    let before_tp = battle.actors[0].tp;
    let before_age = actor_sequence(&battle).1.age;
    battle.step_paused()?;
    assert_eq!(battle.actors[0].tp, before_tp);
    assert_eq!(battle.technique_uses(PLAYER, SPELL), Some(49));
    assert_eq!(actor_sequence(&battle).1.age, before_age);
    assert!(!battle.spell_active(PLAYER, Secondary));
    battle.idle()?;
    assert!(battle.spell_active(PLAYER, Secondary));
    battle.step_interrupt(parent)?;
    assert!(battle.sequence(&parent).is_none());
    assert!(battle.spell_active(PLAYER, Secondary));
    assert_eq!(battle.technique_uses(PLAYER, SPELL), Some(50));
    Ok(())
}

#[test]
fn landing_opens_its_own_spell_window_after_the_pose_blend() -> Result<()> {
    // Update zero crosses the floor. The landing pose can first start a cast on update six.
    for (mode, closed_input_ticks, finishes_airborne, input_at, expected) in [
        (Manual, None, false, -1, None),
        (Manual, None, false, 0, None),
        (Manual, None, false, 1, Some(6)),
        (Manual, None, false, 22, Some(22)),
        (Manual, None, false, 23, None),
        (Manual, Some(12), false, 10, Some(10)),
        (Manual, Some(12), false, 11, None),
        (Manual, Some(90), false, 1, None),
        (Manual, None, true, 0, None),
        (SemiAuto, None, true, 2, Some(6)),
    ] {
        let mut prepared = prepared_fixture(mode, false);
        let attack = prepared.attack_mut(5);
        attack.recovery = 10;
        if finishes_airborne {
            attack.end_at = 1;
        }
        attack.chain_at = closed_input_ticks.map(|_| 1);
        attack.combo_input_until = closed_input_ticks.map(|tail| attack.end_at - tail);
        prepared.resources.control_mut(0).motions = Some(missing_motions());
        let mut battle = prepared.finish()?;
        let mut model = crate::tests::model_definition(7, [(0, 60.), (99, 8.)]);
        model.idle_motions = [Some(0), None];
        battle.set_models(crate::tests::models(
            &battle.actors,
            vec![Some(Arc::new(model)), None, None],
        )?);
        let parent = aerial_normal(&mut battle)?;
        battle.step(spell_input(input_at == -1))?;
        assert_eq!(
            battle.action_recovery_remaining(parent).is_some(),
            finishes_airborne
        );
        battle.actors[0].position[1] = 1.;
        battle.actors[0].movement.vertical = -2.;
        let mut frame = battle.step(spell_input(input_at == 0))?;
        battle.advance_models(&mut frame, crate::BattleClock::Running, false)?;
        assert_eq!(frame.actors[0].activity, Activity::Recovering);
        assert_eq!(battle.action_definition(parent), Some(ActionKey(5)));
        let mut started = None;
        for update in 1..=34 {
            let mut frame = battle.step(spell_input(update == input_at))?;
            battle.advance_models(&mut frame, crate::BattleClock::Running, false)?;
            if frame.started_actions(PLAYER).next().is_some() {
                started = Some(update);
                break;
            }
        }
        assert_eq!(started, expected, "landing input {input_at}");
        if started.is_some() {
            assert!(matches!(battle.activity(PLAYER), Activity::Casting { .. }));
        } else {
            assert_eq!(battle.activity(PLAYER), Activity::Idle);
        }
        assert!(battle.sequence(&parent).is_none());
    }
    Ok(())
}

#[test]
fn auto_companion_gets_one_landing_combo_checkpoint() -> Result<()> {
    // Visit zero crosses the floor. The first grounded visit is the checkpoint.
    for contact_visit in [1, 2] {
        let mut battle = fixture(Auto, false);
        let owner = PLAYER;
        battle.actors[0].equipment.combo_traits.jump_combo = true;
        let parent = aerial_normal(&mut battle)?;
        battle.actors[0].position[1] = 1.;
        battle.actors[0].movement.vertical = -2.;
        let target = ActorId(1);
        for visit in 0..=contact_visit {
            if visit + 1 == contact_visit {
                battle.emit(
                    Arc::new(crate::tests::contact_projectile(false, false)),
                    parent,
                    owner,
                    target,
                    battle.actors[target.index()].position,
                )?;
            }
            let frame = battle.idle()?;
            assert_eq!(
                frame.hits_on(target).next().is_some(),
                visit == contact_visit
            );
            assert_eq!(
                battle.sequence(&parent).is_none(),
                contact_visit == 1 && visit == contact_visit
            );
        }
    }
    Ok(())
}
