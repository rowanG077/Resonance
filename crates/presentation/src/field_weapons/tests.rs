use super::*;
use resonance_content::prepared::Files;
use std::{sync::Arc, time::Instant};

const SCRIPTED_PROP_RESOURCES: &[u32] = &[
    68197,      // Classroom buckets.
    0xffee0004, // Genis's flute in the Aska sequence.
    0xffee0000, // Flanoir's snow-bunny charm.
    131308,     // Specific wooden sword.
    131359, 131360, 131421, 131422, 131441, 131442, // Story swords and effects.
    12345,  // Unknown models remain authored props by default.
];

#[test]
fn carried_props_keep_their_identity_after_detaching() {
    use resonance_events::{Actor, Attachment, FieldWeapon, GameWorld};
    let mut world = GameWorld::default();
    let mut owner = Actor::new(0, [0.; 3]);
    owner.native_resource = Some(9);
    world.insert_actor(99, owner);
    let mut prop = Actor::new(
        symphonia_constants::FieldEquipmentModelId::KratosSword.raw(),
        [0.; 3],
    );
    prop.native_resource = Some(symphonia_constants::FieldEquipmentModelId::KratosSword.raw());
    prop.attachment = Some(Attachment {
        actor: 99,
        bone: "kk00".into(),
    });
    let expected = Some(FieldWeapon {
        character: PartyCharacterId::Kratos,
        slot: 0,
    });
    assert_eq!(carried(&prop, &world), expected);
    prop.field_weapon = carried(&prop, &world);
    prop.attachment = None;
    assert_eq!(carried(&prop, &world), expected);
}

#[test]
fn scripted_props_stay_authored_on_weapon_joints_even_with_cached_identity() {
    use resonance_events::{Actor, Attachment, FieldWeapon, GameWorld};
    let mut world = GameWorld::default();
    let mut owner = Actor::new(0, [0.; 3]);
    owner.native_resource = Some(1);
    world.insert_actor(99, owner);
    for &resource in SCRIPTED_PROP_RESOURCES {
        for (slot, bone) in [(0, "kk00"), (1, "kk01")] {
            let mut prop = Actor::new(resource, [0.; 3]);
            prop.native_resource = Some(resource);
            prop.attachment = Some(Attachment {
                actor: 99,
                bone: bone.into(),
            });
            assert_eq!(carried(&prop, &world), None, "model {resource}");
            prop.field_weapon = Some(FieldWeapon {
                character: PartyCharacterId::Lloyd,
                slot,
            });
            assert_eq!(carried(&prop, &world), None, "model {resource}");
            prop.attachment = None;
            assert_eq!(carried(&prop, &world), None, "model {resource}");
            prop.resource = Some(0);
            prop.native_resource =
                Some(symphonia_constants::FieldEquipmentModelId::LloydSword.raw());
            assert_eq!(carried(&prop, &world), prop.field_weapon);
            prop.resource = None;
            assert_eq!(carried(&prop, &world), None);
        }
    }
}

#[test]
fn field_weapon_system_queries_are_compatible() {
    use bevy::ecs::system::{IntoSystem, System};
    let mut world = World::new();
    IntoSystem::into_system(prepare).initialize(&mut world);
    IntoSystem::into_system(instances).initialize(&mut world);
    IntoSystem::into_system(render).initialize(&mut world);
    IntoSystem::into_system(choreograph::<DRAW>).initialize(&mut world);
    IntoSystem::into_system(dynamics::<DRAW>).initialize(&mut world);
    IntoSystem::into_system(strings).initialize(&mut world);
    IntoSystem::into_system(publish).initialize(&mut world);
}

