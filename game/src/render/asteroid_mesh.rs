//! Not retail: CPU rock meshes for the `asteroids.mesh` key (`asteroids.rs`). One icosphere per variant, cut by fracture
//! planes, ridged noise and craters, then fitted to the unit cube. Each triangle gets a flat outward normal and a planar
//! UV on its facing axis, so the colour texture is not stretched the way a sphere's longitude is. The surfaces material
//! and Bevy's lighting draw it. Nothing here reads a game file.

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

/// A rock in the unit cube `[-1, 1]³`. Normals are flat and face outward. UVs are a planar projection per triangle.
pub(super) fn build_rock(carve: RockCarve, variant: u32) -> Mesh {
    let seed = carve.seed.wrapping_add(variant.wrapping_mul(0x9E37_79B1));
    let mut mesh = SphereMeshBuilder::new(1.0, SphereKind::Ico { subdivisions: carve.subdiv }).build();
    let Some(VertexAttributeValues::Float32x3(src)) = mesh.attribute(Mesh::ATTRIBUTE_POSITION) else {
        return mesh;
    };
    let base: Vec<[f32; 3]> = src.clone();
    let indices = indices_u32(&mesh);
    let craters = crater_list(seed, carve.craters, carve.crater_depth);
    let mut shaped = Vec::with_capacity(base.len());
    for p in &base {
        let radial = Vec3::from_array(*p).normalize_or(Vec3::Y);
        let n = fbm(radial, seed);
        let ridge = 1.0 - (fbm(radial * 2.4, seed.wrapping_add(7)) * 2.0 - 1.0).abs();
        let radius = (1.0 + ((n * 0.55 + ridge * 0.45) * 2.0 - 1.0) * carve.lumpiness).clamp(0.5, 1.55);
        shaped.push((radial * radius).to_array());
    }
    for p in &mut shaped {
        *p = fracture(Vec3::from_array(*p), seed).to_array();
    }
    for p in &mut shaped {
        let mut pos = Vec3::from_array(*p);
        let dir = pos.normalize_or(Vec3::Y);
        for crater in &craters {
            let along = dir.dot(crater.dir);
            if along <= crater.gate {
                continue;
            }
            let t = ((along - crater.gate) / (1.0 - crater.gate)).clamp(0.0, 1.0);
            let s = t * t * (3.0 - 2.0 * t);
            pos -= dir * (crater.depth * s * s);
        }
        if pos.length_squared() < 0.16 {
            pos = dir * 0.4;
        }
        *p = pos.to_array();
    }
    fit_unit_cube(&mut shaped);
    facet(&mut mesh, &shaped, &indices);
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
            let angle = 0.55 + hash01(i, 3, 0, seed) * 0.4;
            let depth = depth * (0.8 + 0.2 * hash01(i, 4, 0, seed));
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

/// Flat cuts. Each plane shaves whatever sticks past it, so the outline is a faceted rock rather than a lumpy ball.
fn fracture(pos: Vec3, seed: u32) -> Vec3 {
    let mut p = pos;
    for i in 0..6 {
        let n = direction(i + 40, seed);
        let offset = 0.55 + hash01(i, 9, 1, seed) * 0.22;
        let along = p.dot(n);
        if along > offset {
            p -= n * (along - offset);
        }
    }
    p
}

fn indices_u32(mesh: &Mesh) -> Vec<u32> {
    match mesh.indices() {
        Some(bevy::mesh::Indices::U32(ix)) => ix.clone(),
        Some(bevy::mesh::Indices::U16(ix)) => ix.iter().copied().map(u32::from).collect(),
        None => Vec::new(),
    }
}

/// One vertex per corner, so a triangle can have its own planar UV and a single outward normal.
fn facet(mesh: &mut Mesh, positions: &[[f32; 3]], indices: &[u32]) {
    let mut out_pos = Vec::with_capacity(indices.len());
    let mut normals = Vec::with_capacity(indices.len());
    let mut uvs = Vec::with_capacity(indices.len());
    let mut tangents = Vec::with_capacity(indices.len());
    let mut out_ix = Vec::with_capacity(indices.len());
    for (tri, corner) in indices.chunks(3).enumerate() {
        if corner.len() < 3 {
            break;
        }
        let (a, b, c) = (Vec3::from_array(positions[corner[0] as usize]), Vec3::from_array(positions[corner[1] as usize]), Vec3::from_array(positions[corner[2] as usize]));
        let centroid = (a + b + c) / 3.0;
        let mut normal = (b - a).cross(c - a);
        if normal.dot(centroid) < 0.0 {
            normal = -normal;
        }
        normal = normal.normalize_or(centroid.normalize_or(Vec3::Y));
        let (axis_u, axis_v, tangent) = planar_axes(normal);
        let w = if tangent.cross(axis_v).dot(normal) >= 0.0 { 1.0 } else { -1.0 };
        for (k, p) in [a, b, c].into_iter().enumerate() {
            out_pos.push(p.to_array());
            normals.push(normal.to_array());
            uvs.push([p.dot(axis_u) * 0.5 + 0.5, p.dot(axis_v) * 0.5 + 0.5]);
            tangents.push([tangent.x, tangent.y, tangent.z, w]);
            out_ix.push((tri * 3 + k) as u32);
        }
    }
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, out_pos);
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, normals);
    mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, uvs);
    mesh.insert_attribute(Mesh::ATTRIBUTE_TANGENT, tangents);
    mesh.insert_indices(bevy::mesh::Indices::U32(out_ix));
}

