//! Not retail: projectile tracers of the render profile (part of render/mod.rs's look). Every shell in flight draws a streak
//! of light along the path it has flown (the last `seconds` of it) and a glowing head, both facing the camera, drawn
//! additively with the mod's `shaders/tracer.wesl`. When the shell is gone (a hit, a miss running out) its streak shrinks
//! into the point where it ended. The bullet's rule (`tracers.bullets`, first whose `match` is in the bullet's name, else
//! `tracers.default`) gives its colour and size; width 0 draws none. The retail flight effects stay, thinned by
//! `particles`. All streaks are one mesh, rebuilt each frame through a `QuadBatch`. Contract: `TracerUniform`, and the mesh described at
//! `ribbon`. A bullet's `smoke` is a second ribbon over the same path, kept in the world for its own `seconds` while it
//! widens, rises and fades (`smoke_strip`), drawn with the alpha-blended smoke shader (`bursts.rs`) in a mesh of its own.

use bevy::mesh::MeshVertexBufferLayoutRef;
use bevy::pbr::{ExtendedMaterial, MaterialExtension, MaterialExtensionKey, MaterialExtensionPipeline};
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, RenderPipelineDescriptor, ShaderType, SpecializedMeshPipelineError};
use bevy::shader::ShaderRef;
use serde_json::Value;
use std::collections::{HashMap, VecDeque};

use super::batch::QuadBatch;
use super::bursts::SmokeMaterial;
use super::{Look, num, rgb};
use crate::combat::Shell;
use crate::fx::{EffectStarted, Fx};

/// The shader's asset path; the mod ships it.
pub const SHADER: &str = "shaders/tracer.wesl";

/// The tracers' look.
#[derive(Clone, Debug, PartialEq)]
pub struct Tracers {
    /// Per bullet type, first match wins; `default` for the rest.
    pub bullets: Vec<(Vec<String>, Tracer)>,
    pub default: Tracer,
    /// White-hot colour of the head and the streak's middle.
    pub core: Vec3,
    pub brightness: f32,
    /// Share of the retail flight effects' particles kept.
    pub particles: f32,
}

/// One bullet type's tracer: colour (linear), streak width, how many seconds of flight it shows, head size (world units),
/// how much longer than wide the head is drawn along its flight, and the smoke left behind (needs the `bursts` block).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tracer {
    pub color: Vec3,
    pub width: f32,
    pub seconds: f32,
    pub head: f32,
    pub stretch: f32,
    pub smoke: Option<Smoke>,
}

/// The smoke ribbon a shell leaves: colour (linear), width at the shell and how many times wider it ends, seconds it
/// lasts, and how fast it rises (world units per second).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Smoke {
    pub color: Vec3,
    pub width: f32,
    pub widen: f32,
    pub seconds: f32,
    pub rise: f32,
}

// What a profile's tracer and smoke keys fall back to when it leaves them out. PROVISIONAL.
/// PROVISIONAL: a smoke trail's grey (linear rgb).
const SMOKE_COLOR: f32 = 0.45;
/// PROVISIONAL: a smoke trail's width at the shell, in game units.
const SMOKE_WIDTH: f32 = 0.5;
/// PROVISIONAL: how many times wider a smoke trail is at its oldest end.
const SMOKE_WIDEN: f32 = 4.0;
/// PROVISIONAL: how long a smoke trail lasts, in seconds.
const SMOKE_SECONDS: f32 = 1.3;
/// PROVISIONAL: how fast a smoke trail rises, in game units per second.
const SMOKE_RISE: f32 = 0.3;
/// PROVISIONAL: a tracer's default colour (linear rgb), a warm orange.
const TRACER_COLOR: Vec3 = Vec3::new(1.0, 0.6, 0.3);
/// PROVISIONAL: a tracer streak's width, in game units.
const TRACER_WIDTH: f32 = 0.4;
/// PROVISIONAL: how long a tracer streak stays visible behind the shell, in seconds.
const TRACER_SECONDS: f32 = 0.25;
/// PROVISIONAL: the size of a tracer's bright head, in game units.
const TRACER_HEAD: f32 = 1.0;
/// PROVISIONAL: how far the head is stretched along the flight, as a multiple of its size.
const TRACER_STRETCH: f32 = 1.5;
/// PROVISIONAL: the head's white-hot core colour (linear rgb).
const TRACER_CORE: Vec3 = Vec3::new(1.0, 0.95, 0.85);
/// PROVISIONAL: the tracer's brightness multiplier.
const TRACER_BRIGHTNESS: f32 = 2.0;
/// PROVISIONAL: the share of retail flight particles kept (1 keeps them all).
const TRACER_PARTICLES: f32 = 1.0;
/// PROVISIONAL: how much of the sky's ambient colour smoke keeps on its shadowed side.
const SMOKE_SHADE: f32 = 0.35;

