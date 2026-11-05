//! Pixel coverage for translucent sliced frames, independent of scene depth.
use super::{Batch, layer};
use anyhow::{Result, ensure};
use resonance_content::font::DialogueArt;
use std::sync::Arc;

#[cfg(test)]
#[path = "field_ui_coverage_gpu_tests.rs"]
mod gpu_tests;

const LIMIT: usize = 64;

// WGSL uniform layout: vec4<u32> count followed by 64 three-vec4 quads.
const HEADER: usize = size_of::<[u32; 4]>();
const _: () = assert!(size_of::<Quad>() == 48);
impl super::Surface {
    pub(crate) const COVERAGE_BYTES: usize = HEADER + LIMIT * size_of::<Quad>();

    pub(crate) fn native_coverage(&self, bytes: &mut Vec<u8>) -> bool {
        let quads = self.coverage.active();
        if quads.is_empty() {
            return false;
        }
        let end = bytes.len() + Self::COVERAGE_BYTES;
        bytes.extend_from_slice(bytemuck::bytes_of(&[quads.len() as u32, 0, 0, 0]));
        bytes.extend_from_slice(bytemuck::cast_slice(quads));
        bytes.resize(end, 0);
        true
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
struct Quad {
    rect: [f32; 4],
    uv: [f32; 4],
    // Atlas index and the vertex alpha after the window's opening opacity.
    properties: [f32; 4],
}

/// Each window owns one quad list. Its layers only need different prefix lengths.
#[derive(Clone, Debug, Default)]
pub(super) struct Coverage {
    count: usize,
    quads: Arc<[Quad]>,
}
impl PartialEq for Coverage {
    fn eq(&self, other: &Self) -> bool {
        self.active() == other.active()
    }
}
impl Coverage {
    fn active(&self) -> &[Quad] {
        &self.quads[..self.count]
    }

    /// One front-to-back pass. Each sliced layer masks the ones below it.
    /// Record prefix lengths so inactive layers need no copies of the quad table.
    pub(super) fn masks(
        batches: &[Batch; layer::TEXTURES.len()],
        art: &DialogueArt,
        opening: bool,
    ) -> Result<impl Fn(usize) -> Self + use<>> {
        let mut all = Vec::new();
        let mut counts = [0; layer::TOP_FRAME];
        for i in (layer::BEVEL..=layer::TOP_FRAME).rev() {
            // The bevel occludes the backing with solid pixels, independent
            // of the window's chosen fill pattern.
            let atlas = if i == layer::BEVEL {
                2
            } else {
                layer::TEXTURES[i]
            };
            Self::append(&mut all, &batches[i], art, atlas, opening)?;
            counts[i - 1] = all.len();
        }
        let quads: Arc<[Quad]> = all.into();
        Ok(
            move |index| match counts.get(index).copied().unwrap_or_default() {
                0 => Self::default(),
                count => Self {
                    count,
                    quads: quads.clone(),
                },
            },
        )
    }

    fn append(
        quads: &mut Vec<Quad>,
        batch: &Batch,
        art: &DialogueArt,
        atlas: usize,
        opening: bool,
    ) -> Result<()> {
        let texture = &art.textures[atlas];
        for first in (0..batch.positions.len()).step_by(4) {
            let a = batch.positions[first];
            let b = batch.positions[first + 2];
            if a[0] == b[0] || a[1] == b[1] {
                continue;
            }
            ensure!(
                quads.len() < LIMIT,
                "dialogue frame exceeds coverage budget"
            );
            let uv0 = batch.uv[first];
            let uv1 = batch.uv[first + 2];
            let alpha = batch.colors[first][3];
            let alpha = if opening {
                (alpha * 128.).trunc() / 255.
            } else {
                alpha
            };
            let [sx, sy] = art.layout.scale;
            quads.push(Quad {
                rect: [
                    a[0] * sx + 320.,
                    240. - a[1] * sy,
                    b[0] * sx + 320.,
                    240. - b[1] * sy,
                ],
                uv: [
                    uv0[0] / texture.width as f32,
                    uv0[1] / texture.height as f32,
                    uv1[0] / texture.width as f32,
                    uv1[1] / texture.height as f32,
                ],
                properties: [atlas as f32, alpha, 0., 0.],
            });
        }
        Ok(())
    }
}
