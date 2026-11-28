use super::*;
use resonance_content::{
    diagnostics::Diagnostics, library::Library, preparation, session::SessionData,
};
use resonance_events::{
    battle::{DefeatPolicy, Encounter, Setup},
    party::Party,
};

#[test]
#[ignore = "requires current cooked Steam costume props; CPU preparation and unchanged-stat checks"]
fn native_costume_props_change_only_selected_weapon_artwork() -> Result<()> {
    let root = std::path::PathBuf::from(
        std::env::var_os("RESONANCE_TEST_ASSETS").context("set RESONANCE_TEST_ASSETS")?,
    );
    let library = Library::open(&root, &[])?;
    let files = preparation::capture(&library, &[], || false, Diagnostics::new(true))?;
    let data = SessionData::load(&files)?;
    let menus = data.rules.as_ref().context("missing menu rules")?;
    let costumes = files.document::<BTreeMap<
        resonance_content::characters::Key,
        resonance_content::resources::NativeBindings<resonance_content::costumes::Entry>,
    >>("bindings/costumes.jsonc")?;
    for (character, costume, expected_prop) in [(5, 2, 534), (6, 1, 532), (7, 1, 535), (7, 5, 536)]
    {
        let owner = library.native_key::<resonance_content::characters::Entry>(character)?;
        let native = library
            .catalogue::<resonance_content::characters::Entry>()?
            .get(&owner)?
            .native_role;
        let mut baseline = None;
        for clears in [0, 1] {
            let mut party = Party::new(&data, Default::default()).map_err(anyhow::Error::msg)?;
            party.formation = vec![owner.clone()];
            party.field_leader = Some(owner.clone());
            party.game_clears = clears;
            let slot = party.member_index(&owner).map_err(anyhow::Error::msg)?;
            party.members[slot].costume = costumes[&owner].target(costume)?.clone();
            let inputs = Assets::capture(
                &mut library.snapshot(),
                menus,
                &data,
                &party,
                Setup {
                    route: [0; 5],
                    encounter: Encounter::Formation(library.native_key(1)?),
                    arena: library.native_key(13)?,
                    music: None,
                    defeat: DefeatPolicy::ResumeEvent,
                },
                Diagnostics::new(true),
                &|| false,
            )?;
            let input = &inputs.party_actors[0];
            let profile = &inputs.party_profiles.member(&owner)?.profile.body;
            let member = &party.members[slot];
            let loadout = battle::party::loadout(menus, member, native)?;
            let initial = entry::initial_playback(
                &mut resonance_battle::Random::default(),
                &inputs.party_profiles.entry,
                profile,
                resonance_battle::Side::Party,
                &input.motions,
                (i32::from(member.hp), loadout.attributes.max_hp),
                member.ailments.petrified,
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
            for &(seed, selected) in trials {
                let mut prepared = inputs.prepare_party_member(
                    menus,
                    0,
                    battle::party::loadout(menus, member, native)?,
                    battle::party::Setup {
                        position: input.position,
                        heading: 0.,
                        model: Some(model::ModelSetup {
                            resource: ResourceId(100),
                            initial,
                            suppress_root_translation: [false; 3],
                        }),
                    },
                    false,
                    ResourceId(200),
                    None,
                )?;
                inputs.select_costume_prop(
                    0,
                    &mut prepared,
                    &mut resonance_battle::Random::new(seed),
                )?;
                let model = prepared.model.as_ref().context("missing party body")?;
                let active_prop = model.weapons.iter().any(|weapon| {
                    prepared
                        .models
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
