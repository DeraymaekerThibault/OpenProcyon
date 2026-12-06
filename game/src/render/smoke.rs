//! Not retail: the retail smoke drawn as soft, lit, curling puffs (the render profile's `smoke` block, part of render/mod.rs's
//! look). Every effect that draws its particles alpha-blended with a texture whose name matches the block (`ThickSmoke.tga`,
//! `SChunkSmoke.tga`, a mod's `ferrum_puff_a.png`, ...) keeps its retail particles: where they are born, how they move, grow,
//! colour and fade. Only the material of their pooled mesh changes, to the mod's `shaders/puff.wesl`: each quad still shows the
//! retail texture, shaded as a ball by the sun and the sky, its edge eaten by noise that curls with the particle's age and
//! differs per particle (the seed and age each retail quad carries, `fx/draw.rs`), and faded where it cuts into a hull or
//! an island (`soft`, the depth prepass). So the smoke of every effect, retail or a mod's, changes at once, with no particle
//! and no draw call added: the cost is one shader per smoke texture. Additive (ONE/ONE) and multiplied particles are left as they are.

use bevy::pbr::{ExtendedMaterial, MaterialExtension};
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, ShaderType};
use bevy::shader::ShaderRef;
use serde_json::Value;

use super::kit::Names;
use super::{Look, num};
use crate::fx::{FxLib, ParticleGroup};

/// The shader's asset path; the mod ships it.
pub const SHADER: &str = "shaders/puff.wesl";

/// The `smoke` block.
#[derive(Clone, Debug, PartialEq)]
pub struct Smoke {
    /// Particle texture name fragments that are smoke; default `["smoke", "puff"]`.
    pub matching: Names,
    /// How much of the puff's edge the noise eats (0 = the retail outline, 1 = ragged), growing as it ages.
    pub edge: f32,
    /// How much the sun and the sky shade the puff (0 = the retail flat colour, 1 = fully lit as a ball).
    pub light: f32,
    /// World units over which a puff fades where it meets a hull or an island; 0 = off (no depth prepass needed).
    pub soft: f32,
    /// How fast the noise curls (noise units a second).
    pub curl: f32,
}

/// PROVISIONAL taste: the block's numbers when the profile leaves them out.
const EDGE: f32 = 0.5;
const LIGHT: f32 = 0.8;
const SOFT: f32 = 2.0;
const CURL: f32 = 0.15;
/// The shadowed side of a puff: this share of the map's ambient colour (as the profile's own smoke, `bursts.rs`).
const SHADE: f32 = 0.35;

pub fn parse(v: &Value) -> Option<Smoke> {
    v.is_object().then(|| Smoke {
        matching: Names::parse_or(&v["match"], &["smoke", "puff"]),
        edge: num(&v["edge"], EDGE).clamp(0.0, 1.0),
        light: num(&v["light"], LIGHT).clamp(0.0, 1.0),
        soft: num(&v["soft"], SOFT).max(0.0),
        curl: num(&v["curl"], CURL).max(0.0),
    })
}

#[derive(Clone, Copy, Default, Debug, PartialEq, ShaderType)]
pub struct PuffUniform {
    /// rgb: the shadowed side's colour (from the ambient light), a: `light`
    pub shade: Vec4,
    /// x: `edge`, y: `soft`, z: `curl`
    pub look: Vec4,
}

#[derive(Asset, AsBindGroup, TypePath, Clone, Default)]
pub struct PuffShade {
    #[uniform(100)]
    pub u: PuffUniform,
    /// The frame data (`frame.rs`) at `@binding(99)`: the sun, its colour and the clock.
    #[storage(99, read_only)]
    pub frame: super::frame::FrameBinding,
}

impl MaterialExtension for PuffShade {
    fn fragment_shader() -> ShaderRef {
        SHADER.into()
    }
}

pub type PuffMaterial = ExtendedMaterial<StandardMaterial, PuffShade>;

/// On a retail particle mesh whose smoke the block draws.
#[derive(Component)]
struct Puffs;

pub fn plugin(app: &mut App, look: &Look) {
    if look.smoke.is_some() {
        app.add_plugins(MaterialPlugin::<PuffMaterial>::default()).add_systems(Update, (restyle, shade, super::kit::present_swapped::<StandardMaterial, PuffMaterial>).chain());
    }
}

/// The uniform for the block under the map's ambient colour.
fn uniform(s: &Smoke, ambient: Color) -> PuffUniform {
    PuffUniform { shade: (ambient.to_linear().to_vec3() * SHADE).extend(s.light), look: Vec4::new(s.edge, s.soft, s.curl, 0.0) }
}

