//! Not retail: rigs, moving parts of a ship model that the retail game draws rigid: the pirates' jointed arms and claws and
//! their spinning saws. A render profile's `rigs` block names, per ship, the parts of a section mesh to cut loose (a box in
//! the ship's model frame), the joint each turns about and how it moves. At load each part's triangles are moved from the
//! section's mesh into meshes of their own under a joint entity that hangs from the section's node, so a destroyed or
//! breaking section still takes its arm with it. Absent from the profile, nothing here runs and every model stays as built
//! (the retail look). The motion is drawing only: hit tests keep using the ship data.
//!
//! Frames: every point and axis in the block is in the ship's model frame (x starboard, y bow, z up; the frame of
//! `ships/<id>/geometry.json` and the import's section boxes). A part takes whole connected pieces of mesh whose bounds lie in its
//! `pick` box (a root part) or the triangles of its parent part whose centre lies in one of its `cut` boxes (`whole`: whole pieces
//! inside them). `mirror` names the port side's section: the starboard parts are copied onto it, mirrored across the keel.

use bevy::gltf::GltfMaterialName;
use bevy::mesh::{Indices, VertexAttributeValues};
use bevy::prelude::*;
use serde_json::Value;
use std::collections::HashMap;

use super::{Look, num};
use crate::Ship;

/// What a part does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Sways about its joint and, with an enemy close on its side, reaches toward it by `reach` degrees.
    Arm,
    /// Opens and closes (0 = the modelled pose, `swing` = wide open).
    Claw,
    /// Turns about its axis without end, `spin` turns a second, faster by `boost` with an enemy close.
    Saw,
}

/// One part of a rig, as the profile gives it (model frame, starboard side).
#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    pub id: String,
    /// Index of the parent part in the ship's list (it must come earlier); none for a part that hangs from the section.
    pub parent: Option<usize>,
    /// The section mesh node (root parts; children inherit it).
    pub layer: String,
    /// The port side's section mesh node: the part is copied there, mirrored (root parts; children inherit it).
    pub mirror: Option<String>,
    pub pick: Option<[Vec3; 2]>,
    pub cut: Vec<[Vec3; 2]>,
    pub whole: bool,
    pub pivot: Vec3,
    pub axis: Vec3,
    pub kind: Kind,
    /// Degrees: the sway's half-range (arm) or how far it opens (claw).
    pub swing: f32,
    /// Seconds per sway or open-close cycle.
    pub period: f32,
    /// Radians added to the cycle, so linked joints do not move in step.
    pub phase: f32,
    /// Degrees toward an enemy close on this side (arm), 0 = none. The sign picks the way.
    pub reach: f32,
    /// Saw: turns a second at rest, and the share added with an enemy at the hull.
    pub spin: f32,
    pub boost: f32,
}

/// The parsed `rigs` block.
#[derive(Clone, Debug, PartialEq)]
pub struct Rigs {
    /// Multiplies every sway and opening.
    pub sway: f32,
    /// Multiplies every cycle's rate.
    pub speed: f32,
    /// World units: an enemy hull nearer than this makes arms reach and saws speed up (fully at contact).
    pub react: f32,
    /// Per ship (class name or retail scene name): its parts.
    pub ships: HashMap<String, Vec<Part>>,
}

fn vec3(v: &Value) -> Option<Vec3> {
    let a = v.as_array()?;
    (a.len() == 3).then(|| Vec3::new(num(&a[0], 0.0), num(&a[1], 0.0), num(&a[2], 0.0)))
}

fn bounds(v: &Value) -> Option<[Vec3; 2]> {
    let a = v.as_array()?;
    let (p, q) = (vec3(a.first()?)?, vec3(a.get(1)?)?);
    Some([p.min(q), p.max(q)])
}

