//! Retry notice composed from the current scene's already resident bitmap font.
use super::*;
use crate::native::MeshMaterial2d;

#[derive(Resource)]
struct Notice(Entity);

pub(crate) fn update(world: &mut World) {
    if !world.contains_resource::<crate::new_game::TransitionFailure>() {
        if let Some(notice) = world.remove_resource::<Notice>() {
            world.despawn(notice.0);
        }
        return;
    }
    if world.contains_resource::<Notice>() {
        return;
    }
    // The shared field canvases outlive a failed overworld handoff. Standalone
    // captures have only the scene's own copy of this artwork.
    let draw = |art: &Artwork| -> Result<_> {
        let mut batch = Batch::default();
        batch.quad([36., 160., 604., 302.], [0.5; 4], [0., 0., 0., 0.92]);
        for (key, y, size) in [("area_unavailable", 181., 23.), ("area_retry", 225., 19.)] {
            skit::centered(
                &mut batch,
                &art.font,
                art.menu.label(key)?,
                y,
                size,
                1.,
                false,
            )?;
        }
        let geometry = batch.geometry([art.font.width, art.font.height]);
        let material = art.dialogue.surfaces[FONT_ATLAS].clone();
        Ok((
            geometry,
            MeshMaterial2d(material),
            Transform::from_xyz(0., 0., 20.),
        ))
    };
    let result = if let Some(resident) = world.get_resource::<Resident>()
        && let Some(common) = &resident.0.lock().unwrap().field
    {
        draw(common)
    } else if let Some(field) = world.get_resource::<Artwork>() {
        draw(field)
    } else if let Some(ui) = crate::overworld::active_menu(world) {
        draw(&ui)
    } else {
        return;
    };
    match result {
        Ok(bundle) => {
            let entity = world.spawn(bundle).id();
            world.insert_resource(Notice(entity));
        }
        // The window title still carries the full error and recovery controls.
        Err(error) => warn!("Could not display area retry notice: {error:#}"),
    }
}
