//! Not retail: burst particles of the render profile (part of render/mod.rs's look), drawn on top of the retail effects.
//! When a retail effect starts whose name contains a rule's `match` (`bursts.effects`: muzzle flashes, impacts,
//! explosions), the rule's parts are thrown from the effect's pose: a flash, sparks, embers, a fireball, a shockwave ring,
//! smoke; a rule with `every` keeps throwing them while the effect lives (fires on a burning ship). A `flame` replaces
//! the source's drawing with a continuous flame anchored to its transform. `shake` jolts the
//! camera. A hull struck by a shell glows where it was scarred and cools (`bursts.scorch`), and specks of ether dust
//! drift around the camera (`bursts.motes`). The jolt also flares the colour fringing (`camera.aberration_pulse`). Particles move on rails (launched, slowed by drag, smoke rising), so the
//! CPU only places camera-facing quads each frame: every glowing kind in one additive mesh (`shaders/burst.wesl`), the
//! smoke in one blended mesh sorted far to near (`shaders/smoke.wesl`). See `quad` for the vertex contract.

use bevy::math::ops;
use bevy::mesh::MeshVertexBufferLayoutRef;
use bevy::pbr::{ExtendedMaterial, MaterialExtension, MaterialExtensionKey, MaterialExtensionPipeline};
use bevy::post_process::effect_stack::ChromaticAberration;
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, RenderPipelineDescriptor, ShaderType, SpecializedMeshPipelineError};
use bevy::shader::ShaderRef;
use serde_json::Value;

use super::batch::QuadBatch;
use super::{Look, num, rgb};
use crate::fx::{EffectStarted, Fx, FxLib, HiddenFx};

pub const SHADER: &str = "shaders/burst.wesl";
pub const SMOKE_SHADER: &str = "shaders/smoke.wesl";

/// Most particles alive at once; the oldest give way.
const CAP: usize = 12000;

/// Share of the sky's shadow-side colour the smoke takes as its shade. Engine choice, not the original's.
const SMOKE_SHADE: f32 = 0.35;
/// How fast the camera jolt dies down, per second (the jolt is scaled by `1 - dt * this` each frame). Engine choice, not the original's.
const SHAKE_DECAY: f32 = 4.0;
/// Camera jolt: angular rates (rad/s) of the four sine waves that make the offset wobble. Engine choice, not the original's.
const SHAKE_RATES: [f32; 4] = [37.0, 23.0, 31.0, 29.0];
/// Camera jolt: world units of offset per unit of a rule's `shake`. Engine choice, not the original's.
const SHAKE_AMPLITUDE: f32 = 0.35;
/// Camera jolt: distance (world units) at which a blast's `shake` is halved. Engine choice, not the original's.
const SHAKE_FALLOFF_DISTANCE: f32 = 150.0;
/// Most jolt that flares the colour fringing; stronger shake does not fringe more. Engine choice, not the original's.
const ABERRATION_JOLT_MAX: f32 = 2.0;
/// Smoke from a flame source starts this fraction of the flame's height above its anchor. Engine choice, not the original's.
const SMOKE_FLAME_LIFT: f32 = 0.8;
/// Ether dust: modulus of the cheap per-mote hash (a prime, so motes do not line up). Engine choice, not the original's.
const MOTE_HASH_MODULUS: u32 = 10007;
/// Ether dust: radius of the fade-out around the lens, as a fraction of the box's half size. Engine choice, not the original's.
const MOTE_NEAR_FRACTION: f32 = 0.08;
// Tuning that is the engine's own, not read from the original. All PROVISIONAL.
/// A flame source's width and height (game units) and brightness when the profile leaves them out.
const FLAME_WIDTH: f32 = 3.0;
const FLAME_HEIGHT: f32 = 5.0;
const FLAME_BRIGHTNESS: f32 = 2.0;
/// Each part's launch speed is the kind's times a random share of this range (minimum plus span)...
const SPEED_JITTER_MIN: f32 = 0.6;
const SPEED_JITTER_SPAN: f32 = 0.8;
/// ...its life the kind's times a share of this range...
const LIFE_JITTER_MIN: f32 = 0.7;
const LIFE_JITTER_SPAN: f32 = 0.6;
/// ...and its size the kind's times a share of this one.
const SIZE_JITTER_MIN: f32 = 0.75;
const SIZE_JITTER_SPAN: f32 = 0.5;
/// A flash grows from this share of its size by this much over its life.
const FLASH_GROW_FROM: f32 = 0.6;
const FLASH_GROW_BY: f32 = 0.8;
/// A fireball swells quickly (rate: per share of its life) from this share of its size by this much.
const FIREBALL_GROW_FROM: f32 = 0.4;
const FIREBALL_GROW_BY: f32 = 1.1;
const FIREBALL_GROW_RATE: f32 = 4.0;
/// A smoke puff grows with the square root of its age, from this share of its size by this much.
const SMOKE_GROW_FROM: f32 = 0.5;
const SMOKE_GROW_BY: f32 = 1.8;
/// A scorch mark shrinks by this share of its size over its life.
const SCORCH_SHRINK: f32 = 0.3;
/// A spark's streak is this many seconds of its flight long, plus its size.
const SPARK_TAIL_SECONDS: f32 = 0.04;
/// A splinter's and a fibre's width as a share of its length.
const SPLINTER_WIDTH: f32 = 0.35;
const FIBER_WIDTH: f32 = 0.28;
/// How far a billboard particle is pushed toward the camera, as a share of its size, so it does not cut into what it lights.
const BILLBOARD_PUSH: f32 = 0.3;
/// How far a flame's billboard is pushed toward the camera (game units), so a base on the hit surface does not clip into it.
const FLAME_DEPTH_BIAS: f32 = 0.25;
/// A scorch mark sits this far off the hull along its normal (game units), and its size is the kind's times a share of this range of the hit's size.
const SCORCH_LIFT: f32 = 0.05;
const SCORCH_SIZE_MIN: f32 = 0.6;
const SCORCH_SIZE_SPAN: f32 = 0.4;

