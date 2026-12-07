//! Startup owns a fixed set of real model bindings. Each mutable live material
//! is leased exclusively; encounter misses cannot expand the pool.
use super::*;
#[cfg(test)]
use resonance_content::requirements;
use std::collections::HashMap;

#[derive(Clone, PartialEq, Eq, Hash)]
struct Key {
    images: [Option<AssetId<Image>>; 4],
    state: crate::materials::SurfaceKey,
}
impl Key {
    fn new(surface: &TitleSurface) -> Self {
        Self {
            images: [
                &surface.color,
                &surface.sampling,
                &surface.multiply,
                &surface.toon_ramp,
            ]
            .map(|image| image.as_ref().map(Handle::id)),
            state: surface.into(),
        }
    }
}
pub(super) struct Slot {
    baseline: TitleSurface,
    handle: Handle<TitleSurface>,
}
#[derive(Default)]
struct Pool {
    entries: HashMap<Key, Vec<Lease>>,
    ready: bool,
    #[cfg(test)]
    hits: u64,
}
#[derive(Resource, Default, Clone)]
pub(crate) struct ResidentModels(Arc<Mutex<Pool>>);

/// Only the pool and the current owner retain a slot. Dropping a failed
/// preparation releases its lease without another lock or a return queue.
pub(super) type Lease = Arc<Slot>;
impl Slot {
    pub fn reset(&self, surfaces: &mut Assets<TitleSurface>) {
        if surfaces.get(&self.handle) != Some(&self.baseline)
            && let Some(mut surface) = surfaces.get_mut(&self.handle)
        {
            *surface = self.baseline.clone();
        }
    }
}

impl ResidentModels {
    /// Only startup can add slots. One binding per exact recipe is enough for
    /// its first live instance; simultaneous copies use encounter-owned assets.
    pub(super) fn warm(
        &self,
        recipe: TitleSurface,
        surfaces: &mut Assets<TitleSurface>,
    ) -> Option<Handle<TitleSurface>> {
        let mut pool = self.0.lock().unwrap();
        debug_assert!(!pool.ready);
        let slots = pool.entries.entry(Key::new(&recipe)).or_default();
        if slots.iter().any(|slot| slot.baseline == recipe) {
            return None;
        }
        let handle = surfaces.add(recipe.clone());
        slots.push(Arc::new(Slot {
            baseline: recipe,
            handle: handle.clone(),
        }));
        Some(handle)
    }

    pub(super) fn acquire(
        &self,
        recipe: &TitleSurface,
        surfaces: &mut Assets<TitleSurface>,
    ) -> Option<(Handle<TitleSurface>, Lease)> {
        let key = Key::new(recipe);
        let mut pool = self.0.lock().unwrap();
        if !pool.ready {
            return None;
        }
        let lease = pool
            .entries
            .get_mut(&key)?
            .iter_mut()
            .find_map(|slot| (Arc::get_mut(slot)?.baseline == *recipe).then(|| slot.clone()))?;
        #[cfg(test)]
        {
            pool.hits += 1;
        }
        drop(pool);
        // Normal retirement resets while the field is on screen. This also
        // handles failed preparations whose leases were released by Drop.
        lease.reset(surfaces);
        Some((lease.handle.clone(), lease))
    }

    pub(crate) fn finish_startup(&self) {
        self.0.lock().unwrap().ready = true;
    }
    pub(super) fn discard_startup(&self) {
        self.0.lock().unwrap().entries.clear();
    }
    pub(crate) fn len(&self) -> usize {
        self.0.lock().unwrap().entries.values().map(Vec::len).sum()
    }
    #[cfg(test)]
    pub(crate) fn hits(&self) -> u64 {
        self.0.lock().unwrap().hits
    }
    #[cfg(test)]
    pub(crate) fn check_returned(&self, surfaces: &Assets<TitleSurface>) -> Result<()> {
        let pool = self.0.lock().unwrap();
        for slot in pool.entries.values().flatten() {
            requirements! {
                "resident model binding still leased" => Arc::strong_count(slot) == 1;
                "resident model appearance was not reset" =>
                    surfaces.get(&slot.handle) == Some(&slot.baseline);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use resonance_content::observe;

    #[test]
    fn leases_are_exclusive_and_reset_all_mutable_appearance_state() {
        let resident = ResidentModels::default();
        let mut surfaces = Assets::default();
        let baseline = TitleSurface::default();
        let original = resident.warm(baseline.clone(), &mut surfaces).unwrap();
        assert!(resident.warm(baseline.clone(), &mut surfaces).is_none());
        assert!(resident.acquire(&baseline, &mut surfaces).is_none());
        resident.finish_startup();
        let (handle, lease) = resident.acquire(&baseline, &mut surfaces).unwrap();
        observe!(handle => original, resident.acquire(&baseline, &mut surfaces).is_none());
        let mut surface = surfaces.get_mut(&handle).unwrap();
        surface.tint = Vec4::ZERO;
        surface.uv_offsets = Vec4::ONE;
        surface.fog_range = Vec4::ONE;
        surface.field_light = Vec4::ONE;
        surface.ambient_scale = Vec3::ZERO;
        drop(surface);
        lease.reset(&mut surfaces);
        assert_eq!(surfaces.get(&handle), Some(&baseline));
        // A failed preparation can release through Drop without a reset.
        surfaces.get_mut(&handle).unwrap().red_channel = true;
        drop(lease);
        let (reused, lease) = resident.acquire(&baseline, &mut surfaces).unwrap();
        observe!(reused => original, surfaces.get(&reused) => Some(&baseline));
        let changed = TitleSurface {
            uv_offsets: Vec4::ONE,
            ..baseline
        };
        assert!(resident.acquire(&changed, &mut surfaces).is_none());
        assert_eq!(resident.len(), 1, "encounters cannot add slots");
        drop(lease);
    }
}
