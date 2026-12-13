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
    /// Faces whose normals differ by less than this (degrees) share a smoothed normal. Sharper edges stay.
    pub crease: f32,
    /// How far cap interiors may leave the cut plane, as a share of the piece. 0 leaves the cap flat. The rim stays.
    pub fracture_roughness: f32,
    /// Noise frequency for that displacement. Ignored while `fracture_roughness` is 0.
    pub fracture_scale: f32,
}

/// Triangles of Bevy's icosphere at `subdiv`: 20 faces times `(subdiv + 1)` squared.
#[cfg(test)]
pub(super) fn icosphere_triangles(subdiv: u32) -> usize {
    let n = subdiv as usize + 1;
    20 * n * n
}

/// A rock in the unit cube `[-1, 1]³`. UVs are a planar projection per triangle. Normals are smoothed across edges
/// shallower than `crease`, and left sharp past it.
pub(super) fn build_rock(carve: RockCarve, variant: u32) -> Mesh {
    let (mut mesh, shaped, indices) = carved(&carve, variant);
    facet(&mut mesh, &shaped, &indices, crease_cos(carve.crease), usize::MAX, Vec3::Y);
    mesh
}

/// One piece of `build_rock(carve, variant)`, the side of a plane through that rock. Fitted to the unit cube again
/// so a fragment's own bounds can scale it. The same inputs always build the same piece.
pub(super) fn build_shard(carve: RockCarve, variant: u32, slot: u32) -> (Mesh, u32, Mesh) {
    let (mut mesh, shaped, indices) = carved(&carve, variant);
    let (n, d) = shard_plane(slot);
    let (mut piece, mut piece_ix, cap_from) = clip(&shaped, &indices, n, d);
    if piece_ix.len() < 3 {
        piece.clone_from(&shaped);
        facet(&mut mesh, &piece, &indices, crease_cos(carve.crease), usize::MAX, -n);
        return (mesh, 0, Mesh::new(bevy::mesh::PrimitiveTopology::TriangleList, bevy::asset::RenderAssetUsages::default()));
    }
    fit_unit_cube(&mut piece);
    // Interiors only. The rim vertices are the shell's cut edge, so the cap stays shut.
    roughen_cap(&mut piece, &mut piece_ix, cap_from, -n, carve.seed.wrapping_add(slot.wrapping_mul(0x9e37_79b1)), carve.fracture_roughness, carve.fracture_scale);
    let caps = (piece_ix.len() / 3).saturating_sub(cap_from) as u32;
    let glow = cap_sheet(&piece, &piece_ix, cap_from);
    facet(&mut mesh, &piece, &piece_ix, crease_cos(carve.crease), cap_from, -n);
    (mesh, caps, glow)
}

/// Push each cap triangle's centre off the cut plane. Corner positions are unchanged, so the loop stays on the rim.
pub(super) fn roughen_cap(positions: &mut Vec<[f32; 3]>, indices: &mut Vec<u32>, cap_from: usize, outward: Vec3, seed: u32, roughness: f32, freq: f32) {
    if roughness <= 1e-5 || cap_from >= indices.len() / 3 {
        return;
    }
    let n = outward.normalize_or(Vec3::Y);
    let start = cap_from * 3;
    let cap: Vec<u32> = indices[start..].to_vec();
    indices.truncate(start);
    let freq = freq.max(0.1);
    for tri in cap.chunks(3) {
        let (ia, ib, ic) = (tri[0], tri[1], tri[2]);
        let (a, b, c) = (Vec3::from_array(positions[ia as usize]), Vec3::from_array(positions[ib as usize]), Vec3::from_array(positions[ic as usize]));
        let centre = (a + b + c) / 3.0;
        let q = centre * freq;
        let h = super::beams::hash(seed ^ q.x.to_bits() ^ q.y.to_bits().rotate_left(7), q.z.to_bits() ^ seed.rotate_left(3));
        let p = centre + n * roughness * (h * 2.0 - 1.0);
        let ip = positions.len() as u32;
        positions.push(p.to_array());
        indices.extend([ia, ib, ip, ib, ic, ip, ic, ia, ip]);
    }
}

