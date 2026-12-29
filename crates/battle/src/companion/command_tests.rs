use super::*;

pub(super) fn assist_input(
    battle: &Battle,
    actor: ActorId,
    action: crate::ActionKey,
) -> Result<crate::ControlInput> {
    let leader = ActorId(0);
    let technique = battle
        .learned_technique(actor, action)
        .context("missing assist technique")?;
    let mut input = crate::ControlInput::neutral(leader);
    input.assigned_assist = Some((actor, technique.catalogue));
    Ok(input)
}

fn terminal_checkpoint(retry: bool, recovery: u16) -> Result<(Battle, crate::ActionId)> {
    let mut prepared = prepared_combo_arte(true)?;
    let attack =
        crate::tests::attack_mut(Arc::make_mut(&mut prepared.resources.actions.entries[0]));
    *attack = crate::PreparedAttack::new(2);
    attack.chain_at = Some(if retry { 1 } else { 2 });
    attack.chain_retry_at = retry.then_some(2);
    attack.combo_input_until = Some(0);
    attack.recovery = recovery;
    prepared.actors[2].equipment.max_tp = 100;
    prepared.actors[2].equipment.normal_combo_limit = 1;
    prepared.actors[2].tp = 20;
    for (index, actor) in prepared.actors.iter_mut().enumerate() {
        actor.control = if index == 2 {
            Control::Auto
        } else {
            Control::Manual
        };
    }
    let mut battle = prepared.finish()?;
    let owner = ActorId(2);
    battle.start_admitted_action(
        crate::ActionRequest {
            actor: owner,
            target: ActorId(3),
            action: crate::ActionKey(0),
        },
        &mut Vec::new(),
    )?;
    let id = battle.sequences().next().unwrap().0.to_owned();
    battle.runtime[2].combo.normal_links = 0;
    battle.confirm_actor_contact(owner);
    Ok((battle, id))
}

#[test]
fn autonomous_first_checkpoint_can_follow_admission_in_the_same_update() -> Result<()> {
    for percent in [0, 100] {
        let (mut battle, id) = terminal_checkpoint(true, 0)?;
        let action = battle.prepared.actor_setup[2].techniques[0].action;
        battle.actors[2].movement.turning_disabled = true;
        battle.actors[2].haste = crate::ActionRate::new(percent, 1);
        battle.refresh_strategy(&rows(&battle, [1, 1, 6]))?;
        if percent == 0 {
            battle.step(crate::BattleInput::default())?;
            assert_eq!(battle.action_age(id), Some(1));
        }
        battle.step(crate::BattleInput::default())?;
        let (_, active) = battle.runtime[2].task().action().unwrap();
        assert_eq!(active.action, action);
    }
    Ok(())
}

#[test]
fn autonomous_end_checkpoints_remain_eligible_before_recovery() -> Result<()> {
    for retry in [false, true] {
        for recovery in [0, 3] {
            let (mut battle, id) = terminal_checkpoint(retry, recovery)?;
            let owner = ActorId(2);
            let action = battle.prepared.actor_setup[2].techniques[0].action;
            for _ in 0..30 {
                if battle.action_age(id) == Some(2) {
                    break;
                }
                battle.step(crate::BattleInput::default())?;
            }
            assert_eq!(battle.action_age(id), Some(2));
            assert_eq!(battle.activity(owner), crate::Activity::Action);
            battle.refresh_strategy(&rows(&battle, [1, 1, 6]))?;
            let tp = battle.actors[2].tp;
            let frame = battle.step(crate::BattleInput::default())?;
            assert!(
                frame.cues.iter().any(|cue| matches!(cue,
                    crate::Cue::Started { actor, action: handle, .. }
                        if *actor == owner && battle.action_definition(*handle) == Some(action)
                )),
                "retry {retry}, recovery {recovery}: first visit at the end must remain eligible"
            );
            assert!(battle.sequence(&id).is_none());
            assert_eq!(battle.actors[2].tp, tp);
            battle.step(crate::BattleInput::default())?;
            assert_eq!(battle.actors[2].tp, tp - 5);
        }
    }
    Ok(())
}

