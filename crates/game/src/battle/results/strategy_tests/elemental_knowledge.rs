use super::*;
use resonance_battle::{ActionRequest, Affinity, Control, Cue, Element, Side};

#[test]
#[ignore = "requires cooked battle and save assets; CPU only"]
fn cooked_elemental_contact_knowledge_survives_save_and_next_encounter() -> Result<()> {
    let mut monster_for_scan = None;
    for (affinity, weak, resistant) in [
        (Affinity::Weak, true, false),
        (Affinity::Immune, false, true),
    ] {
        let Scenario {
            mut candidate,
            mut battle,
            ..
        } = load_fixture(
            &[1, 3],
            0,
            &[(3, 66)],
            Diagnostics::default(),
            |_, _, _, _, _| Ok(()),
        )?
        .with_actors(|participants| {
            for (index, (actor, setup)) in participants.iter_mut().enumerate() {
                actor.control = Control::Manual;
                actor.position = [[-300., 0., -100.], [-200., 0., 0.], [200., 0., 0.]][index];
                if actor.side == Side::Enemy {
                    actor.equipment.max_hp = 30000;
                    actor.hp = 30000;
                    actor.equipment.affinities[Element::Fire as usize + 1] = affinity;
                    setup.enemy_decision = None;
                    setup.recovery_return = None;
                }
            }
            Ok(())
        })?;
        let enemy = &candidate.setup.enemies[0];
        let monster = enemy.reward.monster.clone();
        monster_for_scan = Some(monster.clone());
        let target = enemy.actor;
        enter_battle(&mut candidate, &mut battle)?;
        assert!(!battle.actors()[target.index()].weakness_known);
        assert!(!battle.actors()[target.index()].resistance_known);
        let caster = ActorId::from_index(1)?;
        let action = battle
            .prepared_technique(caster, technique(&candidate.session, 66)?)
            .context("missing Fire Ball")?
            .action;
        battle.step(
            ActionRequest {
                actor: caster,
                action,
                target,
            }
            .into(),
        )?;
        let mut contact = false;
        for _ in 0..1600 {
            let frame = step(&mut candidate, &mut battle)?;
            if frame.cues.iter().any(|cue| matches!(cue, Cue::Hit { actor, owner, .. } if *actor == target && *owner == caster)) {
                contact = true;
                break;
            }
        }
        ensure!(contact, "spell never reached the enemy");
        assert_eq!(battle.actors()[target.index()].weakness_known, weak);
        assert_eq!(battle.actors()[target.index()].resistance_known, resistant);
        let restored = candidate.escape_save(&mut battle)?;
        assert_eq!(restored.monsters[&monster].weakness_known, weak);
        assert_eq!(restored.monsters[&monster].resistance_known, resistant);
        assert_eq!(
            restored.monsters[&monster].script_flags(),
            if weak { 0x41 } else { 0x81 }
        );
        let next = prepared_fixture_with_party(&[1, 3], 0, &[], |party, _, _| {
            party.monsters = restored.monsters.clone();
            Ok(())
        })?;
        let enemy = next
            .battle
            .actors()
            .iter()
            .find(|actor| actor.side == Side::Enemy)
            .unwrap();
        assert_eq!(enemy.weakness_known, weak);
        assert_eq!(enemy.resistance_known, resistant);
    }
    let monster = monster_for_scan.unwrap();
    let scanned = prepared_fixture_with_party(&[1, 3], 0, &[], |party, _, _| {
        party.monsters.entry(monster.clone()).or_default().scanned = true;
        Ok(())
    })?;
    let enemy = scanned
        .battle
        .actors()
        .iter()
        .find(|actor| actor.side == Side::Enemy)
        .unwrap();
    assert!(enemy.weakness_known && enemy.resistance_known);
    let snapshot = scanned.candidate.snapshot_party(&scanned.battle)?;
    assert!(!snapshot.monsters[&monster].weakness_known);
    assert!(!snapshot.monsters[&monster].resistance_known);
    Ok(())
}
