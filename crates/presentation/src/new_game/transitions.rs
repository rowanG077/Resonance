//! Polling, prefetch and activation share one transition boundary. The source
//! session retains its operation until the destination can take ownership.
use super::*;
use crate::{
    diagnostics, field_audio,
    loading::{FieldPending, FieldPrefetch, Resident, Task, WorldPending},
    overworld::{
        Package,
        warm::{Candidate, Commit},
    },
    saves,
    transition_metrics::{self, Place},
};
use std::sync::atomic::Ordering;

pub(super) fn transition_failed(world: &mut World, error: anyhow::Error) {
    transition_metrics::failed(world);
    diagnostics::remember_failure("area transition", &format_args!("{error:#}"));
    diagnostics::record(world, true);
    error!("Area transition failed: {error:#}");
    world.remove_resource::<FieldPending>();
    world.remove_resource::<FieldPrefetch>();
    world.remove_resource::<WorldPending>();
    world.insert_resource(TransitionFailure);
    let resident = world.resource::<Resident>();
    resident.active.store(true, Ordering::Release);
    let title = format!(
        "Resonance — {error:#} — {}",
        resident.menu_labels()["area_retry"]
    );
    for mut window in world.query::<&mut Window>().iter_mut(world) {
        window.title.clone_from(&title);
    }
}

pub(crate) fn transition(world: &mut World) {
    if world.contains_resource::<Candidate>() {
        return;
    }
    if world.contains_resource::<TransitionFailure>() {
        let retry = world
            .resource::<ButtonInput<KeyCode>>()
            .just_pressed(KeyCode::Enter)
            || world
                .query::<&Gamepad>()
                .iter(world)
                .any(|pad| pad.just_pressed(GamepadButton::South));
        if !retry {
            return;
        }
        world.remove_resource::<TransitionFailure>();
    }
    let Some(owner) = world.get_resource::<Session>() else {
        return;
    };
    let scene = &owner.events().world;
    let to_world = scene.world_transition.is_some()
        || owner
            .overworld()
            .is_some_and(|s| s.session.world_destination().is_some());
    let result = if to_world {
        begin(world, Place::World);
        enter_world(world)
    } else if let Some(request) = scene.field_transition.clone() {
        begin(world, Place::Field(request.map.clone()));
        enter_field(world, request)
    } else {
        return;
    };
    if let Err(error) = result {
        transition_failed(world, error);
    }
}

fn begin(world: &mut World, destination: Place) {
    let fading = matches!(destination, Place::World);
    if let Some(from) = Place::current(world) {
        transition_metrics::begin(world, from, destination);
    }
    if fading {
        scene_fade::begin(world);
        if scene_fade::outgoing(world) {
            return;
        }
    }
    world
        .resource::<Resident>()
        .active
        .store(false, Ordering::Release);
}

fn enter_field(world: &mut World, request: resonance_events::FieldTransition) -> Result<()> {
    let audio_ready = field_audio::leave_field(world)?;
    let Some(pending) = world.get_resource::<FieldPending>() else {
        let owner = world.resource::<Session>();
        info!(
            "Preparing field transition: {} -> {}; request={request:?}",
            owner.scene_name(),
            request.map
        );
        diagnostics::record(world, true);
        let events = world.resource::<Session>().events();
        let pending = FieldPending::prefetch(
            world.resource::<RunOptions>().assets.clone(),
            request.map,
            world.resource::<Resident>(),
            world.get_resource::<AssetServer>().cloned(),
            events.world.party.clone(),
            events.persistent_assets()?,
        )?;
        world.insert_resource(pending);
        return Ok(());
    };
    if !audio_ready {
        return Ok(());
    }
    let next = {
        profile_span!("field handoff poll");
        let Some(result) = pending.poll()? else {
            return Ok(());
        };
        let pending = world.remove_resource::<FieldPending>().unwrap();
        if let Some(graphics) = pending.take_graphics() {
            world.insert_resource(graphics);
        }
        result?
    };
    profile_span!(profile = "field session activation");
    world.resource_mut::<Session>().change_field(next)?;
    profile_span!(end profile);
    let files = world.resource::<Session>().files();
    *world.resource::<Resident>().files.write().unwrap() = Some(files);
    info!("Entered field {} through SymphoniaScript", request.map);
    diagnostics::record(world, true);
    Ok(())
}

