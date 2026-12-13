//! Not retail: asteroid look of the render profile (`asteroids` block). Ordinary rocks (`combat::Asteroid`) keep the
//! material they already wear — `surfaces` when that block is on, otherwise the classic standard material — and this block
//! only changes numbers that path already uses: a per-rock tint and brightness, a mesh-child scale, colour-texture tiling,
//! a stronger copy of the surfaces bump, and a little specular, emissive and extra rim. Nothing here writes the asteroid
//! entity's transform, a collider, hit points or a spawn. An absent block, or one whose every strength is neutral, changes
//! nothing. Armed asteroids are bases, not `Asteroid`, so they are not touched.
//!
//! A custom rock shader used to replace this material. It drew about a quarter darker and flatter than Classic, its grain
//! and seams did not read at the mission 1 camera, and a vertex bulge self-shadowed (the prepass polygon bias is 0 and the
//! sun's sample bias does not cover the slope). That shader is gone. `docs/research/asteroid-look.md`.

use bevy::math::Affine2;
use bevy::prelude::*;
use serde_json::Value;

use super::surfaces::{SurfaceMaterial, SurfaceUniform};
use super::{Look, num, rgb};

/// How far `shine` of 1 pulls perceptual roughness down. The stock specular term then catches the sun.
const SHINE_ROUGHNESS: f32 = 0.45;
/// How far `shine` of 1 pushes reflectance up.
const SHINE_REFLECTANCE: f32 = 0.3;
/// Emissive colour (linear) when the profile names none. Invisible while `glow` is 0.
const DEFAULT_GLOW: Vec3 = Vec3::new(0.7, 0.88, 1.0);
/// Extra rim colour (linear) when the profile names none. Mixed into the surfaces rim while `rim` is above 0.
const DEFAULT_RIM: Vec3 = Vec3::new(0.65, 0.78, 1.0);

/// The `asteroids` block. Neutral values leave the worn material's numbers alone.
#[derive(Clone, Debug, PartialEq)]
pub struct Asteroids {
    /// Multiplies the material colour. 1 = unchanged. Above 1 lifts the rock so crevice shading does not leave it darker
    /// than the classic white material.
    pub brightness: f32,
    /// How far each rock's channels may wander around that brightness. 0 = the same multiplier on every rock.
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
}

impl Asteroids {
    /// A block that would change a pixel or a mesh-child scale.
    pub fn active(&self) -> bool {
        self.brightness != 1.0 || self.tint > 0.0 || self.vary > 0.0 || self.tile != 1.0 || self.detail != 1.0 || self.shine > 0.0 || self.glow > 0.0 || self.rim > 0.0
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
    })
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

/// Per-channel multiplier. `tint` 0 is `brightness` on every channel, and each channel stays inside
/// `brightness * (1 ± tint)`.
pub(crate) fn color_scale(brightness: f32, tint: f32, seed: f32) -> Vec3 {
    let wobble = |salt: f32| 1.0 + tint * (fract(seed * salt) * 2.0 - 1.0);
    Vec3::new(wobble(17.13), wobble(47.77), wobble(91.31)) * brightness
}

/// Uniform scale of a mesh child. `vary` 0 is 1, and the result stays inside `1 ± vary`.
pub(crate) fn scale_factor(vary: f32, seed: f32) -> f32 {
    1.0 + vary * (fract(seed * 13.37) * 2.0 - 1.0)
}

