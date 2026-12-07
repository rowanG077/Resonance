//! Sampler variants share one uploaded texture while keeping independent views.
use super::*;
use bevy::{
    asset::{RenderAssetUsages, StrongHandle},
    image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor},
    render::{
        Render, RenderApp, RenderSystems,
        render_asset::{ExtractedAssets, RenderAssets, prepare_assets},
        render_resource::{Sampler, TextureViewDescriptor},
        renderer::RenderDevice,
        texture::GpuImage,
    },
};
#[cfg(test)]
use resonance_content::observe;
use std::{
    collections::{HashMap, HashSet},
    sync::{Mutex, Weak},
};

#[derive(Resource, Default, Clone)]
pub(crate) struct SampledImages(Arc<Mutex<Registry>>);

type SamplerKey = (TextureWrap, TextureWrap, bool, bool, bool);
#[derive(Default)]
struct Registry {
    entries: HashMap<AssetId<Image>, View>,
    sources: HashMap<AssetId<Image>, Vec<AssetId<Image>>>,
    hits: u64,
    misses: u64,
    added: Vec<AssetId<Image>>,
}
impl Registry {
    fn insert(&mut self, id: AssetId<Image>, view: View) {
        self.sources.entry(view.source.id()).or_default().push(id);
        self.entries.insert(id, view);
        self.added.push(id);
    }
    fn remove(&mut self, id: AssetId<Image>) -> Option<View> {
        let view = self.entries.remove(&id)?;
        let source = view.source.id();
        if let Some(variants) = self.sources.get_mut(&source) {
            variants.retain(|v| *v != id);
            if variants.is_empty() {
                self.sources.remove(&source);
            }
        }
        Some(view)
    }
}
#[derive(Resource, Default)]
struct ViewUpdates {
    sources: HashSet<AssetId<Image>>,
    removed: HashSet<AssetId<Image>>,
    pending: HashSet<AssetId<Image>>,
}
struct View {
    key: SamplerKey,
    source: Handle<Image>,
    handle: Weak<StrongHandle>,
    view: TextureViewDescriptor<'static>,
    sampler: ImageSamplerDescriptor,
}

pub(crate) fn install(app: &mut App) {
    app.init_resource::<SampledImages>();
    let views = app.world().resource::<SampledImages>().clone();
    if let Some(render) = app.get_sub_app_mut(RenderApp) {
        render
            .insert_resource(views)
            .init_resource::<ViewUpdates>()
            .add_systems(
                Render,
                (
                    track_source_changes
                        .in_set(RenderSystems::PrepareAssets)
                        .before(prepare_assets::<GpuImage>),
                    prepare_views
                        .in_set(RenderSystems::PrepareAssets)
                        .after(prepare_assets::<GpuImage>),
                ),
            );
    }
}

// Capture IDs before Bevy consumes the extraction lists. GPU upload budgeting
// may delay a source; its dependent views stay pending until it becomes ready.
fn track_source_changes(
    extracted: Res<ExtractedAssets<GpuImage>>,
    mut updates: ResMut<ViewUpdates>,
) {
    updates
        .sources
        .extend(extracted.extracted.iter().map(|(id, _)| *id));
    // Includes Unused events for MAIN_WORLD-only sampler aliases as well.
    updates.removed.extend(extracted.removed.iter().copied());
}

fn prepare_views(
    views: Res<SampledImages>,
    mut images: ResMut<RenderAssets<GpuImage>>,
    device: Res<RenderDevice>,
    mut updates: ResMut<ViewUpdates>,
    mut samplers: Local<Vec<(ImageSamplerDescriptor, Sampler)>>,
) {
    profile_span!("sampler views");
    let mut views = views.0.lock().unwrap();
    let ViewUpdates {
        sources,
        removed,
        pending,
    } = &mut *updates;
    if device.is_changed() {
        samplers.clear();
        pending.extend(views.entries.keys().copied());
    }
    for id in removed.drain() {
        if views.remove(id).is_some() {
            images.remove(id);
        }
        pending.remove(&id);
    }
    pending.extend(views.added.drain(..));
    for source in sources.drain() {
        if let Some(variants) = views.sources.get(&source) {
            pending.extend(variants.iter().copied());
        }
    }
    // The ordinary steady frame performs no image-table scan or GPU lookups.
    pending.retain(|id| {
        let Some(view) = views.entries.get(id) else {
            return false;
        };
        if view.handle.strong_count() == 0 {
            return false;
        }
        let Some(source) = images.get(&view.source) else {
            return true;
        };
        if images
            .get(*id)
            .is_some_and(|image| image.texture.id() == source.texture.id())
        {
            return false;
        }
        let texture = source.texture.clone();
        let texture_descriptor = source.texture_descriptor.clone();
        let texture_view = texture.create_view(&view.view);
        // Samplers describe filtering, not image storage. Share their GPU
        // identity across textures so bindless tables can reuse the same slot.
        let sampler = if let Some((_, sampler)) = samplers
            .iter()
            .find(|(descriptor, _)| descriptor == &view.sampler)
        {
            sampler.clone()
        } else {
            let sampler = device.create_sampler(&view.sampler.as_wgpu());
            samplers.push((view.sampler.clone(), sampler.clone()));
            sampler
        };
        images.insert(
            *id,
            GpuImage {
                texture,
                texture_view,
                sampler,
                texture_descriptor,
                texture_view_descriptor: Some(view.view.clone()),
                had_data: false,
            },
        );
        false
    });
}

