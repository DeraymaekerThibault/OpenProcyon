//! Not retail: engine plumes and wakes of the render profile (part of render/mod.rs's look). Each jet engine (an exhaust
//! whose effect name contains `engines.effects`) gets one cone per `engines.layers` entry trailing astern, drawn additively
//! with the mod's `shaders/plume.wesl`; their length and brightness follow the exhaust's thrust, and the retail flame sprites can be
//! thinned (`combat::ExhaustParticles`). A look may set `engines.turn_differential` so laterally offset jets lengthen on the outside
//! of a turn (`Not retail:`, 0 = off). Wakes keep their retail motion (wake.rs): the retail ribbon is no longer drawn but
//! rebuilt each frame as one ribbon per `wakes.planes` tilt along the same path, drawn with the mod's `shaders/wake.wesl`.
//! The shaders' uniforms are `PlumeUniform` and `WakeUniform`.

use bevy::asset::RenderAssetUsages;
use bevy::light::NotShadowCaster;
use bevy::math::ops;
use bevy::mesh::{Indices, MeshVertexBufferLayoutRef, PrimitiveTopology, VertexAttributeValues};
use bevy::pbr::{ExtendedMaterial, MaterialExtension, MaterialExtensionKey, MaterialExtensionPipeline};
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, RenderPipelineDescriptor, ShaderType, SpecializedMeshPipelineError};
use bevy::shader::ShaderRef;
use serde_json::Value;
use std::collections::HashMap;

use super::kit::{additive, additive_base, no_depth_write};
use super::{Look, num, rgb};
use crate::fx::{EffectMaterial, Fx};

/// The shaders' asset paths; the mod ships them.
pub const PLUME_SHADER: &str = "shaders/plume.wesl";
pub const WAKE_SHADER: &str = "shaders/wake.wesl";

/// The engine plumes' look.
#[derive(Clone, Debug, PartialEq)]
pub struct Engines {
    /// Exhausts whose effect name contains this are jets and get a plume (Procyon funnels' `SmokeStack_Smoke` does not).
    pub effects: String,
    /// Outer flame colour per fleet type (`race`), linear; others get `default`.
    pub colors: HashMap<String, Vec3>,
    pub default: Vec3,
    /// White-hot core colour.
    pub core: Vec3,
    /// Plume length and radius at full thrust, as shares of the ship's length.
    pub length: f32,
    pub width: f32,
    /// The cones drawn per engine, each a share of that size; `inner` tells the shader which is the core.
    pub layers: Vec<Layer>,
    pub brightness: f32,
    /// Share of the retail flame sprites kept.
    pub particles: f32,
    /// Not retail: how strongly a turn varies plume thrust across laterally offset jets (0 = off, every look that omits it).
    /// Turning to port (`Ship::ang_vel` > 0) boosts starboard jets (ship-local +x) and trims port ones; starboard turns do the reverse.
    pub turn_differential: f32,
}

/// The wake ribbons' look.
#[derive(Clone, Debug, PartialEq)]
pub struct Wakes {
    pub brightness: f32,
    /// Colour near the ship, cooling into the wake's tint as it ages.
    pub hot: Vec3,
    /// Strength of the bright thread down the middle.
    pub core: f32,
    /// Tilt of each ribbon about the trail, radians (the profile gives degrees); 0 is the flat retail ribbon.
    pub planes: Vec<f32>,
    /// Squashes the tilted ribbons' height (1 = their true angle).
    pub height: f32,
}

/// One plume cone: its share of the plume's width and length, and whether it is the inner core.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layer {
    pub inner: bool,
    pub width: f32,
    pub length: f32,
}

pub fn parse_engines(v: &Value) -> Option<Engines> {
    v.is_object().then(|| Engines {
        effects: v["effects"].as_str().unwrap_or("Engine").to_string(),
        colors: v["colors"].as_object().into_iter().flatten().filter_map(|(k, c)| Some((k.clone(), rgb(c)?))).collect(),
        default: rgb(&v["default"]).unwrap_or(Vec3::new(1.0, 0.6, 0.3)),
        core: rgb(&v["core"]).unwrap_or(Vec3::new(1.0, 0.95, 0.85)),
        length: num(&v["length"], 0.45),
        width: num(&v["width"], 0.05),
        layers: match v["layers"].as_array() {
            Some(a) => a.iter().map(|l| Layer { inner: l["inner"].as_bool().unwrap_or(false), width: num(&l["width"], 1.0), length: num(&l["length"], 1.0) }).collect(),
            None => vec![Layer { inner: false, width: 1.0, length: 1.0 }, Layer { inner: true, width: 0.42, length: 0.5 }],
        },
        brightness: num(&v["brightness"], 3.0),
        particles: num(&v["particles"], 1.0),
        turn_differential: num(&v["turn_differential"], 0.0),
    })
}

pub fn parse_wakes(v: &Value) -> Option<Wakes> {
    v.is_object().then(|| Wakes {
        brightness: num(&v["brightness"], 1.0),
        hot: rgb(&v["hot"]).unwrap_or(Vec3::new(0.9, 0.95, 1.0)),
        core: num(&v["core"], 0.8),
        planes: match v["planes"].as_array() {
            Some(a) => a.iter().filter_map(|d| Some((d.as_f64()? as f32).to_radians())).collect(),
            None => [0.0f32, 60.0, -60.0].map(f32::to_radians).to_vec(),
        },
        height: num(&v["height"], 0.58),
    })
}

