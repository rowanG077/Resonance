use super::*;
use crate::test_support::TestApp;
use crate::{
    field_view::prediction::{Endpoint, Key, Prediction},
    sparse_animation::{Binding, affine::Locals},
};
use bevy::ecs::change_detection::Tick;
use resonance_content::animation::{
    Channel, Interpolation, Motion, NodeTrack, Track, Transform as Trs,
};
use resonance_events::Fork;

#[test]
fn title_pose_cache_reuses_endpoints_and_invalidates_for_new_predictions_and_commits() {
    let mut events = crate::test_support::empty_events();
    events.world.tick = 10;
    let mut world = World::new();
    world.insert_resource(Events(events));
    world.init_resource::<Locals>();
    let motion = Motion {
        duration_frames: 30.,
        tracks: vec![Track {
            bone: 0,
            nodes: vec![Arc::new(NodeTrack {
                visibility: None,
                translation: Some(Channel {
                    interpolation: Interpolation::Linear,
                    times: vec![0., 1.],
                    values: vec![[0.; 3], [30., 0., 0.]],
                }),
                ..NodeTrack::new(Trs::default())
            })],
        }],
    };

    let animated = world.spawn(Transform::IDENTITY).id();
    let rest = Transform::from_xyz(3., 4., 5.);
    let unanimated = world.spawn(Transform::from_xyz(99., 0., 0.)).id();
    let root = world
        .spawn((
            Transform::IDENTITY,
            Visibility::Inherited,
            AnimatedPart {
                index: 0,
                clip: Binding(vec![(animated, Transform::IDENTITY), (unanimated, rest)]).clip(),
            },
        ))
        .id();
    let spec = serde_json::from_value(serde_json::json!({
        "resource":0,"mesh":"test.glb","textures":[],"materials":[],
        "translation":[0.,0.,0.],"autoplay":true,"texture_animations":[],
        "clips":[{"motion":"test.motion","resource_slot":0,"duration_seconds":1.}]
    }))
    .unwrap();
    world.insert_resource(FieldAssets {
        parts: vec![TitlePart {
            art: Part {
                motions: vec![Arc::new(motion)],
                ..Part::fixture(spec)
            },
            root,
            resource: 0,
            texture_actor: 0,
            order: 0,
            materials: vec![],
            bound: true,
        }],
        ready: true,
        texture_animations: vec![],
    });
    let mut prediction = Prediction::default();
    prediction.reserve().unwrap();
    world.insert_resource(prediction);
    let predict = |world: &mut World, tick| {
        world.resource_scope(|world, mut p: Mut<Prediction>| {
            p.predict(
                Key::Title {
                    events: Tick::new(1),
                    selector: Tick::new(1),
                    menu: Tick::new(1),
                    clock: tick,
                    input: Default::default(),
                },
                |sources| {
                    let mut next = world.resource::<Events>().0.fork(sources);
                    next.world.tick = tick;
                    Ok(Endpoint::Title((Default::default(), next)))
                },
            );
        });
    };
    predict(&mut world, 11);
    for alpha in [0., 0.25, 0.5, 0.99] {
        world.resource_mut::<Prediction>().alpha = alpha;
        world.run_once(animate_field);
        let x = world.get::<Transform>(animated).unwrap().translation.x;
        assert!((x - (5. + alpha * 0.5)).abs() < 0.00001);
        assert_eq!(*world.get::<Transform>(unanimated).unwrap(), rest);
        assert_eq!(
            world.get::<AnimatedPart>(root).unwrap().clip.key.unwrap().1,
            Some(1)
        );
    }
    // A changed prediction with the same committed tick rebuilds the target.
    predict(&mut world, 12);
    world.resource_mut::<Prediction>().alpha = 0.5;
    world.run_once(animate_field);
    assert_eq!(world.get::<Transform>(animated).unwrap().translation.x, 5.5);
    // Losing the prediction restores the committed pose, without retaining the blend.
    world
        .resource_mut::<Prediction>()
        .predict(Key::Menu(Tick::new(1), Default::default()), |_| {
            Ok(Endpoint::Hold)
        });
    world.run_once(animate_field);
    assert_eq!(world.get::<Transform>(animated).unwrap().translation.x, 5.);
    world.resource_mut::<Events>().0.world.tick = 20;
    world.run_once(animate_field);
    assert_eq!(world.get::<Transform>(animated).unwrap().translation.x, 10.);
}