/// One part, or why it is left out. `ids` are the ship's earlier parts (for `parent`).
fn part(v: &Value, ids: &[(String, String, Option<String>)]) -> Result<Part, String> {
    let id = v["id"].as_str().unwrap_or_default().to_string();
    let (parent, layer, mirror) = match v["parent"].as_str() {
        Some(p) => {
            let i = ids.iter().position(|e| e.0 == p).ok_or_else(|| format!("part `{id}`: parent `{p}` is not an earlier part"))?;
            (Some(i), ids[i].1.clone(), ids[i].2.clone())
        }
        None => {
            let layer = v["layer"].as_str().ok_or_else(|| format!("part `{id}` names no `layer`"))?.to_string();
            (None, layer, v["mirror"].as_str().map(str::to_string))
        }
    };
    let pick = bounds(&v["pick"]);
    if parent.is_none() && pick.is_none() {
        return Err(format!("part `{id}` needs a `pick` box"));
    }
    let cut: Vec<[Vec3; 2]> = match &v["cut"] {
        Value::Array(a) if a.first().is_some_and(Value::is_array) && a.first().and_then(|f| f.as_array()).and_then(|f| f.first()).is_some_and(Value::is_array) => {
            a.iter().filter_map(bounds).collect()
        }
        other => bounds(other).into_iter().collect(),
    };
    if parent.is_some() && cut.is_empty() {
        return Err(format!("part `{id}` needs a `cut` box"));
    }
    let axis = vec3(&v["axis"]).filter(|a| a.length_squared() > 1e-6).ok_or_else(|| format!("part `{id}` needs an `axis`"))?.normalize();
    let kind = match v["kind"].as_str().unwrap_or("arm") {
        "arm" => Kind::Arm,
        "claw" => Kind::Claw,
        "saw" => Kind::Saw,
        k => return Err(format!("part `{id}`: unknown kind `{k}`")),
    };
    Ok(Part {
        id,
        parent,
        layer,
        mirror,
        pick,
        cut,
        whole: v["whole"].as_bool().unwrap_or(false),
        pivot: vec3(&v["pivot"]).ok_or("a part needs a `pivot`")?,
        axis,
        kind,
        swing: num(&v["swing"], 6.0),
        period: num(&v["period"], 4.0).max(0.1),
        phase: num(&v["phase"], 0.0),
        reach: num(&v["reach"], 0.0),
        spin: num(&v["spin"], 1.5),
        boost: num(&v["boost"], 2.0).max(0.0),
    })
}

/// The block, or none when absent. A bad part is reported and left out (with its children).
pub fn parse(v: &Value) -> Option<Rigs> {
    if !v.is_object() {
        return None;
    }
    let mut ships = HashMap::new();
    for (ship, list) in v["ships"].as_object().into_iter().flatten() {
        let mut parts = vec![];
        let mut ids: Vec<(String, String, Option<String>)> = vec![];
        for p in list.as_array().into_iter().flatten() {
            match part(p, &ids) {
                Ok(p) => {
                    ids.push((p.id.clone(), p.layer.clone(), p.mirror.clone()));
                    parts.push(p);
                }
                Err(e) => warn!("render profile: rigs.ships.{ship}: {e}; left out"),
            }
        }
        if !parts.is_empty() {
            ships.insert(ship.clone(), parts);
        }
    }
    Some(Rigs { sway: num(&v["sway"], 1.0).max(0.0), speed: num(&v["speed"], 1.0).max(0.0), react: num(&v["react"], 40.0).max(0.0), ships })
}

impl Rigs {
    /// The parts of a ship class: by its name, else by its retail scene name.
    pub fn of(&self, class: &crate::data::Class) -> Option<&[Part]> {
        self.ships.get(&class.name).or_else(|| class.scene.as_ref().and_then(|s| self.ships.get(s))).map(Vec::as_slice)
    }
}

/// A part on one side of the ship: the profile's part (`def`), `side` +1 as given, -1 mirrored onto `mirror`.
#[derive(Clone, Debug, PartialEq)]
pub struct Placed {
    pub def: usize,
    pub side: f32,
    pub parent: Option<usize>,
    pub layer: String,
    pub pick: Option<[Vec3; 2]>,
    pub cut: Vec<[Vec3; 2]>,
    pub whole: bool,
    pub pivot: Vec3,
    pub axis: Vec3,
}

