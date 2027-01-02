//! Small, view-local lights derived from the artwork that is being displayed.
//! Never advance a clock here. A held battle frame keeps its camera's lights,
//! and replacing field artwork also retires the corresponding light sources.
use bevy::{ecs::system::SystemParam, prelude::*};

pub(crate) fn enhanced(options: Option<&crate::RunOptions>) -> bool {
    !options.is_some_and(|options| options.classic_lighting)
}

/// Keep full contact at ground level, then diffuse the footprint with altitude.
pub(crate) fn contact_strength(lift: f32, radius: f32) -> f32 {
    let reach = 2. * radius.max(1.);
    reach / (reach + lift.max(0.))
}

// Match NativeEnvironment in native_frame.wesl. Fog and the count precede the array.
const CAPACITY: usize = 32;
pub(crate) const ENVIRONMENT_BYTES: usize = 32 + size_of::<[LocalLight; CAPACITY]>();

#[derive(Clone, Copy, Default, bytemuck::Pod, bytemuck::Zeroable)]
#[repr(C)]
struct LocalLight {
    position_radius: Vec4,
    radiance: Vec4,
}

impl LocalLight {
    fn score(self) -> f32 {
        // Favor sources with both a bright core and an appreciable footprint.
        self.radiance.truncate().max_element() * self.position_radius.w.sqrt()
    }
}

#[derive(Component, Clone, Copy, Default)]
pub(crate) struct Lights {
    entries: [LocalLight; CAPACITY],
    count: usize,
}

impl Lights {
    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.count
    }

    pub(crate) fn push(&mut self, position: Vec3, radius: f32, color: Vec3, intensity: f32) {
        if !position.is_finite()
            || !color.is_finite()
            || !radius.is_finite()
            || !intensity.is_finite()
            || radius <= 0.
            || intensity <= 0.
        {
            return;
        }
        let energy = color.clamp(Vec3::ZERO, Vec3::ONE) * intensity.min(2.);
        if energy.max_element() < 1. / 255. {
            return;
        }
        let light = LocalLight {
            position_radius: position.extend(radius),
            radiance: energy.extend(0.),
        };
        // A fire or spell can consist of dozens of overlapping sprites. Keep
        // the brightest representative instead of adding energy per particle.
        let mut weakest = 0;
        for (i, entry) in self.entries[..self.count].iter().enumerate() {
            let separation = 0.35 * radius.min(entry.position_radius.w);
            if position.distance_squared(entry.position_radius.truncate()) < separation * separation
            {
                if light.score() > entry.score() {
                    self.entries[i] = light;
                }
                return;
            }
            if entry.score() < self.entries[weakest].score() {
                weakest = i;
            }
        }
        if self.count < CAPACITY {
            self.entries[self.count] = light;
            self.count += 1;
        } else if light.score() > self.entries[weakest].score() {
            self.entries[weakest] = light;
        }
    }

    /// Layout of NativeEnvironment after its two fog fields in native_frame.wesl.
    pub(crate) fn write(&self, environment: &mut [u8]) {
        environment[28..32].copy_from_slice(&(self.count as u32).to_ne_bytes());
        let bytes = bytemuck::cast_slice(&self.entries[..self.count]);
        environment[32..32 + bytes.len()].copy_from_slice(bytes);
    }
}

type FieldViews = Or<(
    With<crate::FieldCamera>,
    With<crate::field_view::water::ReflectionCamera>,
)>;

#[derive(SystemParam)]
pub(crate) struct Sources<'w, 's> {
    options: Option<Res<'w, crate::RunOptions>>,
    field: Option<Res<'w, crate::field_effects::Artwork>>,
    field_views: Query<'w, 's, (), FieldViews>,
    battle_views: Query<'w, 's, &'static Lights>,
}

impl Sources<'_, '_> {
    /// Unrelated views (menus, portraits, the shadow map) never inherit a
    /// live scene's lighting, even when they share the same render target.
    pub(crate) fn for_camera(&self, camera: Entity) -> Option<Lights> {
        if !enhanced(self.options.as_deref()) {
            return None;
        }
        if self.field_views.contains(camera) {
            // The same camera also projects overworld shadows while no
            // field effects are loaded.
            return Some(
                self.field
                    .as_ref()
                    .map_or_else(Lights::default, |art| art.lights),
            );
        }
        self.battle_views.get(camera).ok().copied()
    }
}

#[test]
fn local_lights_merge_overlaps_and_keep_the_strongest_when_full() {
    let mut lights = Lights::default();
    lights.push(Vec3::NAN, 10., Vec3::ONE, 1.);
    lights.push(Vec3::ZERO, 10., Vec3::ONE, 0.);
    assert_eq!(lights.len(), 0);
    lights.push(Vec3::ZERO, 10., Vec3::ONE, 0.1);
    lights.push(Vec3::X, 10., Vec3::Y, 1.);
    assert_eq!(lights.len(), 1);
    for i in 1..=CAPACITY {
        let intensity = 0.5 + 0.5 * i as f32 / CAPACITY as f32;
        lights.push(Vec3::X * (i as f32 * 10.), 10., Vec3::ONE, intensity);
    }

    let mut slot = [0xaa; ENVIRONMENT_BYTES + 16];
    lights.write(&mut slot);
    assert_eq!(slot[..28], [0xaa; 28]);
    assert_eq!(slot[28..32], (CAPACITY as u32).to_ne_bytes());
    // The brighter flame replaces the first. The last source displaces the weakest.
    assert_eq!(slot[32..48], bytemuck::bytes_of(&[1., 0., 0., 10f32])[..]);
    assert_eq!(slot[48..64], bytemuck::bytes_of(&[0., 1., 0., 0f32])[..]);
    assert_eq!(slot[64..68], (CAPACITY as f32 * 10.).to_ne_bytes());
    assert_eq!(slot[ENVIRONMENT_BYTES..], [0xaa; 16]);
}
