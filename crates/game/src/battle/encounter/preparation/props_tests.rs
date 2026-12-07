use super::*;
use crate::battle::fixtures::{Source, installed_assets};

#[test]
#[ignore = "requires current cooked Steam costume props; CPU preparation and unchanged-stat checks"]
fn native_costume_props_change_only_selected_weapon_artwork() -> Result<()> {
    let library = installed_assets()?;
    let source = Source::from_library(&library)?;
    let costumes = source.files.document::<BTreeMap<
        resonance_content::characters::Key,
        resonance_content::resources::NativeBindings<resonance_content::costumes::Entry>,
    >>("bindings/costumes.jsonc")?;
    for (character, costume, expected_prop) in [(5, 2, 534), (6, 1, 532), (7, 1, 535), (7, 5, 536)]
    {
        let mut baseline = None;
        for clears in [0, 1] {
            let mut party = source.party(&[character])?;
            let owner = &party.formation[0];
            party.game_clears = clears;
            let slot = party.member_index(owner).map_err(anyhow::Error::msg)?;
            party.members[slot].costume = costumes[owner].target(costume)?.clone();
            let inputs = source.capture(&party, 1)?;
            let input = &inputs.party_actors[0];
            let member = &party.members[slot];
            let loadout = battle::party::loadout(member, &source.session)?;
            let setup = inputs.fighter(0)?.entry_setup(
                &loadout,
                ResourceId(100),
                &mut Random::default(),
            )?;
            let prop = input
                .source
                .weapon_prop
                .as_ref()
                .context("missing costume prop")?;
            assert_eq!(
                prop.equipment,
                battle_model::document::EquipmentKey::new(format!(
                    "meshes/equipment/equipment-{expected_prop:04}"
                ))?
            );
            let weapon = library
                .catalogue::<battle_model::document::WeaponDefinition>()?
                .get(&prop.equipment)?;
            let mesh = &weapon.parts[&0].layers[0].scene.mesh;
            // Seed the prop draw directly. Seeds 8 and 26 draw 16 and 8 modulo
            // 32, respectively, so only seed 8 passes the one-in-16 check.
            let trials: &[(u64, bool)] = if clears == 0 {
                &[(8, false)]
            } else {
                &[(26, false), (8, true)]
            };
            let rules = inputs.party_rules(false, None);
            for &(seed, selected) in trials {
                let mut art = inputs.artwork(ResourceId(200));
                let prepared = inputs.fighter(0)?.prepare(
                    Placement::Fixed(setup.clone(), Some(&mut Random::new(seed))),
                    &mut art,
                    &rules,
                )?;
                let model = prepared.model.as_ref().context("missing party body")?;
                let active_prop = model.weapons.iter().any(|weapon| {
                    art.models
                        .iter()
                        .filter(|model| model.resource == weapon.primary_resource())
                        .flat_map(|model| &model.parts)
                        .any(|part| &part.scene.mesh == mesh)
                });
                assert_eq!(
                    active_prop, selected,
                    "costume {character}:{costume}, clears{clears}, seed{seed}"
                );
                let stats = &prepared.actor.equipment;
                if let Some(baseline) = &baseline {
                    assert_eq!(stats, baseline);
                } else {
                    baseline = Some(stats.clone());
                }
            }
        }
    }
    Ok(())
}