fn flip_box(b: [Vec3; 2]) -> [Vec3; 2] {
    [Vec3::new(-b[1].x, b[0].y, b[0].z), Vec3::new(-b[0].x, b[1].y, b[1].z)]
}

/// Every part on each side it is on: the starboard list as given, then the mirrored copies (their parents renumbered). An axis is
/// mirrored as a turn is (x kept, y and z negated), so the two sides move as mirror images.
pub fn placed(parts: &[Part]) -> Vec<Placed> {
    let mut out: Vec<Placed> = parts
        .iter()
        .enumerate()
        .map(|(i, p)| Placed { def: i, side: 1.0, parent: p.parent, layer: p.layer.clone(), pick: p.pick, cut: p.cut.clone(), whole: p.whole, pivot: p.pivot, axis: p.axis })
        .collect();
    let mut copy_of: HashMap<usize, usize> = HashMap::new();
    for (i, p) in parts.iter().enumerate() {
        let Some(mirror) = &p.mirror else { continue };
        // children inherit the root's mirror, so a mirrored child's parent was mirrored before it
        let Some(parent) = p.parent.map(|q| copy_of.get(&q).copied()).unwrap_or(Some(usize::MAX)) else { continue };
        copy_of.insert(i, out.len());
        out.push(Placed {
            def: i,
            side: -1.0,
            parent: (parent != usize::MAX).then_some(parent),
            layer: mirror.clone(),
            pick: p.pick.map(flip_box),
            cut: p.cut.iter().copied().map(flip_box).collect(),
            whole: p.whole,
            pivot: Vec3::new(-p.pivot.x, p.pivot.y, p.pivot.z),
            axis: Vec3::new(p.axis.x, -p.axis.y, -p.axis.z),
        });
    }
    out
}

fn inside(b: &[Vec3; 2], lo: Vec3, hi: Vec3) -> bool {
    lo.cmpge(b[0]).all() && hi.cmple(b[1]).all()
}

/// The placed parts on section mesh `layer`, their parents renumbered within that list (a chain never leaves its section).
pub fn on_layer(placed: &[Placed], layer: &str) -> Vec<Placed> {
    let idx: Vec<usize> = (0..placed.len()).filter(|&i| placed[i].layer == layer).collect();
    idx.iter().map(|&i| Placed { parent: placed[i].parent.and_then(|q| idx.iter().position(|&j| j == q)), ..placed[i].clone() }).collect()
}

/// Which part (index into `parts`, the ones on this mesh, parents numbered within it) takes each triangle; none stays with the
/// section. `pos` are vertices in the model frame (x starboard, y bow, z up), `tris` index them. Parts are taken in order, so a
/// child takes its triangles from its parent's.
pub fn assign(pos: &[[f32; 3]], tris: &[[usize; 3]], parts: &[Placed]) -> Vec<Option<usize>> {
    let piece = super::sails::sail_of(pos, tris);
    let mut lo: HashMap<usize, Vec3> = HashMap::new();
    let mut hi: HashMap<usize, Vec3> = HashMap::new();
    for &i in tris.iter().flatten() {
        let p = Vec3::from(pos[i]);
        lo.entry(piece[i]).and_modify(|v| *v = v.min(p)).or_insert(p);
        hi.entry(piece[i]).and_modify(|v| *v = v.max(p)).or_insert(p);
    }
    let whole_in = |t: &[usize; 3], b: &[Vec3; 2]| inside(b, lo[&piece[t[0]]], hi[&piece[t[0]]]);
    let mut owner: Vec<Option<usize>> = vec![None; tris.len()];
    for (k, part) in parts.iter().enumerate() {
        for (t, tri) in tris.iter().enumerate() {
            let take = match (part.parent, part.pick) {
                (None, Some(pick)) => owner[t].is_none() && whole_in(tri, &pick),
                (Some(parent), _) if owner[t] == Some(parent) => {
                    let c = tri.iter().map(|&i| Vec3::from(pos[i])).sum::<Vec3>() / 3.0;
                    part.cut.iter().any(|b| if part.whole { whole_in(tri, b) } else { c.cmpge(b[0]).all() && c.cmple(b[1]).all() })
                }
                _ => false,
            };
            if take {
                owner[t] = Some(k);
            }
        }
    }
    owner
}

