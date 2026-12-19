//! Not retail: the bolts of storm lightning of the render profile (`nebulae.bolt`, drawn with the mod's `shaders/bolt.wesl`). The
//! retail game shows a bolt as a sprite where it strikes; this draws a jagged, branching ribbon facing the camera along
//! the segment `nebula::StormFlash` carries (optionally shortened for display), a white-hot thread in a coloured
//! glow, past 1 so it blooms, flickering and fading over `seconds`. When a `SolarStorm` rule replaces the retail look (`replace`), the
//! retail `Lightning` sprite is hidden (`replace.rs`) so the two do not stack. The bolt's light in the storm volume and the sky is the
//! nebula's and the sky's business (they read the same message). All bolts live in one mesh, rebuilt each frame.
//!
//! Not retail: optional interior arcs (`nebulae.bolt.arcs`) are small bolts crackling inside a solar storm, drawn with the same
//! ribbon. They never write `StormFlash`, so they add no sky flash, no sound and no light in the gas.
//!
//! Only reads `StormFlash` for the storm bolts; nothing here changes what a storm does.

use std::collections::HashMap;

use bevy::math::ops;
use bevy::math::ops::FloatPow;
use bevy::mesh::MeshVertexBufferLayoutRef;
use bevy::pbr::{ExtendedMaterial, MaterialExtension, MaterialExtensionKey, MaterialExtensionPipeline};
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, RenderPipelineDescriptor, ShaderType, SpecializedMeshPipelineError};
use bevy::shader::ShaderRef;
use serde_json::Value;

use super::batch::QuadBatch;
use super::nebulae::AXES;
use super::{Look, num, rgb};
use crate::nebula::{Cloud, StormFlash};

pub const SHADER: &str = "shaders/bolt.wesl";

/// The `nebulae.bolt` block.
#[derive(Clone, Debug, PartialEq)]
pub struct Bolts {
    /// The glow's colour (linear) and the white-hot thread's.
    pub color: Vec3,
    pub core: Vec3,
    /// Maximum span in world units (0 = use the entire simulation segment).
    pub max_length: f32,
    /// The thread's width (world units); the ribbon is `glow` times as wide, the glow fading out to its edge.
    pub width: f32,
    pub glow: f32,
    /// Past 1 so the bloom catches it.
    pub brightness: f32,
    /// How long a bolt lasts.
    pub seconds: f32,
    /// Segments along the main path (rounded up to a power of two, 2..=64).
    pub segments: usize,
    /// Sideways wander of the path, a share of its length.
    pub jitter: f32,
    /// Side branches off the main path.
    pub branches: usize,
    /// Not retail: small arcs inside a solar storm. Absent draws none.
    pub arcs: Option<Arcs>,
}

/// Not retail: interior arcs of a solar storm (`nebulae.bolt.arcs`). Shares of the bolt, except `rate`, `length`, `reach`,
/// `seconds`, `branches` and `max`, which are the arc's own. `rate` 0 draws none.
#[derive(Clone, Debug, PartialEq)]
pub struct Arcs {
    /// New arcs a second for each storm cloud.
    pub rate: f32,
    /// Arc length as a share of the cloud's radius.
    pub length: f32,
    /// Arcs start within this share of the radius from the centre.
    pub reach: f32,
    /// Share of the bolt's width.
    pub width: f32,
    /// Share of the bolt's brightness.
    pub brightness: f32,
    /// How long an arc lasts.
    pub seconds: f32,
    /// Side branches per arc (0..=3).
    pub branches: usize,
    /// Most arcs alive at once, over all storms.
    pub max: usize,
}

impl Arcs {
    fn parse(v: &Value) -> Option<Arcs> {
        v.is_object().then(|| Arcs {
            rate: num(&v["rate"], 0.0).clamp(0.0, 60.0),
            length: num(&v["length"], 0.3).clamp(0.02, 1.5),
            reach: num(&v["reach"], 0.7).clamp(0.0, 1.0),
            width: num(&v["width"], 0.5).clamp(0.05, 4.0),
            brightness: num(&v["brightness"], 0.5).clamp(0.0, 8.0),
            seconds: num(&v["seconds"], 0.12).clamp(0.02, 2.0),
            branches: num(&v["branches"], 0.0).clamp(0.0, 3.0) as usize,
            max: num(&v["max"], 6.0).clamp(0.0, 64.0) as usize,
        })
    }
}

