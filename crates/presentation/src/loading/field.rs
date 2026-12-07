//! Fixed field-effect and shadow resources, prepared through the live GPU observer.
use super::*;
use crate::{field_effects, field_view::SharedShadows, gpu_prepare, materials::TitleSurface};

pub(super) struct Warm {
    report: gpu_prepare::Shared,
    since: Instant,
}

pub(super) fn abort(world: &mut World) {
    world.remove_resource::<field_effects::Shared>();
    world.remove_resource::<SharedShadows>();
}

impl Warm {
    pub(super) fn new(world: &mut World, common: &startup::Common) -> Result<Option<Self>> {
        let Some(defaults) = common
            .field
            .as_ref()
            .and_then(|field| field.defaults.as_ref())
        else {
            return Ok(None);
        };
        let server = world.resource::<AssetServer>().clone();
        let (effects, shadows) = world.resource_scope(|world, mut meshes: Mut<Assets<Mesh>>| {
            let mut surfaces = world.resource_mut::<Assets<TitleSurface>>();
            Ok::<_, anyhow::Error>((
                field_effects::Shared::new(
                    defaults,
                    &server,
                    &mut meshes,
                    &mut surfaces,
                    &common.files,
                )?,
                SharedShadows::new(
                    &defaults.contact_shadow,
                    &server,
                    &mut meshes,
                    &mut surfaces,
                ),
            ))
        })?;
        world.insert_resource(effects);
        world.insert_resource(shadows);
        Ok(Some(Self {
            report: gpu_prepare::Shared::new(world),
            since: Instant::now(),
        }))
    }

    pub(super) fn update(&mut self, world: &mut World) -> Result<bool> {
        let mut report = self.report.0.lock().unwrap();
        if let Some(ready) = report.waiting(self.since, "shared field graphics")? {
            return Ok(ready);
        }
        let samples = world
            .query_filtered::<&Msaa, With<crate::FieldCamera>>()
            .single(world)
            .map_or(1, Msaa::samples);
        let effects = world.resource::<field_effects::Shared>();
        let shadows = world.resource::<SharedShadows>();
        let textures = || effects.images().chain([shadows.image()]);
        let server = world.resource::<AssetServer>();
        let images = world.resource::<Assets<Image>>();
        let mut ready = true;
        for image in textures() {
            ready &= crate::field_view::image_ready(server, images, image)?;
        }
        if !ready {
            return Ok(false);
        }
        let surfaces = world.resource::<Assets<TitleSurface>>();
        for (mesh, material) in effects.bindings().chain([shadows.binding()]) {
            let surface = surfaces.get(&material).expect("prepared field material");
            report.field(mesh.id(), surface, samples);
        }
        report.images.extend(textures().map(Handle::id));
        report.armed = true;
        Ok(false)
    }
}