/// Not retail: a ship whose rig is built, or that has none.
#[derive(Component)]
pub struct Rigged;

/// Not retail: a joint of a rig, hanging from its section's node (or its parent part's joint). `axis` is in the node's frame.
#[derive(Component, Debug)]
pub struct Joint {
    pub ship: Entity,
    /// The part in the profile's list for the ship.
    pub def: usize,
    /// The joint is on the starboard half (x > 0 in the model frame): which side's enemies it reacts to.
    pub starboard: bool,
    pub axis: Vec3,
    /// Radians from the modelled pose.
    pub angle: f32,
    /// This ship's offset in the cycles, so a fleet does not sway in step.
    pub phase: f32,
}

/// One section mesh's split, shared by every ship of the model: per primitive mesh, what stays and each part's piece.
#[derive(Default)]
struct Split(HashMap<AssetId<Mesh>, (Handle<Mesh>, Vec<(usize, Handle<Mesh>)>)>);

/// A mesh's triangles: its index list in threes, or every three vertices when it has none.
fn triangles(m: &Mesh, verts: usize) -> Vec<[usize; 3]> {
    match m.indices() {
        Some(i) => i.iter().collect::<Vec<_>>().as_chunks::<3>().0.to_vec(),
        None => (0..verts / 3).map(|t| [3 * t, 3 * t + 1, 3 * t + 2]).collect(),
    }
}

/// The mesh with only these triangles (the vertices are kept as they are).
fn with_triangles(m: &Mesh, tris: &[[usize; 3]]) -> Mesh {
    let mut out = m.clone();
    out.insert_indices(Indices::U32(tris.iter().flatten().map(|&i| i as u32).collect()));
    out
}

/// Cuts a section's primitives (`prims`, node frame) into what stays and the parts' pieces. `to_model` takes the node frame to
/// the model frame in Bevy axes.
fn split(meshes: &mut Assets<Mesh>, prims: &[AssetId<Mesh>], to_model: bevy::math::Affine3A, parts: &[Placed], ship: &str) -> Option<Split> {
    let mut pos: Vec<[f32; 3]> = vec![];
    let mut tris: Vec<[usize; 3]> = vec![];
    let mut spans = vec![];
    for id in prims {
        let m = meshes.get(*id)?;
        let Some(VertexAttributeValues::Float32x3(p)) = m.attribute(Mesh::ATTRIBUTE_POSITION) else { return None };
        let base = pos.len();
        pos.extend(p.iter().map(|v| {
            let s = to_model.transform_point3(Vec3::from(*v));
            [s.x, -s.z, s.y]
        }));
        let t = triangles(m, p.len());
        spans.push((tris.len(), t.len(), base));
        tris.extend(t.into_iter().map(|t| t.map(|i| i + base)));
    }
    let owner = assign(&pos, &tris, parts);
    for (k, p) in parts.iter().enumerate() {
        if !owner.contains(&Some(k)) {
            warn!("render profile: rigs.ships.{ship}: a part on {} (number {}) took no mesh; check its pick/cut boxes", p.layer, p.def);
        }
    }
    let mut out = Split::default();
    for (id, (start, len, base)) in prims.iter().zip(spans) {
        let m = meshes.get(*id)?.clone();
        let local = |t: &[usize; 3]| t.map(|i| i - base);
        let stay: Vec<[usize; 3]> = (start..start + len).filter(|&t| owner[t].is_none()).map(|t| local(&tris[t])).collect();
        let mut pieces = vec![];
        for k in 0..parts.len() {
            let mine: Vec<[usize; 3]> = (start..start + len).filter(|&t| owner[t] == Some(k)).map(|t| local(&tris[t])).collect();
            if !mine.is_empty() {
                pieces.push((k, meshes.add(with_triangles(&m, &mine))));
            }
        }
        let stays = if pieces.is_empty() { meshes.get_strong_handle(*id)? } else { meshes.add(with_triangles(&m, &stay)) };
        out.0.insert(*id, (stays, pieces));
    }
    Some(out)
}

