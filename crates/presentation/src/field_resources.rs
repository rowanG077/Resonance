//! A script-selected resource is prepared while its requesting VM is suspended.
use super::{
    field_view::{Art, Failures, Part},
    loading::{Resident, Task},
    new_game::Session,
};
use anyhow::{Context as ContextExt, Result, ensure};
use bevy::prelude::*;
use resonance_content::{field::FieldAssets, prepared::Files};
use resonance_events::{ResourceLibrary, ResourceRequest};
use std::sync::Arc;

struct Prepared {
    assets: FieldAssets,
    files: Arc<Files>,
    resources: ResourceLibrary,
    changed: std::ops::Range<usize>,
}
pub(super) struct Pending {
    request: ResourceRequest,
    state: Stage,
}
enum Stage {
    Capturing(Task<Prepared>),
    Loading(Box<Prepared>),
}

fn capture(
    session: &Session,
    resident: &Resident,
    request: &ResourceRequest,
) -> Result<Task<Prepared>> {
    let mut assets = session.field_assets().clone();
    let current = session.files();
    let library = current
        .library()
        .context("dynamic resource has no asset library")?
        .clone();
    let diagnostics = resident.diagnostics.clone();
    let selection = request.selection.clone();
    Task::spawn(
        format!("dynamic field resource {selection:?}"),
        move |cancelled| {
            let mut snapshot = library.snapshot();
            let changed = assets
                .capture_resource(&mut snapshot, &selection, &cancelled)
                .with_context(|| format!("field {} resource {selection:?}", assets.key))?;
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
        let current = pending
            .take()
            .filter(|job| job.request.operation.is_pending());
        let Pending { request, state } = if let Some(job) = current {
            job
        } else {
            let requests = &session.field().events.world.resource_requests;
            let Some(request) = requests.first().cloned() else {
                return Ok(());
            };
            if session.field_mut().events.resume_resource(&request)? {
                return Ok(());
            }
            let state = Stage::Capturing(capture(&session, &resident, &request)?);
            Pending { request, state }
        };
        let prepared = match state {
            Stage::Loading(prepared) => prepared,
            Stage::Capturing(task) => {
                let Some(result) = task.poll()? else {
                    *pending = Some(Pending {
                        request,
                        state: Stage::Capturing(task),
                    });
                    return Ok(());
                };
                let prepared = result?;
                // Publish bytes before AssetServer starts its selected GLB/image loads.
                resident.files.install(prepared.files.clone());
                for actor in &prepared.assets.actors[prepared.changed.clone()] {
                    let resource = actor.resource;
                    let parts = Part::group(&actor.parts, &server, &art.loads);
                    art.models.insert(resource, parts);
                    art.failed_models.remove(&resource);
                }
                // Camera tracks arrive as CPU data and can resume on this update.
                if !prepared.changed.is_empty() {
                    art.invalidate();
                    art.begin_model_load(&resident);
                }

                Box::new(prepared)
            }
        };
        if !art.ready {
            *pending = Some(Pending {
                request,
                state: Stage::Loading(prepared),
            });
            return Ok(());
        }
        let available = prepared.assets.actors[prepared.changed]
            .iter()
            .all(|actor| art.models.contains_key(&actor.resource));
        ensure!(
            available,
            "script resource {:?} has unavailable model artwork",
            request.selection
        );
        session.install_field_assets(
            &request,
            prepared.resources,
            prepared.assets,
            prepared.files,
        )
    })();
    if let Err(error) = result {
        session.field_mut().events.cancel();
        *pending = None;
        failures.fatal("script resource preparation", error);
    }
}
