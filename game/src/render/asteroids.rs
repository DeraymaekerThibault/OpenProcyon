//! Not retail: asteroid look of the render profile (`asteroids` block). Ordinary rocks (`combat::Asteroid`) are the retail
//! meshes, lit by the scene and tumbled by the simulation. This restyles those meshes only: object-space grain, a per-rock
//! tint and scale, a small outward bulge, and emissive seams with a cool rim. Nothing here writes a transform, a
//! collider, hit points or a spawn. An empty block, or one whose every strength is 0, leaves the mesh on its classic material
//! (or on `surfaces`, when that block is on). Armed asteroids are bases, not `Asteroid`, so they stay on `surfaces`.
//!
//! The vertex stages ship with the engine (`asteroid_vertex.wesl`, `asteroid_prepass.wesl`, `asteroid_shape.wesl`) because they
//! move the mesh. The mod ships `shaders/asteroid.wesl`, which shades it; without that file the block stays off.

use bevy::gltf::GltfMaterialName;
use bevy::mesh::MeshTag;
use bevy::pbr::{ExtendedMaterial, MaterialExtension};
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, ShaderType};
use bevy::shader::ShaderRef;
use serde_json::Value;
use std::collections::HashMap;

use super::surfaces::Surface;
use super::{Look, num, rgb};

/// The fragment shader's asset path; the mod ships it.
pub const SHADER: &str = "shaders/asteroid.wesl";
/// The engine's vertex stages (they move the mesh; the mod's shader only shades it).
const VERTEX_SHADER: &str = "embedded://openprocyon/render/asteroid_vertex.wesl";
const PREPASS_SHADER: &str = "embedded://openprocyon/render/asteroid_prepass.wesl";

/// Cells of detail noise per world unit when the profile names none.
const DEFAULT_GRAIN: f32 = 0.2;
/// Vein colour (linear) when the profile names none. Invisible while `veins` is 0.
const DEFAULT_VEIN: Vec3 = Vec3::new(0.62, 0.84, 1.0);
/// Extra rim colour (linear) when the profile names none. Invisible while `rim` is 0.
const DEFAULT_RIM: Vec3 = Vec3::new(0.5, 0.7, 1.0);

/// The `asteroids` block. Every strength defaults to 0, which does not restyle a mesh.
#[derive(Clone, Debug, PartialEq)]
pub struct Asteroids {
    /// Strength of the object-space grain on colour, normal and roughness. 0 = the colour texture alone.
    pub detail: f32,
    /// Cells of that grain per world unit.
    pub grain: f32,
    /// How far each rock's colour is pulled toward its own warm or cool tint. 0 = the texture's colour.
    pub tint: f32,
    /// Half-range of each rock's uniform scale, as a share of its authored size (0.06 = ±6%). 0 = authored size.
    pub vary: f32,
    /// How far a vertex may bulge outward from the mesh origin, in world units. 0 = the authored silhouette.
    pub displace: f32,
    /// Brightness of the emissive seams and glints. 0 = none.
    pub veins: f32,
    /// Vein colour (linear).
    pub vein_color: Vec3,
    /// Extra light along the silhouette, on top of whatever `surfaces` already adds. 0 = none from this block.
    pub rim: f32,
    /// That rim's colour (linear).
    pub rim_color: Vec3,
}

impl Asteroids {
    /// A block that would change a pixel or a vertex. All-zero strengths stay on the classic (or `surfaces`) material.
    pub fn active(&self) -> bool {
        self.detail > 0.0 || self.tint > 0.0 || self.vary > 0.0 || self.displace > 0.0 || self.veins > 0.0 || self.rim > 0.0
    }

    /// The shader's numbers for a material, plus the surface rule to copy onto the StandardMaterial (none: keep the retail
    /// roughness). `surfaces` supplies the relief the rock would have worn, so a profile that already styles rocks does not
    /// lose that when this block takes the mesh.
    pub fn uniform(&self, surfaces: Option<&super::surfaces::Surfaces>, material: &str) -> (AsteroidUniform, Option<Surface>) {
        let found = surfaces.and_then(|s| s.of(material));
        let (bump, cavity, gloss) = found.map(|s| (s.bump, s.cavity, s.gloss)).unwrap_or((0.0, 0.0, 0.0));
        let rim = surfaces.map(|s| s.rim).unwrap_or(Vec4::ZERO);
        (
            AsteroidUniform {
                params: Vec4::new(self.detail, self.grain, self.tint, self.veins),
                veins: self.vein_color.extend(self.rim),
                shape: self.rim_color.extend(self.displace),
                surface: Vec4::new(self.vary, bump, cavity, gloss),
                rim,
            },
            found,
        )
    }
}

