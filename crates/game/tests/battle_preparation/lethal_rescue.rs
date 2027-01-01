use super::*;
use resonance_content::menu_data::ExEffect as Ex;

#[test]
#[ignore = "requires current party and equipment publications; CPU only"]
fn equipped_rescue_traits_arm_angel_tear() -> Result<()> {
    let fixture = ColdEncounter::load()?;
    let mut party = fixture.party(&[2])?;
    let index = formation_index(&party, 0)?;
    let member = &mut party.members[index];
    member.training.ex_gems = [3, 4, 4, 3];
    member.training.ex_skills = native_slots(&fixture.files, [20, 21, 22, 9])?;
    member.training.compound_ex_skills.clear();
    member.training.recent_compound_ex_skills.clear();
    member.equipment[3] = Some(native_key(&fixture.files, 414)?);
    member.equipment[4] = Some(native_key(&fixture.files, 457)?);
    let active = fixture
        .capture(&party, 1)?
        .prepare(fixture.options()?, |cue| Ok(Some(cue)))?
        .core;
    let id = active.actor_ids().next().unwrap();
    let actor = &active.actors()[id];
    assert!(actor.has_ex(Ex::Resurrect) && actor.has_ex(Ex::AngelTear) && actor.has_ex(Ex::Boost));
    assert_eq!(
        actor.equipment.rescue,
        [
            None,
            Some(resonance_battle::RescueEquipment::Chance),
            Some(resonance_battle::RescueEquipment::Consumable(4)),
        ]
    );
    assert!(active.angel_tear_armed(id)?);
    Ok(())
}