impl SampledImages {
    pub(crate) fn stats(&self) -> (u64, u64) {
        let registry = self.0.lock().unwrap();
        (registry.hits, registry.misses)
    }

    #[cfg(test)]
    pub(crate) fn retained_for(
        &self,
        sources: impl Iterator<Item = AssetId<Image>>,
    ) -> Vec<Handle<Image>> {
        let registry = self.0.lock().unwrap();
        sources
            .collect::<HashSet<_>>()
            .into_iter()
            .filter_map(|id| registry.sources.get(&id))
            .flatten()
            .filter_map(|id| registry.entries[id].handle.upgrade().map(Handle::Strong))
            .collect()
    }
    #[cfg(test)]
    pub(crate) fn prune(&self) {
        let mut views = self.0.lock().unwrap();
        let retired: Vec<_> = views
            .entries
            .iter()
            .filter_map(|(&id, view)| (view.handle.strong_count() == 0).then_some(id))
            .collect();
        for id in retired {
            views.remove(id);
        }
    }

    /// The render world's source-to-view index is also the sampler cache.
    /// Palette slots and animated UV scales do not affect a GPU sampler.
    pub(crate) fn sample(
        &self,
        images: &mut Assets<Image>,
        handle: &Handle<Image>,
        binding: &TextureBinding,
    ) -> Handle<Image> {
        let key = (
            binding.wrap_u,
            binding.wrap_v,
            binding.nearest_min,
            binding.nearest_mag,
            binding.mipmapped,
        );
        let mut views = self.0.lock().unwrap();
        if let Some(cached) = views
            .sources
            .get(&handle.id())
            .into_iter()
            .flatten()
            .find_map(|id| {
                let view = &views.entries[id];
                if view.key == key {
                    view.handle.upgrade()
                } else {
                    None
                }
            })
        {
            views.hits += 1;
            return Handle::Strong(cached);
        }
        views.misses += 1;
        // A sampler variant needs metadata and a GPU view, never another copy
        // of the pixels. The render system aliases the original GPU texture.
        let source = images.get(handle).expect("loaded texture");
        // Only materials selecting mip filtering may sample authored mip levels.
        let mut view = source.texture_view_descriptor.clone().unwrap_or_default();
        view.base_mip_level = 0;
        view.mip_level_count = (!binding.mipmapped).then_some(1);
        let wrap = |mode| match mode {
            TextureWrap::Clamp => ImageAddressMode::ClampToEdge,
            TextureWrap::Repeat => ImageAddressMode::Repeat,
            TextureWrap::Mirror => ImageAddressMode::MirrorRepeat,
        };
        let filter = |nearest| {
            if nearest {
                ImageFilterMode::Nearest
            } else {
                ImageFilterMode::Linear
            }
        };
        let sampler = ImageSamplerDescriptor {
            address_mode_u: wrap(binding.wrap_u),
            address_mode_v: wrap(binding.wrap_v),
            min_filter: filter(binding.nearest_min),
            mag_filter: filter(binding.nearest_mag),
            mipmap_filter: ImageFilterMode::Linear,
            ..ImageSamplerDescriptor::linear()
        };
        let derived = images.add(Image {
            data: None,
            data_order: source.data_order,
            texture_descriptor: source.texture_descriptor.clone(),
            texture_view_descriptor: Some(view.clone()),
            asset_usage: RenderAssetUsages::MAIN_WORLD,
            sampler: ImageSampler::Descriptor(sampler.clone()),
            copy_on_resize: false,
        });
        if let Handle::Strong(strong) = &derived {
            views.insert(
                derived.id(),
                View {
                    key,
                    source: handle.clone(),
                    handle: Arc::downgrade(strong),
                    view,
                    sampler,
                },
            );
        }
        derived
    }
}

#[cfg(test)]
pub(super) fn clamped() -> TextureBinding {
    TextureBinding {
        texture: 0,
        wrap_u: TextureWrap::Clamp,
        wrap_v: TextureWrap::Clamp,
        nearest_min: false,
        nearest_mag: false,
        mipmapped: false,
        scale: TextureBinding::unscaled(),
    }
}

