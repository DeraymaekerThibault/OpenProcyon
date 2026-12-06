//! Not retail: surface detail of the render profile (part of render/mod.rs's look). The retail models carry only colour
//! textures; each textured glTF material (hulls, decks, metal fittings, islands, ...) gets the retail StandardMaterial
//! extended by the mod's `shaders/surface.wesl`, which derives relief from the colour texture as it draws. A surface map
//! baked from that texture on the player's machine (`tools/bake_surfaces.py`, `map_file`) replaces the derivation when an
//! enabled mod has one; no mod ships maps made from game art. The profile's rules, matched against the glTF
//! material name (the retail texture name), set how rough or metallic each surface is and how strong the shader's
//! relief, crevice shading and gloss are (`SurfaceUniform`). Sails are left to `sails`.
//!
//! A cloaking ship's hull is faded by cloak.rs, which works on StandardMaterials: while it is see-through its meshes go
//! back to their retail material and come back after (`Restyled`); the same holds for sails.

use bevy::gltf::GltfMaterialName;
use bevy::image::{ImageAddressMode, ImageLoaderSettings, ImageSampler, ImageSamplerDescriptor};
use bevy::pbr::{ExtendedMaterial, MaterialExtension};
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, ShaderType};
use bevy::shader::ShaderRef;
use serde_json::Value;
use std::collections::HashMap;

use super::kit::{Names, first};
use super::{Look, num};

/// The shader's asset path; the mod ships it.
pub const SHADER: &str = "shaders/surface.wesl";

#[derive(Clone, Debug, PartialEq)]
pub struct Surfaces {
    /// First rule with a name fragment in the material's name wins; `default` for the rest.
    pub rules: Vec<(Names, Surface)>,
    pub default: Surface,
    /// Materials left retail.
    pub skip: Names,
    /// Light along the silhouettes (rgb, linear) and its strength: lifts ships off the dark sky.
    pub rim: Vec4,
}

/// One kind of surface: StandardMaterial roughness, metallic and reflectance, and the shader's numbers.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Surface {
    pub roughness: f32,
    pub metallic: f32,
    pub reflectance: f32,
    /// Relief strength.
    pub bump: f32,
    /// How much darker the crevices are.
    pub cavity: f32,
    /// How much smoother the brighter parts of the texture are than the darker.
    pub gloss: f32,
}

fn surface(v: &Value, d: Surface) -> Surface {
    Surface {
        roughness: num(&v["roughness"], d.roughness).clamp(ROUGHNESS_MIN, 1.0),
        metallic: num(&v["metallic"], d.metallic).clamp(0.0, 1.0),
        reflectance: num(&v["reflectance"], d.reflectance),
        bump: num(&v["bump"], d.bump),
        cavity: num(&v["cavity"], d.cavity),
        gloss: num(&v["gloss"], d.gloss),
    }
}

/// PROVISIONAL: the surface a profile gets for a material no rule names (and the base its rules start from).
const DEFAULT_SURFACE: Surface = Surface { roughness: 0.8, metallic: 0.0, reflectance: 0.4, bump: 1.0, cavity: 0.3, gloss: 0.2 };
/// PROVISIONAL: the rim light's colour (linear rgb), a pale blue, when the profile names none.
const DEFAULT_RIM: Vec3 = Vec3::new(0.6, 0.7, 1.0);
/// The smoothest roughness a profile may ask for: a profile's `roughness`: a perfect mirror is not wanted on a hull.
const ROUGHNESS_MIN: f32 = 0.02;

pub fn parse(v: &Value) -> Option<Surfaces> {
    v.is_object().then(|| {
        let default = surface(&v["default"], DEFAULT_SURFACE);
        Surfaces {
            rules: v["rules"].as_array().into_iter().flatten().map(|r| (Names::parse(&r["match"]), surface(r, default))).filter(|(m, _)| !m.is_empty()).collect(),
            default,
            skip: Names::parse(&v["skip"]),
            rim: super::rgb(&v["rim"]).unwrap_or(DEFAULT_RIM).extend(num(&v["rim_strength"], 0.0)),
        }
    })
}

impl Surfaces {
    /// The surface for a glTF material name; none for a skipped one.
    pub fn of(&self, name: &str) -> Option<Surface> {
        if self.skip.matches(name) {
            return None;
        }
        Some(first(&self.rules, name, |(m, _)| m).map_or(self.default, |i| self.rules[i].1))
    }
}