#[test]
fn texture_animation_preserves_signed_scroll_and_frame_order() -> Result<()> {
    let scroll = serde_json::from_value(serde_json::json!({
        "kind":"scroll", "texture":2, "step_milli_uv":[80,-12], "offset_milli_uv":[-128,4]
    }))?;
    assert_eq!(texture_offset(&scroll, 0, 0.), (2, [-0.128, 0.004]));
    let (_, midway) = texture_offset(&scroll, 10, 0.5);
    assert!(Vec2::from(midway).abs_diff_eq(Vec2::new(0.712, -0.122), 1e-6));
    assert_eq!(texture_offset(&scroll, 1000, 0.), (2, [0.872, -0.996]));
    let atlas = serde_json::from_value(serde_json::json!({
        "kind":"atlas", "texture":1, "rows":4, "ticks_per_frame":3, "frames":[0,1,2,3,2,1]
    }))?;
    for (frame, row) in [0., 0.25, 0.5, 0.75, 0.5, 0.25, 0.].into_iter().enumerate() {
        assert_eq!(
            texture_offset(&atlas, frame as u32 * 3, 0.75),
            (1, [0., row])
        );
    }
    Ok(())
}

#[test]
#[ignore = "requires RESONANCE_TEST_ASSETS; CPU only"]
fn weapon_effect_layers_are_preserved() -> Result<()> {
    use resonance_content::{diagnostics::Diagnostics, library::Library};
    let root = std::env::var_os("RESONANCE_TEST_ASSETS").context("set RESONANCE_TEST_ASSETS")?;
    let library = Library::open(std::path::Path::new(&root), &[])?;
    for item in [145, 155, 158, 174, 189, 204, 218, 241, 257, 273] {
        let model = capture(
            &library,
            &library.native_key(item)?,
            &Diagnostics::new(true),
            &|| false,
        )?;
        assert!(
            model
                .layers
                .iter()
                .any(|layer| layer.preview.animation.is_some() || layer.animation.is_some()),
            "item {item} lost its animation"
        );
        match item {
            145 => {
                assert_eq!(
                    model
                        .layers
                        .iter()
                        .map(|layer| (layer.rig_layer, layer.preview.additive))
                        .collect::<Vec<_>>(),
                    [(0, false), (1, true), (2, false), (3, true)]
                );
            }
            155 => assert_eq!(
                model
                    .layers
                    .iter()
                    .filter(|layer| !layer.preview.scene.secondary_motion.is_empty())
                    .map(|layer| layer.rig_layer)
                    .collect::<Vec<_>>(),
                [0, 0, 2, 2]
            ),
            158 => assert!(
                model
                    .layers
                    .iter()
                    .all(|layer| layer.preview.animation.is_some())
            ),
            _ => {}
        }
    }
    // Ordinary added owners select their own model metadata without a native binding.
    let mut item = library
        .catalogue::<resonance_content::items::Entry>()?
        .get(&library.native_key(145)?)?
        .clone();
    let mut definition = library
        .catalogue::<resonance_content::battle_model::document::WeaponDefinition>()?
        .get(item.model.as_ref().context("native item needs a model")?)?
        .clone();
    let model = resonance_content::battle_model::document::EquipmentKey::new(
        "meshes/equipment/mod/field-proof",
    )?;
    let added = ItemKey::new("items/mod/field-proof")?;
    definition
        .parts
        .first_entry()
        .context("model parts")?
        .get_mut()
        .layers[0]
        .scene
        .translation = [3., 4., 5.];
    item.model = Some(model.clone());
    let layer = tempfile::tempdir()?;
    resonance_content::library::init_mod(layer.path())?;
    for (path, value) in [
        (added.entry_path(), serde_json::to_vec(&item)?),
        (model.entry_path(), serde_json::to_vec(&definition)?),
    ] {
        let path = layer.path().join(path);
        std::fs::create_dir_all(path.parent().unwrap())?;
        std::fs::write(path, value)?;
    }
    let layered = Library::open_paths(std::path::Path::new(&root), &[layer.path().to_path_buf()])?;
    let captured = capture(&layered, &added, &Diagnostics::new(true), &|| false)?;
    assert_eq!(captured.layers[0].preview.scene.translation, [3., 4., 5.]);
    item.model = None;
    std::fs::write(
        layer.path().join(added.entry_path()),
        serde_json::to_vec(&item)?,
    )?;
    let layered = Library::open_paths(std::path::Path::new(&root), &[layer.path().to_path_buf()])?;
    assert!(
        capture(&layered, &added, &Diagnostics::new(true), &|| false)?
            .layers
            .is_empty()
    );
    item.model = Some(model);
    definition.parts.first_entry().unwrap().get_mut().layers[0]
        .scene
        .mesh = "meshes/equipment/mod/field-proof/missing.glb".into();
    std::fs::write(
        layer.path().join(added.entry_path()),
        serde_json::to_vec(&item)?,
    )?;
    std::fs::write(
        layer.path().join(item.model.as_ref().unwrap().entry_path()),
        serde_json::to_vec(&definition)?,
    )?;
    assert!(
        Library::open_paths(std::path::Path::new(&root), &[layer.path().to_path_buf()])
            .and_then(|library| capture(&library, &added, &Diagnostics::new(true), &|| false))
            .is_err()
    );
    Ok(())
}