pub fn parse(v: &Value) -> Option<Bolts> {
    v.is_object().then(|| Bolts {
        color: rgb(&v["color"]).unwrap_or(Vec3::new(0.45, 0.6, 1.0)).max(Vec3::ZERO),
        core: rgb(&v["core"]).unwrap_or(Vec3::new(1.0, 0.97, 0.9)).max(Vec3::ZERO),
        max_length: num(&v["max_length"], 0.0).max(0.0),
        width: num(&v["width"], 2.5).clamp(0.05, 50.0),
        glow: num(&v["glow"], 6.0).clamp(1.0, 30.0),
        brightness: num(&v["brightness"], 3.0).max(0.0),
        seconds: num(&v["seconds"], 0.45).clamp(0.05, 5.0),
        segments: (num(&v["segments"], 16.0).clamp(2.0, 64.0) as usize).next_power_of_two(),
        jitter: num(&v["jitter"], 0.12).clamp(0.0, 0.5),
        branches: num(&v["branches"], 3.0).clamp(0.0, 8.0) as usize,
        arcs: Arcs::parse(&v["arcs"]),
    })
}

/// The visible segment, shared by the ribbon and the light it throws into the gas. A hit ends at the impact;
/// a miss is shortened symmetrically so it still lights the spot the event was sent from.
pub(super) fn display_segment(f: &StormFlash, max_length: f32) -> (Vec3, Vec3) {
    let span = f.to - f.from;
    let length = span.length();
    if max_length <= 0.0 || length <= 1e-3 {
        return (f.from, f.to);
    }
    let dir = span / length;
    if f.hit {
        (f.at - dir * max_length.min(f.from.distance(f.at)), f.at)
    } else {
        let half = dir * (0.5 * length.min(max_length));
        let centre = f.from.lerp(f.to, 0.5);
        (centre - half, centre + half)
    }
}

#[derive(Clone, Copy, Default, Debug, ShaderType)]
pub struct BoltUniform {
    /// rgb: the thread's colour, a: brightness
    pub core: Vec4,
    /// x: the thread's share of the ribbon's half width
    pub params: Vec4,
}

#[derive(Asset, AsBindGroup, TypePath, Clone, Default)]
pub struct BoltGlow {
    #[uniform(100)]
    pub u: BoltUniform,
    /// The frame data (`frame.rs`) at `@binding(99)`.
    #[storage(99, read_only)]
    pub frame: super::frame::FrameBinding,
}

