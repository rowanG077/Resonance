use super::*;

use crate::menu_fixture;
pub(crate) use menu_fixture::{character, item};

pub(crate) fn location(id: u16) -> resonance_content::overworld::landmarks::Key {
    resonance_content::overworld::landmarks::Key::new(format!("world/locations/test-{id:03}"))
        .unwrap()
}
pub(crate) fn marker(world: usize, id: u8) -> resonance_content::overworld::document::ModelKey {
    resonance_content::overworld::document::ModelKey::new(format!(
        "world/models/test-{world}-{id:02}"
    ))
    .unwrap()
}
pub(crate) fn formation(id: u16) -> resonance_content::battle_rules::FormationKey {
    resonance_content::battle_rules::FormationKey::new(format!("battle/formations/test-{id:03}"))
        .unwrap()
}
pub(crate) fn pool(id: u16) -> resonance_content::battle_rules::PoolKey {
    resonance_content::battle_rules::PoolKey::new(format!("battle/encounter-pools/test-{id:04}"))
        .unwrap()
}
pub(crate) fn arena(id: u16) -> resonance_content::battle_stage::document::Key {
    resonance_content::battle_stage::document::Key::new(format!("battle/arenas/test-{id:02}"))
        .unwrap()
}
pub(crate) fn definitions() -> Landmarks {
    Landmarks {
        worlds: std::array::from_fn(|world| {
            (1..=if world == 0 { 98 } else { 81 }).map(|id| {
                let selector=(world*256+id) as u16;
                resonance_content::overworld::landmarks::Located {
                    key:location(selector),
                    definition:serde_json::from_value(serde_json::json!({
                        "world":if world==0 {"sylvarant"} else {"tethe_alla"}, "order":id,
                        "position":[10000.+id as f32*200.,10000.],"radius":80.,"interaction":"disabled",
                        "name":format!("Place {id}"),"required_character":if selector==63 {Some(character(3))} else {None},
                        "event":{"kind":"native","selector":selector},
                        "portal_to":if selector==15 {Some("tethe_alla")} else if selector==271 {Some("sylvarant")} else {None},
                        "battle":if selector==94 {Some(serde_json::json!({"formation":formation(96),"arena":arena(5),"reward":item(symphonia_constants::ItemId::SoulEater.raw()),"flags":[symphonia_constants::StoryFlag::SandWormSoulEaterRewardReceived.raw(),symphonia_constants::StoryFlag::SoulEaterDevilsArmObtained.raw()]}))} else {None},
                        "airborne":if matches!(selector,24|280) {Some(serde_json::json!({"kind":"always"}))}
                            else if selector==304 {Some(serde_json::json!({"kind":"height","tolerance":200.}))} else {None}
                    })).unwrap(),
                }
            }).collect()
        }),
    }
}

