//! Not retail: nebula clouds and solar storms of the render profile (`nebulae` block, drawn with the mod's
//! `shaders/nebula.wesl`). The retail cloud is one additive textured shell whose vertices breathe (`nebula.rs`: the shifting
//! sim, the colour loop and the edge fade, written into the vertex colours every tick). That stays as the envelope; this swaps
//! the shell's material for one whose shader also marches a short ray through the cloud's ellipsoid and adds glowing, churning
//! gas (domain-warped 3-D noise) to it. Added light only (ONE/ONE), so it can never hide a ship. A bolt of storm lightning
//! (`nebula::StormFlash`) lights the gas around it for a moment from inside. With the camera inside the cloud the far wall
//! of the shell is marched from the camera, so the gas fills the screen gently (`inside` caps it).
//!
//!
//! With `replace` (`replace.rs` hides the retail shell) the cloud is a volume instead (`shaders/volume.wesl`): a proxy box child of the
//! `Cloud`, drawn on its back faces, ray-marches the cloud's ellipsoid with emission and absorption, composited premultiplied, ending
//! at the depth prepass, lit by the sun with a cheap self-shadow, tinted by the retail colour loop (`Cloud::colour`) and sized by the
//! retail breath (`Cloud::breath`), against a baked tiling noise (`volnoise.rs`). A bolt lights it along its whole segment.
//! Not retail: optional keys soften the rim (`rim`, `wisps`), grain the billows (`detail`, `fine_scale`) and recolour the filaments.
//! Left out, the march uses the constants it used to hardcode, so the draw is unchanged.
//!
//! Only reads `nebula::Cloud`; nothing here changes what a cloud does.

use bevy::mesh::MeshVertexBufferLayoutRef;
use bevy::pbr::{ExtendedMaterial, MaterialExtension, MaterialExtensionKey, MaterialExtensionPipeline};
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, CompareFunction, RenderPipelineDescriptor, ShaderType, SpecializedMeshPipelineError};
use bevy::shader::ShaderRef;
use serde_json::Value;

use super::frame::Frame;
use super::volnoise::NoiseVolume;
use super::{Look, num, rgb};
use crate::fx::EffectMaterial;
use crate::nebula::Cloud;

pub const SHADER: &str = "shaders/nebula.wesl";

/// Most steps a ray takes through a cloud. The volume shader's march is bounded by the same number.
pub const MAX_STEPS: f32 = 64.0;

/// Half the cloud's size along each axis, shares of its radius (`docs/re/nebula-landmark.md`; the same box for a solar storm's
/// mesh, PROVISIONAL).
pub(super) const AXES: Vec3 = Vec3::new(1.0, 0.7, 0.99);

/// PROVISIONAL: seconds a bolt's light lasts inside the cloud.
const FLASH_SECONDS: f32 = 0.3;

/// Values a `nebulae` rule takes when its block leaves a key out. All PROVISIONAL: tuned by eye, not read from the original.
mod default {
    use bevy::prelude::Vec3;

    pub const DENSITY: f32 = 1.0;
    pub const STEPS: f32 = 16.0;
    pub const SCALE: f32 = 2.2;
    pub const CHURN: f32 = 0.02;
    pub const COLOR_LOW: Vec3 = Vec3::new(0.35, 0.15, 0.6);
    pub const COLOR_HIGH: Vec3 = Vec3::new(1.0, 0.85, 1.0);
    pub const SHELL: f32 = 0.5;
    pub const INSIDE: f32 = 0.6;
    pub const FLASH: f32 = 3.0;
    pub const FLASH_REACH: f32 = 0.5;
    pub const ABSORPTION: f32 = 3.0;
    pub const DUST: f32 = 0.6;
    pub const MAX_OPACITY: f32 = 0.6;
    pub const LIGHT_STEPS: f32 = 2.0;
    pub const SUN: f32 = 1.0;
    /// Where the gas starts to thin, the finer octave's scale, and how thin the filament seams are: the literals `volume.wesl` used
    /// to hardcode. A profile that leaves the keys out keeps them, so the draw is unchanged.
    pub const RIM: f32 = 0.5;
    pub const FINE_SCALE: f32 = 2.6;
    pub const FILAMENT_WIDTH: f32 = 7.0;
    /// The warm tint the filament seams used to take (`dense * vec3(1.3, 1.0, 0.7)`).
    pub const FILAMENT_WARM: Vec3 = Vec3::new(1.3, 1.0, 0.7);
}

