//! A script-selected resource is prepared while its requesting VM is suspended.
use super::{
    field_view::{Art, Failures, Part},
    loading::{Resident, Task},
    new_game::Session,
};
use anyhow::{Context as ContextExt, Result, ensure};
use bevy::prelude::*;
use resonance_content::{
    field::{FieldAssets, document::Actors},
    prepared::Files,
};
use resonance_events::{ResourceLibrary, ResourceRequest};
use std::sync::{Arc, atomic::Ordering};

pub(super) struct Prepared {
    assets: FieldAssets,
    files: Arc<Files>,
    resources: ResourceLibrary,
    changed: Vec<u32>,
}
pub(super) enum Pending {
    Capturing(ResourceRequest, Task<Prepared>),
    Loading(ResourceRequest, Box<Prepared>),
}
impl Pending {
    fn request(&self) -> &ResourceRequest {
        match self {
            Self::Capturing(request, _) | Self::Loading(request, _) => request,
        }
    }
}

pub(super) fn update(
    session: Option<ResMut<Session>>,
    art: Option<ResMut<Art>>,
    resident: Res<Resident>,
    server: Res<AssetServer>,
    mut pending: Local<Option<Pending>>,
    mut failures: Failures,
) {
    let Some(mut session) = session.filter(|session| session.is_field()) else {
        *pending = None;
        return;
    };
    let Some(mut art) = art else { return };
    if !art.belongs_to(&session) {
        return;
    }
    if pending
        .as_ref()
        .is_some_and(|job| !job.request().operation.is_pending())
    {
        *pending = None;
    }
    let result = (|| -> Result<()> {
        if pending.is_none() {
            let Some(request) = session
                .field()
                .events
                .world
                .resource_requests
                .first()
                .cloned()
            else {
                return Ok(());
            };
            if session.field_mut().events.resume_resource(&request)? {
                return Ok(());
            }
            let mut assets = session.field_assets().clone();
            let current = session.files();
            let library = current
                .library()
                .context("dynamic resource has no asset library")?
                .clone();
            let diagnostics = resident.diagnostics.clone();
            let selection = request.selection.clone();
            let task = Task::spawn(
                format!("dynamic field resource {selection:?}"),
                move |stop| {
                    let cancelled = || stop.load(Ordering::Acquire);
                    let mut snapshot = library.snapshot();
                    let actors = Actors::capture_resource(
                        &mut snapshot,
                        &mut assets,
                        &selection,
                        &cancelled,
                    )
                    .with_context(|| format!("field {} resource {selection:?}", assets.key))?;
                    let changed = actors.iter().map(|actor| actor.resource).collect();
                    for actor in actors {
                        match assets
                            .actors
                            .iter_mut()
                            .find(|old| old.resource == actor.resource)
                        {
                            Some(old) => *old = actor,
                            None => assets.actors.push(actor),
                        }
                    }
                    let captured = Files::from_snapshot(snapshot, cancelled, diagnostics)?;
                    let mut files = (*current).clone();
                    files.extend(&captured)?;
                    let resources = resonance_game::field::prepare_resource(&assets, &files)?;
                    ensure!(!cancelled(), "dynamic resource preparation cancelled");
                    Ok(Prepared {
                        assets,
                        files: Arc::new(files),
                        resources,
                        changed,
                    })
                },
            )?;
            *pending = Some(Pending::Capturing(request, task));
        }
        if let Some(Pending::Capturing(_, task)) = pending.as_ref() {
            let Some(prepared) = task.poll()? else {
                return Ok(());
            };
            let prepared = prepared?;
            let Some(Pending::Capturing(request, _)) = pending.take() else {
                unreachable!()
            };
            // Publish bytes before AssetServer starts its selected GLB/image loads.
            *resident.files.write().unwrap() = Some(prepared.files.clone());
            for &resource in &prepared.changed {
                let actor = prepared
                    .assets
                    .actors
                    .iter()
                    .find(|actor| actor.resource == resource)
                    .unwrap();
                let parts = actor
                    .parts
                    .iter()
                    .cloned()
                    .map(|part| Part::load(part, &server, &art.loads))
                    .collect();
                art.register_model(actor);
                art.models.insert(resource, parts);
                art.failed_models.remove(&resource);
            }
            // Camera tracks arrive as CPU data and can resume on this update.
            if !prepared.changed.is_empty() {
                art.invalidate();
                art.begin_model_load(&resident);
            }
            *pending = Some(Pending::Loading(request, Box::new(prepared)));
        }
        if matches!(pending.as_ref(), Some(Pending::Loading(_, _))) && art.ready {
            let Some(Pending::Loading(request, prepared)) = pending.take() else {
                unreachable!()
            };
            ensure!(
                prepared
                    .changed
                    .iter()
                    .all(|id| art.models.contains_key(id)),
                "script resource {:?} has unavailable model artwork",
                request.selection
            );
            session
                .field_mut()
                .events
                .install_resource(&request, prepared.resources)?;
            session.install_field_assets(prepared.assets, prepared.files);
        }
        Ok(())
    })();
    if let Err(error) = result {
        session.field_mut().events.cancel();
        *pending = None;
        failures.fatal("script resource preparation", error);
    }
}