fn smoke(v: &Value) -> Option<Smoke> {
    v.is_object().then(|| Smoke {
        color: rgb(&v["color"]).unwrap_or(Vec3::splat(SMOKE_COLOR)),
        width: num(&v["width"], SMOKE_WIDTH).max(0.0),
        widen: num(&v["widen"], SMOKE_WIDEN).max(1.0),
        seconds: num(&v["seconds"], SMOKE_SECONDS).max(0.05),
        rise: num(&v["rise"], SMOKE_RISE),
    })
}

fn tracer(v: &Value, d: Tracer) -> Tracer {
    Tracer {
        color: rgb(&v["color"]).unwrap_or(d.color),
        width: num(&v["width"], d.width),
        seconds: num(&v["seconds"], d.seconds).max(0.01),
        head: num(&v["head"], d.head),
        stretch: num(&v["stretch"], d.stretch).max(0.0),
        smoke: if v["smoke"].is_null() { d.smoke } else { smoke(&v["smoke"]) },
    }
}

/// A rule's `match`: one name fragment or a list of them, lower-cased; none when absent or empty.
fn bullet_names(v: &Value) -> Option<Vec<String>> {
    let n: Vec<String> = match v.as_str() {
        Some(s) => vec![s.to_lowercase()],
        None => v.as_array()?.iter().filter_map(|x| Some(x.as_str()?.to_lowercase())).collect(),
    };
    (!n.is_empty()).then_some(n)
}

pub fn parse(v: &Value) -> Option<Tracers> {
    v.is_object().then(|| {
        let default = tracer(&v["default"], Tracer { color: TRACER_COLOR, width: TRACER_WIDTH, seconds: TRACER_SECONDS, head: TRACER_HEAD, stretch: TRACER_STRETCH, smoke: None });
        Tracers {
            bullets: v["bullets"].as_array().into_iter().flatten().filter_map(|b| Some((bullet_names(&b["match"])?, tracer(b, default)))).collect(),
            default,
            core: rgb(&v["core"]).unwrap_or(TRACER_CORE),
            brightness: num(&v["brightness"], TRACER_BRIGHTNESS),
            particles: num(&v["particles"], TRACER_PARTICLES),
        }
    })
}

impl Tracers {
    /// The tracer of a bullet type, none when it draws no streak and no head.
    pub fn of(&self, bullet: &str) -> Option<Tracer> {
        let b = bullet.to_lowercase();
        let t = self.bullets.iter().find(|(m, _)| m.iter().any(|m| b.contains(m.as_str()))).map_or(self.default, |(_, t)| *t);
        (t.width > 0.0 || t.head > 0.0).then_some(t)
    }
}

#[derive(Clone, Copy, Default, Debug, ShaderType)]
pub struct TracerUniform {
    /// rgb: white-hot core colour, a: brightness
    pub core: Vec4,
    /// Unused: the clock is the frame data's (`frame.rs`).
    pub params: Vec4,
}

#[derive(Asset, AsBindGroup, TypePath, Clone, Default)]
pub struct TracerGlow {
    #[uniform(100)]
    pub u: TracerUniform,
    /// The frame data (`frame.rs`) at `@binding(99)`.
    #[storage(99, read_only)]
    pub frame: super::frame::FrameBinding,
}

