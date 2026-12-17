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
    /// Not retail: how much lighter a fresh cap is than the outer rock. 0 leaves the cap the same colour.
    pub fracture_tint: f32,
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
    facet(&mut mesh, &shaped, &indices, crease_cos(carve.crease), usize::MAX, Vec3::Y, 0.0);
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
        facet(&mut mesh, &piece, &indices, crease_cos(carve.crease), usize::MAX, -n, 0.0);
        return (mesh, 0, Mesh::new(bevy::mesh::PrimitiveTopology::TriangleList, bevy::asset::RenderAssetUsages::default()));
    }
    fit_unit_cube(&mut piece);
    // Interiors only. The rim vertices are the shell's cut edge, so the cap stays shut.
    let seed = carve.seed.wrapping_add(slot.wrapping_mul(0x9e37_79b1));
    surface_cap(&mut piece, &mut piece_ix, cap_from, -n, seed, carve.fracture_roughness, carve.fracture_scale);
    let caps = (piece_ix.len() / 3).saturating_sub(cap_from) as u32;
    let glow = cap_sheet(&piece, &piece_ix, cap_from, -n);
    facet(&mut mesh, &piece, &piece_ix, crease_cos(carve.crease), cap_from, -n, carve.fracture_tint);
    if caps > 0 {
        // The cap shares this mesh, so it still casts. Smoothed tread normals stop the fan's shadow bands;
        // a real step stays creased. No extra depth bias: that would shift the shell's shadow too.
        crease_cap_normals(&mut mesh, caps as usize, -n);
    }
    (mesh, caps, glow)
}

/// Cells across a cap. A 6×6 grid is at most 36 interior vertices: enough for the steps to read at the
/// breakup camera, and a few dozen triangles on top of a subdiv-5 shard (half of 720), still under 2000.
const CAP_CELLS: i32 = 6;

