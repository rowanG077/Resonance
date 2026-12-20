//! Checkpoint handoff: captured graphics begin loading before CPU preparation ends.
use super::*;
use resonance_content::{ScenePart, field::FieldAssets, library::Snapshot};
use std::collections::BTreeMap;

#[derive(Resource)]
pub(crate) struct FieldPrefetch {
    pub map: resonance_content::field::document::Key,
    pub models: BTreeMap<u32, Vec<crate::field_view::Part>>,
    pub toon_ramp: Handle<Image>,
    pub disabled: bool,
}
impl FieldPrefetch {
    fn capture<'a>(
        snapshot: &Snapshot,
        field: &FieldAssets,
        selected: impl IntoIterator<Item = &'a resonance_content::field::document::ModelKey>,
        resident: &Resident,
        server: &AssetServer,
    ) -> Result<Self> {
        let files = Arc::new(Files::capture_snapshot(snapshot)?);
        let loader = crate::model_asset::Loader::new(server, resident.scope(files));
        let geometry = |part: &ScenePart| -> Result<crate::field_view::Part> {
            let spec = geometry_only(part);
            spec.validate(|_| true)?;
            Ok(loader.part(spec))
        };
        let costumes = crate::field_view::Costumes::for_party(snapshot.library(), selected)?;
        let models = costumes
            .parts(field)
            .map(|(id, parts)| Ok((id, parts.iter().map(&geometry).collect::<Result<_>>()?)))
            .collect::<Result<_>>()?;
        let toon_ramp = loader.linear(&field.toon_ramp);
        Ok(Self {
            map: field.key.clone(),
            models,
            toon_ramp,
            disabled: false,
        })
    }
}

/// The worker may send geometry ahead of its final session. No second
/// preparation job is needed for either early graphics or the final handoff.
pub(crate) struct Prefetch {
    pub map: resonance_content::field::document::Key,
    pub source: resonance_events::Operation,
    graphics: Arc<Mutex<Option<FieldPrefetch>>>,
}
impl Prefetch {
    pub fn begin(world: &World, arrival: crate::new_game::FieldArrival) -> Result<(Self, Pending)> {
        let resident = world.resource::<Resident>();
        let library = resident.library(&world.resource::<crate::RunOptions>().assets)?;
        let server = world.get_resource::<AssetServer>().cloned();
        let reader = resident.clone_without_library();
        let graphics = Arc::new(Mutex::new(None));
        let published = graphics.clone();
        let pending = Self {
            map: arrival.map.clone(),
            source: arrival.source.clone(),
            graphics,
        };
        let worker = Pending::cached(
            format!("field {}", pending.map),
            resident,
            move |cache, diagnostics, stop| {
                let (package, field) = arrival.prepare(
                    &library,
                    cache,
                    diagnostics,
                    stop,
                    |snapshot, field, costumes| {
                        if let Some(server) = &server {
                            *published.lock().unwrap() = Some(FieldPrefetch::capture(
                                snapshot, field, costumes, &reader, server,
                            )?);
                        }
                        Ok(())
                    },
                )?;
                Ok(crate::new_game::Session::from_field(
                    field,
                    Arc::new(package),
                ))
            },
        )?;
        Ok((pending, worker))
    }

    pub fn take_graphics(&self) -> Option<FieldPrefetch> {
        self.graphics.lock().unwrap().take()
    }
}