/// The cap alone, in the same space as the shard, with vertex colour 1 on the rim and lower inside.
fn cap_sheet(positions: &[[f32; 3]], indices: &[u32], cap_from: usize) -> Mesh {
    let start = cap_from.saturating_mul(3).min(indices.len());
    let mut map: std::collections::HashMap<u32, u32> = std::collections::HashMap::new();
    let mut pos = Vec::new();
    let mut col = Vec::new();
    let mut ix = Vec::new();
    let shell: std::collections::HashSet<(i32, i32, i32)> = indices[..start].iter().map(|&i| quant_key(positions[i as usize])).collect();
    for &i in &indices[start..] {
        let slot = *map.entry(i).or_insert_with(|| {
            let p = positions[i as usize];
            let heat = if shell.contains(&quant_key(p)) { 1.0 } else { 0.4 };
            pos.push(p);
            col.push([heat, heat * 0.55, heat * 0.2, 1.0]);
            pos.len() as u32 - 1
        });
        ix.push(slot);
    }
    Mesh::new(bevy::mesh::PrimitiveTopology::TriangleList, bevy::asset::RenderAssetUsages::default())
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, pos)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0, 0.0, 1.0]; col.len()])
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, col)
        .with_inserted_indices(bevy::mesh::Indices::U32(ix))
}

fn quant_key(p: [f32; 3]) -> (i32, i32, i32) {
    ((p[0] * 512.0).round() as i32, (p[1] * 512.0).round() as i32, (p[2] * 512.0).round() as i32)
}

/// `mesh` is in the unit cube. Returns a copy whose vertices fill `min`..`max`, so the asteroid entity's transform can stay put.
pub(super) fn bake_into(mesh: &Mesh, min: Vec3, max: Vec3) -> Mesh {
    let mut out = mesh.clone();
    let center = (min + max) * 0.5;
    let half = ((max - min) * 0.5).max(Vec3::splat(1e-4));
    if let Some(VertexAttributeValues::Float32x3(pos)) = out.attribute(Mesh::ATTRIBUTE_POSITION) {
        let next: Vec<[f32; 3]> = pos.iter().map(|p| (center + half * Vec3::from_array(*p)).to_array()).collect();
        out.insert_attribute(Mesh::ATTRIBUTE_POSITION, next);
    }
    if let Some(VertexAttributeValues::Float32x3(ns)) = out.attribute(Mesh::ATTRIBUTE_NORMAL) {
        let next: Vec<[f32; 3]> = ns
            .iter()
            .map(|n| {
                let v = Vec3::new(n[0] / half.x, n[1] / half.y, n[2] / half.z);
                v.normalize_or(Vec3::Y).to_array()
            })
            .collect();
        out.insert_attribute(Mesh::ATTRIBUTE_NORMAL, next);
    }
    out
}

fn carved(carve: &RockCarve, variant: u32) -> (Mesh, Vec<[f32; 3]>, Vec<u32>) {
    let seed = carve.seed.wrapping_add(variant.wrapping_mul(0x9E37_79B1));
    let mesh = SphereMeshBuilder::new(1.0, SphereKind::Ico { subdivisions: carve.subdiv }).build();
    let Some(VertexAttributeValues::Float32x3(src)) = mesh.attribute(Mesh::ATTRIBUTE_POSITION) else {
        return (mesh, Vec::new(), Vec::new());
    };
    let base: Vec<[f32; 3]> = src.clone();
    let indices = indices_u32(&mesh);
    let craters = crater_list(seed, carve.craters, carve.crater_depth);
    let mut shaped = Vec::with_capacity(base.len());
    for p in &base {
        let radial = Vec3::from_array(*p).normalize_or(Vec3::Y);
        let n = fbm(radial, seed);
        let ridge = 1.0 - (fbm(radial * 2.4, seed.wrapping_add(7)) * 2.0 - 1.0).abs();
        let radius = (1.0 + ((n * 0.85 + ridge * 0.15) * 2.0 - 1.0) * carve.lumpiness).clamp(0.5, 1.55);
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
    (mesh, shaped, indices)
}

fn crease_cos(degrees: f32) -> f32 {
    ops::cos(degrees.clamp(0.0, 90.0) * core::f32::consts::PI / 180.0)
}

/// The cut for breakup slot `slot`. The kept side is the way that fragment leaves.
fn shard_plane(slot: u32) -> (Vec3, f32) {
    let n = match slot % 6 {
        0 => Vec3::X,
        1 => Vec3::NEG_X,
        2 => Vec3::NEG_Z,
        3 => Vec3::Z,
        4 => Vec3::Y,
        _ => Vec3::NEG_Y,
    };
    (n, -0.08 + (slot % 3) as f32 * 0.06)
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

/// A direction for a cosmetic chip, stable for `(i, seed)`.
pub(super) fn chip_dir(i: u32, seed: u32) -> Vec3 {
    direction(i + 80, seed)
}

/// A soft round alpha stamp for the dust puff. Generated here: no game texture, and a hard quad would read as a card.
pub(super) fn puff_image() -> Image {
    use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
    const N: u32 = 32;
    let mut data = vec![0u8; (N * N * 4) as usize];
    for y in 0..N {
        for x in 0..N {
            let u = (x as f32 + 0.5) / N as f32 * 2.0 - 1.0;
            let v = (y as f32 + 0.5) / N as f32 * 2.0 - 1.0;
            let fall = (1.0 - (u * u + v * v).sqrt()).clamp(0.0, 1.0);
            // A wide, nearly opaque centre. The squared falloff from before faded out before it cleared the flash.
            let i = ((y * N + x) * 4) as usize;
            data[i] = 210;
            data[i + 1] = 190;
            data[i + 2] = 165;
            data[i + 3] = (fall * 230.0) as u8;
        }
    }
    let mut image = Image::new(
        Extent3d { width: N, height: N, depth_or_array_layers: 1 },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8UnormSrgb,
        bevy::asset::RenderAssetUsages::default(),
    );
    // Nearest filtering turns this stamp into a grid of squares over the explosion core. Blend stays smooth.
    image.sampler = bevy::image::ImageSampler::linear();
    image
}

/// One camera-facing quad for the dust puff. Not a collider, and not a faceted sphere.
pub(super) fn puff_quad() -> Mesh {
    Mesh::new(bevy::mesh::PrimitiveTopology::TriangleList, bevy::asset::RenderAssetUsages::default())
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, vec![[-0.5, -0.5, 0.0], [0.5, -0.5, 0.0], [0.5, 0.5, 0.0], [-0.5, 0.5, 0.0]])
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0, 0.0, -1.0]; 4])
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, vec![[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]])
        .with_inserted_indices(bevy::mesh::Indices::U32(vec![0, 1, 2, 0, 2, 3]))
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

