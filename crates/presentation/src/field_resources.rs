//! A script-selected resource is prepared while its requesting VM is suspended.
use super::{
    field_view::{Art, Failures},
    loading::{Resident, Task},
    new_game::{FieldPackage, Session},
};
use anyhow::Result;
use bevy::prelude::*;
use resonance_content::{
    Required,
    field::{ActorAssets, document::ResourceSelection},
};
use resonance_events::ResourceRequest;
use std::sync::Arc;

type Prepared = (Arc<FieldPackage>, Vec<Arc<ActorAssets>>);
pub(super) struct Pending {
    request: ResourceRequest,
    state: Stage,
}
enum Stage {
    Capturing(Task<Prepared>),
    Loading(Prepared),
}

fn capture(session: &Session, request: &ResourceRequest) -> Result<Task<Prepared>> {
    let mut package = session.field_package().clone();
    let active = session.events.resources().clone();
    let selection = request.selection.clone();
    Task::media(
        format!("field {} resource {selection:?}", package.assets.key),
        session.files(),
        "dynamic resource has no asset library",
        move |snapshot| {
            let changed = Arc::make_mut(&mut package).extend(snapshot, &selection, active)?;
            Ok((package, changed))
        },
    )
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
    let result = (|| -> Result<()> {
        let job = match pending
            .as_mut()
            .filter(|job| job.request.operation.is_pending())
        {
            Some(job) => job,
            None => {
                *pending = None;
                let requests = &session.field().events.world.resource_requests;
                let Some(request) = requests.first().cloned() else {
                    return Ok(());
                };
                if session.field_mut().events.resume_resource(&request)? {
                    return Ok(());
                }
                let state = Stage::Capturing(capture(&session, &request)?);
                pending.insert(Pending { request, state })
            }
        };
        let Pending { request, state } = job;
        if let Stage::Capturing(task) = state {
            let Some(result) = task.result() else {
                return Ok(());
            };
            let (field, changed) = result?;
            // Publish bytes before AssetServer starts its selected GLB/image loads.
            resident.files.install(field.menu().files.clone());
            let loader = art.loader(&server, &resident, field.menu().files.clone());
            for actor in &changed {
                let resource = actor.resource;
                // A bank changes motion bindings only. Keep the resident mesh,
                // textures and sampler views. Deferred outfits still need art.
                if matches!(request.selection, ResourceSelection::NativeAnimation(_))
                    && let Some(parts) = art.models.get_mut(&resource)
                    && parts.len() == actor.parts.len()
                {
                    for (part, selected) in parts.iter_mut().zip(&actor.parts) {
                        Arc::make_mut(&mut part.spec)
                            .clips
                            .clone_from(&selected.clips);
                    }
                } else {
                    art.models.insert(resource, loader.parts(&actor.parts));
                }
                art.failed_models.remove(&resource);
            }
            // Camera tracks arrive as CPU data and can resume on this update.
            if !changed.is_empty() {
                art.invalidate();
                art.begin_model_load(&resident);
            }

            *state = Stage::Loading((field, changed));
        }
        let Stage::Loading((field, changed)) = state else {
            return Ok(());
        };
        if !art.ready {
            return Ok(());
        }
        let available = changed
            .iter()
            .all(|actor| art.models.contains_key(&actor.resource));
        available.require_with(|| {
            format!(
                "script resource {:?} has unavailable model artwork",
                request.selection
            )
        })?;
        session.install_field_assets(request, field.clone())?;
        *pending = None;
        Ok(())
    })();
    if let Err(error) = result {
        session.field_mut().events.cancel();
        *pending = None;
        failures.fatal("script resource preparation", error);
    }
}