impl MaterialExtension for BoltGlow {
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

pub type BoltMaterial = ExtendedMaterial<StandardMaterial, BoltGlow>;

pub fn plugin(app: &mut App, look: &Look) {
    if look.bolts.is_some() {
        app.init_resource::<Live>().add_plugins(MaterialPlugin::<BoltMaterial>::default()).add_systems(Update, (strike, arcs, draw).chain());
    }
}

/// A small xorshift, for the bolts' shapes only (presentation: not the game's random numbers).
struct Rng(u32);

impl Rng {
    fn f(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        (self.0 >> 8) as f32 / (1u32 << 24) as f32
    }
    /// A random unit vector at right angles to `dir`.
    fn across(&mut self, dir: Vec3) -> Vec3 {
        let r = Vec3::new(self.f() - 0.5, self.f() - 0.5, self.f() - 0.5);
        let side = r - dir * r.dot(dir);
        if side.length_squared() > 1e-6 { side.normalize() } else { dir.any_orthonormal_vector() }
    }
    /// A point inside the unit ball.
    fn ball(&mut self) -> Vec3 {
        for _ in 0..32 {
            let v = Vec3::new(self.f() * 2.0 - 1.0, self.f() * 2.0 - 1.0, self.f() * 2.0 - 1.0);
            if v.length_squared() <= 1.0 {
                return v;
            }
        }
        Vec3::ZERO
    }
    /// A random unit direction.
    fn dir(&mut self) -> Vec3 {
        let v = self.ball();
        if v.length_squared() > 1e-6 { v.normalize() } else { Vec3::Y }
    }
}

/// A jagged path from `from` to `to` in `segments` (a power of two) steps: midpoint displacement, the sideways wander `jitter` times the
/// length at first and a little over half of it at each finer level.
fn jagged(from: Vec3, to: Vec3, segments: usize, jitter: f32, rng: &mut Rng) -> Vec<Vec3> {
    let dir = (to - from).normalize_or(Vec3::Y);
    let mut amp = jitter * from.distance(to);
    let mut pts = vec![from, to];
    let mut n = 1;
    while n < segments {
        let mut next = Vec::with_capacity(pts.len() * 2 - 1);
        for w in pts.windows(2) {
            next.push(w[0]);
            next.push((w[0] + w[1]) * 0.5 + rng.across(dir) * amp * rng.f());
        }
        next.push(*pts.last().unwrap());
        pts = next;
        amp *= 0.55;
        n *= 2;
    }
    pts
}

/// One bolt: its main path and branches, and how old it is.
struct Bolt {
    main: Vec<Vec3>,
    branches: Vec<Vec<Vec3>>,
    age: f32,
    /// The bolt struck a ship: a bolt that found nothing is dimmer.
    hit: bool,
    /// How long it lasts: a storm bolt's `seconds`, or an interior arc's own.
    seconds: f32,
    /// Not retail: share of the profile bolt's width and brightness. A storm bolt is 1.
    width: f32,
    brightness: f32,
    /// Not retail: the storm an interior arc follows. Its points are in that cloud's local frame. None is a world-space bolt.
    cloud: Option<Entity>,
}

impl Bolt {
    fn new(f: &StormFlash, b: &Bolts, seed: u32) -> Bolt {
        let (from, to) = display_segment(f, b.max_length);
        let mut rng = Rng(seed | 1);
        Self::along(from, to, b.segments, b.jitter, b.branches, f.hit, b.seconds, 1.0, 1.0, None, &mut rng)
    }

    /// A bolt along the segment `from`..`to`. Storm bolts pass the displayed segment; interior arcs pass one inside the cloud.
    fn along(
        from: Vec3,
        to: Vec3,
        segments: usize,
        jitter: f32,
        branches: usize,
        hit: bool,
        seconds: f32,
        width: f32,
        brightness: f32,
        cloud: Option<Entity>,
        rng: &mut Rng,
    ) -> Bolt {
        let main = jagged(from, to, segments, jitter, rng);
        let len = from.distance(to);
        let dir = (to - from).normalize_or(Vec3::Y);
        let mut arms = vec![];
        for _ in 0..branches {
            // off the middle of the path, leaning away from it, about a quarter as long
            let i = 2 + (rng.f() * (main.len().saturating_sub(4)) as f32) as usize;
            let at = main[i.min(main.len() - 1)];
            let lean = (dir * 0.6 + rng.across(dir) * 0.8).normalize();
            arms.push(jagged(at, at + lean * len * (0.15 + 0.15 * rng.f()), 4, jitter, rng));
        }
        Bolt { main, branches: arms, age: 0.0, hit, seconds, width, brightness, cloud }
    }