/// Replace the ear-clipped fan with a jittered grid clipped to the rim. Rim indices are kept, so the
/// shell and the cap share the cut edge. Interior points then step across a few tilted planes.
fn surface_cap(positions: &mut Vec<[f32; 3]>, indices: &mut Vec<u32>, cap_from: usize, outward: Vec3, seed: u32, roughness: f32, freq: f32) {
    let start = cap_from.saturating_mul(3);
    if start + 3 > indices.len() {
        return;
    }
    let cap_ix = indices[start..].to_vec();
    // The clip writes a fresh vertex per corner, so the rim is one position used by several indices.
    // Weld those, preferring a shell index, and the cap keeps the cut edge.
    let mut canon: std::collections::HashMap<(i32, i32, i32), u32> = std::collections::HashMap::new();
    for &i in indices[..start].iter().chain(cap_ix.iter()) {
        canon.entry(quant_key(positions[i as usize])).or_insert(i);
    }
    let weld = |i: u32| canon.get(&quant_key(positions[i as usize])).copied().unwrap_or(i);
    let mut edge_count: std::collections::HashMap<(u32, u32), i32> = std::collections::HashMap::new();
    for tri in cap_ix.chunks(3) {
        let w = [weld(tri[0]), weld(tri[1]), weld(tri[2])];
        for (a, b) in [(w[0], w[1]), (w[1], w[2]), (w[2], w[0])] {
            if a == b {
                continue;
            }
            let key = if a < b { (a, b) } else { (b, a) };
            *edge_count.entry(key).or_default() += 1;
        }
    }
    let mut edges: Vec<(u32, u32)> = edge_count.into_iter().filter(|(_, n)| *n == 1).map(|(k, _)| k).collect();
    edges.sort();
    let loop_idx = chain_indices(&edges);
    if loop_idx.len() < 3 || loop_idx.len() + 1 < edges.len() {
        return;
    }
    let n = outward.normalize_or(Vec3::Y);
    let (u_axis, v_axis, _) = planar_axes(n);
    let rim: Vec<Vec3> = loop_idx.iter().map(|&i| Vec3::from_array(positions[i as usize])).collect();
    let flat: Vec<(f32, f32)> = rim.iter().map(|p| (p.dot(u_axis), p.dot(v_axis))).collect();
    let (min_u, max_u, min_v, max_v) = flat.iter().fold((f32::MAX, f32::MIN, f32::MAX, f32::MIN), |(a, b, c, d), (u, v)| (a.min(*u), b.max(*u), c.min(*v), d.max(*v)));
    let span_u = (max_u - min_u).max(1e-4);
    let span_v = (max_v - min_v).max(1e-4);
    let step_u = span_u / CAP_CELLS as f32;
    let step_v = span_v / CAP_CELLS as f32;
    let margin = step_u.min(step_v) * 0.35;
    let mut interior = Vec::new();
    for gy in 0..CAP_CELLS {
        for gx in 0..CAP_CELLS {
            let cell = (gy * CAP_CELLS + gx) as u32;
            let jx = (super::beams::hash(seed, cell) - 0.5) * 0.45;
            let jy = (super::beams::hash(seed, cell ^ 0x51) - 0.5) * 0.45;
            let u = min_u + (gx as f32 + 0.5 + jx) * step_u;
            let v = min_v + (gy as f32 + 0.5 + jy) * step_v;
            if point_in_poly(u, v, &flat) && dist_to_edges(u, v, &flat) > margin * 0.45 {
                interior.push((u, v));
            }
        }
    }
    if interior.is_empty() {
        let (u, v) = flat.iter().fold((0.0, 0.0), |(u, v), p| (u + p.0, v + p.1));
        let u = u / flat.len() as f32;
        let v = v / flat.len() as f32;
        if point_in_poly(u, v, &flat) {
            interior.push((u, v));
        }
    }
    let mut tris = ear_indices(&flat, &loop_idx);
    if tris.is_empty() {
        return;
    }
    let pa = Vec3::from_array(positions[tris[0].0 as usize]);
    let pb = Vec3::from_array(positions[tris[0].1 as usize]);
    let pc = Vec3::from_array(positions[tris[0].2 as usize]);
    if (pb - pa).cross(pc - pa).dot(n) < 0.0 {
        for tri in &mut tris {
            std::mem::swap(&mut tri.0, &mut tri.1);
        }
    }
    let plane = n.dot(rim[0]);
    let freq = freq.max(0.1);
    let reach = (span_u.min(span_v) * 0.45).max(margin);
    for (u, v) in interior {
        let p2 = Vec2::new(u, v);
        let Some(ti) = tris.iter().position(|tri| {
            let proj = |i: u32| {
                let q = Vec3::from_array(positions[i as usize]);
                Vec2::new(q.dot(u_axis), q.dot(v_axis))
            };
            point_in_tri(p2, proj(tri.0), proj(tri.1), proj(tri.2))
        }) else {
            continue;
        };
        let fade = smoothstep(0.0, reach, dist_to_edges(u, v, &flat));
        let h = terrace(u, v, seed, freq) * roughness.max(0.0) * fade;
        let p = u_axis * u + v_axis * v + n * (plane + h);
        let ip = positions.len() as u32;
        positions.push(p.to_array());
        let (a, b, c) = tris[ti];
        tris[ti] = (a, b, ip);
        tris.push((b, c, ip));
        tris.push((c, a, ip));
    }
    indices.truncate(start);
    for (a, b, c) in tris {
        indices.extend([a, b, c]);
    }
}

fn chain_indices(edges: &[(u32, u32)]) -> Vec<u32> {
    if edges.is_empty() {
        return Vec::new();
    }
    let mut next: std::collections::HashMap<u32, Vec<u32>> = std::collections::HashMap::new();
    for &(a, b) in edges {
        next.entry(a).or_default().push(b);
        next.entry(b).or_default().push(a);
    }
    let mut best = Vec::new();
    for &(a, _) in edges {
        let mut loop_ids = vec![a];
        let mut prev = u32::MAX;
        let mut cur = a;
        let mut closed = false;
        for _ in 0..edges.len() + 2 {
            let Some(cands) = next.get(&cur) else { break };
            let Some(&nbr) = cands.iter().find(|&&nbr| nbr != prev) else { break };
            if nbr == a && loop_ids.len() >= 3 {
                closed = true;
                break;
            }
            if loop_ids.contains(&nbr) {
                break;
            }
            loop_ids.push(nbr);
            prev = cur;
            cur = nbr;
        }
        if closed && loop_ids.len() > best.len() {
            best = loop_ids;
        }
    }
    best
}