/// Frames to wait for a ship's section meshes before giving its rig up (a profile naming a node the model lacks).
const PATIENCE: u32 = 1800;

/// The retail material a primitive wears: its standard material, or the one a look block swapped out.
type Wearing<'a> = (
    Option<&'a MeshMaterial3d<StandardMaterial>>,
    Option<&'a super::surfaces::Restyled<super::surfaces::SurfaceMaterial>>,
    Option<&'a super::surfaces::Restyled<super::rules::RuleMaterial>>,
);

fn retail(w: Wearing) -> Option<Handle<StandardMaterial>> {
    w.0.map(|m| m.0.clone()).or_else(|| w.1.map(|r| r.original.clone())).or_else(|| w.2.map(|r| r.original.clone()))
}

/// Builds each new ship's rig once its section meshes are loaded: cuts the parts out (once per model) and hangs their meshes
/// from joints under the section nodes.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn build(
    mut commands: Commands,
    look: Res<Look>,
    lib: Option<Res<crate::combat::Library>>,
    mut meshes: ResMut<Assets<Mesh>>,
    ships: Query<(Entity, &Ship), Without<Rigged>>,
    children: Query<&Children>,
    names: Query<&Name>,
    tfs: Query<&Transform>,
    prims: Query<(&Mesh3d, Option<&GltfMaterialName>, Has<bevy::light::NotShadowCaster>, Wearing)>,
    mut cache: Local<HashMap<(String, String), Split>>,
    mut waited: Local<HashMap<Entity, u32>>,
) {
    let (Some(rigs), Some(lib)) = (&look.rigs, lib) else { return };
    for (e, ship) in &ships {
        let Some(class) = lib.classes.get(ship.class) else { continue };
        let Some(parts) = rigs.of(class) else {
            commands.entity(e).insert(Rigged);
            continue;
        };
        let placed = placed(parts);
        let mut layers: Vec<&str> = placed.iter().map(|p| p.layer.as_str()).collect();
        layers.dedup();
        layers.sort_unstable();
        layers.dedup();
        // each section node and its primitives, once all are loaded
        let mut found = vec![];
        for layer in &layers {
            let node = children.iter_descendants(e).find(|d| names.get(*d).is_ok_and(|n| n.as_str() == *layer));
            let Some(node) = node else { break };
            let kids: Vec<Entity> = children.get(node).map(|c| c.iter().filter(|k| prims.contains(*k)).collect()).unwrap_or_default();
            if kids.is_empty() || kids.iter().any(|k| prims.get(*k).is_ok_and(|p| meshes.get(&p.0.0).is_none())) {
                break;
            }
            found.push((*layer, node, kids));
        }
        if found.len() < layers.len() {
            let w = waited.entry(e).or_default();
            *w += 1;
            if *w > PATIENCE {
                warn!("render profile: rigs: {} has no loaded node {:?}; its rig is left off", class.name, layers.get(found.len()));
                commands.entity(e).insert(Rigged);
                waited.remove(&e);
            }
            continue;
        }
        waited.remove(&e);
        let phase = (e.to_bits().wrapping_mul(0x9e37_79b9_7f4a_7c15) >> 40) as f32 / (1u64 << 24) as f32 * std::f32::consts::TAU;
        for (layer, node, kids) in found {
            let Ok(node_tf) = tfs.get(node) else { continue };
            let to_model = node_tf.compute_affine();
            let to_node = to_model.inverse();
            let parts = on_layer(&placed, layer);
            let ids: Vec<AssetId<Mesh>> = kids.iter().filter_map(|k| prims.get(*k).ok()).map(|p| p.0.0.id()).collect();
            let key = (class.name.clone(), layer.to_string());
            if cache.get(&key).is_none_or(|s| ids.iter().any(|id| !s.0.contains_key(id))) {
                let Some(s) = split(&mut meshes, &ids, to_model, &parts, &class.name) else { continue };
                cache.insert(key.clone(), s);
            }
            let cut = &cache[&key];
            let mut joints: Vec<(Entity, Vec3)> = vec![];
            for p in &parts {
                let local = to_node.transform_point3(crate::data::conv(p.pivot.x, p.pivot.y, p.pivot.z));
                let (hang, from) = p.parent.map_or((node, Vec3::ZERO), |q| joints[q]);
                let axis = to_node.transform_vector3(crate::data::conv(p.axis.x, p.axis.y, p.axis.z)).normalize_or(Vec3::Y);
                let joint = Joint { ship: e, def: p.def, starboard: p.pivot.x >= 0.0, axis, angle: 0.0, phase };
                let id = commands
                    .spawn((
                        Name::new(format!("{layer}.rig.{}", parts_id(rigs, class, p.def))),
                        Transform::from_translation(local - from),
                        Visibility::Inherited,
                        joint,
                        ChildOf(hang),
                    ))
                    .id();
                joints.push((id, local));
            }
            for k in &kids {
                let Ok((mesh, material_name, shadowless, wearing)) = prims.get(*k) else { continue };
                let Some((stays, pieces)) = cut.0.get(&mesh.0.id()) else { continue };
                let Some(material) = retail(wearing) else { continue };
                commands.entity(*k).insert(Mesh3d(stays.clone()));
                for (part, piece) in pieces {
                    let (joint, local) = joints[*part];
                    let name = names.get(*k).map_or_else(|_| format!("{layer}.rig"), |n| format!("{}.rig", n.as_str()));
                    let mut c = commands.spawn((
                        Name::new(name),
                        Mesh3d(piece.clone()),
                        MeshMaterial3d(material.clone()),
                        Transform::from_translation(-local),
                        Visibility::Inherited,
                        ChildOf(joint),
                    ));
                    if let Some(n) = material_name {
                        c.insert(n.clone());
                    }
                    if shadowless {
                        c.insert(bevy::light::NotShadowCaster);
                    }
                }
            }
        }
        commands.entity(e).insert(Rigged);
    }
}

