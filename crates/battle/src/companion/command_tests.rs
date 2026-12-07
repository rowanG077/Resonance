use super::*;

pub(super) fn assist_input(
    battle: &Battle,
    actor: ActorId,
    action: ActionKey,
) -> Result<crate::ControlInput> {
    let leader = LEADER;
    let technique = battle
        .learned_technique(actor, action)
        .context("missing assist technique")?;
    let mut input = crate::ControlInput::neutral(leader);
    input.assigned_assist = Some((actor, technique.catalogue));
    Ok(input)
}

fn disable(battle: &mut Battle, action: ActionKey) {
    let controller = battle.controller_mut(AI).unwrap();
    controller.disabled_techniques.insert(action);
}

fn terminal_checkpoint(retry: bool, recovery: u16) -> Result<(Battle, ActionId, ActionKey)> {
    let mut prepared = prepared_combo_arte(true)?;
    let attack = prepared.attack_mut(0);
    *attack = crate::PreparedAttack::new(2);
    attack.chain_at = Some(if retry { 1 } else { 2 });
    attack.chain_retry_at = retry.then_some(2);
    attack.combo_input_until = Some(0);
    attack.recovery = recovery;
    prepared.actors[2].equipment.max_tp = 100;
    prepared.actors[2].equipment.normal_combo_limit = 1;
    prepared.actors[2].tp = 20;
    for actor in &mut prepared.actors {
        actor.control = Control::Manual;
    }
    prepared.actors[2].control = Control::Auto;
    let mut battle = prepared.finish()?;
    let id = battle.start_companion_normal()?;
    assert_eq!(battle.sequences().next().unwrap().0, &id);
    battle.runtime[2].combo.normal_links = 0;
    battle.confirm_actor_contact(AI);
    let action = battle.prepared.actor_setup[AI].techniques[0].action;
    Ok((battle, id, action))
}

const CHECKPOINTS: [(bool, u16); 4] = [(false, 0), (false, 3), (true, 0), (true, 3)];

