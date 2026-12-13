//! Not retail: CPU rock meshes for the `asteroids.mesh` key (`asteroids.rs`). One icosphere per variant, displaced by
//! seeded value noise and a few craters, then fitted to the unit cube. The surfaces material and Bevy's lighting draw
//! it. Nothing here reads a game file.

use bevy::math::ops;
use bevy::mesh::{Mesh, SphereKind, SphereMeshBuilder, VertexAttributeValues};
use bevy::prelude::*;

/// How an icosphere is carved. `variant` picks a different shape from the same settings.
#[derive(Clone, Copy, Debug)]
pub(super) struct RockCarve {
    pub seed: u32,
    pub lumpiness: f32,
    pub craters: u32,
    pub crater_depth: f32,
    pub subdiv: u32,
}

/// Triangles of Bevy's icosphere at `subdiv`: 20 faces times `(subdiv + 1)` squared.
#[cfg(test)]
pub(super) fn icosphere_triangles(subdiv: u32) -> usize {
    let n = subdiv as usize + 1;
    20 * n * n
}

/// A rock in the unit cube `[-1, 1]³`, with smooth normals, spherical UVs and tangents.
pub(super) fn build_rock(carve: RockCarve, variant: u32) -> Mesh {
    let seed = carve.seed.wrapping_add(variant.wrapping_mul(0x9E37_79B1));
    let mut mesh = SphereMeshBuilder::new(1.0, SphereKind::Ico { subdivisions: carve.subdiv }).build();
    let Some(VertexAttributeValues::Float32x3(src)) = mesh.attribute(Mesh::ATTRIBUTE_POSITION) else {
        return mesh;
    };
    let base: Vec<[f32; 3]> = src.clone();
    let craters = crater_list(seed, carve.craters, carve.crater_depth);
    let mut shaped = Vec::with_capacity(base.len());
    for p in &base {
        let radial = Vec3::from_array(*p).normalize_or(Vec3::Y);
        let n = fbm(radial, seed);
        let mut radius = (1.0 + (n * 2.0 - 1.0) * carve.lumpiness).clamp(0.45, 1.6);
        for crater in &craters {
            let along = radial.dot(crater.dir);
            if along <= crater.gate {
                continue;
            }
            let t = (along - crater.gate) / (1.0 - crater.gate);
            let fall = t * t * (3.0 - 2.0 * t);
            radius -= crater.depth * fall;
        }
        shaped.push((radial * radius.clamp(0.4, 1.7)).to_array());
    }
    fit_unit_cube(&mut shaped);
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, shaped);
    mesh.compute_normals();
    repair_normals(&mut mesh);
    if mesh.generate_tangents().is_err() {
        analytical_tangents(&mut mesh);
    }
    mesh
}

/// Axis-aligned bounds of a mesh's positions.
pub(super) fn bounds(mesh: &Mesh) -> Option<(Vec3, Vec3)> {
    let VertexAttributeValues::Float32x3(positions) = mesh.attribute(Mesh::ATTRIBUTE_POSITION)? else { return None };
    let mut min = Vec3::splat(f32::MAX);
    let mut max = Vec3::splat(f32::MIN);
    for p in positions {
        let v = Vec3::from_array(*p);
        min = min.min(v);
        max = max.max(v);
    }
    (min.x <= max.x).then_some((min, max))
}

/// `child`'s local transform composed with the map that sends the unit cube onto `min`..`max`.
/// The unit-cube corners land on that box, which is the original mesh's bounds in the same space.
pub(super) fn fit(child: Transform, min: Vec3, max: Vec3) -> Transform {
    let center = (min + max) * 0.5;
    let half = ((max - min) * 0.5).max(Vec3::splat(1e-4));
    child.mul_transform(Transform { translation: center, rotation: Quat::IDENTITY, scale: half })
}