/// PROVISIONAL: how far the cloud's breath may scale the ellipsoid the volume marches (the retail shell's own range is not measured).
const BREATH_RANGE: (f32, f32) = (0.8, 1.2);

/// PROVISIONAL: arbitrary per-axis weights that turn a cloud's origin into its place in the baked noise; any three unrelated small
/// numbers do, they only keep clouds placed apart from looking alike.
const PLACE_WEIGHTS: Vec3 = Vec3::new(0.0131, 0.0173, 0.0197);

/// The `nebulae` block.
#[derive(Clone, Debug, PartialEq)]
pub struct Nebulae {
    pub rules: Vec<Rule>,
}

/// How the clouds whose effect name contains `matching` are drawn (first rule that matches wins).
#[derive(Clone, Debug, PartialEq)]
pub struct Rule {
    /// Fragments of the cloud's effect name (`Nebula`, `SolarStorm`).
    pub matching: super::kit::Names,
    /// Strength of the gas; above 1 the cores bloom.
    pub density: f32,
    /// Ray steps through the cloud (4..=64).
    pub steps: f32,
    /// Noise patches across the cloud.
    pub scale: f32,
    /// How fast the gas churns (noise units a second).
    pub churn: f32,
    pub color_low: Vec3,
    pub color_high: Vec3,
    /// How much of the retail shell (its texture and edge fade) stays under the gas.
    pub shell: f32,
    /// Share of the gas drawn when the camera is inside the cloud (keeps the battle readable).
    pub inside: f32,
    /// How bright a bolt's light is in the gas, and how far it reaches (a share of the radius).
    pub flash: f32,
    pub flash_reach: f32,
    /// The retail shell is hidden (the cloud keeps running) and the profile draws the cloud itself (`replace.rs`).
    pub replace: bool,
    /// Replacing rules only: how opaque dense gas is (optical depth across a radius at full density), 0 = glow only.
    pub absorption: f32,
    /// Replacing rules only: strength of the dark dust lanes (extinction without light).
    pub dust: f32,
    /// Replacing rules only: most opacity one cloud reaches (a ship is never fully hidden).
    pub max_opacity: f32,
    /// Replacing rules only: steps toward the sun for the self-shadow (0..=3).
    pub light_steps: f32,
    /// Replacing rules only: how strongly the sun lights the gas.
    pub sun: f32,
    /// Replacing rules only: HDR emission from dense pockets, separate from the veil's opacity.
    pub core_glow: f32,
    /// Replacing rules only: a second hue the gas drifts into across the cloud (large patches), and how far (0..1), so a cloud
    /// is not one flat colour.
    pub color_alt: Vec3,
    pub variation: f32,
    /// Replacing rules only, for storms: how fast the gas wheels round the centre like a cyclone (turns a second near the
    /// centre, slower outward), how bright the hot plasma filaments are, and how bright the flickers of lightning inside it.
    pub swirl: f32,
    pub filaments: f32,
    pub flicker: f32,
    /// Replacing rules only: how much gas the heart of the cloud always holds, whatever the noise says there (added to the noise
    /// at the centre, fading to nothing at the rim; 0 = the noise alone, which leaves the same hole in every cloud). The dust keeps
    /// out of that heart too.
    pub fill: f32,
    /// Not retail: where the gas starts to thin, as a share of the radius (lower is a longer, softer fade).
    pub rim: f32,
    /// Not retail: how much the noise eats that rim into streamers. It only removes gas, so the drawn extent stays the ellipsoid.
    pub wisps: f32,
    /// Not retail: how much a finer octave of the same noise is added to the density, grain in the billows.
    pub detail: f32,
    /// Not retail: how much finer that octave is than `scale`. The filaments read the same sample.
    pub fine_scale: f32,
    /// Not retail: filament colour. Absent keeps the warm tint of the dense gas.
    pub filament_color: Option<Vec3>,
    /// Not retail: how thin the filament seams are (higher is thinner).
    pub filament_width: f32,
    /// Not retail: how much the seams pulse in brightness, each patch on its own phase.
    pub filament_flicker: f32,
}

