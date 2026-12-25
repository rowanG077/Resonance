//! Native package sections and field collision meshes.
use crate::dol;
use anyhow::{Result, ensure};
use resonance_content::field::{
    CollisionGroup, collision_mesh,
    document::{Collision, Key},
};
use std::path::Path;
use symphonia_constants::FieldId;

pub(crate) fn optional_section(bytes: &[u8], index: usize) -> Result<Option<&[u8]>> {
    let count = dol::u32(bytes, 0)? as usize;
    ensure!(
        count > index && count <= bytes.len().saturating_sub(4) / 4,
        "invalid field section table"
    );
    let table_end = 4 + count * 4;
    let (offsets, _) = bytes[4..table_end].as_chunks::<4>();
    let start = u32::from_be_bytes(offsets[index]) as usize;
    if start == 0 {
        return Ok(None);
    }
    ensure!(
        start >= table_end && start < bytes.len(),
        "invalid field section offset"
    );
    let end = offsets
        .iter()
        .map(|&offset| u32::from_be_bytes(offset) as usize)
        .filter(|&at| at > start && at <= bytes.len())
        .min()
        .unwrap_or(bytes.len());
    Ok(Some(&bytes[start..end]))
}

pub fn field_name(id: usize) -> String {
    u16::try_from(id)
        .ok()
        .and_then(|raw| FieldId::try_from(raw).ok())
        .and_then(FieldId::resource_name)
        .map(str::to_owned)
        .unwrap_or_else(|| format!("field-{id:04}"))
}

/// Field, world and actor collision tables differ only in source byte order.
pub fn decode_collision_groups(
    bytes: &[u8],
    short_indices: bool,
    word: impl Fn(&[u8], usize) -> Result<u32>,
    half: impl Fn(&[u8], usize) -> Result<u16>,
) -> Result<Vec<CollisionGroup>> {
    // Actor packages use short triangle indices even when the first header
    // word is nonzero. Field ground/region sections encode that choice there.
    let compact = !short_indices && word(bytes, 0)? != 0;
    let (header, stride, index_bytes, count) = if compact {
        (4, 16, 1, word(bytes, 0)? as usize)
    } else {
        (8, 20, 2, word(bytes, 4)? as usize)
    };
    ensure!(
        count <= bytes.len().saturating_sub(header) / stride,
        "truncated field collision groups"
    );
    let table_end = header + count * stride;
    let mut groups = Vec::with_capacity(count);
    for index in 0..count {
        let at = header + index * stride;
        let vertex_count = half(bytes, at)? as usize;
        let triangle_count = half(bytes, at + 2)? as usize;
        let vertices_at = word(bytes, at + 4)? as usize;
        let triangles_at = word(bytes, at + 8)? as usize;
        ensure!(
            vertices_at >= table_end
                && vertices_at
                    .checked_add(vertex_count * 12)
                    .is_some_and(|end| end <= bytes.len())
                && triangles_at >= table_end
                && triangles_at
                    .checked_add(triangle_count * 3 * index_bytes)
                    .is_some_and(|end| end <= bytes.len()),
            "field collision geometry exceeds source"
        );
        let vertices = (0..vertex_count)
            .map(|vertex| {
                let at = vertices_at + vertex * 12;
                Ok([
                    f32::from_bits(word(bytes, at)?),
                    f32::from_bits(word(bytes, at + 4)?),
                    f32::from_bits(word(bytes, at + 8)?),
                ])
            })
            .collect::<Result<Vec<_>>>()?;
        let triangles = (0..triangle_count)
            .map(|triangle| {
                let at = triangles_at + triangle * 3 * index_bytes;
                if compact {
                    Ok([bytes[at] as u16, bytes[at + 1] as u16, bytes[at + 2] as u16])
                } else {
                    Ok([half(bytes, at)?, half(bytes, at + 2)?, half(bytes, at + 4)?])
                }
            })
            .collect::<Result<Vec<_>>>()?;
        let group = CollisionGroup {
            surface: word(bytes, at + 12)?,
            vertices,
            triangles,
        };
        group.validate()?;
        groups.push(group);
    }
    Ok(groups)
}

fn collision_path(owner: &Key, collision: &Collision) -> Option<String> {
    collision
        .ground
        .iter()
        .chain(&collision.regions)
        .any(|group| !group.triangles.is_empty())
        .then(|| format!("{owner}/collision.glb"))
}

/// Empty collision tables do not own a GLB or a reference in the field entry.
pub fn write_collision(
    library: &Path,
    owner: &Key,
    collision: &Collision,
) -> Result<Option<String>> {
    let path = collision_path(owner, collision);
    if let Some(path) = &path {
        crate::output::write(&library.join(path), &collision_mesh::encode(collision)?)?;
    }
    Ok(path)
}