#[test]
fn recovery_completion_does_not_repeat_autonomous_checkpoints_but_accepts_commands() -> Result<()> {
    for retry in [false, true] {
        for recovery in [0, 3] {
            for explicit in [false, true] {
                let (mut battle, id) = terminal_checkpoint(retry, recovery)?;
                let owner = ActorId(2);
                let action = battle.prepared.actor_setup[2].techniques[0].action;
                // Do Not Use rejects the checkpoint and the normal limit
                // prevents a normal continuation, leaving this action to recover.
                for _ in 0..30 {
                    battle.step(crate::BattleInput::default())?;
                    if battle.activity(owner) == crate::Activity::Recovering {
                        break;
                    }
                }
                assert_eq!(battle.activity(owner), crate::Activity::Recovering);
                assert_eq!(battle.sequence(&id).unwrap().age, 2);
                assert_eq!(
                    battle.action_recovery_remaining(id),
                    Some(u32::from(recovery))
                );
                let random = battle.random.state();
                let tp = battle.actors[2].tp;
                battle.refresh_strategy(&rows(&battle, [1, 1, 6]))?;
                if explicit {
                    assert!(battle.queue_technique_target(owner, action, ActorId(3))?);
                }
                let mut started = false;
                for _ in 0..10 {
                    let frame = battle.step(crate::BattleInput::default())?;
                    started |= frame.cues.iter().any(|cue| {
                        matches!(cue,
                        crate::Cue::Started { actor, .. } if *actor == owner)
                    });
                    if battle.sequence(&id).is_none() {
                        break;
                    }
                }
                assert!(battle.sequence(&id).is_none(), "recovery must complete");
                assert_eq!(
                    started, explicit,
                    "retry {retry}, recovery {recovery}: only an explicit command may chain again"
                );
                assert_eq!(battle.actors[2].tp, tp);
                assert_eq!(battle.random.state(), random, "no autonomous resampling");
                assert_eq!(battle.pending_technique(owner), None);
                if explicit {
                    battle.step(crate::BattleInput::default())?;
                    assert_eq!(battle.actors[2].tp, tp - 5);
                }
            }
        }
    }
    Ok(())
}

fn active_companion_combo() -> Result<(Battle, crate::ActionId, Box<crate::action::Sequence>)> {
    let mut prepared = prepared_combo_arte(true)?;
    let attack =
        crate::tests::attack_mut(Arc::make_mut(&mut prepared.resources.actions.entries[0]));
    attack.chain_at = Some(2);
    attack.chain_retry_at = Some(6);
    let mut battle = prepared.finish()?;
    let mut cues = Vec::new();
    battle.start_admitted_action(
        crate::ActionRequest {
            actor: ActorId(2),
            target: ActorId(3),
            action: crate::ActionKey(0),
        },
        &mut cues,
    )?;
    let id = cues
        .iter()
        .find_map(|cue| match cue {
            crate::Cue::Started { action, .. } => Some(*action),
            _ => None,
        })
        .unwrap();
    let mut sequence = battle.take_sequence(&id).unwrap();
    battle.update = sequence.started_at + 1;
    sequence.age = 3;
    battle.confirm_actor_contact(ActorId(2));
    Ok((battle, id, sequence))
}

#[test]
fn late_explicit_commands_chain_between_and_after_autonomous_checkpoints() -> Result<()> {
    for age in [3, 7] {
        let (mut battle, id, mut sequence) = active_companion_combo()?;
        let owner = ActorId(2);
        let action = battle.prepared.actor_setup[2].techniques[0].action;
        // Explicit commands remain usable with autonomous techniques disabled.
        battle.runtime[2]
            .control
            .as_mut()
            .unwrap()
            .disabled_techniques
            .insert(action);
        sequence.age = age;
        assert!(battle.queue_technique_target(owner, action, ActorId(3))?);
        let tp = battle.actors[2].tp;
        let random = battle.random.state();
        let mut cues = Vec::new();
        assert!(
            battle.chain_normal(id, &sequence, 0., &mut cues)?,
            "age {age}"
        );
        assert_eq!(battle.pending_technique(owner), None);
        assert_eq!(battle.actors[2].tp, tp);
        assert_eq!(
            battle.random.state(),
            random,
            "command must not sample autonomous choices"
        );
        assert!(cues.iter().any(|cue| matches!(cue,
            crate::Cue::Started { actor, action: next, .. }
                if *actor == owner && battle.sequence(next).is_some_and(|s| s.action == action)
        )));
        battle.step(crate::BattleInput::default())?;
        assert_eq!(battle.actors[2].tp, tp - 5);
    }
    Ok(())
}