fn parts_id<'a>(rigs: &'a Rigs, class: &crate::data::Class, def: usize) -> &'a str {
    rigs.of(class).and_then(|p| p.get(def)).map_or("part", |p| p.id.as_str())
}

/// How near the closest enemy hull is to each ship: (starboard, port, either), each 1 at contact and 0 at `react` or beyond.
fn closeness(lib: &crate::combat::Library, table: &crate::alliance::Alliances, ships: &[(Entity, &Ship, &GlobalTransform)], react: f32) -> HashMap<Entity, [f32; 3]> {
    let mut out = HashMap::new();
    if react <= 0.0 {
        return out;
    }
    for (e, s, at) in ships {
        let to_local = at.affine().inverse();
        let mut c = [0.0f32; 3];
        for (o, t, other) in ships {
            if o == e || !table.hostile(s.side, t.side) {
                continue;
            }
            let (ra, rb) = (lib.classes.get(s.class).map_or(0.0, |k| k.radius), lib.classes.get(t.class).map_or(0.0, |k| k.radius));
            let gap = at.translation().distance(other.translation()) - ra - rb;
            let near = (1.0 - gap / react).clamp(0.0, 1.0);
            let side = if to_local.transform_point3(other.translation()).x >= 0.0 { 0 } else { 1 };
            c[side] = c[side].max(near);
            c[2] = c[2].max(near);
        }
        out.insert(*e, c);
    }
    out
}

