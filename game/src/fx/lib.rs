//! Reading the exported effects: curves, primitives (emitters) and the library of loaded effects.

use bevy::prelude::*;
use serde_json::Value;
use std::collections::HashMap;

use crate::assets_dir;

/// The `curve` key list (time, value) of an exported interpolator; missing numbers read as 0.
pub fn curve_keys(v: &Value) -> Vec<(f32, f32)> {
    v["curve"].as_array().map(|a| a.iter().map(|k| (k[0].as_f64().unwrap_or(0.0) as f32, k[1].as_f64().unwrap_or(0.0) as f32)).collect()).unwrap_or_default()
}

#[derive(Clone, Default)]
pub(super) struct Curve(pub(super) Vec<(f32, f32)>, pub(super) Option<(f32, f32, u32)>, pub(super) bool);
impl Curve {
    pub(super) fn from(v: Option<&Value>) -> Curve {
        let keys = v.map(curve_keys);
        let looping = v.and_then(|v| v.get("loop")).and_then(|l| {
            let (start, end, count) = (l["StartLoopingT"].as_f64()? as f32, l["EndLoopingT"].as_f64()? as f32, l["NumberLoops"].as_u64()?);
            (start.is_finite() && end.is_finite() && end > start && count > 0).then_some((start, end, count.min(u32::MAX as u64) as u32))
        });
        Curve(keys.unwrap_or_default(), looping, v.is_some_and(|v| v["keys_only"] == true))
    }
    /// Index of the key interval time `t` falls in (the last key at or before it, after the loop mapping).
    pub(super) fn key_index(&self, t: f32) -> usize {
        let t = self.looped(t);
        self.0.iter().rposition(|k| k.0 <= t).unwrap_or(0)
    }
    pub(super) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
    pub(super) fn last_t(&self) -> f32 {
        self.0.last().map_or(0.0, |k| k.0)
    }
    /// `t` mapped through the authored loop; once the repeats are used up time carries on from the loop's end (decoded).
    pub(super) fn looped(&self, mut t: f32) -> f32 {
        if let Some((start, end, count)) = self.1 {
            let period = end - start;
            let done = ((t - start) / period).floor();
            if done >= count as f32 {
                t = end + (t - start - count as f32 * period);
            } else if done > 0.0 {
                t -= done * period;
            }
        }
        t
    }
    /// When a looped curve reaches its last key: its loops played out, then the tail after the loop (`last_t` without a loop).
    pub(super) fn end_t(&self) -> f32 {
        match self.1 {
            Some((start, end, count)) => self.last_t() + (count as f32 - 1.0) * (end - start),
            None => self.last_t(),
        }
    }
    /// The area under the curve from 0 to `t` (value x seconds), linear between keys and held outside them; loops are not followed.
    /// A rotation rate in degrees per second gives the angle turned.
    pub(super) fn integral(&self, t: f32) -> f32 {
        let k = &self.0;
        let Some(&(t0, v0)) = k.first() else { return 0.0 };
        let mut area = t.min(t0).max(0.0) * v0;
        for w in k.windows(2) {
            let (a, b) = (w[0].0.max(0.0), w[1].0.min(t));
            if b <= a {
                continue;
            }
            let slope = (w[1].1 - w[0].1) / (w[1].0 - w[0].0).max(1e-6);
            let (va, vb) = (w[0].1 + slope * (a - w[0].0), w[0].1 + slope * (b - w[0].0));
            area += (va + vb) * 0.5 * (b - a);
        }
        let last = k[k.len() - 1];
        area + (t - last.0.max(0.0)).max(0.0) * last.1
    }
    /// Linear between keys, with authored interval repeats; held outside the keys, `def` when empty.
    pub(super) fn at(&self, t: f32, def: f32) -> f32 {
        let t = self.looped(t);
        let k = &self.0;
        match k.len() {
            0 => def,
            1 => k[0].1,
            _ => {
                if t <= k[0].0 {
                    return k[0].1;
                }
                for w in k.windows(2) {
                    if t <= w[1].0 {
                        let f = (t - w[0].0) / (w[1].0 - w[0].0).max(1e-6);
                        return w[0].1 + (w[1].1 - w[0].1) * f;
                    }
                }
                k[k.len() - 1].1
            }
        }
    }
    /// The highest value on the curve. Engine exhaust size and throw often rise from 0, so the key at time 0 is not enough.
    pub(super) fn peak(&self) -> f32 {
        self.0.iter().fold(0.0, |m, (_, v)| m.max(*v))
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum Blend {
    Add,
    Alpha,
    Multiply,
}

/// Shortest lifetime (seconds) given to an effect whose life is worked out from its curves or `Duration`. Engine choice, not the original's.
const MIN_EFFECT_SECONDS: f32 = 0.05;
/// A particle's size when its primitive has no size curve (docs/re/effects.md "Particle quad").
pub(super) const DEFAULT_SIZE: f32 = 0.08;
/// Effect meshes drawn without a morph (exported by tools/export_effects.py too).
const STATIC_MESHES: [&str; 1] = ["Periscope_Layer1"];

pub(super) struct MorphMesh {
    pub(super) source: Vec<Vec3>,
    pub(super) destination: Vec<Vec3>,
    pub(super) uv: Vec<[f32; 2]>,
    pub(super) indices: Vec<u32>,
    pub(super) model: String,
    pub(super) weight: Curve,
}

pub(super) struct Prim {
    pub(super) mesh: Option<MorphMesh>,
    pub(super) duration: f32,
    pub(super) delay: f32,
    pub(super) ever: bool,
    pub(super) world: bool,
    pub(super) rate: Curve,
    pub(super) start: u32,
    pub(super) pos_t: [Curve; 3],
    pub(super) pos_r: Curve,
    pub(super) pos_l: Curve,
    pub(super) pos_le: Curve,
    pub(super) vel_t: [Curve; 3],
    pub(super) vel_r: Curve,
    pub(super) vel_l: Curve,
    pub(super) vel_le: Curve,
    pub(super) target_on: bool,
    pub(super) target_pos_velocity: bool,
    pub(super) angle_on: bool,
    pub(super) angle_pos_velocity: bool,
    pub(super) vel_ang_dir: [Curve; 3],
    pub(super) vel_ang_min: Curve,
    pub(super) vel_ang_max: Curve,
    pub(super) vel_ang_len: Curve,
    pub(super) vel_ang_len_err: Curve,
    pub(super) ang_dir: [Curve; 3],
    pub(super) ang_min: Curve,
    pub(super) ang_max: Curve,
    pub(super) ang_len: Curve,
    pub(super) ang_len_err: Curve,
    pub(super) tex: Option<usize>,
    /// Pseudo-billboards carry a second, "front" texture: seen along its axis the streak turns into this round glow.
    pub(super) tex2: Option<usize>,
    pub(super) blend: Blend,
    pub(super) size: Curve,
    pub(super) rgb: [Curve; 3],
    pub(super) alpha: Curve,
    pub(super) rect: Option<[Curve; 4]>,
    /// `DistanceSizeScaling`: (min distance, max distance, size multiply at the min distance), shrinking particles near the camera.
    pub(super) distance_scale: Option<[f32; 3]>,
    pub(super) flat: bool,
    pub(super) along_velocity: bool,
    pub(super) pseudo_dir: Option<Vec3>, // fixed streak axis in effect space (PseudoBillboardChunk)

    pub(super) life: Option<Curve>,
    pub(super) attract: Option<([Curve; 3], [Curve; 3])>,
    pub(super) fallback_life: f32,
    pub(super) low_rate: f32,       // LowDetailParticleRateMultiply
    pub(super) src: Option<usize>,  // spawn at the positions of this primitive's particles (invisible "source" emitters)
    pub(super) mesh_vertices: bool, // effect variable ASSIGN_RANDOM_POSITIONS_FROM_MESH_VERTEXES: add a random vertex of the owner's mesh to each spawn
    /// Rotate2DChunk: the quad turns in its own plane at this many degrees per second of the particle's age (PROVISIONAL: read as a
    /// rate, from the curves' shapes; docs/re/effects.md "Particle spin"). Empty: no turn.
    pub(super) spin: Curve,
    /// RenderToPrevParticleChunk PointToPrev: each particle is drawn as a band from the particle spawned before it to itself (the
    /// energy net's strands); the first draws nothing. PROVISIONAL, docs/re/effects.md "Strands to the previous particle".
    pub(super) to_prev: bool,
}
pub(super) struct Effect {
    pub(super) prims: Vec<Prim>,
}

#[derive(Resource)]
pub struct FxLib {
    pub(super) effects: HashMap<String, usize>,
    pub(super) list: Vec<Effect>,
    pub(super) tex_names: Vec<String>,
}

impl FxLib {
    /// Every loaded effect: its file name and the index `Fx::effect` reports.
    pub fn names(&self) -> impl Iterator<Item = (&str, usize)> {
        self.effects.iter().map(|(n, &i)| (n.as_str(), i))
    }

    /// The greatest particle size key on the effect (`SizeChunk`), over every primitive. Classic draws each engine flame at
    /// this size. 0 when the effect is unknown or no primitive has a size curve.
    pub fn particle_size(&self, name: &str) -> f32 {
        let Some(i) = self.effect_index(name) else { return 0.0 };
        self.list.get(i).map(|e| e.prims.iter().map(|p| p.size.peak()).fold(0.0, f32::max)).unwrap_or(0.0)
    }

    /// How far the effect throws a particle, in world units per second, before the ship's speed scales it. The greatest
    /// length key on its sphere velocity emitter or its angle velocity emitter, over every primitive. A curve's value at
    /// time 0 is not enough: engine exhausts rise from 0. 0 when the effect is unknown or neither emitter has a length.
    pub fn velocity_length(&self, name: &str) -> f32 {
        let Some(i) = self.effect_index(name) else { return 0.0 };
        self.list.get(i).map(|e| e.prims.iter().map(|p| p.vel_l.peak().max(p.vel_ang_len.peak())).fold(0.0, f32::max)).unwrap_or(0.0)
    }

    /// The effect's index. The ship data's name, or the same letters in another case (the index keeps the file's spelling).
    fn effect_index(&self, name: &str) -> Option<usize> {
        self.effects.get(name).copied().or_else(|| self.effects.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, &i)| i))
    }

