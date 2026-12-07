use super::*;

#[test]
#[ignore = "requires current party and equipment publications; CPU only"]
fn equipped_rescue_traits_arm_angel_tear() -> Result<()> {
    let fixture = ColdEncounter::load()?;
    let mut party = fixture.party(&[2])?;
    let index = formation_index(&party, 0)?;
    let member = &mut party.members[index];
    member.ex_gems = [3, 4, 4, 3];
    member.ex_skills = native_slots(&fixture.files, [20, 21, 22, 9])?;
    member.compound_ex_skills.clear();
    member.recent_compound_ex_skills.clear();
    member.equipment[3] = Some(native_key(&fixture.files, 414)?);
    member.equipment[4] = Some(native_key(&fixture.files, 457)?);
    let mut setup = PartySetup::stationary(2);
    let model = setup.model.as_mut().unwrap();
    model.initial.rate = 0.;
    model.suppress_root_translation = [false; 3];
    let mut actors = prepare_party_fixture(&fixture.files, &fixture.session, &party, vec![setup])?;
    let actor = actors.remove(0);
    assert!(
        actor.actor.equipment.recovery.lethal.resurrect
            && actor.actor.equipment.recovery.lethal.angel_tear
            && actor.actor.equipment.recovery.boost
    );
    assert_eq!(
        actor.actor.equipment.recovery.lethal.equipment,
        [
            None,
            Some(resonance_battle::RescueEquipment::Chance),
            Some(resonance_battle::RescueEquipment::Consumable(4)),
        ]
    );
    let prepared = stage([actor.actor])?;
    let id = prepared.actor_ids().next().unwrap();
    let active = prepared.finish()?;
    assert!(active.angel_tear_armed(id)?);
    Ok(())
}