/// The two axes of a planar UV, and the 3D direction of increasing U. The dropped axis is the normal's strongest one.
fn planar_axes(normal: Vec3) -> (Vec3, Vec3, Vec3) {
    let a = normal.abs();
    if a.x >= a.y && a.x >= a.z {
        (Vec3::Y, Vec3::Z, Vec3::Y)
    } else if a.y >= a.z {
        (Vec3::X, Vec3::Z, Vec3::X)
    } else {
        (Vec3::X, Vec3::Y, Vec3::X)
    }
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
        let positions = positions(&mesh);
        let Some(VertexAttributeValues::Float32x3(normals)) = mesh.attribute(Mesh::ATTRIBUTE_NORMAL) else { panic!("normals") };
        let ix = super::indices_u32(&mesh);
        let mut outward = 0.0;
        let mut faces = 0.0;
        for tri in ix.chunks(3) {
            let (a, b, c) = (Vec3::from_array(positions[tri[0] as usize]), Vec3::from_array(positions[tri[1] as usize]), Vec3::from_array(positions[tri[2] as usize]));
            let n = Vec3::from_array(normals[tri[0] as usize]);
            let dot = n.dot((a + b + c) / 3.0);
            assert!(dot > -0.05, "a face points inward: {dot}");
            outward += dot;
            faces += 1.0;
        }
        assert!(outward / faces > 0.35, "normals face out of the rock on average");
    }

    #[test]
    fn planar_uvs_do_not_stretch_a_triangle_far_from_its_neighbours() {
        let mesh = build_rock(sample(), 1);
        let positions = positions(&mesh);
        let uvs = match mesh.attribute(Mesh::ATTRIBUTE_UV_0) {
            Some(VertexAttributeValues::Float32x2(uvs)) => uvs,
            _ => panic!("uvs"),
        };
        let ix = super::indices_u32(&mesh);
        let mut ratios = Vec::new();
        for tri in ix.chunks(3) {
            let (a, b, c) = (Vec3::from_array(positions[tri[0] as usize]), Vec3::from_array(positions[tri[1] as usize]), Vec3::from_array(positions[tri[2] as usize]));
            let world = (b - a).cross(c - a).length() * 0.5;
            if world < 1e-6 {
                continue;
            }
            let (ua, ub, uc) = (Vec2::from_array(uvs[tri[0] as usize]), Vec2::from_array(uvs[tri[1] as usize]), Vec2::from_array(uvs[tri[2] as usize]));
            let uv_area = (ub - ua).perp_dot(uc - ua).abs() * 0.5;
            assert!(ua.is_finite() && ub.is_finite() && uc.is_finite());
            ratios.push(uv_area / world);
        }
        assert!(ratios.len() > 100, "enough faces to judge stretch");
        ratios.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let mid = ratios[ratios.len() / 2];
        let (min, max) = (ratios[0], ratios[ratios.len() - 1]);
        assert!(mid > 1e-4, "the texture covers the rock");
        assert!(min / mid > 0.35, "tightest triangle {min} vs median {mid}");
        assert!(max / mid < 2.5, "most stretched triangle {max} vs median {mid}");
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