    /// The file name of a particle texture (`ParticleGroup::texture`), as the effect names it (`ThickSmoke.tga`).
    pub fn texture_name(&self, texture: usize) -> Option<&str> {
        self.tex_names.get(texture).map(String::as_str)
    }

    /// A library of empty effects with these names (index = position), for tests that need effect names but no game data.
    #[cfg(test)]
    pub fn with_names(names: &[&str]) -> Self {
        Self { effects: names.iter().enumerate().map(|(i, n)| (n.to_string(), i)).collect(), list: names.iter().map(|_| Effect { prims: vec![] }).collect(), tex_names: vec![] }
    }

    /// `with_names` with these particle textures (index = position), for tests of what is drawn with which texture.
    #[cfg(test)]
    pub fn with_textures(mut self, textures: &[&str]) -> Self {
        self.tex_names = textures.iter().map(|t| t.to_string()).collect();
        self
    }
}

/// Game frame (x right, y bow, z up) -> Bevy (x, z, -y).
pub(super) fn conv(v: Vec3) -> Vec3 {
    crate::data::conv(v.x, v.y, v.z)
}

fn first(v: Option<&Value>) -> Option<&Value> {
    match v {
        Some(Value::Array(a)) => a.first(),
        other => other,
    }
}
fn get<'a>(v: &'a Value, path: &[&str]) -> Option<&'a Value> {
    let mut cur = v;
    for k in path {
        cur = first(Some(cur.get(*k)?))?;
    }
    Some(cur)
}
fn c3(v: Option<&Value>) -> [Curve; 3] {
    ["Value1Interpolator", "Value2Interpolator", "Value3Interpolator"].map(|k| Curve::from(v.and_then(|v| v.get(k))))
}