/// Soft cuts. Past the plane the vertex is pulled most of the way back, with a smooth shoulder instead of a knife edge.
fn fracture(pos: Vec3, seed: u32) -> Vec3 {
    let mut p = pos;
    for i in 0..6 {
        let n = direction(i + 40, seed);
        let offset = 0.62 + hash01(i, 9, 1, seed) * 0.18;
        let along = p.dot(n);
        if along > offset {
            let excess = along - offset;
            let t = (excess / 0.35).clamp(0.0, 1.0);
            let fall = t * t * (3.0 - 2.0 * t);
            p -= n * excess * (0.42 + 0.38 * fall);
        }
    }
    p
}

/// Keep the side `dot(p, n) >= d`, and close the cut with a cap. `cap_from` is the first cap triangle.
fn clip(positions: &[[f32; 3]], indices: &[u32], n: Vec3, d: f32) -> (Vec<[f32; 3]>, Vec<u32>, usize) {
    let side = |p: Vec3| p.dot(n) - d;
    let cross = |a: Vec3, b: Vec3, sa: f32, sb: f32| a + (b - a) * (sa / (sa - sb));
    let mut out = Vec::new();
    let mut ix = Vec::new();
    let mut rim: Vec<(Vec3, Vec3)> = Vec::new();
    let push = |out: &mut Vec<[f32; 3]>, ix: &mut Vec<u32>, a: Vec3, b: Vec3, c: Vec3| {
        let base = out.len() as u32;
        out.push(a.to_array());
        out.push(b.to_array());
        out.push(c.to_array());
        ix.extend([base, base + 1, base + 2]);
    };
    for tri in indices.chunks(3) {
        if tri.len() < 3 {
            break;
        }
        let p = [Vec3::from_array(positions[tri[0] as usize]), Vec3::from_array(positions[tri[1] as usize]), Vec3::from_array(positions[tri[2] as usize])];
        let s = [side(p[0]), side(p[1]), side(p[2])];
        let inside: Vec<usize> = (0..3).filter(|&i| s[i] >= 0.0).collect();
        match inside.len() {
            3 => push(&mut out, &mut ix, p[0], p[1], p[2]),
            1 => {
                let i = inside[0];
                let (j, k) = ((i + 1) % 3, (i + 2) % 3);
                let (pj, pk) = (cross(p[i], p[j], s[i], s[j]), cross(p[i], p[k], s[i], s[k]));
                push(&mut out, &mut ix, p[i], pj, pk);
                rim.push((pj, pk));
            }
            2 => {
                let o = (0..3).find(|&i| s[i] < 0.0).unwrap();
                let (j, k) = ((o + 1) % 3, (o + 2) % 3);
                let a = cross(p[j], p[o], s[j], s[o]);
                let b = cross(p[k], p[o], s[k], s[o]);
                // (j, k, o) is the original winding. o is outside, so the kept pair is j, k and the cut points a, b.
                // (j, a, b) ran that edge backwards and left a band of inward faces along the seam.
                push(&mut out, &mut ix, p[j], p[k], b);
                push(&mut out, &mut ix, p[j], b, a);
                rim.push((a, b));
            }
            _ => {}
        }
    }
    let cap_from = ix.len() / 3;
    for (a, b, c) in cap_from_edges(&rim, -n) {
        push(&mut out, &mut ix, a, b, c);
    }
    (out, ix, cap_from)
}

