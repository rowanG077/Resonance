//! World collision uses ordinary GLB meshes with surface and order properties.
use crate::prelude::*;
use crate::{field::CollisionGroup, overworld::TerrainSurface};
use serde_json::json;

pub fn encode(groups: &[CollisionGroup]) -> Result<Vec<u8>> {
    for group in groups {
        TerrainSurface::from_index(group.surface)?;
    }
    crate::collision_mesh::encode(groups.iter().enumerate().map(|(order, group)| {
        (
            group,
            format!(
                "{}-{}",
                TerrainSurface::from_index(group.surface).unwrap().name(),
                order + 1
            ),
            json!({"surface":TerrainSurface::from_index(group.surface).unwrap()}),
        )
    }))
}

pub fn decode(bytes: &[u8]) -> Result<Vec<CollisionGroup>> {
    crate::collision_mesh::decode(bytes, "surface")?
        .into_iter()
        .map(|(properties, mut group)| {
            let surface: TerrainSurface = serde_json::from_value(properties["surface"].clone())
                .context("invalid world collision surface")?;
            group.surface = surface.index() as u32;
            Ok(group)
        })
        .collect()
}

#[derive(Debug, Clone, Copy)]
pub struct Surface {
    pub kind: TerrainSurface,
    pub height: f32,
    pub normal: [f32; 3],
}

#[derive(Debug, Clone, Copy, serde::Serialize)]
pub struct Face {
    pub points: [[f32; 3]; 3],
    pub surface: TerrainSurface,
}
impl Face {
    pub fn contains(self, point: [f32; 3]) -> bool {
        // Original queries accept only upward winding and include shared edges.
        let [a, b, c] = self.points;
        if (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]) <= 0. {
            return false;
        }
        (0..3).all(|i| {
            let a = self.points[i];
            let b = self.points[(i + 1) % 3];
            (b[0] - a[0]) * (point[1] - a[1]) >= (b[1] - a[1]) * (point[0] - a[0])
        })
    }
    fn normal(self) -> [f32; 3] {
        let [a, b, c] = self.points.map(|p| p.map(f64::from));
        let u: [f64; 3] = std::array::from_fn(|i| b[i] - a[i]);
        let v: [f64; 3] = std::array::from_fn(|i| c[i] - a[i]);
        let normal = [
            u[1] * v[2] - u[2] * v[1],
            u[2] * v[0] - u[0] * v[2],
            u[0] * v[1] - u[1] * v[0],
        ];
        let length = normal.iter().map(|v| v * v).sum::<f64>().sqrt();
        normal.map(|v| (v / length) as f32)
    }
    pub fn correction(self, point: [f32; 3]) -> f32 {
        let n = self.normal().map(f64::from);
        let distance = (0..3)
            .map(|i| n[i] * (f64::from(self.points[0][i]) - f64::from(point[i])))
            .sum::<f64>();
        (n[2] * distance / n.iter().map(|v| v * v).sum::<f64>()) as f32
    }
    pub fn ground(self, point: [f32; 3]) -> Surface {
        let normal = self.normal();
        let height = self.points[0][2]
            - (normal[0] * (point[0] - self.points[0][0])
                + normal[1] * (point[1] - self.points[0][1]))
                / normal[2];
        Surface {
            kind: self.surface,
            height,
            normal,
        }
    }
}

/// A prepared terrain tile. No file or resource discovery occurs during queries.
#[derive(Debug, Clone, serde::Serialize)]
pub struct Mesh(Arc<[Face]>);
impl Mesh {
    pub fn faces(&self) -> &[Face] {
        &self.0
    }

    pub fn new(groups: &[CollisionGroup]) -> Result<Self> {
        let mut faces = Vec::new();
        for group in groups {
            group.validate()?;
            let surface = TerrainSurface::from_index(group.surface)?;
            for triangle in &group.triangles {
                let points = triangle.map(|i| group.vertices[usize::from(i)]);
                let [a, b, c] = points;
                // The broad phase excludes faces whose horizontal vertices all
                // coincide. Retain other faces, including downward faces, since
                // they still occupy slots in the source's 2048-face budget.
                if a[..2] != b[..2] || b[..2] != c[..2] {
                    faces.push(Face { points, surface });
                }
            }
        }
        Ok(Self(faces.into()))
    }
}

#[cfg(test)]
mod tests;
