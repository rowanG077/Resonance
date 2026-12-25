use super::*;

#[test]
#[ignore = "requires current Presea and Crimson Devastation publications; strict CPU preparation only"]
fn crimson_devastation_prepares_the_current_axe_and_inventory_variants() -> Result<()> {
    let mut fixture = crate::all_party_encounter::ColdEncounter::load()?;
    let axes: [resonance_content::items::Key; 2] = [
        native_key(&fixture.files, 242)?,
        native_key(&fixture.files, 243)?,
    ];
    let presea = native_key::<resonance_content::characters::Entry>(&fixture.files, 7)?;
    for equipped in &axes {
        let mut party = resonance_events::party::Party::new(&fixture.session, Default::default())?;
        party.formation = vec![presea.clone()];
        party.field_leader = Some(presea.clone());
        party.settings.battle_controls = [0; 4];
        for axe in &axes {
            party
                .change_item(&fixture.session, axe, 1)
                .map_err(anyhow::Error::msg)?;
        }
        let index = party.member_index(&presea).map_err(anyhow::Error::msg)?;
        let member = &mut party.members[index];
        member.equipment[0] = Some(equipped.clone());
        member.techniques = [
            native_key(&fixture.files, 154)?,
            native_key(&fixture.files, 261)?,
        ]
        .into();
        member.disabled_techniques.clear();
        member.unison_arte = None;
        member.shortcuts = native_slots(&fixture.files, [154, 0, 0, 0])?;
        member.assist_shortcuts = Default::default();
        let (_, prepared) = fixture.prepare(&party)?;
        let owner = prepared.results.actors[0].0;
        for item in &axes {
            let weapons = prepared
                .core
                .models()
                .context("missing prepared party models")?
                .equipment_for_items(owner, [Some(fixture.menus.item_ui_handle(item)?), None]);
            assert!(!weapons.is_empty(), "axe {item} was not prepared");
        }
        assert!(
            prepared
                .effect_banks
                .iter()
                .any(|bank| bank.member(1).is_some_and(|member| member
                    .particles
                    .values()
                    .filter(|particle| particle.model.is_some_and(|binding| binding.slot == 14))
                    .count()
                    == 2)),
            "Crimson Devastation's two equipped-axe particles were not admitted"
        );
        assert!(!prepared.core.is_diagnostic());
    }
    Ok(())
}