/// What a particle is drawn as; the shader gets it as `uv.x / 4`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Flash = 0,
    Spark = 1,
    Ember = 2,
    Fireball = 3,
    Ring = 4,
    Scorch = 5,
    Mote = 6,
    Smoke = 7,
    Flame = 8,
    Splinter = 9,
    Fiber = 10,
}

impl Kind {
    fn is_blended(self) -> bool {
        matches!(self, Self::Smoke | Self::Splinter | Self::Fiber)
    }

    fn is_impact_debris(self) -> bool {
        matches!(self, Self::Spark | Self::Ember | Self::Smoke | Self::Splinter | Self::Fiber)
    }
}

/// One part of a rule: how many particles, their colour (linear), size (world units), life (seconds), launch speed,
/// spread (half-angle of the cone about the effect's forward, degrees; 180 all round), drag (1/s), rise (units/s up).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Part {
    pub count: u32,
    pub color: Vec3,
    pub size: f32,
    pub seconds: f32,
    pub speed: f32,
    pub spread: f32,
    pub drag: f32,
    pub rise: f32,
}

fn part(v: &Value, d: Part) -> Option<Part> {
    v.is_object().then(|| Part {
        count: num(&v["count"], d.count as f32).max(0.0) as u32,
        color: rgb(&v["color"]).unwrap_or(d.color),
        size: num(&v["size"], d.size),
        seconds: num(&v["seconds"], d.seconds).max(0.01),
        speed: num(&v["speed"], d.speed),
        spread: num(&v["spread"], d.spread).to_radians(),
        drag: num(&v["drag"], d.drag).max(0.0),
        rise: num(&v["rise"], d.rise),
    })
}

/// The parts a rule throws, by kind.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Rule {
    pub matching: super::kit::Names,
    pub parts: Vec<(Kind, Part)>,
    flame: Option<FlameSource>,
    /// A material match takes over debris, but leaves the weapon's flash and other parts alone.
    surface_debris: bool,
    /// Seconds between throws while the effect lives; 0 = once, when it starts.
    pub every: f32,
    /// Camera jolt, fading with distance.
    pub shake: f32,
}

/// A continuous flame at the effect's own origin, independent of the detached smoke and embers.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub(super) struct FlameSource {
    width: f32,
    height: f32,
    brightness: f32,
}

impl FlameSource {
    pub(super) fn parse(v: &Value) -> Option<Self> {
        let width = num(&v["width"], FLAME_WIDTH);
        let height = num(&v["height"], FLAME_HEIGHT);
        let brightness = num(&v["brightness"], FLAME_BRIGHTNESS);
        (v.is_object() && width > 0.0 && height > 0.0 && brightness > 0.0).then_some(Self { width, height, brightness })
    }

    /// Fire strength already drives the retail emitter rate. Shrink both the flame footprint and its light when it weakens.
    pub(super) fn strength(fx: &Fx) -> f32 {
        if fx.emitting { fx.rate_scale.clamp(0.0, 1.0) } else { 0.0 }
    }
}