pub(crate) fn library() -> resonance_content::library::Library {
    static SOURCE: std::sync::OnceLock<resonance_content::library::Library> =
        std::sync::OnceLock::new();
    SOURCE
        .get_or_init(|| library_with(|_| Ok(())).unwrap().1)
        .clone()
}
pub(crate) fn library_with(
    extra: impl FnOnce(&std::path::Path) -> Result<()>,
) -> Result<(tempfile::TempDir, resonance_content::library::Library)> {
    menu_fixture::library_with(|root| {
        use menu_fixture::write;
        let definitions = definitions();
        let mut locations = BTreeMap::new();
        for (world, entries) in definitions.worlds.iter().enumerate() {
            for (index, entry) in entries.iter().enumerate() {
                write(root, &entry.key.entry_path(), &entry.definition)?;
                locations.insert((world * 256 + index + 1).to_string(), entry.key.clone());
            }
        }
        write(
            root,
            resonance_content::overworld::document::LOCATIONS,
            &locations,
        )?;
        let mut markers = BTreeMap::new();
        for world in 0..2 {
            for id in 1..=17 {
                let key = marker(world, id);
                write(
                    root,
                    &key.entry_path(),
                    &serde_json::json!({"parts":[{"mesh":"world/models/test.glb"}]}),
                )?;
                markers.insert((world * 256 + usize::from(id)).to_string(), key);
            }
        }
        write(
            root,
            resonance_content::overworld::document::MARKERS,
            &markers,
        )?;
        write(
            root,
            resonance_content::overworld::document::PATH,
            &serde_json::json!({
                "script":"world/scenario.sym", "movement":"world/movement.jsonc",
                "encounters":"world/encounters.jsonc", "continents":{"sylvarant":"world/sylvarant.jsonc","tethe_alla":"world/tethe-alla.jsonc"},
                "dust":vec!["world/dust.ktx2";4], "skies":[marker(0,1),marker(1,1)],
                "sky_fog_colors":[[0,0,0],[0,0,0]]
            }),
        )?;
        for id in 8..=symphonia_constants::ItemId::SoulEater.raw() {
            write(
                root,
                &item(id).entry_path(),
                &serde_json::json!({"category":"gel","characters":"all","stack_limit":20,"text":{"name":format!("Item {id}"),"description":""}}),
            )?;
        }
        write(
            root,
            "bindings/items.jsonc",
            &(1..=symphonia_constants::ItemId::SoulEater.raw())
                .map(|id| (id.to_string(), item(id)))
                .collect::<BTreeMap<_, _>>(),
        )?;
        let mut music = BTreeMap::new();
        for id in [2, 3, 4, 5, 85, 86, 92, 108] {
            let key = format!("audio/music/test-{id}");
            write(
                root,
                &format!("{key}/music.jsonc"),
                &serde_json::json!({"file":format!("{key}/music.flac")}),
            )?;
            music.insert(id.to_string(), key);
        }
        write(root, "bindings/music.jsonc", &music)?;
        write(
            root,
            &formation(96).entry_path(),
            &serde_json::json!({"actors":[]}),
        )?;
        write(
            root,
            "bindings/formations.jsonc",
            &serde_json::json!({"96":formation(96)}),
        )?;
        let mut pools = BTreeMap::new();
        for id in std::iter::once(1).chain(1000..=1223) {
            let key = pool(id);
            write(
                root,
                &key.entry_path(),
                &serde_json::json!({"choices":[{"formation":formation(96),"weight":1}]}),
            )?;
            pools.insert(id.to_string(), key);
        }
        write(root, "bindings/encounter-pools.jsonc", &pools)?;
        let mut arenas = BTreeMap::new();
        for id in [0, 1, 2, 5] {
            let key = arena(id);
            write(
                root,
                &key.entry_path(),
                &serde_json::json!({"light_position":[0,100,0],"layers":[]}),
            )?;
            arenas.insert(id.to_string(), key);
        }
        write(root, "bindings/arenas.jsonc", &arenas)?;

        extra(root)
    })
}
pub(crate) use symphonia_constants::GlobalId as Global;

#[derive(Default)]
pub(crate) struct TestProgress {
    memory: symphonia_script_vm::Memory,
    items: BTreeMap<resonance_content::items::Key, u8>,
    visited: BTreeSet<resonance_content::overworld::landmarks::Key>,
    event_flags: BTreeSet<u16>,
    formation: Vec<resonance_content::characters::Key>,
}
fn fixture_library() -> &'static resonance_content::library::Library {
    static LIBRARY: std::sync::OnceLock<resonance_content::library::Library> =
        std::sync::OnceLock::new();
    LIBRARY.get_or_init(library)
}
impl TestProgress {
    pub fn set(&mut self, global: Global, value: i32) {
        self.memory
            .write(0x40 + global.raw() * 4, symphonia_script::Width::S32, value)
            .unwrap();
    }
    pub fn view(&self) -> Progress<'_> {
        static STATE: symphonia_script::authored::ScriptState = BTreeMap::new();
        Progress {
            memory: &self.memory,
            library: fixture_library(),
            items: &self.items,
            visited: &self.visited,
            event_flags: &self.event_flags,
            formation: &self.formation,
            script_state: &STATE,
        }
    }
}
pub(crate) fn progress() -> TestProgress {
    TestProgress {
        formation: vec![character(1), character(3)],
        ..Default::default()
    }
}