/// The shader's numbers for one surface, besides the StandardMaterial's.
#[derive(Clone, Copy, Default, Debug, ShaderType)]
pub struct SurfaceUniform {
    /// x: relief, y: crevice shading, z: gloss, w: 1 when `map` is a baked surface map
    pub params: Vec4,
    /// rgb: rim light colour, a: its strength
    pub rim: Vec4,
}

/// Bindless like the StandardMaterial it extends (index table at `@binding(100)`, the uniforms as one array at `@binding(101)`),
/// so every surface shares one bind group and Bevy draws them as one batch set per pass. With a bind group per material each
/// of the hundreds of materials is a batch set of its own in the main pass, the prepass and every shadow cascade, and Bevy
/// prepares each batch set on the GPU separately: 12 ms a frame on a busy port. Where bindless is not supported the uniform,
/// map and sampler are plain bindings 50, 51 and 52. No frame data here: a storage buffer would end the batching.
#[derive(Asset, AsBindGroup, TypePath, Clone, Default)]
#[data(50, SurfaceUniform, binding_array(101))]
#[bindless(index_table(range(50..53), binding(100)))]
pub struct SurfaceDetail {
    pub u: SurfaceUniform,
    /// The baked surface map (linear RGBA: u and v slope, crevice, height; see `tools/bake_surfaces.py`).
    #[texture(51)]
    #[sampler(52)]
    pub map: Option<Handle<Image>>,
}

impl From<&SurfaceDetail> for SurfaceUniform {
    fn from(d: &SurfaceDetail) -> Self {
        d.u
    }
}

/// The baked surface map for a glTF material name (`textures/surface/<name without .tga, lowercase>.png`), when an enabled
/// mod has one.
pub fn map_file(root: &std::path::Path, material: &str) -> Option<String> {
    let name = material.to_lowercase();
    let rel = format!("textures/surface/{}.png", name.strip_suffix(".tga").unwrap_or(&name));
    root.join(&rel).is_file().then_some(rel)
}

impl MaterialExtension for SurfaceDetail {
    fn fragment_shader() -> ShaderRef {
        SHADER.into()
    }
}

pub type SurfaceMaterial = ExtendedMaterial<StandardMaterial, SurfaceDetail>;

pub fn plugin(app: &mut App, look: &Look) {
    if look.surfaces.is_some() {
        app.add_plugins(MaterialPlugin::<SurfaceMaterial>::default()).add_systems(Update, (surfaces, present_restyled::<SurfaceMaterial>, cloaked::<SurfaceMaterial>).chain());
        app.add_systems(Update, crate::loading::extended::<SurfaceDetail>.run_if(resource_exists::<crate::loading::Loading>));
    }
}

/// A mesh the profile gave a material of its own: its retail material and its own, and the ship it belongs to.
#[derive(Component)]
pub(crate) struct Restyled<M: Material> {
    pub original: Handle<StandardMaterial>,
    pub styled: Handle<M>,
    pub ship: Option<Entity>,
}

/// Textured, lit, not see-through retail materials get a surface material, one per retail material (instances share it).
pub(super) fn surfaces(
    mut commands: Commands,
    look: Res<Look>,
    assets: Res<AssetServer>,
    new: Query<(Entity, &GltfMaterialName, &MeshMaterial3d<StandardMaterial>), (Added<MeshMaterial3d<StandardMaterial>>, Without<Restyled<SurfaceMaterial>>)>,
    parents: Query<&ChildOf>,
    ships: Query<(), With<crate::Ship>>,
    standard: Res<Assets<StandardMaterial>>,
    mut surface_mats: ResMut<Assets<SurfaceMaterial>>,
    mut made: Local<HashMap<AssetId<StandardMaterial>, Handle<SurfaceMaterial>>>,
) {
    let Some(s) = &look.surfaces else { return };
    for (e, name, mat) in &new {
        if look.sails.as_ref().is_some_and(|sails| sails.matches(name)) {
            continue;
        }
        let Some(surface) = s.of(&name.0) else { continue };
        let Some(base) = standard.get(&mat.0) else { continue };
        if base.unlit || base.base_color_texture.is_none() || !matches!(base.alpha_mode, AlphaMode::Opaque | AlphaMode::Mask(_)) {
            continue;
        }
        let styled = made
            .entry(mat.0.id())
            .or_insert_with(|| {
                let base = StandardMaterial { perceptual_roughness: surface.roughness, metallic: surface.metallic, reflectance: surface.reflectance, ..base.clone() };
                let map = map_file(crate::assets_dir(), &name.0).map(|f| {
                    assets
                        .load_builder()
                        .with_settings(|s: &mut ImageLoaderSettings| {
                            s.is_srgb = false;
                            s.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
                                address_mode_u: ImageAddressMode::Repeat,
                                address_mode_v: ImageAddressMode::Repeat,
                                ..ImageSamplerDescriptor::linear()
                            });
                        })
                        .load(f)
                });
                if map.is_some() {
                    info_once!("surfaces: drawing with baked surface maps");
                }
                let params = Vec4::new(surface.bump, surface.cavity, surface.gloss, if map.is_some() { 1.0 } else { 0.0 });
                surface_mats.add(SurfaceMaterial { base, extension: SurfaceDetail { u: SurfaceUniform { params, rim: s.rim }, map } })
            })
            .clone();
        let ship = parents.iter_ancestors(e).find(|a| ships.contains(*a));
        super::kit::swap::<StandardMaterial, _>(&mut commands, e, styled.clone()).try_insert(Restyled { original: mat.0.clone(), styled, ship });
    }
}

