//! Not retail: asteroid look of the render profile (`asteroids` block). Ordinary rocks (`combat::Asteroid`) keep the
//! material they already wear — `surfaces` when that block is on, otherwise the classic standard material — and this block
//! only changes numbers that path already uses: a per-rock warm tint and brightness, a mesh-child scale, colour-texture
//! tiling, a stronger copy of the surfaces bump, and a little specular, emissive and extra rim. `mesh`, when enabled,
//! replaces each visible mesh child with one of a few shared procedural rocks (`asteroid_mesh.rs`) fitted to that mesh's
//! bounds. Nothing here writes the asteroid entity's transform, a collider, hit points or a spawn. An absent block, or one
//! whose every strength is neutral, changes nothing. Armed asteroids are bases, not `Asteroid`, so they are not touched.
//!
//! A custom rock shader used to replace this material. It drew about a quarter darker and flatter than Classic, its grain
//! and seams did not read at the mission 1 camera, and a vertex bulge self-shadowed (the prepass polygon bias is 0 and the
//! sun's sample bias does not cover the slope). That shader is gone.

use bevy::math::Affine2;
use bevy::prelude::*;
use serde_json::Value;

use super::surfaces::{SurfaceMaterial, SurfaceUniform};
use super::{Look, num, rgb};

/// How far `shine` of 1 pulls perceptual roughness down. The stock specular term then catches the sun.
const SHINE_ROUGHNESS: f32 = 0.45;
/// How far `shine` of 1 pushes reflectance up.
const SHINE_REFLECTANCE: f32 = 0.3;
/// Emissive colour (linear) when the profile names none. A warm stone, invisible while `glow` is 0.
const DEFAULT_GLOW: Vec3 = Vec3::new(0.86, 0.74, 0.52);
/// Extra rim colour (linear) when the profile names none. Mixed into the surfaces rim while `rim` is above 0.
const DEFAULT_RIM: Vec3 = Vec3::new(0.9, 0.78, 0.58);

/// The `asteroids` block. Neutral values leave the worn material's numbers alone.
#[derive(Clone, Debug, PartialEq)]
pub struct Asteroids {
    /// Multiplies the material colour. 1 = unchanged. Above 1 lifts the rock so crevice shading does not leave it darker
    /// than the classic white material.
    pub brightness: f32,
    /// How far each rock's colour may wander. The wander stays warm: red at or above white, blue below it. 0 = one multiplier.
    pub tint: f32,
    /// Half-range of the mesh child's uniform scale (0.12 = ±12%). 0 = the authored size. The asteroid entity is not scaled.
    pub vary: f32,
    /// Colour-texture UV scale. 1 = the authored UVs. The surfaces relief is read from that texture, so this also refines it.
    pub tile: f32,
    /// Multiplies the surfaces bump already on the material. 1 = unchanged. No effect without a `surfaces` block.
    pub detail: f32,
    /// Stock specular: lowers roughness and raises reflectance. 0 = the roughness the material already has.
    pub shine: f32,
    /// Stock emissive added on top of the material's, in `glow_color`. 0 = none.
    pub glow: f32,
    /// That emissive colour (linear).
    pub glow_color: Vec3,
    /// Extra fresnel strength added to the surfaces rim. 0 = the surfaces rim alone. No effect without a `surfaces` block.
    pub rim: f32,
    /// Colour mixed into the surfaces rim in proportion to `rim`.
    pub rim_color: Vec3,
    /// Not retail: 1 draws a breakup fragment at the simulation pose. Below 1 the mesh lags, so the pieces appear to
    /// separate and tumble more slowly. The asteroid entity, its collider and its velocity stay on the simulation.
    pub break_speed: f32,
    /// Not retail: Multiplies the dust puff's size. 1 = the size the mesh block already uses.
    pub puff_scale: f32,
    /// Not retail: Multiplies the dust puff's opacity. 1 = the authored alpha.
    pub puff_opacity: f32,
    /// Not retail: Multiplies the classic explosion's particle size when a rock breaks. 1 = authored. Other effects are not touched.
    pub explosion_scale: f32,
    /// Not retail: Multiplies that explosion's colour and alpha. 1 = the authored curves.
    pub explosion_opacity: f32,
    /// Not retail: Cap interiors leave the cut plane by this share of the piece. 0 = flat caps.
    pub fracture_roughness: f32,
    /// Not retail: Noise frequency of `fracture_roughness`.
    pub fracture_scale: f32,
    /// Not retail: How much lighter a fresh cap is than the weathered outside. 0 = the same colour.
    pub fracture_tint: f32,
    /// Not retail: Emissive strength on a fresh cap. 0 = no glow mesh.
    pub fracture_glow: f32,
    /// Not retail: Colour of that glow (linear).
    pub fracture_glow_color: Vec3,
    /// Not retail: Seconds for the glow to fade to nothing. The rock colour underneath is unchanged.
    pub fracture_cool_seconds: f32,
    /// Not retail: Emissive crack colour. Unused while `crack_glow` is 0.
    pub crack_color: Vec3,
    /// Not retail: Crack brightness. 0 = no cracks.
    pub crack_glow: f32,
    /// Not retail: Damage fraction (0 intact, 1 destroyed) before cracks appear.
    pub crack_onset: f32,
    /// Not retail: Seconds for a crack to cool from hot orange to a dark fissure. The fissure stays.
    pub crack_cool_secs: f32,
    /// Not retail: Spark quads at a weapon hit. 0 = none.
    pub spark_count: u32,
    /// Not retail: How long those sparks last.
    pub spark_seconds: f32,
    /// Not retail: How long the dark hit mark lasts.
    pub scorch_seconds: f32,
    /// Not retail: Opacity of that mark. 0 = no mark.
    pub scorch_dark: f32,
    /// Not retail: Opacity of the faint trail behind a fragment or chip. 0 = no trail.
    pub trail_alpha: f32,
    /// Not retail: Seconds a trail mote lasts.
    pub trail_seconds: f32,
    /// Not retail: Chance a rock gets mineral sparkles. 0 = none. Drawn from a hash, not the battle stream.
    pub glint_chance: f32,
    /// Not retail: Brightness of those sparkles.
    pub glint_glow: f32,
    /// Procedural stand-in meshes. None, or `enable` false: the authored mesh stays.
    pub mesh: Option<RockMesh>,
}

/// Shared procedural rocks. Off unless `enable` is true.
#[derive(Clone, Debug, PartialEq)]
pub struct RockMesh {
    pub enable: bool,
    /// How many shapes are built once and shared. A rock picks one from `seed` and its map id.
    pub variants: u32,
    /// Mixed into every variant, so a profile can shift the whole field.
    pub seed: u32,
    /// How far the surface may bulge in or out, as a share of the radius. 0 = a sphere before craters.
    pub lumpiness: f32,
    /// Craters stamped into each rock.
    pub craters: u32,
    /// How deep those craters cut, as a share of the radius.
    pub crater_depth: f32,
    /// Icosphere subdivisions. 4 is 500 triangles, 5 is 720, 7 is 1280, 9 is 2000. Clamped to 4..=9.
    pub subdiv: u32,
    /// Edges sharper than this many degrees keep a hard normal. Shallower edges are smoothed. Default 55.
    pub crease: f32,
    /// Breakup children are drawn as slices of the parent's rock. Off: they reuse the parent's whole shape.
    pub shards: bool,
    /// Extra non-colliding chunks, plus one dust puff, spawned where a rock breaks. 0 = none.
    pub debris: u32,
    /// How long those chunks last, in seconds.
    pub debris_seconds: f32,
}

impl Asteroids {
    /// A block that would change a pixel, a mesh-child scale, or the mesh itself.
    pub fn active(&self) -> bool {
        self.paints() || self.vary > 0.0 || self.break_looks() || self.mesh.as_ref().is_some_and(|m| m.enable)
    }

    /// Breakup drawing that is not the default: slower pieces, a smaller puff, or a quieter explosion.
    fn break_looks(&self) -> bool {
        self.break_speed != 1.0
            || self.puff_scale != 1.0
            || self.puff_opacity != 1.0
            || self.explosion_scale != 1.0
            || self.explosion_opacity != 1.0
            || self.fracture_roughness > 0.0
            || self.fracture_glow > 0.0
            || self.crack_glow > 0.0
            || self.spark_count > 0
            || self.scorch_dark > 0.0
            || self.trail_alpha > 0.0
            || self.glint_chance > 0.0
    }

    /// Colour, tiling, relief, specular, emissive or rim. Scale and the mesh swap are separate.
    fn paints(&self) -> bool {
        self.brightness != 1.0 || self.tint > 0.0 || self.tile != 1.0 || self.detail != 1.0 || self.shine > 0.0 || self.glow > 0.0 || self.rim > 0.0
    }
}

pub fn parse(v: &Value) -> Option<Asteroids> {
    v.is_object().then(|| Asteroids {
        brightness: num(&v["brightness"], 1.0).clamp(0.5, 2.0),
        tint: num(&v["tint"], 0.0).clamp(0.0, 0.5),
        vary: num(&v["vary"], 0.0).clamp(0.0, 0.2),
        tile: num(&v["tile"], 1.0).clamp(1.0, 4.0),
        detail: num(&v["detail"], 1.0).clamp(0.0, 2.0),
        shine: num(&v["shine"], 0.0).clamp(0.0, 1.0),
        glow: num(&v["glow"], 0.0).clamp(0.0, 0.25),
        glow_color: rgb(&v["glow_color"]).unwrap_or(DEFAULT_GLOW).max(Vec3::ZERO),
        rim: num(&v["rim"], 0.0).clamp(0.0, 1.5),
        rim_color: rgb(&v["rim_color"]).unwrap_or(DEFAULT_RIM).max(Vec3::ZERO),
        break_speed: num(&v["break_speed"], 1.0).clamp(0.05, 2.0),
        puff_scale: num(&v["puff_scale"], 1.0).clamp(0.0, 2.0),
        puff_opacity: num(&v["puff_opacity"], 1.0).clamp(0.0, 1.0),
        explosion_scale: num(&v["explosion_scale"], 1.0).clamp(0.0, 2.0),
        explosion_opacity: num(&v["explosion_opacity"], 1.0).clamp(0.0, 1.0),
        fracture_roughness: num(&v["fracture_roughness"], 0.0).clamp(0.0, 0.35),
        fracture_scale: num(&v["fracture_scale"], 1.0).clamp(0.1, 8.0),
        fracture_tint: num(&v["fracture_tint"], 0.0).clamp(0.0, 0.45),
        fracture_glow: num(&v["fracture_glow"], 0.0).clamp(0.0, 8.0),
        fracture_glow_color: rgb(&v["fracture_glow_color"]).unwrap_or(Vec3::new(1.0, 0.42, 0.12)).max(Vec3::ZERO),
        fracture_cool_seconds: num(&v["fracture_cool_seconds"], 6.0).clamp(0.2, 30.0),
        crack_color: rgb(&v["crack_color"]).unwrap_or(Vec3::new(1.0, 0.34, 0.08)).max(Vec3::ZERO),
        crack_glow: num(&v["crack_glow"], 0.0).clamp(0.0, 4.0),
        crack_onset: num(&v["crack_onset"], 0.2).clamp(0.0, 0.9),
        crack_cool_secs: num(&v["crack_cool_secs"], 15.0).clamp(1.0, 60.0),
        spark_count: count(&v["spark_count"], 0, 0, 24),
        spark_seconds: num(&v["spark_seconds"], 0.4).clamp(0.05, 3.0),
        scorch_seconds: num(&v["scorch_seconds"], 5.0).clamp(0.2, 20.0),
        scorch_dark: num(&v["scorch_dark"], 0.0).clamp(0.0, 1.0),
        trail_alpha: num(&v["trail_alpha"], 0.0).clamp(0.0, 0.5),
        trail_seconds: num(&v["trail_seconds"], 0.6).clamp(0.1, 3.0),
        glint_chance: num(&v["glint_chance"], 0.0).clamp(0.0, 1.0),
        glint_glow: num(&v["glint_glow"], 0.0).clamp(0.0, 4.0),
        mesh: v["mesh"].is_object().then(|| parse_mesh(&v["mesh"])),
    })
}

/// Child-local lag and spin correction that put a fragment's mesh at `scale` of the way from `spawn` to `current`.
/// `scale` 1 is no change. The entity transform itself is not this function's output.
pub(crate) fn fragment_lag(spawn: Transform, current: Transform, scale: f32) -> (Vec3, Quat) {
    let lag_local = current.rotation.inverse() * ((scale - 1.0) * (current.translation - spawn.translation));
    let delta = spawn.rotation.inverse() * current.rotation;
    let (axis, angle) = delta.to_axis_angle();
    let visual = if angle.abs() < 1e-5 { Quat::IDENTITY } else { Quat::from_axis_angle(axis, angle * scale) };
    let correction = current.rotation.inverse() * spawn.rotation * visual;
    (lag_local, correction)
}

fn count(v: &Value, default: u32, min: u32, max: u32) -> u32 {
    let n = v.as_u64().or_else(|| v.as_f64().map(|x| x.max(0.0) as u64)).unwrap_or(default as u64);
    n.clamp(min as u64, max as u64) as u32
}

fn parse_mesh(v: &Value) -> RockMesh {
    RockMesh {
        enable: v["enable"].as_bool().unwrap_or(false),
        variants: count(&v["variants"], 8, 1, 12),
        seed: count(&v["seed"], 1, 0, u32::MAX),
        lumpiness: num(&v["lumpiness"], 0.2).clamp(0.0, 0.45),
        craters: count(&v["craters"], 4, 0, 8),
        crater_depth: num(&v["crater_depth"], 0.12).clamp(0.0, 0.35),
        subdiv: count(&v["subdiv"], 7, 4, 9),
        crease: num(&v["crease"], 55.0).clamp(15.0, 85.0),
        shards: v["shards"].as_bool().unwrap_or(false),
        debris: count(&v["debris"], 0, 0, 24),
        debris_seconds: num(&v["debris_seconds"], 2.5).clamp(0.4, 8.0),
    }
}

/// 0..1 from the asteroid entity, so every mesh of one rock shares a tint and a size.
pub(crate) fn seed_of(entity: Entity) -> f32 {
    let mut x = entity.to_bits();
    x ^= x >> 30;
    x = x.wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x ^= x >> 27;
    ((x >> 40) as u32) as f32 / 16_777_216.0
}

fn fract(x: f32) -> f32 {
    x - x.floor()
}

/// Per-channel multiplier. `tint` 0 is `brightness` on every channel. Above 0 the rock stays warm-neutral:
/// red at or above `brightness`, blue below it.
pub(crate) fn color_scale(brightness: f32, tint: f32, seed: f32) -> Vec3 {
    let u = |salt: f32| fract(seed * salt);
    Vec3::new(1.0 + tint * (0.05 + 0.35 * u(17.13)), 1.0 + tint * (0.15 * (u(47.77) - 0.5)), 1.0 - tint * (0.05 + 0.3 * u(91.31))) * brightness
}

/// Uniform scale of a mesh child. `vary` 0 is 1, and the result stays inside `1 ± vary`.
pub(crate) fn scale_factor(vary: f32, seed: f32) -> f32 {
    1.0 + vary * (fract(seed * 13.37) * 2.0 - 1.0)
}

/// The asteroid this mesh belongs to: its map id, and whether `entity` is that physics root (its transform is the collider's).
fn rock_of(entity: Entity, parents: &Query<&ChildOf>, rocks: &Query<&crate::combat::Asteroid>) -> Option<(Entity, i64, bool)> {
    if let Ok(rock) = rocks.get(entity) {
        return Some((entity, rock.id, true));
    }
    parents.iter_ancestors(entity).find_map(|p| rocks.get(p).ok().map(|rock| (p, rock.id, false)))
}

fn paintable(mat: &StandardMaterial) -> bool {
    !mat.unlit && mat.base_color_texture.is_some() && matches!(mat.alpha_mode, AlphaMode::Opaque | AlphaMode::Mask(_))
}

fn paint_base(mat: &mut StandardMaterial, rock: &Asteroids, seed: f32) {
    let lin = mat.base_color.to_linear();
    let rgb = color_scale(rock.brightness, rock.tint, seed);
    mat.base_color = Color::LinearRgba(LinearRgba::new(lin.red * rgb.x, lin.green * rgb.y, lin.blue * rgb.z, lin.alpha));
    if rock.tile != 1.0 {
        mat.uv_transform = Affine2::from_scale(Vec2::splat(rock.tile)) * mat.uv_transform;
    }
    if rock.shine > 0.0 {
        mat.perceptual_roughness = (mat.perceptual_roughness - rock.shine * SHINE_ROUGHNESS).clamp(0.02, 1.0);
        mat.reflectance = (mat.reflectance + rock.shine * SHINE_REFLECTANCE).clamp(0.0, 1.0);
    }
    if rock.glow > 0.0 {
        let e = mat.emissive;
        let g = rock.glow_color * rock.glow;
        mat.emissive = LinearRgba::new(e.red + g.x, e.green + g.y, e.blue + g.z, e.alpha);
    }
}

fn paint_extension(u: &mut SurfaceUniform, rock: &Asteroids) {
    u.params.x *= rock.detail;
    if rock.rim > 0.0 {
        let sum = u.rim.w + rock.rim;
        let mixed = (u.rim.truncate() * u.rim.w + rock.rim_color * rock.rim) / sum;
        u.rim = mixed.extend(sum);
    }
}

fn scale_child(tf: &mut Transform, vary: f32, seed: f32, physics_root: bool) {
    if vary > 0.0 && !physics_root {
        tf.scale *= scale_factor(vary, seed);
    }
}

/// Applied once. Replacing the material handle makes it `Added` again next frame; this marks the mesh so that second pass stops.
#[derive(Component)]
struct RockLook;

/// The shared rocks, built once when the profile turns `mesh` on. `shards[variant][slot]` is that rock sliced for a breakup child.
#[derive(Resource)]
struct RockLibrary {
    handles: Vec<Handle<Mesh>>,
    shards: Vec<Vec<Handle<Mesh>>>,
    /// Cap-only overlay, same space as `shards`, for the cooling fracture glow. Unused while `fracture_glow` is 0.
    glows: Vec<Vec<Handle<Mesh>>>,
    chunk: Handle<Mesh>,
    puff: Handle<Mesh>,
    puff_mat: Handle<StandardMaterial>,
}

/// A cosmetic chip or dust puff. No collider and no `Asteroid`, so it is not part of the battle.
#[derive(Component)]
struct Debris {
    velocity: Vec3,
    spin: Vec3,
    life: f32,
    age: f32,
    /// World scale at full size. Chunks hold this until they shrink away; the puff grows up to it.
    start: f32,
    /// True for the dust puff, which grows in over the first moment so it shows after the flash.
    puff: bool,
}

pub fn plugin(app: &mut App, look: &Look) {
    if !look.asteroids.as_ref().is_some_and(Asteroids::active) {
        return;
    }
    if look.asteroids.as_ref().is_some_and(|a| a.mesh.as_ref().is_some_and(|m| m.enable)) {
        app.add_systems(Startup, build_library);
        if look.asteroids.as_ref().is_some_and(|a| a.mesh.as_ref().is_some_and(|m| m.debris > 0)) {
            app.add_systems(Update, (cosmetic_debris, drift_debris));
        }
    }
    if look.surfaces.is_some() {
        app.add_systems(Update, (style_surfaces, style_classic).chain().after(super::surfaces::surfaces));
    } else {
        app.add_systems(Update, style_classic);
    }
    // After the mesh fit, so the stored child pose already includes it. The entity transform is never written.
    app.add_systems(Update, (lag_fragments, tone_break_fx, cool_fractures, damage_cracks, impact_marks, dust_trails, fade_billboards, mineral_glints).after(style_classic));
}

fn glow_of(rock: &Asteroids) -> Glow {
    Glow { strength: rock.fracture_glow, color: rock.fracture_glow_color, seconds: rock.fracture_cool_seconds }
}

fn carve_of(spec: &RockMesh, rock: &Asteroids) -> super::asteroid_mesh::RockCarve {
    super::asteroid_mesh::RockCarve {
        seed: spec.seed,
        lumpiness: spec.lumpiness,
        craters: spec.craters,
        crater_depth: spec.crater_depth,
        subdiv: spec.subdiv,
        crease: spec.crease,
        fracture_roughness: rock.fracture_roughness,
        fracture_scale: rock.fracture_scale,
        fracture_tint: rock.fracture_tint,
    }
}