fn ear_indices(flat: &[(f32, f32)], ids: &[u32]) -> Vec<(u32, u32, u32)> {
    if flat.len() < 3 || flat.len() != ids.len() {
        return Vec::new();
    }
    let mut idx: Vec<usize> = (0..flat.len()).collect();
    let mut area = 0.0;
    for i in 0..idx.len() {
        let (a, b) = (flat[idx[i]], flat[idx[(i + 1) % idx.len()]]);
        area += a.0 * b.1 - b.0 * a.1;
    }
    let sign = if area < 0.0 { -1.0 } else { 1.0 };
    let mut tris = Vec::new();
    let mut guard = 0;
    while idx.len() > 3 && guard < flat.len() * flat.len() {
        guard += 1;
        let m = idx.len();
        let mut ear = None;
        for i in 0..m {
            let (i0, i1, i2) = (idx[(i + m - 1) % m], idx[i], idx[(i + 1) % m]);
            let (a, b, c) = (Vec2::new(flat[i0].0, flat[i0].1), Vec2::new(flat[i1].0, flat[i1].1), Vec2::new(flat[i2].0, flat[i2].1));
            let cross = (b - a).perp_dot(c - a);
            if cross * sign <= 1e-8 {
                continue;
            }
            let blocked = idx.iter().any(|&j| j != i0 && j != i1 && j != i2 && point_in_tri(Vec2::new(flat[j].0, flat[j].1), a, b, c));
            if !blocked {
                ear = Some(i);
                break;
            }
        }
        let Some(i) = ear else { break };
        let (i0, i1, i2) = (idx[(i + m - 1) % m], idx[i], idx[(i + 1) % m]);
        tris.push((ids[i0], ids[i1], ids[i2]));
        idx.remove(i);
    }
    if idx.len() == 3 {
        tris.push((ids[idx[0]], ids[idx[1]], ids[idx[2]]));
    }
    tris
}

fn point_in_poly(u: f32, v: f32, poly: &[(f32, f32)]) -> bool {
    let mut inside = false;
    let mut j = poly.len() - 1;
    for i in 0..poly.len() {
        let (xi, yi) = poly[i];
        let (xj, yj) = poly[j];
        let cross = (yj - yi).abs() > 1e-8 && ((yi > v) != (yj > v)) && (u < (xj - xi) * (v - yi) / (yj - yi) + xi);
        if cross {
            inside = !inside;
        }
        j = i;
    }
    inside
}

fn dist_to_edges(u: f32, v: f32, poly: &[(f32, f32)]) -> f32 {
    let p = Vec2::new(u, v);
    let mut best = f32::MAX;
    for i in 0..poly.len() {
        let a = Vec2::new(poly[i].0, poly[i].1);
        let b = Vec2::new(poly[(i + 1) % poly.len()].0, poly[(i + 1) % poly.len()].1);
        let ab = b - a;
        let t = if ab.length_squared() < 1e-12 { 0.0 } else { ((p - a).dot(ab) / ab.length_squared()).clamp(0.0, 1.0) };
        best = best.min(p.distance(a + ab * t));
    }
    best
}

fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0).max(1e-5)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Three slightly tilted planes, quantised into steps with a short riser, plus a finer grit. Centred on 0.
fn terrace(u: f32, v: f32, seed: u32, freq: f32) -> f32 {
    let p = Vec3::new(u * freq, v * freq, seed as f32 * 0.001);
    let n = fbm(p, seed);
    let steps = 3.0;
    let x = (n * steps).clamp(0.0, steps - 1e-4);
    let q = (x as u32) as f32;
    let f = x - q;
    let riser = smoothstep(0.78, 1.0, f);
    let grit = (fbm(p * 2.7, seed ^ 0x9e37_79b1) - 0.5) * 0.22;
    ((q + riser) / steps + grit - 0.5).clamp(-0.6, 0.6)
}

/// The cap alone, lifted a hair off the cut so the glow does not z-fight the rock into a stipple.
/// Vertex alpha is the heat, and the material blends it: no hashed coverage.
fn cap_sheet(positions: &[[f32; 3]], indices: &[u32], cap_from: usize, outward: Vec3) -> Mesh {
    let start = cap_from.saturating_mul(3).min(indices.len());
    let n = outward.normalize_or(Vec3::Y);
    let mut map: std::collections::HashMap<u32, u32> = std::collections::HashMap::new();
    let mut pos = Vec::new();
    let mut col = Vec::new();
    let mut ix = Vec::new();
    let shell: std::collections::HashSet<u32> = indices[..start].iter().copied().collect();
    for &i in &indices[start..] {
        let slot = *map.entry(i).or_insert_with(|| {
            let rim = shell.contains(&i);
            let heat = if rim { 0.85 } else { 0.28 };
            let p = Vec3::from_array(positions[i as usize]) + n * if rim { 0.008 } else { 0.02 };
            pos.push(p.to_array());
            col.push([1.0, 0.42, 0.12, heat]);
            pos.len() as u32 - 1
        });
        ix.push(slot);
    }
    let normal = n.to_array();
    Mesh::new(bevy::mesh::PrimitiveTopology::TriangleList, bevy::asset::RenderAssetUsages::default())
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, pos)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, vec![normal; col.len()])
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, col)
        .with_inserted_indices(bevy::mesh::Indices::U32(ix))
}