#[derive(Clone, Debug, PartialEq)]
struct SurfaceDebris {
    matching: Vec<String>,
    parts: Vec<(Kind, Part)>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Bursts {
    pub rules: Vec<Rule>,
    impact_materials: Vec<SurfaceDebris>,
    /// Glow left where a shell scars a hull.
    pub scorch: Option<Part>,
    /// Ether dust around the camera: `count` specks within `speed` units (the box's half size), drifting.
    pub motes: Option<Part>,
}

const KINDS: [(&str, Kind); 9] = [
    ("flash", Kind::Flash),
    ("sparks", Kind::Spark),
    ("embers", Kind::Ember),
    ("fireball", Kind::Fireball),
    ("ring", Kind::Ring),
    ("smoke", Kind::Smoke),
    ("scorch", Kind::Scorch),
    ("splinters", Kind::Splinter),
    ("fibers", Kind::Fiber),
];

fn defaults(kind: Kind) -> Part {
    let p = Part { count: 1, color: Vec3::new(1.0, 0.7, 0.4), size: 1.0, seconds: 0.5, speed: 0.0, spread: 180.0, drag: 0.0, rise: 0.0 };
    match kind {
        Kind::Flash => Part { seconds: 0.12, size: 3.0, ..p },
        Kind::Spark => Part { count: 16, size: 0.08, seconds: 0.5, speed: 25.0, spread: 50.0, drag: 3.0, ..p },
        Kind::Ember => Part { count: 8, size: 0.25, seconds: 1.6, speed: 6.0, drag: 1.5, rise: 0.8, ..p },
        Kind::Fireball => Part { count: 6, size: 3.0, seconds: 0.9, speed: 4.0, drag: 3.0, ..p },
        Kind::Ring => Part { size: 0.5, seconds: 0.7, speed: 30.0, drag: 2.0, ..p },
        Kind::Smoke => Part { count: 6, color: Vec3::splat(0.45), size: 1.5, seconds: 2.5, speed: 3.0, spread: 40.0, drag: 1.5, rise: 0.6 },
        Kind::Scorch => Part { color: Vec3::new(1.0, 0.35, 0.08), size: 1.0, seconds: 6.0, ..p },
        Kind::Mote => Part { count: 300, color: Vec3::new(0.6, 0.7, 1.0), size: 0.12, seconds: 1.0, speed: 120.0, ..p },
        Kind::Flame => unreachable!("a flame is not a particle part"),
        Kind::Splinter => Part { count: 10, color: Vec3::new(0.72, 0.45, 0.21), size: 0.55, seconds: 0.65, speed: 16.0, spread: 66.0, drag: 2.2, ..p },
        Kind::Fiber => Part { count: 8, color: Vec3::new(0.84, 0.81, 0.72), size: 0.65, seconds: 0.95, speed: 10.0, spread: 75.0, drag: 3.6, rise: 0.3 },
    }
}

pub fn parse(v: &Value) -> Option<Bursts> {
    v.is_object().then(|| Bursts {
        rules: v["effects"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|r| {
                let matching = super::kit::Names::parse(&r["match"]);
                (!matching.is_empty()).then(|| Rule {
                    matching,
                    parts: KINDS.iter().filter_map(|&(key, kind)| Some((kind, part(&r[key], defaults(kind))?))).collect(),
                    flame: FlameSource::parse(&r["flame"]),
                    surface_debris: r["surface_debris"].as_bool().unwrap_or(false),
                    every: num(&r["every"], 0.0),
                    shake: num(&r["shake"], 0.0),
                })
            })
            .collect(),
        impact_materials: v["impact_materials"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|r| {
                let matching = super::names(&r["match"], &[]);
                (!matching.is_empty()).then(|| SurfaceDebris {
                    matching,
                    parts: KINDS.iter().filter(|(_, k)| k.is_impact_debris()).filter_map(|&(key, kind)| Some((kind, part(&r[key], defaults(kind))?))).collect(),
                })
            })
            .collect(),
        scorch: part(&v["scorch"], defaults(Kind::Scorch)),
        motes: part(&v["motes"], defaults(Kind::Mote)),
    })
}

impl Bursts {
    fn surface_debris(&self, rule: &Rule, material: Option<&str>) -> Option<&[(Kind, Part)]> {
        let material = material.filter(|_| rule.surface_debris)?;
        self.impact_materials.iter().find(|r| r.matching.iter().any(|key| key.eq_ignore_ascii_case(material))).map(|r| r.parts.as_slice())
    }

