//! Frame-coherent dynamic triangles, independent of Mesh asset preparation.
//! Surface and UI triangles each use a fixed packed layout.
use std::sync::atomic::{AtomicU64, Ordering};

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct GeometryVertex {
    pub position: [f32; 4],
    pub normal: [f32; 4],
    pub uv: [f32; 4],
    pub color: [f32; 4],
}

/// Distinguish successive contents even if a different canvas or stream
/// reuses the same range of the frame arena.
pub(crate) fn geometry_revision() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

/// An immutable frame snapshot with reusable storage. Unchanged ordered sources
/// keep their bytes; render uploads compare the same revisions before copying.
#[derive(Default)]
pub(crate) struct GeometryFrame<T> {
    pub vertices: Vec<T>,
    pub sources: Vec<(u64, std::ops::Range<u32>)>,
    pub copied_vertices: usize,
    used: usize,
}
impl<T: Default> GeometryFrame<T> {
    /// Write only changed ranges, leaving later, unchanged draws in place.
    pub fn append<const N: usize>(
        &mut self,
        revision: u64,
        vertices: impl ExactSizeIterator<Item = [T; N]>,
    ) -> std::ops::Range<u32> {
        let count = N * vertices.len();
        let start = self.sources[..self.used]
            .last()
            .map_or(0, |(_, range)| range.end);
        let range = start..start + count as u32;
        let source = (revision, range.clone());
        if self.sources.get(self.used) != Some(&source) {
            self.copied_vertices += count;
            let end = range.end as usize;
            if end > self.vertices.len() {
                self.vertices.resize_with(end, T::default);
            }
            let slots = self.vertices[start as usize..end].as_chunks_mut::<N>().0;
            for (slot, group) in slots.iter_mut().zip(vertices) {
                *slot = group;
            }
            if self.used < self.sources.len() {
                self.sources[self.used] = source;
            } else {
                self.sources.push(source);
            }
        }
        self.used += 1;
        range
    }
    pub fn begin(&mut self) {
        self.used = 0;
        self.copied_vertices = 0;
    }
    pub fn finish(&mut self) {
        self.sources.truncate(self.used);
        self.vertices.truncate(
            self.sources
                .last()
                .map_or(0, |(_, range)| range.end as usize),
        );
    }
}