/// Tread normals are averaged across the cap. A step whose face leans off the cut, and the rim where
/// the cap meets the shell, keep their own normal so the self-shadow does not band along every fold.
fn crease_cap_normals(mesh: &mut Mesh, cap_tris: usize, outward: Vec3) {
    let Some(VertexAttributeValues::Float32x3(pos)) = mesh.attribute(Mesh::ATTRIBUTE_POSITION) else { return };
    let positions: Vec<[f32; 3]> = pos.clone();
    let Some(bevy::mesh::Indices::U32(ix)) = mesh.indices() else { return };
    let ix = ix.clone();
    let ntri = ix.len() / 3;
    if cap_tris == 0 || cap_tris > ntri {
        return;
    }
    let cap_start = ntri - cap_tris;
    let outward = outward.normalize_or(Vec3::Y);
    let mut face_n = vec![Vec3::Y; ntri];
    let mut steep = vec![false; ntri];
    for t in 0..ntri {
        let (a, b, c) = (Vec3::from_array(positions[ix[t * 3] as usize]), Vec3::from_array(positions[ix[t * 3 + 1] as usize]), Vec3::from_array(positions[ix[t * 3 + 2] as usize]));
        let normal = (b - a).cross(c - a).normalize_or(outward);
        face_n[t] = normal;
        if t >= cap_start {
            steep[t] = normal.dot(outward) < 0.72;
        }
    }
    let cell = |p: [f32; 3]| ((p[0] * 512.0).round() as i32, (p[1] * 512.0).round() as i32, (p[2] * 512.0).round() as i32);
    let mut buckets: std::collections::HashMap<(i32, i32, i32), Vec<usize>> = std::collections::HashMap::new();
    for (i, p) in positions.iter().enumerate() {
        buckets.entry(cell(*p)).or_default().push(i);
    }
    let mut normals = vec![Vec3::Y; positions.len()];
    for i in 0..positions.len() {
        let t = i / 3;
        let cap = t >= cap_start;
        if cap && steep[t] {
            normals[i] = face_n[t];
            continue;
        }
        let (x, y, z) = cell(positions[i]);
        let mut acc = Vec3::ZERO;
        for dx in -1..=1 {
            for dy in -1..=1 {
                for dz in -1..=1 {
                    let Some(list) = buckets.get(&(x + dx, y + dy, z + dz)) else { continue };
                    for &j in list {
                        if Vec3::from_array(positions[j]).distance_squared(Vec3::from_array(positions[i])) > 1e-6 {
                            continue;
                        }
                        let tj = j / 3;
                        if (tj >= cap_start) != cap || (cap && steep[tj]) {
                            continue;
                        }
                        if !cap && face_n[t].dot(face_n[tj]) < 0.57 {
                            continue;
                        }
                        acc += face_n[tj];
                    }
                }
            }
        }
        normals[i] = acc.normalize_or(face_n[t]);
    }
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, normals.iter().map(|v| v.to_array()).collect::<Vec<_>>());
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

/// A 32×32 disc. `alpha` sees the radial falloff `(1 - r)` clamped to 0..1 and returns the byte's float, cast the same way both stamps were.
fn disc_image(rgb: [u8; 3], alpha: impl Fn(f32) -> f32) -> Image {
    use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
    const N: u32 = 32;
    let mut data = vec![0u8; (N * N * 4) as usize];
    for y in 0..N {
        for x in 0..N {
            let u = (x as f32 + 0.5) / N as f32 * 2.0 - 1.0;
            let v = (y as f32 + 0.5) / N as f32 * 2.0 - 1.0;
            let t = (1.0 - (u * u + v * v).sqrt()).clamp(0.0, 1.0);
            let i = ((y * N + x) * 4) as usize;
            data[i] = rgb[0];
            data[i + 1] = rgb[1];
            data[i + 2] = rgb[2];
            data[i + 3] = alpha(t) as u8;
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

/// A soft round alpha stamp for the dust puff. Generated here: no game texture, and a hard quad would read as a card.
/// A wide, nearly opaque centre. The squared falloff from before faded out before it cleared the flash.
pub(super) fn puff_image() -> Image {
    disc_image([210, 190, 165], |fall| fall * 230.0)
}

/// White disc, alpha falling smoothly to 0 at the rim. Linear sampled, so a quad does not read as a diamond.
pub(super) fn soft_disc() -> Image {
    disc_image([255, 255, 255], |t| {
        let a = t * t * (3.0 - 2.0 * t);
        a * a * 255.0
    })
}

/// One camera-facing quad for the dust puff. Not a collider, and not a faceted sphere.
pub(super) fn puff_quad() -> Mesh {
    Mesh::new(bevy::mesh::PrimitiveTopology::TriangleList, bevy::asset::RenderAssetUsages::default())
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, vec![[-0.5, -0.5, 0.0], [0.5, -0.5, 0.0], [0.5, 0.5, 0.0], [-0.5, 0.5, 0.0]])
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0, 0.0, -1.0]; 4])
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, vec![[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]])
        .with_inserted_indices(bevy::mesh::Indices::U32(vec![0, 1, 2, 0, 2, 3]))
}