    pub fn rule(&self, effect: &str) -> Option<usize> {
        super::kit::first(&self.rules, effect, |r| &r.matching)
    }
}

/// A particle on rails: launched from `from` at `vel`, slowed by `drag`, drifting up at `rise`; on a ship (`host`) its
/// launch point rides along with the hull.
#[derive(Clone, Copy, Debug)]
pub struct Particle {
    pub kind: Kind,
    pub born: f32,
    pub life: f32,
    pub from: Vec3,
    pub vel: Vec3,
    pub drag: f32,
    pub rise: f32,
    pub size: f32,
    pub color: Vec3,
    pub seed: u32,
    pub host: Option<Entity>,
}

impl Particle {
    /// Offset from the launch point after `t` seconds, and the velocity then.
    pub fn motion(&self, t: f32) -> (Vec3, Vec3) {
        let (travel, slow) = if self.drag > 1e-4 { ((1.0 - ops::exp(-self.drag * t)) / self.drag, ops::exp(-self.drag * t)) } else { (t, 1.0) };
        (self.vel * travel + Vec3::Y * self.rise * t, self.vel * slow + Vec3::Y * self.rise)
    }
}

/// Every live particle; tracers add their smoke here too.
#[derive(Resource, Default)]
pub struct Particles {
    pub list: Vec<Particle>,
    seed: u32,
    /// Camera jolt left, decaying.
    pub shake: f32,
}

impl Particles {
    fn next(&mut self) -> f32 {
        self.seed = self.seed.wrapping_mul(1664525).wrapping_add(1013904223);
        (self.seed >> 8) as f32 / (1u32 << 24) as f32
    }

    /// A direction within `spread` of `forward`.
    fn direction(&mut self, forward: Vec3, spread: f32) -> Vec3 {
        let cos = 1.0 - (1.0 - ops::cos(spread.min(std::f32::consts::PI))) * self.next();
        let sin = (1.0 - cos * cos).max(0.0).sqrt();
        let a = self.next() * std::f32::consts::TAU;
        let (x, y) = forward.any_orthonormal_pair();
        forward * cos + (x * ops::cos(a) + y * ops::sin(a)) * sin
    }