/// Fill the cut. The rim is the clipped edges, chained into loops and ear-clipped, so a concave opening is covered
/// instead of bridged by its convex hull (that bridge leaves the bite open, or lays triangles across it).
fn cap_from_edges(edges: &[(Vec3, Vec3)], outward: Vec3) -> Vec<(Vec3, Vec3, Vec3)> {
    let loops = loops_from_edges(edges);
    let covered = loops.iter().map(Vec::len).sum::<usize>();
    if covered + 1 < edges.len() || loops.is_empty() {
        let pts: Vec<Vec3> = edges.iter().flat_map(|(a, b)| [*a, *b]).collect();
        return hull_fan(&pts, outward);
    }
    let mut tris = Vec::new();
    for loop_pts in &loops {
        tris.extend(triangulate_loop(loop_pts, outward));
    }
    tris
}

/// Ear-clip one planar loop. Triangle area matches the loop, and every triangle faces `outward`.
pub(super) fn triangulate_loop(points: &[Vec3], outward: Vec3) -> Vec<(Vec3, Vec3, Vec3)> {
    let (u, v, _) = planar_axes(outward);
    let mut poly: Vec<(f32, f32, Vec3)> = points.iter().map(|p| (p.dot(u), p.dot(v), *p)).collect();
    poly.dedup_by(|a, b| (a.0 - b.0).abs() < 1e-5 && (a.1 - b.1).abs() < 1e-5);
    if poly.len() >= 2 {
        let a = poly[0];
        let b = poly[poly.len() - 1];
        if (a.0 - b.0).abs() < 1e-5 && (a.1 - b.1).abs() < 1e-5 {
            poly.pop();
        }
    }
    if poly.len() < 3 {
        return Vec::new();
    }
    let mut idx: Vec<usize> = (0..poly.len()).collect();
    let sign = loop_sign(&poly, &idx);
    let mut tris = Vec::new();
    let mut guard = 0;
    while idx.len() > 3 && guard < poly.len() * poly.len() {
        guard += 1;
        let m = idx.len();
        let mut ear = None;
        for i in 0..m {
            let (i0, i1, i2) = (idx[(i + m - 1) % m], idx[i], idx[(i + 1) % m]);
            if is_ear(&poly, &idx, i0, i1, i2, sign) {
                ear = Some(i);
                break;
            }
        }
        let Some(i) = ear else { break };
        let (i0, i1, i2) = (idx[(i + m - 1) % m], idx[i], idx[(i + 1) % m]);
        tris.push((poly[i0].2, poly[i1].2, poly[i2].2));
        idx.remove(i);
    }
    if idx.len() == 3 {
        tris.push((poly[idx[0]].2, poly[idx[1]].2, poly[idx[2]].2));
    } else if idx.len() > 3 {
        let rest: Vec<Vec3> = idx.iter().map(|&i| poly[i].2).collect();
        tris.extend(hull_fan(&rest, outward));
    }
    if let Some((a, b, c)) = tris.first().copied()
        && (b - a).cross(c - a).dot(outward) < 0.0
    {
        for (a, b, _) in &mut tris {
            std::mem::swap(a, b);
        }
    }
    tris
}

fn loop_sign(poly: &[(f32, f32, Vec3)], idx: &[usize]) -> f32 {
    let mut area = 0.0;
    for i in 0..idx.len() {
        let (a, b) = (poly[idx[i]], poly[idx[(i + 1) % idx.len()]]);
        area += a.0 * b.1 - b.0 * a.1;
    }
    if area < 0.0 { -1.0 } else { 1.0 }
}

fn is_ear(poly: &[(f32, f32, Vec3)], idx: &[usize], i0: usize, i1: usize, i2: usize, sign: f32) -> bool {
    let (a, b, c) = (Vec2::new(poly[i0].0, poly[i0].1), Vec2::new(poly[i1].0, poly[i1].1), Vec2::new(poly[i2].0, poly[i2].1));
    let cross = (b - a).perp_dot(c - a);
    if cross * sign <= 1e-8 {
        return false;
    }
    for &j in idx {
        if j == i0 || j == i1 || j == i2 {
            continue;
        }
        let p = Vec2::new(poly[j].0, poly[j].1);
        if point_in_tri(p, a, b, c) {
            return false;
        }
    }
    true
}