scenarios! {
    autonomous_first_checkpoint_can_follow_admission_in_the_same_update(
        @owned (mut b, id, action) = terminal_checkpoint(true, 0)?; percent in [0, 100]
    ) {
        {
            b.actors[AI].movement.turning_disabled = true;
            b.actors[AI].haste = crate::ActionRate::new(percent, 1);
            b.set_strategy([1, 1, 6])?;
            if percent == 0 {
                b.idle()?;
                assert_eq!(b.action_age(id), Some(1));
            }
            b.idle()?;
        } => [b.actor_sequence(AI).unwrap().1.action => action];
    }

    autonomous_end_checkpoints_remain_eligible_before_recovery(
        @owned (mut b, id, action) = terminal_checkpoint(retry, recovery)?;
        (retry, recovery) in CHECKPOINTS
    ) {
        { b.idle_until(30, |b, _| b.action_age(id) == Some(2))?; } =>
            [b.activity(AI) => Activity::Action];
        {
            b.set_strategy([1, 1, 6])?;
            let tp = b.actors[AI].tp;
            let frame = b.idle()?;
        } => [
            frame.started_actions(AI).any(|h| b.action_definition(h) == Some(action)),
            b.sequence(&id).is_none(), b.actors[AI].tp => tp,
        ];
        { b.idle()?; } => [b.actors[AI].tp => tp - 5];
    }

    recovery_completion_does_not_repeat_autonomous_checkpoints_but_accepts_commands(
        @owned (mut b, id, action) = terminal_checkpoint(retry, recovery)?;
        ((retry, recovery), explicit) in CHECKPOINTS.into_iter().flat_map(|x| [(x, false), (x, true)])
    ) {
        {
            // Do Not Use rejects the checkpoint and the normal limit prevents continuation.
            b.until_activity(AI, Activity::Recovering, 30)?;
        } => [
            b.sequence(&id).unwrap().age => 2,
            b.action_recovery_remaining(id) => Some(u32::from(recovery)),
        ];
        {
            let random = b.random.state();
            let tp = b.actors[AI].tp;
            b.set_strategy([1, 1, 6])?;
            if explicit {
                assert!(b.queue_technique_target(AI, action, OPPONENT)?);
            }
            let mut started = false;
            b.idle_until(10, |b, frame| {
                started |= frame.started_actions(AI).next().is_some();
                b.sequence(&id).is_none()
            })?;
        } => [
            started => explicit, b.actors[AI].tp => tp,
            b.random.state() => random, b.pending_technique(AI) => None,
        ];
        { if explicit { b.idle()?; } } => [b.actors[AI].tp => if explicit { tp - 5 } else { tp }];
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum ChainProbe {
    DisabledAt(u32),
    Early,
    Expired,
    NoContact,
    NoTp,
    Cursed,
    LostTarget,
    ChainLimit,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum CommandResult {
    Started,
    Queued,
    Cancelled,
}

#[track_caller]
fn expect_chain(probe: ChainProbe, expected: CommandResult) -> Result<()> {
    use ChainProbe::*;
    let mut prepared = prepared_combo_arte(true)?;
    configure_checkpoints(&mut prepared);
    let mut battle = prepared.finish()?;
    let id = battle.start_companion_normal()?;
    let mut sequence = battle.take_sequence(AI, id).unwrap();
    battle.update = sequence.started_at + 1;
    sequence.age = 3;
    battle.confirm_actor_contact(AI);
    let action = battle.prepared.actor_setup[2].techniques[0].action;
    // The autonomous policy is independent of an explicit player command.
    if let DisabledAt(age) = probe {
        disable(&mut battle, action);
        sequence.age = age;
    }
    assert!(battle.queue_technique_target(AI, action, OPPONENT)?);
    match probe {
        DisabledAt(_) => {}
        Early => sequence.age = 1,
        Expired => sequence.age = sequence.combo.unwrap().ends_at + 1,
        NoContact => battle.runtime[2].combo.confirmed_contact = false,
        NoTp => battle.actors[2].tp = 0,
        Cursed => {
            let curse = crate::damage::certain_condition(crate::conditions::Condition::Curse);
            battle.actors[2].conditions.apply_hit(curse);
        }
        LostTarget => {
            battle.actors[3].hp = 0;
            battle.actors[3].availability = ActorAvailability::Dead;
        }
        ChainLimit => {
            battle.prepared.actor_setup[2].arte_chain_limit = Some(1);
            battle.runtime[2].combo.normal_links = 1;
        }
    }
    let tp = battle.actors[2].tp;
    let random = battle.random.state();
    let mut cues = Vec::new();
    let linked = battle.chain_normal(id, &sequence, 0., &mut cues)?;
    observe!(format_args!("{probe:?}");
        linked => expected == CommandResult::Started;
        battle.actors[AI].tp => tp, "immediate payment";
        battle.random.state() => random, "autonomous draw";
        battle.pending_technique(AI) => (expected == CommandResult::Queued).then_some(action);
    );
    if linked {
        crate::tests::assert_cue!(cues, Cue::Started { actor: AI, action: next, .. }
            if battle.sequence(next).is_some_and(|s| s.action == action));
        battle.idle()?;
        assert_eq!(battle.actors[2].tp, tp - 5, "{probe:?}");
    } else {
        assert!(cues.is_empty(), "unexpected cues in {probe:?}");
    }
    Ok(())
}

#[test]
fn late_explicit_commands_chain_between_and_after_autonomous_checkpoints() -> Result<()> {
    for age in [3, 7] {
        expect_chain(ChainProbe::DisabledAt(age), CommandResult::Started)?;
    }
    Ok(())
}

#[test]
fn late_explicit_commands_preserve_combo_eligibility_checks() -> Result<()> {
    use ChainProbe::*;
    for probe in [Early, Expired, NoContact, NoTp, Cursed, ChainLimit] {
        expect_chain(probe, CommandResult::Queued)?;
    }
    expect_chain(LostTarget, CommandResult::Cancelled)
}

fn prepared_enemy_spell() -> Result<PreparedBattle> {
    prepared_with_spell(TechniqueCapabilities {
        spell: true,
        target: TechniqueTarget::Enemy,
        ..Default::default()
    })
}

scenarios! {
    queued_finisher_releases_the_companion_if_its_requirements_expire(
        @owned mut prepared = prepared_combo_arte(false)?;
        (remaining, hp, eligible) in [(0, 49, false), (100, 50, false), (100, 49, true)]
    ) {
        {
            let technique = &mut prepared.resources.actor_setup[AI].techniques[0];
            technique.capabilities.family = Some(crate::ArteFamily::Finisher);
            technique.capabilities.requires_overlimit = true;
            technique.capabilities.hp_below_percent = Some(50);
            let action = technique.action;
            let mut b = prepared.finish()?;
            b.actors[AI].hp = 49;
            b.actors[AI].overlimit = crate::OverLimit::active(100)?;
        } => [b.queue_technique_target(AI, action, OPPONENT)?];
        {
            b.actors[AI].hp = hp;
            b.actors[AI].overlimit = crate::OverLimit::active(remaining)?;
        } => [
            b.request_queued_technique(AI, &mut Vec::new())? => eligible,
            b.pending_technique(AI) => eligible.then_some(action),
        ];
    }

    pending_command_blocks_autonomous_choice_when_unaffordable(
        @owned mut prepared = prepared_enemy_spell()?
    ) {
        {
            prepared.action_mut(SPELL.0).tp_cost = 20;
            let mut b = prepared.finish()?;
        } => [b.queue_technique(AI, SPELL)?];
        {
            b.actors[AI].tp = 0;
            b.advance_ai(AI, &mut Vec::new())?;
        } => [
            b.pending_technique(AI) => Some(SPELL), b.activity(AI) => Activity::Idle,
            b.runtime[AI].task().approach().is_none(),
        ];
    }

    explicit_command_bypasses_autonomous_enable_setting(b = prepared_enemy_spell()?.finish()?) {
        { disable(b, SPELL); } => [b.queue_technique_target(AI, SPELL, ActorId(4))?];
        {
            b.actors[4].position = [-200., 0., 0.];
            b.actors[AI].movement.target_direction = [1., 0., 0.];
        } => [
            b.request_queued_technique(AI, &mut Vec::new())?,
            b.runtime[AI].task().approach().is_some(),
        ];
        {
            b.idle_until(120, |_, frame| frame.started_actions(AI).next().is_some())?;
            let facing = crate::control::direction_from_heading(b.actors[AI].heading);
        } => [crate::distance::dot(facing, [-1., 0., 0.]) > 0.999];
    }
}

impl Battle {
    fn approach_to_support(&mut self, recipient: ActorId) -> Result<()> {
        self.set_strategy([1, 8, 2])?;
        self.decide()?;
        assert_eq!(self.activity(AI), Activity::Approaching);
        assert_eq!(self.runtime[AI].support_target, recipient);
        Ok(())
    }
}

use crate::conditions::Condition::AttackUp;

const BUFF: RecoveryBenefit = RecoveryBenefit::Stat {
    condition: AttackUp,
    percent: 10,
    duration: Some(600),
};

scenarios! {
    support_shortcuts_select_the_lowest_hp_percentage_when_casting_starts(
        @owned mut p = prepared_with_spell(support(benefit != BUFF, Single))?;
        (benefit, approach) in [
            (heal(30), None), (heal(30), Some(Control::Auto)),
            (BUFF, None), (BUFF, Some(Control::SemiAuto)),
        ]
    ) {
        {
            let healing = matches!(benefit, RecoveryBenefit::Hp { .. });
            *p.action_mut(SPELL.0) = recovery_cast(benefit, Target, 0);
            p.actors[ALLY].control_slot = crate::ControllerPort::Three;
            p.actors[AI].control_slot = crate::ControllerPort::Two;
            p.actors[AI].control = approach.unwrap_or(Control::Auto);
            p.actors[ALLY].equipment.max_hp = 1000;
            p.actors[AI].equipment.max_hp = 2000;
            // Both shortcuts would pick the leader if they chose on button press.
            p.actors[LEADER].hp = 1;
            let mut b = p.finish()?;
            let mut assigned = crate::ControlInput::neutral(AI);
            assigned.assigned_arte = Some(TechniqueId(66));
            if approach == Some(Control::SemiAuto) {
                b.step(assigned.into())?;
                assert_eq!(b.activity(AI), Activity::Approaching);
                assert!(b.command_admission_allowed());
                b.set_control_mode(AI, Control::Auto)?;
            } else if approach == Some(Control::Auto) {
                b.approach_to_support(LEADER)?;
            }
            b.set_technique_enabled(AI, SPELL, false)?;
            b.runtime[AI].idle_timer = 2;
            let assist = !healing && approach.is_none();
            let input = if assist { assist_input(&b, AI, SPELL)? } else { assigned };
            b.step(input.into())?;
        } => [
            b.pending_technique(AI) => Some(SPELL), b.casting_remaining(AI) => None,
            approach.is_none() || b.activity(AI) == Activity::Approaching,
        ];
        {
            // The leader has the fewest HP. For a buff all three tie at 20%,
            // and actor 1 occupies the last formation slot.
            b.actors[LEADER].hp = 20;
            b.actors[ALLY].hp = 209;
            b.actors[AI].hp = if healing { 250 } else { 400 };
            b.play(Wait(120))?;
        } => [if healing {
            b.actors[AI].hp == 850
        } else {
            b.actors[ALLY].conditions.effective().contains(AttackUp)
        }];
    }
    explicitly_targeted_support_spell_keeps_its_recipient(
        @owned mut p = prepared_with_spell(TechniqueCapabilities {
            uses_weapon_reach: true, ..spell_capabilities(true)
        })?; approaching in [false, true]
    ) {
        {
            p.actors[LEADER].hp = 1;
            p.actors[OPPONENT].position[0] = -200.;
            let mut b = p.finish()?;
            if approaching { b.approach_to_support(LEADER)?; }
        } => [
            b.queue_technique_target(AI, SPELL, ALLY)?,
            b.queue_pending_technique_chain(AI)? => Some(false),
        ];
        {
            if approaching {
                // Face the surviving enemy and keep healing the chosen ally.
                let opponent = b.target(AI).unwrap();
                b.actors[opponent].hp = 0;
                b.enter_death(opponent, &mut Vec::new());
            }
            b.idle_until(60, |b, _| {
                let moving = b.activity(AI) == Activity::Approaching;
                assert!(!moving || approaching);
                !moving
            })?;
            let facing = crate::control::direction_from_heading(b.actors[AI].heading);
        } => [
            b.actor_sequence(AI).map(|(_, s)| (s.action, s.target)) => Some((SPELL, ALLY)),
            !approaching || facing[0] > 0.,
        ];
    }
    revival_assist_cancels_when_the_last_fallen_ally_recovers_before_casting(
        @owned mut p = revival(10, true, Target)?; activity in [Activity::Idle, Activity::Approaching]
    ) {
        {
            p.fallen(ALLY);
            let mut b = p.finish()?;
            if activity == Activity::Idle {
                b.runtime[AI].idle_timer = 2;
            } else {
                b.approach_to_support(ALLY)?;
            }
            let tp = b.actors[AI].tp;
            b.step(assist_input(&b, AI, SPELL)?.into())?;
        } => [b.pending_technique(AI) => Some(SPELL), b.activity(AI) => activity];
        {
            crate::tests::revive(&mut b, ALLY, 30, &mut Vec::new())?;
            b.idle_until(120, |b, _| b.actor_sequence(AI).is_some_and(|(_, s)| s.normal.is_some()))?;
        } => [b.pending_technique(AI) => None, b.actors[AI].tp => tp];
    }
    queued_enemy_command_uses_the_edited_target_handler(
        @owned mut p = prepared_with_spell(spell_capabilities(false))?
    ) {
        {
            p.resources.companion_mut(2).target_strategies[0] = crate::TargetPolicy::Farthest;
            let mut b = p.finish()?;
            let frame = b.step(assist_input(&b, AI, SPELL)?.into())?;
        } => [frame.cues.contains(&Cue::TechniqueQueued { actor: AI }), b.target(AI) => Some(ActorId(4))];
    }
}