    /// Throws one part at `at` (world, or ship-local when `host`), facing `forward`.
    pub fn throw(&mut self, kind: Kind, p: &Part, at: Vec3, forward: Vec3, now: f32, host: Option<Entity>) {
        for _ in 0..p.count {
            let dir = self.direction(forward.normalize_or(Vec3::NEG_Z), p.spread);
            let jitter = SPEED_JITTER_MIN + SPEED_JITTER_SPAN * self.next();
            let seed = (self.next() * 63.0) as u32;
            let (life, size) = (p.seconds * (LIFE_JITTER_MIN + LIFE_JITTER_SPAN * self.next()), p.size * (SIZE_JITTER_MIN + SIZE_JITTER_SPAN * self.next()));
            self.list.push(Particle { kind, born: now, life, from: at, vel: dir * p.speed * jitter, drag: p.drag, rise: p.rise, size, color: p.color, seed, host });
        }
        if self.list.len() > CAP {
            let extra = self.list.len() - CAP;
            self.list.drain(..extra);
        }
    }
}

#[derive(Clone, Copy, Default, Debug, ShaderType)]
pub struct BurstUniform {
    /// Unused: the clock is the frame data's (`frame.rs`). Kept so a glow shader has a uniform of its own to grow into.
    pub params: Vec4,
}

#[derive(Asset, AsBindGroup, TypePath, Clone, Default)]
pub struct BurstGlow {
    #[uniform(100)]
    pub u: BurstUniform,
    /// The frame data (`frame.rs`) at `@binding(99)`.
    #[storage(99, read_only)]
    pub frame: super::frame::FrameBinding,
}

impl MaterialExtension for BurstGlow {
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

pub type BurstMaterial = ExtendedMaterial<StandardMaterial, BurstGlow>;

#[derive(Clone, Copy, Default, Debug, ShaderType)]
pub struct SmokeUniform {
    /// rgb: the shadowed side's colour (the sky's, from the ambient light); the sun and the clock are the frame data's (`frame.rs`)
    pub shade: Vec4,
}

#[derive(Asset, AsBindGroup, TypePath, Clone, Default)]
pub struct SmokeShade {
    #[uniform(100)]
    pub u: SmokeUniform,
    /// The frame data (`frame.rs`) at `@binding(99)`.
    #[storage(99, read_only)]
    pub frame: super::frame::FrameBinding,
}

impl MaterialExtension for SmokeShade {
    fn fragment_shader() -> ShaderRef {
        SMOKE_SHADER.into()
    }
}

pub type SmokeMaterial = ExtendedMaterial<StandardMaterial, SmokeShade>;

pub fn plugin(app: &mut App, look: &Look) {
    if look.bursts.is_some() {
        app.init_resource::<Particles>()
            .add_plugins((MaterialPlugin::<BurstMaterial>::default(), MaterialPlugin::<SmokeMaterial>::default()))
            .add_systems(Update, (start, emitters, scorch, draw).chain())
            .add_systems(PreUpdate, unshake)
            .add_systems(PostUpdate, shake.before(bevy::transform::TransformSystems::Propagate));
    }
    if look.aberration > 0.0 || look.aberration_pulse > 0.0 {
        app.add_systems(Update, aberration);
    }
}

/// A retail effect that keeps throwing its rule's parts while it lives.
#[derive(Component)]
struct Emitter {
    rule: usize,
    next: f32,
}

/// Retail effects starting now throw their rule's parts: along the message's `forward` (a muzzle flash blows along its shot, an
/// impact about the surface it struck).
#[expect(clippy::too_many_arguments, reason = "a Bevy system: one parameter per query or resource it uses")]
fn start(
    mut commands: Commands,
    time: Res<Time>,
    look: Res<Look>,
    lib: Option<Res<FxLib>>,
    mut parts: ResMut<Particles>,
    mut started: MessageReader<EffectStarted>,
    cams: Query<&GlobalTransform, With<Camera3d>>,
    effects: Query<&Fx>,
    mut names: Local<Vec<String>>,
) {
    let (Some(b), Some(lib)) = (&look.bursts, lib) else { return };
    if names.is_empty() {
        let mut all: Vec<(&str, usize)> = lib.names().collect();
        all.sort_by_key(|(_, i)| *i);
        *names = vec![String::new(); all.last().map_or(0, |(_, i)| i + 1)];
        for (n, i) in all {
            names[i] = n.to_string();
        }
    }
    let now = time.elapsed_secs();
    let eye = cams.iter().next().map(|c| c.translation());
    for m in started.read() {
        let Some(name) = names.get(m.effect) else { continue };
        let Some(r) = b.rule(name) else { continue };
        let rule = &b.rules[r];
        let scale = effects.get(m.entity).map_or(1.0, |fx| FlameSource::strength(fx).sqrt());
        let debris = b.surface_debris(rule, m.material);
        throw_parts(&mut parts, rule, m.at, m.forward, now, scale, debris);
        if debris.is_some() {
            // The profile supplies both the weapon flash and the material debris. Don't layer the retail impact sprite over them.
            commands.entity(m.entity).try_insert(HiddenFx);
        }
        if let Some(flame) = rule.flame {
            // Only replace the drawing when this shader block is active. The original effect still controls the lifetime.
            commands.entity(m.entity).try_insert((flame, HiddenFx));
        }
        if rule.shake > 0.0 {
            let d = eye.map_or(0.0, |c| c.distance(m.at));
            parts.shake = parts.shake.max(rule.shake / (1.0 + d / SHAKE_FALLOFF_DISTANCE));
        }
        if rule.every > 0.0 {
            commands.entity(m.entity).try_insert(Emitter { rule: r, next: now + rule.every });
        }
    }
}

/// A weak emitter (a funnel at a crawl, a dying fire) throws at least this often relative to full rate. Engine choice, PROVISIONAL.
const EVERY_SLOWEST: f32 = 0.2;

/// Effects with `every` keep throwing while they emit, more sparsely as their emission rate drops (an exhaust's follows the
/// ship's speed, a fire's its strength), as the retail particles thin.
fn emitters(time: Res<Time>, look: Res<Look>, mut parts: ResMut<Particles>, mut fx: Query<(&mut Emitter, &Fx, &GlobalTransform), Without<crate::environment::Unseen>>) {
    let Some(b) = &look.bursts else { return };
    let now = time.elapsed_secs();
    for (mut em, f, gt) in &mut fx {
        if now < em.next {
            continue;
        }
        let rule = &b.rules[em.rule];
        let strength = FlameSource::strength(f);
        em.next = now + rule.every / strength.max(EVERY_SLOWEST);
        if !f.emitting {
            continue;
        }
        throw_parts(&mut parts, rule, gt.translation(), Vec3::Y, now, strength.sqrt(), None);
    }
}

fn throw_parts(parts: &mut Particles, rule: &Rule, at: Vec3, forward: Vec3, now: f32, scale: f32, debris: Option<&[(Kind, Part)]>) {
    for (kind, p) in &rule.parts {
        if debris.is_some() && kind.is_impact_debris() {
            continue;
        }
        let lift = if *kind == Kind::Smoke { rule.flame.map_or(0.0, |f| f.height * SMOKE_FLAME_LIFT * scale) } else { 0.0 };
        parts.throw(*kind, p, at + Vec3::Y * lift, forward, now, None);
    }
    for (kind, p) in debris.into_iter().flatten() {
        parts.throw(*kind, p, at, forward, now, None);
    }
}

/// Where a shell scars a hull, the hull glows and cools.
fn scorch(time: Res<Time>, look: Res<Look>, mut parts: ResMut<Particles>, mut scars: MessageReader<crate::decals::Scar>) {
    let Some(p) = look.bursts.as_ref().and_then(|b| b.scorch) else {
        scars.clear();
        return;
    };
    for s in scars.read().filter(|s| !s.scattered) {
        let p = Part { size: p.size * (SCORCH_SIZE_MIN + SCORCH_SIZE_SPAN * s.size as f32), speed: 0.0, ..p };
        parts.throw(Kind::Scorch, &p, s.local - s.dir * SCORCH_LIFT, -s.dir, time.elapsed_secs(), Some(s.owner));
    }
}

/// The two meshes the particles are drawn into.
#[derive(Component)]
struct Glows;
#[derive(Component)]
struct Smokes;

/// The batches the two meshes are built through, kept between frames.
struct Batches {
    glow: QuadBatch,
    smoke: QuadBatch,
}

impl Default for Batches {
    fn default() -> Self {
        Self { glow: QuadBatch::with_normals(), smoke: QuadBatch::with_normals() }
    }
}

/// One quad: `centre` with half extents `a` and `b`. Vertex contract: uv.x = kind * 4 + u (0..1 across the quad),
/// uv.y = seed * 2 + v (seed 0..63, v 0..1), colour rgb the particle's, a its age as a share of its life.
#[expect(clippy::too_many_arguments, reason = "one quad's vertices: corners, normal, colour, age and seed, all per call")]
fn quad(batch: &mut QuadBatch, kind: Kind, centre: Vec3, a: Vec3, b: Vec3, normal: Vec3, color: Vec3, age: f32, seed: u32) {
    let (u, v) = (kind as u32 as f32 * 4.0, seed as f32 * 2.0);
    batch.quad(centre, a, b, normal, Rect::new(u, v, u + 1.0, v + 1.0), color.extend(age).to_array());
}

/// The quad a live particle is drawn as, `t` seconds old: flashes, embers, fireballs, scorches, motes and smoke face
/// the camera and grow as the kind does; sparks stretch along their flight; rings lie flat and spread.
fn place(b: &mut QuadBatch, p: &Particle, at: Vec3, t: f32, cam: &GlobalTransform) {
    let age = (t / p.life).clamp(0.0, 1.0);
    let (offset, vel) = p.motion(t);
    let centre = at + offset;
    let (right, up, back) = (cam.right().as_vec3(), cam.up().as_vec3(), cam.back().as_vec3());
    let grow = match p.kind {
        Kind::Flash => FLASH_GROW_FROM + FLASH_GROW_BY * age,
        Kind::Fireball => FIREBALL_GROW_FROM + FIREBALL_GROW_BY * (1.0 - ops::exp(-FIREBALL_GROW_RATE * age)),
        Kind::Smoke => SMOKE_GROW_FROM + SMOKE_GROW_BY * age.sqrt(),
        Kind::Scorch => 1.0 - SCORCH_SHRINK * age,
        _ => 1.0,
    };
    let s = p.size * grow;
    match p.kind {
        Kind::Spark => {
            let to_cam = (cam.translation() - centre).normalize_or(back);
            let along = vel * SPARK_TAIL_SECONDS + vel.normalize_or(Vec3::Y) * p.size;
            let side = along.cross(to_cam).normalize_or(right) * p.size;
            quad(b, p.kind, centre - along * 0.5, along * 0.5, side, to_cam, p.color, age, p.seed);
        }
        Kind::Splinter | Kind::Fiber => {
            let seed = p.seed as f32;
            let (sn, cs) = ops::sin_cos(seed * 2.4 + t * (5.0 + seed % 7.0));
            let along = right * cs + up * sn;
            let side = up * cs - right * sn;
            let width = if p.kind == Kind::Splinter { SPLINTER_WIDTH } else { FIBER_WIDTH };
            quad(b, p.kind, centre, along * s, side * s * width, back, p.color, age, p.seed);
        }
        Kind::Ring => {
            let r = p.size + offset.length();
            quad(b, p.kind, at, Vec3::X * r, Vec3::Z * r, Vec3::Y, p.color, age, p.seed);
        }
        _ => quad(b, p.kind, centre + back * s * BILLBOARD_PUSH, right * s, up * s, back, p.color, age, p.seed),
    }
}

/// One depth-tested billboard per source. Its bottom stays at the hit while the shader animates the tongues on it.
fn flame_quad(b: &mut QuadBatch, f: &FlameSource, strength: f32, at: Vec3, cam: &GlobalTransform, seed: u32) {
    if strength <= 0.0 {
        return;
    }
    let size = strength.sqrt();
    let a = cam.right().as_vec3() * (0.5 * f.width * size);
    let h = cam.up().as_vec3() * (0.5 * f.height * size);
    let back = cam.back().as_vec3();
    // Small depth bias keeps a base exactly on the hit surface from clipping into the planks.
    quad(b, Kind::Flame, at + h + back * FLAME_DEPTH_BIAS, a, h, back, Vec3::splat(f.brightness), 0.0, seed);
}

#[expect(
    clippy::too_many_arguments,
    clippy::type_complexity,
    reason = "a Bevy system: one parameter per query or resource it uses; Bevy query filters spelled out where they are used"
)]
fn draw(
    mut commands: Commands,
    time: Res<Time>,
    look: Res<Look>,
    mut parts: ResMut<Particles>,
    cams: Query<(&Camera, &GlobalTransform), With<Camera3d>>,
    hosts: Query<&GlobalTransform>,
    flames: Query<(Entity, &FlameSource, &Fx, &GlobalTransform), Without<crate::environment::Unseen>>,
    ambient: Res<GlobalAmbientLight>,
    mut glows: Query<(&Mesh3d, &MeshMaterial3d<BurstMaterial>, &mut Visibility), (With<Glows>, Without<Smokes>)>,
    mut smokes: Query<(&Mesh3d, &MeshMaterial3d<SmokeMaterial>, &mut Visibility), (With<Smokes>, Without<Glows>)>,
    mut meshes: ResMut<Assets<Mesh>>,
    (mut glow_mats, mut smoke_mats): (ResMut<Assets<BurstMaterial>>, ResMut<Assets<SmokeMaterial>>),
    mut batches: Local<Batches>,
) {
    let Some(b) = &look.bursts else { return };
    let now = time.elapsed_secs();
    parts.list.retain(|p| now - p.born < p.life && p.host.is_none_or(|h| hosts.contains(h)));
    let Some((_, cam)) = cams.iter().filter(|(c, _)| c.is_active).min_by_key(|(c, _)| c.order) else { return };
    if glows.is_empty() || smokes.is_empty() {
        // the meshes go with each battle (Scenario); new ones for the next
        if glows.is_empty() {
            let m = glow_mats.add(BurstMaterial { base: super::kit::additive_base(None), extension: BurstGlow::default() });
            super::kit::spawn_batch_mesh(&mut commands, &mut meshes, m, Glows);
        }
        if smokes.is_empty() {
            let base = StandardMaterial { unlit: true, cull_mode: None, double_sided: true, alpha_mode: AlphaMode::Blend, ..default() };
            let m = smoke_mats.add(SmokeMaterial { base, extension: SmokeShade::default() });
            super::kit::spawn_batch_mesh(&mut commands, &mut meshes, m, Smokes);
        }
        return;
    }
    let Batches { glow, smoke } = &mut *batches;
    glow.clear();
    smoke.clear();
    let eye = cam.translation();
    let mut smoky: Vec<(f32, &Particle, Vec3)> = vec![];
    for p in &parts.list {
        let at = p.host.and_then(|h| hosts.get(h).ok()).map_or(p.from, |h| h.transform_point(p.from));
        if p.kind.is_blended() {
            smoky.push((eye.distance_squared(at + p.motion(now - p.born).0), p, at));
        } else {
            place(glow, p, at, now - p.born, cam);
        }
    }
    smoky.sort_by(|a, b| b.0.total_cmp(&a.0));
    for (_, p, at) in smoky {
        place(smoke, p, at, now - p.born, cam);
    }
    for (e, f, fx, gt) in &flames {
        flame_quad(glow, f, FlameSource::strength(fx), gt.translation(), cam, e.index().index() % 64);
    }
    if let Some(m) = b.motes {
        motes(glow, &m, eye, now, cam);
    }
    let (gm, _, mut gvis) = glows.single_mut().expect("one glow mesh");
    gvis.set_if_neq(glow.upload(&mut meshes, &gm.0));
    let (sm, smat, mut svis) = smokes.single_mut().expect("one smoke mesh");
    svis.set_if_neq(smoke.upload(&mut meshes, &sm.0));
    // the clock and the sun are the frame data's; only the sky's colour on the shadowed side is the smoke's own, and it rarely changes
    let shade = (ambient.color.to_linear().to_vec3() * SMOKE_SHADE).extend(1.0);
    if smoke_mats.get(&smat.0).is_some_and(|m| m.extension.u.shade != shade)
        && let Some(mut m) = smoke_mats.get_mut(&smat.0)
    {
        m.extension.u.shade = shade;
    }
    parts.shake *= (1.0 - time.delta_secs() * SHAKE_DECAY).max(0.0);
}