#[test]
#[ignore = "requires RESONANCE_TEST_ASSETS; CPU only"]
fn readiness_uses_current_equipment_after_a_swap() -> Result<()> {
    use resonance_content::{diagnostics::Diagnostics, library::Library, preparation};
    let root = std::env::var_os("RESONANCE_TEST_ASSETS").context("set RESONANCE_TEST_ASSETS")?;
    let library = Library::open(std::path::Path::new(&root), &[])?;
    let mut snapshot = library.snapshot();
    let diagnostics = Diagnostics::new(true);
    preparation::gameplay(&mut snapshot, &diagnostics, &|| false)?;
    let files = Files::from_snapshot(snapshot, || false, diagnostics)?;
    let data = resonance_content::session::SessionData::load(&files)?;
    let mut party = resonance_events::party::Party::new(&data, Default::default())?;
    for member in &mut party.members {
        member.equipment.fill(None);
    }
    let first = library.native_key(135)?;
    let next = library.native_key(145)?;
    let character = party.members[0].character.clone();
    party.members[0].equipment[0] = Some(first.clone());
    party.members.reverse();
    let mut world = resonance_events::GameWorld::default();
    world.party = Some(party);
    let mut prop = resonance_events::Actor::new(0, [0.; 3]);
    prop.native_resource = Some(symphonia_constants::FieldEquipmentModelId::LloydSword.raw());
    prop.field_weapon = Some(resonance_events::FieldWeapon {
        character: PartyCharacterId::Lloyd,
        slot: 0,
    });
    prop.field_weapon_owner = Some(character.clone());
    assert_eq!(
        selection(&prop, &world, &Default::default()).unwrap().1,
        Some(&first)
    );
    let mut artwork = EquipmentCache::default();
    artwork.equipment.insert(
        first,
        Equipment {
            shield: false,
            layers: vec![],
            ready: true,
            started: Instant::now(),
            _loads: Default::default(),
        },
    );
    assert!(artwork.assets_ready(&world));
    let party = world.party.as_mut().unwrap();
    let index = party.member_index(&character).map_err(anyhow::Error::msg)?;
    party.members[index].equipment[0] = Some(next);
    assert!(
        !artwork.assets_ready(&world),
        "an uncached equipment swap must stop simulation"
    );
    Ok(())
}

#[test]
fn retiring_a_field_removes_weapon_scenes_and_strings() {
    let mut world = World::new();
    let owner = world.spawn_empty().id();
    let root = world
        .spawn(published(
            owner,
            ItemKey::new("items/test").unwrap(),
            0,
            true,
        ))
        .id();
    let string = world.spawn(ChildOf(root)).id();
    retire(&mut world);
    assert!(world.get_entity(root).is_err());
    assert!(world.get_entity(string).is_err());
    assert!(world.get_entity(owner).is_ok());
}