fn build_library(mut commands: Commands, mut meshes: ResMut<Assets<Mesh>>, mut images: ResMut<Assets<Image>>, mut materials: ResMut<Assets<StandardMaterial>>, look: Res<Look>) {
    let Some(rock) = look.asteroids.clone() else { return };
    let Some(spec) = rock.mesh.clone().filter(|m| m.enable) else { return };
    let carve = carve_of(&spec, &rock);
    let handles: Vec<_> = (0..spec.variants).map(|i| meshes.add(super::asteroid_mesh::build_rock(carve, i))).collect();
    let (shards, glows) = if spec.shards {
        let mut shards = Vec::new();
        let mut glows = Vec::new();
        for i in 0..spec.variants {
            let mut row = Vec::new();
            let mut grow = Vec::new();
            for slot in 0..10 {
                let (mesh, _, glow) = super::asteroid_mesh::build_shard(carve, i, slot);
                row.push(meshes.add(mesh));
                grow.push(meshes.add(glow));
            }
            shards.push(row);
            glows.push(grow);
        }
        (shards, glows)
    } else {
        (Vec::new(), Vec::new())
    };
    let chip = super::asteroid_mesh::RockCarve { subdiv: 4, ..carve };
    let (chunk_mesh, _, _) = super::asteroid_mesh::build_shard(chip, 0, 1);
    let chunk = meshes.add(chunk_mesh);
    let puff = meshes.add(super::asteroid_mesh::puff_quad());
    let puff_tex = images.add(super::asteroid_mesh::puff_image());
    let puff_opacity = look.asteroids.as_ref().map(|a| a.puff_opacity).unwrap_or(1.0);
    let mut puff_mat = StandardMaterial { base_color_texture: Some(puff_tex), unlit: true, alpha_mode: AlphaMode::Blend, cull_mode: None, double_sided: true, ..default() };
    if (puff_opacity - 1.0).abs() > 1e-4 {
        let c = puff_mat.base_color.to_linear();
        puff_mat.base_color = Color::linear_rgba(c.red, c.green, c.blue, c.alpha * puff_opacity);
    }
    let puff_mat = materials.add(puff_mat);
    commands.insert_resource(RockLibrary { handles, shards, glows, chunk, puff, puff_mat });
}

fn cosmetic_debris(
    mut commands: Commands,
    look: Res<Look>,
    library: Option<Res<RockLibrary>>,
    fresh: Query<(Entity, &crate::combat::BreakShard), Added<crate::combat::BreakShard>>,
    children: Query<&Children>,
    surfaces: Query<&MeshMaterial3d<super::surfaces::SurfaceMaterial>>,
    standards: Query<&MeshMaterial3d<StandardMaterial>>,
    plain: Res<Assets<StandardMaterial>>,
) {
    let Some(spec) = look.asteroids.as_ref().and_then(|a| a.mesh.as_ref()).filter(|m| m.enable && m.debris > 0) else { return };
    let Some(library) = library.as_deref() else { return };
    let speed = look.asteroids.as_ref().map(|a| a.break_speed).unwrap_or(1.0).max(0.05);
    let puff_key = look.asteroids.as_ref().map(|a| a.puff_scale).unwrap_or(1.0);
    // Slower pieces need longer before the chips fade, or they disappear while still on top of each other.
    let life = spec.debris_seconds / speed;
    let mut seen = Vec::new();
    for (_, shard) in &fresh {
        let rock = copied_rock_material(shard.parent, &children, &surfaces, &standards, &plain);
        // Every child of one rock breaks at the same point. One burst, not one per slot.
        if seen.iter().any(|at: &Vec3| at.distance_squared(shard.at) < 0.01) {
            continue;
        }
        seen.push(shard.at);
        for i in 0..spec.debris {
            let dir = super::asteroid_mesh::chip_dir(i, spec.seed);
            // 6% to 12% of the parent's full size. The chunk mesh is the unit cube, two units across.
            let frac = 0.06 + 0.06 * (i as f32 / spec.debris.max(1) as f32);
            let scale = (frac * shard.extent * 0.5).max(0.05);
            let spin = dir.cross(Vec3::Y).normalize_or(Vec3::X) * (1.6 + frac * 8.0) * speed;
            let tf = Transform::from_translation(shard.at + dir * shard.extent * (0.2 + frac)).with_scale(Vec3::splat(scale));
            let debris = Debris { velocity: dir * shard.extent * (0.55 + frac) * speed, spin, life, age: 0.0, start: scale, puff: false };
            match &rock {
                Some(Copied::Surface(mat)) => {
                    commands.spawn((Mesh3d(library.chunk.clone()), MeshMaterial3d(mat.clone()), tf, debris, crate::combat::Transient));
                }
                Some(Copied::Plain(mat)) => {
                    commands.spawn((Mesh3d(library.chunk.clone()), MeshMaterial3d(mat.clone()), tf, debris, crate::combat::Transient));
                }
                None => {}
            }
        }
        // Above the cut, about half the parent, so it is outside the pieces once the flash thins. It does not cast.
        let puff_scale = ((shard.extent * 0.5).max(1.5)) * puff_key;
        commands.spawn((
            Mesh3d(library.puff.clone()),
            MeshMaterial3d(library.puff_mat.clone()),
            Transform::from_translation(shard.at + Vec3::Y * shard.extent * 0.35).with_scale(Vec3::splat(puff_scale)),
            Debris { velocity: Vec3::Y * shard.extent * 0.12 * speed, spin: Vec3::ZERO, life, age: 0.0, start: puff_scale, puff: true },
            crate::combat::Transient,
            bevy::light::NotShadowCaster,
        ));
    }
}

enum Copied {
    Surface(Handle<super::surfaces::SurfaceMaterial>),
    Plain(Handle<StandardMaterial>),
}

fn copied_rock_material(
    parent: Entity,
    children: &Query<&Children>,
    surfaces: &Query<&MeshMaterial3d<super::surfaces::SurfaceMaterial>>,
    standards: &Query<&MeshMaterial3d<StandardMaterial>>,
    plain: &Assets<StandardMaterial>,
) -> Option<Copied> {
    // The glTF mesh is a grandchild of the asteroid (scene node, then primitive), and sometimes the asteroid entity
    // itself. A lit surfaces material wins over a classic standard one. An unlit or untextured material is not a rock.
    // `iter_descendants` does not stop on a cycle (Bevy's own warning). The old walk stopped after 64 nodes
    // including the root, so 63 descendants is that same bound and a loop cannot hang the frame.
    let mut classic = None;
    for e in std::iter::once(parent).chain(children.iter_descendants(parent).take(63)) {
        if let Ok(mat) = surfaces.get(e) {
            return Some(Copied::Surface(mat.0.clone()));
        }
        if classic.is_none()
            && let Ok(mat) = standards.get(e)
            && plain.get(&mat.0).is_some_and(|m| m.base_color_texture.is_some() && !m.unlit)
        {
            classic = Some(Copied::Plain(mat.0.clone()));
        }
    }
    classic
}

fn drift_debris(
    mut commands: Commands,
    time: Res<Time>,
    cams: Query<&GlobalTransform, (With<Camera3d>, With<crate::MainCamera>)>,
    mut bits: Query<(Entity, &mut Transform, &mut Debris)>,
) {
    let dt = time.delta_secs();
    let cam = cams.iter().next().map(|c| c.translation());
    for (e, mut tf, mut bit) in &mut bits {
        tf.translation += bit.velocity * dt;
        if bit.puff
            && let Some(cam) = cam
            && cam.distance_squared(tf.translation) > 1e-4
        {
            tf.look_at(cam, Vec3::Y);
        } else {
            let spin = bit.spin.length();
            if spin > 1e-4 {
                tf.rotate(Quat::from_axis_angle(bit.spin / spin, spin * dt));
            }
        }
        bit.age += dt;
        let u = (bit.age / bit.life.max(0.05)).clamp(0.0, 1.0);
        let mut scale = bit.start;
        if bit.puff {
            // Already most of its size: the flash covers the first moment, and a puff that grows up from nothing never reads.
            let appear = (bit.age / 0.6).clamp(0.0, 1.0);
            scale *= 0.85 + 0.15 * appear;
        }
        if u > 0.7 {
            scale *= 1.0 - (u - 0.7) / 0.3;
        }
        tf.scale = Vec3::splat(scale.max(0.0));
        if bit.age >= bit.life {
            commands.entity(e).try_despawn();
        }
    }
}

/// Swaps the mesh. `Some((applied, index))` is the fracture-glow input, and only when the swap landed,
/// which is when the glow used to be spawned.
fn replace_mesh(
    commands: &mut Commands,
    entity: Entity,
    mesh: &Mesh3d,
    tf: &mut Transform,
    physics_root: bool,
    root: Entity,
    id: i64,
    spec: &RockMesh,
    assets: &mut Assets<Mesh>,
    library: &RockLibrary,
    shards: &Query<&crate::combat::BreakShard>,
) -> Option<(bool, usize)> {
    if library.handles.is_empty() {
        return None;
    }
    let (min, max) = assets.get(&mesh.0).and_then(super::asteroid_mesh::bounds)?;
    let index = super::asteroid_mesh::variant(spec.seed, spec.variants, id, root) as usize % library.handles.len();
    let broken = shards.get(root).ok();
    let (piece, applied) = if let Some(s) = broken.filter(|_| spec.shards) {
        let slot = s.slot as usize;
        match library.shards.get(index).and_then(|row| row.get(slot % row.len().max(1))).cloned() {
            Some(handle) => (handle, true),
            None => (library.handles[index].clone(), false),
        }
    } else {
        (library.handles[index].clone(), false)
    };
    if physics_root {
        // The mesh shares the collider's entity. Bake the size into the vertices and leave the transform alone.
        let src = assets.get(&piece).cloned()?;
        let baked = super::asteroid_mesh::bake_into(&src, min, max);
        commands.entity(entity).try_insert(Mesh3d(assets.add(baked)));
        return Some((applied, index));
    }
    commands.entity(entity).try_insert(Mesh3d(piece));
    *tf = super::asteroid_mesh::fit(*tf, min, max);
    Some((applied, index))
}

#[derive(Clone, Copy)]
struct Glow {
    strength: f32,
    color: Vec3,
    seconds: f32,
}

/// Fresh cap overlay. Vertex colour is hottest on the rim. The material cools in `cool_fractures`.
/// `RockLook` keeps `style_classic` from treating this unlit sheet as a retail cut and hiding it.
#[derive(Component)]
struct FractureHot {
    strength: f32,
    color: Vec3,
    life: f32,
    age: f32,
    mat: Handle<StandardMaterial>,
}

/// Unlit materials draw only `base_color`. Strength therefore scales the rgb, not `emissive`.
fn unlit_glow(color: Vec3, strength: f32, alpha: f32) -> Color {
    Color::linear_rgba(color.x * strength, color.y * strength, color.z * strength, alpha)
}

/// Parent `bundle` only if `parent` is still alive when the command runs. A rock that broke this frame
/// must not take a `ChildOf` (that command panics once the entity is gone).
fn attach<B: Bundle>(commands: &mut Commands, parent: Entity, bundle: B) {
    commands.entity(parent).queue_silenced(move |mut entity: EntityWorldMut| {
        let id = entity.id();
        entity.world_scope(|world| {
            world.spawn((bundle, ChildOf(id)));
        });
    });
}

fn spawn_fracture_glow(
    commands: &mut Commands,
    entity: Entity,
    applied: bool,
    broken: Option<&crate::combat::BreakShard>,
    index: usize,
    library: &RockLibrary,
    glow: Glow,
    mats: &mut Assets<StandardMaterial>,
    meshes: &mut Assets<Mesh>,
    bake: Option<(Vec3, Vec3)>,
) {
    if !applied || glow.strength <= 0.0 {
        return;
    }
    let Some(s) = broken else { return };
    let slot = s.slot as usize;
    let Some(src) = library.glows.get(index).and_then(|row| row.get(slot % row.len().max(1))).cloned() else { return };
    // A mesh on the asteroid entity is baked into the retail bounds. The glow sheet has to use that same map or it sits inside the rock.
    let gmesh = if let Some((min, max)) = bake {
        let Some(sheet) = meshes.get(&src).cloned() else { return };
        meshes.add(super::asteroid_mesh::bake_into(&sheet, min, max))
    } else {
        src
    };
    let mat = mats.add(StandardMaterial {
        base_color: unlit_glow(glow.color, glow.strength, 1.0),
        emissive: LinearRgba::rgb(glow.color.x * glow.strength, glow.color.y * glow.strength, glow.color.z * glow.strength),
        unlit: true,
        alpha_mode: AlphaMode::Blend,
        depth_bias: 1.0,
        cull_mode: None,
        double_sided: true,
        ..default()
    });
    attach(
        commands,
        entity,
        (
            Mesh3d(gmesh),
            MeshMaterial3d(mat.clone()),
            FractureHot { strength: glow.strength, color: glow.color, life: glow.seconds, age: 0.0, mat },
            RockLook,
            Transform::IDENTITY,
            bevy::light::NotShadowCaster,
        ),
    );
}

fn cool_fractures(mut commands: Commands, time: Res<Time>, mut hot: Query<(Entity, &mut FractureHot)>, mut mats: ResMut<Assets<StandardMaterial>>) {
    let dt = time.delta_secs();
    for (e, mut h) in &mut hot {
        h.age += dt;
        let u = (1.0 - h.age / h.life.max(0.05)).clamp(0.0, 1.0);
        if let Some(mut m) = mats.get_mut(&h.mat) {
            m.emissive = LinearRgba::rgb(h.color.x * h.strength * u, h.color.y * h.strength * u, h.color.z * h.strength * u);
            m.base_color = unlit_glow(h.color, h.strength * u, u);
        }
        if h.age >= h.life {
            commands.entity(e).try_despawn();
        }
    }
}

/// Not retail: 0 below `onset`, then rising to 1 at full damage.
pub(crate) fn crack_strength(damage: f32, onset: f32) -> f32 {
    let onset = onset.clamp(0.0, 0.95);
    if damage <= onset { 0.0 } else { ((damage - onset) / (1.0 - onset)).clamp(0.0, 1.0) }
}

/// Not retail: one weapon impact on the drawn rock, in that mesh's local space. The direction stays put as the rock tumbles.
#[derive(Clone, Copy)]
struct ImpactSite {
    dir: Vec3,
    weight: f32,
    seed: u32,
    /// Seconds since this site was last hit. Reset on a new hit or a merge. Cooling uses game time.
    age: f32,
}

#[derive(Component)]
struct CrackMem {
    max_hp: f32,
    shown: f32,
    mesh: Handle<Mesh>,
    mat: Handle<StandardMaterial>,
    /// Entity that carries the drawn rock mesh. The crack child is parented here so it shares that mesh's fit and tumble.
    host: Option<Entity>,
    crack: Option<Entity>,
    /// Not retail: impact sites the crack network grows from. Capped so a long fight does not rebuild without bound.
    impacts: Vec<ImpactSite>,
    /// World hit points waiting until the drawn mesh exists, so the site can be stored in that mesh's local space.
    pending: Vec<Vec3>,
    /// Bumped when a site is added or merged, so the mesh rebuilds even if overall strength barely moved.
    revision: u32,
    drawn_revision: u32,
    /// Which impact site each crack vertex belongs to, so cooling can recolour one site without rebuilding the mesh.
    site_of: Vec<u8>,
    /// Position of each crack vertex along its arm, 0 at the core and 1 at the tip.
    along: Vec<f32>,
    /// Game seconds since the crack colours were last written.
    cool_wait: f32,
}

const IMPACT_CAP: usize = 8;
/// About 28 degrees: a later hit this close grows the same crack instead of starting another.
const IMPACT_MERGE: f32 = 0.88;

fn crack_material(rock: &Asteroids, strength: f32) -> StandardMaterial {
    // Unlit, and white, so the vertex-colour gradient is what is drawn. `crack_glow` still scales that brightness.
    let glow = rock.crack_glow * (1.6 + 0.5 * strength);
    StandardMaterial {
        base_color: Color::linear_rgba(glow, glow, glow, 1.0),
        emissive: LinearRgba::rgb(glow, glow, glow),
        unlit: true,
        alpha_mode: AlphaMode::Blend,
        depth_bias: 4.0,
        cull_mode: None,
        double_sided: true,
        ..default()
    }
}

fn empty_cracks(max_hp: f32) -> CrackMem {
    CrackMem {
        max_hp,
        shown: 0.0,
        mesh: Handle::default(),
        mat: Handle::default(),
        host: None,
        crack: None,
        impacts: Vec::new(),
        pending: Vec::new(),
        revision: 0,
        drawn_revision: 0,
        site_of: Vec::new(),
        along: Vec::new(),
        cool_wait: 0.0,
    }
}

/// Not retail: add a hit, or grow the site already within about 28 degrees.
fn note_impact(sites: &mut Vec<ImpactSite>, dir: Vec3, seed: u32) {
    let dir = dir.normalize_or(Vec3::Y);
    if let Some(site) = sites.iter_mut().find(|s| s.dir.dot(dir) > IMPACT_MERGE) {
        site.weight = (site.weight + 1.0).min(6.0);
        site.age = 0.0;
        return;
    }
    if sites.len() >= IMPACT_CAP
        && let Some((i, _)) = sites.iter().enumerate().min_by(|a, b| a.1.weight.total_cmp(&b.1.weight))
    {
        sites.swap_remove(i);
    }
    sites.push(ImpactSite { dir, weight: 1.0, seed, age: 0.0 });
}

/// Heat left on a site: 1 just hit, 0 once `cool` seconds of game time have passed.
fn site_heat(age: f32, cool: f32) -> f32 {
    (1.0 - age / cool.max(0.2)).clamp(0.0, 1.0)
}

/// Rewrite crack vertex colours from each site's age. Geometry stays put.
fn paint_crack_heat(mesh: &mut Mesh, sites: &[ImpactSite], site_of: &[u8], along: &[f32], tint: Vec3, cool: f32) {
    let Some(bevy::mesh::VertexAttributeValues::Float32x4(cols)) = mesh.attribute_mut(Mesh::ATTRIBUTE_COLOR) else { return };
    for (i, col) in cols.iter_mut().enumerate() {
        let site = site_of.get(i).copied().unwrap_or(0) as usize;
        let heat = sites.get(site).map(|s| site_heat(s.age, cool)).unwrap_or(0.0);
        let t = along.get(i).copied().unwrap_or(1.0);
        *col = crack_tint(tint, t, heat);
    }
}

fn crack_bounds(mesh: &Mesh) -> Option<bevy::camera::primitives::Aabb> {
    let bevy::mesh::VertexAttributeValues::Float32x3(pos) = mesh.attribute(Mesh::ATTRIBUTE_POSITION)? else { return None };
    let mut min = Vec3::splat(f32::MAX);
    let mut max = Vec3::splat(f32::MIN);
    for p in pos {
        let v = Vec3::from_array(*p);
        min = min.min(v);
        max = max.max(v);
    }
    (min.x <= max.x).then(|| bevy::camera::primitives::Aabb::from_min_max(min, max))
}

fn spawn_crack_mesh(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    mats: &mut Assets<StandardMaterial>,
    rock: &Asteroids,
    host: Entity,
    strength: f32,
    surface: &DrawnRock,
    sites: &[ImpactSite],
    tint: Vec3,
) -> (Entity, Handle<Mesh>, Handle<StandardMaterial>) {
    let (built, _, _) = crack_mesh(strength, surface, sites, tint, rock.crack_cool_secs);
    let bounds = crack_bounds(&built);
    let mesh = meshes.add(built);
    let mat = mats.add(crack_material(rock, strength));
    let mut crack = commands.spawn((Mesh3d(mesh.clone()), MeshMaterial3d(mat.clone()), RockLook, Transform::IDENTITY, bevy::light::NotShadowCaster, ChildOf(host)));
    if let Some(bounds) = bounds {
        crack.insert(bounds);
    }
    (crack.id(), mesh, mat)
}

/// Drawn rock mesh in its own local space. Cracks are parented to `entity` so fit, scene node and tumble apply.
struct DrawnRock {
    entity: Entity,
    pos: Vec<Vec3>,
    idx: Vec<u32>,
}

fn mesh_indices(mesh: &Mesh) -> Vec<u32> {
    match mesh.indices() {
        Some(bevy::mesh::Indices::U32(ix)) => ix.clone(),
        Some(bevy::mesh::Indices::U16(ix)) => ix.iter().copied().map(u32::from).collect(),
        None => Vec::new(),
    }
}