    /// How bright the bolt is at its age: a flicker on a fast fade, with a second stroke a third of the way through.
    /// Not retail: an interior arc holds its light and fades in the last third. The bolt's quadratic fade starts at once, so a
    /// short arc would already be dim for most of its life. Width and brightness shares are applied once, in `draw`.
    fn glow(&self, seconds: f32) -> f32 {
        let x = self.age / seconds;
        if !(0.0..1.0).contains(&x) {
            return 0.0;
        }
        if self.cloud.is_some() {
            return if x < 0.65 { 1.0 } else { ((1.0 - x) / 0.35).squared() };
        }
        let stroke = (1.0 - x).squared() * (0.65 + 0.35 * ops::sin(self.age * 90.0).squared()) + 0.6 * ops::exp(-((x - 0.33) / 0.05).squared());
        stroke * if self.hit { 1.0 } else { 0.7 }
    }
}

#[derive(Resource, Default)]
struct Live {
    bolts: Vec<Bolt>,
    made: u32,
    /// Not retail: leftover fraction of an arc, and how many that cloud has spawned (the seed counter).
    pending: HashMap<Entity, (f32, u32)>,
}

/// The one mesh the bolts are drawn into.
#[derive(Component)]
struct BoltMesh;

/// Starts a bolt for every flash that carries a segment.
fn strike(look: Res<Look>, mut flashes: MessageReader<StormFlash>, mut live: ResMut<Live>) {
    let Some(b) = &look.bolts else { return };
    for f in flashes.read() {
        let (from, to) = display_segment(f, b.max_length);
        if from.distance_squared(to) > 1.0 {
            live.made = live.made.wrapping_add(1);
            let seed = f.at.x.to_bits() ^ f.at.z.to_bits().rotate_left(13) ^ live.made.wrapping_mul(0x9e37_79b1);
            live.bolts.push(Bolt::new(f, b, seed));
        }
    }
}

/// Not retail: both ends of an interior arc, in the cloud's local frame. The start lies inside the ellipsoid scaled by `reach`;
/// the end stays inside the full ellipsoid (`AXES` times the radius), so the arc never begins outside the gas.
fn arc_ends(radius: f32, reach: f32, length: f32, rng: &mut Rng) -> (Vec3, Vec3) {
    let axes = AXES * radius;
    let start = rng.ball() * axes * reach.clamp(0.0, 1.0);
    let end = pull_inside(start, start + rng.dir() * (length.max(0.0) * radius), axes);
    (start, end)
}

/// The point where the segment leaves the ellipsoid, or `end` when it never does.
fn pull_inside(start: Vec3, end: Vec3, axes: Vec3) -> Vec3 {
    let s = start / axes;
    let e = end / axes;
    if e.length_squared() <= 1.0 {
        return end;
    }
    let d = e - s;
    let a = d.length_squared();
    if a <= 1e-8 {
        return start;
    }
    let b = 2.0 * s.dot(d);
    let c = s.length_squared() - 1.0;
    let disc = (b * b - 4.0 * a * c).max(0.0).sqrt();
    let t0 = (-b - disc) / (2.0 * a);
    let t1 = (-b + disc) / (2.0 * a);
    let t = [t0, t1].into_iter().filter(|t| *t >= 0.0).fold(1.0, f32::min).clamp(0.0, 1.0);
    let p = start.lerp(end, t);
    if (p / axes).length_squared() <= 1.0 + 1e-4 { p } else { start }
}

/// A presentation-only seed: the cloud's entity and how many arcs it has already spawned. Not the battle's generator.
fn arc_seed(cloud: Entity, n: u32) -> u32 {
    let bits = cloud.to_bits();
    (bits as u32) ^ ((bits >> 32) as u32).rotate_left(7) ^ n.wrapping_mul(0x9e37_79b1)
}

/// Not retail: adds interior arcs for each solar storm, into the same list the storm bolts use. Never writes `StormFlash`.
fn arcs(look: Res<Look>, time: Res<Time<Real>>, clouds: Query<(Entity, &Cloud, &GlobalTransform)>, mut live: ResMut<Live>) {
    let Some(b) = &look.bolts else { return };
    let Some(arcs) = &b.arcs else { return };
    if arcs.rate <= 0.0 || arcs.max == 0 {
        return;
    }
    let dt = time.delta_secs();
    live.pending.retain(|e, _| clouds.contains(*e));
    let mut alive = live.bolts.iter().filter(|bolt| bolt.cloud.is_some()).count();
    for (e, cloud, tf) in &clouds {
        if cloud.effect() != "SolarStorm" || cloud.radius() <= 1e-3 {
            continue;
        }
        // Points are stored in the cloud's own frame (`tf`) and transformed when drawn, so a storm that moves keeps its arcs.
        let _follows = tf.translation();
        let (mut due, mut n) = live.pending.get(&e).copied().unwrap_or((0.0, 0));
        due += arcs.rate * dt;
        while due >= 1.0 && alive < arcs.max {
            due -= 1.0;
            n = n.wrapping_add(1);
            let mut rng = Rng(arc_seed(e, n) | 1);
            let (from, to) = arc_ends(cloud.radius(), arcs.reach, arcs.length, &mut rng);
            if from.distance_squared(to) <= 1e-6 {
                continue;
            }
            // Not retail: an interior arc is not a miss, so the miss dimming does not apply. It follows the cloud.
            live.bolts.push(Bolt::along(from, to, b.segments, b.jitter, arcs.branches, true, arcs.seconds, arcs.width, arcs.brightness, Some(e), &mut rng));
            alive += 1;
        }
        live.pending.insert(e, (due.min(1.0), n));
    }
}

/// A camera-facing strip along `pts` of half width `half`: u 0..1 across, v 0..1 along it.
fn ribbon(b: &mut QuadBatch, pts: &[Vec3], half: f32, eye: Vec3, colour: [f32; 4]) {
    if pts.len() < 2 {
        return;
    }
    let first = b.pos.len() as u32;
    for (i, &p) in pts.iter().enumerate() {
        let along = (pts[(i + 1).min(pts.len() - 1)] - pts[i.saturating_sub(1)]).normalize_or(Vec3::Y);
        let to_cam = (eye - p).normalize_or(Vec3::Y);
        let side = along.cross(to_cam).normalize_or(Vec3::X) * half;
        let v = i as f32 / (pts.len() - 1) as f32;
        for (end, u) in [(1.0, 0.0), (-1.0, 1.0)] {
            b.vertex(p + side * end, to_cam, Vec2::new(u, v), colour);
        }
    }
    b.strip(first, (pts.len() - 1) as u32);
}

/// `pts` in world space, or in the cloud's local frame when `tf` is set (an interior arc, carried along with the storm).
fn ribbon_at(batch: &mut QuadBatch, pts: &[Vec3], tf: Option<&GlobalTransform>, buf: &mut Vec<Vec3>, half: f32, eye: Vec3, colour: [f32; 4]) {
    if let Some(tf) = tf {
        buf.clear();
        buf.extend(pts.iter().copied().map(|p| tf.transform_point(p)));
        ribbon(batch, buf, half, eye, colour);
    } else {
        ribbon(batch, pts, half, eye, colour);
    }
}

#[expect(clippy::too_many_arguments, reason = "a Bevy system: one parameter per query or resource it uses")]
fn draw(
    mut commands: Commands,
    look: Res<Look>,
    time: Res<Time<Real>>,
    mut live: ResMut<Live>,
    cams: Query<(&Camera, &GlobalTransform), With<Camera3d>>,
    clouds: Query<&GlobalTransform, With<Cloud>>,
    target: Query<(&Mesh3d, &mut Visibility), With<BoltMesh>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<BoltMaterial>>,
    mut batch: Local<Option<QuadBatch>>,
) {
    let Some(b) = &look.bolts else { return };
    let dt = time.delta_secs();
    for bolt in &mut live.bolts {
        bolt.age += dt;
    }
    live.bolts.retain(|bolt| bolt.age < bolt.seconds);
    let Some((_, cam)) = cams.iter().filter(|(c, _)| c.is_active).min_by_key(|(c, _)| c.order) else { return };
    let mut target = target;
    let Some((mesh, mut vis)) = target.iter_mut().next() else {
        // the mesh goes with each battle (Scenario); a new one for the next
        let material = materials.add(BoltMaterial {
            base: super::kit::additive_base(None),
            extension: BoltGlow { u: BoltUniform { core: b.core.extend(b.brightness), params: Vec4::new(1.0 / b.glow, 0.0, 0.0, 0.0) }, frame: default() },
        });
        super::kit::spawn_batch_mesh(&mut commands, &mut meshes, material, BoltMesh);
        return;
    };
    let batch = batch.get_or_insert_with(QuadBatch::with_normals);
    batch.clear();
    let eye = cam.translation();
    let mut buf = Vec::new();
    for bolt in &live.bolts {
        let tf = bolt.cloud.and_then(|e| clouds.get(e).ok());
        if bolt.cloud.is_some() && tf.is_none() {
            continue;
        }
        let glow = bolt.glow(bolt.seconds);
        // width and brightness are shares of the bolt's (1 for a storm bolt). The material still carries the bolt brightness once.
        let half = b.width * bolt.width * b.glow * 0.5;
        ribbon_at(batch, &bolt.main, tf, &mut buf, half, eye, b.color.extend(glow * bolt.brightness).to_array());
        for branch in &bolt.branches {
            ribbon_at(batch, branch, tf, &mut buf, half * 0.5, eye, b.color.extend(glow * bolt.brightness * 0.6).to_array());
        }
    }
    vis.set_if_neq(batch.upload(&mut meshes, &mesh.0));
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn absent_without_the_key_with_defaults_and_clamps() {
        assert!(parse(&Value::Null).is_none());
        let b = parse(&json!({})).unwrap();
        assert_eq!((b.segments, b.branches, b.seconds), (16, 3, 0.45));
        let b = parse(&json!({"segments": 20, "branches": 99, "width": 0, "seconds": 0})).unwrap();
        assert_eq!((b.segments, b.branches, b.width, b.seconds), (32, 8, 0.05, 0.05), "segments round up to a power of two");
    }

    #[test]
    fn a_capped_bolt_stays_centred_on_a_miss_and_ends_at_a_hit() {
        let b = parse(&json!({"max_length": 120})).unwrap();
        let f = StormFlash { at: Vec3::X * 200.0, from: Vec3::ZERO, to: Vec3::X * 400.0, hit: false };
        assert_eq!(display_segment(&f, 0.0), (f.from, f.to));
        assert_eq!(display_segment(&f, 500.0), (f.from, f.to));
        let bolt = Bolt::new(&f, &b, 42);
        assert_eq!((bolt.main[0], *bolt.main.last().unwrap()), (Vec3::X * 140.0, Vec3::X * 260.0));
        let hit = StormFlash { at: Vec3::X * 150.0, hit: true, ..f };
        let bolt = Bolt::new(&hit, &b, 42);
        assert_eq!((bolt.main[0], *bolt.main.last().unwrap()), (Vec3::X * 30.0, hit.at));
        let near = StormFlash { at: Vec3::X * 15.0, ..hit };
        assert_eq!(display_segment(&near, b.max_length), (near.from, near.at));
        let sheet = StormFlash { at: f.at, from: f.at, to: f.at, hit: false };
        assert_eq!(display_segment(&sheet, b.max_length), (sheet.at, sheet.at));
    }

    #[test]
    fn a_path_keeps_its_ends_and_wanders_sideways_by_less_than_its_budget() {
        let (a, z) = (Vec3::new(0.0, 100.0, 0.0), Vec3::new(300.0, -100.0, 50.0));
        let p = jagged(a, z, 16, 0.12, &mut Rng(7));
        assert_eq!((p.len(), p[0], *p.last().unwrap()), (17, a, z));
        let len = a.distance(z);
        let dir = (z - a) / len;
        let wander = p.iter().map(|&q| (q - a - dir * (q - a).dot(dir)).length()).fold(0.0, f32::max);
        assert!(wander > 1.0 && wander < 0.12 * len * 2.0, "jagged but bounded ({wander})");
        assert_eq!(p, jagged(a, z, 16, 0.12, &mut Rng(7)), "the same seed is the same bolt");
        let straight = jagged(a, z, 16, 0.0, &mut Rng(7));
        assert!(straight.iter().all(|q| (q - a).cross(dir).length() < 1e-3), "no jitter, a straight line");
    }

    #[test]
    fn a_bolt_has_branches_that_leave_its_path_and_flickers_out() {
        let b = parse(&json!({"branches": 3})).unwrap();
        let flash = StormFlash { at: Vec3::ZERO, from: Vec3::ZERO, to: Vec3::new(200.0, 0.0, 0.0), hit: true };
        let bolt = Bolt::new(&flash, &b, 42);
        assert_eq!(bolt.branches.len(), 3);
        for br in &bolt.branches {
            assert!(bolt.main.contains(&br[0]) && br.len() == 5, "a branch starts on the main path");
        }
        let at = |age: f32, hit| Bolt { age, hit, ..Bolt::new(&flash, &b, 42) }.glow(b.seconds);
        assert!(at(0.0, true) > 0.6 && at(b.seconds * 0.9, true) < at(0.0, true) && at(b.seconds * 1.1, true) == 0.0, "it fades and ends");
        assert!(at(0.0, false) < at(0.0, true), "a bolt that found no ship is dimmer");
    }

    #[test]
    fn only_a_flash_with_a_segment_starts_a_bolt() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .add_message::<StormFlash>()
            .init_resource::<Live>()
            .insert_resource(Look::parse(&json!({"nebulae": {"bolt": {"branches": 1}}})))
            .add_systems(Update, strike);
        let at = Vec3::new(5.0, 0.0, 5.0);
        app.world_mut().resource_mut::<Messages<StormFlash>>().write(StormFlash { at, from: at, to: at, hit: false });
        app.world_mut().resource_mut::<Messages<StormFlash>>().write(StormFlash { at, from: at, to: at + Vec3::new(120.0, 0.0, 0.0), hit: true });
        app.update();
        assert_eq!(app.world().resource::<Live>().bolts.len(), 1, "sheet lightning has no bolt to draw");
    }