#[test]
fn flight_zones_respect_activation_bounds_and_existing_height() -> Result<()> {
    let mut data = definitions();
    data.worlds[0][0].position = [10., 1000.];
    data.worlds[0][0].interaction = Interaction::Active;
    data.worlds[0][0].flight_floor = Some(resonance_content::overworld::FlightFloor {
        margin: 20.,
        height: 500.,
        active_only: true,
    });
    let mut locations = Locations::new(Arc::new(data), crate::overworld::scripts::fixture())?;
    let zones = [FlightZone {
        position: [2000., 1000.],
        radius: 300.,
        height: 1000.,
    }];
    // Landmark bounds include the world seam.
    for (x, ground, expected) in [
        (-90., 0., 500.),
        (-91., 0., 0.),
        (110., 0., 500.),
        (111., 0., 0.),
        (10., 800., 800.),
        (1700., 0., 1000.),
        (1699., 0., 0.),
    ] {
        assert_eq!(
            locations.flight_floor(
                World::Sylvarant,
                Position::from_map([x, 1000., ground])?,
                &zones
            )?,
            expected
        );
    }
    locations
        .appearances
        .get_mut(&location(1))
        .unwrap()
        .interaction = Interaction::Disabled;
    let center = Position::from_map([10., 1000., 0.])?;
    assert_eq!(
        locations.flight_floor(World::Sylvarant, center, &zones)?,
        0.
    );
    Arc::make_mut(&mut locations.definitions).worlds[0][0]
        .flight_floor
        .as_mut()
        .unwrap()
        .active_only = false;
    assert_eq!(
        locations.flight_floor(World::Sylvarant, center, &zones)?,
        500.
    );
    assert_eq!(
        locations.flight_floor(World::TetheAlla, center, &zones)?,
        0.
    );
    Ok(())
}

#[test]
fn caravan_camps_follow_story_quests_and_key_items_for_drawing_and_contact() -> Result<()> {
    let camps = [53, 54, 55, 57, 58, 60];
    let mut data = definitions();
    for id in camps {
        // The catalogue exposes every camp; story rules select the active stops.
        data.worlds[0][id - 1].interaction = Interaction::Active;
        data.worlds[0][id - 1].marker = Marker::Model(marker(0, 11));
    }
    let mut locations = Locations::new(Arc::new(data), crate::overworld::scripts::fixture())?;
    let mut check = |p: &TestProgress, expected: &[u16]| -> Result<()> {
        locations.refresh(&p.view())?;
        let visible: Vec<_> = locations
            .visible(World::Sylvarant)
            .filter_map(|(l, _)| {
                camps
                    .iter()
                    .find(|&&id| l.key == location(id as u16))
                    .map(|&id| id as u16)
            })
            .collect();
        assert_eq!(
            visible,
            expected,
            "story {}",
            resonance_events::script_global(&p.memory, Global::Story as i32)?
        );
        for id in camps {
            let l = locations.definition(&location(id as u16)).unwrap();
            let contact = locations.contact(
                World::Sylvarant,
                Position::from_map([l.position[0], l.position[1], 0.])?,
                Mount::Foot,
                0.,
            );
            assert_eq!(
                contact.map(|c| c.key),
                expected.contains(&(id as u16)).then(|| location(id as u16))
            );
        }
        Ok(())
    };
    let mut p = progress();
    for (story, expected) in [
        (902_999, &[][..]),
        (903_000, &[53][..]),
        (1_000_999, &[53][..]),
        (1_001_000, &[][..]),
        (1_402_999, &[][..]),
        (1_403_000, &[55, 60][..]),
        (13_200_999, &[55, 60][..]),
        (13_201_000, &[58][..]),
        (14_000_000, &[58][..]),
    ] {
        p.set(Global::Story, story);
        check(&p, expected)?;
    }
    p.set(Global::LinkiteTree, 40_000);
    check(&p, &[])?;
    p.event_flags = [symphonia_constants::StoryFlag::SoulEaterDevilsArmObtained.raw()].into();
    p.set(Global::Story, 20_701_000);
    check(&p, &[])?;
    p.set(Global::Story, 20_701_001);
    check(&p, &[54])?;

    p = progress();
    p.set(Global::Story, 1_403_000);
    p.set(Global::PalmacostaRanchDorrRoute, 15_001);
    check(&p, &[])?;
    p.set(Global::PalmacostaRanchDorrRoute, 15_000);
    p.set(Global::BookOfRegeneration, 1000);
    check(&p, &[60])?;
    p.set(Global::BookOfRegeneration, 999);
    p.items = [(item(54), 1)].into();
    check(&p, &[57, 60])?;
    p.items = [(item(54), 1), (item(64), 1)].into();
    check(&p, &[60])?;
    p.items = [(item(54), 1), (item(64), 1), (item(52), 1)].into();
    p.set(Global::ColetteAngelProgress, 300);
    check(&p, &[57, 60])?;
    p.set(Global::ColetteAngelProgress, 301);
    check(&p, &[55, 60])?;
    p.set(Global::ColetteAngelProgress, 302);
    check(&p, &[60])?;

    Ok(())
}