impl MaterialExtension for TracerGlow {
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

pub type TracerMaterial = ExtendedMaterial<StandardMaterial, TracerGlow>;

pub fn plugin(app: &mut App, look: &Look) {
    if look.tracers.is_some() {
        app.init_resource::<Streaks>().add_plugins(MaterialPlugin::<TracerMaterial>::default()).add_systems(Update, (thin_flight_fx, (tracers, smoke_trails).chain()));
    }
}

/// The path one shell has flown: (point, time) newest last for the light streak and, longer, for its smoke; when the shell
/// was gone; a seed that tells its smoke from the next shell's.
struct Streak {
    tracer: Tracer,
    points: VecDeque<(Vec3, f32)>,
    trail: VecDeque<(Vec3, f32)>,
    gone: Option<f32>,
    seed: u32,
}

#[derive(Resource, Default)]
struct Streaks(HashMap<Entity, Streak>);

/// The one mesh all tracers are drawn into.
#[derive(Component)]
struct TracerMesh;

/// The one mesh all smoke ribbons are drawn into.
#[derive(Component)]
struct SmokeMesh;

/// The retail flight effect riding on a new shell (the effect is the shell's child) keeps `particles` of its rate.
fn thin_flight_fx(look: Res<Look>, mut started: MessageReader<EffectStarted>, mut fx: Query<(&mut Fx, &ChildOf)>) {
    let Some(t) = &look.tracers else { return };
    if t.particles >= 1.0 {
        return;
    }
    for m in started.read() {
        // short effects can be gone already
        let Ok((mut f, parent)) = fx.get_mut(m.entity) else { continue };
        if m.shell == Some(parent.parent()) {
            f.rate_scale *= t.particles.max(0.0);
        }
    }
}

/// Records each shell's path, forgets streaks that have shrunk away, and rebuilds the mesh.
#[allow(clippy::too_many_arguments)]
fn tracers(
    mut commands: Commands,
    time: Res<Time>,
    look: Res<Look>,
    mut streaks: ResMut<Streaks>,
    // the shell's own Transform: a shell fired this frame (FixedUpdate) has no GlobalTransform yet until propagation
    shells: Query<(Entity, &Shell, &Transform)>,
    cams: Query<(&Camera, &GlobalTransform), With<Camera3d>>,
    target: Query<(&Mesh3d, &MeshMaterial3d<TracerMaterial>, &mut Visibility), With<TracerMesh>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<TracerMaterial>>,
    mut batch: Local<Option<QuadBatch>>,
) {
    let Some(t) = &look.tracers else { return };
    let now = time.elapsed_secs();
    for (e, shell, tf) in &shells {
        let Some(tracer) = t.of(shell.bullet()) else { continue };
        let s = streaks.0.entry(e).or_insert_with(|| Streak { tracer, points: VecDeque::new(), trail: VecDeque::new(), gone: None, seed: e.index().index() % 64 });
        record(&mut s.points, tf.translation, now);
        if tracer.smoke.is_some() {
            record(&mut s.trail, tf.translation, now);
        }
    }
    streaks.0.retain(|e, s| {
        if s.gone.is_none() && !shells.contains(*e) {
            s.gone = Some(now);
        }
        let alive = s.gone.is_none();
        expire(&mut s.points, now - s.tracer.seconds, alive);
        expire(&mut s.trail, now - s.tracer.smoke.map_or(0.0, |m| m.seconds), alive);
        !(s.points.is_empty() && s.trail.is_empty())
    });
    let Some((_, cam)) = cams.iter().filter(|(c, _)| c.is_active).min_by_key(|(c, _)| c.order) else { return };
    let mut target = target;
    let Some((mesh, _, mut vis)) = target.iter_mut().next() else {
        // the mesh goes with each battle (Scenario); a new one for the next
        let material = materials.add(TracerMaterial {
            base: super::kit::additive_base(None),
            extension: TracerGlow { u: TracerUniform { core: t.core.extend(t.brightness), params: Vec4::ZERO }, frame: default() },
        });
        super::kit::spawn_batch_mesh(&mut commands, &mut meshes, material, TracerMesh);
        return;
    };
    let batch = batch.get_or_insert_with(QuadBatch::with_normals);
    batch.clear();
    for s in streaks.0.values() {
        ribbon(batch, s, now, cam);
    }
    // the shader's clock is the frame data's: the material is never written after it is made
    vis.set_if_neq(batch.upload(&mut meshes, &mesh.0));
}

/// Rebuilds the smoke mesh: one ribbon per shell that leaves smoke.
#[allow(clippy::too_many_arguments)]
fn smoke_trails(
    mut commands: Commands,
    time: Res<Time>,
    look: Res<Look>,
    streaks: Res<Streaks>,
    ambient: Res<GlobalAmbientLight>,
    cams: Query<(&Camera, &GlobalTransform), With<Camera3d>>,
    mut target: Query<(&Mesh3d, &MeshMaterial3d<SmokeMaterial>, &mut Visibility), With<SmokeMesh>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<SmokeMaterial>>,
    mut batch: Local<Option<QuadBatch>>,
) {
    // the smoke material is the `bursts` block's
    if look.bursts.is_none() {
        return;
    }
    let Some((_, cam)) = cams.iter().filter(|(c, _)| c.is_active).min_by_key(|(c, _)| c.order) else { return };
    let Some((mesh, mat, mut vis)) = target.iter_mut().next() else {
        let base = StandardMaterial { unlit: true, cull_mode: None, double_sided: true, alpha_mode: AlphaMode::Blend, ..default() };
        let m = materials.add(SmokeMaterial { base, extension: default() });
        super::kit::spawn_batch_mesh(&mut commands, &mut meshes, m, SmokeMesh);
        return;
    };
    let now = time.elapsed_secs();
    let batch = batch.get_or_insert_with(QuadBatch::with_normals);
    batch.clear();
    for s in streaks.0.values() {
        smoke_strip(batch, s, now, cam);
    }
    vis.set_if_neq(batch.upload(&mut meshes, &mesh.0));
    // the sky's colour on the shadowed side, as the puffs have it
    let shade = (ambient.color.to_linear().to_vec3() * SMOKE_SHADE).extend(1.0);
    if materials.get(&mat.0).is_some_and(|m| m.extension.u.shade != shade)
        && let Some(mut m) = materials.get_mut(&mat.0)
    {
        m.extension.u.shade = shade;
    }
}

/// The smoke kind of `shaders/smoke.wesl` that is a ribbon rather than a puff (7 is a puff).
const SMOKE_RIBBON_KIND: f32 = 11.0;

/// One shell's smoke into the mesh: a strip facing the camera, u across (0..1), colour a the point's age as a share of
/// `seconds`. Each point stays where the shell was, rises, and the strip widens toward its oldest end. Same vertex
/// contract as the puffs (uv.x = kind * 4 + u, uv.y = seed * 2 + v).
fn smoke_strip(b: &mut QuadBatch, s: &Streak, now: f32, cam: &GlobalTransform) {
    let Some(sm) = s.tracer.smoke else { return };
    let n = s.trail.len();
    if n < 2 || sm.width <= 0.0 {
        return;
    }
    let eye = cam.translation();
    let first = b.pos.len() as u32;
    for (i, &(p, t)) in s.trail.iter().enumerate() {
        let age = ((now - t) / sm.seconds).clamp(0.0, 1.0);
        let at = p + Vec3::Y * sm.rise * (now - t);
        let along = (s.trail[(i + 1).min(n - 1)].0 - s.trail[i.saturating_sub(1)].0).normalize_or(Vec3::Z);
        let to_cam = (eye - at).normalize_or(Vec3::Y);
        let side = along.cross(to_cam).normalize_or(Vec3::X) * (0.5 * sm.width * (1.0 + (sm.widen - 1.0) * age.sqrt()));
        let col = sm.color.extend(age).to_array();
        for (end, u) in [(1.0, 0.0), (-1.0, 1.0)] {
            b.vertex(at + side * end, to_cam, Vec2::new(SMOKE_RIBBON_KIND * 4.0 + u, s.seed as f32 * 2.0 + 0.5), col);
        }
    }
    b.strip(first, (n - 1) as u32);
}

/// Farther than a shell flies between two frames: the path starts over rather than draw a line across the map.
const JUMP: f32 = 60.0;

/// Adds the shell's position; a point closer than a hair to the last one just moves it.
fn record(points: &mut VecDeque<(Vec3, f32)>, at: Vec3, now: f32) {
    if points.back().is_some_and(|last| last.0.distance(at) > JUMP) {
        points.clear();
    }
    match points.back_mut() {
        Some(last) if last.0.distance_squared(at) < 1e-4 => *last = (at, now),
        _ => points.push_back((at, now)),
    }
}

/// Drops points older than `oldest`; a live shell keeps its newest point (its head) whatever its age.
fn expire(points: &mut VecDeque<(Vec3, f32)>, oldest: f32, alive: bool) {
    let keep = usize::from(alive);
    while points.len() > keep && points.front().is_some_and(|p| p.1 < oldest) {
        points.pop_front();
    }
}

/// One streak into the mesh. The streak: a strip facing the camera, u across (0..1), v its age (0 at the head, 1 the
/// oldest point drawn); colour rgb the tracer's, a how much is left of a gone shell's streak. The head (live shells only):
/// a camera-facing quad stretched along the flight, u 2..3 along it (3 at the front) and v 0..1 across, so the shader
/// tells the two apart by u. Both carry the shell's seed (0..63, the same all its flight) in uv.y = seed * 2 + v, as the
/// smoke does.
fn ribbon(b: &mut QuadBatch, s: &Streak, now: f32, cam: &GlobalTransform) {
    let tr = &s.tracer;
    let eye = cam.translation();
    let left = s.gone.map_or(1.0, |g| (1.0 - (now - g) / tr.seconds).clamp(0.0, 1.0));
    let col = tr.color.extend(left).to_array();
    let seed = s.seed as f32 * 2.0;
    let pts: Vec<Vec3> = s.points.iter().rev().map(|p| p.0).collect();
    if tr.width > 0.0 && pts.len() >= 2 {
        let first = b.pos.len() as u32;
        for (i, p) in s.points.iter().rev().enumerate() {
            let along = (pts[i.saturating_sub(1)] - pts[(i + 1).min(pts.len() - 1)]).normalize_or(Vec3::Z);
            let to_cam = (eye - p.0).normalize_or(Vec3::Y);
            let side = along.cross(to_cam).normalize_or(Vec3::X) * (tr.width * 0.5);
            let v = ((now - p.1) / tr.seconds).clamp(0.0, 1.0);
            for (end, u) in [(1.0, 0.0), (-1.0, 1.0)] {
                b.vertex(p.0 + side * end, to_cam, Vec2::new(u, seed + v), col);
            }
        }
        b.strip(first, (pts.len() - 1) as u32);
    }
    if tr.head > 0.0 && s.gone.is_none() {
        let to_cam = (eye - pts[0]).normalize_or(Vec3::Y);
        let flight = pts.get(1).map_or(Vec3::ZERO, |&p| pts[0] - p);
        let along = if flight.cross(to_cam).length_squared() > 1e-8 { flight.normalize() } else { cam.right().as_vec3() };
        let side = along.cross(to_cam).normalize_or(cam.up().as_vec3()) * (tr.head * 0.5);
        let length = along * (tr.head * 0.5 * (1.0 + tr.stretch));
        // the front of the head at the shell, the rest trailing
        let centre = pts[0] - along * (tr.head * 0.5 * tr.stretch);
        b.quad(centre, length, side, to_cam, Rect::new(2.0, seed, 3.0, seed + 1.0), col);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fx::FxLib;

    fn tracers() -> Tracers {
        parse(&serde_json::json!({
            "default": {"width": 0.5},
            "bullets": [{"match": "Lancer", "color": [0.4, 0.7, 1.0], "seconds": 0.1}, {"match": ["StarMine", "Mine2"], "width": 0, "head": 0}],
        }))
        .unwrap()
    }

    #[test]
    fn bullets_take_the_first_matching_rule_and_width_zero_draws_none() {
        let t = tracers();
        let lancer = t.of("Bullet_Lancer_Heavy").unwrap();
        assert_eq!((lancer.color, lancer.seconds, lancer.width), (Vec3::new(0.4, 0.7, 1.0), 0.1, 0.5), "unset keys come from the default");
        assert_eq!(t.of("Bullet_CannonBall_Med"), Some(t.default));
        assert!(t.of("Bullet_StarMine_Med").is_none());
        assert!(t.of("Bullet_Mine2").is_none(), "`match` may be a list of names");
        assert!(parse(&Value::Null).is_none());
        assert_eq!(parse(&serde_json::json!({})).unwrap().particles, 1.0, "retail flight effects stay by default");
    }

    #[test]
    fn a_streak_keeps_the_last_seconds_of_flight_and_shrinks_away_once_the_shell_is_gone() {
        let mut p = VecDeque::new();
        for i in 0..10 {
            record(&mut p, Vec3::new(i as f32, 0.0, 0.0), i as f32 * 0.1);
        }
        record(&mut p, Vec3::new(9.0, 0.0, 0.0), 1.0);
        assert_eq!(p.len(), 10, "a shell that has not moved does not add a point");
        let mut jump = p.clone();
        record(&mut jump, Vec3::new(500.0, 0.0, 0.0), 1.0);
        assert_eq!(jump.len(), 1, "a jump across the map starts the path over instead of drawing a line");
        expire(&mut p, 1.0 - 0.25, true);
        assert_eq!(p.iter().map(|q| q.0.x).collect::<Vec<_>>(), [8.0, 9.0], "0.25 s of flight");
        expire(&mut p, 5.0, true);
        assert_eq!(p.len(), 1, "a live shell keeps its head");
        expire(&mut p, 5.0, false);
        assert!(p.is_empty());
    }

    #[test]
    fn smoke_stays_where_the_shell_was_and_widens_and_rises_as_it_ages() {
        let t = parse(&serde_json::json!({"default": {"smoke": {"width": 1.0, "widen": 5.0, "seconds": 2.0, "rise": 0.5}}})).unwrap();
        let sm = t.default.smoke.unwrap();
        assert_eq!((sm.width, sm.widen, sm.seconds, sm.rise), (1.0, 5.0, 2.0, 0.5));
        assert!(parse(&serde_json::json!({"default": {}})).unwrap().default.smoke.is_none(), "no smoke unless asked");
        let s = Streak {
            tracer: t.default,
            points: VecDeque::new(),
            trail: [(Vec3::new(0.0, 0.0, 0.0), 0.0), (Vec3::new(0.0, 0.0, -10.0), 1.0), (Vec3::new(0.0, 0.0, -20.0), 2.0)].into(),
            gone: None,
            seed: 3,
        };
        let cam = GlobalTransform::from(Transform::from_xyz(0.0, 50.0, 0.0).looking_at(Vec3::ZERO, Vec3::NEG_Z));
        let mut b = QuadBatch::with_normals();
        smoke_strip(&mut b, &s, 2.0, &cam);
        assert_eq!((b.pos.len(), b.idx.len()), (6, 12), "three points, two quads");
        assert!(b.uv.iter().all(|uv| (44.0..=45.0).contains(&uv[0]) && uv[1] == 6.5), "ribbon kind, the shell's seed");
        assert_eq!((b.col[0][3], b.col[4][3]), (1.0, 0.0), "oldest point fully aged, the shell's own point fresh");
        let width = |i: usize| (b.pos[i][0] - b.pos[i + 1][0]).abs();
        assert!((width(0) - 5.0).abs() < 1e-3 && (width(4) - 1.0).abs() < 1e-3, "widens from the shell to the oldest end");
        assert!((b.pos[0][1] - 1.0).abs() < 1e-3, "the oldest point has risen 0.5/s for 2 s");
        let mut none = QuadBatch::with_normals();
        smoke_strip(&mut none, &Streak { trail: s.trail.iter().take(1).copied().collect(), ..s }, 2.0, &cam);
        assert!(none.is_empty(), "one point is no ribbon");
    }

    #[test]
    fn only_the_effect_riding_on_a_shell_is_thinned() {
        use bevy::ecs::system::RunSystemOnce;
        let mut world = World::new();
        world.init_resource::<Messages<EffectStarted>>();
        world.insert_resource(FxLib::with_names(&["Flight", "Muzzle"]));
        world.insert_resource(Look::parse(&serde_json::json!({"tracers": {"particles": 0.25}})));
        let shell = world.spawn_empty().id();
        let mount = world.spawn_empty().id();
        let started = world
            .run_system_once(move |mut commands: Commands, lib: Res<FxLib>| {
                let flight = crate::fx::spawn_with(
                    &mut commands,
                    &lib,
                    "Flight",
                    Some(shell),
                    Transform::default(),
                    Transform::default(),
                    false,
                    crate::fx::Origin { shell: Some(shell), ..default() },
                );
                let muzzle = crate::fx::spawn_with(
                    &mut commands,
                    &lib,
                    "Muzzle",
                    Some(mount),
                    Transform::default(),
                    Transform::default(),
                    false,
                    crate::fx::Origin { shell: Some(shell), ..default() },
                );
                (flight.unwrap(), muzzle.unwrap())
            })
            .unwrap();
        world.run_system_once(thin_flight_fx).unwrap();
        assert_eq!(world.get::<Fx>(started.0).unwrap().rate_scale, 0.25);
        assert_eq!(world.get::<Fx>(started.1).unwrap().rate_scale, 1.0, "a muzzle flash fires the shell but does not ride on it");
    }

    #[test]
    fn every_vertex_of_a_shell_carries_its_seed_however_far_it_flies() {
        // the shader reads the seed as floor(uv.y / 2) and the age or the place across the head from the rest, so a shell's
        // flicker and wisps stay in step all its flight instead of jumping with its position
        let tracer = tracers().default;
        let cam = GlobalTransform::from(Transform::from_xyz(0.0, 50.0, 0.0).looking_at(Vec3::ZERO, Vec3::NEG_Z));
        for far in [0.0, 37.0, 1234.5] {
            let at = Vec3::new(far, 0.0, -far);
            let s = Streak { tracer, points: [(at, 0.0), (at + Vec3::new(0.0, 0.0, -5.0), 0.1)].into(), trail: VecDeque::new(), gone: None, seed: 21 };
            let mut b = QuadBatch::with_normals();
            ribbon(&mut b, &s, 0.1, &cam);
            for uv in &b.uv {
                assert_eq!((uv[1] * 0.5).floor(), 21.0, "{uv:?}");
                assert!((0.0..=1.0).contains(&(uv[1] - 42.0)), "{uv:?}");
            }
        }
    }

    #[test]
    fn the_ribbon_faces_the_camera_with_its_head_marked_by_u() {
        let tracer = tracers().default;
        let s = Streak { tracer, points: [(Vec3::ZERO, 0.0), (Vec3::new(0.0, 0.0, -5.0), 0.1)].into(), trail: VecDeque::new(), gone: None, seed: 0 };
        let cam = GlobalTransform::from(Transform::from_xyz(0.0, 50.0, 0.0).looking_at(Vec3::ZERO, Vec3::NEG_Z));
        let mut b = QuadBatch::with_normals();
        ribbon(&mut b, &s, 0.1, &cam);
        assert_eq!((b.pos.len(), b.idx.len()), (4 + 4, 6 + 6), "a two-point strip and the head quad");
        assert!(b.idx.iter().all(|&i| (i as usize) < b.pos.len()));
        assert!(b.pos[..4].iter().all(|p| p[1].abs() < 1e-4), "seen from above the strip lies flat");
        assert!((b.pos[0][0] - b.pos[1][0]).abs() > 0.49, "and spans its width across the flight");
        assert_eq!((b.uv[0][1], b.uv[2][1]), (0.0, 0.1 / tracer.seconds), "v: 0 at the head, then the age over `seconds` (seed 0)");
        assert!(b.uv[4..].iter().all(|uv| uv[0] >= 2.0), "head vertices have u >= 2");
        let gone = Streak { gone: Some(0.1), ..s };
        let mut b = QuadBatch::with_normals();
        ribbon(&mut b, &gone, 0.2, &cam);
        assert_eq!(b.pos.len(), 4, "a gone shell has no head");
        assert!((b.col[0][3] - (1.0 - 0.1 / tracer.seconds)).abs() < 1e-4, "and its streak fades");
    }
}
