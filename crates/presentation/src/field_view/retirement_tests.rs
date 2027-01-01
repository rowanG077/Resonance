use super::*;
use crate::loading::Resident;
use crate::test_support::prelude::*;
use std::sync::atomic::Ordering::{Acquire, Release};

#[test]
#[ignore = "requires RESONANCE_TEST_ASSETS; exercises failed costume loading without a GPU"]
fn failed_costume_loading_recovers_once_instead_of_resetting_readiness() -> Result<()> {
    let library = crate::test_support::Install::new()?.base;
    let (mut package, checkpoint) = crate::test_support::iselia(&library, Default::default())?;
    let owner = library.native_key::<resonance_content::characters::Entry>(1)?;
    let costume = owner
        .bindings::<resonance_content::costumes::Entry>(&library)?
        .context("native character costumes missing")?
        .target(1)?;
    let model = library
        .entry(costume)?
        .field
        .as_ref()
        .context("alternate field model missing")?;
    let resource = u32::try_from(library.catalogue()?.resolve(model)?)?;
    let mut snapshot = library.snapshot().with_common(&package.menu().files)?;
    let selected = resonance_content::field::document::ResourceSelection::Model {
        model: model.clone(),
        binding: None,
    };
    let active = package.resources().clone();
    package.extend(&mut snapshot, &selected, active)?;
    // Corrupt an already captured model to exercise renderer failure retirement,
    // independently of the selected-resource worker's strict source validation.
    let actor = package
        .assets
        .actors
        .iter_mut()
        .find(|actor| actor.resource == resource)
        .context("missing captured costume")?;
    for part in &mut Arc::make_mut(actor).parts {
        part.mesh = "missing-costume.glb".into();
    }
    let mut session = Arc::new(package).resume(&checkpoint)?;
    // The test app has no GLTF loader. Only request the deliberately broken model.
    let world = &mut session.events.world;
    world.party = None;
    world.actors.clear();
    world.insert_actor(1, resonance_events::Actor::new(resource, [0.; 3]));

    let mut app = App::new();
    app.add_plugins((MinimalPlugins, AssetPlugin::default()))
        .init_asset::<Image>()
        .init_asset::<crate::model_asset::Model>()
        .init_resource::<Assets<Mesh>>()
        .init_resource::<crate::scene::SampledImages>()
        .init_resource::<Resident>()
        .insert_resource(crate::diagnostics::Diagnostics(
            resonance_content::diagnostics::Diagnostics::default(),
        ));
    let mut art = prepared_live_test_art(&session, app.read_resource::<AssetServer>());
    art.unlit = true;
    art.disabled_shadows = true;
    app.insert_resource(art)
        .insert_resource(session)
        .add_systems(Update, (load_costumes, prepare).chain());
    app.finish();
    app.cleanup();
    app.wait(
        5,
        "costume load did not fail",
        |app| {
            let art = app.read_resource::<Art>();
            art.ready && art.failed_models.contains(&resource)
        },
        App::update,
    );
    app.read_resource::<Resident>().active.store(true, Release);
    for _ in 0..3 {
        app.update();
    }
    let art = app.read_resource::<Art>();
    let diagnostics = app
        .read_resource::<crate::diagnostics::Diagnostics>()
        .0
        .entries();
    observe! {"costume failure";
        art.ready;
        !art.models.contains_key(&resource);
        app.read_resource::<Resident>().active.load(Acquire);
        diagnostics.len()=>1;
        diagnostics[0].occurrences=>1;
    }
    Ok(())
}

#[test]
#[ignore = "requires locally cooked field 7; no devices"]
fn battle_return_removes_actor_rendering_before_resuming_animation() -> Result<()> {
    let install = crate::test_support::Install::at(crate::test_support::asset_root())?;
    let package = install.field(7)?;
    let manifest = &package.assets;
    let progress = crate::test_support::field_checkpoint(&package.menu().session)?.progress;
    let mut field = package.enter(resonance_game::field::FieldEntry {
        persistent: progress.into_state(&package.menu().session)?,
        ..Default::default()
    })?;
    field.events.world.actors.clear();
    for id in [1, 2] {
        let mut actor = resonance_events::Actor::new(0, [0.; 3]);
        actor.casts_shadow = true;
        field.events.world.insert_actor(id, actor);
    }

    let mut app = crate::field_test::pose_app(&install.root, &package)?;
    let mut art = prepared_test_art(manifest, app.read_resource::<AssetServer>());
    app.init_resource::<Resident>()
        .insert_resource(Session::from_field(field, package.into()));
    let mut roots = Vec::new();
    for id in [1, 2] {
        let actor = &app.read_resource::<Session>().events.world.actors[&id];
        let mut part = ActorPart::new(id, actor, 0, 0);
        part.prepared = true;
        let entity = app.spawn_node(part);
        art.instances.insert(id, vec![entity]);
        roots.push(entity);
    }
    use crate::sparse_animation::affine::PoseFixture;
    let [bone] = app.hierarchy(roots[0], [Transform::IDENTITY]);
    app.world_mut()
        .entity_mut(roots[0])
        .insert(crate::field_animation::Rig::new(
            crate::model_asset::Instance::fixture(bone.root, [Transform::IDENTITY]),
        ));
    app.insert_resource(art);
    app.run_once(shadows::sync);
    app.read_resource::<Resident>().battle.store(true, Release);

    // Victory commits after scene preparation, then reopens field presentation
    // in the same frame, before another field simulation update can run.
    app.add_systems(
        Update,
        (|mut session: ResMut<Session>, resident: Res<Resident>| {
            session.events.world.actors.remove(&1);
            resident.battle.store(false, Release);
        })
        .after(FieldPreparation),
    );
    app.add_systems(
        PostUpdate,
        sample_poses().run_if(crate::battle::field_presenting),
    );
    app.update();

    let art = app.read_resource::<Art>();
    resonance_content::observe! {
        "after battle victory";
        app.world().get_entity(roots[0]).is_err();
        app.world().get::<Batch>(bone.root).is_none();
        app.world().get_entity(roots[1]).is_ok();
        art.instances.keys().copied().collect::<Vec<_>>() => [2];
    }
    let mut shadows = app.world_mut().query::<&shadows::Shadow>();
    assert_eq!(shadows.iter(app.world()).count(), 1);
    Ok(())
}