/// The entity whose mesh is the drawn rock. Dressing meshes are left out.
fn drawn_host(
    root: Entity,
    crack: Option<&Handle<Mesh>>,
    children: &Query<&Children>,
    mesh_ids: &Query<&Mesh3d>,
    styled: &Query<(), With<RockLook>>,
    skip: &Query<(), Or<(With<FractureHot>, With<Billboard>, With<Glint>, With<Scorch>, With<Debris>)>>,
    assets: &Assets<Mesh>,
) -> Option<DrawnRock> {
    let mut best: Option<(DrawnRock, bool)> = None;
    let mut stack = vec![root];
    while let Some(e) = stack.pop() {
        if let Ok(kids) = children.get(e) {
            stack.extend(kids.iter());
        }
        if skip.contains(e) {
            continue;
        }
        let Ok(mesh) = mesh_ids.get(e) else { continue };
        if crack.is_some_and(|c| c.id() == mesh.0.id()) {
            continue;
        }
        let Some(asset) = assets.get(&mesh.0) else { continue };
        let Some(bevy::mesh::VertexAttributeValues::Float32x3(pos)) = asset.attribute(Mesh::ATTRIBUTE_POSITION) else { continue };
        let rock = DrawnRock { entity: e, pos: pos.iter().map(|p| Vec3::from_array(*p)).collect(), idx: mesh_indices(asset) };
        let styled_mesh = styled.contains(e);
        let better = match &best {
            None => true,
            Some((prev, was_styled)) => (styled_mesh && !*was_styled) || (styled_mesh == *was_styled && rock.pos.len() > prev.pos.len()),
        };
        if better {
            best = Some((rock, styled_mesh));
        }
    }
    best.map(|(rock, _)| rock)
}

fn mesh_centre(pos: &[Vec3]) -> Vec3 {
    if pos.is_empty() {
        return Vec3::ZERO;
    }
    pos.iter().copied().sum::<Vec3>() / pos.len() as f32
}

fn mesh_extent(pos: &[Vec3], centre: Vec3) -> f32 {
    pos.iter().map(|p| (*p - centre).length()).fold(0.2, f32::max)
}

/// Outermost hit of the ray `origin + t * dir` against the drawn triangles, with that triangle's outward normal.
fn ray_surface(pos: &[Vec3], idx: &[u32], origin: Vec3, dir: Vec3) -> Option<(Vec3, Vec3)> {
    let dir = dir.normalize_or(Vec3::Y);
    let mut best_t = f32::NEG_INFINITY;
    let mut best = None;
    let mut i = 0;
    while i + 2 < idx.len() {
        let (ia, ib, ic) = (idx[i] as usize, idx[i + 1] as usize, idx[i + 2] as usize);
        i += 3;
        let (Some(&a), Some(&b), Some(&c)) = (pos.get(ia), pos.get(ib), pos.get(ic)) else { continue };
        let Some(t) = ray_triangle(origin, dir, a, b, c) else { continue };
        if t > best_t {
            best_t = t;
            let mut n = (b - a).cross(c - a).normalize_or(dir);
            if n.dot(dir) < 0.0 {
                n = -n;
            }
            best = Some((origin + dir * t, n));
        }
    }
    best
}

fn ray_triangle(origin: Vec3, dir: Vec3, a: Vec3, b: Vec3, c: Vec3) -> Option<f32> {
    let e1 = b - a;
    let e2 = c - a;
    let p = dir.cross(e2);
    let det = e1.dot(p);
    if det.abs() < 1e-8 {
        return None;
    }
    let inv = 1.0 / det;
    let tvec = origin - a;
    let u = tvec.dot(p) * inv;
    if !(0.0..=1.0).contains(&u) {
        return None;
    }
    let q = tvec.cross(e1);
    let v = dir.dot(q) * inv;
    if v < 0.0 || u + v > 1.0 {
        return None;
    }
    let t = e2.dot(q) * inv;
    (t > 1e-5).then_some(t)
}

fn surface_point(rock: &DrawnRock, centre: Vec3, dir: Vec3, lift: f32) -> (Vec3, Vec3) {
    let dir = dir.normalize_or(Vec3::Y);
    if let Some((hit, normal)) = ray_surface(&rock.pos, &rock.idx, centre, dir) {
        return (hit + normal * lift, normal);
    }
    // A missed ray still lands on the nearest triangle, never on the convex-hull support plane.
    let probe = centre + dir;
    if let Some((hit, normal)) = nearest_surface(&rock.pos, &rock.idx, probe) {
        return (hit + normal * lift, normal);
    }
    let fallback = rock.pos.iter().copied().max_by(|a, b| (*a - centre).dot(dir).total_cmp(&(*b - centre).dot(dir))).unwrap_or(centre + dir);
    let normal = (fallback - centre).normalize_or(dir);
    (fallback + normal * lift, normal)
}

fn nearest_surface(pos: &[Vec3], idx: &[u32], point: Vec3) -> Option<(Vec3, Vec3)> {
    let mut best = None;
    let mut best_d = f32::MAX;
    let mut i = 0;
    while i + 2 < idx.len() {
        let (ia, ib, ic) = (idx[i] as usize, idx[i + 1] as usize, idx[i + 2] as usize);
        i += 3;
        let (Some(&a), Some(&b), Some(&c)) = (pos.get(ia), pos.get(ib), pos.get(ic)) else { continue };
        let hit = closest_on_triangle(point, a, b, c);
        let d = hit.distance_squared(point);
        if d < best_d {
            best_d = d;
            let mut n = (b - a).cross(c - a).normalize_or(Vec3::Y);
            if n.dot(hit) < 0.0 {
                n = -n;
            }
            best = Some((hit, n));
        }
    }
    best
}

fn closest_on_triangle(p: Vec3, a: Vec3, b: Vec3, c: Vec3) -> Vec3 {
    let ab = b - a;
    let ac = c - a;
    let ap = p - a;
    let d1 = ab.dot(ap);
    let d2 = ac.dot(ap);
    if d1 <= 0.0 && d2 <= 0.0 {
        return a;
    }
    let bp = p - b;
    let d3 = ab.dot(bp);
    let d4 = ac.dot(bp);
    if d3 >= 0.0 && d4 <= d3 {
        return b;
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        return a + ab * (d1 / (d1 - d3));
    }
    let cp = p - c;
    let d5 = ab.dot(cp);
    let d6 = ac.dot(cp);
    if d6 >= 0.0 && d5 <= d6 {
        return c;
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        return a + ac * (d2 / (d2 - d6));
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        return b + (c - b) * ((d4 - d3) / ((d4 - d3) + (d5 - d6)));
    }
    let denom = 1.0 / (va + vb + vc);
    a + ab * (vb * denom) + ac * (vc * denom)
}

fn paint_crack(mat: &mut StandardMaterial, rock: &Asteroids, strength: f32) {
    let styled = crack_material(rock, strength);
    mat.emissive = styled.emissive;
    mat.base_color = styled.base_color;
}

/// Emissive cracks in the rock's local frame. Reads hit points and impact messages and does not write either.
/// A rock first seen intact keeps `CrackMem` so later damage can still spawn the mesh.
fn damage_cracks(
    mut commands: Commands,
    look: Res<Look>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut mats: ResMut<Assets<StandardMaterial>>,
    mut started: MessageReader<crate::fx::EffectStarted>,
    // Child rocks spawned when a parent breaks carry `BreakShard` and still take weapon hits, so they crack like any other rock.
    mut rocks: Query<(Entity, &crate::combat::Asteroid, Option<&mut CrackMem>)>,
    children: Query<&Children>,
    mesh_ids: Query<&Mesh3d>,
    styled: Query<(), With<RockLook>>,
    skip: Query<(), Or<(With<FractureHot>, With<Billboard>, With<Glint>, With<Scorch>, With<Debris>)>>,
    poses: Query<&GlobalTransform>,
    cams: Query<&GlobalTransform, (With<Camera3d>, With<crate::MainCamera>)>,
    time: Res<Time>,
) {
    let Some(rock) = look.asteroids.as_ref().filter(|a| a.crack_glow > 0.0) else {
        started.read().for_each(|_| {});
        return;
    };
    let hits: Vec<(Entity, Vec3)> = started.read().filter_map(|ev| ev.host.map(|host| (host, ev.at))).collect();
    let cam = cams.iter().next().map(|c| c.translation());
    let wants_mesh = rock.mesh.as_ref().is_some_and(|m| m.enable);
    for (e, body, mem) in &mut rocks {
        let max_hp = mem.as_ref().map(|m| m.max_hp).unwrap_or(body.hp).max(body.hp).max(1e-3);
        let damage = (1.0 - body.hp / max_hp).clamp(0.0, 1.0);
        let strength = crack_strength(damage, rock.crack_onset);
        let crack_handle = mem.as_ref().map(|m| &m.mesh);
        let host = drawn_host(e, crack_handle, &children, &mesh_ids, &styled, &skip, &meshes);
        let host_ready = host.as_ref().is_some_and(|rock| !rock.pos.is_empty() && rock.idx.len() >= 3);
        // The Remaster mesh is swapped in after the first frames. Wait for it so cracks are built in that mesh's local space.
        if wants_mesh && !host_ready {
            if let Some(mut mem) = mem {
                mem.max_hp = max_hp;
                for (host_e, at) in &hits {
                    if *host_e == e {
                        mem.pending.push(*at);
                    }
                }
            } else {
                let mut fresh = empty_cracks(max_hp);
                for (host_e, at) in &hits {
                    if *host_e == e {
                        fresh.pending.push(*at);
                    }
                }
                commands.entity(e).try_insert(fresh);
            }
            continue;
        }
        let rock_mesh = host.unwrap_or_else(|| DrawnRock { entity: e, pos: (0..48).map(|i| hash_dir(0xC0FFEE, i) * body.radius.max(0.2)).collect(), idx: Vec::new() });
        let host_e = rock_mesh.entity;
        let centre = mesh_centre(&rock_mesh.pos);
        let host_gt = poses.get(host_e).ok().copied();
        let mut owned = mem.is_none().then(|| empty_cracks(max_hp));
        let insert = owned.is_some();
        let mem = match mem {
            Some(mem) => mem.into_inner(),
            None => owned.as_mut().expect("crack record"),
        };
        mem.max_hp = max_hp;
        let dt = time.delta_secs();
        for site in &mut mem.impacts {
            site.age += dt;
        }
        mem.cool_wait += dt;
        let before = mem.impacts.len();
        let weight_before: f32 = mem.impacts.iter().map(|s| s.weight).sum();
        if let Some(gt) = host_gt {
            let pending = std::mem::take(&mut mem.pending);
            for at in pending.into_iter().chain(hits.iter().filter(|(host, _)| *host == e).map(|(_, at)| *at)) {
                let local = gt.affine().inverse().transform_point3(at);
                let dir = (local - centre).normalize_or(Vec3::Y);
                let (hit, _) = surface_point(&rock_mesh, centre, dir, 0.0);
                let seed = e.to_bits() as u32 ^ at.x.to_bits() ^ at.y.to_bits().rotate_left(7);
                note_impact(&mut mem.impacts, (hit - centre).normalize_or(dir), seed);
            }
        }
        if mem.impacts.len() != before || (mem.impacts.iter().map(|s| s.weight).sum::<f32>() - weight_before).abs() > 0.01 {
            mem.revision = mem.revision.wrapping_add(1);
        }
        // Damage with no recorded hit (a script that writes hit points, or area damage with no blast message) still gets a seeded site.
        // The camera bias is applied once, in the rock's local frame, and the site is not re-aimed later.
        if mem.impacts.is_empty() && (strength > 0.0 || damage > 0.0) {
            let seed = e.to_bits() as u32;
            let face = cam.and_then(|cam| {
                let gt = host_gt?;
                let local = gt.affine().inverse().transform_point3(cam) - centre;
                (local.length_squared() > 1e-6).then(|| local.normalize())
            });
            note_impact(&mut mem.impacts, facing_site(hash_dir(seed, 1), face), seed);
            if damage > 0.35 {
                note_impact(&mut mem.impacts, facing_site(hash_dir(seed, 4), face), seed ^ 0x51);
            }
            mem.revision = mem.revision.wrapping_add(1);
        }
        // A first hit draws a short crack even before `crack_onset`. Growth after that follows the onset curve.
        let drawn = if !mem.impacts.is_empty() && damage > 0.0 { strength.max(0.16) } else { 0.0 };
        let spawned = mem.mesh != Handle::default();
        if !spawned {
            if drawn > 0.0 {
                let (crack, mesh, mat) = spawn_crack_mesh(&mut commands, &mut meshes, &mut mats, rock, host_e, drawn, &rock_mesh, &mem.impacts, rock.crack_color);
                let (_, site_of, along) = crack_mesh(drawn, &rock_mesh, &mem.impacts, rock.crack_color, rock.crack_cool_secs);
                mem.shown = drawn;
                mem.mesh = mesh;
                mem.mat = mat;
                mem.host = Some(host_e);
                mem.crack = Some(crack);
                mem.drawn_revision = mem.revision;
                mem.site_of = site_of;
                mem.along = along;
                mem.cool_wait = 0.0;
            }
            if insert {
                commands.entity(e).try_insert(owned.take().expect("crack record"));
            }
            continue;
        }
        let rebuild = (mem.shown - drawn).abs() > 0.08 || mem.host != Some(host_e) || mem.drawn_revision != mem.revision;
        if rebuild && drawn > 0.0 {
            mem.shown = drawn;
            mem.host = Some(host_e);
            mem.drawn_revision = mem.revision;
            let (built, site_of, along) = crack_mesh(drawn, &rock_mesh, &mem.impacts, rock.crack_color, rock.crack_cool_secs);
            let bounds = crack_bounds(&built);
            mem.site_of = site_of;
            mem.along = along;
            mem.cool_wait = 0.0;
            if let Some(mut mesh) = meshes.get_mut(&mem.mesh) {
                *mesh = built;
            }
            if let Some(crack) = mem.crack {
                commands.entity(crack).try_insert(ChildOf(host_e));
                // The mesh asset changed under the child. Drop the cached bounds so the new crack is not culled as the old one.
                commands.entity(crack).remove::<bevy::camera::primitives::Aabb>();
                if let Some(bounds) = bounds {
                    commands.entity(crack).try_insert(bounds);
                }
            }
        }
        if mem.mat != Handle::default()
            && let Some(mut mat) = mats.get_mut(&mem.mat)
        {
            paint_crack(&mut mat, rock, drawn.max(strength));
        }
        // Recolour a few times a second while anything is still cooling. Once every site is cool, leave the mesh alone.
        let cooling = mem.impacts.iter().any(|s| s.age < rock.crack_cool_secs);
        if spawned
            && !rebuild
            && cooling
            && mem.cool_wait >= 0.25
            && let Some(mut mesh) = meshes.get_mut(&mem.mesh)
        {
            paint_crack_heat(&mut mesh, &mem.impacts, &mem.site_of, &mem.along, rock.crack_color, rock.crack_cool_secs);
            mem.cool_wait = 0.0;
        } else if spawned
            && !cooling
            && mem.cool_wait > 0.0
            && let Some(mut mesh) = meshes.get_mut(&mem.mesh)
        {
            paint_crack_heat(&mut mesh, &mem.impacts, &mem.site_of, &mem.along, rock.crack_color, rock.crack_cool_secs);
            mem.cool_wait = 0.0;
        }
        if insert {
            commands.entity(e).try_insert(owned.take().expect("crack record"));
        }
    }
}

/// Not retail: jagged cracks grown from impact sites, each vertex on the drawn surface.
fn crack_mesh(strength: f32, rock: &DrawnRock, sites: &[ImpactSite], tint: Vec3, cool: f32) -> (Mesh, Vec<u8>, Vec<f32>) {
    let mut pos = Vec::new();
    let mut col = Vec::new();
    let mut nrm = Vec::new();
    let mut ix = Vec::new();
    let mut site_of = Vec::new();
    let mut along = Vec::new();
    let centre = mesh_centre(&rock.pos);
    let extent = mesh_extent(&rock.pos, centre);
    let lift = (extent * 0.008).max(0.01);
    for (si, site) in sites.iter().enumerate() {
        let arms = (3.0 + site.weight + strength * 1.5).clamp(3.0, 5.0) as u32;
        let width = extent * (0.010 + 0.008 * strength) * (0.75 + 0.15 * site.weight);
        let heat = site_heat(site.age, cool);
        for arm in 0..arms {
            let yaw = super::beams::hash(site.seed, arm.wrapping_mul(3).wrapping_add(1)) * std::f32::consts::TAU;
            let vary = 0.62 + 0.7 * super::beams::hash(site.seed, arm ^ 0x2b);
            // One or two arms run farther across the face so the mark is not a star of equal spokes.
            let long = if arm < 2 { 1.55 } else { 1.0 };
            let reach = (0.14 + 0.20 * strength + 0.04 * site.weight) * vary * long;
            let segs = (6.0 + strength * 2.0 + vary * 2.0 + if arm < 2 { 1.0 } else { 0.0 }).clamp(6.0, 10.0) as u32;
            push_crack_arm(
                &mut pos,
                &mut col,
                &mut nrm,
                &mut ix,
                &mut site_of,
                &mut along,
                rock,
                centre,
                site.dir,
                yaw,
                segs,
                reach,
                width,
                lift,
                tint,
                heat,
                site.seed,
                arm,
                si as u8,
            );
            // Short micro-forks off the arm, plus the longer forks on the first two arms.
            let forks = if arm < 2 { 2 } else { 1 };
            for fork in 0..forks {
                let fork_yaw = yaw + (if fork == 0 { 0.85 } else { -0.7 }) + super::beams::hash(site.seed, arm ^ (5 + fork)) * 0.6;
                let short = if fork == 0 && arm < 2 { 0.42 } else { 0.22 };
                push_crack_arm(
                    &mut pos,
                    &mut col,
                    &mut nrm,
                    &mut ix,
                    &mut site_of,
                    &mut along,
                    rock,
                    centre,
                    site.dir,
                    fork_yaw,
                    2 + fork,
                    reach * short,
                    width * 0.55,
                    lift,
                    tint,
                    heat,
                    site.seed ^ 0x9e37,
                    arm.wrapping_add(fork + 3),
                    si as u8,
                );
            }
        }
    }
    let mesh = Mesh::new(bevy::mesh::PrimitiveTopology::TriangleList, bevy::asset::RenderAssetUsages::default())
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, pos)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, nrm)
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, col)
        .with_inserted_indices(bevy::mesh::Indices::U32(ix));
    (mesh, site_of, along)
}

/// One jagged arm. Width tapers to a point, and the colour cools from the core to the tip.
#[expect(clippy::too_many_arguments, reason = "one crack arm: path, width, lift and colour")]
fn push_crack_arm(
    pos: &mut Vec<[f32; 3]>,
    col: &mut Vec<[f32; 4]>,
    nrm: &mut Vec<[f32; 3]>,
    ix: &mut Vec<u32>,
    site_of: &mut Vec<u8>,
    along: &mut Vec<f32>,
    rock: &DrawnRock,
    centre: Vec3,
    origin: Vec3,
    yaw: f32,
    segs: u32,
    reach: f32,
    width: f32,
    lift: f32,
    tint: Vec3,
    heat: f32,
    seed: u32,
    salt: u32,
    site: u8,
) {
    let side0 = origin.cross(Vec3::Y).normalize_or(Vec3::X);
    let bitan = origin.cross(side0).normalize_or(Vec3::Z);
    let heading = (side0 * bevy::math::ops::cos(yaw) + bitan * bevy::math::ops::sin(yaw)).normalize_or(side0);
    let mut dir = origin;
    let mut prev: Option<(Vec3, Vec3, Vec3, f32)> = None;
    for s in 0..=segs {
        let t = s as f32 / segs.max(1) as f32;
        if s > 0 {
            // Alternate the bend so the arm zig-zags instead of bowing one way.
            let wobble = (super::beams::hash(seed, salt.wrapping_mul(17).wrapping_add(s)) - 0.5) * 1.15;
            let jitter = if s % 2 == 0 { wobble.abs() } else { -wobble.abs() };
            let step = reach / segs.max(1) as f32;
            let turn = (heading * bevy::math::ops::cos(jitter) + origin.cross(heading).normalize_or(bitan) * bevy::math::ops::sin(jitter)).normalize_or(heading);
            dir = (dir + turn * step).normalize_or(dir);
        }
        let (point, normal) = surface_point(rock, centre, dir, lift);
        let thick = 0.72 + 0.55 * super::beams::hash(seed, salt.wrapping_mul(9).wrapping_add(s ^ 4));
        let w = width * thick * (1.0 - t).max(0.04);
        if let Some((prev_p, prev_n, prev_side, prev_w)) = prev {
            let tangent = (point - prev_p).normalize_or(heading);
            let n = (prev_n + normal).normalize_or(normal);
            let side = tangent.cross(n).normalize_or(prev_side);
            let (a0, na) = surface_point(rock, centre, (prev_p - centre - side * prev_w).normalize_or(dir), lift);
            let (a1, _) = surface_point(rock, centre, (prev_p - centre + side * prev_w).normalize_or(dir), lift);
            let (b0, _) = surface_point(rock, centre, (point - centre - side * w).normalize_or(dir), lift);
            let (b1, nb) = surface_point(rock, centre, (point - centre + side * w).normalize_or(dir), lift);
            let t0 = (s - 1) as f32 / segs.max(1) as f32;
            let c0 = crack_tint(tint, t0, heat);
            let c1 = crack_tint(tint, t, heat);
            let base = pos.len() as u32;
            for (p, c, nn, u) in [(a0, c0, na, t0), (a1, c0, na, t0), (b1, c1, nb, t), (b0, c1, nb, t)] {
                pos.push(p.to_array());
                col.push(c);
                nrm.push(nn.to_array());
                site_of.push(site);
                along.push(u);
            }
            ix.extend([base, base + 1, base + 2, base, base + 2, base + 3]);
            prev = Some((point, normal, side, w));
        } else {
            prev = Some((point, normal, heading.cross(normal).normalize_or(side0), w));
        }
    }
}