/// Which shared variant a rock uses. A map id (`id >= 0`) is stable across launches; without one, the entity is.
/// Fragments keep their parent's id (`combat::asteroid`), so they share its shape and are scaled to their own bounds.
pub(super) fn variant(seed: u32, variants: u32, id: i64, entity: Entity) -> u32 {
    let variants = variants.max(1);
    let rock = if id >= 0 { id as u64 } else { entity.to_bits() };
    let mut x = (seed as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ rock;
    x ^= x >> 33;
    x = x.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    (x % variants as u64) as u32
}

#[cfg(test)]
pub(super) fn triangle_count(mesh: &Mesh) -> usize {
    mesh.indices().map(bevy::mesh::Indices::len).unwrap_or(0) / 3
}

struct Crater {
    dir: Vec3,
    /// Cosine of the angular radius. A direction inside the crater is above this.
    gate: f32,
    depth: f32,
}

fn crater_list(seed: u32, count: u32, depth: f32) -> Vec<Crater> {
    (0..count)
        .map(|i| {
            let dir = direction(i, seed);
            let angle = 0.28 + hash01(i, 3, 0, seed) * 0.38;
            let depth = depth * (0.55 + 0.45 * hash01(i, 4, 0, seed));
            Crater { dir, gate: ops::cos(angle), depth }
        })
        .collect()
}

fn direction(i: u32, seed: u32) -> Vec3 {
    let z = hash01(i, 1, 0, seed) * 2.0 - 1.0;
    let ring = (1.0 - z * z).max(0.0).sqrt();
    let theta = hash01(i, 2, 0, seed) * core::f32::consts::TAU;
    Vec3::new(ring * ops::cos(theta), ring * ops::sin(theta), z).normalize_or(Vec3::Y)
}

fn fbm(p: Vec3, seed: u32) -> f32 {
    lattice(p * 1.6, seed) * 0.7 + lattice(p * 3.3, seed.wrapping_add(101)) * 0.3
}

fn lattice(p: Vec3, seed: u32) -> f32 {
    let i = p.floor();
    let f = p - i;
    let u = f * f * (Vec3::splat(3.0) - f * 2.0);
    let (ix, iy, iz) = (i.x as i32, i.y as i32, i.z as i32);
    let h = |dx: i32, dy: i32, dz: i32| hash01(ix.wrapping_add(dx) as u32, iy.wrapping_add(dy) as u32, iz.wrapping_add(dz) as u32, seed);
    let lerp = |a: f32, b: f32, t: f32| a + (b - a) * t;
    let (x00, x10) = (lerp(h(0, 0, 0), h(1, 0, 0), u.x), lerp(h(0, 1, 0), h(1, 1, 0), u.x));
    let (x01, x11) = (lerp(h(0, 0, 1), h(1, 0, 1), u.x), lerp(h(0, 1, 1), h(1, 1, 1), u.x));
    lerp(lerp(x00, x10, u.y), lerp(x01, x11, u.y), u.z)
}

fn hash01(x: u32, y: u32, z: u32, seed: u32) -> f32 {
    let mut n = seed.wrapping_add(x.wrapping_mul(0x9E37_79B1)).wrapping_add(y.wrapping_mul(0x85EB_CA6B)).wrapping_add(z.wrapping_mul(0xC2B2_AE35));
    n ^= n >> 16;
    n = n.wrapping_mul(0x7FEB_352D);
    n ^= n >> 15;
    n = n.wrapping_mul(0x846C_A68B);
    n ^= n >> 16;
    (n & 0x00FF_FFFF) as f32 / 16_777_215.0
}

fn fit_unit_cube(positions: &mut [[f32; 3]]) {
    let mut min = Vec3::splat(f32::MAX);
    let mut max = Vec3::splat(f32::MIN);
    for p in positions.iter() {
        let v = Vec3::from_array(*p);
        min = min.min(v);
        max = max.max(v);
    }
    let center = (min + max) * 0.5;
    let half = ((max - min) * 0.5).max(Vec3::splat(1e-4));
    for p in positions {
        *p = ((Vec3::from_array(*p) - center) / half).to_array();
    }
}

fn repair_normals(mesh: &mut Mesh) {
    let Some(VertexAttributeValues::Float32x3(positions)) = mesh.attribute(Mesh::ATTRIBUTE_POSITION) else { return };
    let positions: Vec<[f32; 3]> = positions.clone();
    let Some(VertexAttributeValues::Float32x3(normals)) = mesh.attribute(Mesh::ATTRIBUTE_NORMAL) else { return };
    let fixed: Vec<[f32; 3]> = normals
        .iter()
        .zip(positions.iter())
        .map(|(n, p)| {
            let v = Vec3::from_array(*n);
            if v.is_finite() && v.length_squared() > 1e-8 { v.normalize().to_array() } else { Vec3::from_array(*p).normalize_or(Vec3::Y).to_array() }
        })
        .collect();
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, fixed);
}