pub(super) fn parse_prim(p: &Value, tex_names: &mut Vec<String>) -> Prim {
    let flag = |k: &str| p[k].as_bool().unwrap_or(false);
    let num = |k: &str| p[k].as_f64().unwrap_or(0.0) as f32;
    let pe = p.get("PositionEmitter");
    let ve = p.get("VelocityEmitter");
    let pa = p.get("CHUNKDATA_POSITION_ANGLE_EMITTER");
    let va = p.get("CHUNKDATA_VELOCITY_ANGLE_EMITTER");
    // Per-spawn chunks (colour fader, size, rectangle, rotation) override the common ones; the original creates them per spawned
    // batch, so their curves run over the particle's own age (e.g. the engine's orange fade lives only here).
    let mut merged = p["CommonPropertiesChunk"].clone();
    if let (Some(m), Some(sp)) = (merged.as_object_mut(), p["SpawnedEachTimePropertiesChunk"].as_object()) {
        for (k, v) in sp {
            if k != "RenderNumInfos" && k != "MovementNumInfos" {
                m.insert(k.clone(), v.clone());
            }
        }
    }
    let cp = &merged;
    let mut texture = |t: &str| {
        let n = std::path::Path::new(t).file_stem().unwrap().to_string_lossy().to_lowercase();
        tex_names.iter().position(|x| *x == n).unwrap_or_else(|| {
            tex_names.push(n);
            tex_names.len() - 1
        })
    };
    let tex = get(cp, &["SimpleTextureChunk", "TextureName"]).and_then(|t| t.as_str()).map(&mut texture);
    let tex2 = cp.get("SimpleTextureChunk").and_then(|c| c.as_array()).and_then(|a| a.get(1)).and_then(|c| c["TextureName"].as_str()).map(&mut texture);
    let src = get(cp, &["BlendChunk", "BlendSource"]).and_then(|v| v.as_str()).unwrap_or("SRCALPHA");
    let dst = get(cp, &["BlendChunk", "BlendDestination"]).and_then(|v| v.as_str()).unwrap_or("INVSRCALPHA");
    let blend = if dst == "ONE" {
        Blend::Add
    } else if dst == "SRCCOLOR" || dst == "ZERO" {
        Blend::Multiply
    } else {
        let _ = src;
        Blend::Alpha
    };
    let cc = get(cp, &["ColorFaderChunk", "ColorInterpolator3Chunk"]);
    let rgb = c3(cc);
    let alpha = Curve::from(get(cp, &["ColorFaderChunk", "AlphaComponentChunk"]));
    let size = Curve::from(get(cp, &["SizeChunk", "SizeInterpolatorChunk"]));
    let rect = get(cp, &["Rectangle2dChunk"])
        .map(|r| ["TopLeftXInterpolatorChunk", "TopLeftYInterpolatorChunk", "BottomRightXInterpolatorChunk", "BottomRightYInterpolatorChunk"].map(|k| Curve::from(r.get(k))));
    let distance_scale = get(cp, &["DistanceSizeScaling"])
        .map(|d| ["Min distance scaling", "Max distance scaling", "min distance size multiply"].map(|k| d[k].as_f64().unwrap_or(f64::NAN) as f32))
        .filter(|d| d.iter().all(|v| v.is_finite()));
    let life = get(cp, &["ExpirationChunk", "ExpirationInterpolateChunk"]).map(|c| Curve::from(Some(c))).filter(|c| !c.is_empty());
    let attract = get(cp, &["AttractionChunk"]).map(|a| {
        (
            c3(a.get("PositionInterpolator3Chunk")),
            ["InterpolatorComponentAttractionConst", "InterpolatorComponentAttractionWithDist", "InterpolatorComponentAttractionWithDistSquared"].map(|k| Curve::from(a.get(k))),
        )
    });
    let rate = Curve::from(p.get("ParticleRateInterpolator"));
    let mut fl = [rgb[0].last_t(), rgb[1].last_t(), rgb[2].last_t(), alpha.last_t(), size.last_t()].into_iter().fold(0.0, f32::max);
    // A particle whose looped fade or size plays out within the primitive's duration lives until it has (EnergyNetOnSail: 40 one-second
    // pulses in a 42 s primitive). PROVISIONAL; loops far longer than the duration (lighthouse, buoy, nebula) keep the rule above.
    let looped = [&rgb[0], &rgb[1], &rgb[2], &alpha, &size].iter().map(|c| c.end_t()).fold(0.0, f32::max);
    if looped > fl && looped <= num("Duration") {
        fl = looped;
    }
    // PROVISIONAL: native no-expiration lifetime is unresolved.
    // shortcut: bound continuous, non-fading particles by authored duration; replace after recovering native expiry.
    // A start-only looping glow is a fixed pool, not a new emission every animation cycle.
    let start_only_loop = !rate.0.iter().any(|(_, r)| *r > 0.0) && [&rgb[0], &rgb[1], &rgb[2], &alpha, &size].iter().any(|c| c.1.is_some());
    let fallback_life = if start_only_loop {
        f32::INFINITY
    } else if fl > 0.0 {
        fl.max(MIN_EFFECT_SECONDS)
    } else if rate.0.iter().any(|(_, r)| *r > 0.0) {
        num("Duration").max(MIN_EFFECT_SECONDS)
    } else {
        f32::INFINITY
    };
    let src = p
        .get("CHUNKDATA_SOURCE_EMITTER")
        .filter(|s| s["CHUNKDATA_PARTICLE_SYSTEM_SOURCE_EMITTER_ENABLED"].as_bool() == Some(true))
        .and_then(|s| s["CHUNKDATA_PARTICLE_SYSTEM_SOURCE_EMITTER_INDEX"].as_u64())
        .map(|i| i as usize);
    // A mesh that does not morph is drawn as it is (the cloaked ship's periscope); the nebula meshes are drawn by nebula.rs.
    let mesh =
        get(p, &["CommonPropertiesChunk", "MeshChunk"]).filter(|m| m["UseMorph"] == true || m["SourceMeshName"].as_str().is_some_and(|n| STATIC_MESHES.contains(&n))).map(|m| {
            let src = m["SourceMeshName"].as_str().expect("Morph source mesh");
            let dst = if m["UseMorph"] == true { m["DestinationMeshName"].as_str().expect("Morph destination mesh") } else { src };
            let (source, uv, indices) = crate::data::mesh_geometry(assets_dir(), src).unwrap_or_else(|| panic!("Missing/invalid effect mesh {src}; regenerate effects"));
            let (destination, _, other_indices) = crate::data::mesh_geometry(assets_dir(), dst).unwrap_or_else(|| panic!("Missing/invalid effect mesh {dst}; regenerate effects"));
            assert!(source.len() == destination.len() && indices == other_indices, "Morph topology mismatch: {src} / {dst}");
            MorphMesh { source, destination, uv, indices, model: crate::data::model(&format!("{src}.glb")), weight: Curve::from(m.get("MeshWeightInterpolator")) }
        });
    Prim {
        mesh,
        tex2,
        duration: num("Duration"),
        delay: num("StartDelay"),
        ever: flag("Everlasting"),
        world: flag("UseWorldCoordInternaly"),
        rate,
        start: p["NumberParticlesAtStart"].as_u64().unwrap_or(0) as u32,
        pos_t: c3(pe.and_then(|e| e.get("EmitterTargetPositionInterpolator3"))),
        pos_r: Curve::from(pe.and_then(|e| e.get("RadiusInterpolator"))),
        pos_l: Curve::from(pe.and_then(|e| e.get("LengthInterpolator"))),
        pos_le: Curve::from(pe.and_then(|e| e.get("LengthErrorInterpolator"))),
        vel_t: c3(ve.and_then(|e| e.get("EmitterTargetPositionInterpolator3"))),
        vel_r: Curve::from(ve.and_then(|e| e.get("RadiusInterpolator"))),
        vel_l: Curve::from(ve.and_then(|e| e.get("LengthInterpolator"))),
        vel_le: Curve::from(ve.and_then(|e| e.get("LengthErrorInterpolator"))),
        target_on: flag("CHUNKDATA_ENABLE_TARGET_EMITTER"),
        target_pos_velocity: flag("CHUNKDATA_TARGET_EMITTER_USE_POSITION_FOR_VELOCITY"),
        angle_on: flag("CHUNKDATA_ENABLE_ANGLE_EMITTER"),
        angle_pos_velocity: flag("CHUNKDATA_ANGLE_EMITTER_USE_POSITION_FOR_VELOCITY"),
        vel_ang_dir: c3(va.and_then(|e| e.get("CHUNK_ANGLEEMITTER_TARGET_POSITION_INTERPOLATOR3"))),
        vel_ang_min: Curve::from(va.and_then(|e| e.get("CHUNK_ANGLEEMITTER_MIN_ANGLE"))),
        vel_ang_max: Curve::from(va.and_then(|e| e.get("CHUNK_ANGLEEMITTER_MAX_ANGLE"))),
        vel_ang_len: Curve::from(va.and_then(|e| e.get("CHUNK_ANGLEEMITTER_LENGTHINTERPOLATOR"))),
        vel_ang_len_err: Curve::from(va.and_then(|e| e.get("CHUNK_ANGLEEMITTER_LENGTHERRORINTERPOLATOR"))),
        ang_dir: c3(pa.and_then(|e| e.get("CHUNK_ANGLEEMITTER_TARGET_POSITION_INTERPOLATOR3"))),
        ang_min: Curve::from(pa.and_then(|e| e.get("CHUNK_ANGLEEMITTER_MIN_ANGLE"))),
        ang_max: Curve::from(pa.and_then(|e| e.get("CHUNK_ANGLEEMITTER_MAX_ANGLE"))),
        ang_len: Curve::from(pa.and_then(|e| e.get("CHUNK_ANGLEEMITTER_LENGTHINTERPOLATOR"))),
        ang_len_err: Curve::from(pa.and_then(|e| e.get("CHUNK_ANGLEEMITTER_LENGTHERRORINTERPOLATOR"))),
        tex,
        blend,
        size,
        rgb,
        alpha,
        rect,
        distance_scale,
        flat: cp.get("Flat").is_some(),
        along_velocity: get(cp, &["PseudoBillboardChunk", "PseudoDirectionUseVelocity"]).and_then(|v| v.as_bool()).unwrap_or(false),
        pseudo_dir: get(cp, &["PseudoBillboardChunk", "DirectionInterpolator3Chunk"]).map(|d| {
            let c = |k: &str| d.get(k).and_then(|c| c["curve"].get(0)).and_then(|p| p[1].as_f64()).unwrap_or(0.0) as f32;
            conv(Vec3::new(c("Value1Interpolator"), c("Value2Interpolator"), c("Value3Interpolator")))
        }),
        life,
        attract,
        fallback_life,
        low_rate: p["LowDetailParticleRateMultiply"].as_f64().unwrap_or(1.0) as f32,
        src,
        mesh_vertices: p["CHUNKDATA_CONST_ACCEPTS_EFFECT_VARIABLES_STRING_VECTOR - Element"].as_str() == Some("ASSIGN_RANDOM_POSITIONS_FROM_MESH_VERTEXES"),
        spin: Curve::from(get(cp, &["Rotate2DChunk", "RotationInterpolatorChunk"])),
        to_prev: get(cp, &["RenderToPrevParticleChunk", "PointToPrev"]).and_then(Value::as_bool).unwrap_or(false),
    }
}