#[test]
fn late_explicit_commands_preserve_combo_eligibility_checks() -> Result<()> {
    for restriction in [
        "early",
        "expired",
        "contact",
        "tp",
        "curse",
        "target",
        "chain-limit",
    ] {
        let (mut battle, id, mut sequence) = active_companion_combo()?;
        let owner = ActorId(2);
        let action = battle.prepared.actor_setup[2].techniques[0].action;
        assert!(battle.queue_technique_target(owner, action, ActorId(3))?);
        match restriction {
            "early" => sequence.age = 1,
            "expired" => sequence.age = sequence.combo.unwrap().ends_at + 1,
            "contact" => battle.runtime[2].combo.confirmed_contact = false,
            "tp" => battle.actors[2].tp = 0,
            "curse" => {
                battle.actors[2].conditions.apply_hit(
                    resonance_content::battle_action::HitCondition {
                        condition: resonance_content::battle_action::Condition::Curse,
                        chance: 100,
                        value: 0,
                    },
                );
            }
            "target" => {
                battle.actors[3].hp = 0;
                battle.actors[3].availability = crate::ActorAvailability::Dead;
            }
            "chain-limit" => {
                battle.prepared.actor_setup[2].arte_chain_limit = Some(1);
                battle.runtime[2].combo.normal_links = 1;
            }
            _ => unreachable!(),
        }
        let tp = battle.actors[2].tp;
        let random = battle.random.state();
        let mut cues = Vec::new();
        assert!(
            !battle.chain_normal(id, &sequence, 0., &mut cues)?,
            "{restriction}"
        );
        assert_eq!(battle.actors[2].tp, tp, "{restriction}: no payment");
        assert_eq!(
            battle.random.state(),
            random,
            "{restriction}: no autonomous draw"
        );
        assert!(cues.is_empty(), "{restriction}: no action started");
        assert_eq!(
            battle.pending_technique(owner),
            (restriction != "target").then_some(action)
        );
    }
    Ok(())
}

#[test]
fn queued_finisher_releases_the_companion_if_its_requirements_expire() -> Result<()> {
    let owner = ActorId(2);
    for (remaining, hp, eligible) in [(0, 49, false), (100, 50, false), (100, 49, true)] {
        let mut prepared = prepared_combo_arte(false)?;
        let technique = &mut prepared.resources.actor_setup[2].techniques[0];
        technique.capabilities.family = Some(crate::ArteFamily::Finisher);
        technique.capabilities.requires_overlimit = true;
        technique.capabilities.hp_below_percent = Some(50);
        let action = technique.action;
        let mut battle = prepared.finish()?;
        battle.actors[2].hp = 49;
        battle.actors[2].overlimit = crate::OverLimit::active(100)?;
        assert!(battle.queue_technique_target(owner, action, ActorId(3))?);

        battle.actors[2].hp = hp;
        battle.actors[2].overlimit = crate::OverLimit::active(remaining)?;
        assert_eq!(
            battle.request_queued_technique(owner, &mut Vec::new())?,
            eligible
        );
        assert_eq!(battle.pending_technique(owner), eligible.then_some(action));
    }
    Ok(())
}

#[test]
fn pending_command_blocks_autonomous_choice_when_unaffordable() -> Result<()> {
    let mut prepared = prepared_with_spell(crate::TechniqueCapabilities {
        spell: true,
        target: crate::TechniqueTarget::Enemy,
        ..Default::default()
    })?;
    Arc::make_mut(&mut prepared.resources.actions.entries[7]).tp_cost = 20;
    let mut battle = prepared.finish().unwrap();
    assert!(battle.queue_technique(ActorId(2), crate::ActionKey(7))?);
    battle.actors[2].tp = 0;
    battle.advance_ai(ActorId(2), &mut Vec::new())?;
    assert_eq!(
        battle.pending_technique(ActorId(2)),
        Some(crate::ActionKey(7))
    );
    assert_eq!(battle.activity(ActorId(2)), crate::Activity::Idle);
    assert!(battle.runtime[2].task().approach().is_none());
    Ok(())
}