#[derive(Clone, Copy, Default, Debug, ShaderType)]
pub struct PlumeUniform {
    pub core: Vec4,
    pub edge: Vec4,
    /// x: brightness, y: thrust (written only when it moves), z: the cone's world length at that thrust, without the flicker (noise and diamonds), w: seed
    pub params: Vec4,
}

#[derive(Asset, AsBindGroup, TypePath, Clone, Default)]
pub struct PlumeGlow {
    #[uniform(100)]
    pub u: PlumeUniform,
    /// The frame data (`frame.rs`) at `@binding(99)`.
    #[storage(99, read_only)]
    pub frame: super::frame::FrameBinding,
}

impl MaterialExtension for PlumeGlow {
    fn fragment_shader() -> ShaderRef {
        PLUME_SHADER.into()
    }
    fn specialize(
        _: &MaterialExtensionPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _: &MeshVertexBufferLayoutRef,
        _: MaterialExtensionKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        additive_glow(descriptor);
        Ok(())
    }
}

pub type PlumeMaterial = ExtendedMaterial<StandardMaterial, PlumeGlow>;

#[derive(Clone, Copy, Default, Debug, ShaderType)]
pub struct WakeUniform {
    /// rgb: the wake's tint, a: brightness
    pub tint: Vec4,
    pub hot: Vec4,
    /// x: v at the ship end (written only when the ribbon's length changes), y: unused (the clock is the frame data's), z: core strength
    pub params: Vec4,
}

#[derive(Asset, AsBindGroup, TypePath, Clone, Default)]
pub struct WakeGlow {
    #[uniform(100)]
    pub u: WakeUniform,
    /// The frame data (`frame.rs`) at `@binding(99)`.
    #[storage(99, read_only)]
    pub frame: super::frame::FrameBinding,
}

impl MaterialExtension for WakeGlow {
    fn fragment_shader() -> ShaderRef {
        WAKE_SHADER.into()
    }
    fn specialize(
        _: &MaterialExtensionPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _: &MeshVertexBufferLayoutRef,
        _: MaterialExtensionKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        additive_glow(descriptor);
        Ok(())
    }
}

pub type WakeMaterial = ExtendedMaterial<StandardMaterial, WakeGlow>;

/// Additive ONE/ONE light that never writes depth: a faded cone or ribbon must not punch a dark hole in the flame or the scene.
fn additive_glow(descriptor: &mut RenderPipelineDescriptor) {
    additive(descriptor);
    no_depth_write(descriptor);
}

pub fn plugin(app: &mut App, look: &Look) {
    if let Some(e) = &look.engines {
        app.insert_resource(crate::combat::ExhaustParticles { scale: e.particles, matching: e.effects.clone() })
            .add_plugins(MaterialPlugin::<PlumeMaterial>::default())
            .add_systems(Update, (plumes, plume_motion).chain());
    }
    if look.wakes.is_some() {
        app.add_plugins(MaterialPlugin::<WakeMaterial>::default()).add_systems(Update, (wakes, wake_tubes).chain());
    }
}

/// One engine's plume: its size at full thrust and the smoothed thrust that scales it.
#[derive(Component)]
struct Plume {
    length: f32,
    width: f32,
    thrust: f32,
    clock: f32,
    seed: f32,
    /// The thrust its material was last given: the shader's clock is the frame data's, so the material is only written when the
    /// thrust has moved by more than `THRUST_STEP` (never at a steady speed).
    shown: f32,
    /// Starboard share of this jet: +1 the hull's farthest starboard engine, -1 port, 0 on the centre line.
    lateral: f32,
}

/// How far a plume's thrust moves before its material is written again (smaller than a glow change anyone could see).
const THRUST_STEP: f32 = 0.004;

/// Plume width at zero thrust, as a share of its full width. Engine choice, not the original's.
const PLUME_WIDTH_IDLE: f32 = 0.65;
/// Further share of full width the plume gains at full thrust (with `PLUME_WIDTH_IDLE` it sums to 1). Engine choice, not the original's.
const PLUME_WIDTH_THRUST: f32 = 0.35;
/// Plume length at zero thrust, as a share of its full length. Engine choice, not the original's.
const PLUME_LENGTH_IDLE: f32 = 0.2;
/// Further share of full length the plume gains at full thrust (with `PLUME_LENGTH_IDLE` it sums to 1). Engine choice, not the original's.
const PLUME_LENGTH_THRUST: f32 = 0.8;
/// Size of the plume length's flicker (a fraction of its length). Engine choice, not the original's.
const PLUME_FLICKER: f32 = 0.06;
/// How fast a plume's thrust follows the engine's, per second. Engine choice, not the original's.
const PLUME_THRUST_RATE: f32 = 2.5;
/// A plume whose thrust is below this is hidden. Engine choice, not the original's.
const PLUME_HIDDEN_BELOW: f32 = 0.02;
/// Not retail: engines closer than this to the centre line (world units, ship-local x) count as centre-line jets.
const LATERAL_DEADZONE: f32 = 0.2;

/// Farthest jet of this hull from the centre line, ship-local |x| (Bevy +x = starboard). Funnels that are not jets are left out.
fn hull_max_lateral(class: &crate::data::Class, effects: &str) -> f32 {
    class.engines.iter().filter(|e| e.2.contains(effects)).map(|e| e.0.x.abs()).fold(0.0, f32::max)
}

/// Engine offset as a share of the hull's farthest jet: +1 starboard, -1 port, 0 on the centre line or a single-engine hull.
fn lateral_share(x: f32, max_lat: f32) -> f32 {
    if max_lat < LATERAL_DEADZONE || x.abs() < LATERAL_DEADZONE { 0.0 } else { (x / max_lat).clamp(-1.0, 1.0) }
}