#[test]
fn returning_inside_a_wrapped_entrance_pushes_clear_without_changing_height() -> Result<()> {
    let mut data = definitions();
    data.worlds[0][0].position = [10., 3200.];
    data.worlds[0][0].interaction = Interaction::Active;
    data.worlds[0][0].radius = 80.;
    let locations = Locations::new(Arc::new(data), crate::overworld::scripts::fixture())?;
    let inside = Position::from_map([76790., 3200., 200.])?;
    let outside = locations.push_out(World::Sylvarant, inside, Mount::Foot)?;
    assert!(
        locations
            .contact(World::Sylvarant, outside, Mount::Foot, 200.)
            .is_none()
    );
    assert!((outside.map()[0] - 76670.).abs() < 0.01);
    assert_eq!(outside.map()[2], 200.);
    assert_eq!(
        locations.push_out(World::Sylvarant, outside, Mount::Foot)?,
        outside
    );
    assert_eq!(
        locations.push_out(World::Sylvarant, inside, Mount::Rheairds)?,
        inside
    );
    Ok(())
}

#[test]
fn wrapped_contact_preserves_source_priority_octants_and_mount_exclusions() -> Result<()> {
    let mut data = definitions();
    for entry in &mut data.worlds[0][..2] {
        entry.position = [10., 3200.];
        entry.interaction = Interaction::Active;
    }
    let locations = Locations::new(Arc::new(data), crate::overworld::scripts::fixture())?;
    assert_eq!(
        locations.contact(
            World::Sylvarant,
            Position::from_map([76790., 3200., 0.])?,
            Mount::Foot,
            0.
        ),
        Some(Contact {
            key: location(1),
            direction: 4,
            blocked: false
        })
    );
    for (point, direction) in [
        ([30., 3200., 0.], 0),
        ([10., 3220., 0.], 2),
        ([10., 3180., 0.], 6),
    ] {
        assert_eq!(
            locations
                .contact(
                    World::Sylvarant,
                    Position::from_map(point)?,
                    Mount::Foot,
                    0.
                )
                .unwrap()
                .direction,
            direction
        );
    }
    assert!(
        locations
            .contact(
                World::Sylvarant,
                Position::from_map([10., 3200., 0.])?,
                Mount::Rheairds,
                300.
            )
            .is_none()
    );
    let mut data = definitions();
    data.worlds[0][62].marker = Marker::FieldPoint;
    let position = Position::from_map([data.worlds[0][62].position[0], 10000., 0.])?;
    let mut locations = Locations::new(Arc::new(data), crate::overworld::scripts::fixture())?;
    locations.refresh(&progress().view())?;
    assert_eq!(
        locations
            .contact(World::Sylvarant, position, Mount::Foot, 0.)
            .unwrap()
            .key,
        location(63)
    );
    assert!(
        locations
            .contact(World::Sylvarant, position, Mount::Noishe, 0.)
            .is_none()
    );
    assert!(
        locations
            .contact(World::Sylvarant, position, Mount::Ship, 0.)
            .is_none()
    );
    Ok(())
}

#[test]
fn discoveries_party_requirements_and_guidepost_unlocks_change_contacts() -> Result<()> {
    let mut data = definitions();
    let mut pickup = data.worlds[0][62].clone();
    pickup.key = location(999);
    pickup.interaction = Interaction::Active;
    pickup.reward_item = Some(item(2));
    data.worlds[0].push(pickup);
    data.worlds[0][44].interaction = Interaction::Active;
    data.worlds[0][44].guidepost = Some(Guidepost {
        name: "Region".into(),
        discovery_flag: std::num::NonZeroU16::new(901).unwrap(),
        unlock_flags: vec![],
    });
    let mut locations = Locations::new(Arc::new(data), crate::overworld::scripts::fixture())?;
    let mut p = progress();
    locations.refresh(&p.view())?;
    let check = |locations: &Locations, expected| {
        for id in [63, 999] {
            assert_eq!(
                locations.appearance(&location(id)).unwrap().interaction,
                expected
            );
        }
    };
    check(&locations, Interaction::Active);
    p.formation = vec![character(1)];
    locations.refresh(&p.view())?;
    check(&locations, Interaction::Disabled);
    p.formation = vec![character(1), character(3)];
    p.visited = [location(63), location(999)].into();
    p.event_flags = [901].into();
    locations.refresh(&p.view())?;
    check(&locations, Interaction::Disabled);
    assert_eq!(
        locations.appearance(&location(45)).unwrap().interaction,
        Interaction::Blocked
    );
    Ok(())
}

