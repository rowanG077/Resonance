use super::*;
use crate::test_support::prelude::*;
use crate::{field_view::ActorGeometry, new_game::Session, test_support::write_layer};
use resonance_events::{Actor, Attachment, FieldWeapon, GameWorld, party::Party};
use symphonia_constants::FieldEquipmentModelId;

const SCRIPTED_PROP_RESOURCES: &[u32] = &[
    68197,      // Classroom buckets.
    0xffee0004, // Genis's flute in the Aska sequence.
    0xffee0000, // Flanoir's snow-bunny charm.
    131308,     // Specific wooden sword.
    131359, 131360, 131421, 131422, 131441, 131442, // Story swords and effects.
    12345,  // Unknown models remain authored props by default.
];

fn lloyd(slot: u8) -> FieldWeapon {
    FieldWeapon {
        character: PartyCharacterId::Lloyd,
        slot,
    }
}

fn equip_sword(party: &mut Party, item: ItemKey, resource: u32, native: u32) -> Actor {
    for member in &mut party.members {
        member.equipment.fill(None);
    }
    let member = &mut party.members[0];
    member.equipment[0] = Some(item);
    let mut prop = Actor::new(resource, [0.; 3]);
    prop.native_resource = Some(native);
    prop.field_weapon_owner = Some(member.character.clone());
    prop.field_weapon = Some(lloyd(0));
    prop
}

fn owner(resource: u32) -> GameWorld {
    let mut world = GameWorld::default();
    let mut actor = Actor::new(0, [0.; 3]);
    actor.native_resource = Some(resource);
    world.insert_actor(99, actor);
    world
}

fn carried_prop(resource: u32, bone: &str) -> Actor {
    let mut prop = Actor::new(resource, [0.; 3]);
    prop.native_resource = Some(resource);
    prop.attachment = Some(Attachment {
        actor: 99,
        bone: bone.into(),
    });
    prop
}

