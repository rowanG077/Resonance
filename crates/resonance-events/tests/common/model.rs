//! Field model fixtures with explicit joint names and optional rest poses.
use resonance_content::field::ServiceMotion;
use resonance_events::{Animation, ModelResource, ResourceLibrary, animation::AnimationSource};
use std::sync::Arc;

pub fn named_model(names: impl IntoIterator<Item = impl Into<String>>) -> ModelResource {
    ModelResource {
        names: names.into_iter().map(Into::into).collect(),
        ..Default::default()
    }
}

pub fn skeleton(nodes: &[(&str, Option<u16>, [f32; 3])]) -> resonance_content::animation::Skeleton {
    use resonance_content::animation::{Bone, Skeleton, Transform};
    let bones = nodes
        .iter()
        .map(|&(name, parent, translation)| Bone {
            name: name.into(),
            parent,
            parent_transform: None,
            shadow_bounds: true,
            bind: Transform {
                translation,
                ..Default::default()
            },
        })
        .collect();
    Skeleton {
        bones: Arc::new(bones),
    }
}

pub fn skeletal_model(nodes: &[(&str, Option<u16>, [f32; 3])]) -> ModelResource {
    let mut model = named_model(nodes.iter().map(|node| node.0));
    model.attachments =
        Some(resonance_content::field::attachments::Inputs::new(skeleton(nodes)).unwrap());
    model
}

pub fn model(slots: impl IntoIterator<Item = u16>, duration_ticks: u32) -> ModelResource {
    ModelResource {
        clips: slots
            .into_iter()
            .map(|slot| (slot, duration_ticks))
            .collect(),
        ..Default::default()
    }
}

/// A service motion names both its actor's role and a clip in an external bank.
pub fn service(
    resources: &mut ResourceLibrary,
    actor_model: u32,
    role: ServiceMotion,
    bank: u32,
    slot: u16,
    duration: u32,
) {
    let motion = Animation {
        source: AnimationSource::Resource,
        ..Animation::new(bank, slot, duration, 0)
    };
    let actor = resources.models.entry(actor_model).or_default();
    Arc::make_mut(actor).service_motions.insert(role, motion);
    resources
        .animations
        .entry(bank)
        .or_default()
        .extend(model([slot], duration).clips);
}
