use super::*;
use bevy::image::{ImageFilterMode, ImageSampler};
use resonance_content::observe;

#[test]
fn encounter_retention_keeps_only_selected_sources_and_reuses_uploaded_samplers() {
    let mut images = Assets::<Image>::default();
    let a = images.add(Image::default());
    let b = images.add(Image::default());
    let binding = sampled::clamped();
    let cache = SampledImages::default();
    let next_encounter = cache.clone();
    let sampled_a = cache.sample(&mut images, &a, &binding);
    let sampled_b = cache.sample(&mut images, &b, &binding);
    assert_eq!(next_encounter.stats(), (0, 2));
    let old_a = sampled_a.id();
    let old_b = sampled_b.id();
    let retained = cache.retained_for(std::iter::once(a.id()));
    observe!(retained.len() => 1, retained[0].id() => old_a);
    drop(sampled_a);
    drop(sampled_b);
    next_encounter.prune();
    let next_a = next_encounter.sample(&mut images, &a, &binding);
    let next_b = next_encounter.sample(&mut images, &b, &binding);
    assert_eq!(next_a.id(), old_a);
    assert_ne!(next_b.id(), old_b);
    assert_eq!(
        cache.sample(&mut images, &b, &binding),
        next_b,
        "samplers created through a clone must be shared with the original owner"
    );
    observe!(cache.stats() => (2, 3), next_encounter.stats() => cache.stats());
}

#[test]
fn bindings_share_images_but_distinct_samplers_and_retired_fields_do_not() {
    let mut images = Assets::<Image>::default();
    let original = sampled::mipped_image();
    let source = images.add(original.clone());
    let cache = SampledImages::default();
    let mut binding = sampled::clamped();
    let first = cache.sample(&mut images, &source, &binding);
    let next = cache.sample(&mut images, &source, &binding);
    observe!(
        first.id() => next.id(),
        images.get(&source).unwrap().texture_view_descriptor.is_none(),
    );

    binding.mipmapped = true;
    let mipped = cache.sample(&mut images, &source, &binding);
    assert_ne!(first.id(), mipped.id());
    for (sample, levels) in [(&first, Some(1)), (&mipped, None)] {
        let derived = images.get(sample).unwrap();
        let view = derived.texture_view_descriptor.as_ref().unwrap();
        let ImageSampler::Descriptor(sampler) = &derived.sampler else {
            panic!("material sampler must be explicit");
        };
        observe! {format_args!("sample levels {levels:?}");
            derived.texture_descriptor.mip_level_count => 2;
            (view.base_mip_level,view.mip_level_count) => (0,levels);
            derived.data.is_none();
            images.get(&source).unwrap().data => original.data;
            sampler.mipmap_filter => ImageFilterMode::Linear;
        }
    }
    binding.wrap_u = TextureWrap::Repeat;
    let distinct = cache.sample(&mut images, &source, &binding);
    assert_ne!(first.id(), distinct.id());
    let retired = distinct.id();
    drop(distinct);
    let fresh = cache.sample(&mut images, &source, &binding);
    assert_ne!(
        retired,
        fresh.id(),
        "weak cache must release retired bindings"
    );
    assert_eq!(cache.stats(), (1, 4));
}