    #[test]
    fn the_ribbon_has_two_vertices_per_point_across_the_view() {
        let mut b = QuadBatch::with_normals();
        let pts = [Vec3::ZERO, Vec3::new(10.0, 0.0, 0.0), Vec3::new(20.0, 5.0, 0.0)];
        ribbon(&mut b, &pts, 2.0, Vec3::new(10.0, 100.0, 0.0), [1.0; 4]);
        assert_eq!((b.pos.len(), b.idx.len()), (6, 12));
        for (i, p) in pts.iter().enumerate() {
            let width = (Vec3::from(b.pos[2 * i]) - Vec3::from(b.pos[2 * i + 1])).length();
            assert!((width - 4.0).abs() < 1e-4, "{width}");
            assert_eq!(b.pos[2 * i][1], p.y, "seen from above the strip lies flat, across the path");
        }
    }

    #[test]
    fn arcs_parse_with_defaults_and_clamps_and_absent_is_off() {
        assert!(parse(&json!({})).unwrap().arcs.is_none(), "no arcs object draws none");
        let a = parse(&json!({"arcs": {}})).unwrap().arcs.unwrap();
        assert_eq!((a.rate, a.length, a.reach, a.width, a.brightness, a.seconds, a.branches, a.max), (0.0, 0.3, 0.7, 0.5, 0.5, 0.12, 0, 6));
        let a = parse(&json!({"arcs": {"rate": -1, "length": 9, "reach": 4, "width": 0, "brightness": -2, "seconds": 0, "branches": 9, "max": 1000}})).unwrap().arcs.unwrap();
        assert_eq!((a.rate, a.length, a.reach, a.width, a.brightness, a.seconds, a.branches, a.max), (0.0, 1.5, 1.0, 0.05, 0.0, 0.02, 3, 64));
    }