/// Unit direction from two hashes in 0..1: `z` then the angle around it. Callers keep their own hash inputs.
pub(super) fn sphere_dir(z_hash: f32, theta_hash: f32) -> Vec3 {
    let z = z_hash * 2.0 - 1.0;
    let ring = (1.0 - z * z).max(0.0).sqrt();
    let theta = theta_hash * core::f32::consts::TAU;
    Vec3::new(ring * ops::cos(theta), ring * ops::sin(theta), z).normalize_or(Vec3::Y)
}

fn direction(i: u32, seed: u32) -> Vec3 {
    sphere_dir(hash01(i, 1, 0, seed), hash01(i, 2, 0, seed))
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
fn facet(mesh: &mut Mesh, positions: &[[f32; 3]], indices: &[u32], crease_cos: f32, cap_from: usize, cap_outward: Vec3, fracture_tint: f32) {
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
        // 0 is the outer colour. A positive tint lifts a fresh break, which has not been space-weathered.
        let lift = if tri >= cap_from { 1.0 + fracture_tint.max(0.0) } else { 1.0 };
        for (k, p) in [a, b, c].into_iter().enumerate() {
            out_pos.push(p.to_array());
            normals.push(normal.to_array());
            uvs.push([p.dot(axis_u) * 0.5 + 0.5, p.dot(axis_v) * 0.5 + 0.5]);
            tangents.push([tangent.x, tangent.y, tangent.z, w]);
            colors.push([lift, lift, lift, 1.0]);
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
        RockCarve { seed: 11, lumpiness: 0.2, craters: 4, crater_depth: 0.12, subdiv: 7, crease: 55.0, fracture_roughness: 0.0, fracture_scale: 1.0, fracture_tint: 0.0 }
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
            assert!(mesh.attribute(Mesh::ATTRIBUTE_COLOR).is_some(), "cap colour");
            let ix = indices_u32(&mesh);
            let cap_start = (ix.len() / 3).saturating_sub(caps as usize);
            let mut cap_faces = 0;
            let mut facing = 0.0;
            for (i, tri) in ix.chunks(3).enumerate() {
                if i >= cap_start {
                    let normal = Vec3::from_array(normals[tri[0] as usize]);
                    // A step ledge leans off the cut. It must not face back into the rock.
                    assert!(normal.dot(outward) > -0.05, "slot {slot} cap normal {normal:?} faces into the rock");
                    facing += normal.dot(outward);
                    cap_faces += 1;
                }
            }
            assert!(cap_faces >= 1 && facing / cap_faces as f32 > 0.45, "slot {slot} cap does not face out");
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
        let flat = RockCarve { subdiv: 4, fracture_roughness: 0.0, fracture_tint: 0.1, ..sample() };
        let rough = RockCarve { fracture_roughness: 0.2, fracture_scale: 2.0, ..flat };
        let mut richest = 0usize;
        for slot in 0..6 {
            let (a, caps, _) = build_shard(rough, 3, slot);
            let (b, _, _) = build_shard(rough, 3, slot);
            assert_eq!(positions(&a), positions(&b), "slot {slot} is deterministic");
            let (smooth, _, _) = build_shard(flat, 3, slot);
            assert_ne!(positions(&a), positions(&smooth), "slot {slot} displacement is not a no-op");
            let (rim, interior) = cap_rim_and_interior(&a, caps as usize);
            assert!(rim.len() >= 3, "slot {slot} lost its rim");
            let (n, d) = rim_plane(&rim);
            for p in &rim {
                assert!((n.dot(*p) - d).abs() < 2e-3, "slot {slot} rim moved {p:?}");
            }
            let shell = positions(&smooth);
            let kept = rim.iter().filter(|p| shell.iter().any(|q| p.distance_squared(Vec3::from_array(*q)) < 1e-6)).count();
            assert!(kept * 10 >= rim.len() * 8, "slot {slot} rim left the shell, {kept} of {}", rim.len());
            richest = richest.max(interior.len());
        }
        assert!(richest >= 6, "a cap needs interior vertices, richest was {richest}");
        let (a, caps, _) = build_shard(rough, 3, 0);
        let (_, interior) = cap_rim_and_interior(&a, caps as usize);
        let (rim, _) = cap_rim_and_interior(&a, caps as usize);
        let (n, d) = rim_plane(&rim);
        let off = interior.iter().filter(|p| (n.dot(**p) - d).abs() > 0.01).count();
        assert!(off >= 4, "the steps leave the cut, {off} of {}", interior.len());
    }

    fn cap_rim_and_interior(mesh: &Mesh, caps: usize) -> (Vec<Vec3>, Vec<Vec3>) {
        let pos = positions(mesh);
        let ix = indices_u32(mesh);
        let ntri = ix.len() / 3;
        let cap_start = ntri.saturating_sub(caps);
        let mut shell = std::collections::HashSet::new();
        let mut cap = Vec::new();
        let key = |p: Vec3| ((p.x * 512.0).round() as i32, (p.y * 512.0).round() as i32, (p.z * 512.0).round() as i32);
        for (i, tri) in ix.chunks(3).enumerate() {
            for &k in tri {
                let p = Vec3::from_array(pos[k as usize]);
                if i < cap_start {
                    shell.insert(key(p));
                } else {
                    cap.push(p);
                }
            }
        }
        let mut rim = Vec::new();
        let mut interior = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for p in cap {
            let k = key(p);
            if !seen.insert(k) {
                continue;
            }
            if shell.contains(&k) {
                rim.push(p);
            } else {
                interior.push(p);
            }
        }
        (rim, interior)
    }

    fn rim_plane(rim: &[Vec3]) -> (Vec3, f32) {
        let n = (rim[1] - rim[0]).cross(rim[2] - rim[0]).normalize_or(Vec3::Y);
        (n, n.dot(rim[0]))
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

    #[test]
    fn sphere_directions_match_the_old_hash_inputs() {
        for i in [0, 1, 7, 40, 80] {
            for seed in [0, 11, 99] {
                let z = hash01(i, 1, 0, seed) * 2.0 - 1.0;
                let ring = (1.0 - z * z).max(0.0).sqrt();
                let theta = hash01(i, 2, 0, seed) * core::f32::consts::TAU;
                let old = Vec3::new(ring * ops::cos(theta), ring * ops::sin(theta), z).normalize_or(Vec3::Y);
                assert_eq!(direction(i, seed), old);
                assert_eq!(sphere_dir(hash01(i, 1, 0, seed), hash01(i, 2, 0, seed)), old);
            }
        }
    }

    #[test]
    fn the_two_discs_match_the_old_pixel_loops() {
        let puff = puff_bytes([210, 190, 165], |fall| fall * 230.0);
        let soft = puff_bytes([255, 255, 255], |t| {
            let a = t * t * (3.0 - 2.0 * t);
            a * a * 255.0
        });
        assert_eq!(puff_image().data.as_deref(), Some(puff.as_slice()));
        assert_eq!(soft_disc().data.as_deref(), Some(soft.as_slice()));
        assert_eq!(puff_image().data.as_ref().map(Vec::len), Some(32 * 32 * 4));
    }

    fn puff_bytes(rgb: [u8; 3], alpha: impl Fn(f32) -> f32) -> Vec<u8> {
        const N: u32 = 32;
        let mut data = vec![0u8; (N * N * 4) as usize];
        for y in 0..N {
            for x in 0..N {
                let u = (x as f32 + 0.5) / N as f32 * 2.0 - 1.0;
                let v = (y as f32 + 0.5) / N as f32 * 2.0 - 1.0;
                let t = (1.0 - (u * u + v * v).sqrt()).clamp(0.0, 1.0);
                let i = ((y * N + x) * 4) as usize;
                data[i] = rgb[0];
                data[i + 1] = rgb[1];
                data[i + 2] = rgb[2];
                data[i + 3] = alpha(t) as u8;
            }
        }
        data
    }
}
