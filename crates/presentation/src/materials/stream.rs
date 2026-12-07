//! Title and world materials share one extraction and upload schedule.
//! Their uniform layouts and coalescing policies remain independent.
use super::record_buffer::{FrameWrites, RecordBuffer, RecordStats};
use super::world::WorldUniform;
use super::*;
use bevy::platform::collections::{HashMap, HashSet};
use bevy::render::{
    Extract, ExtractSchedule, Render, RenderApp,
    render_resource::Buffer,
    renderer::{RenderDevice, RenderQueue},
};
#[derive(Resource, Default)]
struct Frame {
    title: FrameWrites<SurfaceUniform>,
    world: FrameWrites<WorldUniform>,
}
const MAX_UPLOAD_GAP: usize = 65_536;
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct SurfacePublication;

/// Image leases stay with the asset. A published entry carries the exact
/// draw material and the most recent uniform, even while the draw is hidden.
struct Entry {
    state: SurfaceUniform,
    material: crate::native::Material,
    row: Option<u32>,
    dirty: bool,
}
#[derive(Resource, Default)]
pub(crate) struct Records {
    storage: RecordBuffer<SurfaceUniform>,
    entries: HashMap<AssetId<TitleSurface>, Entry>,
    pub(super) world: RecordBuffer<WorldUniform>,
    pub(super) owners: HashMap<AssetId<WorldSurface>, u32>,
}
impl Records {
    pub(crate) fn buffers(&self) -> (Option<Buffer>, Option<Buffer>) {
        (self.storage.buffer.clone(), self.world.buffer.clone())
    }

    /// Resolve a visible draw's record, writing a deferred state change.
    pub(crate) fn native(
        &mut self,
        id: AssetId<TitleSurface>,
    ) -> Option<(u32, crate::native::Material)> {
        let entry = self.entries.get_mut(&id)?;
        let row = entry.row?;
        if entry.dirty {
            self.storage
                .pending
                .get_mut()
                .unwrap()
                .insert(row, entry.state.clone());
            entry.dirty = false;
        }
        Some((row, entry.material))
    }
}
pub(super) fn install(app: &mut App) {
    app.init_resource::<super::GeometryMesh>()
        .init_resource::<Records>()
        .add_systems(Startup, initialize)
        .add_systems(PreUpdate, reclaim)
        // CPU mutations have emitted their source asset events. Publish
        // records before extraction, including same-frame births.
        .add_systems(Last, publish.in_set(SurfacePublication));
    if let Some(render) = app.get_sub_app_mut(RenderApp) {
        render
            .init_resource::<Frame>()
            .init_resource::<RecordStats>()
            .add_systems(ExtractSchedule, extract)
            .add_systems(Render, upload.in_set(crate::renderer::FrameUploads));
    }
}
fn initialize(device: Option<Res<RenderDevice>>, mut records: ResMut<Records>) {
    records
        .storage
        .initialize(device.as_deref(), "title material records");
    records
        .world
        .initialize(device.as_deref(), "world material endpoints");
}

fn reclaim(mut events: MessageReader<AssetEvent<WorldSurface>>, mut records: ResMut<Records>) {
    for event in events.read() {
        if let AssetEvent::Removed { id } = *event
            && let Some(row) = records.owners.remove(&id)
        {
            records.world.release(row);
        }
    }
}

fn publish(
    mut events: MessageReader<AssetEvent<TitleSurface>>,
    sources: Res<Assets<TitleSurface>>,
    mut records: ResMut<Records>,
    mut changed: Local<HashSet<AssetId<TitleSurface>>>,
) {
    for event in events.read() {
        match *event {
            AssetEvent::Added { id } | AssetEvent::Modified { id } => {
                changed.insert(id);
            }
            AssetEvent::Unused { id } | AssetEvent::Removed { id } => {
                changed.remove(&id);
                if let Some(entry) = records.entries.remove(&id)
                    && let Some(row) = entry.row
                {
                    records.storage.release(row);
                }
            }
            _ => {}
        }
    }
    for id in changed.drain() {
        let Some(source) = sources.get(id) else {
            continue;
        };
        let state = SurfaceUniform::from(source);
        let material = source.into();
        if let Some(entry) = records.entries.get_mut(&id) {
            if entry.state != state {
                entry.dirty = entry.row.is_some();
                entry.state = state;
            }
            entry.material = material;
            continue;
        }
        let row = records.storage.allocate(state.clone());
        records.entries.insert(
            id,
            Entry {
                state,
                material,
                row,
                dirty: false,
            },
        );
    }
}
fn extract(source: Extract<Res<Records>>, mut frame: ResMut<Frame>) {
    frame.title.extract(&source.storage);
    frame.world.extract(&source.world);
}

fn upload(
    mut frame: ResMut<Frame>,
    queue: Res<RenderQueue>,
    mut uploads: ResMut<crate::renderer::Uploads>,
    mut stats: ResMut<RecordStats>,
) {
    *stats = frame.title.upload(&queue, &mut uploads, MAX_UPLOAD_GAP);
    // Retain a single upload spanning all changed world rows.
    frame.world.upload(&queue, &mut uploads, usize::MAX);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TestApp;

    fn published(row: u32) -> (World, AssetId<TitleSurface>) {
        let mut world = World::new();
        world.init_resource::<Assets<TitleSurface>>();
        world.init_resource::<Records>();
        world.init_resource::<Messages<AssetEvent<TitleSurface>>>();
        let id = TestApp::add_asset(&mut world, TitleSurface::default()).id();
        world.write_message(AssetEvent::<TitleSurface>::Added { id });
        world.run_once(publish);
        // Exercise the storage path without a GPU.
        let mut records = world.edit_resource::<Records>();
        for _ in 0..=row {
            records.storage.rows.allocate();
        }
        records.entries.get_mut(&id).unwrap().row = Some(row);
        (world, id)
    }

    #[test]
    fn hidden_material_changes_catch_up_when_first_drawn() {
        let (mut world, id) = published(7);
        for tint in [Vec4::ZERO, Vec4::splat(0.5)] {
            world
                .edit_resource::<Assets<TitleSurface>>()
                .get_mut(id)
                .unwrap()
                .tint = tint;
            world.write_message(AssetEvent::<TitleSurface>::Modified { id });
            world.run_once(publish);
            let records = world.read_resource::<Records>();
            assert!(records.storage.pending.lock().unwrap().is_empty());
        }
        let mut records = world.edit_resource::<Records>();
        let expected = TitleSurface {
            tint: Vec4::splat(0.5),
            ..default()
        };
        resonance_content::observe! { "first visible material";
            records.native(id).unwrap().0 => 7;
            records.storage.pending.get_mut().unwrap().remove(&7) => Some(SurfaceUniform::from(&expected));
            !records.entries[&id].dirty;
        }
    }
    #[test]
    fn removed_surfaces_free_their_rows() {
        let (mut world, id) = published(2);
        world
            .edit_resource::<Records>()
            .entries
            .get_mut(&id)
            .unwrap()
            .dirty = true;
        world.edit_resource::<Assets<TitleSurface>>().remove(id);
        world.write_message(AssetEvent::<TitleSurface>::Removed { id });
        world.run_once(publish);
        let mut records = world.edit_resource::<Records>();
        assert!(records.entries.is_empty());
        assert_eq!(records.storage.rows.allocate(), 2);
        assert_eq!(records.storage.rows.allocate(), 3);
    }
}
