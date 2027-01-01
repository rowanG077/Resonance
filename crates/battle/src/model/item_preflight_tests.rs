//! Model admission for synchronous item release must finish before any clock write.
use super::*;
use crate::ResourceId;
use crate::model::{
    Model, ModelDefinition,
    tests::{binding, pose, weapon_layer},
};

fn definition() -> ModelDefinition {
    let mut definition = crate::tests::model_definition(7, [(1, 8.), (2, 10.)]);
    definition.initial.frame = 1.;
    for (slot, offset, mapped) in [(0, 60u16, true), (1, 100, false)] {
        let mut entries = vec![(offset, 2.), (offset + 1, 8.)];
        if mapped {
            entries.push((offset + 2, 5.));
        }
        let linked = WeaponPlayback::Owner {
            offset,
            fallback: offset,
            initial: Playback::new(offset + 1, 1., 0.25, true),
        };
        let mut layer = weapon_layer(&definition, slot, linked);
        layer.resource = ResourceId(u32::from(offset));
        layer.motions = crate::tests::model_definition(layer.resource.0, entries).motions;
        definition.attach_layer(slot, 0, layer).unwrap();
    }
    definition
}

fn fixture() -> Result<(Model, crate::Actor)> {
    let definition = definition();
    let actor = crate::tests::actor(crate::Side::Party);
    let mut model = Model::new(Arc::new(definition), ActorId(0), &actor)?;
    model.step_ticks(&actor, 3)?;
    Ok((model, actor))
}

resonance_content::scenarios! {
    setup { let (mut model, actor) = fixture()?; }
    rejected_play_preserves_visible_body_children_and_continuation {
        let mut control = model.clone();
        assert!(model.play(binding(99), pose(4., 0.5, 2)).is_err());
        assert_eq!(model.shown, control.shown);
        assert_eq!(model.weapon_frames(), control.weapon_frames());
        for advance in [
            false, true, true, false, true, true, true, true, true, true, true, true,
        ] {
            model.step(&actor, advance)?;
            control.step(&actor, advance)?;
            assert_eq!(model.shown, control.shown);
            assert_eq!(model.weapon_frames(), control.weapon_frames());
        }
    }

    prepared_play_preserves_global_holds_and_independent_child_endpoints {
        let before = model.shown.clone();
        model.play(binding(2), pose(4., 0.5, 2))?;
        model.step(&actor, false)?;
        assert_eq!((model.shown.clip, model.shown.frame), (2, 4.));
        assert_eq!(model.shown.bones, before.bones);
        assert_eq!(model.weapons[0].layers[0].shown.frame, 2.);
        assert_eq!(model.weapons[1].layers[0].shown.frame, 0.);
        model.step(&actor, true)?;
        let held = model.shown.clone();
        let children = model.weapon_frames();
        model.step(&actor, false)?;
        assert_eq!(model.shown, held);
        assert_eq!(model.weapon_frames(), children);
        model.step_ticks(&actor, 20)?;
        assert_eq!(model.shown.frame, 10.);
        assert_eq!(model.weapons[0].layers[0].shown.frame, 5.);
        assert_eq!(model.weapons[1].layers[0].shown.frame, 2.);
    }
}