    fn inside(p: Vec3, axes: Vec3) -> bool {
        (p / axes).length_squared() <= 1.0 + 1e-3
    }

    fn flash_count(app: &mut App) -> usize {
        let msgs = app.world_mut().resource_mut::<Messages<StormFlash>>();
        let mut cursor = msgs.get_cursor();
        cursor.read(&msgs).count()
    }

    fn arc_app(bolt: serde_json::Value) -> App {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .add_message::<StormFlash>()
            .init_resource::<Live>()
            .insert_resource(Look::parse(&json!({"nebulae": {"bolt": bolt}})))
            .insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(std::time::Duration::from_secs_f32(1.0)))
            .add_systems(Update, arcs);
        app
    }

    #[test]
    fn arcs_start_inside_the_ellipsoid_and_are_capped_by_max() {
        let mut app = arc_app(json!({"arcs": {"rate": 40, "length": 0.3, "reach": 0.7, "max": 6, "branches": 1}}));
        let storm = app.world_mut().spawn((Cloud::for_tests("SolarStorm", 200.0), GlobalTransform::from_xyz(500.0, 20.0, -40.0))).id();
        let other = app.world_mut().spawn((Cloud::for_tests("SolarStorm", 200.0), GlobalTransform::from_xyz(-300.0, 0.0, 80.0))).id();
        let nebula = app.world_mut().spawn((Cloud::for_tests("Nebula", 200.0), GlobalTransform::from_xyz(0.0, 0.0, 0.0))).id();
        for _ in 0..3 {
            app.update();
        }
        let live = app.world().resource::<Live>();
        assert_eq!(live.bolts.len(), 6, "max is over all storms, not per cloud");
        let axes = AXES * 200.0;
        for bolt in &live.bolts {
            let start = bolt.main[0];
            let end = *bolt.main.last().unwrap();
            assert!(inside(start, axes * 0.7), "the start stays within reach ({start})");
            assert!(inside(end, axes), "the end stays inside the ellipsoid ({end})");
            assert!(bolt.cloud == Some(storm) || bolt.cloud == Some(other), "a nebula spawns no arc");
            assert_ne!(bolt.cloud, Some(nebula));
        }
        assert_eq!(flash_count(&mut app), 0, "arcs write no StormFlash");
    }

    #[test]
    fn no_arcs_object_spawns_none_and_writes_no_storm_flash() {
        let mut app = arc_app(json!({"branches": 2}));
        app.world_mut().spawn((Cloud::for_tests("SolarStorm", 200.0), GlobalTransform::from_xyz(10.0, 0.0, 0.0)));
        for _ in 0..3 {
            app.update();
        }
        assert!(app.world().resource::<Live>().bolts.is_empty(), "no arcs object");
        assert_eq!(flash_count(&mut app), 0);
        let mut quiet = arc_app(json!({"arcs": {"rate": 0, "max": 6}}));
        quiet.world_mut().spawn((Cloud::for_tests("SolarStorm", 200.0), GlobalTransform::default()));
        quiet.update();
        assert!(quiet.world().resource::<Live>().bolts.is_empty(), "rate 0 is off");
    }

    #[test]
    fn an_arc_holds_its_share_of_the_bolts_brightness_and_starts_undimmed() {
        let b = parse(&json!({"width": 0.9, "glow": 4.0, "brightness": 2.2, "arcs": {"width": 0.8, "brightness": 1.5, "seconds": 0.2}})).unwrap();
        let arcs = b.arcs.clone().unwrap();
        let bolt_half = b.width * 1.0 * b.glow * 0.5;
        let arc_half = b.width * arcs.width * b.glow * 0.5;
        assert!((arc_half - bolt_half * 0.8).abs() < 1e-5, "width is a share of the bolt's, applied once");
        let arc = Bolt {
            age: 0.0,
            seconds: arcs.seconds,
            brightness: arcs.brightness,
            width: arcs.width,
            cloud: Some(Entity::PLACEHOLDER),
            hit: true,
            ..Bolt::new(&StormFlash { at: Vec3::ZERO, from: Vec3::ZERO, to: Vec3::X * 40.0, hit: true }, &b, 1)
        };
        assert_eq!(arc.glow(arcs.seconds), 1.0, "a new arc is not already on the bolt's fade");
        assert!((arc.glow(arcs.seconds) * arc.brightness - 1.5).abs() < 1e-5, "the brightness share is the only extra scale");
        assert!(arc.glow(arcs.seconds * 0.5) > 0.9, "it is still bright halfway through a short life");
        let storm = Bolt::new(&StormFlash { at: Vec3::ZERO, from: Vec3::ZERO, to: Vec3::X * 40.0, hit: true }, &b, 1);
        assert!(storm.cloud.is_none() && storm.glow(b.seconds) < 1.0, "a storm bolt keeps its own fade");
    }
}