/// Turns every joint: arms sway and reach toward a close enemy on their side, claws open and shut, saws spin. A destroyed ship's
/// rig stops where it is.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn drive(
    time: Res<Time>,
    look: Res<Look>,
    lib: Option<Res<crate::combat::Library>>,
    table: crate::alliance::Hostility,
    ships: Query<(Entity, &Ship, &GlobalTransform, Option<&crate::combat::Health>)>,
    mut joints: Query<(&mut Transform, &mut Joint)>,
) {
    let (Some(rigs), Some(lib)) = (&look.rigs, lib) else { return };
    if joints.is_empty() {
        return;
    }
    let dt = time.delta_secs();
    let t = time.elapsed_secs() * rigs.speed;
    let live: Vec<(Entity, &Ship, &GlobalTransform)> = ships.iter().filter(|s| s.3.is_none_or(|h| !h.destroyed)).map(|s| (s.0, s.1, s.2)).collect();
    let near = closeness(&lib, &table, &live, rigs.react);
    let ease = 1.0 - bevy::math::ops::exp(-6.0 * dt);
    for (mut tf, mut j) in &mut joints {
        let Ok((_, ship, _, health)) = ships.get(j.ship) else { continue };
        if health.is_some_and(|h| h.destroyed) {
            continue;
        }
        let Some(part) = lib.classes.get(ship.class).and_then(|c| rigs.of(c)).and_then(|p| p.get(j.def)) else { continue };
        let c = near.get(&j.ship).copied().unwrap_or_default();
        let side = if j.starboard { c[0] } else { c[1] };
        let cycle = |period: f32| bevy::math::ops::sin(std::f32::consts::TAU * t / period + part.phase + j.phase);
        j.angle = match part.kind {
            Kind::Saw => (j.angle + std::f32::consts::TAU * part.spin * rigs.speed * (1.0 + part.boost * c[2]) * dt).rem_euclid(std::f32::consts::TAU),
            Kind::Arm => j.angle + ((part.swing * rigs.sway * cycle(part.period) + part.reach * side).to_radians() - j.angle) * ease,
            Kind::Claw => {
                let open = 0.5 + 0.5 * cycle(part.period / (1.0 + 2.0 * side));
                j.angle + ((part.swing * rigs.sway * open).to_radians() - j.angle) * ease
            }
        };
        tf.rotation = Quat::from_axis_angle(j.axis, j.angle);
    }
}