fn fixture(
    map: u32,
    id: i32,
) -> Result<(
    App,
    Entity,
    Entity,
    Entity,
    resonance_content::library::Library,
)> {
    use resonance_content::{diagnostics::Diagnostics, library::Library, preparation};
    let path = std::env::var_os("RESONANCE_TEST_ASSETS").context("set RESONANCE_TEST_ASSETS")?;
    let library = Library::open(std::path::Path::new(&path), &[])?;
    let mut snapshot = library.snapshot();
    let key = library.native_key::<resonance_content::field::document::Definition>(map)?;
    let (_, manifest) =
        resonance_content::field::document::capture_scene(&mut snapshot, &key, || false)?;
    let diagnostics = Diagnostics::new(true);
    preparation::gameplay(&mut snapshot, &diagnostics, &|| false)?;
    let files = Files::from_snapshot(snapshot, || false, diagnostics)?;
    let data = Arc::new(resonance_content::session::SessionData::load(&files)?);
    let mut party = resonance_events::party::Party::new(&data, Default::default())?;
    for member in &mut party.members {
        member.equipment.fill(None);
    }
    party.members[0].equipment[0] = Some(library.native_key(155)?);
    let owner_key = party.members[0].character.clone();
    let script: Vec<_> = [4u16, 0, 0, 0, 0x20ff]
        .into_iter()
        .flat_map(u16::to_be_bytes)
        .collect();
    let mut field = resonance_game::field::FieldSession::enter(
        &script,
        &manifest,
        resonance_game::field::FieldEntry {
            data: Some(data),
            persistent: resonance_events::PersistentState {
                party: Some(party),
                ..Default::default()
            },
            menu_files: Arc::new(files),
            ..Default::default()
        },
    )?;
    field.events.world.actors.clear();
    let mut actor = resonance_events::Actor::new(131355, [0.; 3]);
    actor.native_resource = Some(131355);
    actor.field_weapon_owner = Some(owner_key);
    actor.field_weapon = Some(resonance_events::FieldWeapon {
        character: PartyCharacterId::Lloyd,
        slot: 0,
    });
    field.events.world.insert_actor(id, actor);
    let mut app = App::new();
    crate::texture::decoded_files(&mut app, &path);
    app.add_plugins((
        MinimalPlugins,
        AssetPlugin {
            file_path: path.to_string_lossy().into_owned(),
            ..default()
        },
    ))
    .register_asset_loader(crate::texture::Loader(
        bevy::image::CompressedImageFormats::NONE,
    ))
    .init_asset::<Image>()
    .init_asset::<bevy::gltf::Gltf>()
    .init_resource::<Assets<TitleSurface>>()
    .init_resource::<crate::scene::SampledImages>()
    .init_resource::<EquipmentCache>();
    let art =
        crate::field_view::prepared_test_art(&manifest, app.world().resource::<AssetServer>());
    app.insert_resource(art);
    let generic = app
        .world_mut()
        .spawn((Visibility::Inherited, crate::field_view::ActorGeometry(id)))
        .id();
    let replacement = app
        .world_mut()
        .spawn((Visibility::Inherited, crate::field_view::ActorGeometry(id)))
        .id();
    let mut part = ActorPart::new(id, &field.events.world.actors[&id], 0, 0, vec![]);
    part.prepared = true;
    part.geometry = vec![(0, generic)];
    let owner = app.world_mut().spawn((part, Visibility::Inherited)).id();
    app.insert_resource(crate::field_view::Session(field));
    Ok((app, owner, generic, replacement, library))
}

fn published(owner: Entity, item: ItemKey, layer: usize, active: bool) -> (Instance, Visibility) {
    (
        Instance {
            owner,
            actor: 120,
            item,
            slot: 0,
            layer,
            birth: 0,
            binding: None,
            clip_ages: None,
            clip_poses: vec![],
            camera_facing: vec![],
            materials: vec![],
            winding: Default::default(),
            geometry: vec![],
            dynamics: None,
            future: None,
            choreography: None,
            prepared: true,
            sampled: true,
            active,
            rope: None,
        },
        Visibility::Inherited,
    )
}

