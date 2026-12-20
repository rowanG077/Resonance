use crate::tests::prelude::*;
use crate::tests::{attack, technique};
use crate::*;

const BASIC: ActionKey = ActionKey(7);
const SECOND_BASIC: ActionKey = ActionKey(8);
const ADVANCED: ActionKey = ActionKey(9);
const ARCANE: ActionKey = ActionKey(10);
const SPELL: ActionKey = ActionKey(11);

fn prepared_fixture() -> PreparedBattle {
    let mut leader = actor(Side::Party).controlled(Control::Manual);
    leader.tp = 20;
    let enemy = actor(Side::Enemy).at([300., 0., 0.]);
    let mut prepared = prepare_actors([leader, enemy], 17);
    let controls = prepared.controls(5., attack(2));
    prepared.resources.actor_setup[0].control = Some(controls);
    let techniques = [BASIC, SECOND_BASIC, ADVANCED, ARCANE, SPELL];
    for key in techniques {
        let action = ActionDefinition::attack(attack(2), 2);
        assert_eq!(prepared.resources.actions.insert(action), key);
    }
    prepared.resources.actor_setup[0].techniques = techniques
        .into_iter()
        .map(|action| PreparedTechnique {
            player_range: [20., 120.],
            ai_range: [20., 120.],
            capabilities: TechniqueCapabilities {
                family: Some(match action {
                    BASIC | SECOND_BASIC | SPELL => ArteFamily::Basic,
                    ADVANCED => ArteFamily::Advanced,
                    _ => ArteFamily::Arcane,
                }),
                spell: action == SPELL,
                aerial: action == ARCANE,
                uses_weapon_reach: action != SPELL,
                target: crate::TechniqueTarget::Enemy,
                ..TechniqueCapabilities::default()
            },
            ..technique(action, action.0 as u16)
        })
        .collect();
    prepared
}

fn fixture() -> Battle {
    prepared_fixture().finish().unwrap()
}

#[test]
fn previews_do_not_spend_or_reserve_a_combo_and_interruption_resets_it() -> anyhow::Result<()> {
    let mut battle = fixture();
    battle.actors[0].equipment.dagger_reach = true;
    for (action, range, expected) in [
        (BASIC, [20., 120.], [20., 80.]),
        (BASIC, [80., 120.], [40., 80.]),
        (BASIC, [40., 50.], [15., 25.]),
        (SPELL, [20., 120.], [20., 120.]),
        (crate::ActionKey(0), [0., 30.], [0., 25.]),
    ] {
        for _ in 0..2 {
            let candidate = battle
                .approach_candidate(ActorId(0), action, range, false, None)
                .unwrap();
            assert_eq!(candidate.range, expected);
        }
    }
    assert_eq!(battle.actors[0].tp, 20);
    let frame = battle.play(Start(0, BASIC.0, 1))?;
    let started = frame.actions[0].0;
    assert_eq!(battle.actors[0].tp, 18);
    assert_eq!(
        battle.approach_candidate(ActorId(0), SECOND_BASIC, [0., 120.], false, None),
        Err(Rejection::Unavailable)
    );
    battle.play(Interrupt(started))?;
    let candidate = battle.approach_candidate(ActorId(0), BASIC, [0., 120.], false, None);
    assert!(candidate.is_ok());
    Ok(())
}

#[test]
fn enemy_scene_blocks_elemental_finishers_on_selection_and_approach() -> anyhow::Result<()> {
    for battle_form in [false, true] {
        let mut prepared = prepared_fixture();
        let setup = &mut prepared.resources.actor_setup[0];
        setup.battle_form = battle_form;
        let base = setup.techniques[0].catalogue;
        let variant = &mut setup.techniques[1];
        variant.capabilities.family = Some(ArteFamily::Finisher);
        variant.element = Some(Element::Fire);
        let variant = variant.catalogue;
        let mut battle = prepared
            .with_elemental_variants([(base, Element::Fire, variant, 0)])?
            .finish()?;
        let command = ActorId(0).request(BASIC, ActorId(1));
        let scene = battle.allocate_action_id()?;
        battle.begin_action_scene(scene, ActorId(1), 30);
        assert_eq!(battle.admit_command(command, None, false).err(), None);
        battle.actors[0].equipment.base_element = Some(Element::Fire);
        observe!(
            battle.admit_command(command, None, false).err() => Some(Rejection::Busy),
            battle.admit_command(command, Some(BASIC), false).err() => Some(Rejection::Busy),
        );
        battle.end_action_scene(ActorId(1), scene);
        battle.play(Wait(2))?;
        let frame = battle.step(command.into())?;
        observe!(battle.action_definition(frame.actions[0].0) => Some(SECOND_BASIC));
    }
    Ok(())
}

#[test]
fn ground_only_form_finisher_leaves_an_aerial_command_intact() -> anyhow::Result<()> {
    let actor = ActorId(0);
    let mut prepared = prepared_fixture();
    let setup = &mut prepared.resources.actor_setup[0];
    setup.battle_form = true;
    setup.techniques[1].capabilities.family = Some(ArteFamily::Finisher);
    setup.techniques[1].capabilities.requires_overlimit = true;
    setup.martial_finishers.push(MartialFinisher {
        trigger: MartialTrigger::Replace(vec![TechniqueId(ARCANE.0 as u16)]),
        output: SECOND_BASIC,
        learn_on_victory: None,
    });
    let mut battle = prepared.finish()?;
    battle.actors[0].overlimit = OverLimit::active(100)?;
    assert_eq!(battle.attack_finisher(actor, ARCANE), Some(SECOND_BASIC));
    battle.actors[0].position[1] = 200.;
    battle.actors[0].equip_ex([Ex::AerialArte]);
    let frame = battle.play(Start(0, ARCANE.0, 1))?;
    assert_eq!(battle.action_definition(frame.actions[0].0), Some(ARCANE));
    assert!(battle.actors[0].overlimit.is_active());
    Ok(())
}

#[test]
fn admission_distinguishes_airborne_ineligibility_from_insufficient_tp() -> anyhow::Result<()> {
    for (height, skill, action, tp, rejection) in [
        (0., false, ARCANE, 20, None),
        (30., false, ARCANE, 20, Some(Rejection::Unavailable)),
        (30., true, BASIC, 20, Some(Rejection::Unavailable)),
        (30., true, ARCANE, 20, None),
        (0., false, ARCANE, 1, Some(Rejection::InsufficientTp)),
    ] {
        let mut battle = fixture();
        battle.actors[0].position[1] = height;
        battle.actors[0].tp = tp;
        battle.actors[0].equipment.ex.set(Ex::AerialArte, skill);
        let frame = battle.play(Start(0, action.0, 1))?;
        let mut rejections = tests::cue_values!(frame.cues, Cue::Rejected {reason, ..} => *reason);
        observe!(
            rejections.next() => rejection,
            frame.actions.is_empty() => rejection.is_some(),
            battle.actors[0].tp => if rejection.is_some() { tp } else { tp - 2 },
        );
    }
    Ok(())
}