#[test]
fn explicit_command_bypasses_autonomous_enable_setting() -> Result<()> {
    let prepared = prepared_with_spell(crate::TechniqueCapabilities {
        spell: true,
        target: crate::TechniqueTarget::Enemy,
        ..Default::default()
    })?;
    let mut battle = prepared.finish().unwrap();
    battle.runtime[2]
        .control
        .as_mut()
        .unwrap()
        .disabled_techniques
        .insert(crate::ActionKey(7));
    assert!(battle.queue_technique_target(ActorId(2), crate::ActionKey(7), ActorId(4))?);
    battle.actors[4].position = [-200., 0., 0.];

    battle.actors[2].movement.target_direction = [1., 0., 0.];
    assert!(battle.request_queued_technique(ActorId(2), &mut Vec::new())?);
    assert!(battle.runtime[2].task().approach().is_some());
    let mut started = false;
    for _ in 0..120 {
        let frame = battle.step(crate::BattleInput::default())?;
        if frame.cues.iter().any(|cue| {
            matches!(
                cue,
                crate::Cue::Started {
                    actor: ActorId(2),
                    ..
                }
            )
        }) {
            started = true;
            break;
        }
    }
    assert!(
        started,
        "explicitly queued disabled technique did not start"
    );
    let facing = crate::control::direction_from_heading(battle.actors[2].heading);
    assert!(crate::distance::dot(facing, [-1., 0., 0.]) > 0.999);
    Ok(())
}

fn approach_to_support(battle: &mut Battle, caster: ActorId, recipient: ActorId) -> Result<()> {
    battle.refresh_strategy(&rows(battle, [1, 8, 2]))?;
    battle.advance_companion_ai(caster, &mut Vec::new())?;
    assert_eq!(battle.activity(caster), crate::Activity::Approaching);
    assert_eq!(battle.runtime[caster.index()].support_target, recipient);
    Ok(())
}

#[test]
fn support_shortcuts_select_the_lowest_hp_percentage_when_casting_starts() -> Result<()> {
    use crate::conditions::Condition::AttackUp;

    let caster = ActorId(2);
    let action = crate::ActionKey(7);
    let buff = crate::SpellBenefit::Stat {
        condition: AttackUp,
        percent: 10,
        duration: Some(600),
    };
    let heal = crate::SpellBenefit::Hp(30);
    for (benefit, approach_control) in [
        (heal, None),
        (heal, Some(Control::Auto)),
        (buff, None),
        (buff, Some(Control::SemiAuto)),
    ] {
        let healing = matches!(benefit, crate::SpellBenefit::Hp(_));
        let mut prepared = prepared_with_spell(crate::TechniqueCapabilities {
            healing,
            ..spell_capabilities(true)
        })?;
        prepared.resources.actions.entries[7] =
            Arc::new(recovery_cast(benefit, crate::RecoveryTargets::Target, 0));
        prepared.actors[1].control_slot = crate::ControllerPort::Three;
        prepared.actors[2].control_slot = crate::ControllerPort::Two;
        prepared.actors[caster.index()].control = approach_control.unwrap_or(Control::Auto);
        prepared.actors[1].equipment.max_hp = 1000;
        prepared.actors[2].equipment.max_hp = 2000;
        // Both shortcuts would pick the leader if they chose on button press.
        prepared.actors[0].hp = 1;
        let mut battle = prepared.finish()?;
        let mut assigned = crate::ControlInput::neutral(caster);
        assigned.assigned_arte = Some(TechniqueId(66));
        if approach_control == Some(Control::SemiAuto) {
            battle.step(assigned.into())?;
            assert_eq!(battle.activity(caster), crate::Activity::Approaching);
            assert!(battle.command_admission_allowed());
            battle.set_control_mode(caster, Control::Auto)?;
        } else if approach_control == Some(Control::Auto) {
            approach_to_support(&mut battle, caster, ActorId(0))?;
        }
        battle.set_technique_enabled(caster, action, false)?;
        battle.runtime[caster.index()].idle_timer = 2;
        let input = if healing || approach_control.is_some() {
            assigned
        } else {
            assist_input(&battle, caster, action)?
        };
        battle.step(input.into())?;
        assert_eq!(battle.pending_technique(caster), Some(action));
        assert_eq!(battle.casting_remaining(caster), None);
        if approach_control.is_some() {
            assert_eq!(battle.activity(caster), crate::Activity::Approaching);
        }
        // The leader has the fewest hit points. For the buff all three tie at
        // 20% after rounding down, and actor 1 occupies the last formation slot.
        battle.actors[0].hp = 20;
        battle.actors[1].hp = 209;
        battle.actors[2].hp = if healing { 250 } else { 400 };
        crate::tests::step_idle(&mut battle, 120)?;
        if healing {
            assert_eq!(battle.actors[caster.index()].hp, 850);
        } else {
            assert!(battle.actors[1].conditions.effective().contains(AttackUp));
        }
    }
    Ok(())
}