pub fn parse(v: &Value) -> Option<Nebulae> {
    let all = v["replace"].as_bool().unwrap_or(false);
    v.is_object().then(|| Nebulae {
        rules: v["rules"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|r| {
                        let matching = super::kit::Names::parse(&r["match"]);
                        (!matching.is_empty()).then(|| Rule {
                            matching,
                            density: num(&r["density"], default::DENSITY).clamp(0.0, 8.0),
                            steps: num(&r["steps"], default::STEPS).clamp(4.0, MAX_STEPS).round(),
                            scale: num(&r["scale"], default::SCALE).clamp(0.2, 12.0),
                            churn: num(&r["churn"], default::CHURN).clamp(0.0, 1.0),
                            color_low: rgb(&r["color_low"]).unwrap_or(default::COLOR_LOW).max(Vec3::ZERO),
                            color_high: rgb(&r["color_high"]).unwrap_or(default::COLOR_HIGH).max(Vec3::ZERO),
                            shell: num(&r["shell"], default::SHELL).clamp(0.0, 1.0),
                            inside: num(&r["inside"], default::INSIDE).clamp(0.0, 1.0),
                            flash: num(&r["flash"], default::FLASH).max(0.0),
                            flash_reach: num(&r["flash_reach"], default::FLASH_REACH).clamp(0.05, 2.0),
                            replace: r["replace"].as_bool().unwrap_or(all),
                            absorption: num(&r["absorption"], default::ABSORPTION).clamp(0.0, 20.0),
                            dust: num(&r["dust"], default::DUST).clamp(0.0, 4.0),
                            max_opacity: num(&r["max_opacity"], default::MAX_OPACITY).clamp(0.05, 1.0),
                            light_steps: num(&r["light_steps"], default::LIGHT_STEPS).clamp(0.0, 3.0).round(),
                            sun: num(&r["sun"], default::SUN).clamp(0.0, 4.0),
                            core_glow: num(&r["core_glow"], 0.0).clamp(0.0, 12.0),
                            color_alt: rgb(&r["color_alt"]).unwrap_or(Vec3::ONE).max(Vec3::ZERO),
                            variation: num(&r["variation"], 0.0).clamp(0.0, 1.0),
                            swirl: num(&r["swirl"], 0.0).clamp(-1.0, 1.0),
                            filaments: num(&r["filaments"], 0.0).clamp(0.0, 8.0),
                            flicker: num(&r["flicker"], 0.0).clamp(0.0, 8.0),
                            fill: num(&r["fill"], 0.0).clamp(0.0, 0.5),
                            rim: num(&r["rim"], default::RIM).clamp(0.05, 0.95),
                            wisps: num(&r["wisps"], 0.0).clamp(0.0, 1.0),
                            detail: num(&r["detail"], 0.0).clamp(0.0, 1.0),
                            fine_scale: num(&r["fine_scale"], default::FINE_SCALE).clamp(1.0, 8.0),
                            filament_color: rgb(&r["filament_color"]).map(|c| c.max(Vec3::ZERO)),
                            filament_width: num(&r["filament_width"], default::FILAMENT_WIDTH).clamp(2.0, 24.0),
                            filament_flicker: num(&r["filament_flicker"], 0.0).clamp(0.0, 1.0),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default(),
    })
}

impl Nebulae {
    /// Whether a rule for a solar storm replaces the retail look (its bolts are then drawn by the profile).
    pub fn replaces_storms(&self) -> bool {
        self.rules.iter().any(|r| r.replace && r.matching.matches("SolarStorm"))
    }

    /// The rule for a cloud made by the effect `effect`, if any.
    pub fn find(&self, effect: &str) -> Option<&Rule> {
        self.rules.iter().find(|r| r.matching.matches(effect))
    }
}

/// What the nebula shader gets at `@group(MATERIAL_BIND_GROUP) @binding(100)`, besides the StandardMaterial bindings.
#[derive(Clone, Copy, Default, Debug, PartialEq, ShaderType)]
pub struct NebulaUniform {
    /// xyz: the cloud's centre (world), w: its radius
    pub centre: Vec4,
    /// xyz: half-size per axis as shares of the radius, w: ray steps
    pub axes: Vec4,
    /// x: density, y: noise scale, z: churn, w: share of the retail shell kept
    pub look: Vec4,
    /// rgb: colour of thin gas, w: share of the gas drawn with the camera inside
    pub low: Vec4,
    /// rgb: colour of dense gas, w: the bolt's brightness in the gas
    pub high: Vec4,
    /// xyz: where the last bolt struck (world), w: how much of its light is left (0 = none)
    pub flash: Vec4,
    /// x: unused (the clock is the frame data's), y: how far a bolt reaches (world units)
    pub params: Vec4,
}

#[derive(Asset, AsBindGroup, TypePath, Clone, Default)]
pub struct NebulaGlow {
    #[uniform(100)]
    pub u: NebulaUniform,
    /// The frame data (`frame.rs`) at `@binding(99)`.
    #[storage(99, read_only)]
    pub frame: super::frame::FrameBinding,
}

impl MaterialExtension for NebulaGlow {
    fn fragment_shader() -> ShaderRef {
        SHADER.into()
    }
    fn specialize(
        _: &MaterialExtensionPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _: &MeshVertexBufferLayoutRef,
        _: MaterialExtensionKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        super::kit::additive(descriptor);
        Ok(())
    }
}

pub type NebulaMaterial = ExtendedMaterial<StandardMaterial, NebulaGlow>;

pub const VOLUME_SHADER: &str = "shaders/volume.wesl";

/// PROVISIONAL: how far the proxy box reaches past the ellipsoid (the shell breathes up to 1.15 times its size; the box bounds the march).
const BOX_MARGIN: f32 = 1.25;

/// What the volume shader gets at `@group(MATERIAL_BIND_GROUP) @binding(100)`.
#[derive(Clone, Copy, Default, Debug, PartialEq, ShaderType)]
pub struct VolumeUniform {
    /// xyz: the cloud's centre (world), w: its radius
    pub centre: Vec4,
    /// xyz: half-size per axis as shares of the radius (the retail breath applied), w: most ray steps
    pub axes: Vec4,
    /// x: emission, y: noise scale, z: churn, w: absorption
    pub look: Vec4,
    /// rgb: thin gas, w: most opacity
    pub low: Vec4,
    /// rgb: dense gas, w: dust
    pub high: Vec4,
    /// rgb: the retail colour loop, w: steps toward the sun
    pub tint: Vec4,
    /// xyz: toward the sun, w: its strength
    pub sun: Vec4,
    /// rgb: the sun's colour, w: share of the gas kept with the camera inside
    pub sun_color: Vec4,
    /// xyz: one end of the last bolt, w: how much of its light is left
    pub flash: Vec4,
    /// xyz: its other end, w: fill (gas the heart of the cloud always holds)
    pub flash_to: Vec4,
    /// x: this cloud's place in the noise (0..1, so two clouds are not the same cloud; the clock is the frame data's), y: a bolt's
    /// reach (world units), z: a bolt's brightness, w: the mission's fadeout factor
    pub params: Vec4,
    /// x: swirl, y: filaments, z: flicker, w: hue variation
    pub storm: Vec4,
    /// rgb: the second hue; w: HDR core glow
    pub alt: Vec4,
    /// Not retail: x rim, y wisps, z detail, w fine scale. Defaults 0.5, 0, 0, 2.6 are the constants the shader used to hardcode.
    pub edge: Vec4,
    /// Not retail: x filament width, y filament flicker, z 1 when `filament` replaces the warm tint of the dense gas, w 1 when the
    /// seam uses these knobs instead of the old width and scale literals.
    pub seam: Vec4,
    /// Not retail: rgb the filament colour when `seam.z` is set. Added on the seam core only. The gas stays `low`, `high` and `alt`.
    pub filament: Vec4,
}

#[derive(Asset, AsBindGroup, TypePath, Clone, Default)]
pub struct VolumeGas {
    #[uniform(100)]
    pub u: VolumeUniform,
    /// The frame data (`frame.rs`) at `@binding(99)`.
    #[storage(99, read_only)]
    pub frame: super::frame::FrameBinding,
    /// The baked noise (`volnoise.rs`), one for every cloud.
    #[texture(101, dimension = "3d")]
    #[sampler(102)]
    pub noise: Handle<Image>,
}

impl MaterialExtension for VolumeGas {
    fn fragment_shader() -> ShaderRef {
        VOLUME_SHADER.into()
    }
    fn specialize(
        _: &MaterialExtensionPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _: &MeshVertexBufferLayoutRef,
        _: MaterialExtensionKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        // the shader ends its own rays at the scene's depth, so the proxy's back faces take no depth test and write none
        if let Some(depth) = descriptor.depth_stencil.as_mut() {
            depth.depth_write_enabled = Some(false);
            depth.depth_compare = Some(CompareFunction::Always);
        }
        Ok(())
    }
}

pub type VolumeMaterial = ExtendedMaterial<StandardMaterial, VolumeGas>;

/// The proxy box of a cloud the profile draws as a volume: the child of the `Cloud`, which keeps its retail shell hidden.
#[derive(Component)]
pub struct VolumeProxy;

/// The sun the clouds are lit by: the direction toward it, and its colour.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SunLight {
    pub toward: Vec3,
    pub color: Vec3,
}

impl Default for SunLight {
    fn default() -> Self {
        SunLight { toward: Vec3::Y, color: Vec3::ONE }
    }
}

/// Where in the baked noise a cloud placed at `origin` looks (0..1): fixed for the cloud's life, so a storm that travels takes
/// its gas along, and different for clouds placed apart, so they are not copies of each other.
fn noise_place(origin: Vec3) -> f32 {
    (origin.x * PLACE_WEIGHTS.x + origin.y * PLACE_WEIGHTS.y + origin.z * PLACE_WEIGHTS.z).rem_euclid(1.0)
}

impl Rule {
    fn volume(&self, cloud: &Cloud, centre: Vec3, bolt: &Bolt, sun: SunLight) -> VolumeUniform {
        let radius = cloud.radius();
        let colour = sun.color / sun.color.max_element().max(1e-3);
        let reach = self.flash_reach * radius;
        // Not retail: a width or a fine scale other than the old literals, so the shader stops using those literals.
        let tuned = (self.filament_width - default::FILAMENT_WIDTH).abs() > 1.0e-4 || (self.fine_scale - default::FINE_SCALE).abs() > 1.0e-4;
        let filament = self.filament_color.unwrap_or(self.color_high * default::FILAMENT_WARM);
        VolumeUniform {
            centre: centre.extend(radius),
            axes: (AXES * cloud.breath().clamp(BREATH_RANGE.0, BREATH_RANGE.1)).extend(self.steps),
            look: Vec4::new(self.density, self.scale, self.churn, self.absorption),
            low: self.color_low.extend(self.max_opacity),
            high: self.color_high.extend(self.dust),
            tint: cloud.colour().extend(self.light_steps),
            sun: sun.toward.normalize_or(Vec3::Y).extend(self.sun),
            sun_color: colour.extend(self.inside),
            flash: bolt.from.extend(bolt.light(reach)),
            flash_to: bolt.to.extend(self.fill),
            params: Vec4::new(noise_place(cloud.origin()), reach, self.flash, cloud.fade()),
            storm: Vec4::new(self.swirl, self.filaments, self.flicker, self.variation),
            alt: self.color_alt.extend(self.core_glow),
            edge: Vec4::new(self.rim, self.wisps, self.detail, self.fine_scale),
            seam: Vec4::new(self.filament_width, self.filament_flicker, if self.filament_color.is_some() { 1.0 } else { 0.0 }, if tuned { 1.0 } else { 0.0 }),
            filament: filament.extend(0.0),
        }
    }
}

/// Gives each cloud a replacing rule matches its proxy box, once.
fn spawn_volumes(
    mut commands: Commands,
    look: Res<Look>,
    frame: Res<Frame>,
    noise: Option<Res<NoiseVolume>>,
    clouds: Query<(Entity, &Cloud, &GlobalTransform), Without<VolumeProxyOf>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<VolumeMaterial>>,
    mut cube: Local<Option<Handle<Mesh>>>,
) {
    let (Some(n), Some(noise)) = (&look.nebulae, noise) else { return };
    let bolt = Bolt::of(&frame);
    for (e, cloud, at) in &clouds {
        let Some(rule) = n.find(cloud.effect()).filter(|r| r.replace) else { continue };
        let mesh = cube.get_or_insert_with(|| meshes.add(Cuboid::new(1.0, 1.0, 1.0))).clone();
        // back faces only: the camera may be inside the box, and the shader marches the ray from there
        let base =
            StandardMaterial { unlit: true, cull_mode: Some(bevy::render::render_resource::Face::Front), double_sided: false, alpha_mode: AlphaMode::Premultiplied, ..default() };
        let material = materials
            .add(VolumeMaterial { base, extension: VolumeGas { u: rule.volume(cloud, at.translation(), &bolt, SunLight::default()), noise: noise.0.clone(), frame: default() } });
        let size = AXES * 2.0 * cloud.radius() * BOX_MARGIN;
        commands.entity(e).insert(VolumeProxyOf).with_child((
            VolumeProxy,
            Mesh3d(mesh),
            MeshMaterial3d(material),
            Transform::from_scale(size),
            // the shell is hidden, so the proxy says it is shown; the ray march needs the whole box (the camera may be inside it)
            Visibility::Visible,
            bevy::camera::visibility::NoFrustumCulling,
            bevy::light::NotShadowCaster,
            bevy::light::NotShadowReceiver,
        ));
    }
}

/// Marks a cloud that has its proxy.
#[derive(Component)]
pub struct VolumeProxyOf;

/// The sun: the first directional light's direction toward it, and its colour.
fn sun_of(frame: &Frame) -> SunLight {
    frame.sun().map_or_else(SunLight::default, |(travel, color)| SunLight { toward: -travel, color })
}

fn update_volumes(
    look: Res<Look>,
    frame: Res<Frame>,
    clouds: Query<(&Cloud, &GlobalTransform, &Children)>,
    proxies: Query<&MeshMaterial3d<VolumeMaterial>, With<VolumeProxy>>,
    mut materials: ResMut<Assets<VolumeMaterial>>,
) {
    let Some(n) = &look.nebulae else { return };
    let (sun, bolt) = (sun_of(&frame), Bolt::of(&frame));
    for (cloud, at, children) in &clouds {
        let Some(rule) = n.find(cloud.effect()).filter(|r| r.replace) else { continue };
        for mat in children.iter().filter_map(|c| proxies.get(c).ok()) {
            let u = rule.volume(cloud, at.translation(), &bolt, sun);
            // `get` first: `get_mut` marks the asset changed, and Bevy then prepares the material again
            if materials.get(&mat.0).is_some_and(|m| m.extension.u != u)
                && let Some(mut m) = materials.get_mut(&mat.0)
            {
                m.extension.u = u;
            }
        }
    }
}

pub fn plugin(app: &mut App, look: &Look) {
    if look.nebulae.is_some() {
        app.add_plugins((MaterialPlugin::<NebulaMaterial>::default(), MaterialPlugin::<VolumeMaterial>::default()))
            .add_systems(Update, (hide_shells, spawn_volumes, update_volumes, restyle, update).chain());
    }
}

/// A cloud whose retail shell is hidden because the profile replaces it.
#[derive(Component)]
pub struct ShellHidden;

/// A cloud that has the volume material.
#[derive(Component)]
pub struct Volumetric;

/// The last bolt of storm lightning (from the frame data, `frame.rs`): where, and how much of its light is left (1 at the strike,
/// 0 when out).
#[derive(Default)]
struct Bolt {
    at: Vec3,
    /// The bolt's segment (both ends equal for sheet lightning, a point of light).
    from: Vec3,
    to: Vec3,
    eye: Vec3,
    left: f32,
}

impl Bolt {
    fn of(frame: &Frame) -> Bolt {
        let (at, from, to, since) = frame.bolt();
        Bolt { at, from, to, eye: frame.camera(), left: (1.0 - since / FLASH_SECONDS).max(0.0) }
    }

    /// Full light close to either a bolt or a sheet flash; none at three times its reach through the gas.
    fn light(&self, reach: f32) -> f32 {
        if self.left <= 0.0 {
            return 0.0;
        }
        let distance = self.eye.distance(crate::geom::nearest_on_segment_floored(self.eye, self.from, self.to, 1e-3));
        let t = ((distance / reach.max(1.0) - 1.0) * 0.5).clamp(0.0, 1.0);
        self.left * self.left * (1.0 - t * t * (3.0 - 2.0 * t))
    }
}

impl Rule {
    fn uniform(&self, centre: Vec3, radius: f32, bolt: &Bolt) -> NebulaUniform {
        NebulaUniform {
            centre: centre.extend(radius),
            axes: AXES.extend(self.steps),
            look: Vec4::new(self.density, self.scale, self.churn, self.shell),
            low: self.color_low.extend(self.inside),
            high: self.color_high.extend(self.flash),
            flash: bolt.at.extend(bolt.light(self.flash_reach * radius)),
            params: Vec4::new(0.0, self.flash_reach * radius, 0.0, 0.0),
        }
    }
}

/// Hides the retail shell of every cloud a replacing rule matches (the cloud keeps running: nothing but its visibility changes).
fn hide_shells(mut commands: Commands, look: Res<Look>, clouds: Query<(Entity, &Cloud), Without<ShellHidden>>) {
    let Some(n) = &look.nebulae else { return };
    for (e, cloud) in &clouds {
        if n.find(cloud.effect()).is_some_and(|r| r.replace) {
            commands.entity(e).try_insert((Visibility::Hidden, ShellHidden));
        }
    }
}

/// Swaps the retail material of every cloud a rule matches, once, keeping its mesh (which still carries the retail colour loop
/// and the edge fade in its vertex colours) and its texture.
fn restyle(
    mut commands: Commands,
    look: Res<Look>,
    frame: Res<Frame>,
    clouds: Query<(Entity, &Cloud, &GlobalTransform, &MeshMaterial3d<EffectMaterial>), Without<Volumetric>>,
    retail: Res<Assets<EffectMaterial>>,
    mut materials: ResMut<Assets<NebulaMaterial>>,
) {
    let Some(n) = &look.nebulae else { return };
    let bolt = Bolt::of(&frame);
    for (e, cloud, at, mat) in &clouds {
        let Some(rule) = n.find(cloud.effect()).filter(|r| !r.replace) else { continue };
        let Some(old) = retail.get(&mat.0) else { continue };
        let base = StandardMaterial { base_color: Color::WHITE, base_color_texture: old.base.base_color_texture.clone(), ..old.base.clone() };
        let handle = materials.add(NebulaMaterial { base, extension: NebulaGlow { u: rule.uniform(at.translation(), cloud.radius(), &bolt), frame: default() } });
        super::kit::swap::<EffectMaterial, _>(&mut commands, e, handle).try_insert(Volumetric);
    }
}

fn update(look: Res<Look>, frame: Res<Frame>, clouds: Query<(&Cloud, &GlobalTransform, &MeshMaterial3d<NebulaMaterial>)>, mut materials: ResMut<Assets<NebulaMaterial>>) {
    let Some(n) = &look.nebulae else { return };
    let bolt = Bolt::of(&frame);
    for (cloud, at, mat) in &clouds {
        let Some(rule) = n.find(cloud.effect()) else { continue };
        let u = rule.uniform(at.translation(), cloud.radius(), &bolt);
        // `get` first: `get_mut` marks the asset changed, and Bevy then prepares the material again
        if materials.get(&mat.0).is_some_and(|m| m.extension.u != u)
            && let Some(mut m) = materials.get_mut(&mat.0)
        {
            m.extension.u = u;
        }
    }
}

#[cfg(test)]
mod tests;