/// Wears the retail material while the compare key shows classic, and the profile's material again when it shows Remaster.
pub(crate) fn present_restyled<M: Material>(
    showing: Option<Res<super::kit::Showing>>,
    mut commands: Commands,
    meshes: Query<(Entity, &Restyled<M>, Has<MeshMaterial3d<M>>)>,
    mut was: Local<Option<bool>>,
) {
    let Some(showing) = showing else { return };
    if *was == Some(showing.classic) {
        return;
    }
    let first = was.is_none();
    *was = Some(showing.classic);
    if first {
        return;
    }
    for (e, r, styled) in &meshes {
        if showing.classic && styled {
            super::kit::swap::<M, _>(&mut commands, e, r.original.clone());
        } else if !showing.classic && !styled {
            super::kit::swap::<StandardMaterial, _>(&mut commands, e, r.styled.clone());
        }
    }
}

/// While the local player sees a ship's hull faded by a cloak, its restyled meshes wear their retail material (which
/// cloak.rs fades), and their own again once it is solid.
pub(super) fn cloaked<M: Material>(
    mut commands: Commands,
    showing: Option<Res<super::kit::Showing>>,
    cloaks: Query<&crate::cloak::Cloak>,
    meshes: Query<(Entity, &Restyled<M>, Has<MeshMaterial3d<M>>)>,
    table: crate::alliance::Viewer,
) {
    // Classic compare wears the retail material; this must not put the profile's back on.
    if showing.is_some_and(|s| s.classic) {
        return;
    }
    for (e, r, styled) in &meshes {
        let faded = r.ship.and_then(|s| cloaks.get(s).ok()).is_some_and(|c| c.alpha_for(table.side(), &table) < 1.0);
        if faded && styled {
            super::kit::swap::<M, _>(&mut commands, e, r.original.clone());
        } else if !faded && !styled {
            super::kit::swap::<StandardMaterial, _>(&mut commands, e, r.styled.clone());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn surfaces_take_the_first_matching_rule_by_material_name() {
        let s = parse(&serde_json::json!({
            "default": {"roughness": 0.9},
            "rules": [{"match": ["metal", "gold"], "metallic": 0.8, "roughness": 0.35}, {"match": ["wood"], "bump": 2}],
            "skip": ["water"],
        }))
        .unwrap();
        let gold = s.of("Gold Rail.tga").unwrap();
        assert_eq!((gold.metallic, gold.roughness, gold.bump), (0.8, 0.35, 1.0), "unset keys come from the default");
        assert_eq!(s.of("plain_dark_wood.tga").map(|w| (w.bump, w.roughness)), Some((2.0, 0.9)));
        assert_eq!(s.of("piratehull1.tga"), Some(s.default));
        assert!(s.of("Water.tga").is_none());
        assert!(parse(&Value::Null).is_none());
    }

    #[test]
    fn baked_maps_are_found_by_lowercase_material_name() {
        let root = std::env::temp_dir().join(format!("openprocyon-surface-map-{}", std::process::id()));
        std::fs::create_dir_all(root.join("textures/surface")).unwrap();
        std::fs::write(root.join("textures/surface/rock fissure.png"), b"").unwrap();
        assert_eq!(map_file(&root, "Rock Fissure.tga").as_deref(), Some("textures/surface/rock fissure.png"));
        assert_eq!(map_file(&root, "MOCM1.tga"), None, "no map: the shader derives the relief");
        std::fs::remove_dir_all(&root).unwrap();
    }
}
