//! Checkpoint handoff: captured graphics begin loading before CPU preparation ends.
use super::*;
use resonance_content::{ScenePart, field::FieldAssets, library::Snapshot};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Resource)]
pub(crate) struct FieldPrefetch {
    pub map: resonance_content::field::document::Key,
    pub models: BTreeMap<u32, Vec<crate::field_view::Part>>,
    pub toon_ramp: Handle<Image>,
    pub _loads: LoadTasks,
    pub disabled: bool,
    pub changed: BTreeSet<(u32, usize)>,
}
impl FieldPrefetch {
    fn capture(
        snapshot: &Snapshot,
        field: &FieldAssets,
        selected: &BTreeSet<u32>,
        resident: &Resident,
        server: &AssetServer,
    ) -> Result<Self> {
        let files = Arc::new(Files::capture_snapshot(
            snapshot,
            || false,
            resident.diagnostics.clone(),
        )?);
        let loads = resident.scope(files);
        let geometry = |part: &ScenePart| -> Result<crate::field_view::Part> {
            let spec = geometry_only(part);
            spec.validate(|_| true)?;
            Ok(crate::field_view::Part::load(spec, server, &loads))
        };
        let deferred = crate::field_view::deferred_costumes(snapshot.library())?;
        let models = crate::field_view::model_parts(field, |resource| {
            !deferred.contains(&resource) || selected.contains(&resource)
        })
        .map(|(id, parts)| Ok((id, parts.iter().map(&geometry).collect::<Result<_>>()?)))
        .collect::<Result<_>>()?;
        let toon_ramp = crate::field_view::load_toon_ramp(field, server, &loads);
        Ok(Self {
            map: field.key.clone(),
            models,
            toon_ramp,
            _loads: loads,
            disabled: false,
            changed: Default::default(),
        })
    }
}

#[derive(Resource)]
pub(crate) struct FieldPending {
    pub map: resonance_content::field::document::Key,
    task: Task<Arc<crate::new_game::FieldPackage>>,
    graphics: Arc<Mutex<Option<FieldPrefetch>>>,
}
impl FieldPending {
    #[cfg(test)]
    pub fn field(
        root: PathBuf,
        map: resonance_content::field::document::Key,
        resident: &Resident,
    ) -> Result<Self> {
        Self::prefetch(root, map, resident, None, None, Vec::new())
    }
    pub fn prefetch(
        root: PathBuf,
        map: resonance_content::field::document::Key,
        resident: &Resident,
        server: Option<AssetServer>,
        party: Option<resonance_events::party::Party>,
        assets: Vec<symphonia_script::authored::AssetReference>,
    ) -> Result<Self> {
        let library = resident.library(&root)?;
        let cache = resident.cache.clone();
        let resident = resident.clone();
        let graphics = Arc::new(Mutex::new(None));
        let published = graphics.clone();
        let selected_field = map.clone();
        let task = Task::spawn(format!("field {map}"), move |stop| {
            let mut cache = cache.lock().unwrap();
            let selected = match &party {
                Some(party) => crate::field_view::party_costume_keys(party, &library)?
                    .iter()
                    .map(|key| {
                        Ok(u32::try_from(
                            library
                                .catalogue::<resonance_content::field::document::Model>()?
                                .resolve(key)?,
                        )?)
                    })
                    .collect::<Result<BTreeSet<_>>>()?,
                None => BTreeSet::new(),
            };
            crate::new_game::FieldPackage::capture_publishing(
                &library,
                &selected_field,
                &mut cache,
                || stop.load(Ordering::Relaxed),
                resident.diagnostics.clone(),
                &mut |snapshot, field| {
                    if let Some(server) = &server {
                        *published.lock().unwrap() = Some(FieldPrefetch::capture(
                            snapshot, field, &selected, &resident, server,
                        )?);
                    }
                    Ok(())
                },
                crate::new_game::FieldState {
                    assets: &assets,
                    party: party.as_ref(),
                },
            )
            .map(Arc::new)
        })?;
        Ok(Self {
            map,
            task,
            graphics,
        })
    }
    pub fn take_graphics(&self) -> Option<FieldPrefetch> {
        self.graphics.lock().unwrap().take()
    }
}

impl std::ops::Deref for FieldPending {
    type Target = Task<Arc<crate::new_game::FieldPackage>>;
    fn deref(&self) -> &Self::Target {
        &self.task
    }
}

pub(super) fn install(app: &mut App) {
    app.add_systems(
        Update,
        publish
            .after(crate::new_game::transition)
            .before(crate::field_view::FieldPreparation),
    )
    .add_systems(Last, retire);
}
fn publish(world: &mut World) {
    let graphics = world
        .get_resource::<FieldPending>()
        .and_then(FieldPending::take_graphics);
    if let Some(graphics) = graphics {
        world.insert_resource(graphics);
    }
}
fn retire(world: &mut World) {
    let Some(graphics) = world.get_resource::<FieldPrefetch>() else {
        return;
    };
    if world
        .get_resource::<FieldPending>()
        .is_some_and(|pending| pending.map == graphics.map)
        || world
            .get_resource::<crate::new_game::Session>()
            .is_some_and(|session| session.field_key() == Some(&graphics.map))
    {
        return;
    }
    world.remove_resource::<FieldPrefetch>();
}