/// Steady full-rudder yaw rate of a hull, rad/s: quadratic rotational drag balances `TURN_SCALE * max_ang_acc`.
fn full_rudder_rate(phys: &crate::data::Physics) -> f32 {
    (crate::ship::TURN_SCALE * phys.max_ang_acc / phys.rot_friction.max(1e-4)).sqrt()
}

/// Yaw rate as a share of that full-rudder rate, clamped to [-1, 1]. Positive is a port turn (`Ship::heading` grows).
fn turn_share(ang_vel: f32, max_rate: f32) -> f32 {
    if max_rate <= 1e-4 { 0.0 } else { (ang_vel / max_rate).clamp(-1.0, 1.0) }
}

/// Not retail: plume thrust after the look's steering differential. `differential` 0, a centre-line jet, or a zero turn leaves `base`.
/// Positive `turn` is a port turn; positive `lateral` is a starboard engine, so a port turn boosts starboard and trims port.
fn steered_thrust(base: f32, lateral: f32, turn: f32, differential: f32) -> f32 {
    if differential == 0.0 || lateral == 0.0 || turn == 0.0 {
        return base;
    }
    let factor = 1.0 + differential * turn.clamp(-1.0, 1.0) * lateral.clamp(-1.0, 1.0);
    let ceiling = (1.0 + differential.abs()).max(base);
    (base * factor).clamp(0.0, ceiling)
}

const RINGS: usize = 16;
const AROUND: usize = 20;

/// A unit plume along +Z (astern in the ship frame), base at the origin: it swells just past the nozzle, then tapers.
fn plume_mesh() -> Mesh {
    let (mut pos, mut nor, mut uv) = (vec![], vec![], vec![]);
    for i in 0..=RINGS {
        let v = i as f32 / RINGS as f32;
        // a slight swell past the nozzle (the flame stays close to the port's size), then a steady taper
        let r = (0.5 + 0.2 * (v / 0.1).min(1.0)) * (1.0 - 0.8 * v);
        for j in 0..=AROUND {
            let a = j as f32 / AROUND as f32 * std::f32::consts::TAU;
            pos.push([r * ops::cos(a), r * ops::sin(a), v]);
            // tilted astern so the flame still reads when seen straight down its axis (the shader weighs by facing)
            let n = Vec3::new(ops::cos(a), ops::sin(a), 0.6).normalize();
            nor.push(n.to_array());
            uv.push([j as f32 / AROUND as f32, v]);
        }
    }
    let row = (AROUND + 1) as u32;
    let idx: Vec<u32> = (0..RINGS as u32)
        .flat_map(|i| {
            (0..AROUND as u32).flat_map(move |j| {
                let a = i * row + j;
                [a, a + row, a + 1, a + 1, a + row, a + row + 1]
            })
        })
        .collect();
    let mut m = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default());
    m.insert_attribute(Mesh::ATTRIBUTE_POSITION, pos);
    m.insert_attribute(Mesh::ATTRIBUTE_NORMAL, nor);
    m.insert_attribute(Mesh::ATTRIBUTE_UV_0, uv);
    m.insert_indices(Indices::U32(idx));
    m
}

fn plumes(
    mut commands: Commands,
    look: Res<Look>,
    lib: Option<Res<crate::combat::Library>>,
    new: Query<(Entity, &crate::combat::Engine, &ChildOf, &Transform), Added<crate::combat::Engine>>,
    ships: Query<&crate::Ship>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<PlumeMaterial>>,
    mut mesh: Local<Option<Handle<Mesh>>>,
) {
    let (Some(e), Some(lib)) = (&look.engines, lib) else { return };
    for (engine, exhaust, parent, local) in &new {
        let Ok(ship) = ships.get(parent.parent()) else { continue };
        if !exhaust.effect().contains(e.effects.as_str()) {
            continue;
        }
        let class = &lib.classes[ship.class];
        let edge = e.colors.get(&class.race).copied().unwrap_or(e.default);
        let seed = (engine.index().index() as f32 * 0.618).fract() * 10.0;
        let lateral = lateral_share(local.translation.x, hull_max_lateral(class, &e.effects));
        let mesh = mesh.get_or_insert_with(|| meshes.add(plume_mesh())).clone();
        for &Layer { inner, width: w, length: l } in &e.layers {
            let plume_state = Plume { length: class.length * e.length * l, width: class.length * e.width * w, thrust: 0.0, clock: 0.0, seed, shown: 0.0, lateral };
            let material = materials.add(PlumeMaterial {
                base: additive_base(None),
                extension: PlumeGlow {
                    u: PlumeUniform {
                        core: e.core.extend(0.0),
                        edge: edge.extend(if inner { 1.0 } else { 0.0 }),
                        params: Vec4::new(e.brightness, 0.0, plume_length(&plume_state, 0.0), seed + l),
                    },
                    frame: default(),
                },
            });
            // the engine's own rotation is undone, so the plume trails straight astern of the ship
            let plume =
                (Mesh3d(mesh.clone()), MeshMaterial3d(material), Transform { rotation: local.rotation.inverse(), scale: Vec3::ZERO, ..default() }, plume_state, NotShadowCaster);
            commands.entity(engine).queue_silenced(move |mut fx: EntityWorldMut| {
                fx.with_child(plume);
            });
        }
    }
}