fn analytical_tangents(mesh: &mut Mesh) {
    let Some(VertexAttributeValues::Float32x3(normals)) = mesh.attribute(Mesh::ATTRIBUTE_NORMAL) else { return };
    let tangents: Vec<[f32; 4]> = normals
        .iter()
        .map(|n| {
            let normal = Vec3::from_array(*n).normalize_or(Vec3::Y);
            let tangent = normal.cross(Vec3::Y).normalize_or(Vec3::X);
            [tangent.x, tangent.y, tangent.z, 1.0]
        })
        .collect();
    mesh.insert_attribute(Mesh::ATTRIBUTE_TANGENT, tangents);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> RockCarve {
        RockCarve { seed: 11, lumpiness: 0.2, craters: 4, crater_depth: 0.12, subdiv: 7 }
    }

    fn positions(mesh: &Mesh) -> Vec<[f32; 3]> {
        match mesh.attribute(Mesh::ATTRIBUTE_POSITION) {
            Some(VertexAttributeValues::Float32x3(p)) => p.clone(),
            _ => panic!("positions"),
        }
    }

    #[test]
    fn the_same_seed_builds_the_same_rock_and_another_variant_does_not() {
        let carve = sample();
        assert_eq!(positions(&build_rock(carve, 2)), positions(&build_rock(carve, 2)));
        assert_ne!(positions(&build_rock(carve, 2)), positions(&build_rock(carve, 5)));
        let other = RockCarve { seed: 99, ..carve };
        assert_ne!(positions(&build_rock(carve, 2)), positions(&build_rock(other, 2)));
    }

    #[test]
    fn normals_are_finite_unit_vectors_and_the_mesh_has_uvs_and_tangents() {
        let mesh = build_rock(sample(), 1);
        let Some(VertexAttributeValues::Float32x3(normals)) = mesh.attribute(Mesh::ATTRIBUTE_NORMAL) else { panic!("normals") };
        assert!(!normals.is_empty());
        for n in normals {
            let v = Vec3::from_array(*n);
            assert!(v.is_finite(), "{v:?}");
            assert!((v.length() - 1.0).abs() < 1e-3, "unit {v:?}");
        }
        assert!(matches!(mesh.attribute(Mesh::ATTRIBUTE_UV_0), Some(VertexAttributeValues::Float32x2(_))));
        assert!(matches!(mesh.attribute(Mesh::ATTRIBUTE_TANGENT), Some(VertexAttributeValues::Float32x4(_))));
    }

    #[test]
    fn the_rock_fills_the_unit_cube_so_a_child_transform_can_match_the_original_bounds() {
        let (min, max) = bounds(&build_rock(sample(), 0)).unwrap();
        assert!(min.abs_diff_eq(Vec3::splat(-1.0), 1e-4), "min {min:?}");
        assert!(max.abs_diff_eq(Vec3::ONE, 1e-4), "max {max:?}");
        let child = Transform::from_rotation(Quat::from_rotation_z(0.4)).with_scale(Vec3::splat(2.0));
        let fitted = fit(child, Vec3::new(-2.0, 0.0, -1.0), Vec3::new(2.0, 4.0, 1.0));
        let corner = fitted.transform_point(Vec3::new(-1.0, -1.0, -1.0));
        let expect = child.transform_point(Vec3::new(-2.0, 0.0, -1.0));
        assert!(corner.abs_diff_eq(expect, 1e-4), "unit corner {corner:?} vs original corner {expect:?}");
        let opposite = fitted.transform_point(Vec3::ONE);
        assert!(opposite.abs_diff_eq(child.transform_point(Vec3::new(2.0, 4.0, 1.0)), 1e-4));
    }

    #[test]
    fn triangle_count_stays_inside_the_budget() {
        assert_eq!((icosphere_triangles(4), icosphere_triangles(7), icosphere_triangles(9)), (500, 1280, 2000));
        let mesh = build_rock(sample(), 0);
        let n = triangle_count(&mesh);
        assert_eq!(n, icosphere_triangles(7));
        assert!((500..=2000).contains(&n), "{n}");
        assert_eq!(triangle_count(&build_rock(RockCarve { subdiv: 4, ..sample() }, 0)), 500);
        assert_eq!(triangle_count(&build_rock(RockCarve { subdiv: 9, ..sample() }, 0)), 2000);
    }
}
