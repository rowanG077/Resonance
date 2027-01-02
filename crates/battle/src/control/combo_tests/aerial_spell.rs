use super::*;
use crate::{
    SpellSlot::{Primary, Secondary},
    TechniqueId,
};

const SPELL: TechniqueId = TechniqueId(213);

fn prepared_fixture(mode: Control, enabled: bool) -> PreparedBattle {
    let mut prepared = shared_prepared(mode);

    let command = prepared.resources.technique_mut(0, ActionKey(8));
    command.capabilities = TechniqueCapabilities {
        family: Some(Basic),
        spell: true,
        offensive: true,
        target: Enemy,
        ..Default::default()
    };
    command.catalogue = SPELL;
    prepared = prepared
        .trained(PLAYER, &[1, 213, 34, 4], &[(1, 49), (213, 49), (34, 49)])
        .unwrap();
    let cast = prepared.action_mut(8);
    let mut spell = crate::tests::volley();
    spell.element = Some(crate::Element::Ice);
    spell.startup.push((
        0,
        crate::SpellStartup::DeferredEffect(crate::EffectAppearance::fixture(1, 32)),
    ));
    *cast = crate::ActionDefinition::casting(
        crate::CastingDefinition {
            release_voice: Some(crate::Sound::Cue(0)),
            ..crate::CastingDefinition::new(Enemy, Arc::new(spell))
        },
        7,
    );
    prepared.resources.actor_setup[0].spell_charge = None;
    prepared.resources.actor_setup[0].aerial_spells = enabled;
    prepared.resources.actor_setup[0].arte_chain_limit = Some(3);
    prepared
}

fn fixture(mode: Control, enabled: bool) -> Battle {
    prepared_fixture(mode, enabled).finish().unwrap()
}

fn aerial_normal(battle: &mut Battle) -> Result<ActionId> {
    battle.actors[0].set_vertical_motion(200., 0.);
    battle.actors[0].movement.gravity = 0.;
    battle.martial(ActionKey(5))
}

fn spell_input(pressed: bool) -> BattleInput {
    player_arte(pressed.then_some(SPELL), [0, 80])
}

fn touchdown(b: &mut Battle) {
    b.actors[0].set_vertical_motion(1., -2.);
}

fn at_link(mut battle: Battle, buffered: bool) -> Result<(Battle, ActionId)> {
    let parent = aerial_normal(&mut battle)?;
    if buffered {
        battle.step(spell_input(true))?;
    }
    battle.until_age(15)?;
    Ok((battle, parent))
}

fn gated_link() -> Result<Battle> {
    let mut battle = fixture(Manual, true);
    let spell = battle.rules_mut().technique_mut(0, ActionKey(8));
    spell.capabilities.requires_overlimit = true;
    spell.capabilities.hp_below_percent = Some(50);
    Ok(at_link(battle, true)?.0)
}

fn payment(b: &Battle) -> (u16, Option<u16>) {
    (b.actors[0].tp, b.technique_uses(PLAYER, SPELL))
}