/// The plume's world length at a thrust, without the flicker: the shader spaces its noise by it, and it only changes with the thrust.
fn plume_length(p: &Plume, thrust: f32) -> f32 {
    p.length * (PLUME_LENGTH_IDLE + PLUME_LENGTH_THRUST * thrust)
}

/// The plume's scale at a thrust: longer and a little wider the harder the engine pushes, its length flickering a little.
fn plume_scale(p: &Plume, thrust: f32) -> Vec3 {
    let w = p.width * (PLUME_WIDTH_IDLE + PLUME_WIDTH_THRUST * thrust);
    let t = p.clock;
    let flicker = 1.0 + PLUME_FLICKER * ops::sin(23.0 * t + p.seed) * ops::sin(13.7 * t + 2.0 * p.seed);
    Vec3::new(w, w, plume_length(p, thrust) * flicker)
}

fn plume_motion(
    time: Res<Time>,
    look: Res<Look>,
    lib: Option<Res<crate::combat::Library>>,
    engines: Query<(&crate::combat::Engine, &Fx, &ChildOf)>,
    ships: Query<&crate::Ship>,
    mut plumes: Query<(&mut Plume, &ChildOf, &mut Transform, &mut Visibility, &MeshMaterial3d<PlumeMaterial>)>,
    mut materials: ResMut<Assets<PlumeMaterial>>,
) {
    let dt = time.delta_secs();
    let differential = look.engines.as_ref().map_or(0.0, |e| e.turn_differential);
    for (mut p, parent, mut tf, mut vis, mat) in &mut plumes {
        let mut target = 0.0;
        if let Ok((engine, fx, ship_of)) = engines.get(parent.parent())
            && fx.emitting
        {
            target = engine.thrust();
            if differential != 0.0
                && let (Ok(ship), Some(lib)) = (ships.get(ship_of.parent()), lib.as_ref())
            {
                let turn = turn_share(ship.ang_vel, full_rudder_rate(&lib.classes[ship.class].phys));
                target = steered_thrust(target, p.lateral, turn, differential);
            }
        }
        p.thrust += (target - p.thrust) * (dt * PLUME_THRUST_RATE).min(1.0);
        p.clock += dt;
        tf.scale = plume_scale(&p, p.thrust);
        vis.set_if_neq(if p.thrust < PLUME_HIDDEN_BELOW { Visibility::Hidden } else { Visibility::Inherited });
        if (p.thrust - p.shown).abs() > THRUST_STEP
            && let Some(mut m) = materials.get_mut(&mat.0)
        {
            m.extension.u.params.y = p.thrust;
            m.extension.u.params.z = plume_length(&p, p.thrust);
            p.shown = p.thrust;
        }
    }
}

/// The tube drawn in place of a wake's retail ribbon, rebuilt from that ribbon every frame.
#[derive(Component)]
struct WakeTube {
    wake: Entity,
    ribbon: Handle<Mesh>,
}

/// A new wake stops drawing its retail ribbon (wake.rs keeps updating it) and gets crossed ribbons with the wake material,
/// keeping the retail texture and the faction tint.
fn wakes(
    mut commands: Commands,
    look: Res<Look>,
    lib: Option<Res<crate::combat::Library>>,
    new: Query<(Entity, &crate::wake::Wake, &Mesh3d, &MeshMaterial3d<EffectMaterial>), Added<crate::wake::Wake>>,
    ships: Query<&crate::Ship>,
    effect: Res<Assets<EffectMaterial>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<WakeMaterial>>,
) {
    let (Some(w), Some(lib)) = (&look.wakes, lib) else { return };
    for (e, wake, ribbon, old) in &new {
        let race = ships.get(wake.ship()).map(|s| lib.classes[s.class].race.clone()).unwrap_or_default();
        let tint = crate::wake::wake_tint(&race).map_or(Vec3::ONE, Vec3::from);
        let texture = effect.get(&old.0).and_then(|m| m.base.base_color_texture.clone());
        let material = materials.add(WakeMaterial {
            base: additive_base(texture),
            extension: WakeGlow { u: WakeUniform { tint: tint.extend(w.brightness), hot: w.hot.extend(0.0), params: Vec4::new(1.0, 0.0, w.core, 0.0) }, frame: default() },
        });
        // the wake's ribbon stops drawing; its tubes draw instead
        commands.entity(e).try_remove::<MeshMaterial3d<EffectMaterial>>();
        let tube = meshes.add(crate::fx::placeholder_mesh());
        commands.spawn((
            crate::Scenario,
            WakeTube { wake: e, ribbon: ribbon.0.clone() },
            Mesh3d(tube),
            MeshMaterial3d(material),
            Transform::default(),
            Visibility::default(),
            bevy::camera::visibility::NoFrustumCulling,
            NotShadowCaster,
        ));
    }
}

