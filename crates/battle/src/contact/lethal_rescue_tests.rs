use super::*;
use crate::{Activity, ActorAvailability, Power, RescueKind, tests::assert_cue};
use std::sync::Arc;

#[test]
fn rescued_contact_keeps_the_target_and_awards_no_kill_rewards() -> Result<()> {
    let mut victim = crate::tests::actor(Side::Enemy);
    victim.hp = 1;
    victim.equipment.recovery.lethal.angel_tear = true;
    victim.overlimit = crate::OverLimit::new(501).unwrap();
    let mut battle = crate::lethal_rescue::tests::prepared(victim, 19).finish()?;
    battle.set_diagnostics(resonance_content::diagnostics::Diagnostics::new(false));
    let mut definition = crate::tests::contact_projectile(false, false);
    definition.contact.as_mut().unwrap().hit.power = Power::Fixed(54);
    tests::emit_projectile(&mut battle, Arc::new(definition), ActionId(1))?;
    let birth = battle.idle()?;
    assert!(!birth.projectiles[0].contact_active);
    assert_eq!(battle.actors[1].hp, 1);
    let frame = battle.idle()?;
    assert!(frame.hits_on(ActorId(1)).next().is_some());
    assert_eq!(battle.actors[1].hp, 25);
    assert_eq!(battle.actors[1].availability, ActorAvailability::Active);
    assert_ne!(battle.activity(ActorId(1)), Activity::Defeated);
    assert_eq!(battle.actors[1].overlimit.charge(), 501);
    assert_eq!(battle.ledger.kills, [0, 0]);
    assert_eq!(battle.target(ActorId(0)), Some(ActorId(1)));
    assert_eq!(battle.ledger.deaths, [0, 0]);
    assert!(!battle.angel_tear_armed(ActorId(1))?);
    assert_cue!(
        frame.cues,
        Cue::Rescued {
            kind: RescueKind::AngelTear,
            ..
        }
    );
    assert!(!battle.is_diagnostic());
    assert_cue!(not frame.cues,Cue::Defeated{..});
    assert!(battle.timed_hold_remaining().is_some());
    Ok(())
}