pub fn plugin(app: &mut App, look: &Look) {
    if look.rigs.is_some() {
        app.add_systems(Update, (build, drive).chain());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn block() -> Value {
        serde_json::json!({
            "sway": 1.5,
            "ships": {
                "Ship_A": [
                    {"id": "arm", "layer": "A_Layer1", "mirror": "A_Layer2", "pick": [[1, -1, -1], [10, 1, 3]], "pivot": [1, 0, 0], "axis": [0, 1, 0], "reach": -10},
                    {"id": "saw", "parent": "arm", "cut": [[5, -1, -1], [10, 1, 3]], "whole": true, "pivot": [7, 0, 0], "axis": [0, 1, 0], "kind": "saw", "spin": 2},
                    {"id": "bad", "parent": "nobody", "cut": [[0, 0, 0], [1, 1, 1]], "pivot": [0, 0, 0], "axis": [0, 0, 1]}
                ]
            }
        })
    }

    #[test]
    fn the_block_parses_parts_and_leaves_bad_ones_out() {
        let r = parse(&block()).unwrap();
        assert_eq!(r.sway, 1.5);
        let parts = &r.ships["Ship_A"];
        assert_eq!(parts.len(), 2, "the part with an unknown parent is left out");
        assert_eq!((parts[1].parent, parts[1].kind, parts[1].layer.as_str()), (Some(0), Kind::Saw, "A_Layer1"));
        assert_eq!(parts[1].mirror.as_deref(), Some("A_Layer2"), "a child inherits the root's mirror");
        assert!(parse(&Value::Null).is_none());
        assert!(super::super::Look::parse(&serde_json::json!({})).rigs.is_none(), "absent from the profile, nothing runs");
    }

    #[test]
    fn the_remaster_profile_lists_the_pirate_arms_claws_and_saws() {
        let profile: Value = serde_json::from_str(include_str!("../../../mods/remaster/data/render/look.json")).unwrap();
        let r = parse(&profile["rigs"]).expect("the remaster look names its rigs");
        for ship in [
            "Ship_Pirate_Galleon",
            "Ship_Pirate_Barque",
            "Ship_Pirate_Assault_Cutter",
            "Ship_Pirate_Gunboat",
            "Ship_Pirate_Carrack",
            "Ship_Pirate_Schooner",
            "Ship_Pirate_FastAttack",
        ] {
            let parts = r.ships.get(ship).unwrap_or_else(|| panic!("{ship} has a rig"));
            assert!(parts.iter().any(|p| p.kind == Kind::Arm), "{ship} has an arm");
            assert!(parts.iter().any(|p| matches!(p.kind, Kind::Claw | Kind::Saw)), "{ship} has a claw or a saw");
        }
    }

    #[test]
    fn mirrored_parts_flip_across_the_keel_and_keep_their_chain() {
        let r = parse(&block()).unwrap();
        let p = placed(&r.ships["Ship_A"]);
        assert_eq!(p.len(), 4);
        let port = on_layer(&p, "A_Layer2");
        assert_eq!(port.len(), 2);
        assert_eq!(port[1].parent, Some(0));
        assert_eq!(port[0].pivot, Vec3::new(-1.0, 0.0, 0.0));
        assert_eq!(port[0].pick, Some([Vec3::new(-10.0, -1.0, -1.0), Vec3::new(-1.0, 1.0, 3.0)]));
        assert_eq!(port[0].axis, Vec3::new(0.0, -1.0, 0.0));
    }

    /// A unit triangle at x offset `x` (model frame), as positions and indices appended to `pos`/`tris`.
    fn tri(pos: &mut Vec<[f32; 3]>, tris: &mut Vec<[usize; 3]>, x: f32) {
        let b = pos.len();
        pos.extend([[x, 0.0, 0.0], [x + 0.5, 0.0, 0.0], [x, 0.0, 0.5]]);
        tris.push([b, b + 1, b + 2]);
    }

    #[test]
    fn parts_take_whole_pieces_then_children_cut_from_their_parent() {
        let (mut pos, mut tris) = (vec![], vec![]);
        tri(&mut pos, &mut tris, 0.0); // hull, outside the pick
        tri(&mut pos, &mut tris, 2.0); // arm
        tri(&mut pos, &mut tris, 7.0); // saw
        let r = parse(&block()).unwrap();
        let parts = on_layer(&placed(&r.ships["Ship_A"]), "A_Layer1");
        assert_eq!(assign(&pos, &tris, &parts), vec![None, Some(0), Some(1)]);
        // a piece that reaches outside the pick box stays with the hull
        let (mut pos, mut tris) = (vec![], vec![]);
        tri(&mut pos, &mut tris, 0.8);
        tri(&mut pos, &mut tris, 1.2);
        pos[3] = pos[1]; // join the two triangles into one piece that starts at x 0.8
        assert_eq!(assign(&pos, &tris, &parts), vec![None, None]);
    }

    #[test]
    fn enemies_close_on_one_side_count_for_that_side() {
        let class = crate::data::Class { radius: 5.0, ..crate::fixed_tests::synthetic_class() };
        let lib = crate::combat::Library { classes: vec![class], guns: default(), bullets: default(), names: default(), clips: default() };
        let table = crate::alliance::Alliances::default();
        let (ea, eb) = (Entity::from_raw_u32(1).unwrap(), Entity::from_raw_u32(2).unwrap());
        let (a, b) = (Ship::new(0, crate::Side::Player), Ship::new(0, crate::Side::Enemy));
        let here = GlobalTransform::IDENTITY;
        let near = closeness(&lib, &table, &[(ea, &a, &here), (eb, &b, &GlobalTransform::from_xyz(20.0, 0.0, 0.0))], 20.0);
        assert_eq!(near[&ea], [0.5, 0.0, 0.5], "10 units of gap out of 20, to starboard");
        let near = closeness(&lib, &table, &[(ea, &a, &here), (eb, &b, &GlobalTransform::from_xyz(-14.0, 0.0, 0.0))], 20.0);
        assert_eq!(near[&ea], [0.0, 0.8, 0.8], "4 units of gap, to port");
        let near = closeness(&lib, &table, &[(ea, &a, &here), (eb, &b, &GlobalTransform::from_xyz(-50.0, 0.0, 0.0))], 20.0);
        assert_eq!(near[&ea], [0.0, 0.0, 0.0]);
    }
}