/// The asteroid this mesh belongs to, and whether `entity` is that physics root (its transform is the collider's).
fn rock_of(entity: Entity, parents: &Query<&ChildOf>, rocks: &Query<(), With<crate::combat::Asteroid>>) -> Option<(Entity, bool)> {
    if rocks.contains(entity) {
        return Some((entity, true));
    }
    parents.iter_ancestors(entity).find(|p| rocks.contains(*p)).map(|root| (root, false))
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

pub fn plugin(app: &mut App, look: &Look) {
    if !look.asteroids.as_ref().is_some_and(Asteroids::active) {
        return;
    }
    if look.surfaces.is_some() {
        app.add_systems(Update, (style_surfaces, style_classic).chain().after(super::surfaces::surfaces));
    } else {
        app.add_systems(Update, style_classic);
    }
}

fn style_surfaces(
    mut commands: Commands,
    look: Res<Look>,
    mut meshes: Query<(Entity, &MeshMaterial3d<SurfaceMaterial>, &mut Transform), (Added<MeshMaterial3d<SurfaceMaterial>>, Without<RockLook>)>,
    parents: Query<&ChildOf>,
    rocks: Query<(), With<crate::combat::Asteroid>>,
    mut materials: ResMut<Assets<SurfaceMaterial>>,
) {
    let Some(rock) = look.asteroids.clone().filter(|a| a.active()) else { return };
    for (e, mat, mut tf) in &mut meshes {
        let Some((root, physics_root)) = rock_of(e, &parents, &rocks) else { continue };
        let Some(mut styled) = materials.get(&mat.0).cloned() else { continue };
        if !paintable(&styled.base) {
            continue;
        }
        let seed = seed_of(root);
        paint_base(&mut styled.base, &rock, seed);
        paint_extension(&mut styled.extension.u, &rock);
        let handle = materials.add(styled);
        commands.entity(e).insert((MeshMaterial3d(handle), RockLook));
        scale_child(&mut tf, rock.vary, seed, physics_root);
    }
}

fn style_classic(
    mut commands: Commands,
    look: Res<Look>,
    mut meshes: Query<
        (Entity, &MeshMaterial3d<StandardMaterial>, &mut Transform),
        (Added<MeshMaterial3d<StandardMaterial>>, Without<MeshMaterial3d<SurfaceMaterial>>, Without<RockLook>),
    >,
    parents: Query<&ChildOf>,
    rocks: Query<(), With<crate::combat::Asteroid>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let Some(rock) = look.asteroids.clone().filter(|a| a.active()) else { return };
    for (e, mat, mut tf) in &mut meshes {
        let Some((root, physics_root)) = rock_of(e, &parents, &rocks) else { continue };
        let Some(mut styled) = materials.get(&mat.0).cloned() else { continue };
        if !paintable(&styled) {
            continue;
        }
        let seed = seed_of(root);
        paint_base(&mut styled, &rock, seed);
        let handle = materials.add(styled);
        commands.entity(e).insert((MeshMaterial3d(handle), RockLook));
        scale_child(&mut tf, rock.vary, seed, physics_root);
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
        let dim = color_scale(1.35, 0.14, 0.0);
        assert!(dim.min_element() + 1e-4 >= 1.35 * (1.0 - 0.14), "tint only darkens a channel by its own amount");
        assert!((scale_factor(0.12, 0.0) - 0.88).abs() < 1e-5);
        assert_ne!(color_scale(1.2, 0.2, 0.15), color_scale(1.2, 0.2, 0.85), "two rocks do not share a tint");
    }

    #[test]
    fn the_remaster_stays_at_least_as_bright_as_a_white_classic_material() {
        let profile: Value = serde_json::from_str(include_str!("../../../mods/remaster/data/render/look.json")).unwrap();
        let a = parse(&profile["asteroids"]).unwrap();
        let show = parse(&profile["_asteroids_showcase"]).unwrap();
        assert!(a.active() && show.active());
        assert_eq!((a.brightness, a.tint, a.vary, a.tile, a.detail, a.shine, a.glow, a.rim), (1.35, 0.14, 0.12, 1.8, 1.55, 0.42, 0.035, 0.45));
        // The remaster rock rule's cavity is 0.23. Brightness covers that darkening, and the tint's darkest channel stays above white.
        assert!(a.brightness * (1.0 - 0.23) >= 1.0);
        assert!(a.brightness * (1.0 - a.tint) >= 1.0);
        assert!(show.brightness > a.brightness && show.tint > a.tint && show.tile > a.tile && show.detail > a.detail && show.rim > a.rim);
        assert!(show.brightness * (1.0 - show.tint) >= 1.0);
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
}