#[test]
#[ignore = "requires RESONANCE_TEST_ASSETS; CPU only"]
fn scripted_prop_geometry_stays_visible_without_equipment_replacements() -> Result<()> {
    use bevy::ecs::system::RunSystemOnce;
    let (mut app, owner, generic, _, library) = fixture(340, 120)?;
    for &resource in SCRIPTED_PROP_RESOURCES {
        app.world_mut()
            .resource_mut::<crate::field_view::Session>()
            .0
            .events
            .world
            .actors
            .get_mut(&120)
            .unwrap()
            .native_resource = Some(resource);
        let stale_weapon = app
            .world_mut()
            .spawn(published(owner, library.native_key(155)?, 0, true))
            .id();
        app.world_mut().run_system_once(instances).unwrap();
        app.world_mut().run_system_once(publish).unwrap();
        assert!(app.world().get_entity(stale_weapon).is_err());
        assert_eq!(
            app.world_mut()
                .query::<&Instance>()
                .iter(app.world())
                .count(),
            0
        );
        assert_eq!(
            *app.world().get::<Visibility>(generic).unwrap(),
            Visibility::Inherited
        );
    }
    Ok(())
}

#[test]
#[ignore = "requires RESONANCE_TEST_ASSETS; CPU only"]
fn cold_swap_keeps_old_model_until_all_new_layers_are_ready() -> Result<()> {
    use bevy::ecs::system::RunSystemOnce;
    let (mut app, owner, generic, _, library) = fixture(7, 120)?;
    let old = app
        .world_mut()
        .spawn(published(owner, library.native_key(145)?, 0, true))
        .id();
    app.world_mut().run_system_once(instances).unwrap();
    app.world_mut().run_system_once(publish).unwrap();
    assert!(app.world().get::<Instance>(old).unwrap().active);
    assert_eq!(
        *app.world().get::<Visibility>(generic).unwrap(),
        Visibility::Hidden
    );

    let current = library.native_key(155)?;
    let captured = capture(
        &library,
        &current,
        &resonance_content::diagnostics::Diagnostics::new(true),
        &|| false,
    )?;
    let server = app.world().resource::<AssetServer>();
    let layers = captured
        .layers
        .into_iter()
        .map(|layer| layer.load(server, &Default::default()))
        .collect();
    app.world_mut()
        .resource_mut::<EquipmentCache>()
        .equipment
        .insert(
            current.clone(),
            Equipment {
                shield: false,
                layers,
                ready: true,
                started: Instant::now(),
                _loads: Default::default(),
            },
        );
    let first = app
        .world_mut()
        .spawn(published(owner, current.clone(), 0, false))
        .id();
    *app.world_mut().get_mut::<Visibility>(generic).unwrap() = Visibility::Inherited;
    app.world_mut().run_system_once(publish).unwrap();
    assert!(app.world().get::<Instance>(old).unwrap().active);
    assert!(!app.world().get::<Instance>(first).unwrap().active);
    let second = app
        .world_mut()
        .spawn(published(owner, current, 1, false))
        .id();
    *app.world_mut().get_mut::<Visibility>(generic).unwrap() = Visibility::Inherited;
    app.world_mut().run_system_once(publish).unwrap();
    assert!(!app.world().get::<Instance>(old).unwrap().active);
    assert!(
        [first, second]
            .into_iter()
            .all(|e| app.world().get::<Instance>(e).unwrap().active)
    );
    app.world_mut().run_system_once(instances).unwrap();
    assert!(app.world().get_entity(old).is_err());
    Ok(())
}

#[test]
#[ignore = "requires RESONANCE_TEST_ASSETS; CPU only"]
fn reflection_only_policy_routes_replacements_without_unhiding_generic_meshes() -> Result<()> {
    use bevy::{camera::visibility::RenderLayers, ecs::system::RunSystemOnce};
    let (mut app, _, generic, replacement, _) = fixture(520, 999980)?;
    let string = app
        .world_mut()
        .spawn((
            Visibility::Inherited,
            crate::field_view::ActorGeometry(999980),
        ))
        .id();
    *app.world_mut().get_mut::<Visibility>(generic).unwrap() = Visibility::Hidden;
    app.world_mut()
        .run_system_once(crate::field_view::actor_layers)
        .unwrap();
    let layers = app.world().get::<RenderLayers>(generic).unwrap();
    assert!(!layers.intersects(&RenderLayers::layer(0)));
    for entity in [replacement, string] {
        assert_eq!(app.world().get::<RenderLayers>(entity), Some(layers));
    }
    assert_eq!(
        *app.world().get::<Visibility>(generic).unwrap(),
        Visibility::Hidden
    );
    Ok(())
}
