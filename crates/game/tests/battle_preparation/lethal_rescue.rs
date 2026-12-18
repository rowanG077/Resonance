use super::prepare_party_fixture;
use super::*;
use resonance_events::party::Party;

#[test]
#[ignore = "requires current party and equipment publications; CPU only"]
fn equipped_rescue_traits_arm_angel_tear() -> Result<()> {
    let (files, data, menus) = super::installed_session()?;
    let mut party = Party::new(&data, Default::default())?;
    let colette = native_key::<resonance_content::characters::Entry>(&files, 2)?;
    party.formation = vec![colette.clone()];
    party.field_leader = Some(colette.clone());
    let member = party
        .members
        .iter_mut()
        .find(|member| member.character == colette)
        .context("missing Colette")?;
    member.ex_gems = [3, 4, 4, 3];
    member.ex_skills =
        native_slots::<resonance_content::ex_skills::Skill, 4>(&files, [20, 21, 22, 9])?;
    member.compound_ex_skills.clear();
    member.recent_compound_ex_skills.clear();
    member.equipment[3] = Some(native_key::<resonance_content::items::Entry>(&files, 414)?);
    member.equipment[4] = Some(native_key::<resonance_content::items::Entry>(&files, 457)?);
    let mut actors = prepare_party_fixture(
        &files,
        &menus,
        &party,
        vec![battle::party::Setup {
            position: [0.; 3],
            heading: 0.,
            model: Some(battle::model::ModelSetup {
                resource: resonance_battle::ResourceId(2),
                initial: resonance_battle::Playback {
                    clip: 0,
                    frame: 0.,
                    rate: 0.,
                    repeat: true,
                },
                suppress_root_translation: [false; 3],
            }),
        }],
    )?;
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
    let prepared = resonance_battle::PreparedBattle::new(
        vec![(actor.actor, Default::default())],
        Default::default(),
        1,
    )?;
    let id = prepared.actor_ids().next().unwrap();
    let active = prepared.finish()?;
    assert!(active.angel_tear_armed(id)?);
    Ok(())
}