fn point_in_tri(p: Vec2, a: Vec2, b: Vec2, c: Vec2) -> bool {
    let side = |u: Vec2, v: Vec2| (v - u).perp_dot(p - u);
    let (ab, bc, ca) = (side(a, b), side(b, c), side(c, a));
    ab > 1e-8 && bc > 1e-8 && ca > 1e-8 || ab < -1e-8 && bc < -1e-8 && ca < -1e-8
}

fn loops_from_edges(edges: &[(Vec3, Vec3)]) -> Vec<Vec<Vec3>> {
    let key = |p: Vec3| ((p.x * 1_000.0).round() as i32, (p.y * 1_000.0).round() as i32, (p.z * 1_000.0).round() as i32);
    let mut adj: std::collections::HashMap<(i32, i32, i32), Vec<usize>> = std::collections::HashMap::new();
    for (i, (a, b)) in edges.iter().enumerate() {
        adj.entry(key(*a)).or_default().push(i);
        adj.entry(key(*b)).or_default().push(i);
    }
    let mut unused = vec![true; edges.len()];
    let mut loops = Vec::new();
    for start in 0..edges.len() {
        if !unused[start] {
            continue;
        }
        unused[start] = false;
        let mut pts = vec![edges[start].0, edges[start].1];
        loop {
            let end = *pts.last().unwrap();
            let Some(cands) = adj.get(&key(end)) else { break };
            let Some(i) = cands.iter().copied().find(|&i| unused[i]) else { break };
            unused[i] = false;
            let (a, b) = edges[i];
            let next = if key(a) == key(end) { b } else { a };
            if key(next) == key(pts[0]) {
                break;
            }
            pts.push(next);
            if pts.len() > edges.len() + 2 {
                break;
            }
        }
        if pts.len() >= 3 {
            loops.push(pts);
        }
    }
    loops
}

/// Convex fallback when the rim edges do not chain into a loop.
fn hull_fan(points: &[Vec3], outward: Vec3) -> Vec<(Vec3, Vec3, Vec3)> {
    if points.len() < 3 {
        return Vec::new();
    }
    let (u, v, _) = planar_axes(outward);
    let mut flat: Vec<(f32, f32, Vec3)> = points.iter().map(|p| (p.dot(u), p.dot(v), *p)).collect();
    flat.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal).then(a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal)));
    flat.dedup_by(|a, b| (a.0 - b.0).abs() < 1e-4 && (a.1 - b.1).abs() < 1e-4);
    let hull = hull2d(flat);
    if hull.len() < 3 {
        return Vec::new();
    }
    let centre = hull.iter().fold(Vec3::ZERO, |acc, p| acc + p.2) / hull.len() as f32;
    let mut wound = hull;
    let n = (wound[1].2 - wound[0].2).cross(wound[2].2 - wound[0].2);
    if n.dot(outward) < 0.0 {
        wound.reverse();
    }
    (0..wound.len()).map(|i| (centre, wound[i].2, wound[(i + 1) % wound.len()].2)).collect()
}

fn hull2d(pts: Vec<(f32, f32, Vec3)>) -> Vec<(f32, f32, Vec3)> {
    if pts.len() < 3 {
        return pts;
    }
    let turn = |o: &(f32, f32, Vec3), a: &(f32, f32, Vec3), b: &(f32, f32, Vec3)| (a.0 - o.0) * (b.1 - o.1) - (a.1 - o.1) * (b.0 - o.0);
    let mut lower = Vec::new();
    for p in &pts {
        while lower.len() >= 2 && turn(&lower[lower.len() - 2], &lower[lower.len() - 1], p) <= 0.0 {
            lower.pop();
        }
        lower.push(*p);
    }
    let mut upper = Vec::new();
    for p in pts.iter().rev() {
        while upper.len() >= 2 && turn(&upper[upper.len() - 2], &upper[upper.len() - 1], p) <= 0.0 {
            upper.pop();
        }
        upper.push(*p);
    }
    if lower.len() > 1 {
        lower.pop();
    }
    if upper.len() > 1 {
        upper.pop();
    }
    lower.extend(upper);
    lower
}

fn indices_u32(mesh: &Mesh) -> Vec<u32> {
    match mesh.indices() {
        Some(bevy::mesh::Indices::U32(ix)) => ix.clone(),
        Some(bevy::mesh::Indices::U16(ix)) => ix.iter().copied().map(u32::from).collect(),
        None => Vec::new(),
    }
}