/// A new pooled particle mesh drawing a smoke texture alpha-blended gets the puff material, over a copy of its retail one.
fn restyle(
    mut commands: Commands,
    look: Res<Look>,
    lib: Option<Res<FxLib>>,
    ambient: Res<GlobalAmbientLight>,
    groups: Query<(Entity, &ParticleGroup, &MeshMaterial3d<StandardMaterial>), Added<ParticleGroup>>,
    standard: Res<Assets<StandardMaterial>>,
    mut puffs: ResMut<Assets<PuffMaterial>>,
) {
    let (Some(s), Some(lib)) = (&look.smoke, lib) else { return };
    for (e, g, m) in &groups {
        if g.additive || !lib.texture_name(g.texture).is_some_and(|n| s.matching.matches(n)) {
            continue;
        }
        let Some(base) = standard.get(&m.0).filter(|b| b.alpha_mode == AlphaMode::Blend) else { continue };
        // the shader lights the puff itself (and `lit_smoke` may have switched the retail copy to lit)
        let base = StandardMaterial { unlit: true, ..base.clone() };
        let puff = puffs.add(PuffMaterial { base, extension: PuffShade { u: uniform(s, ambient.color), ..default() } });
        super::kit::swap::<StandardMaterial, PuffMaterial>(&mut commands, e, puff.clone()).try_insert((Puffs, super::kit::Swapped { retail: m.0.clone(), styled: puff }));
    }
}

/// The shadowed side follows the map's ambient colour.
fn shade(look: Res<Look>, ambient: Res<GlobalAmbientLight>, groups: Query<&MeshMaterial3d<PuffMaterial>, With<Puffs>>, mut puffs: ResMut<Assets<PuffMaterial>>) {
    let Some(s) = &look.smoke else { return };
    if !ambient.is_changed() {
        return;
    }
    let want = uniform(s, ambient.color);
    for m in &groups {
        if puffs.get(&m.0).is_some_and(|p| p.extension.u != want)
            && let Some(mut p) = puffs.get_mut(&m.0)
        {
            p.extension.u = want;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_block_matches_smoke_textures_by_default_and_clamps_its_numbers() {
        assert!(parse(&Value::Null).is_none(), "no block, retail smoke");
        let s = parse(&json!({})).unwrap();
        assert!(s.matching.matches("ThickSmoke.tga") && s.matching.matches("ferrum_puff_a.png") && !s.matching.matches("wood.tga"));
        assert_eq!((s.edge, s.light, s.soft, s.curl), (EDGE, LIGHT, SOFT, CURL));
        let s = parse(&json!({"match": "SChunk", "edge": 3, "light": -1, "soft": -2})).unwrap();
        assert!(s.matching.matches("SChunkSmoke.tga") && !s.matching.matches("ThickSmoke.tga"));
        assert_eq!((s.edge, s.light, s.soft), (1.0, 0.0, 0.0));
    }

    #[test]
    fn only_blended_groups_of_smoke_textures_get_the_puff_material() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<StandardMaterial>()
            .init_asset::<PuffMaterial>()
            .init_resource::<GlobalAmbientLight>()
            .insert_resource(FxLib::with_names(&[]).with_textures(&["ThickSmoke.tga", "wood.tga", "ferrum_puff_b.png"]))
            .insert_resource(Look::parse(&json!({"smoke": {}})))
            .add_systems(Update, (restyle, shade).chain());
        let mut group = |additive: bool, texture: usize, alpha_mode: AlphaMode| {
            let w = app.world_mut();
            let m = w.resource_mut::<Assets<StandardMaterial>>().add(StandardMaterial { alpha_mode, ..default() });
            w.spawn((ParticleGroup { additive, texture }, MeshMaterial3d(m))).id()
        };
        let smoke = group(false, 0, AlphaMode::Blend);
        let modded = group(false, 2, AlphaMode::Blend);
        let wood = group(false, 1, AlphaMode::Blend);
        let glow = group(true, 0, AlphaMode::Blend);
        let darkened = group(false, 0, AlphaMode::Multiply);
        app.update();
        let puffed = |app: &App, e: Entity| app.world().entity(e).contains::<MeshMaterial3d<PuffMaterial>>();
        assert!(puffed(&app, smoke) && puffed(&app, modded), "retail and mod smoke textures alike");
        assert!(!puffed(&app, wood) && !puffed(&app, glow) && !puffed(&app, darkened), "debris, additive and multiplied particles stay retail");
        let handle = app.world().entity(smoke).get::<MeshMaterial3d<PuffMaterial>>().unwrap().0.clone();
        assert!(app.world().resource::<Assets<PuffMaterial>>().get(&handle).unwrap().base.unlit, "the shader lights it, not the PBR path");
        app.world_mut().resource_mut::<GlobalAmbientLight>().color = Color::linear_rgb(1.0, 0.0, 0.0);
        app.update();
        assert_eq!(app.world().resource::<Assets<PuffMaterial>>().get(&handle).unwrap().extension.u.shade.truncate(), Vec3::new(SHADE, 0.0, 0.0));
    }

    #[test]
    fn the_shade_follows_the_ambient_colour_and_carries_the_numbers() {
        let s = parse(&json!({"edge": 0.25, "light": 0.5, "soft": 3, "curl": 0.1})).unwrap();
        let u = uniform(&s, Color::linear_rgb(1.0, 0.5, 0.0));
        assert_eq!(u.shade, Vec4::new(SHADE, SHADE * 0.5, 0.0, 0.5));
        assert_eq!(u.look, Vec4::new(0.25, 3.0, 0.1, 0.0));
    }
}