/// The imported index, then any other `<name>.json` in the folder (an effect a mod adds is not in the imported index).
fn effect_names(dir: &std::path::Path, base: Option<&std::path::Path>) -> Vec<String> {
    let index = dir.join("index.json");
    let mut names: Vec<String> =
        crate::data::load_or_base(&index, base.map(|b| b.join("index.json")).as_deref(), "no effect index; the effect files are still read").unwrap_or_default();
    let mut extra: Vec<String> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| e.file_name().to_str()?.strip_suffix(".json").map(String::from))
        .filter(|n| n != "index" && !names.contains(n))
        .collect();
    extra.sort();
    names.extend(extra);
    names
}

impl FxLib {
    /// Reads every effect of `dir` (`base`: the same folder of the retail import, for a file a mod broke). An effect file that is
    /// missing or invalid is left out with one `error:` line naming it and its mod; the others load, and a lookup of the missing
    /// name finds nothing (no effect is played), as for any unknown effect.
    pub fn from_dir(dir: &std::path::Path, base: Option<&std::path::Path>) -> Self {
        let (mut effects, mut list, mut tex_names) = (HashMap::new(), vec![], vec![]);
        for n in effect_names(dir, base) {
            let file = format!("{n}.json");
            if !dir.join(&file).is_file() {
                eprintln!("error: {}: effect {n:?} is in the index but its file is missing; the effect is left out", dir.join(&file).display());
                continue;
            }
            let Some(j) = crate::data::load_or_base::<Value>(&dir.join(&file), base.map(|b| b.join(&file)).as_deref(), &format!("effect {n:?} is left out")) else { continue };
            let prims = match &j["Primitive"] {
                Value::Array(a) => a.iter().map(|p| parse_prim(p, &mut tex_names)).collect(),
                _ => vec![],
            };
            effects.insert(n, list.len());
            list.push(Effect { prims });
        }
        Self { effects, list, tex_names }
    }
}