#[test]
fn carried_props_keep_their_identity_after_detaching() {
    let world = owner(9);
    let mut prop = carried_prop(FieldEquipmentModelId::KratosSword.raw(), "kk00");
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
    let world = owner(1);
    for &resource in SCRIPTED_PROP_RESOURCES {
        for (slot, bone) in [(0, "kk00"), (1, "kk01")] {
            let mut prop = carried_prop(resource, bone);
            assert_eq!(carried(&prop, &world), None, "model {resource}");
            prop.field_weapon = Some(lloyd(slot));
            assert_eq!(carried(&prop, &world), None, "model {resource}");
            prop.attachment = None;
            assert_eq!(carried(&prop, &world), None, "model {resource}");
            prop.resource = Some(0);
            prop.native_resource = Some(FieldEquipmentModelId::LloydSword.raw());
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
    IntoSystem::into_system(evaluate::<COMMITTED>).initialize(&mut world);
    IntoSystem::into_system(evaluate::<FUTURE>).initialize(&mut world);
    IntoSystem::into_system(evaluate::<DRAW>).initialize(&mut world);
    IntoSystem::into_system(strings).initialize(&mut world);
    IntoSystem::into_system(publish).initialize(&mut world);
}

#[test]
fn texture_animation_preserves_signed_scroll_and_frame_order() -> Result<()> {
    let texture_offset =
        |channel: &resonance_content::battle_model::AttachmentTextureAnimation, age, fraction| {
            let sample = channel.sample(u64::from(age), fraction);
            (sample.texture, sample.offset)
        };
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

resonance_content::scenarios! { "requires RESONANCE_TEST_ASSETS; CPU only";
    setup {}
    weapon_effect_layers_are_preserved {
        use resonance_content::battle_model::document::{EquipmentKey, WeaponDefinition};
        let install = Install::new()?;
        let library = &install.base;
        let load = |library: &Library, item: &ItemKey| {
            capture(library, item, &Diagnostics::new(true), &|| false)
        };
        for item in [145, 155, 158, 174, 189, 204, 218, 241, 257, 273] {
            let layers = load(library, &library.native_key(item)?)?.layers;
            let animated = layers
                .iter()
                .any(|l| l.clip.is_some() || l.animation.is_some());
            assert!(animated, "item {item} lost its animation");
            match item {
                145 => {
                    let passes: Vec<_> = layers.iter().map(|l| (l.rig_layer, l.additive)).collect();
                    assert_eq!(passes, [(0, false), (1, true), (2, false), (3, true)]);
                }
                155 => {
                    let dynamic = layers.iter().filter(|l| !l.art.secondary_motion.is_empty());
                    assert_eq!(
                        dynamic.map(|l| l.rig_layer).collect::<Vec<_>>(),
                        [0, 0, 2, 2]
                    );
                }
                158 => assert!(layers.iter().all(|l| l.clip.is_some())),
                _ => {}
            }
        }
        // Ordinary added owners select their own model metadata without a native binding.
        let items = library.catalogue::<resonance_content::items::Entry>()?;
        let models = library.catalogue::<WeaponDefinition>()?;
        let mut item = items.get(&library.native_key(145)?)?.clone();
        let native = item.model.as_ref().context("native item needs a model")?;
        let definition = models.get(native)?;
        let model = EquipmentKey::new("meshes/equipment/mod/field-proof")?;
        let added = ItemKey::new("items/mod/field-proof")?;
        let layer = install.path("equipment");
        resonance_content::library::init_mod(&layer)?;
        for (equipped, missing_mesh) in [(true, false), (false, false), (true, true)] {
            item.model = equipped.then(|| model.clone());
            let mut definition = definition.clone();
            let part = definition
                .parts
                .values_mut()
                .next()
                .context("model parts")?;
            let scene = &mut part.layers[0].scene;
            scene.translation = [3., 4., 5.];
            if missing_mesh {
                scene.mesh = "meshes/equipment/mod/field-proof/missing.glb".into();
            }
            write_layer(&layer, &added.entry_path(), serde_json::to_vec(&item)?)?;
            write_layer(
                &layer,
                &model.entry_path(),
                serde_json::to_vec(&definition)?,
            )?;
            let captured = install
                .open(std::slice::from_ref(&layer))
                .and_then(|library| load(&library, &added));
            if missing_mesh {
                assert!(captured.is_err());
            } else if equipped {
                assert_eq!(captured?.layers[0].art.translation, [3., 4., 5.]);
            } else {
                assert!(captured?.layers.is_empty());
            }
        }
    }

    readiness_uses_current_equipment_after_a_swap {
        let library = Install::new()?.base;
        let game = crate::test_support::gameplay(&library)?;
        let mut party = Party::new(&game.session, Default::default())?;
        let first = library.native_key(135)?;
        let next = library.native_key(145)?;
        let character = party.members[0].character.clone();
        let prop = equip_sword(
            &mut party,
            first.clone(),
            0,
            FieldEquipmentModelId::LloydSword.raw(),
        );
        party.members.reverse();
        let mut world = GameWorld::default();
        world.party = Some(party);
        assert_eq!(
            selection(&prop, &world, &Default::default()).unwrap().1,
            Some(&first)
        );
        let mut artwork = EquipmentCache::default();
        artwork.equipment.insert(first, Equipment::default());
        assert!(artwork.assets_ready(&world));
        let party = world.party.as_mut().unwrap();
        let index = party.member_index(&character).map_err(anyhow::Error::msg)?;
        party.members[index].equipment[0] = Some(next);
        assert!(
            !artwork.assets_ready(&world),
            "an uncached equipment swap must stop simulation"
        );
    }
}

#[test]
fn retiring_a_field_removes_weapon_scenes_and_strings() {
    let mut world = World::new();
    let owner = world.spawn_empty().id();
    let root = world.spawn_node(published(
        owner,
        ItemKey::new("items/test").unwrap(),
        0,
        true,
    ));
    let string = world.spawn_node(ChildOf(root));
    retire(&mut world);
    assert!(world.get_entity(root).is_err());
    assert!(world.get_entity(string).is_err());
    assert!(world.get_entity(owner).is_ok());
}

fn fixture(map: u32, id: i32) -> Result<(App, Entity, Entity, Library)> {
    let install = Install::new()?;
    let package = install.field(map)?;
    let manifest = &package.assets;
    let mut entry = crate::field_test::model_entry(&package)?;
    let library = install.base;
    let party = entry.persistent.party.as_mut().unwrap();
    let actor = equip_sword(party, library.native_key(155)?, 131355, 131355);
    let mut field = crate::field_test::unscripted(&package, entry)?;
    field.events.world.actors.clear();
    field.events.world.insert_actor(id, actor);
    let mut app = crate::test_support::image_app(&install.root);
    crate::model_asset::install(&mut app);
    app.add_plugins(bevy::mesh::MeshPlugin)
        .init_resource::<Assets<TitleSurface>>()
        .init_resource::<crate::scene::SampledImages>()
        .init_resource::<EquipmentCache>();
    let art = crate::field_view::prepared_test_art(manifest, app.read_resource::<AssetServer>());
    app.insert_resource(art);
    let replacement = app.spawn_node((Visibility::Inherited, ActorGeometry(id)));
    let mut part = ActorPart::new(id, &field.events.world.actors[&id], 0, 0);
    part.prepared = true;
    let model = Batch::<TitleSurface>::fixture(
        std::sync::Arc::new(crate::model_asset::Data::fixture([0])),
        &[Handle::default()],
    );
    let owner = app.spawn_node((part, Visibility::Inherited, ActorGeometry(id), model));
    app.insert_resource(Session::from_field(field, package.into()));
    Ok((app, owner, replacement, library))
}

fn published(owner: Entity, item: ItemKey, layer: usize, active: bool) -> (Instance, Visibility) {
    let live = crate::model_asset::Instance::fixture(owner, []);
    (
        Instance {
            prepared: true,
            sampled: true,
            active,
            ..Instance::new((owner, item, 0, layer), 120, 0, &live)
        },
        Visibility::Inherited,
    )
}

#[test]
#[ignore = "requires RESONANCE_TEST_ASSETS; CPU only"]
fn scripted_prop_geometry_stays_visible_without_equipment_replacements() -> Result<()> {
    let (mut app, owner, _, library) = fixture(340, 120)?;
    let world = app.world_mut();
    for &resource in SCRIPTED_PROP_RESOURCES {
        let mut session = world.resource_mut::<Session>();
        let actor = session.events.world.actors.get_mut(&120).unwrap();
        actor.native_resource = Some(resource);
        let stale_weapon = world.spawn_node(published(owner, library.native_key(155)?, 0, true));
        world.run_once(instances);
        world.run_once(publish);
        assert!(world.get_entity(stale_weapon).is_err());
        assert_eq!(world.query::<&Instance>().iter(world).count(), 0);
        assert!(world.component::<Batch>(owner).visible[0]);
    }
    Ok(())
}

#[test]
#[ignore = "requires RESONANCE_TEST_ASSETS; CPU only"]
fn cold_swap_keeps_old_model_until_all_new_layers_are_ready() -> Result<()> {
    let (mut app, owner, _, library) = fixture(7, 120)?;
    let world = app.world_mut();
    let old = world.spawn_node(published(owner, library.native_key(145)?, 0, true));
    world.run_once(instances);
    world.run_once(publish);
    assert!(world.component::<Instance>(old).active);
    assert!(!world.component::<Batch>(owner).visible[0]);

    let current = library.native_key(155)?;
    let captured = capture(&library, &current, &Diagnostics::new(true), &|| false)?;
    let loader = crate::model_asset::Loader::new(world.resource(), default());
    let layers = captured
        .layers
        .into_iter()
        .map(|layer| layer.load(&loader))
        .collect();
    world
        .resource_mut::<EquipmentCache>()
        .equipment
        .entry(current.clone())
        .or_default()
        .layers = layers;
    let mut replacements = Vec::new();
    for layer in 0..2 {
        replacements.push(world.spawn_node(published(owner, current.clone(), layer, false)));
        world.edit_component::<Batch>(owner).visible[0] = true;
        world.run_once(publish);
        let ready = layer == 1;
        assert_eq!(world.component::<Instance>(old).active, !ready);
        for &entity in &replacements {
            assert_eq!(world.component::<Instance>(entity).active, ready);
        }
    }
    world.run_once(instances);
    assert!(world.get_entity(old).is_err());
    Ok(())
}

#[test]
#[ignore = "requires RESONANCE_TEST_ASSETS; CPU only"]
fn reflection_only_policy_routes_replacements_without_unhiding_generic_meshes() -> Result<()> {
    use bevy::camera::visibility::RenderLayers;
    let (mut app, generic, replacement, _) = fixture(520, 999980)?;
    let world = app.world_mut();
    let string = world.spawn_node((Visibility::Inherited, ActorGeometry(999980)));
    world.edit_component::<Batch>(generic).visible[0] = false;
    *world.edit_component::<Visibility>(generic) = Visibility::Hidden;
    world.run_once(crate::field_view::actor_layers);
    let layers = world.component::<RenderLayers>(generic);
    assert!(!layers.intersects(&RenderLayers::layer(0)));
    for entity in [replacement, string] {
        assert_eq!(world.get::<RenderLayers>(entity), Some(layers));
    }
    assert_eq!(world.get::<Visibility>(generic), Some(&Visibility::Hidden));
    assert!(!world.component::<Batch>(generic).visible[0]);
    Ok(())
}