#[cfg(test)]
pub(super) fn mipped_image() -> Image {
    use bevy::{
        image::ToExtents,
        render::render_resource::{TextureDimension, TextureFormat},
    };
    let mut image = Image::new_fill(
        UVec2::splat(2).to_extents(),
        TextureDimension::D2,
        &[255, 0, 0, 255],
        TextureFormat::Rgba8Unorm,
        default(),
    );
    image.texture_descriptor.mip_level_count = 2;
    image.data.as_mut().unwrap().extend([0, 255, 0, 255]);
    image
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::gpu;
    use bevy::{ecs::system::SystemState, render::render_asset::RenderAsset};

    type Uploaded = RenderAssets<GpuImage>;
    type Changes = ExtractedAssets<GpuImage>;

    #[test]
    #[ignore = "requires a GPU; verifies sampler views share the source texture and release retired bindings"]
    fn sampler_views_share_gpu_storage_and_retire_independently() -> anyhow::Result<()> {
        let mut app = gpu::app(wgpu::Features::empty());
        crate::test_support::finish_app(&mut app)?;
        let world = app.sub_app_mut(RenderApp).world_mut();
        // Run only the sampler initialization needed for isolated uploads.
        world.init_resource::<bevy::render::render_resource::DefaultImageSampler>();
        let source = mipped_image();
        let mut params = SystemState::<<GpuImage as RenderAsset>::Param>::new(world);
        let mut params = params.get(world).unwrap();
        let [first, replacement, second_upload] = std::array::from_fn(|_| {
            GpuImage::prepare_asset(source.clone(), AssetId::default(), &mut params, None).unwrap()
        });
        let mut images = Assets::<Image>::default();
        let second_source = images.add(source.clone());
        let source = images.add(source);
        let cache = SampledImages::default();
        let binding = clamped();
        let a = cache.sample(&mut images, &source, &binding);
        let same_sampler = cache.sample(&mut images, &second_source, &binding);
        let b = cache.sample(
            &mut images,
            &source,
            &TextureBinding {
                wrap_u: TextureWrap::Repeat,
                mipmapped: true,
                ..binding
            },
        );
        world.insert_resource(cache.clone());
        world.init_resource::<Uploaded>();
        world
            .resource_mut::<Uploaded>()
            .insert(second_source.id(), second_upload);
        world.init_resource::<ViewUpdates>();
        world.init_resource::<Changes>();
        let mut schedule = bevy::ecs::schedule::Schedule::default();
        schedule.add_systems((track_source_changes, prepare_views).chain());
        schedule.run(world);
        // A source can be delayed by the GPU upload budget. Its new aliases
        // must become ready later without another extraction event.
        let gpu = world.resource::<Uploaded>();
        observe! {"waiting for source";
            gpu.get(&a).is_none();
            gpu.get(&b).is_none();
            world.resource::<ViewUpdates>().pending.len()=>2;
        }
        world.resource_mut::<Uploaded>().insert(source.id(), first);
        schedule.run(world);
        assert!(world.resource::<ViewUpdates>().pending.is_empty());
        {
            let gpu = world.resource::<Uploaded>();
            let source = gpu.get(&source).unwrap();
            let a = gpu.get(&a).unwrap();
            let b = gpu.get(&b).unwrap();
            observe!(source.texture.id() => a.texture.id(), source.texture.id() => b.texture.id());
            assert_ne!(a.texture_view.id(), b.texture_view.id());
            assert_ne!(a.sampler.id(), b.sampler.id());
            let other = gpu.get(&same_sampler).unwrap();
            assert_ne!(a.texture.id(), other.texture.id());
            observe!(
                a.sampler.id() => other.sampler.id(),
                a.texture_view_descriptor.as_ref().unwrap().mip_level_count => Some(1),
                b.texture_view_descriptor.as_ref().unwrap().mip_level_count => None,
            );
        }
        let gpu = |world: &World, handle: &Handle<Image>| {
            let image = world.resource::<Uploaded>().get(handle).unwrap();
            (image.texture.id(), image.texture_view.id())
        };
        let unrelated_view = gpu(world, &same_sampler).1;
        world
            .resource_mut::<Uploaded>()
            .insert(source.id(), replacement);
        world
            .resource_mut::<Changes>()
            .extracted
            .push((source.id(), Image::default()));
        schedule.run(world);
        observe!(
            world.resource::<ViewUpdates>().pending.is_empty(),
            gpu(world,&same_sampler).1=>unrelated_view,
            gpu(world,&source).0=>gpu(world,&b).0,
        );
        world.resource_mut::<Changes>().extracted.clear();
        let retired = a.id();
        let other_retired = same_sampler.id();
        drop(a);
        drop(same_sampler);
        world
            .resource_mut::<Changes>()
            .removed
            .extend([retired, other_retired]);
        schedule.run(world);
        let images = world.resource::<Uploaded>();
        observe!(
            images.get(retired).is_none(),
            images.get(&b).is_some(),
            images.get(&source).is_some()
        );
        let views = cache.0.lock().unwrap();
        assert_eq!(views.entries.len(), 1);
        assert_eq!(views.entries.get(&b.id()).unwrap().source.id(), source.id());
        Ok(())
    }
}