#[test]
fn explicitly_targeted_support_spell_keeps_its_recipient() -> Result<()> {
    let owner = ActorId(2);
    let recipient = ActorId(1);
    let action = crate::ActionKey(7);
    for approaching in [false, true] {
        let mut prepared = prepared_with_spell(crate::TechniqueCapabilities {
            uses_weapon_reach: true,
            ..spell_capabilities(true)
        })?;
        prepared.actors[0].hp = 1;
        prepared.actors[3].position[0] = -200.;
        let mut battle = prepared.finish()?;
        if approaching {
            approach_to_support(&mut battle, owner, ActorId(0))?;
        }
        assert!(battle.queue_technique_target(owner, action, recipient)?);
        assert_eq!(battle.queue_pending_technique_chain(owner)?, Some(false));
        if approaching {
            // The caster must finish facing the surviving enemy and still heal the selected ally.
            let opponent = battle.target(owner).unwrap();
            battle.actors[opponent.index()].hp = 0;
            battle.enter_death(opponent, &mut Vec::new());
        }
        for _ in 0..60 {
            battle.step(crate::BattleInput::default())?;
            if battle.activity(owner) != crate::Activity::Approaching {
                break;
            }
            assert!(approaching);
        }
        let cast = battle
            .sequences()
            .find(|(_, sequence)| sequence.actor == owner);
        assert_eq!(
            cast.map(|(_, sequence)| (sequence.action, sequence.target)),
            Some((action, recipient))
        );
        if approaching {
            let facing =
                crate::control::direction_from_heading(battle.actors[owner.index()].heading);
            assert!(
                facing[0] > 0.,
                "the caster should face the enemy to its right"
            );
        }
    }
    Ok(())
}

#[test]
fn revival_assist_cancels_when_the_last_fallen_ally_recovers_before_casting() -> Result<()> {
    let caster = ActorId(2);
    let fallen = ActorId(1);
    let action = crate::ActionKey(7);
    let mut prepared = prepared_with_spell(crate::TechniqueCapabilities {
        revives: true,
        ..spell_capabilities(true)
    })?;
    prepared.resources.actions.entries[7] = Arc::new(recovery_cast(
        crate::SpellBenefit::Resurrect(30),
        crate::RecoveryTargets::Target,
        10,
    ));
    prepared.actors[fallen.index()].hp = 0;
    prepared.actors[fallen.index()].availability = crate::ActorAvailability::Dead;
    let mut idle = prepared.finish()?;
    let mut approaching = idle.clone();
    idle.runtime[caster.index()].idle_timer = 2;
    approach_to_support(&mut approaching, caster, fallen)?;
    for (mut battle, activity) in [
        (idle, crate::Activity::Idle),
        (approaching, crate::Activity::Approaching),
    ] {
        let tp = battle.actors[caster.index()].tp;
        let input = assist_input(&battle, caster, action)?;
        battle.step(input.into())?;
        assert_eq!(battle.pending_technique(caster), Some(action));
        assert_eq!(battle.activity(caster), activity);

        crate::tests::revive(&mut battle, fallen, 30, &mut Vec::new())?;
        let mut attacked = false;
        for _ in 0..120 {
            battle.step(crate::BattleInput::default())?;
            if battle
                .sequences()
                .any(|(_, sequence)| sequence.actor == caster && sequence.normal.is_some())
            {
                attacked = true;
                break;
            }
        }
        assert_eq!(battle.pending_technique(caster), None);
        assert_eq!(battle.actors[caster.index()].tp, tp);
        assert!(attacked, "caster stayed idle after cancelling the assist");
    }
    Ok(())
}

#[test]
fn queued_enemy_command_uses_the_edited_target_handler() -> Result<()> {
    let mut prepared = prepared_with_spell(spell_capabilities(false))?;
    prepared.resources.actor_setup[2]
        .companion
        .as_mut()
        .unwrap()
        .target_strategies[0] = crate::TargetPolicy::Farthest;
    let mut battle = prepared.finish()?;
    let owner = ActorId(2);
    let input = assist_input(&battle, owner, crate::ActionKey(7))?;
    let frame = battle.step(input.into())?;
    assert!(
        frame
            .cues
            .contains(&crate::Cue::TechniqueQueued { actor: owner })
    );
    assert_eq!(battle.target(owner), Some(ActorId(4)));
    Ok(())
}