pub fn parse(v: &Value) -> Option<Asteroids> {
    v.is_object().then(|| Asteroids {
        detail: num(&v["detail"], 0.0).clamp(0.0, 2.0),
        grain: num(&v["grain"], DEFAULT_GRAIN).clamp(0.02, 4.0),
        tint: num(&v["tint"], 0.0).clamp(0.0, 1.0),
        vary: num(&v["vary"], 0.0).clamp(0.0, 0.2),
        displace: num(&v["displace"], 0.0).clamp(0.0, 1.5),
        veins: num(&v["veins"], 0.0).clamp(0.0, 4.0),
        vein_color: rgb(&v["vein_color"]).unwrap_or(DEFAULT_VEIN).max(Vec3::ZERO),
        rim: num(&v["rim"], 0.0).clamp(0.0, 2.0),
        rim_color: rgb(&v["rim_color"]).unwrap_or(DEFAULT_RIM).max(Vec3::ZERO),
    })
}

/// True when `entity` is an ordinary asteroid mesh and the block would actually change it. `surfaces` and `materials` leave
/// those meshes alone: their cloak swap watches `Restyled` and would put the other material back.
pub(super) fn claimed(look: &Look, entity: Entity, parents: &Query<&ChildOf>, rocks: &Query<(), With<crate::combat::Asteroid>>) -> bool {
    look.asteroids.as_ref().is_some_and(Asteroids::active) && (rocks.contains(entity) || parents.iter_ancestors(entity).any(|p| rocks.contains(p)))
}

/// What `shaders/asteroid.wesl` and the vertex stage read at `@binding(100)`. Field order is the uniform's layout.
#[derive(Clone, Copy, Default, Debug, PartialEq, ShaderType)]
pub struct AsteroidUniform {
    /// x: detail, y: grain, z: tint, w: vein brightness
    pub params: Vec4,
    /// rgb: vein colour, a: extra rim strength
    pub veins: Vec4,
    /// rgb: extra rim colour, a: displace (world units)
    pub shape: Vec4,
    /// x: scale variance, y: surface bump, z: cavity, w: gloss
    pub surface: Vec4,
    /// rgb: the surfaces block's rim colour, a: its strength
    pub rim: Vec4,
}

/// The extension. The frame data is at `@binding(99)` for the vein shimmer; the uniform is fixed when the material is made.
#[derive(Asset, AsBindGroup, TypePath, Clone, Default)]
pub struct AsteroidDetail {
    #[uniform(100)]
    pub u: AsteroidUniform,
    /// The frame data (`frame.rs`) at `@binding(99)`.
    #[storage(99, read_only)]
    pub frame: super::frame::FrameBinding,
}

impl MaterialExtension for AsteroidDetail {
    fn fragment_shader() -> ShaderRef {
        SHADER.into()
    }
    fn vertex_shader() -> ShaderRef {
        VERTEX_SHADER.into()
    }
    fn prepass_vertex_shader() -> ShaderRef {
        PREPASS_SHADER.into()
    }
}

pub type AsteroidMaterial = ExtendedMaterial<StandardMaterial, AsteroidDetail>;

pub fn plugin(app: &mut App, look: &Look) {
    if look.asteroids.is_some() {
        bevy::shader::load_shader_library!(app, "asteroid_noise.wesl");
        bevy::shader::load_shader_library!(app, "asteroid_shape.wesl");
        bevy::asset::embedded_asset!(app, "asteroid_vertex.wesl");
        bevy::asset::embedded_asset!(app, "asteroid_prepass.wesl");
        app.add_plugins(MaterialPlugin::<AsteroidMaterial>::default()).add_systems(Update, asteroids);
    }
}