fn enter_world(world: &mut World) -> Result<()> {
    if let Some(task) = world.resource_mut::<Session>().pending_world.take() {
        let Some(result) = task.poll()? else {
            world.resource_mut::<Session>().pending_world = Some(task);
            return Ok(());
        };
        let entry = result?;
        let source = entry.source.clone();
        let mut candidate = Session::world_session(entry)?;
        candidate.allow_incomplete_scripts = world.resource::<Session>().allow_incomplete_scripts;
        Candidate::begin(world, candidate, Commit::Transition(source))?;
        return Ok(());
    }
    let Some(package) = world_package(world)? else {
        return Ok(());
    };
    let entry = world.resource::<Session>().prepare_world(package)?;
    let cache = world.resource::<Resident>().cache.clone();
    world.resource_mut::<Session>().pending_world =
        Some(Task::spawn("selected world entry", move |stop| {
            entry.capture(&mut cache.lock().unwrap(), || stop.load(Ordering::Relaxed))
        })?);
    Ok(())
}

fn world_package(world: &mut World) -> Result<Option<Arc<Package>>> {
    use resonance_events::WorldTarget;
    let owner = world.resource::<Session>();
    let events = owner.events();
    let cinematic = match events.world.world_transition.as_ref().map(|r| &r.target) {
        Some(WorldTarget::Cinematic { key, .. }) => Some(key.clone()),
        _ => None,
    };
    let files = owner.files();
    let library = files
        .library()
        .context("world transition namespace missing")?;
    let assets = events.persistent_assets()?;
    let party = events
        .world
        .party
        .as_ref()
        .context("world transition party missing")?;
    let models = Package::required_models(library, party, &assets)?;
    if let Some(package) = owner.world_package() {
        let visuals = &package.world.definition.visuals;
        let compatible = match &cinematic {
            Some(key) => visuals.cinematics.contains_key(key),
            None => visuals.cinematics.is_empty(),
        };
        if compatible && models.iter().all(|key| visuals.models.contains_key(key)) {
            return Ok(Some(package.clone()));
        }
    }
    if let Some(pending) = world.get_resource::<WorldPending>() {
        if scene_fade::outgoing(world) {
            return Ok(None);
        }
        let Some(result) = pending.poll()? else {
            return Ok(None);
        };
        world.remove_resource::<WorldPending>();
        return Ok(Some(Arc::new(result?)));
    }
    info!(
        "Preparing overworld transition from map {}",
        owner.scene_name()
    );
    diagnostics::record(world, true);
    let pending = WorldPending::overworld(
        library.clone(),
        world.resource::<Resident>(),
        cinematic,
        assets,
        models,
    )?;
    world.insert_resource(pending);
    Ok(None)
}

pub(super) fn finish_world_candidate(world: &mut World) {
    let commit = world.resource::<Candidate>().commit().clone();
    if matches!(commit, Commit::Transition(_)) && !world.contains_resource::<Session>() {
        Candidate::abort(world);
        return;
    }
    let result = (|| -> Result<()> {
        if let Commit::Transition(Some(source)) = &commit {
            ensure!(
                source.is_pending()
                    && world
                        .resource::<Session>()
                        .events()
                        .world
                        .world_transition
                        .as_ref()
                        .is_some_and(|request| request.operation.id() == source.id()),
                "world entry request was cancelled or replaced"
            );
        }
        if !world.resource::<Candidate>().ready(world)? {
            return Ok(());
        }
        if matches!(commit, Commit::Transition(_)) && !field_audio::leave_field(world)? {
            return Ok(());
        }
        let (candidate, commit) = Candidate::take(world);
        match commit {
            Commit::Loaded => saves::install_loaded_ready(world, candidate),
            Commit::Transition(_) => {
                scene_fade::cover(world);
                world.resource_mut::<Session>().replace_loaded(candidate);
                info!("Entered overworld through SymphoniaScript");
                diagnostics::record(world, true);
            }
        }
        Ok(())
    })();
    if let Err(error) = result {
        Candidate::abort(world);
        match commit {
            Commit::Loaded => saves::load_failed(world, error),
            Commit::Transition(_) => transition_failed(world, error),
        }
    }
}