/// The ribbon as three crossed ribbons along the same path: each segment's (a, b) edge pair, tilted about the trail by each
/// of `planes` (radians; their height squashed by `height`), keeping the ribbon's u across, v and fade. None
/// for a ribbon with fewer than two segments.
fn crossed_ribbons(
    pos: &[[f32; 3]],
    uv: &[[f32; 2]],
    col: &[[f32; 4]],
    planes: &[f32],
    height: f32,
) -> Option<(Vec<[f32; 3]>, Vec<[f32; 3]>, Vec<[f32; 2]>, Vec<[f32; 4]>, Vec<u32>)> {
    let n = pos.len() / 2;
    if n < 2 || uv.len() < 2 * n || col.len() < 2 * n {
        return None;
    }
    let centre = |i: usize| (Vec3::from(pos[2 * i]) + Vec3::from(pos[2 * i + 1])) * 0.5;
    let (mut p, mut nor, mut tuv, mut tcol, mut idx) = (vec![], vec![], vec![], vec![], vec![]);
    for &tilt in planes {
        let first = p.len() as u32;
        for i in 0..n {
            let (a, b) = (Vec3::from(pos[2 * i]), Vec3::from(pos[2 * i + 1]));
            let c = centre(i);
            let half = (a - b) * 0.5;
            let along = (centre((i + 1).min(n - 1)) - centre(i.saturating_sub(1))).normalize_or(Vec3::Z);
            let up = half.cross(along).normalize_or(Vec3::Y) * half.length();
            let side = half * ops::cos(tilt) + up * (ops::sin(tilt) * height);
            let normal = side.cross(along).normalize_or(Vec3::Y);
            for (end, u) in [(1.0, uv[2 * i][0]), (-1.0, uv[2 * i + 1][0])] {
                p.push((c + side * end).to_array());
                nor.push(normal.to_array());
                tuv.push([u, uv[2 * i][1]]);
                tcol.push(col[2 * i]);
            }
        }
        for i in 0..(n - 1) as u32 {
            let a = first + 2 * i;
            idx.extend([a, a + 1, a + 2, a + 1, a + 3, a + 2]);
        }
    }
    Some((p, nor, tuv, tcol, idx))
}

/// Rebuilds each tube from its wake's ribbon; drops the tube with its wake.
fn wake_tubes(
    mut commands: Commands,
    look: Res<Look>,
    mut tubes: Query<(Entity, &WakeTube, &Mesh3d, &MeshMaterial3d<WakeMaterial>, &mut Visibility)>,
    wakes: Query<Has<crate::environment::Unseen>, With<crate::wake::Wake>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<WakeMaterial>>,
) {
    let Some(w) = &look.wakes else { return };
    for (e, tube, mesh, mat, mut vis) in &mut tubes {
        let Ok(unseen) = wakes.get(tube.wake) else {
            commands.entity(e).despawn();
            continue;
        };
        vis.set_if_neq(if unseen { Visibility::Hidden } else { Visibility::Inherited });
        let built = meshes.get(&tube.ribbon).and_then(|r| match (r.attribute(Mesh::ATTRIBUTE_POSITION), r.attribute(Mesh::ATTRIBUTE_UV_0), r.attribute(Mesh::ATTRIBUTE_COLOR)) {
            (Some(VertexAttributeValues::Float32x3(p)), Some(VertexAttributeValues::Float32x2(uv)), Some(VertexAttributeValues::Float32x4(c))) => {
                crossed_ribbons(p, uv, c, &w.planes, w.height)
            }
            _ => None,
        });
        let len = built.as_ref().and_then(|b| b.2.last().map(|v| v[1])).unwrap_or(1.0);
        if let Some(mut m) = meshes.get_mut(&mesh.0) {
            let (p, nor, uv, col, idx) = built.unwrap_or_default();
            m.insert_attribute(Mesh::ATTRIBUTE_POSITION, p);
            m.insert_attribute(Mesh::ATTRIBUTE_NORMAL, nor);
            m.insert_attribute(Mesh::ATTRIBUTE_UV_0, uv);
            m.insert_attribute(Mesh::ATTRIBUTE_COLOR, col);
            m.insert_indices(Indices::U32(idx));
        }
        // The clock is the frame data's; the length changes only while the ribbon grows or shrinks, so the material is
        // written then only (a written material is prepared again by the renderer).
        set_length(&mut materials, &mat.0, len.max(0.5));
    }
}