fn crack_tint(tint: Vec3, t: f32, heat: f32) -> [f32; 4] {
    let core = Vec3::new(1.0, 0.78, 0.28);
    let tip = Vec3::new(0.45, 0.12, 0.04);
    let hot = (core.lerp(tip, t) * tint.max(Vec3::splat(0.15))).min(Vec3::splat(1.4));
    // Cooled fissure: dark rock-brown, still drawn, with almost no glow.
    let cold = Vec3::new(0.07, 0.045, 0.03).lerp(Vec3::new(0.04, 0.03, 0.025), t);
    let rgb = cold.lerp(hot, heat);
    let alpha = (0.72 - 0.18 * t) + heat * (0.23 - 0.37 * t);
    [rgb.x, rgb.y, rgb.z, alpha.clamp(0.45, 0.95)]
}

/// Not retail: pull a fallback site onto the camera-facing half, once, when the site is created.
fn facing_site(dir: Vec3, face: Option<Vec3>) -> Vec3 {
    let dir = dir.normalize_or(Vec3::Y);
    let Some(face) = face else { return dir };
    if dir.dot(face) >= 0.35 { dir } else { (dir * 0.25 + face).normalize_or(face) }
}

fn hash_dir(seed: u32, i: u32) -> Vec3 {
    // Same salts as before (`i` and `i ^ 0x51` through `beams::hash`). The sphere map is shared.
    super::asteroid_mesh::sphere_dir(super::beams::hash(seed, i), super::beams::hash(seed, i ^ 0x51))
}

/// How `start` grows with age fraction `u`. The two expressions are the old spark and mote curves, unchanged.
#[derive(Clone, Copy)]
enum BillboardScale {
    /// `start * (1 + (grow - 1) * u)`.
    Grow(f32),
    /// `start * (1.15 - 0.35 * u)`.
    Trail,
}

/// A camera-facing quad: hit dust and trail motes. Drift is optional; the scale curve is per kind.
#[derive(Component)]
struct Billboard {
    drift: Option<Vec3>,
    age: f32,
    life: f32,
    start: f32,
    scale: BillboardScale,
    roll: f32,
    alpha: f32,
    mat: Handle<StandardMaterial>,
}

#[derive(Component)]
struct Scorch {
    age: f32,
    life: f32,
    dark: f32,
    mat: Handle<StandardMaterial>,
}

fn stamp(meshes: &mut Assets<Mesh>, images: &mut Assets<Image>, quad: &mut Option<Handle<Mesh>>, tex: &mut Option<Handle<Image>>) -> (Handle<Mesh>, Handle<Image>) {
    let quad = quad.get_or_insert_with(|| meshes.add(super::asteroid_mesh::puff_quad())).clone();
    let tex = tex.get_or_insert_with(|| images.add(super::asteroid_mesh::soft_disc())).clone();
    (quad, tex)
}

fn dust_material(mats: &mut Assets<StandardMaterial>, tex: Handle<Image>, rgb: Vec3, alpha: f32) -> Handle<StandardMaterial> {
    mats.add(StandardMaterial {
        base_color: Color::linear_rgba(rgb.x, rgb.y, rgb.z, alpha),
        base_color_texture: Some(tex),
        unlit: true,
        alpha_mode: AlphaMode::Blend,
        cull_mode: None,
        double_sided: true,
        ..default()
    })
}

/// Soft dust and a fading mark from an existing `Hit` on an asteroid. No new gameplay event is written.
fn impact_marks(
    mut commands: Commands,
    look: Res<Look>,
    mut hits: MessageReader<crate::combat::Hit>,
    mut started: MessageReader<crate::fx::EffectStarted>,
    rocks: Query<(&crate::combat::Asteroid, &GlobalTransform)>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut images: ResMut<Assets<Image>>,
    mut mats: ResMut<Assets<StandardMaterial>>,
    mut quad: Local<Option<Handle<Mesh>>>,
    mut tex: Local<Option<Handle<Image>>>,
) {
    let Some(rock) = look.asteroids.as_ref() else {
        hits.read().for_each(|_| {});
        started.read().for_each(|_| {});
        return;
    };
    let effects: Vec<(Option<Entity>, Vec3, Vec3)> = started.read().map(|e| (e.host, e.at, e.forward)).collect();
    let mark = rock.scorch_dark > 0.0 || rock.spark_count > 0;
    let (quad, tex) = stamp(&mut meshes, &mut images, &mut quad, &mut tex);
    for hit in hits.read() {
        if !mark {
            continue;
        }
        let Ok((body, gt)) = rocks.get(hit.victim) else { continue };
        let centre = gt.translation();
        // Prefer the impact that named this rock. The radius match stays for effects that carry no host.
        let found = effects.iter().find(|(host, _, _)| *host == Some(hit.victim)).or_else(|| {
            let reach = (body.radius * 1.5).max(2.0);
            effects.iter().find(|(_, p, _)| p.distance_squared(centre) <= reach * reach)
        });
        let at = found.map(|(_, p, _)| *p).unwrap_or(centre);
        let outward = found.map(|(_, _, n)| *n).filter(|n| n.length_squared() > 1e-6).unwrap_or_else(|| (at - centre).normalize_or(Vec3::Y));
        if rock.spark_count > 0 {
            // A few overlapping puffs, not one card per spark. The key still gates the effect.
            let n = rock.spark_count.clamp(2, 4);
            let seed = hit.victim.to_bits() as u32;
            for i in 0..n {
                let dir = (outward + hash_dir(seed, i) * 0.35).normalize_or(outward);
                let start = (body.radius * 0.05).max(0.18);
                let grow = 2.5 + 0.5 * super::beams::hash(seed, i ^ 9);
                let alpha = 0.28 + 0.12 * super::beams::hash(seed, i ^ 4);
                let mat = dust_material(&mut mats, tex.clone(), Vec3::new(0.62, 0.56, 0.48), alpha);
                let offset = hash_dir(seed, i ^ 2) * start * 0.8;
                commands.spawn((
                    Mesh3d(quad.clone()),
                    MeshMaterial3d(mat.clone()),
                    Transform::from_translation(at + outward * start + offset).with_scale(Vec3::splat(start)),
                    Billboard {
                        drift: Some(dir * body.radius * 0.35),
                        age: 0.0,
                        life: rock.spark_seconds,
                        start,
                        scale: BillboardScale::Grow(grow),
                        roll: super::beams::hash(seed, i) * std::f32::consts::TAU,
                        alpha,
                        mat,
                    },
                    crate::combat::Transient,
                    bevy::light::NotShadowCaster,
                ));
            }
        }
        if rock.scorch_dark > 0.0 {
            let local = gt.affine().inverse().transform_point(at + outward * body.radius * 0.04);
            let mat = mats.add(StandardMaterial {
                base_color: Color::linear_rgba(0.12, 0.1, 0.08, rock.scorch_dark),
                base_color_texture: Some(tex.clone()),
                unlit: true,
                alpha_mode: AlphaMode::Blend,
                depth_bias: 2.0,
                cull_mode: None,
                double_sided: true,
                ..default()
            });
            attach(
                &mut commands,
                hit.victim,
                (
                    Mesh3d(quad.clone()),
                    MeshMaterial3d(mat.clone()),
                    Transform::from_translation(local).with_scale(Vec3::splat((body.radius * 0.22).max(0.35))),
                    Scorch { age: 0.0, life: rock.scorch_seconds, dark: rock.scorch_dark, mat },
                    RockLook,
                    bevy::light::NotShadowCaster,
                ),
            );
        }
    }
}

fn fade_billboards(
    mut commands: Commands,
    time: Res<Time>,
    cams: Query<&GlobalTransform, (With<Camera3d>, With<crate::MainCamera>)>,
    mut boards: Query<(Entity, &mut Transform, &mut Billboard), Without<Scorch>>,
    mut scorch: Query<(Entity, &mut Scorch, &mut Transform), Without<Billboard>>,
    mut mats: ResMut<Assets<StandardMaterial>>,
) {
    let dt = time.delta_secs();
    let cam = cams.iter().next().map(|c| c.translation());
    for (e, mut tf, mut b) in &mut boards {
        b.age += dt;
        if let Some(velocity) = b.drift {
            tf.translation += velocity * dt;
        }
        let u = (b.age / b.life.max(0.05)).clamp(0.0, 1.0);
        let fade = (1.0 - u) * (1.0 - u);
        tf.scale = Vec3::splat(billboard_scale(b.start, b.scale, u));
        if let Some(cam) = cam
            && cam.distance_squared(tf.translation) > 1e-4
        {
            tf.look_at(cam, Vec3::Y);
            tf.rotate_z(b.roll);
        }
        if let Some(mut m) = mats.get_mut(&b.mat) {
            let a = m.base_color.to_linear();
            m.base_color = Color::linear_rgba(a.red, a.green, a.blue, b.alpha * fade);
        }
        if b.age >= b.life {
            commands.entity(e).try_despawn();
        }
    }
    for (e, mut s, _) in &mut scorch {
        s.age += dt;
        let u = (1.0 - s.age / s.life.max(0.05)).clamp(0.0, 1.0);
        if let Some(mut m) = mats.get_mut(&s.mat) {
            let a = m.base_color.to_linear();
            m.base_color = Color::linear_rgba(a.red, a.green, a.blue, s.dark * u);
        }
        if s.age >= s.life {
            commands.entity(e).try_despawn();
        }
    }
}

fn billboard_scale(start: f32, scale: BillboardScale, u: f32) -> f32 {
    match scale {
        BillboardScale::Grow(grow) => start * (1.0 + (grow - 1.0) * u),
        BillboardScale::Trail => start * (1.15 - 0.35 * u),
    }
}

/// Faint streaks behind breakup pieces and chips. Small and short, so they do not hide the rock.
fn dust_trails(
    mut commands: Commands,
    time: Res<Time>,
    look: Res<Look>,
    mut frags: Query<(Entity, &GlobalTransform, &crate::combat::Asteroid, Option<&mut TrailClock>), With<crate::combat::BreakShard>>,
    chips: Query<(&GlobalTransform, &Debris)>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut images: ResMut<Assets<Image>>,
    mut mats: ResMut<Assets<StandardMaterial>>,
    mut quad: Local<Option<Handle<Mesh>>>,
    mut tex: Local<Option<Handle<Image>>>,
) {
    let Some(rock) = look.asteroids.as_ref().filter(|a| a.trail_alpha > 0.0) else { return };
    let dt = time.delta_secs();
    let (quad, tex) = stamp(&mut meshes, &mut images, &mut quad, &mut tex);
    let spawn = |commands: &mut Commands, mats: &mut Assets<StandardMaterial>, at: Vec3, size: f32, life: f32, alpha: f32, roll: f32| {
        let mat = dust_material(mats, tex.clone(), Vec3::new(0.55, 0.5, 0.45), alpha);
        commands.spawn((
            Mesh3d(quad.clone()),
            MeshMaterial3d(mat.clone()),
            Transform::from_translation(at).with_scale(Vec3::splat(size)),
            Billboard { drift: None, age: 0.0, life, start: size, scale: BillboardScale::Trail, alpha, roll, mat },
            crate::combat::Transient,
            bevy::light::NotShadowCaster,
        ));
    };
    for (e, gt, body, clock) in &mut frags {
        let due = match clock {
            Some(mut c) => {
                c.t += dt;
                if c.t >= 0.22 {
                    c.t = 0.0;
                    true
                } else {
                    false
                }
            }
            None => {
                commands.entity(e).try_insert(TrailClock { t: 0.0 });
                false
            }
        };
        if due {
            let size = (body.radius * 0.08).clamp(0.2, 1.2);
            let roll = super::beams::hash(e.to_bits() as u32, (gt.translation().x * 10.0) as u32) * std::f32::consts::TAU;
            spawn(&mut commands, &mut mats, gt.translation(), size, rock.trail_seconds, rock.trail_alpha, roll);
        }
    }
    for (gt, bit) in &chips {
        if bit.puff {
            continue;
        }
        let step = 0.25;
        let prev = (bit.age - dt).max(0.0);
        if (bit.age / step) as u32 != (prev / step) as u32 {
            let roll = super::beams::hash(gt.translation().x.to_bits(), gt.translation().z.to_bits()) * std::f32::consts::TAU;
            spawn(&mut commands, &mut mats, gt.translation(), 0.35, rock.trail_seconds * 0.6, rock.trail_alpha * 0.8, roll);
        }
    }
}

#[derive(Component)]
struct TrailClock {
    t: f32,
}

#[derive(Component)]
struct GlintChecked;

#[derive(Component)]
struct Glint {
    phase: f32,
    mat: Handle<StandardMaterial>,
    color: Vec3,
    glow: f32,
    /// Outward, in the rock's local frame, so the sparkle can follow the lit side.
    dir: Vec3,
}

/// A few rocks get brief sparkles. The chance is a hash of the entity, not the battle random stream.
fn mineral_glints(
    mut commands: Commands,
    time: Res<Time>,
    look: Res<Look>,
    rocks: Query<(Entity, &crate::combat::Asteroid), Without<GlintChecked>>,
    live: Query<(&Glint, &ChildOf)>,
    parents: Query<&GlobalTransform, Without<DirectionalLight>>,
    suns: Query<&GlobalTransform, With<DirectionalLight>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut images: ResMut<Assets<Image>>,
    mut mats: ResMut<Assets<StandardMaterial>>,
    mut quad: Local<Option<Handle<Mesh>>>,
    mut tex: Local<Option<Handle<Image>>>,
) {
    let Some(rock) = look.asteroids.as_ref().filter(|a| a.glint_chance > 0.0 && a.glint_glow > 0.0) else { return };
    let (quad, tex) = stamp(&mut meshes, &mut images, &mut quad, &mut tex);
    for (e, body) in &rocks {
        commands.entity(e).try_insert(GlintChecked);
        let roll = super::beams::hash(e.to_bits() as u32, rock.fracture_scale.to_bits() ^ 0x21);
        if roll > rock.glint_chance {
            continue;
        }
        let n = 1 + (super::beams::hash(e.to_bits() as u32, 4) * 2.0) as u32;
        for i in 0..n {
            let dir = hash_dir(e.to_bits() as u32, i.wrapping_add(20));
            let mat = dust_material(&mut mats, tex.clone(), Vec3::new(0.85, 0.9, 1.0), 0.0);
            let size = (body.radius * 0.012).max(0.03);
            attach(
                &mut commands,
                e,
                (
                    Mesh3d(quad.clone()),
                    MeshMaterial3d(mat.clone()),
                    Transform::from_translation(dir * body.radius * 1.01).with_scale(Vec3::splat(size)),
                    Glint { phase: i as f32 * 1.7, mat, color: Vec3::new(0.75, 0.82, 0.95), glow: rock.glint_glow, dir },
                    RockLook,
                    bevy::light::NotShadowCaster,
                ),
            );
        }
    }
    let t = time.elapsed_secs();
    let sun = suns.iter().next().map(|s| s.forward().as_vec3()).unwrap_or(Vec3::new(0.25, -0.85, 0.2).normalize());
    for (g, of) in &live {
        let lit = parents.get(of.0).map(|p| (p.rotation() * g.dir).dot(-sun).max(0.0)).unwrap_or(0.0);
        let s = bevy::math::ops::sin(t * 1.7 + g.phase);
        let tw = ((s - 0.55) / 0.45).clamp(0.0, 1.0);
        let tw = tw * tw * lit;
        if let Some(mut m) = mats.get_mut(&g.mat) {
            m.emissive = LinearRgba::rgb(g.color.x * g.glow * tw, g.color.y * g.glow * tw, g.color.z * g.glow * tw);
            m.base_color = unlit_glow(g.color, g.glow * tw, tw.min(0.65));
        }
    }
}

/// A breakup fragment often keeps a second, untextured retail face (the pale cut). It is not restyled and it is not
/// the shard, so it used to draw in front of the cap, pixel for pixel the old mesh. Hide it.
fn hide_retail_cut(commands: &mut Commands, entity: Entity, root: Entity, rock: &Asteroids, shards: &Query<&crate::combat::BreakShard>) {
    if rock.mesh.as_ref().is_none_or(|m| !m.enable || !m.shards) || shards.get(root).is_err() {
        return;
    }
    commands.entity(entity).try_insert((Visibility::Hidden, RockLook));
}

/// The authored pose of a breakup fragment's scene nodes, so the drawn mesh can lag the simulation without writing it.
#[derive(Component)]
struct BreakPose {
    spawn: Transform,
    nodes: Vec<(Entity, Transform)>,
}

/// Pulls each fragment's mesh back toward where it broke, and undoes the extra tumble, when `break_speed` is not 1.
/// The asteroid entity's transform is the collider and is not written.
fn lag_fragments(
    mut commands: Commands,
    look: Res<Look>,
    new: Query<(Entity, &Transform), (With<crate::combat::BreakShard>, Without<BreakPose>)>,
    mut have: Query<(&Transform, &mut BreakPose, Option<&Children>)>,
    mut nodes: Query<&mut Transform, (Without<crate::combat::BreakShard>, Without<BreakPose>)>,
) {
    let Some(scale) = look.asteroids.as_ref().map(|a| a.break_speed).filter(|s| (*s - 1.0).abs() > 1e-4) else { return };
    for (e, tf) in &new {
        commands.entity(e).try_insert(BreakPose { spawn: *tf, nodes: Vec::new() });
    }
    for (tf, mut pose, children) in &mut have {
        if pose.nodes.is_empty()
            && let Some(kids) = children
        {
            pose.nodes = kids.iter().filter_map(|c| nodes.get(c).ok().map(|t| (c, *t))).collect();
        }
        if pose.nodes.is_empty() {
            continue;
        }
        let (lag, correction) = fragment_lag(pose.spawn, *tf, scale);
        for (child, authored) in &pose.nodes {
            if let Ok(mut node) = nodes.get_mut(*child) {
                node.translation = authored.translation + lag;
                node.rotation = correction * authored.rotation;
                node.scale = authored.scale;
            }
        }
    }
}

/// The classic explosion that starts where a rock breaks. Other effects, including a ship's, are left at full size.
fn tone_break_fx(
    look: Res<Look>,
    mut started: MessageReader<crate::fx::EffectStarted>,
    fresh: Query<&crate::combat::BreakShard, Added<crate::combat::BreakShard>>,
    mut fx: Query<&mut crate::fx::Fx>,
) {
    let Some(rock) = look.asteroids.as_ref() else {
        started.read().for_each(|_| {});
        return;
    };
    let adjust = (rock.explosion_scale - 1.0).abs() > 1e-4 || (rock.explosion_opacity - 1.0).abs() > 1e-4;
    let breaks: Vec<Vec3> = fresh.iter().map(|s| s.at).collect();
    for ev in started.read() {
        if !adjust || breaks.iter().all(|b| b.distance_squared(ev.at) > 1.0) {
            continue;
        }
        if let Ok(mut effect) = fx.get_mut(ev.entity) {
            effect.size_scale = rock.explosion_scale;
            effect.opacity = rock.explosion_opacity;
        }
    }
}

struct StyleVisit {
    root: Entity,
    id: i64,
    physics_root: bool,
    seed: f32,
}

/// The asteroid under this mesh, or a hide of a non-rock face. `None` means absent or already hidden.
fn open_style(
    commands: &mut Commands,
    rock: &Asteroids,
    e: Entity,
    paintable_mat: bool,
    parents: &Query<&ChildOf>,
    rocks: &Query<&crate::combat::Asteroid>,
    shards: &Query<&crate::combat::BreakShard>,
) -> Option<StyleVisit> {
    let (root, id, physics_root) = rock_of(e, parents, rocks)?;
    if !paintable_mat {
        hide_retail_cut(commands, e, root, rock, shards);
        return None;
    }
    Some(StyleVisit { root, id, physics_root, seed: seed_of(root) })
}

fn commit_style<M: Material>(commands: &mut Commands, e: Entity, rock: &Asteroids, seed: f32, materials: &mut Assets<M>, current: M, paint: impl FnOnce(&mut M, &Asteroids, f32)) {
    if rock.paints() {
        let mut styled = current;
        paint(&mut styled, rock, seed);
        let handle = materials.add(styled);
        commands.entity(e).try_insert((MeshMaterial3d(handle), RockLook));
    } else {
        commands.entity(e).try_insert(RockLook);
    }
}