/// Specks of dust in a box around the camera, each drifting slowly on its own; the box wraps, so they never run out.
fn motes(b: &mut QuadBatch, m: &Part, eye: Vec3, now: f32, cam: &GlobalTransform) {
    let half = m.speed.max(1.0);
    let span = 2.0 * half;
    let (right, up, back) = (cam.right().as_vec3(), cam.up().as_vec3(), cam.back().as_vec3());
    for i in 0..m.count {
        let h = |k: u32| ((i.wrapping_mul(2654435761).wrapping_add(k.wrapping_mul(40503))) % MOTE_HASH_MODULUS) as f32 / MOTE_HASH_MODULUS as f32;
        let home = Vec3::new(h(1), h(2), h(3)) * span;
        let drift = Vec3::new(h(4) - 0.5, (h(5) - 0.5) * 0.3, h(6) - 0.5) * 2.0 * now;
        let rel = (home + drift - eye).rem_euclid(Vec3::splat(span)) - Vec3::splat(half);
        let p = eye + rel;
        // fade in from the box's edge and very near the lens; `age` carries that fade (1 = gone)
        let edge = (rel.abs().max_element() / half).clamp(0.0, 1.0);
        let near = (rel.length() / (half * MOTE_NEAR_FRACTION)).clamp(0.0, 1.0);
        let fade = 1.0 - (1.0 - edge * edge) * near;
        let s = m.size * (0.5 + h(7));
        quad(b, Kind::Mote, p, right * s, up * s, back, m.color, fade, (h(8) * 63.0) as u32);
    }
}