#[test]
fn story_boundaries_rebuild_visuals_and_air_contact_requires_dragon_altitude() -> Result<()> {
    let mut data = definitions();
    data.worlds[1][47].height = Some(1500.);
    let point = Position::from_map([data.worlds[1][47].position[0], 10000., 0.])?;
    let mut locations = Locations::new(Arc::new(data), crate::overworld::scripts::fixture())?;
    let mut p = progress();
    p.set(Global::Story, 12203999);
    locations.refresh(&p.view())?;
    assert!(
        locations
            .contact(World::TetheAlla, point, Mount::Rheairds, 1500.)
            .is_none()
    );
    p.set(Global::Story, 12_204_000);
    locations.refresh(&p.view())?;
    assert!(
        locations
            .contact(World::TetheAlla, point, Mount::Rheairds, 1300.)
            .is_none()
    );
    assert_eq!(
        locations.contact(World::TetheAlla, point, Mount::Rheairds, 1301.),
        Some(Contact {
            key: location(304),
            direction: 6,
            blocked: true
        })
    );
    p.set(Global::Story, 12400001);
    locations.refresh(&p.view())?;
    assert_eq!(
        locations.appearance(&location(304)).unwrap().marker,
        Marker::None
    );
    p.set(Global::Story, 20401000);
    locations.refresh(&p.view())?;
    assert_eq!(
        locations.appearance(&location(24)).unwrap(),
        Appearance {
            interaction: Interaction::Disabled,
            marker: Marker::None
        }
    );
    p.set(Global::Story, 0);
    locations.refresh(&p.view())?;
    assert_eq!(
        locations.appearance(&location(24)).unwrap().marker,
        Marker::Model(marker(0, 14))
    );
    Ok(())
}

#[test]
fn reordered_locations_keep_ids_rewards_and_guideposts_and_change_contact_priority() -> Result<()> {
    let mut data = definitions();
    for (index, entry) in data.worlds[0][..2].iter_mut().enumerate() {
        entry.position = [1000., 2000.];
        entry.interaction = Interaction::Active;
        entry.marker = Marker::Model(marker(0, 11));
        entry.guidepost = Some(Guidepost {
            name: entry.name.clone(),
            discovery_flag: std::num::NonZeroU16::new(901 + index as u16).unwrap(),
            unlock_flags: vec![],
        });
    }
    data.worlds[0][1].reward_item = Some(item(42));
    let original = Locations::new(Arc::new(data.clone()), crate::overworld::scripts::fixture())?;
    let point = Position::from_map([1000., 2000., 0.])?;
    assert_eq!(
        original
            .contact(World::Sylvarant, point, Mount::Foot, 0.)
            .unwrap()
            .key,
        location(1)
    );
    data.worlds[0].swap(0, 1);
    let data: Landmarks = serde_json::from_slice(&serde_json::to_vec(&data)?)?;
    let mut changed = Locations::new(Arc::new(data), crate::overworld::scripts::fixture())?;
    assert_eq!(changed.definition(&location(1)).unwrap().name, "Place 1");
    assert_eq!(changed.definition(&location(2)).unwrap().name, "Place 2");
    assert_eq!(changed.reward(&location(2)), Some(&item(42)));
    assert_eq!(changed.reward(&location(1)), None);
    assert_eq!(
        changed
            .contact(World::Sylvarant, point, Mount::Foot, 0.)
            .unwrap()
            .key,
        location(2)
    );
    assert_eq!(changed.guideposts, [location(2), location(1)]);
    assert_eq!(
        changed
            .guidepost(&location(1))
            .unwrap()
            .discovery_flag
            .get(),
        901
    );
    let mut progress = progress();
    progress.event_flags.insert(901);
    changed.refresh(&progress.view())?;
    assert_eq!(
        changed.appearance(&location(1)).unwrap().interaction,
        Interaction::Blocked
    );
    assert_eq!(
        original.appearance(&location(1)).unwrap().interaction,
        Interaction::Active
    );
    Ok(())
}