/// The bulge and its shading normal (`shape_vertex` in `asteroid_shape.wesl` repeats this; keep them alike).
///
/// The offset is along the outward radial, so the shadow pass (often without vertex normals) matches the colour pass.
/// Even then a bulge of a few tenths of a unit is steeper than the sun's shadow bias (0.02, plus 1.8 texels along the
/// shading normal) and the prepass polygon bias of 0, so faces self-shadow. The remaster leaves `displace` at 0.
/// The shading normal stays a unit vector in the authored normal's hemisphere.
#[cfg(test)]
pub(crate) fn displace(position: Vec3, normal: Vec3, amp: f32, grain: f32, vary: f32, seed: f32) -> (Vec3, Vec3) {
    let scale = 1.0 + vary * (seed * 2.0 - 1.0);
    let p = position * scale;
    let radial = unit(p, Vec3::Y);
    let base = unit(normal, radial);
    if amp <= 0.0 {
        return (p, base);
    }
    let grain = grain.max(0.02);
    let h = noise3(field(p, grain, seed));
    let moved = p + radial * ((h * 2.0 - 1.0) * amp);
    let e = 0.75;
    let g = Vec3::new(noise3(field(p + Vec3::X * e, grain, seed)) - h, noise3(field(p + Vec3::Y * e, grain, seed)) - h, noise3(field(p + Vec3::Z * e, grain, seed)) - h) / e;
    let mut tilt = (g - base * g.dot(base)) * (amp * 2.0);
    let tilt_len = tilt.length();
    if tilt_len > 1.0 {
        tilt *= 1.0 / tilt_len;
    }
    let mut n = unit(base - tilt, base);
    if n.dot(base) < 0.5 {
        n = base;
    }
    (moved, n)
}

/// Local point of `world` under the columns of a transform. Parallel columns (a zero determinant) give a finite result.
#[cfg(test)]
pub(crate) fn local_from_world(c0: Vec3, c1: Vec3, c2: Vec3, translation: Vec3, world: Vec3) -> Vec3 {
    let det = c0.dot(c1.cross(c2));
    let inv_det = if det.abs() > 1e-6 { det.signum() / det.abs().max(1e-6) } else { 0.0 };
    let adj = Mat3::from_cols(c1.cross(c2), c2.cross(c0), c0.cross(c1)).transpose();
    adj * inv_det * (world - translation)
}

#[cfg(test)]
fn unit(n: Vec3, fallback: Vec3) -> Vec3 {
    let len = n.length();
    if len < 1e-5 { fallback } else { n / len }
}

#[cfg(test)]
fn fract(x: f32) -> f32 {
    x - x.floor()
}

#[cfg(test)]
fn hash31(p: Vec3) -> f32 {
    fract(bevy::math::ops::sin(p.dot(Vec3::new(127.1, 311.7, 74.7))) * 43_758.547)
}

#[cfg(test)]
fn noise3(p: Vec3) -> f32 {
    let i = p.floor();
    let f = p - i;
    let u = f * f * (Vec3::splat(3.0) - 2.0 * f);
    let h = |o: Vec3| hash31(i + o);
    let (n000, n100, n010, n110) = (h(Vec3::ZERO), h(Vec3::X), h(Vec3::Y), h(Vec3::X + Vec3::Y));
    let (n001, n101, n011, n111) = (h(Vec3::Z), h(Vec3::X + Vec3::Z), h(Vec3::Y + Vec3::Z), h(Vec3::ONE));
    let mix = |a: f32, b: f32, t: f32| a + (b - a) * t;
    let x00 = mix(n000, n100, u.x);
    let x10 = mix(n010, n110, u.x);
    let x01 = mix(n001, n101, u.x);
    let x11 = mix(n011, n111, u.x);
    mix(mix(x00, x10, u.y), mix(x01, x11, u.y), u.z)
}

#[cfg(test)]
fn field(position: Vec3, grain: f32, seed: f32) -> Vec3 {
    position * grain + Vec3::new(seed * 19.0, seed * 7.0, seed * 3.0)
}

/// 1..9999, mixed from the entity so two rocks of one mesh do not share a phase. `f32(tag) * 0.0001` is the shader's seed.
fn tag_of(entity: Entity) -> u32 {
    (entity.index().index().wrapping_mul(0x9E37_79B1) % 9999) + 1
}