fn finish_style(
    commands: &mut Commands,
    rock: &Asteroids,
    glow: Glow,
    e: Entity,
    mesh: &Mesh3d,
    tf: &mut Transform,
    visit: &StyleVisit,
    shards: &Query<&crate::combat::BreakShard>,
    mesh_assets: &mut Assets<Mesh>,
    library: Option<&RockLibrary>,
    glow_mats: &mut Assets<StandardMaterial>,
) {
    if let (Some(spec), Some(library)) = (rock.mesh.as_ref().filter(|m| m.enable), library) {
        let bake = visit.physics_root.then(|| mesh_assets.get(&mesh.0).and_then(super::asteroid_mesh::bounds)).flatten();
        if let Some((applied, index)) = replace_mesh(commands, e, mesh, tf, visit.physics_root, visit.root, visit.id, spec, mesh_assets, library, shards) {
            spawn_fracture_glow(commands, e, applied, shards.get(visit.root).ok(), index, library, glow, glow_mats, mesh_assets, bake);
        }
    }
    scale_child(tf, rock.vary, visit.seed, visit.physics_root);
}

/// One restyle for both material types. The glow store is separate so a surfaces pass can keep its own
/// `StandardMaterial` assets; classic calls the same three steps with that store being the rock material.
fn restyle<M: Material>(
    commands: &mut Commands,
    rock: &Asteroids,
    glow: Glow,
    e: Entity,
    mesh: &Mesh3d,
    tf: &mut Transform,
    parents: &Query<&ChildOf>,
    rocks: &Query<&crate::combat::Asteroid>,
    shards: &Query<&crate::combat::BreakShard>,
    materials: &mut Assets<M>,
    mesh_assets: &mut Assets<Mesh>,
    library: Option<&RockLibrary>,
    glow_mats: &mut Assets<StandardMaterial>,
    handle: &Handle<M>,
    is_paintable: impl Fn(&M) -> bool,
    paint: impl FnOnce(&mut M, &Asteroids, f32),
) {
    let Some(current) = materials.get(handle).cloned() else { return };
    let Some(visit) = open_style(commands, rock, e, is_paintable(&current), parents, rocks, shards) else { return };
    commit_style(commands, e, rock, visit.seed, materials, current, paint);
    finish_style(commands, rock, glow, e, mesh, tf, &visit, shards, mesh_assets, library, glow_mats);
}

fn style_surfaces(
    mut commands: Commands,
    look: Res<Look>,
    mut meshes: Query<
        (Entity, &MeshMaterial3d<SurfaceMaterial>, &Mesh3d, &mut Transform),
        (Added<MeshMaterial3d<SurfaceMaterial>>, Without<RockLook>, Without<Debris>, Without<FractureHot>),
    >,
    parents: Query<&ChildOf>,
    rocks: Query<&crate::combat::Asteroid>,
    shards: Query<&crate::combat::BreakShard>,
    hot: Query<(), With<FractureHot>>,
    mut materials: ResMut<Assets<SurfaceMaterial>>,
    mut mesh_assets: ResMut<Assets<Mesh>>,
    library: Option<Res<RockLibrary>>,
    mut glow_mats: ResMut<Assets<StandardMaterial>>,
) {
    let Some(rock) = look.asteroids.clone().filter(|a| a.active()) else { return };
    let glow = glow_of(&rock);
    for (e, mat, mesh, mut tf) in &mut meshes {
        if hot.contains(e) {
            continue;
        }
        restyle(
            &mut commands,
            &rock,
            glow,
            e,
            mesh,
            &mut tf,
            &parents,
            &rocks,
            &shards,
            &mut materials,
            &mut mesh_assets,
            library.as_deref(),
            &mut glow_mats,
            &mat.0,
            |m| paintable(&m.base),
            |m, rock, seed| {
                paint_base(&mut m.base, rock, seed);
                paint_extension(&mut m.extension.u, rock);
            },
        );
    }
}

