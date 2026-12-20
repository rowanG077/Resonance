//! A closed catalogue keeps its assets and poses, outside the render query.
use super::*;

pub(super) type Dormant = crate::scene::residency::Dormant<Surface>;

pub(super) fn sync(world: &mut World) {
    world.resource_scope(|world, mut viewer: Mut<Viewer>| {
        let active = world
            .get::<Camera>(viewer.camera)
            .is_some_and(|camera| camera.is_active);
        if active {
            if let Some(dormant) = viewer.dormant.take() {
                dormant.resume(world);
            }
        } else if viewer.dormant.is_none()
            && viewer.status == PreviewStatus::Ready
            && !viewer.parts().is_empty()
        {
            viewer.dormant = Some(Dormant::suspend(
                world,
                viewer.parts().iter().filter_map(Part::root),
            ));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TestApp;
    #[test]
    fn only_ready_closed_previews_park_and_reopening_restores_before_pose_update() {
        let mut world = super::super::tests::setup_world(None);
        let root = world
            .spawn((
                Batch::<Surface>::fixture(
                    Arc::new(crate::model_asset::Data::fixture([0])),
                    &[default()],
                ),
                Transform::IDENTITY,
                Visibility::Inherited,
            ))
            .id();
        let spec: PreviewPart =
            serde_json::from_value(serde_json::json!({"mesh":"preview.glb"})).unwrap();
        let mut record = super::super::tests::model(vec![spec]);
        record.parts[0].instance = Some(Instance::fixture(root, [Transform::IDENTITY]));
        world.resource_mut::<Viewer>().record = Some(record);
        sync(&mut world);
        assert!(
            world.get::<Batch>(root).is_some(),
            "incomplete GPU preparation must retain its live graph"
        );
        world.resource_mut::<Viewer>().status = PreviewStatus::Ready;
        sync(&mut world);
        assert!(world.get::<Batch>(root).is_none());
        let camera = world.resource::<Viewer>().camera;
        world.get_mut::<Camera>(camera).unwrap().is_active = true;
        sync(&mut world);
        assert!(world.get::<Batch>(root).is_some());
        assert_eq!(world.component::<Batch>(root).visible.len(), 1);
        assert!(world.resource::<Viewer>().dormant.is_none());
    }
    #[test]
    #[ignore = "requires a GPU; checks cached preview skin restoration without a window or game assets"]
    fn parked_preview_gpu_restores_current_bones_and_pixels() -> Result<()> {
        use crate::test_support::gpu;
        let mut app = gpu::app(wgpu::Features::TEXTURE_ADAPTER_SPECIFIC_FORMAT_FEATURES);
        app.add_plugins(crate::materials::install_surface_material);
        let target = gpu::scene(&mut app, 128, 64);
        crate::test_support::finish_app(&mut app)?;
        app.update();
        app.spawn_node((
            Camera3d::default(),
            Camera {
                clear_color: Color::BLACK.into(),
                ..default()
            },
            Msaa::Sample2,
            RenderTarget::Image(target.clone().into()),
            Transform::from_xyz(0., 0., 4.).looking_at(Vec3::ZERO, Vec3::Y),
        ));
        let mesh = gpu::skinned_quad(&mut app);
        let material = app.add_asset(Surface {
            constant_color: true,
            tint: Vec4::new(1., 0., 0., 1.),
            ..default()
        });
        let skin = crate::model_asset::identity_skin();
        let root = app.spawn_node((Transform::IDENTITY, Visibility::Inherited));
        app.world_mut().entity_mut(root).insert(Batch::skinned(
            mesh.clone(),
            material.clone(),
            skin.clone(),
        ));
        let move_bone = |app: &mut App, x| {
            app.edit_component::<Locals>(root).rows[0].pose = Transform::from_xyz(x, 0., 0.).into();
        };
        move_bone(&mut app, -0.8);
        let capture = |app: &mut App| {
            gpu::advance(app, 20, 0)?;
            gpu::capture(app, &target)
        };
        let first = capture(&mut app)?;
        assert_eq!(first.get_pixel(48, 32).0, [255, 0, 0, 255]);
        assert_eq!(first.get_pixel(80, 32).0, [0, 0, 0, 255]);
        let dormant = Dormant::suspend(app.world_mut(), std::iter::once(root));
        assert!(app.world().get::<Batch>(root).is_none());
        move_bone(&mut app, 0.8);
        let parked = capture(&mut app)?;
        assert!(parked.pixels().all(|pixel| pixel.0 == [0, 0, 0, 255]));
        dormant.resume(app.world_mut());
        let resumed = capture(&mut app)?;
        resonance_content::observe!(
            resumed.get_pixel(48, 32).0 => [0, 0, 0, 255],
            resumed.get_pixel(80, 32).0 => [255, 0, 0, 255],
            app.component::<Batch>(root).data.draws[0].mesh => mesh,
            app.component::<Batch>(root).slots[0].material => material,
            std::sync::Arc::ptr_eq(app.component::<Batch>(root).data.draws[0].skin.as_ref().unwrap(), &skin),
        );
        Ok(())
    }
}