/// One vertex per corner, so a triangle can have its own planar UV and a single outward normal.
fn facet(mesh: &mut Mesh, positions: &[[f32; 3]], indices: &[u32], crease_cos: f32, cap_from: usize, cap_outward: Vec3) {
    let mut out_pos = Vec::with_capacity(indices.len());
    let mut normals = Vec::with_capacity(indices.len());
    let mut uvs = Vec::with_capacity(indices.len());
    let mut tangents = Vec::with_capacity(indices.len());
    let mut colors = Vec::with_capacity(indices.len());
    let mut out_ix = Vec::with_capacity(indices.len());
    let outward = cap_outward.normalize_or(Vec3::Y);
    for (tri, corner) in indices.chunks(3).enumerate() {
        if corner.len() < 3 {
            break;
        }
        let (a, mut b, mut c) = (Vec3::from_array(positions[corner[0] as usize]), Vec3::from_array(positions[corner[1] as usize]), Vec3::from_array(positions[corner[2] as usize]));
        // The cap must face out of the cut. The shell keeps the clip's winding: recentering the piece puts some
        // outward faces on the far side of the new origin, and flipping those to follow the centre opens a hole.
        let geo = (b - a).cross(c - a);
        let hint = if tri >= cap_from { outward } else { geo.normalize_or(outward) };
        if (b - a).cross(c - a).dot(hint) < 0.0 {
            std::mem::swap(&mut b, &mut c);
        }
        let normal = (b - a).cross(c - a).normalize_or(hint);
        // The projection with the most area, at the same 0.5 scale as every other face, so a cut cannot collapse to one texel.
        let (axis_u, axis_v, tangent) = project_axes(a, b, c);
        let w = if tangent.cross(axis_v).dot(normal) >= 0.0 { 1.0 } else { -1.0 };
        let shade = if tri >= cap_from { 0.72 } else { 1.0 };
        for (k, p) in [a, b, c].into_iter().enumerate() {
            out_pos.push(p.to_array());
            normals.push(normal.to_array());
            uvs.push([p.dot(axis_u) * 0.5 + 0.5, p.dot(axis_v) * 0.5 + 0.5]);
            tangents.push([tangent.x, tangent.y, tangent.z, w]);
            colors.push([shade, shade * 0.97, shade * 0.92, 1.0]);
            out_ix.push((tri * 3 + k) as u32);
        }
    }
    smooth_normals(&out_pos, &mut normals, crease_cos);
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, out_pos);
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, normals);
    mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, uvs);
    mesh.insert_attribute(Mesh::ATTRIBUTE_TANGENT, tangents);
    if cap_from < indices.len() / 3 {
        mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, colors);
    }
    mesh.insert_indices(bevy::mesh::Indices::U32(out_ix));
}

/// Planar axes for the triangle. The pair with the largest projected area wins, so a face-on cut is not a line in UV.
fn project_axes(a: Vec3, b: Vec3, c: Vec3) -> (Vec3, Vec3, Vec3) {
    let options = [(Vec3::Y, Vec3::Z, Vec3::Y), (Vec3::X, Vec3::Z, Vec3::X), (Vec3::X, Vec3::Y, Vec3::X)];
    let mut best = options[0];
    let mut best_area = -1.0;
    for (u, v, t) in options {
        let p = |q: Vec3| Vec2::new(q.dot(u), q.dot(v));
        let (pa, pb, pc) = (p(a), p(b), p(c));
        let area = (pb - pa).perp_dot(pc - pa).abs();
        if area > best_area {
            best = (u, v, t);
            best_area = area;
        }
    }
    best
}