scenarios! {
    secondary_release_keeps_aerial_parent_and_counts_without_learning(
        (b, parent) = at_link(fixture(mode, true), true)?;
        (mode, pending) in [(Manual, false), (SemiAuto, true)]
    ) {
        {
            b.runtime[0].free_arte_pending = pending;
            let player = &mut b.actors[0];
            let tp = player.tp;
            player.equipment.free_arte_chance = 100;
            player.attack_power = 70;
            if mode == SemiAuto {
                player.casting_state.power_percent = 150;
            }
            player.stored_spell = Some(ActionKey(8));
            let frame = b.idle()?;
            let player = &b.actors[0];
        } => [
            payment(b) => (tp - if pending { 0 } else { 7 }, Some(50)),
            b.free_arte_pending(PLAYER) => !pending, player.attack_power => 100,
            player.casting_state.power_percent => 100, player.stored_spell => Some(ActionKey(8)),
            b.swing().0 => *parent,
        ];
        {
            assert_cue!(frame.cues, Cue::Released { parent: Some(owner), slot: Secondary, .. }
                if *owner == *parent);
            assert_eq!(frame.actors[PLAYER].cast_element, None);
            assert_cue!(frame.cues, Cue::DeferredEffect(request)
                if request.element == Some(crate::Element::Ice));
            assert_cue!(frame.cues,
                Cue::Voice { action: Some(owner), sound: crate::Sound::Cue(0), .. }
                if *owner == *parent);
            assert_cue!(not frame.cues, Cue::Completed { action } if *action == *parent);
        } => [!b.spell_active(PLAYER, Primary), b.spell_active(PLAYER, Secondary)];
    }

    aerial_spell_checks_activation_at_the_link_before_payment(
        b = gated_link()?;
        (hp, active, released) in [(49, false, false), (50, true, false), (49, true, true)]
    ) {
        {
            let tp = b.actors[0].tp;
            b.actors[0].hp = hp;
            if active {
                b.actors[0].overlimit = crate::OverLimit::active(100)?;
            }
            b.idle()?;
        } => [
            b.spell_active(PLAYER, Secondary) => released,
            payment(b) => if released { (tp - 7, Some(50)) } else { (tp, Some(49)) },
            b.actors[0].overlimit.is_active() => active && !released,
        ];
    }

    touchdown_releases_a_buffered_or_fresh_spell_from_an_open_aerial_link(
        (b, parent) = at_link(fixture(Manual, true), buffered)?;
        buffered in [true, false]
    ) {
        {
            let tp = b.actors[0].tp;
            touchdown(b);
            let frame = b.step(spell_input(!buffered))?;
            assert_cue!(frame.cues, Cue::Released { parent: Some(owner), slot: Secondary, .. }
                if *owner == *parent);
        } => [frame.actors[0].activity => Activity::Recovering, b.actors[0].tp => tp - 7];
    }

    secondary_busy_rejects_without_payment_while_primary_remains_independent(
        (b, parent) = at_link(fixture(Manual, true), true)?;
        slot in [Primary, Secondary]
    ) {
        {
            let volley = Arc::new(crate::tests::volley());
            b.release_volley(volley, PLAYER, FIRST, slot, Some(*parent))?;
            let tp = b.actors[0].tp;
            let frame = b.idle()?;
            let secondary = |c: &Cue| matches!(c, Cue::Released { slot: Secondary, .. });
        } => [
            payment(b) => if slot == Primary { (tp - 7, Some(50)) } else { (tp, Some(49)) },
            b.swing().0 => *parent, frame.count_cues(secondary) => usize::from(slot == Primary),
        ];
    }

    quote_rejection_disabled_ex_and_holds_preserve_count_payment_and_dispatch(
        (b, _) = at_link(fixture(Manual, enabled), true)?;
        (enabled, tp, hit_stop) in [(false, Some(40), 0), (true, Some(6), 0), (true, None, 3)]
    ) {
        {
            let tp = tp.unwrap_or(b.actors[0].tp);
            b.actors[0].tp = tp;
            b.actors[0].hit_stop = hit_stop;
            b.idle()?;
        } => [payment(b) => (tp, Some(49)), !b.spell_active(PLAYER, Secondary)];
    }

    menu_holds_release_and_interrupting_the_parent_preserves_its_resident(
        (b, parent) = at_link(fixture(Manual, true), true)?
    ) {
        {
            let tp = b.actors[0].tp;
            let age = b.swing().1.age;
            b.play(Pause)?;
        } => [payment(b) => (tp, Some(49)), b.swing().1.age => age, !b.spell_active(PLAYER, Secondary)];
        { b.idle()?; } => [b.spell_active(PLAYER, Secondary)];
        { b.play(Interrupt(*parent))?; } => [
            b.runtime[PLAYER].sequence(*parent).is_none(), b.spell_active(PLAYER, Secondary),
            b.technique_uses(PLAYER, SPELL) => Some(50),
        ];
    }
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
        let command = battle.rules_mut().technique_mut(0, ActionKey(8));
        command.capabilities.offensive = offensive;
        battle.actors[0].casting_state.power_percent = 150;
        let tp = battle.actors[0].tp;
        battle.try_aerial_spell_selection(PLAYER, ActionKey(8), height, None)?;
        assert_eq!(battle.actors[0].tp, tp);
        assert_eq!(battle.actors[0].casting_state.power_percent, 150);
        assert_eq!(battle.technique_uses(PLAYER, SPELL), Some(49));
        assert!(battle.cues.is_empty());
    }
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
        battle.show_owner(model)?;
        let parent = aerial_normal(&mut battle)?;
        battle.step(spell_input(input_at == -1))?;
        assert_eq!(
            battle.action_recovery_remaining(parent).is_some(),
            finishes_airborne
        );
        touchdown(&mut battle);
        let frame = battle.model_step(spell_input(input_at == 0), false)?;
        assert_eq!(frame.actors[0].activity, Activity::Recovering);
        assert_eq!(battle.action_definition(parent), Some(ActionKey(5)));
        let mut started = None;
        for update in 1..=34 {
            let frame = battle.model_step(spell_input(update == input_at), false)?;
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
        assert!(battle.runtime[PLAYER].sequence(parent).is_none());
    }
    Ok(())
}

#[test]
fn auto_companion_gets_one_landing_combo_checkpoint() -> Result<()> {
    // Visit zero crosses the floor. The first grounded visit is the checkpoint.
    for contact_visit in [1, 2] {
        let mut battle = fixture(Auto, false);
        let owner = PLAYER;
        battle.actors[0].equip_ex([Ex::JumpCombo]);
        let parent = aerial_normal(&mut battle)?;
        touchdown(&mut battle);
        let target = FIRST;
        for visit in 0..=contact_visit {
            if visit + 1 == contact_visit {
                battle.emit(
                    Arc::new(crate::tests::contact_projectile(false, false)),
                    parent,
                    owner,
                    target,
                    battle.actors[target].position,
                )?;
            }
            let frame = battle.idle()?;
            assert_eq!(
                frame.hits_on(target).next().is_some(),
                visit == contact_visit
            );
            assert_eq!(
                battle.runtime[PLAYER].sequence(parent).is_none(),
                contact_visit == 1 && visit == contact_visit
            );
        }
    }
    Ok(())
}