/// Textured, lit, opaque meshes of an ordinary asteroid get one shared material per retail material. The per-rock phase is
/// the mesh's `MeshTag`, so the material is never written again.
pub(super) fn asteroids(
    mut commands: Commands,
    look: Res<Look>,
    new: Query<(Entity, &GltfMaterialName, &MeshMaterial3d<StandardMaterial>), Added<MeshMaterial3d<StandardMaterial>>>,
    parents: Query<&ChildOf>,
    rocks: Query<(), With<crate::combat::Asteroid>>,
    standard: Res<Assets<StandardMaterial>>,
    mut styled_mats: ResMut<Assets<AsteroidMaterial>>,
    mut made: Local<HashMap<AssetId<StandardMaterial>, Handle<AsteroidMaterial>>>,
) {
    let Some(rock) = look.asteroids.clone().filter(|a| a.active()) else { return };
    for (e, name, mat) in &new {
        if !claimed(&look, e, &parents, &rocks) {
            continue;
        }
        let Some(base) = standard.get(&mat.0) else { continue };
        if base.unlit || base.base_color_texture.is_none() || !matches!(base.alpha_mode, AlphaMode::Opaque | AlphaMode::Mask(_)) {
            continue;
        }
        let (u, surface) = rock.uniform(look.surfaces.as_ref(), &name.0);
        let styled = made
            .entry(mat.0.id())
            .or_insert_with(|| {
                let base = match surface {
                    Some(s) => StandardMaterial { perceptual_roughness: s.roughness, metallic: s.metallic, reflectance: s.reflectance, ..base.clone() },
                    None => base.clone(),
                };
                styled_mats.add(AsteroidMaterial { base, extension: AsteroidDetail { u, frame: default() } })
            })
            .clone();
        super::kit::swap::<StandardMaterial, _>(&mut commands, e, styled).try_insert(MeshTag::new(tag_of(e)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn textured(w: &mut World) -> Handle<StandardMaterial> {
        let image = w.resource_mut::<Assets<Image>>().add(Image::default());
        w.resource_mut::<Assets<StandardMaterial>>().add(StandardMaterial { base_color_texture: Some(image), ..default() })
    }

    fn app(look: Value) -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Mesh>()
            .init_asset::<Image>()
            .init_asset::<StandardMaterial>()
            .init_asset::<AsteroidMaterial>()
            .init_asset::<super::super::surfaces::SurfaceMaterial>()
            .insert_resource(Look::parse(&look))
            .add_systems(Update, (asteroids, super::super::surfaces::surfaces));
        app
    }

    fn mesh(w: &mut World, mat: &Handle<StandardMaterial>, name: &str, rock: bool) -> Entity {
        let mesh = w.resource_mut::<Assets<Mesh>>().add(Mesh::from(Cuboid::default()));
        let e = w.spawn((Mesh3d(mesh), MeshMaterial3d(mat.clone()), GltfMaterialName(name.into()), Transform::default())).id();
        if rock {
            w.spawn((crate::combat::Asteroid::new_for_test(), Transform::default())).add_child(e);
        }
        e
    }

    #[test]
    fn an_absent_or_all_zero_block_is_neutral() {
        assert!(parse(&Value::Null).is_none());
        let z = parse(&serde_json::json!({})).unwrap();
        assert!(!z.active());
        assert_eq!((z.detail, z.tint, z.vary, z.displace, z.veins, z.rim), (0.0, 0.0, 0.0, 0.0, 0.0, 0.0));
        assert_eq!(z.grain, DEFAULT_GRAIN);
        assert_eq!((z.vein_color, z.rim_color), (DEFAULT_VEIN, DEFAULT_RIM));
        assert!(Look::parse(&serde_json::json!({})).asteroids.is_none());
    }

    #[test]
    fn each_key_parses_and_is_clamped() {
        let a = parse(&serde_json::json!({
            "detail": 9.0, "grain": 0.0, "tint": 0.4, "vary": 3.0, "displace": -1.0,
            "veins": 1.5, "vein_color": [0.2, 0.3, 1.0], "rim": 0.6, "rim_color": [0.1, 0.2, 0.3],
        }))
        .unwrap();
        assert_eq!((a.detail, a.grain, a.tint, a.vary, a.displace), (2.0, 0.02, 0.4, 0.2, 0.0), "detail, grain and vary clamp; a negative bulge is off");
        assert_eq!((a.veins, a.rim), (1.5, 0.6));
        assert_eq!(a.vein_color, Vec3::new(0.2, 0.3, 1.0));
        assert_eq!(a.rim_color, Vec3::new(0.1, 0.2, 0.3));
        assert!(a.active());
        let (u, _) = a.uniform(None, "rock.tga");
        assert_eq!(u.params, Vec4::new(2.0, 0.02, 0.4, 1.5));
        assert_eq!(u.veins, Vec4::new(0.2, 0.3, 1.0, 0.6));
        assert_eq!(u.shape, Vec4::new(0.1, 0.2, 0.3, 0.0));
        assert_eq!(u.surface.x, 0.2);
        assert_eq!(u.rim, Vec4::ZERO, "no surfaces block: no relief and no surface rim");
    }

    #[test]
    fn each_strength_restyles_a_rock_and_copies_the_surface_rule() {
        let mut app = app(serde_json::json!({
            "asteroids": {"detail": 0.5, "grain": 0.3, "tint": 0.2, "vary": 0.05, "displace": 0.4, "veins": 1.2, "vein_color": [0.2, 0.4, 1.0], "rim": 0.3, "rim_color": [0.1, 0.2, 0.4]},
            "surfaces": {"default": {"roughness": 0.9, "metallic": 0.0, "bump": 0.77, "cavity": 0.23, "gloss": 0.1}, "rim": [0.6, 0.7, 1.0], "rim_strength": 0.22},
        }));
        let mat = textured(app.world_mut());
        let (a, b, island) = {
            let w = app.world_mut();
            (mesh(w, &mat, "AsteroidRock.tga", true), mesh(w, &mat, "AsteroidRock.tga", true), mesh(w, &mat, "asteroid cliff.tga", false))
        };
        app.update();
        let w = app.world();
        let styled = |e: Entity| w.get::<MeshMaterial3d<AsteroidMaterial>>(e).map(|m| m.0.clone());
        let ha = styled(a).expect("a rock is restyled");
        let hb = styled(b).expect("the second rock is restyled");
        assert_eq!(ha.id(), hb.id(), "one material for one retail texture, so the field still batches");
        assert!(styled(island).is_none(), "a material named like a rock, on something that is not a rock, stays put");
        assert!(w.get::<MeshMaterial3d<super::super::surfaces::SurfaceMaterial>>(island).is_some(), "that mesh still takes the surfaces block");
        assert!(w.get::<MeshMaterial3d<super::super::surfaces::SurfaceMaterial>>(a).is_none(), "surfaces does not also claim the rock");
        let (ta, tb) = (w.get::<MeshTag>(a).unwrap().value, w.get::<MeshTag>(b).unwrap().value);
        assert_ne!(ta, tb, "each rock its own phase");
        assert!((1..10000).contains(&ta) && (1..10000).contains(&tb));
        let asset = w.resource::<Assets<AsteroidMaterial>>().get(&ha).unwrap();
        let look = w.resource::<Look>();
        let (u, surface) = look.asteroids.as_ref().unwrap().uniform(look.surfaces.as_ref(), "AsteroidRock.tga");
        assert_eq!(asset.extension.u, u);
        assert_eq!(asset.base.perceptual_roughness, surface.unwrap().roughness);
        assert_eq!(u.params, Vec4::new(0.5, 0.3, 0.2, 1.2));
        assert_eq!(u.shape.w, 0.4, "displace");
        assert_eq!(u.surface, Vec4::new(0.05, 0.77, 0.23, 0.1), "vary, then the surface rule's relief");
        assert_eq!(u.rim, Vec4::new(0.6, 0.7, 1.0, 0.22));
        assert_eq!(u.veins, Vec4::new(0.2, 0.4, 1.0, 0.3));
    }

    #[test]
    fn a_zero_block_leaves_the_rock_on_the_surface_material() {
        let mut app = app(serde_json::json!({
            "asteroids": {},
            "surfaces": {"default": {"roughness": 0.95}},
        }));
        let mat = textured(app.world_mut());
        let rock = mesh(app.world_mut(), &mat, "rock.tga", true);
        app.update();
        let w = app.world();
        assert!(w.get::<MeshMaterial3d<AsteroidMaterial>>(rock).is_none(), "all-zero strengths do not restyle");
        assert!(w.get::<MeshMaterial3d<super::super::surfaces::SurfaceMaterial>>(rock).is_some());
    }

    #[test]
    fn one_key_is_enough_to_take_effect_and_the_others_stay_zero() {
        let mut app = app(serde_json::json!({"asteroids": {"tint": 0.25}}));
        let mat = textured(app.world_mut());
        let rock = mesh(app.world_mut(), &mat, "rock.tga", true);
        app.update();
        let w = app.world();
        let h = w.get::<MeshMaterial3d<AsteroidMaterial>>(rock).expect("tint alone restyles").0.clone();
        let u = w.resource::<Assets<AsteroidMaterial>>().get(&h).unwrap().extension.u;
        assert_eq!(u.params, Vec4::new(0.0, DEFAULT_GRAIN, 0.25, 0.0));
        assert_eq!((u.shape.w, u.surface.x, u.veins.w, u.surface.yzw()), (0.0, 0.0, 0.0, Vec3::ZERO));
    }

    #[test]
    fn displacement_normals_stay_unit_finite_and_outward() {
        fn rnd(state: &mut u32) -> f32 {
            *state = state.wrapping_mul(1664525).wrapping_add(1013904223);
            (*state >> 8) as f32 / 16_777_216.0
        }
        fn vec(state: &mut u32) -> Vec3 {
            Vec3::new(rnd(state), rnd(state), rnd(state)) * 20.0 - Vec3::splat(10.0)
        }
        let check = |position: Vec3, normal: Vec3, amp: f32, grain: f32, seed: f32| {
            let (moved, n) = super::displace(position, normal, amp, grain, 0.0, seed);
            assert!(moved.is_finite() && n.is_finite(), "finite: pos {position:?} n {normal:?} amp {amp} -> {moved:?} {n:?}");
            assert!((n.length() - 1.0).abs() < 1e-4, "unit normal {n:?} from {normal:?}");
            let base = super::unit(normal, super::unit(position, Vec3::Y));
            assert!(n.dot(base) > 0.49, "same hemisphere: dot {} for {normal:?} at {position:?}", n.dot(base));
        };
        check(Vec3::ZERO, Vec3::ZERO, 0.4, 0.18, 0.3);
        check(Vec3::splat(1e-8), Vec3::ZERO, 1.5, 4.0, 0.0);
        check(Vec3::new(4.0, -2.0, 0.5), Vec3::ZERO, 0.4, 0.18, 0.7);
        check(Vec3::X, -Vec3::X, 0.4, 0.18, 0.2);
        check(Vec3::Y, Vec3::Y, 0.0, 0.18, 0.5);
        let mut state = 1u32;
        for _ in 0..200 {
            let position = vec(&mut state);
            let normal = vec(&mut state);
            let amp = rnd(&mut state) * 1.5;
            let grain = 0.02 + rnd(&mut state) * 3.98;
            let seed = rnd(&mut state);
            check(position, normal, amp, grain, seed);
        }
        let (still, _) = super::displace(Vec3::new(1.0, 2.0, 3.0), Vec3::X, 0.0, 0.18, 0.0, 0.4);
        assert_eq!(still, Vec3::new(1.0, 2.0, 3.0), "no bulge when displace is 0");
    }

    #[test]
    fn a_degenerate_transform_stays_finite() {
        let flat = super::local_from_world(Vec3::X, Vec3::X, Vec3::ZERO, Vec3::ZERO, Vec3::new(3.0, 4.0, 5.0));
        assert!(flat.is_finite() && flat == Vec3::ZERO, "parallel axes: {flat:?}");
        let world = Vec3::new(1.5, -2.0, 0.25);
        let back = super::local_from_world(Vec3::X, Vec3::Y, Vec3::Z, Vec3::ZERO, world);
        assert!(back.abs_diff_eq(world, 1e-5), "identity axes: {back:?}");
    }
}