/// Writes the ribbon's length into its material only when it differs from what the shader reads.
fn set_length(materials: &mut Assets<WakeMaterial>, handle: &Handle<WakeMaterial>, len: f32) {
    if materials.get(handle).is_some_and(|m| m.extension.u.params.x != len)
        && let Some(mut m) = materials.get_mut(handle)
    {
        m.extension.u.params.x = len;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plume_profile_parses_with_defaults_and_faction_colours() {
        let e = parse_engines(&serde_json::json!({"colors": {"Navy": [0.3, 0.6, 1.0]}, "particles": 0.3})).unwrap();
        assert_eq!(e.colors.get("Navy"), Some(&Vec3::new(0.3, 0.6, 1.0)));
        assert_eq!((e.particles, e.length, e.layers.len()), (0.3, 0.45, 2));
        assert_eq!(e.turn_differential, 0.0, "omitted: the steering differential stays off");
        let one = parse_engines(&serde_json::json!({"layers": [{"width": 0.5}]})).unwrap();
        assert_eq!(one.layers, [Layer { inner: false, width: 0.5, length: 1.0 }]);
        assert_eq!(parse_engines(&serde_json::json!({"turn_differential": 0.5})).map(|e| e.turn_differential), Some(0.5));
        assert!(parse_engines(&Value::Null).is_none() && parse_wakes(&Value::Null).is_none());
        assert_eq!(parse_wakes(&serde_json::json!({"core": 2})).map(|w| (w.core, w.height)), Some((2.0, 0.58)));
        assert_eq!(e.effects, "Engine", "jets by default; funnel smoke gets no plume");
    }

    #[test]
    fn a_zero_turn_differential_leaves_every_plume_at_the_base_thrust() {
        for (lateral, turn) in [(-1.0, 1.0), (1.0, 1.0), (-1.0, -1.0), (1.0, -1.0), (0.0, 0.8), (0.6, 0.0)] {
            assert_eq!(steered_thrust(0.7, lateral, turn, 0.0), 0.7);
        }
    }

    #[test]
    fn flying_straight_keeps_port_and_starboard_plumes_equal() {
        let (port, starboard) = (-1.0, 1.0);
        assert_eq!(steered_thrust(0.8, port, 0.0, 0.5), 0.8);
        assert_eq!(steered_thrust(0.8, starboard, 0.0, 0.5), 0.8);
        assert_eq!(lateral_share(-2.0, 2.0), -1.0);
        assert_eq!(lateral_share(2.0, 2.0), 1.0);
    }

    #[test]
    fn a_port_turn_boosts_starboard_engines_and_trims_port_engines() {
        // Positive yaw rate is a port turn: movement tests set `goal = heading + 3` as hard to port, and `heading` grows with `ang_vel`.
        let turn = turn_share(0.2, 0.2);
        assert!(turn > 0.0);
        let base = 0.8;
        let port = steered_thrust(base, -1.0, turn, 0.5);
        let starboard = steered_thrust(base, 1.0, turn, 0.5);
        assert!(starboard > base && port < base, "port {port} starboard {starboard}");
        assert!(starboard > port);
        assert!(port >= 0.0 && starboard <= 1.5);
    }

    #[test]
    fn a_starboard_turn_boosts_port_engines_and_trims_starboard_engines() {
        let turn = turn_share(-0.2, 0.2);
        assert!(turn < 0.0);
        let base = 0.8;
        let port = steered_thrust(base, -1.0, turn, 0.5);
        let starboard = steered_thrust(base, 1.0, turn, 0.5);
        assert!(port > base && starboard < base, "port {port} starboard {starboard}");
        assert!(port > starboard);
        assert!(starboard >= 0.0 && port <= 1.5);
    }

    #[test]
    fn centre_line_and_single_engine_ships_keep_their_thrust_in_a_turn() {
        assert_eq!(lateral_share(0.0, 2.0), 0.0, "a centre-line jet");
        assert_eq!(lateral_share(0.05, 2.0), 0.0, "inside the deadzone");
        assert_eq!(lateral_share(1.5, 0.1), 0.0, "the hull's farthest jet is still on the centre line");
        assert_eq!(steered_thrust(0.8, 0.0, 1.0, 0.5), 0.8);
        assert_eq!(steered_thrust(0.8, 0.0, -1.0, 0.5), 0.8);
        assert_eq!(steered_thrust(0.35, lateral_share(0.0, 0.0), 1.0, 0.5), 0.35, "single engine, low throttle");
    }

    #[test]
    fn steered_thrust_stays_in_range_at_low_and_full_throttle() {
        assert_eq!(steered_thrust(0.0, 1.0, 1.0, 0.5), 0.0);
        let low = steered_thrust(0.2, -1.0, 1.0, 0.5);
        assert!(low > 0.0 && low < 0.2, "trimmed at low throttle: {low}");
        let full = steered_thrust(1.0, 1.0, 1.0, 0.5);
        assert!((full - 1.5).abs() < 1e-6, "boosted at full throttle: {full}");
        assert_eq!(steered_thrust(1.0, -1.0, 1.0, 2.0), 0.0, "never negative");
    }

    #[test]
    fn a_wake_ribbon_becomes_three_crossed_ribbons_along_the_same_path() {
        // two segments, each 2 wide across x, one unit apart along z
        let pos = [[1.0, 0.0, 0.0], [-1.0, 0.0, 0.0], [1.0, 0.0, 1.0], [-1.0, 0.0, 1.0]];
        let uv = [[0.0, 0.0], [1.0, 0.0], [0.0, 0.5], [1.0, 0.5]];
        let col = [[0.5, 0.5, 0.5, 1.0]; 4];
        let planes = parse_wakes(&serde_json::json!({})).unwrap().planes;
        assert!(crossed_ribbons(&pos[..2], &uv[..2], &col[..2], &planes, 1.0).is_none(), "one segment draws nothing");
        let (p, nor, tuv, tcol, idx) = crossed_ribbons(&pos, &uv, &col, &planes, 0.5).unwrap();
        assert_eq!(p.len(), 3 * 4);
        assert!(idx.iter().all(|&i| (i as usize) < p.len()) && idx.len() == 3 * 6);
        assert_eq!(&p[..4], &pos[..], "the first is the retail ribbon itself");
        let tallest = p.iter().map(|v| v[1].abs()).fold(0.0, f32::max);
        assert!((tallest - 0.5 * ops::sin(60f32.to_radians())).abs() < 1e-3, "tilted 60 degrees, squashed by half: {tallest}");
        let flat = crossed_ribbons(&pos, &uv, &col, &[0.0], 1.0).unwrap();
        assert_eq!(flat.0, pos.to_vec(), "planes [0]: just the retail ribbon");
        assert!(nor.iter().all(|n| (Vec3::from(*n).length() - 1.0).abs() < 1e-3));
        assert_eq!((tuv[0], tuv[1], tuv[2][1], tcol[0][0]), ([0.0, 0.0], [1.0, 0.0], 0.5, 0.5), "keeps the ribbon's u, v and fade");
    }

    #[test]
    fn an_unchanged_wake_length_leaves_the_material_alone_and_a_new_one_reaches_the_shader() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default())).init_asset::<Shader>().init_asset::<StandardMaterial>().init_asset::<WakeMaterial>();
        let h = app.world_mut().resource_mut::<Assets<WakeMaterial>>().add(WakeMaterial { base: default(), extension: default() });
        let modified = |app: &mut App| {
            app.update();
            let msgs = app.world_mut().resource_mut::<Messages<AssetEvent<WakeMaterial>>>();
            msgs.iter_current_update_messages().filter(|e| matches!(e, AssetEvent::Modified { .. })).count()
        };
        modified(&mut app);
        for _ in 0..3 {
            set_length(&mut app.world_mut().resource_mut::<Assets<WakeMaterial>>(), &h, 0.0);
            assert_eq!(modified(&mut app), 0, "an unchanged length is not a write");
        }
        set_length(&mut app.world_mut().resource_mut::<Assets<WakeMaterial>>(), &h, 3.5);
        assert_eq!(modified(&mut app), 1);
        assert_eq!(app.world().resource::<Assets<WakeMaterial>>().get(&h).unwrap().extension.u.params.x, 3.5);
    }

    #[test]
    fn a_plume_grows_with_thrust_and_trails_astern() {
        let p = Plume { length: 10.0, width: 1.0, thrust: 0.0, clock: 0.0, seed: 0.0, shown: 0.0, lateral: 0.0 };
        assert!(plume_scale(&p, 0.0).z < plume_scale(&p, 1.0).z);
        assert_eq!(plume_scale(&p, 1.0), Vec3::new(1.0, 1.0, 10.0), "no flicker at clock 0 and seed 0");
        let m = plume_mesh();
        let Some(VertexAttributeValues::Float32x3(pos)) = m.attribute(Mesh::ATTRIBUTE_POSITION) else { panic!() };
        assert!(pos.iter().all(|p| (0.0..=1.0).contains(&p[2])), "the unit plume runs from the nozzle (z 0) astern (z 1)");
        assert!(m.indices().unwrap().iter().all(|i| i < pos.len()));
    }

    fn depth_writing_descriptor() -> RenderPipelineDescriptor {
        use bevy::render::render_resource::{CompareFunction, DepthStencilState, TextureFormat};
        RenderPipelineDescriptor {
            depth_stencil: Some(DepthStencilState {
                format: TextureFormat::Depth32Float,
                depth_write_enabled: Some(true),
                depth_compare: Some(CompareFunction::GreaterEqual),
                stencil: default(),
                bias: default(),
            }),
            ..default()
        }
    }

    #[test]
    fn plume_glow_specialize_disables_depth_writes() {
        let mut descriptor = depth_writing_descriptor();
        additive_glow(&mut descriptor);
        assert_eq!(descriptor.depth_stencil.as_ref().and_then(|d| d.depth_write_enabled), Some(false), "PlumeGlow::specialize");
        let mut wake = depth_writing_descriptor();
        additive_glow(&mut wake);
        assert_eq!(wake.depth_stencil.as_ref().and_then(|d| d.depth_write_enabled), Some(false), "WakeGlow::specialize");
    }

    fn plume_app() -> (App, Entity) {
        use bevy::time::TimeUpdateStrategy;
        use std::time::Duration;
        let mut class = crate::fixed_tests::synthetic_class();
        class.length = 20.0;
        class.race = "Navy".into();
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Shader>()
            .init_asset::<Mesh>()
            .init_asset::<StandardMaterial>()
            .init_asset::<PlumeMaterial>()
            .insert_resource(Look::parse(&serde_json::json!({"engines": {"length": 0.36, "width": 0.038}})))
            .insert_resource(crate::data::Library { classes: vec![class], guns: default(), bullets: default(), names: default(), clips: default() })
            .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::ZERO))
            .add_systems(Update, (plumes, plume_motion).chain());
        let ship = app.world_mut().spawn((crate::Ship::new(0, crate::Side::Player), Transform::default())).id();
        let engine = app.world_mut().spawn((crate::combat::Engine::jet("NavyEngine_Heavy", 0.0), crate::fx::Fx::stub(true), Transform::default(), ChildOf(ship))).id();
        app.update();
        // `plumes` does not insert Visibility; the real app's Mesh3d required components do. plume_motion queries it.
        if let Some(children) = app.world().get::<Children>(engine) {
            let ids: Vec<Entity> = children.iter().collect();
            for child in ids {
                app.world_mut().entity_mut(child).insert(Visibility::Inherited);
            }
        }
        (app, engine)
    }

    fn plume_lengths(app: &App, engine: Entity) -> Vec<(f32, f32, f32)> {
        let children = app.world().get::<Children>(engine).expect("plumes spawn on the engine");
        children
            .iter()
            .map(|child| {
                let mat = app.world().get::<MeshMaterial3d<PlumeMaterial>>(child).expect("plume material");
                let z = app.world().resource::<Assets<PlumeMaterial>>().get(&mat.0).unwrap().extension.u.params.z;
                let plume = app.world().get::<Plume>(child).unwrap();
                let scale = app.world().get::<Transform>(child).unwrap().scale.z;
                (z, plume_length(plume, plume.thrust), scale)
            })
            .collect()
    }

    #[test]
    fn plume_params_z_carries_the_cone_world_length_at_creation_and_after_motion() {
        use bevy::time::TimeUpdateStrategy;
        use std::time::Duration;
        let (mut app, engine) = plume_app();
        let created = plume_lengths(&app, engine);
        assert_eq!(created.len(), 2, "outer flame and inner core");
        for (z, want, _) in &created {
            assert!((z - want).abs() < 1e-4, "creation params.z {z} should be the idle world length {want}");
        }
        app.world_mut().get_mut::<crate::combat::Engine>(engine).unwrap().set_thrust(1.0);
        app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs(1)));
        app.update();
        let moved = plume_lengths(&app, engine);
        for (z, want, scale) in &moved {
            assert!(*scale > 1e-3, "the cone has grown");
            assert!((z - want).abs() < 1e-4, "after plume_motion params.z {z} should be the cone's world length {want}");
        }
        assert!(moved[0].0 > created[0].0 && moved[1].0 > created[1].0, "both layers lengthen with thrust");
        assert!(moved[1].0 < moved[0].0, "the inner core stays the shorter cone");
        // at a steady thrust the cone flickers on, but the material is left alone (a write uploads it again)
        for _ in 0..40 {
            app.update();
        }
        let moved = plume_lengths(&app, engine);
        app.world_mut().resource_mut::<Messages<AssetEvent<PlumeMaterial>>>().clear();
        app.update();
        app.update();
        let steady = plume_lengths(&app, engine);
        assert!(steady.iter().zip(&moved).all(|(a, b)| a.0 == b.0 && a.2 != b.2), "the scale flickers, params.z does not");
        let mut events = app.world_mut().resource_mut::<Messages<AssetEvent<PlumeMaterial>>>();
        assert!(!events.drain().any(|e| matches!(e, AssetEvent::Modified { .. })), "no material is written at a steady thrust");
    }

    #[test]
    fn world_spaced_plume_noise_keeps_the_old_look_at_the_reference_length() {
        // The shader spaces noise and diamonds by params.z. These factors match the old UV frequencies at a 19.2-unit cone.
        let span: f32 = 19.2;
        assert!((span * 0.26 - 5.0).abs() < 0.02);
        assert!((span * 0.57 - 11.0).abs() < 0.15);
        assert!((span * 1.2 - 23.0).abs() < 0.1);
        assert!((span * 1.8 - 34.0).abs() < 0.6);
    }

    fn show_plumes(app: &mut App, engine: Entity) {
        if let Some(children) = app.world().get::<Children>(engine) {
            let ids: Vec<Entity> = children.iter().collect();
            for child in ids {
                app.world_mut().entity_mut(child).insert(Visibility::Inherited);
            }
        }
    }

    fn plume_laterals(app: &App, engine: Entity) -> Vec<f32> {
        let children = app.world().get::<Children>(engine).expect("plumes spawn on the engine");
        children.iter().map(|child| app.world().get::<Plume>(child).unwrap().lateral).collect()
    }

    #[test]
    fn spawned_plumes_store_lateral_and_a_port_turn_lengthens_the_starboard_shader_cone() {
        use bevy::time::TimeUpdateStrategy;
        use std::time::Duration;
        let mut class = crate::fixed_tests::synthetic_class();
        class.length = 20.0;
        class.race = "Navy".into();
        class.engines = vec![
            (Vec3::new(-2.0, 0.0, 0.0), Quat::IDENTITY, "NavyEngine_Heavy".into(), None),
            (Vec3::new(2.0, 0.0, 0.0), Quat::IDENTITY, "NavyEngine_Heavy".into(), None),
            (Vec3::ZERO, Quat::IDENTITY, "NavyEngine_Heavy".into(), None),
        ];
        let rate = full_rudder_rate(&class.phys);
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Shader>()
            .init_asset::<Mesh>()
            .init_asset::<StandardMaterial>()
            .init_asset::<PlumeMaterial>()
            .insert_resource(Look::parse(&serde_json::json!({"engines": {"length": 0.36, "width": 0.038, "turn_differential": 0.5}})))
            .insert_resource(crate::data::Library { classes: vec![class], guns: default(), bullets: default(), names: default(), clips: default() })
            .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::ZERO))
            .add_systems(Update, (plumes, plume_motion).chain());
        let ship = app.world_mut().spawn((crate::Ship::new(0, crate::Side::Player), Transform::default())).id();
        let jet = |app: &mut App, x: f32| {
            app.world_mut().spawn((crate::combat::Engine::jet("NavyEngine_Heavy", 1.0), crate::fx::Fx::stub(true), Transform::from_xyz(x, 0.0, 0.0), ChildOf(ship))).id()
        };
        let port = jet(&mut app, -2.0);
        let starboard = jet(&mut app, 2.0);
        let centre = jet(&mut app, 0.0);
        app.update();
        show_plumes(&mut app, port);
        show_plumes(&mut app, starboard);
        show_plumes(&mut app, centre);
        assert!(plume_laterals(&app, port).iter().all(|&l| (l + 1.0).abs() < 1e-6), "port jets store lateral -1");
        assert!(plume_laterals(&app, starboard).iter().all(|&l| (l - 1.0).abs() < 1e-6), "starboard jets store lateral +1");
        assert!(plume_laterals(&app, centre).iter().all(|&l| l == 0.0), "a centre-line jet stores lateral 0");

        app.world_mut().get_mut::<crate::Ship>(ship).unwrap().ang_vel = rate;
        app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs(1)));
        app.update();
        let outer_z = |app: &App, engine: Entity| plume_lengths(app, engine)[0].0;
        let (port_z, starboard_z, centre_z) = (outer_z(&app, port), outer_z(&app, starboard), outer_z(&app, centre));
        assert!(starboard_z > centre_z && centre_z > port_z, "port turn: starboard {starboard_z} centre {centre_z} port {port_z}");
        for engine in [port, starboard, centre] {
            for (z, want, _) in plume_lengths(&app, engine) {
                assert!((z - want).abs() < 1e-4, "steered params.z {z} should still be the cone's world length {want}");
            }
        }
    }
}
