use super::*;
use resonance_battle::{Affinity, Control, Cue, Element, Side};
use resonance_content::Required;

#[test]
#[ignore = "requires cooked battle and save assets; CPU only"]
fn cooked_elemental_contact_knowledge_survives_save_and_next_encounter() -> Result<()> {
    let mut monster_for_scan = None;
    for (affinity, weak, resistant) in [
        (Affinity::Weak, true, false),
        (Affinity::Immune, false, true),
    ] {
        let mut f = Installed::new(&[1, 3], 0, &[(3, 66)])?
            .capture()?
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
        let enemy = &f.live().setup.enemies[0];
        let monster = enemy.reward.monster.clone();
        monster_for_scan = Some(monster.clone());
        let target = enemy.actor;
        f.enter()?;
        assert!(!f.battle.actors()[target].weakness_known);
        assert!(!f.battle.actors()[target].resistance_known);
        let caster = ActorId::from_index(1)?;
        let action = f
            .battle
            .prepared_technique(caster, technique(&f.live().session, 66)?)
            .context("missing Fire Ball")?
            .action;
        f.battle
            .step(crate::common::battle::request(caster, action, target))?;
        let mut contact = false;
        for _ in 0..1600 {
            let frame = f.step()?;
            if frame.cues.iter().any(|cue| matches!(cue, Cue::Hit { actor, owner, .. } if *actor == target && *owner == caster)) {
                contact = true;
                break;
            }
        }
        contact.require("spell never reached the enemy")?;
        assert_eq!(f.battle.actors()[target].weakness_known, weak);
        assert_eq!(f.battle.actors()[target].resistance_known, resistant);
        let restored = f.escape_save()?;
        observe!("saved elemental discoveries";
            restored.monsters[&monster].weakness_known => weak;
            restored.monsters[&monster].resistance_known => resistant;
            restored.monsters[&monster].script_flags() => if weak { 0x41 } else { 0x81 };
        );
        let mut installed = Installed::new(&[1, 3], 0, &[])?;
        installed.party.monsters = restored.monsters.clone();
        let next = installed.start()?;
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
    let mut installed = Installed::new(&[1, 3], 0, &[])?;
    installed
        .party
        .monsters
        .entry(monster.clone())
        .or_default()
        .scanned = true;
    let scanned = installed.start()?;
    let enemy = scanned
        .battle
        .actors()
        .iter()
        .find(|actor| actor.side == Side::Enemy)
        .unwrap();
    assert!(enemy.weakness_known && enemy.resistance_known);
    let snapshot = scanned.live().snapshot_party(&scanned.battle)?;
    assert!(!snapshot.monsters[&monster].weakness_known);
    assert!(!snapshot.monsters[&monster].resistance_known);
    Ok(())
}