impl FromWorld for FxLib {
    fn from_world(_: &mut World) -> Self {
        Self::from_dir(&assets_dir().join("fx"), Some(&crate::base_assets().join("fx")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fx::{ADDITIVE_SORT_BIAS, additive_material};

    #[test]
    #[ignore = "needs imported assets"]
    fn repair_meshes_have_matching_topology_and_deploy_retract_curves() {
        for name in ["Repair_Small", "Repair_Medium", "Repair_Large", "Repair_IC_Medium", "Repair_IC_Large"] {
            let doc: Value = serde_json::from_slice(&std::fs::read(assets_dir().join(format!("fx/{name}.json"))).unwrap()).unwrap();
            let prim = doc["Primitive"].as_array().unwrap().iter().map(|p| parse_prim(p, &mut vec![])).find(|p| p.mesh.is_some()).unwrap();
            let mesh = prim.mesh.unwrap();
            assert_eq!(mesh.source.len(), mesh.destination.len());
            assert!(mesh.source.iter().zip(&mesh.destination).any(|(a, b)| a.distance(*b) > 1.0));
            assert!(mesh.weight.at(prim.duration * 0.4, 0.0) >= 0.5, "{name} must deploy");
            assert!(mesh.weight.at(prim.duration, 0.0) < 0.01, "{name} must retract");
        }
        let material = additive_material(Handle::default());
        assert_eq!(material.base.alpha_mode, AlphaMode::Blend, "shader must leave source RGB unpremultiplied for ONE/ONE");
        assert!(material.base.depth_bias >= ADDITIVE_SORT_BIAS, "additive effects sort after alpha-blended sails (PT-05)");
    }

    #[test]
    fn effects_a_mod_adds_are_loaded_without_being_in_the_index() {
        let dir = std::env::temp_dir().join(format!("procyon-fx-names-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("index.json"), r#"["A"]"#).unwrap();
        for f in ["A.json", "ModEffect.json", "notes.txt"] {
            std::fs::write(dir.join(f), "{}").unwrap();
        }
        assert_eq!(effect_names(&dir, None), ["A", "ModEffect"]);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_bad_effect_file_is_left_out_or_replaced_by_the_base_and_the_others_load() {
        let root = std::env::temp_dir().join(format!("procyon-fx-bad-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (dir, base) = (root.join("mod"), root.join("base"));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::create_dir_all(&base).unwrap();
        std::fs::write(dir.join("index.json"), r#"["Good", "Syntax", "Shape", "Gone", "Kept"]"#).unwrap();
        let prim = r#"{"Primitive": [{}]}"#;
        std::fs::write(dir.join("Good.json"), prim).unwrap();
        std::fs::write(dir.join("Syntax.json"), "not json").unwrap();
        std::fs::write(dir.join("Shape.json"), "[1, 2]").unwrap_or_default();
        std::fs::write(dir.join("Kept.json"), "oops").unwrap();
        std::fs::write(base.join("Kept.json"), prim).unwrap();
        let lib = FxLib::from_dir(&dir, Some(&base));
        let mut names: Vec<_> = lib.effects.keys().map(String::as_str).collect();
        names.sort();
        // `Shape` is valid JSON of another shape: it loads as an effect without primitives, as before.
        assert_eq!(names, ["Good", "Kept", "Shape"]);
        assert_eq!(lib.list[lib.effects["Kept"]].prims.len(), 1, "the base file stands in for the broken one");
        // a broken index is reported and the folder's files are still found
        std::fs::write(dir.join("index.json"), r#"{"not": "a list"}"#).unwrap();
        assert!(FxLib::from_dir(&dir, None).effects.contains_key("Good"));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn malformed_mesh_buffers_fail_without_panicking() {
        let root = std::env::temp_dir().join(format!("procyon-mesh-test-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let path = root.join("badmesh.glb");
        std::fs::write(&path, []).unwrap();
        assert!(crate::data::mesh_geometry(&root, "badmesh").is_none());
        let json = serde_json::json!({"meshes":[{"primitives":[{"attributes":{"POSITION":0,"TEXCOORD_0":0},"indices":0}]}],"accessors":[{"bufferView":0,"count":1024,"componentType":5126}],"bufferViews":[{"byteOffset":200,"byteLength":12288}]});
        let encoded = serde_json::to_vec(&json).unwrap();
        let mut bytes = vec![0u8; 20];
        bytes[0..4].copy_from_slice(b"glTF");
        bytes[4..8].copy_from_slice(&2u32.to_le_bytes());
        bytes[16..20].copy_from_slice(b"JSON");
        bytes[12..16].copy_from_slice(&(encoded.len() as u32).to_le_bytes());
        bytes.extend(encoded);
        bytes.extend([0u8; 4]);
        bytes.extend(b"BIN\0");
        std::fs::write(&path, bytes).unwrap();
        assert!(crate::data::mesh_geometry(&root, "badmesh").is_none());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    #[ignore = "needs imported assets"]
    fn lifetime_fallback_preserves_start_only_source_pools_and_authored_expiration() {
        let lib = FxLib::from_world(&mut World::new());
        let marker = &lib.list[lib.effects["Docking_Point"]].prims[8];
        assert_eq!(marker.fallback_life, marker.duration);
        assert!(marker.life.is_none());
        let source = &lib.list[lib.effects["Damaged Section_Heavy"]].prims[0];
        assert!(source.fallback_life.is_infinite(), "start-only source particles remain available");
        let engine = &lib.list[lib.effects["NavyEngine_Light"]].prims[0];
        assert_eq!(engine.life.as_ref().unwrap().at(0.0, 0.0), 1.0, "explicit expiration is unchanged");
    }

    /// `fx/<name>.json` as the exporter writes it: one primitive.
    fn library_with(name: &str, primitive: Value) -> FxLib {
        library_with_many(&[(name, primitive)])
    }

    fn library_with_many(effects: &[(&str, Value)]) -> FxLib {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("procyon-fx-size-{}-{}-{n}", effects[0].0, std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let names: Vec<&str> = effects.iter().map(|(n, _)| *n).collect();
        std::fs::write(dir.join("index.json"), serde_json::to_string(&names).unwrap()).unwrap();
        for (name, primitive) in effects {
            std::fs::write(dir.join(format!("{name}.json")), serde_json::to_string(&serde_json::json!({"Primitive": [primitive]})).unwrap()).unwrap();
        }
        let lib = FxLib::from_dir(&dir, None);
        std::fs::remove_dir_all(dir).unwrap();
        lib
    }

    fn sized(size: f32) -> Value {
        serde_json::json!({"CommonPropertiesChunk": {"SizeChunk": {"SizeInterpolatorChunk": {"curve": [[0.0, size]]}}}})
    }

    #[test]
    fn an_engine_particle_size_is_the_highest_size_key() {
        let rising = library_with("NavyEngine_Medium", serde_json::json!({"CommonPropertiesChunk": {"SizeChunk": {"SizeInterpolatorChunk": {"curve": [[0.0, 0.0], [1.0, 0.4]]}}}}));
        assert_eq!(rising.particle_size("NavyEngine_Medium"), 0.4);
        assert_eq!(rising.particle_size("navyengine_medium"), 0.4, "the ship data's spelling still finds the file");
        assert_eq!(rising.particle_size("no such effect"), 0.0);
        let spawned = library_with(
            "NavyEngine_Light",
            serde_json::json!({
                "CommonPropertiesChunk": {},
                "SpawnedEachTimePropertiesChunk": {"SizeChunk": {"SizeInterpolatorChunk": {"curve": [[0.0, 0.2]]}}}
            }),
        );
        assert_eq!(spawned.particle_size("NavyEngine_Light"), 0.2);
        assert_eq!(library_with("Empty", serde_json::json!({})).particle_size("Empty"), 0.0);
        let mixed = library_with_many(&[("NavyEngine_Light", sized(0.2)), ("NavyEngine_Medium", sized(0.4))]);
        assert_eq!((mixed.particle_size("NavyEngine_Light"), mixed.particle_size("NavyEngine_Medium")), (0.2, 0.4));
    }

    #[test]
    fn an_exhaust_length_is_the_highest_key_not_the_value_at_time_zero() {
        let rising = library_with(
            "NavyEngine_ExtraHeavy",
            serde_json::json!({
                "VelocityEmitter": {"LengthInterpolator": {"curve": [[0.0, 0.0], [1.0, 16.0]]}}
            }),
        );
        assert_eq!(rising.velocity_length("NavyEngine_ExtraHeavy"), 16.0);
        assert_eq!(rising.velocity_length("navyengine_extraheavy"), 16.0, "the ship data's spelling still finds the file");
        assert_eq!(rising.velocity_length("no such effect"), 0.0);
        let listed = library_with("NavyEngine_Heavy", serde_json::json!({"VelocityEmitter": {"LengthInterpolator": {"curve": [[0.0, 8.0]]}}}));
        assert_eq!(listed.velocity_length("NavyEngine_Heavy"), 8.0);
        let angled = library_with(
            "NavyEngine_Medium",
            serde_json::json!({
                "CHUNKDATA_VELOCITY_ANGLE_EMITTER": {"CHUNK_ANGLEEMITTER_LENGTHINTERPOLATOR": {"curve": [[0.0, 4.0]]}}
            }),
        );
        assert_eq!(angled.velocity_length("NavyEngine_Medium"), 4.0);
        let constant = library_with("NavyEngine_Light", serde_json::json!({"VelocityEmitter": {"LengthInterpolator": {"curve": [[0.0, 2.0]]}}}));
        assert_eq!(constant.velocity_length("NavyEngine_Light"), 2.0);
    }

    #[test]
    #[ignore = "needs imported assets"]
    fn shipped_navy_engine_files_have_a_particle_size_and_velocity_length() {
        let lib = FxLib::from_world(&mut World::new());
        let size = |n: &str| lib.particle_size(n);
        let len = |n: &str| lib.velocity_length(n);
        let names = ["NavyEngine_Light", "NavyEngine_Medium", "NavyEngine_Heavy", "NavyEngine_ExtraHeavy"];
        let sizes: Vec<f32> = names.iter().map(|n| size(n)).collect();
        let lengths: Vec<f32> = names.iter().map(|n| len(n)).collect();
        assert!(sizes.windows(2).all(|w| w[0] > 0.0 && w[1] > w[0]), "sizes {sizes:?}");
        assert!(lengths.windows(2).all(|w| w[0] > 0.0 && w[1] > w[0]), "lengths {lengths:?}");
    }

    #[test]
    fn curve_repeats_only_the_authored_interval_and_resumes_after_finite_loops() {
        let c = Curve::from(Some(&serde_json::json!({"curve": [[0, 0], [1, 10], [3, 30], [4, 40]],
            "loop": {"StartLoopingT": 1, "EndLoopingT": 3, "NumberLoops": 2}})));
        assert_eq!(c.at(0.5, 0.0), 5.0);
        assert_eq!(c.at(2.0, 0.0), 20.0);
        assert_eq!(c.at(3.0, 0.0), 10.0);
        // Once the repeats are used up (at t = 5) time carries on from the loop's end (decoded), here into the held tail.
        assert_eq!(c.at(5.0, 0.0), 30.0);
        assert_eq!(c.at(5.5, 0.0), 35.0);
        assert_eq!(c.at(7.5, 0.0), 40.0);
        let invalid = Curve::from(Some(&serde_json::json!({"curve": [[0, 1]], "loop": {"StartLoopingT": 1, "EndLoopingT": 1, "NumberLoops": 2}})));
        assert!(invalid.1.is_none());
    }

    #[test]
    fn a_spin_rate_curve_integrates_to_the_angle_turned() {
        // Arcturian fire's shape: 600 deg/s easing to 0 over 0.3 s turns 90 degrees, then stops.
        let c = Curve::from(Some(&serde_json::json!({"curve": [[0.0, 600.0], [0.3, 0.0]]})));
        assert!((c.integral(0.15) - 67.5).abs() < 1e-3);
        assert!((c.integral(0.3) - 90.0).abs() < 1e-3);
        assert!((c.integral(2.0) - 90.0).abs() < 1e-3);
        // One key: a constant rate (the energy net's 200 deg/s).
        let one = Curve::from(Some(&serde_json::json!({"curve": [[0.0, 200.0]]})));
        assert!((one.integral(1.5) - 300.0).abs() < 1e-3);
        assert_eq!(Curve::from(None).integral(3.0), 0.0);
    }

    #[test]
    fn spin_and_strands_are_read_and_a_short_looped_fade_sets_the_life() {
        let p = serde_json::json!({
            "Duration": 42.0,
            "ParticleRateInterpolator": {"curve": [[0.0, 100.0], [0.1, 0.0]]},
            "CommonPropertiesChunk": {
                "RenderToPrevParticleChunk": {"PointToPrev": true},
                "SizeChunk": {"SizeInterpolatorChunk": {"curve": [[0.0, 0.1], [1.0, 0.1], [1.5, 0.0]],
                    "loop": {"StartLoopingT": 0.0, "EndLoopingT": 1.0, "NumberLoops": 40}}}
            },
            "SpawnedEachTimePropertiesChunk": {"Rotate2DChunk": {"RotationInterpolatorChunk": {"curve": [[0.0, -150.0]]}}}
        });
        let prim = parse_prim(&p, &mut vec![]);
        assert!(prim.to_prev);
        assert_eq!(prim.spin.at(0.0, 0.0), -150.0);
        // 39 more one-second loops after the first, then the half-second tail: 40.5 s, inside the 42 s primitive.
        assert!((prim.fallback_life - 40.5).abs() < 1e-4, "{}", prim.fallback_life);
        // The same loop repeated far past the duration keeps the unlooped length.
        let mut endless = p.clone();
        endless["CommonPropertiesChunk"]["SizeChunk"]["SizeInterpolatorChunk"]["loop"]["NumberLoops"] = serde_json::json!(999999);
        assert!((parse_prim(&endless, &mut vec![]).fallback_life - 1.5).abs() < 1e-4);
        assert!(!parse_prim(&serde_json::json!({}), &mut vec![]).to_prev);
    }

    #[test]
    #[ignore = "needs imported assets"]
    fn shell_sprites_carry_their_front_texture() {
        let doc: Value = serde_json::from_slice(&std::fs::read(assets_dir().join("fx/CannonBall_Med_Bullet_Particles.json")).unwrap()).unwrap();
        let mut names = vec![];
        let prim = parse_prim(&doc["Primitive"][0], &mut names);
        assert_eq!((names[prim.tex.unwrap()].as_str(), names[prim.tex2.unwrap()].as_str()), ("cannonballpseudo00", "cannonballfrontpseudo00"));
    }
}

#[cfg(test)]
#[cfg(test)]
mod keys_only_tests {
    use super::*;

    #[test]
    fn keys_only_curves_fire_once_per_key_interval_and_loops_continue_from_their_end() {
        let curve = Curve(vec![(0.0, 1.0), (0.5, 2.0), (1.0, 3.0)], Some((0.0, 2.0, 2)), true);
        let idx: Vec<usize> = [0.0, 0.2, 0.5, 0.7, 1.0, 1.9, 2.0, 2.6, 4.1, 5.0].iter().map(|t| curve.key_index(*t)).collect();
        // Second round restarts at key 0; after the two loops time carries on from the end (2.0): no further wraps.
        assert_eq!(idx, [0, 0, 1, 1, 2, 2, 0, 1, 2, 2]);
        assert_eq!(curve.looped(4.5), 2.5);
    }
}