/// Average face normals of corners that share a position, when the faces are within the crease. Steeper edges stay split.
fn smooth_normals(positions: &[[f32; 3]], normals: &mut [[f32; 3]], crease_cos: f32) {
    let mut buckets: std::collections::HashMap<(i32, i32, i32), Vec<usize>> = std::collections::HashMap::new();
    let cell = |p: [f32; 3]| ((p[0] * 512.0).round() as i32, (p[1] * 512.0).round() as i32, (p[2] * 512.0).round() as i32);
    for (i, p) in positions.iter().enumerate() {
        buckets.entry(cell(*p)).or_default().push(i);
    }
    let face: Vec<Vec3> = normals.iter().map(|n| Vec3::from_array(*n)).collect();
    for (i, p) in positions.iter().enumerate() {
        let (x, y, z) = cell(*p);
        let mut acc = Vec3::ZERO;
        for dx in -1..=1 {
            for dy in -1..=1 {
                for dz in -1..=1 {
                    let Some(list) = buckets.get(&(x + dx, y + dy, z + dz)) else { continue };
                    for &j in list {
                        let q = Vec3::from_array(positions[j]);
                        if q.distance_squared(Vec3::from_array(*p)) > 1e-6 {
                            continue;
                        }
                        if face[i].dot(face[j]) >= crease_cos {
                            acc += face[j];
                        }
                    }
                }
            }
        }
        normals[i] = acc.normalize_or(face[i]).to_array();
    }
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
        RockCarve { seed: 11, lumpiness: 0.2, craters: 4, crater_depth: 0.12, subdiv: 7, crease: 55.0, fracture_roughness: 0.0, fracture_scale: 1.0 }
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

    #[test]
    fn a_shard_is_a_deterministic_piece_of_its_parent_and_still_fits_the_cube() {
        let carve = RockCarve { subdiv: 5, ..sample() };
        let parent = positions(&build_rock(carve, 1));
        let (a, caps, _) = build_shard(carve, 1, 0);
        let (b, _, _) = build_shard(carve, 1, 0);
        let (other, _, _) = build_shard(carve, 1, 2);
        assert!(caps > 0, "the cut is a real cap, not an open hole");
        assert_eq!(positions(&a), positions(&b));
        assert_ne!(positions(&a), positions(&other));
        assert_ne!(positions(&a), parent, "a slice is not the whole rock");
        let (min, max) = bounds(&a).unwrap();
        assert!(min.abs_diff_eq(Vec3::splat(-1.0), 1e-3) && max.abs_diff_eq(Vec3::ONE, 1e-3), "the piece fills its own cube: {min:?} {max:?}");
        let n = triangle_count(&a);
        assert!(n > 8 && n <= 2000, "{n}");
        let ix = indices_u32(&a);
        let pos = positions(&a);
        let Some(VertexAttributeValues::Float32x3(normals)) = a.attribute(Mesh::ATTRIBUTE_NORMAL) else { panic!("normals") };
        for tri in ix.chunks(3) {
            let (p, q, r) = (Vec3::from_array(pos[tri[0] as usize]), Vec3::from_array(pos[tri[1] as usize]), Vec3::from_array(pos[tri[2] as usize]));
            let geo = (q - p).cross(r - p);
            if geo.length_squared() > 1e-10 {
                let stored = Vec3::from_array(normals[tri[0] as usize]);
                assert!(geo.normalize().dot(stored) > 0.2, "winding and the stored normal disagree");
            }
        }
        for normal in normals {
            let v = Vec3::from_array(*normal);
            assert!(v.is_finite() && (v.length() - 1.0).abs() < 1e-3, "{v:?}");
        }
        let parent_mesh = build_rock(carve, 1);
        let mut parent_ratios = uv_ratios(&parent_mesh);
        let shard_ratios = uv_ratios(&a);
        assert!(shard_ratios.len() * 10 >= triangle_count(&a) * 8, "every real shard triangle has a UV area, {} of {}", shard_ratios.len(), triangle_count(&a));
        parent_ratios.sort_by(|x, y| x.partial_cmp(y).unwrap());
        let mid = parent_ratios[parent_ratios.len() / 2];
        for ratio in &shard_ratios {
            assert!(*ratio > 1e-5, "degenerate cut UV {ratio}");
            assert!(*ratio > mid * 0.25 && *ratio < mid * 4.0, "cut UV density {ratio} vs parent median {mid}");
        }
    }

    #[test]
    fn every_break_slot_caps_the_cut_and_faces_out_of_it() {
        let carve = RockCarve { subdiv: 4, ..sample() };
        for slot in 0..6 {
            let (mesh, caps, _) = build_shard(carve, 1, slot);
            assert!(caps > 0, "slot {slot} has no cap");
            let outward = -shard_plane(slot).0;
            let Some(VertexAttributeValues::Float32x3(normals)) = mesh.attribute(Mesh::ATTRIBUTE_NORMAL) else { panic!("normals") };
            let Some(VertexAttributeValues::Float32x4(colors)) = mesh.attribute(Mesh::ATTRIBUTE_COLOR) else { panic!("cap colour") };
            let mut cap_faces = 0;
            for tri in indices_u32(&mesh).chunks(3) {
                if colors[tri[0] as usize][0] < 0.9 {
                    let normal = Vec3::from_array(normals[tri[0] as usize]);
                    assert!(normal.dot(outward) > 0.4, "slot {slot} cap normal {normal:?} does not face {outward:?}");
                    cap_faces += 1;
                }
            }
            assert!(cap_faces >= 1, "slot {slot} drew no cap");
        }
    }

    #[test]
    fn a_concave_cap_covers_the_loop_and_faces_out() {
        // A block with a rectangular bite. A convex hull would bridge the bite and the areas would not match.
        let loop_pts = [
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(3.0, 0.0, 0.0),
            Vec3::new(3.0, 1.0, 0.0),
            Vec3::new(1.0, 1.0, 0.0),
            Vec3::new(1.0, 2.0, 0.0),
            Vec3::new(3.0, 2.0, 0.0),
            Vec3::new(3.0, 3.0, 0.0),
            Vec3::new(0.0, 3.0, 0.0),
        ];
        let outward = Vec3::Z;
        let tris = triangulate_loop(&loop_pts, outward);
        assert!(tris.len() >= 6, "the bite needs more than a hull fan, got {}", tris.len());
        let mut area = 0.0;
        for (a, b, c) in &tris {
            let geo = (*b - *a).cross(*c - *a);
            assert!(geo.dot(outward) > 0.0, "a cap triangle faces into the rock: {geo:?}");
            area += geo.dot(outward).abs() * 0.5;
        }
        // 3×3 square minus the 2×1 bite.
        assert!((area - 7.0).abs() < 1e-3, "cap area {area} does not match the loop");
    }

    #[test]
    fn fracture_noise_is_deterministic_and_keeps_the_rim() {
        let flat = RockCarve { subdiv: 4, fracture_roughness: 0.0, ..sample() };
        let rough = RockCarve { fracture_roughness: 0.2, fracture_scale: 2.0, ..flat };
        let (a, _, _) = build_shard(rough, 3, 1);
        let (b, _, _) = build_shard(rough, 3, 1);
        let (smooth, _, _) = build_shard(flat, 3, 1);
        assert_eq!(positions(&a), positions(&b), "the same seed and slot build the same cut");
        assert_ne!(positions(&a), positions(&smooth));
        let jagged = positions(&a);
        let mut kept = 0usize;
        for p in positions(&smooth) {
            if jagged.iter().any(|q| Vec3::from_array(p).distance_squared(Vec3::from_array(*q)) < 1e-8) {
                kept += 1;
            }
        }
        assert!(kept * 10 > positions(&smooth).len() * 8, "shell and rim vertices stay put, {kept} of {}", positions(&smooth).len());
    }

    #[test]
    fn clipping_a_triangle_keeps_the_original_winding_on_both_sides_of_the_cut() {
        // CCW in XY, normal +Z. The plane x = 0.5 leaves two vertices inside, which is the seam case.
        let positions = [[0.0, 0.0, 0.0], [2.0, 0.0, 0.0], [2.0, 2.0, 0.0]];
        let (pos, ix, _) = clip(&positions, &[0, 1, 2], Vec3::X, 0.5);
        assert!(ix.len() >= 6, "two-inside split");
        for tri in ix.chunks(3) {
            let (a, b, c) = (Vec3::from_array(pos[tri[0] as usize]), Vec3::from_array(pos[tri[1] as usize]), Vec3::from_array(pos[tri[2] as usize]));
            assert!((b - a).cross(c - a).dot(Vec3::Z) > 0.0, "seam triangle wound inward");
        }
        // One vertex inside: only (2, 0, 0) is past x = 1.5.
        let positions = [[0.0, 0.0, 0.0], [2.0, 0.0, 0.0], [0.0, 2.0, 0.0]];
        let (pos, ix, _) = clip(&positions, &[0, 1, 2], Vec3::X, 1.5);
        assert_eq!(ix.len(), 3);
        let (a, b, c) = (Vec3::from_array(pos[ix[0] as usize]), Vec3::from_array(pos[ix[1] as usize]), Vec3::from_array(pos[ix[2] as usize]));
        assert!((b - a).cross(c - a).dot(Vec3::Z) > 0.0, "one-inside triangle wound inward");
    }

    fn uv_ratios(mesh: &Mesh) -> Vec<f32> {
        let positions = positions(mesh);
        let uvs = match mesh.attribute(Mesh::ATTRIBUTE_UV_0) {
            Some(VertexAttributeValues::Float32x2(uvs)) => uvs,
            _ => panic!("uvs"),
        };
        let mut ratios = Vec::new();
        for tri in indices_u32(mesh).chunks(3) {
            let (a, b, c) = (Vec3::from_array(positions[tri[0] as usize]), Vec3::from_array(positions[tri[1] as usize]), Vec3::from_array(positions[tri[2] as usize]));
            let world = (b - a).cross(c - a).length() * 0.5;
            if world < 1e-8 {
                continue;
            }
            let p = |i: u32| Vec2::from_array(uvs[i as usize]);
            let (ua, ub, uc) = (p(tri[0]), p(tri[1]), p(tri[2]));
            let uv_area = (ub - ua).perp_dot(uc - ua).abs() * 0.5;
            ratios.push(uv_area / world);
        }
        ratios
    }
}