fn style_classic(
    mut commands: Commands,
    look: Res<Look>,
    mut meshes: Query<
        (Entity, &MeshMaterial3d<StandardMaterial>, &Mesh3d, &mut Transform),
        (Added<MeshMaterial3d<StandardMaterial>>, Without<MeshMaterial3d<SurfaceMaterial>>, Without<RockLook>, Without<Debris>, Without<FractureHot>),
    >,
    parents: Query<&ChildOf>,
    rocks: Query<&crate::combat::Asteroid>,
    shards: Query<&crate::combat::BreakShard>,
    hot: Query<(), With<FractureHot>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut mesh_assets: ResMut<Assets<Mesh>>,
    library: Option<Res<RockLibrary>>,
) {
    let Some(rock) = look.asteroids.clone().filter(|a| a.active()) else { return };
    let glow = glow_of(&rock);
    for (e, mat, mesh, mut tf) in &mut meshes {
        // The fracture sheet is unlit, so a restyle would hide it as a retail cut. Keep it even if the query filter misses.
        if hot.contains(e) {
            continue;
        }
        // The glow material is this same store, so the steps run one after another instead of through `restyle`.
        let Some(current) = materials.get(&mat.0).cloned() else { continue };
        let Some(visit) = open_style(&mut commands, &rock, e, paintable(&current), &parents, &rocks, &shards) else { continue };
        commit_style(&mut commands, e, &rock, visit.seed, &mut materials, current, paint_base);
        finish_style(&mut commands, &rock, glow, e, mesh, &mut tf, &visit, &shards, &mut mesh_assets, library.as_deref(), &mut materials);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::gltf::GltfMaterialName;

    fn textured(w: &mut World, unlit: bool, alpha: AlphaMode) -> Handle<StandardMaterial> {
        let image = w.resource_mut::<Assets<Image>>().add(Image::default());
        w.resource_mut::<Assets<StandardMaterial>>().add(StandardMaterial { base_color_texture: Some(image), unlit, alpha_mode: alpha, ..default() })
    }

    fn app(look: Value) -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Mesh>()
            .init_asset::<Image>()
            .init_asset::<StandardMaterial>()
            .init_asset::<SurfaceMaterial>()
            .insert_resource(Look::parse(&look))
            .add_message::<crate::fx::EffectStarted>()
            .add_systems(Update, (super::super::surfaces::surfaces, style_surfaces, style_classic).chain());
        app
    }

    fn mesh(w: &mut World, mat: &Handle<StandardMaterial>, name: &str, rock: bool) -> (Entity, Entity) {
        let mesh = w.resource_mut::<Assets<Mesh>>().add(Mesh::from(Cuboid::default()));
        let child = w.spawn((Mesh3d(mesh), MeshMaterial3d(mat.clone()), GltfMaterialName(name.into()), Transform::default())).id();
        let root = if rock { w.spawn((crate::combat::Asteroid::new_for_test(), Transform::default())).add_child(child).id() } else { child };
        (root, child)
    }

    #[test]
    fn an_absent_or_neutral_block_changes_nothing() {
        assert!(parse(&Value::Null).is_none());
        let z = parse(&serde_json::json!({})).unwrap();
        assert!(!z.active());
        assert_eq!((z.brightness, z.tint, z.vary, z.tile, z.detail, z.shine, z.glow, z.rim), (1.0, 0.0, 0.0, 1.0, 1.0, 0.0, 0.0, 0.0));
        assert_eq!((z.glow_color, z.rim_color), (DEFAULT_GLOW, DEFAULT_RIM));
        assert_eq!((z.break_speed, z.puff_scale, z.puff_opacity, z.explosion_scale, z.explosion_opacity), (1.0, 1.0, 1.0, 1.0, 1.0));
        assert_eq!((z.fracture_roughness, z.fracture_glow, z.fracture_tint), (0.0, 0.0, 0.0));
        assert_eq!((z.crack_glow, z.spark_count as f32, z.scorch_dark, z.trail_alpha, z.glint_chance, z.glint_glow), (0.0, 0.0, 0.0, 0.0, 0.0, 0.0));
        assert!(z.mesh.is_none());
        assert!(!parse(&serde_json::json!({"mesh": {}})).unwrap().active(), "a mesh block left off does not restyle");
        assert!(Look::parse(&serde_json::json!({})).asteroids.is_none());
        assert_eq!(color_scale(1.0, 0.0, 0.4), Vec3::ONE);
        assert_eq!(scale_factor(0.0, 0.4), 1.0);
    }

    #[test]
    fn each_key_parses_and_is_clamped() {
        let a = parse(&serde_json::json!({
            "brightness": 9.0, "tint": -1.0, "vary": 3.0, "tile": 0.2, "detail": 8.0,
            "shine": 2.0, "glow": -0.5, "glow_color": [0.2, 0.3, 1.0], "rim": 4.0, "rim_color": [0.1, 0.2, 0.3],
        }))
        .unwrap();
        assert_eq!((a.brightness, a.tint, a.vary, a.tile, a.detail), (2.0, 0.0, 0.2, 1.0, 2.0));
        assert_eq!((a.shine, a.glow, a.rim), (1.0, 0.0, 1.5));
        assert_eq!(a.glow_color, Vec3::new(0.2, 0.3, 1.0));
        assert_eq!(a.rim_color, Vec3::new(0.1, 0.2, 0.3));
        assert!(a.active());
        let mesh = parse(&serde_json::json!({"mesh": {"enable": true, "variants": 40, "seed": 11, "lumpiness": 9.0, "craters": -1, "crater_depth": 2.0, "subdiv": 80}}))
            .unwrap()
            .mesh
            .unwrap();
        assert_eq!((mesh.enable, mesh.variants, mesh.seed, mesh.craters, mesh.subdiv), (true, 12, 11, 0, 9));
        assert!((mesh.crease - 55.0).abs() < 1e-4 && !mesh.shards && mesh.debris == 0, "shards and debris stay off until asked");
        assert!((mesh.lumpiness - 0.45).abs() < 1e-5 && (mesh.crater_depth - 0.35).abs() < 1e-5);
        let sharp = parse(&serde_json::json!({"mesh": {"crease": 200.0, "debris": 99, "shards": true}})).unwrap().mesh.unwrap();
        assert!((sharp.crease - 85.0).abs() < 1e-4 && sharp.debris == 24 && sharp.shards);
        for seed in [0.0, 0.2, 0.55, 0.9] {
            let c = color_scale(1.06, 0.05, seed);
            assert!(c.x + 1e-4 >= c.z, "warm, not cool: {c:?}");
        }
        assert_eq!(color_scale(1.0, 0.0, 0.4), Vec3::ONE);
        assert!((scale_factor(0.12, 0.0) - 0.88).abs() < 1e-5);
        assert_ne!(color_scale(1.2, 0.2, 0.15), color_scale(1.2, 0.2, 0.85), "two rocks do not share a tint");
    }

    #[test]
    fn the_remaster_stays_near_classic_brightness_and_turns_procedural_rocks_on() {
        let profile: Value = serde_json::from_str(include_str!("../../../mods/remaster/data/render/look.json")).unwrap();
        let a = parse(&profile["asteroids"]).unwrap();
        assert!(a.active());
        assert_eq!((a.brightness, a.tint, a.vary, a.tile, a.detail, a.shine, a.glow, a.rim), (1.28, 0.05, 0.0, 1.0, 1.15, 0.04, 0.0, 0.0));
        // The rock rule's cavity is 0.23. 1.28 still leaves a fully dark crevice near a white classic texel, with glow and rim off.
        assert!(a.brightness * (1.0 - 0.23) >= 0.95);
        assert_eq!((a.glow, a.rim), (0.0, 0.0));
        assert!(a.brightness <= 1.35);
        let mesh = a.mesh.unwrap();
        assert!(mesh.enable);
        assert_eq!((mesh.variants, mesh.seed, mesh.subdiv), (8, 11, 5));
        assert_eq!((mesh.lumpiness, mesh.craters, mesh.crater_depth), (0.26, 6, 0.28));
        assert!(mesh.shards && mesh.debris > 0);
        assert!((mesh.debris_seconds - 4.0).abs() < 1e-3);
        assert!((mesh.crease - 55.0).abs() < 1e-3);
        assert!((a.break_speed - 1.0).abs() < 1e-4 && (a.puff_scale - 0.4).abs() < 1e-4 && (a.puff_opacity - 0.4).abs() < 1e-4);
        assert!((a.fracture_roughness - 0.12).abs() < 1e-4 && (a.fracture_glow - 1.4).abs() < 1e-4 && (a.fracture_cool_seconds - 6.0).abs() < 1e-3);
        assert!((a.crack_glow - 0.7).abs() < 1e-4 && (a.crack_onset - 0.05).abs() < 1e-4 && (a.crack_cool_secs - 15.0).abs() < 1e-4 && a.spark_count == 6);
        assert!((a.scorch_dark - 0.5).abs() < 1e-4 && (a.trail_alpha - 0.14).abs() < 1e-4 && (a.glint_chance - 0.15).abs() < 1e-4);
        assert!((a.glint_glow - 0.5).abs() < 1e-4 && (a.fracture_tint - 0.08).abs() < 1e-4);
        assert!(crack_strength(0.1, 0.2) == 0.0);
        assert!(crack_strength(0.6, 0.2) > crack_strength(0.4, 0.2));
        assert!((crack_strength(1.0, 0.2) - 1.0).abs() < 1e-4);
        assert!((a.explosion_scale - 0.5).abs() < 1e-4 && (a.explosion_opacity - 0.5).abs() < 1e-4);
        assert!(super::super::asteroid_mesh::icosphere_triangles(mesh.subdiv) <= 2000);
    }

    #[test]
    fn a_rock_keeps_the_surfaces_material_and_the_collider_transform() {
        let mut app = app(serde_json::json!({
            "asteroids": {"brightness": 1.35, "tint": 0.14, "vary": 0.12, "tile": 2.0, "detail": 1.5, "shine": 0.4, "glow": 0.03, "glow_color": [0.2, 0.4, 1.0], "rim": 0.3, "rim_color": [0.1, 0.2, 0.4]},
            "surfaces": {"default": {"roughness": 0.95, "reflectance": 0.4, "bump": 0.8}, "rim": [0.6, 0.7, 1.0], "rim_strength": 0.22},
        }));
        let mat = textured(app.world_mut(), false, AlphaMode::Opaque);
        let (root, child, other, island) = {
            let w = app.world_mut();
            let (root, child) = mesh(w, &mat, "AsteroidRock.tga", true);
            let (_, other) = mesh(w, &mat, "AsteroidRock.tga", true);
            let (_, island) = mesh(w, &mat, "asteroid cliff.tga", false);
            (root, child, other, island)
        };
        app.update();
        let w = app.world();
        let rock_mat = w.get::<MeshMaterial3d<SurfaceMaterial>>(child).expect("the rock stays on the surfaces material").0.clone();
        let other_mat = w.get::<MeshMaterial3d<SurfaceMaterial>>(other).unwrap().0.clone();
        let island_mat = w.get::<MeshMaterial3d<SurfaceMaterial>>(island).expect("an island of the same texture still takes surfaces").0.clone();
        assert!(w.get::<MeshMaterial3d<StandardMaterial>>(child).is_none());
        assert_ne!(rock_mat.id(), island_mat.id(), "the rock's copy is its own, so the island is not tinted");
        assert_ne!(rock_mat.id(), other_mat.id(), "each rock its own tint");
        let assets = w.resource::<Assets<SurfaceMaterial>>();
        let styled = assets.get(&rock_mat).unwrap();
        let shared = assets.get(&island_mat).unwrap();
        let seed = seed_of(root);
        let expect = color_scale(1.35, 0.14, seed);
        let got = styled.base.base_color.to_linear();
        assert!(Vec3::new(got.red, got.green, got.blue).abs_diff_eq(expect, 1e-4), "tint {got:?} vs {expect:?}");
        assert_eq!(shared.base.base_color.to_linear().to_vec3(), Vec3::ONE, "the island keeps the classic white multiplier");
        assert!((styled.base.uv_transform.matrix2.x_axis.x - 2.0).abs() < 1e-5, "the colour texture is tiled");
        assert!((styled.extension.u.params.x - 1.2).abs() < 1e-5, "detail multiplies the surfaces bump");
        assert!((styled.base.perceptual_roughness - (0.95 - 0.4 * SHINE_ROUGHNESS)).abs() < 1e-4);
        assert!((styled.base.reflectance - (0.4 + 0.4 * SHINE_REFLECTANCE)).abs() < 1e-4);
        assert!((styled.base.emissive.blue - 0.03).abs() < 1e-4);
        assert!((styled.extension.u.rim.w - 0.52).abs() < 1e-4, "rim is added to the surfaces fresnel, not a new light");
        assert_eq!(w.get::<Transform>(root).unwrap().scale, Vec3::ONE, "the collider's transform is not scaled");
        let factor = scale_factor(0.12, seed);
        assert!(w.get::<Transform>(child).unwrap().scale.abs_diff_eq(Vec3::splat(factor), 1e-4), "only the mesh child scales");
        assert_eq!(w.get::<Transform>(island).unwrap().scale, Vec3::ONE);
        assert_ne!(styled.base.base_color.to_linear().to_vec3(), assets.get(&other_mat).unwrap().base.base_color.to_linear().to_vec3());
    }

    #[test]
    fn a_neutral_block_leaves_the_shared_surface_material() {
        let mut app = app(serde_json::json!({
            "asteroids": {},
            "surfaces": {"default": {"roughness": 0.95}},
        }));
        let mat = textured(app.world_mut(), false, AlphaMode::Opaque);
        let (root, child, island) = {
            let w = app.world_mut();
            let (root, child) = mesh(w, &mat, "rock.tga", true);
            let (_, island) = mesh(w, &mat, "rock.tga", false);
            (root, child, island)
        };
        app.update();
        let w = app.world();
        let rock = w.get::<MeshMaterial3d<SurfaceMaterial>>(child).unwrap().0.clone();
        let isle = w.get::<MeshMaterial3d<SurfaceMaterial>>(island).unwrap().0.clone();
        assert_eq!(rock.id(), isle.id(), "neutral strengths do not copy the material");
        assert_eq!(w.get::<Transform>(root).unwrap().scale, Vec3::ONE);
        assert_eq!(w.get::<Transform>(child).unwrap().scale, Vec3::ONE);
    }

    #[test]
    fn without_surfaces_the_classic_material_is_tinted_and_not_replaced() {
        let mut app = app(serde_json::json!({"asteroids": {"brightness": 1.2, "tint": 0.0}}));
        let mat = textured(app.world_mut(), false, AlphaMode::Opaque);
        let (root, child) = mesh(app.world_mut(), &mat, "rock.tga", true);
        app.update();
        let w = app.world();
        assert!(w.get::<MeshMaterial3d<SurfaceMaterial>>(child).is_none());
        let h = w.get::<MeshMaterial3d<StandardMaterial>>(child).expect("classic material stays").0.clone();
        let got = w.resource::<Assets<StandardMaterial>>().get(&h).unwrap().base_color.to_linear().to_vec3();
        assert!(got.abs_diff_eq(Vec3::splat(1.2), 1e-4), "{got:?}");
        assert_eq!(w.get::<Transform>(root).unwrap().scale, Vec3::ONE);
        assert_eq!(w.get::<Transform>(child).unwrap().scale, Vec3::ONE, "vary 0 does not scale");
    }

    #[test]
    fn the_physics_root_mesh_is_tinted_and_not_scaled() {
        let mut app = app(serde_json::json!({"asteroids": {"vary": 0.12, "brightness": 1.1}}));
        let mat = textured(app.world_mut(), false, AlphaMode::Opaque);
        let mesh = app.world_mut().resource_mut::<Assets<Mesh>>().add(Mesh::from(Cuboid::default()));
        let root =
            app.world_mut().spawn((crate::combat::Asteroid::new_for_test(), Mesh3d(mesh), MeshMaterial3d(mat), GltfMaterialName("rock.tga".into()), Transform::default())).id();
        app.update();
        let w = app.world();
        assert_eq!(w.get::<Transform>(root).unwrap().scale, Vec3::ONE, "a mesh on the asteroid entity is the collider");
        let h = w.get::<MeshMaterial3d<StandardMaterial>>(root).unwrap().0.clone();
        let got = w.resource::<Assets<StandardMaterial>>().get(&h).unwrap().base_color.to_linear().to_vec3();
        assert!(got.abs_diff_eq(Vec3::splat(1.1), 1e-4));
    }

    #[test]
    fn a_procedural_rock_replaces_the_child_mesh_and_matches_its_bounds() {
        let spec = parse(&serde_json::json!({"mesh": {"enable": true, "variants": 4, "seed": 11, "subdiv": 2}})).unwrap().mesh.unwrap();
        let mut app = app(serde_json::json!({"asteroids": {"mesh": {"enable": true, "variants": 4, "seed": 11, "subdiv": 2}}}));
        let handles: Vec<_> = {
            let mut meshes = app.world_mut().resource_mut::<Assets<Mesh>>();
            (0..spec.variants)
                .map(|i| {
                    meshes.add(super::super::asteroid_mesh::build_rock(
                        super::super::asteroid_mesh::RockCarve {
                            seed: spec.seed,
                            lumpiness: spec.lumpiness,
                            craters: spec.craters,
                            crater_depth: spec.crater_depth,
                            subdiv: spec.subdiv,
                            crease: spec.crease,
                            fracture_roughness: 0.0,
                            fracture_scale: 1.0,
                            fracture_tint: 0.0,
                        },
                        i,
                    ))
                })
                .collect()
        };
        let placeholder = handles[0].clone();
        let mat_handle = {
            let image = app.world_mut().resource_mut::<Assets<Image>>().add(Image::default());
            app.world_mut().resource_mut::<Assets<StandardMaterial>>().add(StandardMaterial { base_color_texture: Some(image), unlit: true, ..default() })
        };
        app.insert_resource(RockLibrary { handles: handles.clone(), shards: Vec::new(), glows: Vec::new(), chunk: placeholder.clone(), puff: placeholder, puff_mat: mat_handle });
        let mat = textured(app.world_mut(), false, AlphaMode::Opaque);
        let (root, child) = {
            let w = app.world_mut();
            let (root, child) = mesh(w, &mat, "rock.tga", true);
            w.get_mut::<crate::combat::Asteroid>(root).unwrap().id = 7;
            (root, child)
        };
        let original = app.world().get::<Mesh3d>(child).unwrap().0.clone();
        let (min, max) = super::super::asteroid_mesh::bounds(app.world().resource::<Assets<Mesh>>().get(&original).unwrap()).unwrap();
        let (body, body_mesh) = {
            let w = app.world_mut();
            let mesh = w.resource_mut::<Assets<Mesh>>().add(Mesh::from(Cuboid::default()));
            let body =
                w.spawn((crate::combat::Asteroid::new_for_test(), Mesh3d(mesh.clone()), MeshMaterial3d(mat), GltfMaterialName("rock.tga".into()), Transform::default())).id();
            (body, mesh)
        };
        app.update();
        let w = app.world();
        assert_eq!(*w.get::<Transform>(root).unwrap(), Transform::default(), "the collider entity is untouched");
        let swapped = w.get::<Mesh3d>(child).unwrap().0.clone();
        let index = super::super::asteroid_mesh::variant(spec.seed, spec.variants, 7, root) as usize;
        assert_eq!(swapped.id(), handles[index].id(), "the variant comes from the shared library");
        assert_ne!(swapped.id(), original.id());
        let fitted = super::super::asteroid_mesh::fit(Transform::default(), min, max);
        assert!(w.get::<Transform>(child).unwrap().translation.abs_diff_eq(fitted.translation, 1e-4));
        assert!(w.get::<Transform>(child).unwrap().scale.abs_diff_eq(fitted.scale, 1e-4));
        let baked = w.get::<Mesh3d>(body).unwrap().0.clone();
        assert_ne!(baked, body_mesh, "a mesh on the asteroid entity is replaced in the vertices");
        assert_eq!(*w.get::<Transform>(body).unwrap(), Transform::default(), "that transform is the collider and stays put");
        let (bmin, bmax) = super::super::asteroid_mesh::bounds(w.resource::<Assets<Mesh>>().get(&baked).unwrap()).unwrap();
        let (omin, omax) = super::super::asteroid_mesh::bounds(w.resource::<Assets<Mesh>>().get(&body_mesh).unwrap()).unwrap();
        assert!(bmin.abs_diff_eq(omin, 1e-3) && bmax.abs_diff_eq(omax, 1e-3), "the baked rock fills the retail bounds {bmin:?} {bmax:?} vs {omin:?} {omax:?}");
    }

    #[test]
    fn a_breakup_child_takes_the_shard_and_an_untextured_face_is_hidden() {
        let carve = super::super::asteroid_mesh::RockCarve {
            seed: 11,
            lumpiness: 0.2,
            craters: 1,
            crater_depth: 0.1,
            subdiv: 2,
            crease: 55.0,
            fracture_roughness: 0.0,
            fracture_scale: 1.0,
            fracture_tint: 0.0,
        };
        let mut app = app(serde_json::json!({"asteroids": {"mesh": {"enable": true, "variants": 1, "seed": 11, "subdiv": 2, "shards": true}}}));
        let (rock, shard) = {
            let mut meshes = app.world_mut().resource_mut::<Assets<Mesh>>();
            let rock = meshes.add(super::super::asteroid_mesh::build_rock(carve, 0));
            let (piece, caps, _) = super::super::asteroid_mesh::build_shard(carve, 0, 0);
            assert!(caps > 0);
            (rock, meshes.add(piece))
        };
        let mat_handle = {
            let image = app.world_mut().resource_mut::<Assets<Image>>().add(Image::default());
            app.world_mut().resource_mut::<Assets<StandardMaterial>>().add(StandardMaterial { base_color_texture: Some(image), unlit: true, ..default() })
        };
        app.insert_resource(RockLibrary {
            handles: vec![rock],
            shards: vec![vec![shard.clone()]],
            glows: Vec::new(),
            chunk: shard.clone(),
            puff: shard.clone(),
            puff_mat: mat_handle,
        });
        let mat = textured(app.world_mut(), false, AlphaMode::Opaque);
        let flat = textured(app.world_mut(), true, AlphaMode::Opaque);
        let (root, child, pale) = {
            let w = app.world_mut();
            let (root, child) = mesh(w, &mat, "rock.tga", true);
            let pale_mesh = w.resource_mut::<Assets<Mesh>>().add(Mesh::from(Cuboid::default()));
            let pale = w.spawn((Mesh3d(pale_mesh), MeshMaterial3d(flat), GltfMaterialName("cut.tga".into()), Transform::default())).id();
            w.entity_mut(root).add_child(pale);
            w.entity_mut(root).insert(crate::combat::BreakShard { slot: 0, at: Vec3::ZERO, extent: 4.0, parent: root });
            (root, child, pale)
        };
        app.update();
        let w = app.world();
        assert_eq!(w.get::<Mesh3d>(child).unwrap().0, shard, "the fragment draws the sliced rock, not the retail mesh");
        assert_eq!(*w.get::<Transform>(root).unwrap(), Transform::default(), "the collider transform stays");
        assert_eq!(w.get::<Visibility>(pale).copied(), Some(Visibility::Hidden), "the untextured retail cut is not drawn over the cap");
    }

    #[test]
    fn unlit_and_blended_meshes_stay_classic() {
        let mut app = app(serde_json::json!({"asteroids": {"brightness": 1.4, "vary": 0.1}}));
        let (unlit, blend) = {
            let w = app.world_mut();
            (textured(w, true, AlphaMode::Opaque), textured(w, false, AlphaMode::Blend))
        };
        let (_, flat) = mesh(app.world_mut(), &unlit, "rock.tga", true);
        let (_, glassy) = mesh(app.world_mut(), &blend, "rock.tga", true);
        app.update();
        let w = app.world();
        for e in [flat, glassy] {
            let h = w.get::<MeshMaterial3d<StandardMaterial>>(e).unwrap().0.clone();
            assert_eq!(w.resource::<Assets<StandardMaterial>>().get(&h).unwrap().base_color.to_linear().to_vec3(), Vec3::ONE);
            assert_eq!(w.get::<Transform>(e).unwrap().scale, Vec3::ONE);
        }
    }

    #[test]
    fn break_debris_is_cosmetic_and_has_no_collider() {
        let mut app = app(serde_json::json!({"asteroids": {"mesh": {"enable": true, "debris": 3, "shards": true}}}));
        app.add_systems(Update, cosmetic_debris);
        app.world_mut().register_component::<crate::collision::Obstacle>();
        let mesh = app.world_mut().resource_mut::<Assets<Mesh>>().add(Mesh::from(Cuboid::default()));
        let mat = app.world_mut().resource_mut::<Assets<StandardMaterial>>().add(StandardMaterial::default());
        app.insert_resource(RockLibrary { handles: vec![mesh.clone()], shards: Vec::new(), glows: Vec::new(), chunk: mesh.clone(), puff: mesh, puff_mat: mat });
        let image = app.world_mut().resource_mut::<Assets<Image>>().add(Image::default());
        let rock_mat = app.world_mut().resource_mut::<Assets<StandardMaterial>>().add(StandardMaterial { base_color_texture: Some(image), ..default() });
        let parent = app.world_mut().spawn_empty().id();
        let node = app.world_mut().spawn_empty().id();
        let mesh_ent = app.world_mut().spawn(MeshMaterial3d(rock_mat.clone())).id();
        app.world_mut().entity_mut(node).add_child(mesh_ent);
        app.world_mut().entity_mut(parent).add_child(node);
        app.world_mut().spawn(crate::combat::BreakShard { slot: 0, at: Vec3::new(3.0, 0.0, 0.0), extent: 20.0, parent });
        app.update();
        let ids: Vec<_> = app.world_mut().query::<Entity>().iter(app.world()).filter(|e| app.world().get::<Debris>(*e).is_some()).collect();
        assert_eq!(ids.len(), 4, "three chunks and one puff");
        for e in ids {
            assert!(app.world().get::<crate::collision::Obstacle>(e).is_none());
            assert!(app.world().get::<crate::combat::Asteroid>(e).is_none());
            assert!(app.world().get::<crate::combat::Transient>(e).is_some(), "a restart must despawn chips and puffs");
            let bit = app.world().get::<Debris>(e).unwrap();
            if !bit.puff {
                let share = bit.start * 2.0 / 20.0;
                assert!(share > 0.055 && share < 0.125, "chunk is {share} of the parent");
                assert!(bit.velocity.length() > 8.0, "the chip clears the flash");
                let got = app.world().get::<MeshMaterial3d<StandardMaterial>>(e).unwrap().0.clone();
                assert_eq!(got, rock_mat, "chunks wear the parent's lit textured material, not the grey fallback");
            }
        }
    }

    #[test]
    fn a_blended_break_face_is_hidden_and_the_lit_rock_stays() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Mesh>()
            .init_asset::<Image>()
            .init_asset::<StandardMaterial>()
            .init_asset::<SurfaceMaterial>()
            .insert_resource(Look::parse(&serde_json::json!({"asteroids": {"mesh": {"enable": true, "shards": true}}})))
            .add_systems(Update, style_classic);
        let rock = textured(app.world_mut(), false, AlphaMode::Opaque);
        let glass = textured(app.world_mut(), false, AlphaMode::Blend);
        let (_root, solid, pale) = {
            let w = app.world_mut();
            let solid_mesh = w.resource_mut::<Assets<Mesh>>().add(Mesh::from(Cuboid::default()));
            let pale_mesh = w.resource_mut::<Assets<Mesh>>().add(Mesh::from(Cuboid::default()));
            let solid = w.spawn((Mesh3d(solid_mesh), MeshMaterial3d(rock), bevy::gltf::GltfMaterialName("rock.tga".into()))).id();
            let node = w.spawn_empty().id();
            let pale = w.spawn((Mesh3d(pale_mesh), MeshMaterial3d(glass), bevy::gltf::GltfMaterialName("fade.tga".into()))).id();
            w.entity_mut(node).add_child(pale);
            let root = w.spawn(crate::combat::Asteroid::new_for_test()).id();
            w.entity_mut(root).insert(crate::combat::BreakShard { slot: 1, at: Vec3::ZERO, extent: 8.0, parent: root });
            w.entity_mut(root).add_child(solid);
            w.entity_mut(root).add_child(node);
            (root, solid, pale)
        };
        app.update();
        let w = app.world();
        assert!(w.get::<Visibility>(solid).is_none(), "the lit rock stays");
        assert_eq!(w.get::<Visibility>(pale).copied(), Some(Visibility::Hidden), "the blended cut is hidden");
    }

    #[test]
    fn break_speed_one_does_not_move_the_mesh_and_a_slower_one_lags_without_touching_the_collider() {
        let spawn = Transform::IDENTITY;
        let current = Transform { translation: Vec3::X * 10.0, rotation: Quat::from_rotation_y(std::f32::consts::FRAC_PI_2), scale: Vec3::ONE };
        let (lag, correction) = fragment_lag(spawn, current, 1.0);
        assert!(lag.abs_diff_eq(Vec3::ZERO, 1e-4), "speed 1 has no lag");
        assert!((current.rotation * correction).dot(current.rotation).abs() > 0.999, "speed 1 keeps the spin");
        let (lag, correction) = fragment_lag(spawn, current, 0.4);
        assert!(lag.abs_diff_eq(current.rotation.inverse() * (Vec3::X * -6.0), 1e-3), "40% of the drift, the rest pulled back: {lag:?}");
        let drawn = current.rotation * correction;
        let (axis, angle) = drawn.to_axis_angle();
        assert!(axis.dot(Vec3::Y).abs() > 0.9 && (angle.abs() - 0.4 * std::f32::consts::FRAC_PI_2).abs() < 1e-3, "spin is 40% of the tumble");

        let mut app = app(serde_json::json!({"asteroids": {"break_speed": 0.4}}));
        app.add_systems(Update, lag_fragments);
        let (root, child) = {
            let w = app.world_mut();
            let child = w.spawn(Transform::from_xyz(0.0, 0.0, 1.0)).id();
            let root = w
                .spawn((
                    crate::combat::Asteroid::new_for_test(),
                    crate::combat::BreakShard { slot: 0, at: Vec3::ZERO, extent: 4.0, parent: Entity::PLACEHOLDER },
                    Transform::IDENTITY,
                ))
                .id();
            w.entity_mut(root).add_child(child);
            (root, child)
        };
        app.update();
        {
            let mut tf = app.world_mut().get_mut::<Transform>(root).unwrap();
            tf.translation = Vec3::X * 10.0;
        }
        app.update();
        let w = app.world();
        assert_eq!(w.get::<Transform>(root).unwrap().translation, Vec3::X * 10.0, "the collider entity stays on the simulation");
        let child_tf = w.get::<Transform>(child).unwrap();
        assert!(child_tf.translation.x < -5.0, "the mesh is most of the way back toward the break: {:?}", child_tf.translation);
    }

    #[test]
    fn a_slower_break_keeps_the_chips_slower_and_alive_longer() {
        let mut app = app(serde_json::json!({"asteroids": {"break_speed": 0.4, "puff_scale": 0.4, "mesh": {"enable": true, "debris": 1, "debris_seconds": 4.0}}}));
        app.add_systems(Update, cosmetic_debris);
        let mesh = app.world_mut().resource_mut::<Assets<Mesh>>().add(Mesh::from(Cuboid::default()));
        let mat = app.world_mut().resource_mut::<Assets<StandardMaterial>>().add(StandardMaterial::default());
        app.insert_resource(RockLibrary { handles: vec![mesh.clone()], shards: Vec::new(), glows: Vec::new(), chunk: mesh.clone(), puff: mesh, puff_mat: mat });
        let image = app.world_mut().resource_mut::<Assets<Image>>().add(Image::default());
        let rock_mat = app.world_mut().resource_mut::<Assets<StandardMaterial>>().add(StandardMaterial { base_color_texture: Some(image), ..default() });
        let parent = app.world_mut().spawn_empty().id();
        let mesh_ent = app.world_mut().spawn(MeshMaterial3d(rock_mat)).id();
        app.world_mut().entity_mut(parent).add_child(mesh_ent);
        app.world_mut().spawn(crate::combat::BreakShard { slot: 0, at: Vec3::ZERO, extent: 20.0, parent });
        app.update();
        let mut chip_life = 0.0;
        let mut chip_speed = 0.0;
        let mut puff_life = 0.0;
        let mut puff_size = 0.0;
        let mut saw_chip = false;
        let mut saw_puff = false;
        for bit in app.world_mut().query::<&Debris>().iter(app.world()) {
            if bit.puff {
                saw_puff = true;
                puff_life = bit.life;
                puff_size = bit.start;
            } else {
                saw_chip = true;
                chip_life = bit.life;
                chip_speed = bit.velocity.length();
            }
        }
        assert!(saw_chip && saw_puff);
        assert!((chip_life - 10.0).abs() < 1e-3 && (puff_life - 10.0).abs() < 1e-3, "4s / 0.4 so they outlast the slower drift");
        assert!(chip_speed < 8.0, "chips drift at 40%: {chip_speed}");
        assert!((puff_size - 4.0).abs() < 0.05, "half of a 20-wide parent, then 40%: {puff_size}");
    }

    #[test]
    fn dressing_reads_the_rock_and_does_not_write_it() {
        let mut app = app(serde_json::json!({
            "asteroids": {"crack_glow": 0.7, "crack_onset": 0.2, "glint_chance": 1.0, "glint_glow": 0.5, "trail_alpha": 0.1}
        }));
        app.add_systems(Update, (damage_cracks, mineral_glints, dust_trails));
        let root = app.world_mut().spawn((crate::combat::Asteroid::new_for_test(), Transform::from_xyz(3.0, 4.0, 5.0))).id();
        {
            let mut body = app.world_mut().get_mut::<crate::combat::Asteroid>(root).unwrap();
            body.hp = 12.0;
            body.velocity = Vec3::X * 4.0;
            body.tumble = 0.3;
        }
        app.update();
        let w = app.world();
        let body = w.get::<crate::combat::Asteroid>(root).unwrap();
        let tf = w.get::<Transform>(root).unwrap();
        assert_eq!((body.hp, body.velocity, body.tumble), (12.0, Vec3::X * 4.0, 0.3));
        assert_eq!(tf.translation, Vec3::new(3.0, 4.0, 5.0));
    }

    #[test]
    fn damaging_an_intact_rock_spawns_cracks_with_their_own_material() {
        let mut app = app(serde_json::json!({"asteroids": {"crack_glow": 0.7, "crack_onset": 0.2}}));
        app.add_systems(Update, damage_cracks);
        let fallback = Handle::<StandardMaterial>::default();
        let before = app.world().resource::<Assets<StandardMaterial>>().get(&fallback).cloned();
        let root = app.world_mut().spawn((crate::combat::Asteroid::new_for_test(), Transform::default())).id();
        app.update();
        {
            let mem = app.world().get::<CrackMem>(root).expect("an intact rock still records its hit points");
            assert_eq!(mem.shown, 0.0);
            assert_eq!(mem.mesh, Handle::default());
            assert!(app.world().get::<Children>(root).is_none(), "an intact rock has no crack mesh yet");
        }
        app.world_mut().get_mut::<crate::combat::Asteroid>(root).unwrap().hp = 10.0;
        app.update();
        let w = app.world();
        let mem = w.get::<CrackMem>(root).expect("damage keeps the crack record");
        assert_ne!(mem.mesh, Handle::<Mesh>::default(), "later damage spawns a crack mesh");
        assert_ne!(mem.mat, fallback, "the crack keeps its own material, not the shared default");
        assert!(mem.shown > 0.0);
        let kids: Vec<_> = w.get::<Children>(root).map(|c| c.iter().collect()).unwrap_or_default();
        assert!(kids.iter().any(|&c| w.get::<Mesh3d>(c).is_some_and(|m| m.0 == mem.mesh)), "the crack mesh is a child of the rock");
        let crack = w.resource::<Assets<StandardMaterial>>().get(&mem.mat).expect("crack material");
        assert!(crack.unlit);
        let drawn = crack.base_color.to_linear();
        assert!(drawn.red > 1.0, "cracks stay bright enough to read on the rock, got {drawn:?}");
        if let Some(shared) = w.resource::<Assets<StandardMaterial>>().get(&fallback) {
            let now = shared.base_color.to_linear();
            if let Some(was) = before.as_ref() {
                assert_eq!(now, was.base_color.to_linear(), "the shared default material is left alone");
            } else {
                assert_eq!(now.to_vec3(), Vec3::ONE);
            }
        }
        assert_eq!(w.get::<crate::combat::Asteroid>(root).unwrap().hp, 10.0, "cracks only read hit points");
    }

    #[test]
    fn crack_mesh_sits_outside_the_drawn_rock_and_stays_visible() {
        let carve = super::super::asteroid_mesh::RockCarve {
            seed: 11,
            lumpiness: 0.26,
            craters: 6,
            crater_depth: 0.28,
            subdiv: 5,
            crease: 55.0,
            fracture_roughness: 0.0,
            fracture_scale: 1.0,
            fracture_tint: 0.0,
        };
        let mut app = app(serde_json::json!({
            "asteroids": {
                "crack_glow": 0.7, "crack_onset": 0.2,
                "mesh": {"enable": true, "variants": 1, "seed": 11, "lumpiness": 0.26, "craters": 6, "crater_depth": 0.28, "subdiv": 5}
            }
        }));
        app.add_plugins(bevy::transform::TransformPlugin);
        app.add_systems(Update, damage_cracks.after(style_classic));
        let rock_mesh = app.world_mut().resource_mut::<Assets<Mesh>>().add(super::super::asteroid_mesh::build_rock(carve, 0));
        let mat_handle = {
            let image = app.world_mut().resource_mut::<Assets<Image>>().add(Image::default());
            app.world_mut().resource_mut::<Assets<StandardMaterial>>().add(StandardMaterial { base_color_texture: Some(image), unlit: true, ..default() })
        };
        app.insert_resource(RockLibrary {
            handles: vec![rock_mesh.clone()],
            shards: Vec::new(),
            glows: Vec::new(),
            chunk: rock_mesh.clone(),
            puff: rock_mesh,
            puff_mat: mat_handle,
        });
        let mat = textured(app.world_mut(), false, AlphaMode::Opaque);
        app.world_mut().spawn((crate::MainCamera, Camera3d::default(), Transform::from_xyz(4.0, 18.0, 48.0)));
        // Retail-sized hull, then a scene node so the drawn mesh is not on the asteroid entity.
        let hull = Mesh::from(Cuboid::from_size(Vec3::splat(30.0)));
        let (root, node, child) = {
            let w = app.world_mut();
            let mesh = w.resource_mut::<Assets<Mesh>>().add(hull);
            let child = w.spawn((Mesh3d(mesh), MeshMaterial3d(mat.clone()), GltfMaterialName("rock.tga".into()), Transform::default())).id();
            let node = w.spawn((Transform::from_xyz(1.5, -0.5, 0.8).with_rotation(Quat::from_rotation_y(0.4)),)).id();
            w.entity_mut(node).add_child(child);
            let root = w.spawn((crate::combat::Asteroid::new_for_test(), Transform::from_xyz(4.0, 5.0, 6.0).with_rotation(Quat::from_rotation_x(0.3)))).id();
            w.entity_mut(root).add_child(node);
            w.get_mut::<crate::combat::Asteroid>(root).unwrap().radius = 15.0;
            w.get_mut::<crate::combat::Asteroid>(root).unwrap().hp = 50.0;
            (root, node, child)
        };
        app.update();
        app.world_mut().get_mut::<crate::combat::Asteroid>(root).unwrap().hp = 25.0;
        app.update();
        // Tumble the rock after the cracks exist. The crack child must ride the drawn mesh.
        app.world_mut().get_mut::<Transform>(root).unwrap().rotate_y(0.9);
        app.update();
        app.update();
        let w = app.world();
        let mem = w.get::<CrackMem>(root).expect("damage spawns cracks");
        assert_ne!(mem.mesh, Handle::<Mesh>::default());
        let crack_ent = mem.crack.expect("crack entity");
        assert_eq!(w.get::<ChildOf>(crack_ent).map(|c| c.parent()), Some(child), "cracks parent to the drawn mesh, not the collider");
        assert_ne!(w.get::<Visibility>(crack_ent).copied(), Some(Visibility::Hidden), "the restyle pass must not hide cracks");
        let fit = *w.get::<Transform>(child).unwrap();
        assert!(fit.scale.x > 1.0, "the drawn mesh carries a non-identity fit: {fit:?}");
        assert_ne!(*w.get::<Transform>(node).unwrap(), Transform::IDENTITY, "the scene node is rotated and offset");
        let drawn = w.get::<Mesh3d>(child).unwrap().0.clone();
        let mesh_gt = *w.get::<GlobalTransform>(child).expect("drawn mesh world pose");
        let crack_gt = *w.get::<GlobalTransform>(crack_ent).expect("crack world pose");
        let asset = w.resource::<Assets<Mesh>>().get(&drawn).unwrap();
        let mut surface = Vec::new();
        if let Some(bevy::mesh::VertexAttributeValues::Float32x3(pos)) = asset.attribute(Mesh::ATTRIBUTE_POSITION) {
            for p in pos {
                surface.push(mesh_gt.transform_point(Vec3::from_array(*p)));
            }
        }
        let idx = mesh_indices(asset);
        assert!(idx.len() >= 3, "drawn mesh has triangles");
        let crack = w.resource::<Assets<Mesh>>().get(&mem.mesh).unwrap();
        let Some(bevy::mesh::VertexAttributeValues::Float32x3(cpos)) = crack.attribute(Mesh::ATTRIBUTE_POSITION) else { panic!("crack positions") };
        assert!(cpos.len() >= 16, "several crack ribbons, got {}", cpos.len());
        let limit = 15.0 * 0.02;
        let mut worst = 0.0f32;
        for p in cpos {
            let world = crack_gt.transform_point(Vec3::from_array(*p));
            let mut nearest = f32::MAX;
            let mut i = 0;
            while i + 2 < idx.len() {
                let a = surface[idx[i] as usize];
                let b = surface[idx[i + 1] as usize];
                let c = surface[idx[i + 2] as usize];
                nearest = nearest.min(point_triangle_distance(world, a, b, c));
                i += 3;
            }
            worst = worst.max(nearest);
            assert!(nearest <= limit, "crack vertex {world:?} is {nearest} from the drawn surface (limit {limit})");
        }
        assert!(worst <= limit, "worst crack-to-surface distance {worst}");
        assert!(!mem.impacts.is_empty(), "damage with no hit still seeds a crack site");
        let mat = w.resource::<Assets<StandardMaterial>>().get(&mem.mat).unwrap();
        assert!(crack.attribute(Mesh::ATTRIBUTE_COLOR).is_some(), "crack arms carry a core-to-tip colour");
        assert!(mat.unlit && mat.depth_bias >= 2.0 && mat.base_color.to_linear().alpha > 0.8);
        let _ = node;
    }

    fn hit_rock(app: &mut App, rock: Entity, at: Vec3) {
        app.world_mut().resource_mut::<Messages<crate::fx::EffectStarted>>().write(crate::fx::EffectStarted {
            entity: rock,
            effect: 0,
            at,
            forward: at.normalize_or(Vec3::Y),
            shell: None,
            host: Some(rock),
            material: Some("Stone"),
        });
    }

    #[test]
    fn a_hit_seeds_a_crack_at_that_direction_and_a_near_hit_merges() {
        let mut app = app(serde_json::json!({"asteroids": {"crack_glow": 0.7, "crack_onset": 0.2}}));
        app.add_plugins(bevy::transform::TransformPlugin);
        app.add_systems(Update, damage_cracks);
        let root = app.world_mut().spawn((crate::combat::Asteroid::new_for_test(), Transform::from_xyz(2.0, 0.0, 0.0), GlobalTransform::from_xyz(2.0, 0.0, 0.0))).id();
        app.world_mut().get_mut::<crate::combat::Asteroid>(root).unwrap().radius = 4.0;
        app.world_mut().get_mut::<crate::combat::Asteroid>(root).unwrap().hp = 50.0;
        app.update();
        // First hit, well under the onset: a short crack still appears at the impact.
        app.world_mut().get_mut::<crate::combat::Asteroid>(root).unwrap().hp = 48.0;
        hit_rock(&mut app, root, Vec3::new(6.0, 0.0, 0.0));
        app.update();
        let dir = app.world().get::<CrackMem>(root).expect("hit recorded").impacts[0].dir;
        assert!(dir.dot(Vec3::X) > 0.85, "the site sits on the hit direction, got {dir:?}");
        assert_ne!(app.world().get::<CrackMem>(root).unwrap().mesh, Handle::<Mesh>::default(), "the first hit draws a crack");
        let weight = app.world().get::<CrackMem>(root).unwrap().impacts[0].weight;
        // About 15 degrees away: same site, heavier.
        hit_rock(&mut app, root, Vec3::new(2.0 + 4.0 * 0.96, 4.0 * 0.28, 0.0));
        app.world_mut().get_mut::<crate::combat::Asteroid>(root).unwrap().hp = 46.0;
        app.update();
        let mem = app.world().get::<CrackMem>(root).unwrap();
        assert_eq!(mem.impacts.len(), 1, "a nearby hit grows the same site");
        assert!(mem.impacts[0].weight > weight);
        // A hit on the far side starts its own site.
        hit_rock(&mut app, root, Vec3::new(-2.0, 0.0, 0.0));
        app.world_mut().get_mut::<crate::combat::Asteroid>(root).unwrap().hp = 44.0;
        app.update();
        assert_eq!(app.world().get::<CrackMem>(root).unwrap().impacts.len(), 2);
    }

    #[test]
    fn a_split_off_child_rock_cracks_when_it_is_hit() {
        let carve = super::super::asteroid_mesh::RockCarve {
            seed: 11,
            lumpiness: 0.2,
            craters: 1,
            crater_depth: 0.1,
            subdiv: 2,
            crease: 55.0,
            fracture_roughness: 0.0,
            fracture_scale: 1.0,
            fracture_tint: 0.0,
        };
        let mut app = app(serde_json::json!({
            "surfaces": {"default": {"roughness": 0.8}},
            "asteroids": {
                "crack_glow": 0.7, "crack_onset": 0.05, "fracture_glow": 1.4,
                "mesh": {"enable": true, "variants": 1, "seed": 11, "subdiv": 2, "shards": true}
            }
        }));
        app.add_plugins(bevy::transform::TransformPlugin);
        app.add_systems(Update, damage_cracks.after(style_classic));
        let (rock, shard, glow) = {
            let mut meshes = app.world_mut().resource_mut::<Assets<Mesh>>();
            let rock = meshes.add(super::super::asteroid_mesh::build_rock(carve, 0));
            let (piece, caps, glow_mesh) = super::super::asteroid_mesh::build_shard(carve, 0, 0);
            assert!(caps > 0);
            (rock, meshes.add(piece), meshes.add(glow_mesh))
        };
        let mat_handle = {
            let image = app.world_mut().resource_mut::<Assets<Image>>().add(Image::default());
            app.world_mut().resource_mut::<Assets<StandardMaterial>>().add(StandardMaterial { base_color_texture: Some(image), unlit: true, ..default() })
        };
        let chunk = app.world_mut().resource_mut::<Assets<Mesh>>().add(Mesh::from(Cuboid::default()));
        app.insert_resource(RockLibrary { handles: vec![rock], shards: vec![vec![shard]], glows: vec![vec![glow]], chunk: chunk.clone(), puff: chunk, puff_mat: mat_handle });
        // The child exists before its scene mesh, the same order as a breakup spawn.
        let child = app
            .world_mut()
            .spawn((
                crate::combat::Asteroid::new_for_test(),
                crate::combat::BreakShard { slot: 0, at: Vec3::ZERO, extent: 8.0, parent: Entity::PLACEHOLDER },
                Transform::from_xyz(3.0, 0.0, 0.0),
                GlobalTransform::from_xyz(3.0, 0.0, 0.0),
            ))
            .id();
        app.world_mut().get_mut::<crate::combat::Asteroid>(child).unwrap().hp = 30.0;
        app.world_mut().get_mut::<crate::combat::Asteroid>(child).unwrap().radius = 4.0;
        app.update();
        assert!(app.world().get::<CrackMem>(child).is_some(), "a late child rock gets crack state");
        // A hit can arrive before the drawn mesh. It must be kept and applied once the host exists.
        app.world_mut().get_mut::<crate::combat::Asteroid>(child).unwrap().hp = 27.0;
        hit_rock(&mut app, child, Vec3::new(7.0, 0.0, 0.0));
        app.update();
        let mat = textured(app.world_mut(), false, AlphaMode::Opaque);
        let host = {
            let w = app.world_mut();
            let mesh = w.resource_mut::<Assets<Mesh>>().add(Mesh::from(Cuboid::from_size(Vec3::splat(8.0))));
            let host = w.spawn((Mesh3d(mesh), MeshMaterial3d(mat), GltfMaterialName("rock.tga".into()), Transform::default())).id();
            w.entity_mut(child).add_child(host);
            host
        };
        app.update();
        app.update();
        let w = app.world();
        let mem = w.get::<CrackMem>(child).expect("child crack state");
        assert_eq!(mem.host, Some(host), "cracks parent to the child's drawn mesh");
        assert_eq!(mem.impacts.len(), 1, "the hit that named the child becomes a site");
        assert!(mem.impacts[0].dir.dot(Vec3::X) > 0.7, "the site sits on the struck side, got {:?}", mem.impacts[0].dir);
        assert_ne!(mem.mesh, Handle::<Mesh>::default(), "the child draws a crack mesh");
        let crack = mem.crack.expect("crack entity");
        assert_eq!(w.get::<ChildOf>(crack).map(|c| c.parent()), Some(host));
        let glow_ent = w.get::<Children>(host).into_iter().flatten().copied().find(|&e| w.get::<FractureHot>(e).is_some());
        assert!(glow_ent.is_some(), "the split face still gets its fracture glow");
        assert_ne!(glow_ent.and_then(|e| w.get::<Visibility>(e).copied()), Some(Visibility::Hidden));
    }

    #[test]
    fn crack_sites_stay_put_when_the_camera_and_the_rock_move() {
        let mut app = app(serde_json::json!({"asteroids": {"crack_glow": 0.7, "crack_onset": 0.05}}));
        app.add_plugins(bevy::transform::TransformPlugin);
        app.add_systems(Update, damage_cracks);
        let cam = app.world_mut().spawn((crate::MainCamera, Camera3d::default(), Transform::from_xyz(0.0, 8.0, 20.0))).id();
        let root = app.world_mut().spawn((crate::combat::Asteroid::new_for_test(), Transform::default(), GlobalTransform::IDENTITY)).id();
        app.world_mut().get_mut::<crate::combat::Asteroid>(root).unwrap().hp = 40.0;
        app.update();
        app.world_mut().get_mut::<crate::combat::Asteroid>(root).unwrap().hp = 30.0;
        hit_rock(&mut app, root, Vec3::Y * 3.0);
        app.update();
        let before = app.world().get::<CrackMem>(root).unwrap().impacts[0].dir;
        app.world_mut().get_mut::<Transform>(root).unwrap().rotate_y(1.1);
        app.world_mut().get_mut::<Transform>(cam).unwrap().translation = Vec3::new(12.0, 3.0, -9.0);
        app.update();
        let after = app.world().get::<CrackMem>(root).unwrap().impacts[0].dir;
        assert!(before.abs_diff_eq(after, 1e-4), "sites stay in the rock's local frame: {before:?} vs {after:?}");
    }

    fn crack_red(app: &App, root: Entity, site: u8) -> f32 {
        let mem = app.world().get::<CrackMem>(root).unwrap();
        let mesh = app.world().resource::<Assets<Mesh>>().get(&mem.mesh).unwrap();
        let Some(bevy::mesh::VertexAttributeValues::Float32x4(cols)) = mesh.attribute(Mesh::ATTRIBUTE_COLOR) else { panic!("crack colours") };
        cols.iter().enumerate().filter(|(i, _)| mem.site_of.get(*i) == Some(&site)).map(|(_, c)| c[0]).fold(0.0, f32::max)
    }

    #[test]
    fn cracks_cool_to_a_dark_fissure_and_a_rehit_reheats_only_that_site() {
        let mut app = app(serde_json::json!({"asteroids": {"crack_glow": 0.7, "crack_onset": 0.05, "crack_cool_secs": 2.0}}));
        app.add_plugins(bevy::transform::TransformPlugin);
        app.insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(std::time::Duration::from_secs_f32(0.5)));
        app.add_systems(Update, damage_cracks);
        let root = app.world_mut().spawn((crate::combat::Asteroid::new_for_test(), Transform::default(), GlobalTransform::IDENTITY)).id();
        app.world_mut().get_mut::<crate::combat::Asteroid>(root).unwrap().hp = 50.0;
        app.update();
        app.world_mut().get_mut::<crate::combat::Asteroid>(root).unwrap().hp = 48.0;
        hit_rock(&mut app, root, Vec3::X * 4.0);
        app.update();
        app.world_mut().get_mut::<crate::combat::Asteroid>(root).unwrap().hp = 46.0;
        hit_rock(&mut app, root, Vec3::NEG_X * 4.0);
        app.update();
        assert_eq!(app.world().get::<CrackMem>(root).unwrap().impacts.len(), 2);
        let hot = crack_red(&app, root, 0);
        assert!(hot > 0.4, "a fresh crack is hot, got {hot}");
        for _ in 0..12 {
            app.update();
        }
        let ages: Vec<f32> = app.world().get::<CrackMem>(root).unwrap().impacts.iter().map(|s| s.age).collect();
        let cool = crack_red(&app, root, 0);
        assert!(ages.iter().all(|age| *age >= 2.0), "sites reach the cool time, ages {ages:?}");
        assert!(cool < 0.15, "by crack_cool_secs the crack is a dark fissure, got {cool}");
        assert!(cool > 0.02, "the cooled fissure stays drawn, got {cool}");
        // Re-hit only the first site.
        app.world_mut().get_mut::<crate::combat::Asteroid>(root).unwrap().hp = 44.0;
        hit_rock(&mut app, root, Vec3::X * 4.0);
        app.update();
        let reheated = crack_red(&app, root, 0);
        let stayed = crack_red(&app, root, 1);
        assert!(reheated > 0.4, "a re-hit reheats its own site, got {reheated}");
        assert!(stayed < 0.15, "the other site stays cool, got {stayed}");
    }

    #[test]
    fn pause_freezes_crack_cooling() {
        let mut app = app(serde_json::json!({"asteroids": {"crack_glow": 0.7, "crack_onset": 0.05, "crack_cool_secs": 15.0}}));
        app.add_plugins(bevy::transform::TransformPlugin);
        app.insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(std::time::Duration::from_secs_f32(0.5)));
        app.add_systems(Update, damage_cracks);
        let root = app.world_mut().spawn((crate::combat::Asteroid::new_for_test(), Transform::default(), GlobalTransform::IDENTITY)).id();
        app.world_mut().get_mut::<crate::combat::Asteroid>(root).unwrap().hp = 50.0;
        app.update();
        app.world_mut().get_mut::<crate::combat::Asteroid>(root).unwrap().hp = 47.0;
        hit_rock(&mut app, root, Vec3::Y * 4.0);
        app.update();
        app.update();
        let age = app.world().get::<CrackMem>(root).unwrap().impacts[0].age;
        assert!(age > 0.0, "cooling advances with game time");
        app.world_mut().resource_mut::<Time<Virtual>>().pause();
        app.update();
        app.update();
        let paused = app.world().get::<CrackMem>(root).unwrap().impacts[0].age;
        assert!((paused - age).abs() < 1e-4, "pause freezes cooling: {age} vs {paused}");
    }

    #[test]
    fn fallback_cracks_face_the_camera_once_and_then_stay_put() {
        let mut app = app(serde_json::json!({"asteroids": {"crack_glow": 0.7, "crack_onset": 0.2}}));
        app.add_plugins(bevy::transform::TransformPlugin);
        app.add_systems(Update, damage_cracks);
        let cam = app.world_mut().spawn((crate::MainCamera, Camera3d::default(), Transform::from_xyz(0.0, 0.0, 18.0), GlobalTransform::from_xyz(0.0, 0.0, 18.0))).id();
        let root = app.world_mut().spawn((crate::combat::Asteroid::new_for_test(), Transform::default(), GlobalTransform::IDENTITY)).id();
        app.world_mut().get_mut::<crate::combat::Asteroid>(root).unwrap().hp = 50.0;
        app.update();
        app.world_mut().get_mut::<crate::combat::Asteroid>(root).unwrap().hp = 20.0;
        app.update();
        let dir = app.world().get::<CrackMem>(root).expect("fallback site").impacts[0].dir;
        assert!(dir.dot(Vec3::Z) > 0.35, "a fallback crack starts on the camera-facing side, got {dir:?}");
        app.world_mut().get_mut::<Transform>(cam).unwrap().translation = Vec3::new(0.0, 0.0, -18.0);
        app.update();
        let again = app.world().get::<CrackMem>(root).unwrap().impacts[0].dir;
        assert!(dir.abs_diff_eq(again, 1e-4), "the fallback site is not re-aimed when the camera moves: {dir:?} vs {again:?}");
    }

    #[test]
    fn damage_without_a_hit_still_seeds_cracks_and_refreshes_the_bounds() {
        let mut app = app(serde_json::json!({"asteroids": {"crack_glow": 0.7, "crack_onset": 0.2}}));
        app.add_systems(Update, damage_cracks);
        let root = app.world_mut().spawn((crate::combat::Asteroid::new_for_test(), Transform::default())).id();
        app.world_mut().get_mut::<crate::combat::Asteroid>(root).unwrap().hp = 50.0;
        app.update();
        app.world_mut().get_mut::<crate::combat::Asteroid>(root).unwrap().hp = 20.0;
        app.update();
        let (crack, mesh, first) = {
            let mem = app.world().get::<CrackMem>(root).expect("fallback cracks");
            assert!(!mem.impacts.is_empty(), "no hit message still seeds a site");
            let crack = mem.crack.expect("crack entity");
            let bounds = *app.world().get::<bevy::camera::primitives::Aabb>(crack).expect("spawn stores bounds");
            (crack, mem.mesh.clone(), bounds)
        };
        app.world_mut().get_mut::<crate::combat::Asteroid>(root).unwrap().hp = 4.0;
        app.update();
        let mem = app.world().get::<CrackMem>(root).unwrap();
        assert_eq!(mem.mesh, mesh);
        let rebuilt = app.world().resource::<Assets<Mesh>>().get(&mesh).unwrap();
        let expect = crack_bounds(rebuilt).expect("rebuilt bounds");
        let got = *app.world().get::<bevy::camera::primitives::Aabb>(crack).expect("rebuild stores bounds");
        assert!(got.center.abs_diff_eq(expect.center, 1e-3) && got.half_extents.abs_diff_eq(expect.half_extents, 1e-3), "bounds follow the rebuilt mesh");
        assert!(got.half_extents.cmpge(first.half_extents * 0.5).all(), "grown cracks keep a usable bound");
    }

    fn point_triangle_distance(p: Vec3, a: Vec3, b: Vec3, c: Vec3) -> f32 {
        let ab = b - a;
        let ac = c - a;
        let ap = p - a;
        let d1 = ab.dot(ap);
        let d2 = ac.dot(ap);
        if d1 <= 0.0 && d2 <= 0.0 {
            return ap.length();
        }
        let bp = p - b;
        let d3 = ab.dot(bp);
        let d4 = ac.dot(bp);
        if d3 >= 0.0 && d4 <= d3 {
            return bp.length();
        }
        let vc = d1 * d4 - d3 * d2;
        if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
            let v = d1 / (d1 - d3);
            return (a + ab * v - p).length();
        }
        let cp = p - c;
        let d5 = ab.dot(cp);
        let d6 = ac.dot(cp);
        if d6 >= 0.0 && d5 <= d6 {
            return cp.length();
        }
        let vb = d5 * d2 - d1 * d6;
        if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
            let w = d2 / (d2 - d6);
            return (a + ac * w - p).length();
        }
        let va = d3 * d6 - d5 * d4;
        if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
            let w = (d4 - d3) / ((d4 - d3) + (d5 - d6));
            return (b + (c - b) * w - p).length();
        }
        let denom = 1.0 / (va + vb + vc);
        let v = vb * denom;
        let w = vc * denom;
        (a + ab * v + ac * w - p).length()
    }

    #[test]
    fn fracture_glow_stays_visible_after_two_frames() {
        let carve = super::super::asteroid_mesh::RockCarve {
            seed: 11,
            lumpiness: 0.2,
            craters: 1,
            crater_depth: 0.1,
            subdiv: 2,
            crease: 55.0,
            fracture_roughness: 0.0,
            fracture_scale: 1.0,
            fracture_tint: 0.0,
        };
        let mut app = app(serde_json::json!({
            "surfaces": {"default": {"roughness": 0.8}},
            "asteroids": {"fracture_glow": 1.4, "fracture_cool_seconds": 6.0, "crack_glow": 0.7, "mesh": {"enable": true, "variants": 1, "seed": 11, "subdiv": 2, "shards": true}}
        }));
        app.add_plugins(bevy::transform::TransformPlugin);
        app.insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(std::time::Duration::from_secs_f32(0.2)));
        app.add_systems(Update, (cool_fractures, damage_cracks).after(style_classic));
        let (rock, shard, glow) = {
            let mut meshes = app.world_mut().resource_mut::<Assets<Mesh>>();
            let rock = meshes.add(super::super::asteroid_mesh::build_rock(carve, 0));
            let (piece, caps, glow_mesh) = super::super::asteroid_mesh::build_shard(carve, 0, 0);
            assert!(caps > 0);
            (rock, meshes.add(piece), meshes.add(glow_mesh))
        };
        let mat_handle = {
            let image = app.world_mut().resource_mut::<Assets<Image>>().add(Image::default());
            app.world_mut().resource_mut::<Assets<StandardMaterial>>().add(StandardMaterial { base_color_texture: Some(image), unlit: true, ..default() })
        };
        app.insert_resource(RockLibrary {
            handles: vec![rock],
            shards: vec![vec![shard.clone()]],
            glows: vec![vec![glow.clone()]],
            chunk: shard.clone(),
            puff: shard,
            puff_mat: mat_handle,
        });
        let mat = textured(app.world_mut(), false, AlphaMode::Opaque);
        let (root, child) = {
            let w = app.world_mut();
            let (root, child) = mesh(w, &mat, "rock.tga", true);
            w.entity_mut(root).insert(crate::combat::BreakShard { slot: 0, at: Vec3::ZERO, extent: 4.0, parent: root });
            (root, child)
        };
        app.update();
        app.update();
        let w = app.world();
        let glow_ent = w.get::<Children>(child).into_iter().flatten().copied().find(|&e| w.get::<FractureHot>(e).is_some()).expect("the break spawns a glow sheet");
        assert_ne!(w.get::<Visibility>(glow_ent).copied(), Some(Visibility::Hidden), "hide_retail_cut must not hide the fracture glow");
        assert!(w.get::<RockLook>(glow_ent).is_some());
        assert_eq!(w.get::<Mesh3d>(glow_ent).map(|m| m.0.clone()), Some(glow.clone()));
        let hot = w.get::<FractureHot>(glow_ent).unwrap();
        let drawn = w.resource::<Assets<StandardMaterial>>().get(&hot.mat).unwrap().base_color.to_linear();
        assert!(drawn.red > 1.0, "fracture_glow 1.4 lifts the unlit base colour, got {drawn:?}");
        assert!(drawn.red > drawn.green + 0.3 && drawn.alpha > 0.5, "the glow stays orange, not the rock colour: {drawn:?}");
        let glow_mat = w.resource::<Assets<StandardMaterial>>().get(&hot.mat).unwrap();
        assert!(glow_mat.unlit, "the fracture sheet stays unlit so the glow colour is what is drawn");
        let rock_mat = w.get::<MeshMaterial3d<super::super::surfaces::SurfaceMaterial>>(child);
        assert!(rock_mat.is_some(), "the remaster path draws the shard with the surfaces material");
        // The sheet has to sit on the drawn cut, in world space, after the fit transform.
        let shard_gt = *w.get::<GlobalTransform>(child).expect("shard world pose");
        let glow_gt = *w.get::<GlobalTransform>(glow_ent).expect("glow world pose");
        let shard_mesh = w.get::<Mesh3d>(child).unwrap().0.clone();
        let shard_asset = w.resource::<Assets<Mesh>>().get(&shard_mesh).unwrap();
        let glow_asset = w.resource::<Assets<Mesh>>().get(&glow).unwrap();
        let mut shard_pts = Vec::new();
        if let Some(bevy::mesh::VertexAttributeValues::Float32x3(pos)) = shard_asset.attribute(Mesh::ATTRIBUTE_POSITION) {
            shard_pts.extend(pos.iter().map(|p| shard_gt.transform_point(Vec3::from_array(*p))));
        }
        let Some(bevy::mesh::VertexAttributeValues::Float32x3(gpos)) = glow_asset.attribute(Mesh::ATTRIBUTE_POSITION) else { panic!("glow positions") };
        assert!(gpos.len() >= 3, "the fracture sheet has triangles");
        let extent = shard_pts.iter().map(|p| p.distance(shard_gt.translation())).fold(0.2, f32::max);
        for p in gpos {
            let world = glow_gt.transform_point(Vec3::from_array(*p));
            let nearest = shard_pts.iter().map(|q| q.distance(world)).fold(f32::MAX, f32::min);
            assert!(nearest <= extent * 0.08, "glow vertex {world:?} is {nearest} from the shard (extent {extent})");
        }
        let _ = root;
    }

    #[test]
    fn a_physics_root_break_bakes_the_glow_onto_the_shard() {
        let carve = super::super::asteroid_mesh::RockCarve {
            seed: 11,
            lumpiness: 0.2,
            craters: 1,
            crater_depth: 0.1,
            subdiv: 2,
            crease: 55.0,
            fracture_roughness: 0.0,
            fracture_scale: 1.0,
            fracture_tint: 0.0,
        };
        let mut app = app(serde_json::json!({
            "asteroids": {"fracture_glow": 1.4, "mesh": {"enable": true, "variants": 1, "seed": 11, "subdiv": 2, "shards": true}}
        }));
        app.add_plugins(bevy::transform::TransformPlugin);
        let (rock, shard, glow) = {
            let mut meshes = app.world_mut().resource_mut::<Assets<Mesh>>();
            let rock = meshes.add(super::super::asteroid_mesh::build_rock(carve, 0));
            let (piece, caps, glow_mesh) = super::super::asteroid_mesh::build_shard(carve, 0, 0);
            assert!(caps > 0);
            (rock, meshes.add(piece), meshes.add(glow_mesh))
        };
        let mat_handle = {
            let image = app.world_mut().resource_mut::<Assets<Image>>().add(Image::default());
            app.world_mut().resource_mut::<Assets<StandardMaterial>>().add(StandardMaterial { base_color_texture: Some(image), unlit: true, ..default() })
        };
        app.insert_resource(RockLibrary {
            handles: vec![rock],
            shards: vec![vec![shard.clone()]],
            glows: vec![vec![glow.clone()]],
            chunk: shard.clone(),
            puff: shard.clone(),
            puff_mat: mat_handle,
        });
        let mat = textured(app.world_mut(), false, AlphaMode::Opaque);
        let hull = Mesh::from(Cuboid::from_size(Vec3::splat(8.0)));
        let root = {
            let w = app.world_mut();
            let mesh = w.resource_mut::<Assets<Mesh>>().add(hull);
            w.spawn((
                crate::combat::Asteroid::new_for_test(),
                crate::combat::BreakShard { slot: 0, at: Vec3::ZERO, extent: 8.0, parent: Entity::PLACEHOLDER },
                Mesh3d(mesh),
                MeshMaterial3d(mat),
                GltfMaterialName("rock.tga".into()),
                Transform::default(),
            ))
            .id()
        };
        app.update();
        app.update();
        let w = app.world();
        let glow_ent = w.get::<Children>(root).into_iter().flatten().copied().find(|&e| w.get::<FractureHot>(e).is_some()).expect("physics-root break spawns a glow sheet");
        assert_ne!(w.get::<Visibility>(glow_ent).copied(), Some(Visibility::Hidden));
        let baked = w.get::<Mesh3d>(glow_ent).unwrap().0.clone();
        assert_ne!(baked, glow, "a mesh on the collider is baked, so the glow sheet is baked too");
        let shard_drawn = w.get::<Mesh3d>(root).unwrap().0.clone();
        assert_ne!(shard_drawn, shard);
        let (smin, smax) = super::super::asteroid_mesh::bounds(w.resource::<Assets<Mesh>>().get(&shard_drawn).unwrap()).unwrap();
        let (gmin, gmax) = super::super::asteroid_mesh::bounds(w.resource::<Assets<Mesh>>().get(&baked).unwrap()).unwrap();
        let shard_span = (smax - smin).max_element();
        let glow_span = (gmax - gmin).max_element();
        assert!(glow_span > shard_span * 0.4, "baked glow span {glow_span} should follow the shard span {shard_span}");
        let hot = w.get::<FractureHot>(glow_ent).unwrap();
        let drawn = w.resource::<Assets<StandardMaterial>>().get(&hot.mat).unwrap().base_color.to_linear();
        assert!(drawn.red > 1.0 && drawn.alpha > 0.5, "baked glow stays orange, got {drawn:?}");
    }

    #[test]
    fn glow_strength_keys_change_the_unlit_base_colour() {
        let drawn = |glow: f32| {
            let mut app = app(serde_json::json!({"asteroids": {"crack_glow": glow, "crack_onset": 0.2}}));
            app.add_systems(Update, damage_cracks);
            let root = app.world_mut().spawn((crate::combat::Asteroid::new_for_test(), Transform::default())).id();
            app.update();
            app.world_mut().get_mut::<crate::combat::Asteroid>(root).unwrap().hp = 8.0;
            app.update();
            let mat = app.world().get::<CrackMem>(root).unwrap().mat.clone();
            app.world().resource::<Assets<StandardMaterial>>().get(&mat).unwrap().base_color.to_linear().red
        };
        let dim = drawn(0.5);
        let bright = drawn(2.0);
        assert!(dim > 0.5 && bright > dim * 2.0, "crack_glow scales rgb: {dim} vs {bright}");

        let mut app = app(serde_json::json!({"asteroids": {"glint_chance": 1.0, "glint_glow": 2.0}}));
        app.add_systems(Update, mineral_glints);
        let mat = app.world_mut().resource_mut::<Assets<StandardMaterial>>().add(StandardMaterial { unlit: true, ..default() });
        let rock = app.world_mut().spawn((crate::combat::Asteroid::new_for_test(), Transform::default())).id();
        let glint = app
            .world_mut()
            .spawn((
                MeshMaterial3d(mat.clone()),
                Glint { phase: 1.2, mat: mat.clone(), color: Vec3::new(0.75, 0.82, 0.95), glow: 2.0, dir: Vec3::Y },
                Transform::default(),
                ChildOf(rock),
            ))
            .id();
        app.world_mut().entity_mut(rock).insert(GlintChecked);
        app.update();
        let lit = app.world().resource::<Assets<StandardMaterial>>().get(&mat).unwrap().base_color.to_linear();
        assert!(lit.red > 0.75, "glint_glow scales the unlit base colour, got {lit:?} on {glint:?}");

        assert!((unlit_glow(Vec3::new(1.0, 0.42, 0.12), 1.4, 1.0).to_linear().red - 1.4).abs() < 1e-4);
        assert!((unlit_glow(Vec3::new(1.0, 0.42, 0.12), 0.5, 1.0).to_linear().green - 0.21).abs() < 1e-4);
    }

    #[test]
    fn trail_motes_are_transient() {
        let mut app = app(serde_json::json!({"asteroids": {"trail_alpha": 0.14, "trail_seconds": 0.55}}));
        app.add_plugins(bevy::transform::TransformPlugin)
            .insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(std::time::Duration::ZERO))
            .add_systems(Update, dust_trails);
        app.world_mut().spawn((
            crate::combat::Asteroid::new_for_test(),
            crate::combat::BreakShard { slot: 0, at: Vec3::ZERO, extent: 8.0, parent: Entity::PLACEHOLDER },
            Transform::from_xyz(1.0, 2.0, 3.0),
            GlobalTransform::from_xyz(1.0, 2.0, 3.0),
        ));
        app.update();
        app.insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(std::time::Duration::from_secs_f32(0.3)));
        app.update();
        let motes: Vec<_> = app.world_mut().query::<(Entity, &Billboard)>().iter(app.world()).map(|(e, _)| e).collect();
        assert!(!motes.is_empty(), "a moving fragment leaves a trail mote");
        for e in motes {
            assert!(app.world().get::<crate::combat::Transient>(e).is_some(), "a restart must despawn trail motes");
        }
    }

    #[test]
    fn the_remaster_asteroid_plugin_runs_a_few_frames() {
        // System-parameter checks (B0001) happen when the schedule runs, not when a system is added.
        let profile: Value = serde_json::from_str(include_str!("../../../mods/remaster/data/render/look.json")).unwrap();
        let look = Look::parse(&profile);
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default(), bevy::transform::TransformPlugin))
            .init_asset::<Mesh>()
            .init_asset::<Image>()
            .init_asset::<StandardMaterial>()
            .init_asset::<SurfaceMaterial>()
            .add_message::<crate::combat::Hit>()
            .add_message::<crate::fx::EffectStarted>()
            .insert_resource(look.clone());
        plugin(&mut app, &look);
        app.world_mut().spawn((
            crate::combat::Asteroid::new_for_test(),
            crate::combat::BreakShard { slot: 0, at: Vec3::ZERO, extent: 8.0, parent: Entity::PLACEHOLDER },
            Transform::from_xyz(1.0, 2.0, 3.0),
        ));
        for _ in 0..3 {
            app.update();
        }
    }

    #[test]
    fn despawning_a_rock_mid_effect_does_not_panic() {
        let look = Look::parse(&serde_json::json!({
            "asteroids": {
                "fracture_glow": 1.4, "crack_glow": 0.7, "spark_count": 6, "scorch_dark": 0.5,
                "trail_alpha": 0.14, "glint_chance": 1.0, "glint_glow": 0.5, "fracture_roughness": 0.12
            }
        }));
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default(), bevy::transform::TransformPlugin))
            .init_asset::<Mesh>()
            .init_asset::<Image>()
            .init_asset::<StandardMaterial>()
            .init_asset::<SurfaceMaterial>()
            .add_message::<crate::combat::Hit>()
            .add_message::<crate::fx::EffectStarted>()
            .insert_resource(look.clone());
        plugin(&mut app, &look);
        let mat = app.world_mut().resource_mut::<Assets<StandardMaterial>>().add(StandardMaterial::default());
        let mesh = app.world_mut().resource_mut::<Assets<Mesh>>().add(super::super::asteroid_mesh::puff_quad());
        let rock = app.world_mut().spawn((crate::combat::Asteroid::new_for_test(), Transform::from_xyz(1.0, 2.0, 3.0))).id();
        app.world_mut().get_mut::<crate::combat::Asteroid>(rock).unwrap().hp = 8.0;
        let frag = app
            .world_mut()
            .spawn((crate::combat::Asteroid::new_for_test(), crate::combat::BreakShard { slot: 0, at: Vec3::ZERO, extent: 8.0, parent: rock }, Transform::from_xyz(2.0, 2.0, 3.0)))
            .id();
        let hot = FractureHot { strength: 1.0, color: Vec3::X, life: 0.05, age: 1.0, mat: mat.clone() };
        let scorch = Scorch { age: 1.0, life: 0.05, dark: 0.5, mat: mat.clone() };
        let spark = Billboard { drift: Some(Vec3::Y), age: 1.0, life: 0.05, start: 0.2, scale: BillboardScale::Grow(2.6), roll: 0.4, alpha: 0.4, mat: mat.clone() };
        let mote = Billboard { drift: None, age: 1.0, life: 0.05, start: 0.3, scale: BillboardScale::Trail, alpha: 0.14, roll: 0.2, mat: mat.clone() };
        let glint = Glint { phase: 0.5, mat: mat.clone(), color: Vec3::ONE, glow: 0.5, dir: Vec3::Y };
        let w = app.world_mut();
        w.spawn((Mesh3d(mesh.clone()), MeshMaterial3d(mat.clone()), Transform::default(), scorch, ChildOf(rock)));
        w.spawn((Mesh3d(mesh.clone()), MeshMaterial3d(mat.clone()), Transform::default(), spark, ChildOf(rock)));
        w.spawn((Mesh3d(mesh.clone()), MeshMaterial3d(mat.clone()), Transform::IDENTITY, hot, ChildOf(frag)));
        w.spawn((Mesh3d(mesh.clone()), MeshMaterial3d(mat.clone()), Transform::default(), mote, ChildOf(frag)));
        w.spawn((Mesh3d(mesh), MeshMaterial3d(mat), Transform::default(), glint, ChildOf(rock)));
        app.add_systems(
            Update,
            drop_rocks_for_test.before(damage_cracks).before(impact_marks).before(fade_billboards).before(cool_fractures).before(dust_trails).before(mineral_glints),
        );
        for _ in 0..4 {
            app.update();
        }
    }

    #[test]
    fn hash_dir_matches_the_old_salts() {
        for seed in [0, 11, 99] {
            for i in [0, 1, 4, 20] {
                let z = super::super::beams::hash(seed, i) * 2.0 - 1.0;
                let t = super::super::beams::hash(seed, i ^ 0x51) * std::f32::consts::TAU;
                let r = (1.0 - z * z).max(0.0).sqrt();
                let old = Vec3::new(r * bevy::math::ops::cos(t), r * bevy::math::ops::sin(t), z).normalize_or(Vec3::Y);
                assert_eq!(hash_dir(seed, i), old);
            }
        }
        let u = 0.4;
        assert_eq!(billboard_scale(2.0, BillboardScale::Grow(2.6), u), 2.0 * (1.0 + (2.6 - 1.0) * u));
        assert_eq!(billboard_scale(0.3, BillboardScale::Trail, u), 0.3 * (1.15 - 0.35 * u));
    }

    fn drop_rocks_for_test(mut commands: Commands, mut hits: MessageWriter<crate::combat::Hit>, rocks: Query<Entity, With<crate::combat::Asteroid>>) {
        for e in &rocks {
            hits.write(crate::combat::Hit { shooter: e, victim: e, side: None, gun: true });
            commands.entity(e).despawn();
        }
    }
}
