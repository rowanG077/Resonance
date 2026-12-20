//! Shared row allocation and frame snapshots for retained material records.
use bevy::{
    prelude::Resource,
    render::{
        render_resource::{Buffer, BufferDescriptor, BufferUsages, ShaderType},
        renderer::{RenderDevice, RenderQueue},
    },
};
use std::{collections::BTreeMap, ops::Range, sync::Mutex};

const CAPACITY: u32 = 65_536;

#[derive(Default)]
pub(super) struct RecordBuffer<T> {
    pub buffer: Option<Buffer>,
    next: u32,
    free: Vec<u32>,
    pub pending: Mutex<BTreeMap<u32, T>>,
}
impl<T> RecordBuffer<T> {
    pub fn reserve(&mut self) -> u32 {
        self.free.pop().unwrap_or_else(|| {
            assert!(self.next < CAPACITY, "material record capacity exhausted");
            let row = self.next;
            self.next += 1;
            row
        })
    }

    pub fn allocate(&mut self, state: T) -> Option<u32> {
        self.buffer.as_ref()?;
        let row = self.reserve();
        self.pending.get_mut().unwrap().insert(row, state);
        Some(row)
    }

    pub fn release(&mut self, row: u32) {
        self.pending.get_mut().unwrap().remove(&row);
        self.free.push(row);
    }
}
impl<T: ShaderType> RecordBuffer<T> {
    pub fn initialize(&mut self, device: Option<&RenderDevice>, label: &str) {
        if let Some(device) =
            device.filter(|d| d.limits().max_storage_buffers_per_shader_stage >= 8)
        {
            assert_eq!(size_of::<T>(), T::min_size().get() as usize);
            self.buffer = Some(device.create_buffer(&BufferDescriptor {
                label: Some(label),
                size: T::min_size().get() * u64::from(CAPACITY),
                usage: BufferUsages::STORAGE | BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }));
        }
    }
}

#[derive(Default)]
pub(super) struct FrameWrites<T> {
    buffer: Option<Buffer>,
    rows: Vec<T>,
    pub ranges: Vec<Range<usize>>,
    updated: usize,
}

#[derive(Resource, Default)]
pub(crate) struct RecordStats {
    pub updated: usize,
    pub bytes: usize,
    pub uploads: usize,
}

impl<T: bytemuck::Pod + PartialEq> FrameWrites<T> {
    /// Snapshot the changed rows at extraction. The render world owns only
    /// the upload bytes and spans, so new main-world edits wait for next frame.
    pub fn extract(&mut self, source: &RecordBuffer<T>, max_gap: usize) {
        assert!(
            self.ranges.is_empty(),
            "previous material writes were not uploaded"
        );
        self.buffer = source.buffer.clone();
        let mut records = source.pending.lock().unwrap();
        let stride = size_of::<T>();
        let previous = self.rows.len();
        self.updated = 0;
        if let Some((&last, _)) = records.last_key_value() {
            self.rows
                .resize(previous.max(last as usize + 1), T::zeroed());
        }
        // Texture and pipeline changes often leave the shader inputs
        // untouched. Unchanged rows still cover gaps between sparse writes.
        for (&row, &state) in records.iter() {
            let index = row as usize;
            if index < previous && self.rows[index] == state {
                continue;
            }
            self.rows[index] = state;
            let start = index * stride;
            self.updated += 1;
            if let Some(range) = self.ranges.last_mut()
                && start - range.end <= max_gap
            {
                range.end = start + stride;
            } else {
                self.ranges.push(start..start + stride);
            }
        }
        records.clear();
    }

    pub fn upload(
        &mut self,
        queue: &RenderQueue,
        uploads: &mut crate::renderer::Uploads,
    ) -> RecordStats {
        let Some(buffer) = self.buffer.clone() else {
            return RecordStats::default();
        };
        let mut stats = RecordStats {
            updated: self.updated,
            ..Default::default()
        };
        let bytes = bytemuck::cast_slice(&self.rows);
        for range in self.ranges.drain(..) {
            stats.bytes += range.len();
            stats.uploads += 1;
            uploads.write(queue, &buffer, range.start as u64, &bytes[range]);
        }
        stats
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn coalesced_writes_preserve_unchanged_rows_and_bound_sparse_uploads() {
        for max_gap in [65_536, usize::MAX] {
            let mut frame = FrameWrites::default();
            let mut source = RecordBuffer::<u32>::default();
            let mut update = |frame: &mut FrameWrites<u32>, rows: &[(u32, u32)]| {
                source
                    .pending
                    .get_mut()
                    .unwrap()
                    .extend(rows.iter().copied());
                frame.ranges.clear();
                frame.extract(&source, max_gap);
                assert!(source.pending.get_mut().unwrap().is_empty());
            };
            update(&mut frame, &[(0, 1), (1, 2), (2, 3), (20_000, 4)]);
            if max_gap == usize::MAX {
                assert_eq!(frame.ranges.as_slice(), std::slice::from_ref(&(0..80_004)));
            } else {
                assert_eq!(frame.ranges, [0..12, 80_000..80_004]);
            }
            update(&mut frame, &[(0, 9), (2, 10)]);
            assert_eq!(frame.ranges.as_slice(), std::slice::from_ref(&(0..12)));
            let expected: Vec<u8> = [9u32, 2, 10]
                .into_iter()
                .flat_map(u32::to_le_bytes)
                .collect();
            assert_eq!(bytemuck::cast_slice::<_, u8>(&frame.rows)[..12], expected);
            update(&mut frame, &[(0, 9), (2, 10)]);
            assert_eq!(frame.updated, 0);
            assert!(frame.ranges.is_empty());
            update(&mut frame, &[(2, 11)]);
            assert_eq!(frame.ranges.as_slice(), std::slice::from_ref(&(8..12)));
            assert_eq!(
                bytemuck::cast_slice::<_, u8>(&frame.rows)[8..12],
                11u32.to_le_bytes()
            );
            update(&mut frame, &[]);
            assert!(frame.ranges.is_empty());
        }
    }

    #[test]
    fn extraction_keeps_a_snapshot_until_the_next_frame() {
        let mut source = RecordBuffer::<u32>::default();
        source.pending.get_mut().unwrap().insert(7, 17);
        let mut frame = FrameWrites::default();
        frame.extract(&source, usize::MAX);
        source.pending.get_mut().unwrap().insert(7, 23);
        assert_eq!(frame.updated, 1);
        assert_eq!(
            bytemuck::cast_slice::<_, u8>(&frame.rows)[28..32],
            17u32.to_le_bytes()
        );
        frame.ranges.clear();
        frame.extract(&source, usize::MAX);
        assert_eq!(
            bytemuck::cast_slice::<_, u8>(&frame.rows)[28..32],
            23u32.to_le_bytes()
        );
        assert!(source.pending.get_mut().unwrap().is_empty());
    }
}