/// The camera jolt applied this frame, taken back before the next one moves the camera.
#[derive(Resource, Default)]
struct Shaken(Vec3);

fn shake(mut commands: Commands, time: Res<Time>, parts: Res<Particles>, mut cams: Query<&mut Transform, With<Camera3d>>) {
    if parts.shake < 0.01 {
        return;
    }
    let t = time.elapsed_secs();
    let j =
        Vec3::new(ops::sin(t * SHAKE_RATES[0]) + ops::sin(t * SHAKE_RATES[1]) * 0.5, ops::sin(t * SHAKE_RATES[2]), ops::sin(t * SHAKE_RATES[3])) * parts.shake * SHAKE_AMPLITUDE;
    for mut tf in &mut cams {
        tf.translation += j;
    }
    commands.insert_resource(Shaken(j));
}

fn unshake(mut commands: Commands, shaken: Option<Res<Shaken>>, mut cams: Query<&mut Transform, With<Camera3d>>) {
    let Some(s) = shaken else { return };
    for mut tf in &mut cams {
        tf.translation -= s.0;
    }
    commands.remove_resource::<Shaken>();
}

/// Colour fringing flaring with the camera's jolt.
fn aberration(look: Res<Look>, parts: Option<Res<Particles>>, mut cams: Query<(Entity, Option<&mut ChromaticAberration>), With<Camera3d>>, mut commands: Commands) {
    let jolt = parts.map_or(0.0, |p| p.shake.min(ABERRATION_JOLT_MAX));
    let want = look.aberration + look.aberration_pulse * jolt;
    for (cam, ca) in &mut cams {
        match ca {
            Some(mut ca) => {
                if (ca.intensity - want).abs() > 1e-4 {
                    ca.intensity = want;
                }
            }
            None => {
                commands.entity(cam).try_insert(ChromaticAberration { intensity: want, ..default() });
            }
        }
    }
}

#[cfg(test)]
mod tests;
