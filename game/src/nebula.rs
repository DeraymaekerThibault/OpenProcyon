//! Nebula clouds and solar storms: the Nebula / SolarStorm effects are one mesh particle each (OvalNebula / GeoSolar) whose
//! vertices shift and breathe every 30 Hz tick. The shifting rules follow the original's mesh-particle update, its
//! parameters are the effect's MeshChunk (scaled by 0.001 on load, as the original does). Meteor showers reuse the MeteorStorm particle
//! effect. PROVISIONAL: the cloud radius (= point magnitude), FADE_EDGES (alpha by view angle), the texture-spin axis (U),
//! lightning, wind and meteor hazards (partly provisional; docs/re/nebula-landmark.md). Each meteor emitter belongs to the group named after its
//! nebula and follows that group's `Group to follow path` / `Set Group Space Objects velocity` rules along the shared waypoint
//! follower (`combat::follow_path`, as asteroid belts do). PROVISIONAL: emitters, not meteor objects, travel the path.
use bevy::audio::Volume;
use bevy::camera::visibility::NoFrustumCulling;
use bevy::prelude::*;
use serde_json::Value;

use crate::combat::{PathMode, follow_path};
use crate::{Scenario, assets_dir, fx, game_to_bevy};
use std::collections::HashMap;

use crate::TICK_SECS as TICK;
const SIZE: f32 = 1.0; // mesh units -> world units per unit of magnitude
const MAX_NEIGHBOURS: usize = 5;

/// MeshChunk parameters after the load-time scaling (x 0.001).
#[derive(Clone, Default, Debug)]
struct Shift {
    noise: f32,
    noise_normal: f32,
    attract: f32,
    pull: f32,
    constrain: f32,
    lower: f32,
    upper: f32,
    come_back_dist: f32,
    stop_dist: f32,
    come_back: f32,
    come_back_delta: f32,
    neighbour_dist: f32,
    spin: f32,
}

struct Vertex {
    base: Vec3,
    off: Vec3,
    vel: Vec3,
    scale: f32,
    scale_vel: f32,
    returning: bool,
    master: Option<usize>, // an exact copy of an earlier vertex (UV seam): follows it
    near: Vec<usize>,
}

struct Sim {
    v: Vec<Vertex>,
    p: Shift,
    rng: u32,
    spin: f32,
}

impl Sim {
    fn new(base: &[Vec3], p: Shift, seed: u32) -> Sim {
        let mut v: Vec<Vertex> =
            base.iter().map(|&b| Vertex { base: b, off: Vec3::ZERO, vel: Vec3::ZERO, scale: 1.0, scale_vel: 0.0, returning: false, master: None, near: vec![] }).collect();
        for i in 0..v.len() {
            v[i].master = (0..i).find(|&j| v[j].master.is_none() && v[j].base == v[i].base);
        }
        for i in 0..v.len() {
            if v[i].master.is_some() {
                continue;
            }
            let mut near: Vec<(f32, usize)> = vec![];
            for j in (0..v.len()).filter(|&j| j != i && v[j].master.is_none()) {
                let d = v[i].base.distance_squared(v[j].base);
                if d < p.neighbour_dist {
                    if near.len() < MAX_NEIGHBOURS {
                        near.push((d, j));
                    } else if let Some(far) = near.iter_mut().max_by(|a, b| a.0.total_cmp(&b.0)).filter(|f| d < f.0) {
                        *far = (d, j);
                    }
                }
            }
            v[i].near = near.into_iter().map(|n| n.1).collect();
        }
        Sim { v, p, rng: seed, spin: 0.0 }
    }

    fn f(&mut self) -> f32 {
        fx::lcg_unit(&mut self.rng)
    }
    fn range(&mut self, a: f32, b: f32) -> f32 {
        a + (b - a) * self.f()
    }

    fn tick(&mut self) {
        let p = self.p.clone();
        for i in 0..self.v.len() {
            if self.v[i].master.is_some() || self.v[i].near.is_empty() {
                continue;
            }
            let k = self.rng.wrapping_mul(0x19660d).wrapping_add(0x3c6ef35f);
            self.rng = k;
            let u = self.v[i].near[(k as usize) % self.v[i].near.len()];
            let diff = self.v[i].scale - self.v[u].scale;
            // Pull the scale toward the neighbour's; near-equal scales jitter freely.
            let (lo, hi) = if diff <= p.pull { if diff >= -p.pull { (-3.0 * p.noise_normal, 3.0 * p.noise_normal) } else { (0.0, p.attract) } } else { (-p.attract, 0.0) };
            let (a, b) = (self.range(lo, hi), self.range(-p.noise_normal, p.noise_normal));
            let vx = &mut self.v[i];
            vx.scale_vel = (vx.scale_vel + a + b).clamp(-p.constrain, p.constrain);
            vx.scale = (vx.scale + vx.scale_vel).clamp(p.lower, p.upper);
            if !vx.returning {
                let j = Vec3::new(self.range(-p.noise, p.noise), self.range(-p.noise, p.noise), self.range(-p.noise, p.noise));
                let vx = &mut self.v[i];
                vx.vel += j;
                vx.off += vx.vel;
                if vx.off.length_squared() > p.come_back_dist {
                    vx.returning = true;
                }
            } else {
                vx.off *= p.come_back;
                vx.vel *= p.come_back_delta;
                if vx.vel.length_squared() < p.stop_dist {
                    vx.returning = false;
                }
            }
        }
        let j = self.f();
        self.spin += j * p.spin * 0.01 + p.spin;
    }

    /// Current vertex position in mesh units.
    fn pos(&self, i: usize) -> Vec3 {
        let v = &self.v[self.v[i].master.unwrap_or(i)];
        v.base * v.scale + v.off
    }
}

fn shift_params(chunk: &Value) -> Shift {
    let g = |k: &str| chunk[k].as_f64().unwrap_or(0.0) as f32;
    let m = 0.001; // the original scales these on load
    Shift {
        noise: g("CHUNK_DATA_SHIFT_NOISE") * m,
        noise_normal: g("CHUNK_DATA_SHIFT_NOISE_NORMAL") * m,
        attract: g("CHUNK_DATA_SHIFT_NOISE_NORMAL_ATTRACT") * m,
        pull: g("CHUNK_DATA_SHIFT_DIFFERENCE_PULL") * m,
        constrain: g("CHUNK_DATA_SHIFT_NOISE_NORMAL_CONSTRAIN") * m,
        lower: g("CHUNK_DATA_SHIFT_NORMAL_MULTIPLY_CONSTRAIN_LOWER"),
        upper: g("CHUNK_DATA_SHIFT_NORMAL_MULTIPLY_CONSTRAIN_UPPER"),
        come_back_dist: g("CHUNK_DATA_COME_BACK_DIST_SQUARED") * m,
        stop_dist: g("CHUNK_DATA_STOP_COME_BACK_DIST_SQUARED") * m,
        come_back: g("CHUNK_DATA_COME_BACK_MULTIPLY"),
        come_back_delta: g("CHUNK_DATA_COME_BACK_MULTIPLY_DELTA") * m,
        neighbour_dist: g("CHUNK_DATA_NEIBOURS_MIN_DISTANCE_SQUARED"),
        spin: g("CHUNK_DATA_TEXTURE_SPIN_RATE") * m,
    }
}

/// A bolt of storm lightning, or sheet lightning flickering, at this world position. Presentation input only (data, no reader in the
/// simulation): the render profile lights the sky and the cloud with it and draws the bolt along its segment.
#[derive(Message, Clone, Copy, Debug, PartialEq)]
pub struct StormFlash {
    /// Where it struck (a ship's hull), else the middle of the bolt or, for sheet lightning, the storm's centre.
    pub at: Vec3,
    /// The bolt's segment, storm-wide and random (`storms()`); equal ends (sheet lightning) mean no bolt to draw.
    pub from: Vec3,
    pub to: Vec3,
    /// The bolt struck a ship (PROVISIONAL: a bolt that finds none is announced too, so the render profile can draw it).
    pub hit: bool,
}

/// A rule's route for the nebula group of this name (rules.rs writes these once per mission setup).
#[derive(Message)]
pub enum MeteorRoute {
    Path { group: String, path: Vec<Vec3>, closest: bool, mode: PathMode },
    Speed { group: String, speed: f32 },
}

/// The route a group of meteor emitters follows: waypoints from the rule's path plus its velocity.
#[derive(Clone, Default, Debug)]
pub struct MeteorPlan {
    pub path: Vec<Vec3>,
    pub closest: bool,
    pub mode: PathMode,
    pub speed: f32,
}

#[derive(Resource, Default)]
struct MeteorPlans(HashMap<String, MeteorPlan>);

/// One meteor emitter (a MeteorStorm effect at a point of its nebula's meteor point set).
#[derive(Component)]
pub struct MeteorEmitter {
    pub group: String,
    next: usize,
    forward: bool,
    started: bool,
}

/// One tick of a meteor emitter's motion. The first move with a path picks the start point (`Find Closest Point`).
fn step_meteor(m: &mut MeteorEmitter, pos: &mut Vec3, plan: &MeteorPlan, dt: f32) {
    if plan.path.is_empty() || plan.speed <= 0.0 {
        return;
    }
    if !m.started {
        m.started = true;
        m.forward = true;
        m.next = if plan.closest { plan.path.iter().enumerate().min_by(|a, b| a.1.distance_squared(*pos).total_cmp(&b.1.distance_squared(*pos))).map_or(0, |p| p.0) } else { 0 };
    }
    m.next = m.next.min(plan.path.len() - 1);
    follow_path(pos, &plan.path, &mut m.next, &mut m.forward, plan.mode, plan.speed, dt);
}

fn route_meteors(mut routes: MessageReader<MeteorRoute>, mut plans: ResMut<MeteorPlans>, storms: Option<Res<Storms>>) {
    for r in routes.read() {
        let (group, apply): (&String, Box<dyn Fn(&mut MeteorPlan)>) = match r {
            MeteorRoute::Path { group, path, closest, mode } => (group, Box::new(|p| (p.path, p.closest, p.mode) = (path.clone(), *closest, *mode))),
            MeteorRoute::Speed { group, speed } => (group, Box::new(|p| p.speed = *speed)),
        };
        // A rule names a script group; the nebula follows under its own name when that group holds its object.
        let held = storms.iter().flat_map(|s| &s.0).filter(|n| !n.name.is_empty() && n.groups.iter().any(|x| x == group)).map(|n| n.name.as_str());
        for key in std::iter::once(group.as_str()).chain(held) {
            apply(plans.0.entry(key.into()).or_default());
        }
    }
}

/// The map's nebula/storm setups (`map["nebulae"]`), for the storm hazards, read once when the battle starts.
#[derive(Resource)]
pub struct Storms(pub Vec<Nebula>);
impl Storms {
    /// Reads `map["nebulae"]` (tools/export_nebulae.py). Lenient, as the per-tick reads it replaces were: a missing or mistyped
    /// field reads as off, zero or empty.
    pub fn from_json(nebulae: &Value) -> Self {
        Storms(nebulae.as_array().into_iter().flatten().map(Nebula::from_json).collect())
    }
}

/// One nebula setup of a map: its polygon and its cloud, solar storm and meteor layers.
#[derive(Clone, Debug, Default)]
pub struct Nebula {
    pub name: String,
    /// The script groups that hold its object (a rule moving one of them moves the nebula).
    pub groups: Vec<String>,
    /// The nebula's outline in game axes (x, y).
    pub region: crate::rules::Region,
    pub cloud: NebulaLayer,
    pub storm: NebulaLayer,
    pub meteors: NebulaLayer,
}
/// One layer of a nebula (`cloud`, `storm` or `meteors`); a layer reads only the fields it has.
#[derive(Clone, Debug, Default)]
pub struct NebulaLayer {
    pub effect: Option<String>,
    /// Its points: (centre in Bevy axes, magnitude).
    pub points: Vec<(Vec3, f32)>,
    /// `cloud.drain`: slows the ships inside.
    pub drain: bool,
    /// `meteors.on`.
    pub on: bool,
    /// `meteors.recharge`, seconds.
    pub recharge: f32,
    pub lightning: bool,
    pub lightning_recharge: f32,
    pub winds: bool,
    pub wind_damage_frequency: f32,
    pub wind_magnitude: f32,
}
impl NebulaLayer {
    fn from_json(v: &Value) -> Self {
        let f = |k: &str| v[k].as_f64().unwrap_or(0.0) as f32;
        let on = |k: &str| v[k] == true;
        NebulaLayer {
            effect: v["effect"].as_str().map(String::from),
            points: v["points"].as_array().into_iter().flatten().map(|p| (game_to_bevy(&p["pos"]), p["magnitude"].as_f64().unwrap_or(0.0) as f32)).collect(),
            drain: on("drain"),
            on: on("on"),
            recharge: f("recharge"),
            lightning: on("lightning"),
            lightning_recharge: f("lightning_recharge"),
            winds: on("winds"),
            wind_damage_frequency: f("wind_damage_frequency"),
            wind_magnitude: f("wind_magnitude"),
        }
    }
}
impl Nebula {
    fn from_json(n: &Value) -> Self {
        Nebula {
            name: n["name"].as_str().unwrap_or_default().into(),
            groups: n["groups"].as_array().into_iter().flatten().filter_map(|g| g.as_str().map(String::from)).collect(),
            region: crate::rules::Region::from_json(&n["polygon"]),
            cloud: NebulaLayer::from_json(&n["cloud"]),
            storm: NebulaLayer::from_json(&n["storm"]),
            meteors: NebulaLayer::from_json(&n["meteors"]),
        }
    }
    /// Whether the nebula, moved by `offset` (Bevy axes), holds the Bevy point `at` (its outline only; height is ignored).
    fn holds(&self, at: Vec3, offset: Vec3) -> bool {
        self.region.contains(Vec2::new(at.x - offset.x, -(at.z - offset.z)))
    }
}

/// Damaging nebulae (a solar storm or meteors) as moving circles (bevy centre, mean vertex distance) for captains to keep out of
/// (retail captains avoid nebulae, `ship::captain_steer`). PROVISIONAL: plain clouds are not avoided; the circle is a stand-in.
pub fn storm_circles(storms: &Storms, shift: &StormShift) -> Vec<(Vec3, f32)> {
    storms
        .0
        .iter()
        .filter(|n| n.storm.effect.as_deref().is_some_and(|e| e != "EFFECT") || n.meteors.on)
        .filter_map(|n| {
            let pts = &n.region.0;
            if pts.is_empty() {
                return None;
            }
            let c = pts.iter().sum::<Vec2>() / pts.len() as f32;
            let r = pts.iter().map(|p| p.distance(c)).sum::<f32>() / pts.len() as f32;
            let offset = shift.0.get(&n.name).map_or(Vec3::ZERO, |s| s.0);
            Some((Vec3::new(c.x, 0.0, -c.y) + offset, r))
        })
        .collect()
}

/// Retail Terrain_Nebula damage potentials, independent of weapon bullets.
#[derive(Resource)]
struct WeatherDamage(HashMap<String, HashMap<String, [f32; 5]>>);

/// How far each nebula group has travelled from where it was placed, and this frame's step (its volume moves with it).
#[derive(Resource, Default)]
pub struct StormShift(pub HashMap<String, (Vec3, Vec3)>);

/// The ships inside a nebula's polygon on the last storm step (those a trapping storm carries included), for 'Unit is Within any
/// Nebula'. PROVISIONAL: retail refreshes its inside lists every 1.5 s; this is every step.
#[derive(Resource, Default)]
pub struct InNebula(pub std::collections::HashSet<Entity>);

fn move_meteors(
    time: Res<Time>,
    plans: Res<MeteorPlans>,
    mut emitters: Query<(&mut Transform, &mut MeteorEmitter), Without<Cloud>>,
    mut clouds: Query<(&mut Transform, &mut Cloud)>,
    mut shift: ResMut<StormShift>,
) {
    let dt = time.delta_secs();
    for (mut tf, mut m) in &mut emitters {
        if let Some(plan) = plans.0.get(&m.group) {
            step_meteor(&mut m, &mut tf.translation, plan, dt);
        }
    }
    for v in shift.0.values_mut() {
        v.1 = Vec3::ZERO;
    }
    for (mut tf, mut c) in &mut clouds {
        let Some(plan) = plans.0.get(&c.route.group) else { continue };
        let before = tf.translation;
        step_meteor(&mut c.route, &mut tf.translation, plan, dt);
        shift.0.insert(c.route.group.clone(), (tf.translation - c.origin, tf.translation - before));
    }
}

// Terrain_Nebula.wot constants; hit geometry/selection from the original game's behaviour.
const LIGHTNING_MIN_SHIP_DISTANCE: f32 = 50.0;
const LIGHTNING_MIN_LENGTH: f32 = 100.0;
const LIGHTNING_HEIGHT: f32 = 200.0;
const METEOR_HIT_MODIFIER: f32 = 80.0;

fn storm_due(timers: &mut HashMap<(String, u8), f32>, name: &str, kind: u8, every: f32, dt: f32) -> bool {
    let t = timers.entry((name.into(), kind)).or_insert(every);
    *t -= dt;
    if *t <= 0.0 {
        *t = every;
        true
    } else {
        false
    }
}

fn meteor_hit_chance(radius: f32) -> f32 {
    (2.0 * radius / METEOR_HIT_MODIFIER).clamp(0.0, 1.0)
}

/// PROVISIONAL sampler: uniform rejection in the polygon's bounds; retail samples weighted polygon vertices.
fn lightning_point(poly: &crate::rules::Region, offset: Vec3, ships: &[Vec3], rnd: &mut impl FnMut() -> f32) -> Option<Vec3> {
    let points = Some(&poly.0).filter(|p| p.len() >= 3)?;
    let mut min = Vec2::splat(f32::INFINITY);
    let mut max = Vec2::splat(f32::NEG_INFINITY);
    for &p in points {
        min = min.min(p);
        max = max.max(p);
    }
    for _ in 0..50 {
        let p = min + (max - min) * Vec2::new(rnd(), rnd());
        let at = Vec3::new(p.x, (2.0 * rnd() - 1.0) * LIGHTNING_HEIGHT, -p.y) + offset;
        if poly.contains(p) && ships.iter().all(|s| s.distance(at) >= LIGHTNING_MIN_SHIP_DISTANCE) {
            return Some(at);
        }
    }
    None
}

/// Lightning is one storm-wide random segment, not a guaranteed strike per ship. Meteors roll diameter / 80 and pick a section.
/// PROVISIONAL: retain conservative 3 s lightning / 2 s meteor recharge floors until full retail timing is validated.
/// Wind force remains a tangential push of 3% of its magnitude per second; damage excludes the inner 5% of the storm radius.
fn storms(
    time: Res<Time>,
    lib: Res<crate::combat::Library>,
    active: Option<Res<crate::rules::BattleScript>>,
    setups: Option<Res<Storms>>,
    damage: Option<Res<WeatherDamage>>,
    shift: Res<StormShift>,
    fxl: Option<Res<fx::FxLib>>,
    mut commands: Commands,
    mut ships: Query<(Entity, &mut Transform, &crate::Ship, &crate::combat::Health, &mut crate::collision::Drift, Option<&crate::campaign::MissionShip>)>,
    mut strike: MessageWriter<crate::combat::Strike>,
    mut sfx: MessageWriter<crate::audio::Sfx>,
    mut flashes: MessageWriter<StormFlash>,
    mut timers: Local<HashMap<(String, u8), f32>>,
    (mut rng, spawn_order): (ResMut<crate::combat::SimRng>, Query<&crate::scenario::SpawnIndex>),
    mut inside: ResMut<InNebula>,
) {
    inside.0.clear();
    let (Some(map), Some(damage)) = (setups, damage) else { return };
    if map.is_changed() {
        timers.clear();
    }
    let trap = active.as_ref().is_some_and(|s| s.script.nebula_trap);
    let dt = time.delta_secs();
    let mut rnd = || rng.nebula.f();
    for n in &map.0 {
        let name = n.name.as_str();
        let (offset, step) = shift.0.get(name).copied().unwrap_or_default();
        let poly = &n.region;
        let (storm, meteors) = (&n.storm, &n.meteors);
        let centre = storm.points.first().map(|p| p.0 + offset);
        let lightning = storm.lightning && storm_due(&mut timers, name, 0, storm.lightning_recharge.max(3.0), dt) && rnd() < 0.5;
        let wind = storm.winds && storm.wind_damage_frequency > 0.0 && storm_due(&mut timers, name, 1, storm.wind_damage_frequency, dt);
        let meteor = meteors.on && storm_due(&mut timers, name, 2, meteors.recharge.max(2.0), dt);
        // Meteor rolls and the strikes they write go ship by ship in creation order (#369 section 3), not query order.
        for (e, mut tf, ship, h, mut drift, ms) in crate::scenario::in_spawn_order(&spawn_order, ships.iter_mut(), |x| x.0) {
            if h.destroyed || ms.is_some_and(|m| !m.visible) || !n.holds(tf.translation, offset) {
                continue;
            }
            inside.0.insert(e);
            if trap {
                tf.translation += step;
            }
            let at = tf.translation;
            let class = &lib.classes[ship.class];
            if storm.winds
                && let Some(c) = centre
            {
                let radial = (at - c).with_y(0.0);
                let tangent = Vec3::new(-radial.z, 0.0, radial.x).normalize_or_zero();
                drift.0 += tangent * storm.wind_magnitude * 0.03 * dt;
                if wind && at.distance(c) > 0.05 * storm.points[0].1 {
                    for (section, _) in class.sections.iter().enumerate().filter(|(_, s)| s.material.contains("Cloth")) {
                        strike.write(crate::combat::Strike { victim: e, damage: damage.0["wind"].clone(), section });
                    }
                }
            }
            if meteor && !class.sections.is_empty() && rnd() < meteor_hit_chance(class.radius) {
                let section = (rnd() * class.sections.len() as f32) as usize;
                let s = &class.sections[section];
                let hit = tf.transform_point((s.min + s.max) / 2.0);
                strike.write(crate::combat::Strike { victim: e, damage: damage.0["meteor"].clone(), section });
                let r = rnd();
                sfx.write(crate::audio::Sfx { name: format!("Damage_Stone0{}", 1 + (r * 5.0) as u32 % 5), at: Some(hit), vol: 1.0, max: 600.0 });
                if let Some(fxl) = fxl.as_deref() {
                    let t = Transform::from_translation(hit);
                    fx::spawn(&mut commands, fxl, "Explosion_Light", None, t, t, true);
                }
            }
        }
        if lightning {
            let positions: Vec<_> = ships.iter().filter(|(_, _, _, h, _, ms)| !h.destroyed && ms.is_none_or(|m| m.visible)).map(|(_, tf, ..)| tf.translation).collect();
            if let Some(a) = lightning_point(poly, offset, &positions, &mut rnd) {
                let b = (0..50).filter_map(|_| lightning_point(poly, offset, &positions, &mut rnd)).find(|b| a.distance(*b) >= LIGHTNING_MIN_LENGTH);
                if let Some(b) = b {
                    let hit = ships
                        .iter()
                        .filter_map(|(e, tf, ship, h, _, ms)| {
                            if h.destroyed || ms.is_some_and(|m| !m.visible) || !n.holds(tf.translation, offset) {
                                return None;
                            }
                            let inv = tf.to_matrix().inverse();
                            crate::combat::ship_segment_hit(&lib.classes[ship.class], h, inv.transform_point3(a), inv.transform_point3(b)).map(|(t, section)| (t, e, section))
                        })
                        .min_by(|x, y| x.0.total_cmp(&y.0));
                    if let Some((t, victim, section)) = hit {
                        let at = a.lerp(b, t);
                        strike.write(crate::combat::Strike { victim, damage: damage.0["lightning"].clone(), section });
                        sfx.write(crate::audio::Sfx { name: format!("Solar_Storm_Lightning_ShipImpact0{}", 1 + (rnd() * 6.0) as u32), at: Some(at), vol: 1.0, max: 800.0 });
                        flashes.write(StormFlash { at, from: a, to: b, hit: true });
                        if let Some(fxl) = fxl.as_deref() {
                            let tf = Transform::from_translation(at);
                            fx::spawn(&mut commands, fxl, "Lightning", None, tf, tf, true);
                        }
                    } else {
                        flashes.write(StormFlash { at: a.lerp(b, 0.5), from: a, to: b, hit: false });
                    }
                }
            }
        }
        // Sheet lightning inside the storm, heard when near.
        if storm.lightning
            && let Some(c) = centre
        {
            let r = rnd();
            if r < dt * 0.4 {
                sfx.write(crate::audio::Sfx { name: format!("Solar_Storm_Lightning0{}", 1 + (rnd() * 8.0) as u32 % 8), at: Some(c), vol: 0.8, max: 1500.0 }); // PROVISIONAL: lightning sound level and range are eyeballed
                flashes.write(StormFlash { at: c, from: c, to: c, hit: false });
            }
        }
    }
}

#[derive(Component)]
pub struct Cloud {
    sim: Sim,
    /// The effect that made this cloud ("Nebula", "SolarStorm").
    effect: String,
    radius: f32,
    age: f32,
    acc: f32,
    colours: [Vec<(f32, f32)>; 3],
    uv: Vec<[f32; 2]>,
    idx: Vec<u32>,
    sound_distance: f32,
    mesh: Option<Handle<Mesh>>,
    model: String,
    /// The nebula's group (its setup name): clouds travel that group's route like the meteor emitters ('nebula ride').
    route: MeteorEmitter,
    origin: Vec3,
    /// 'Set Nebula Fadeout Distance' factor of the last frame (1 = not faded).
    fade: f32,
}

impl Cloud {
    /// The effect that made the cloud ("Nebula", "SolarStorm"). Read-only, for the render profile.
    pub fn effect(&self) -> &str {
        &self.effect
    }
    /// Seconds the cloud's sim has run (its colour loop's clock). Read-only, for tests.
    #[cfg(test)]
    pub fn age(&self) -> f32 {
        self.age
    }
    /// The shell's mean vertex scale (1 = the mesh as authored): how far the cloud has swollen or shrunk. Read-only, for the render profile.
    pub fn breath(&self) -> f32 {
        if self.sim.v.is_empty() { 1.0 } else { self.sim.v.iter().map(|v| v.scale).sum::<f32>() / self.sim.v.len() as f32 }
    }
    /// The retail colour loop at the cloud's age, rgb (1 = the texture's own colour). Read-only, for the render profile.
    pub fn colour(&self) -> Vec3 {
        Vec3::from([0, 1, 2].map(|i| looped(&self.colours[i], self.age)))
    }
    /// How much of the cloud the mission's fadeout distance leaves (1 = all). Read-only, for the render profile.
    pub fn fade(&self) -> f32 {
        self.fade
    }
    /// The cloud's radius (the point set's magnitude), world units.
    pub fn radius(&self) -> f32 {
        self.radius
    }
    /// Where the map placed the cloud (it may have travelled since). Read-only, for the render profile.
    pub fn origin(&self) -> Vec3 {
        self.origin
    }

    /// An empty cloud of this effect and radius, for tests of code that reads one.
    #[cfg(test)]
    pub fn for_tests(effect: &str, radius: f32) -> Cloud {
        Cloud {
            sim: Sim::new(&[], Shift::default(), 1),
            effect: effect.into(),
            radius,
            age: 0.0,
            acc: 0.0,
            colours: Default::default(),
            uv: vec![],
            idx: vec![],
            sound_distance: 0.0,
            mesh: None,
            model: String::new(),
            route: MeteorEmitter { group: String::new(), next: 0, forward: true, started: false },
            origin: Vec3::ZERO,
            fade: 1.0,
        }
    }
}

/// Linear over the keys, repeating with the last key's time (the effect's colour loops start 0, end = last key).
fn looped(c: &[(f32, f32)], t: f32) -> f32 {
    let Some(&(end, _)) = c.last() else { return 1.0 };
    let t = if end > 0.0 { t % end } else { 0.0 };
    c.windows(2).find(|w| t <= w[1].0).map_or(c[0].1, |w| w[0].1 + (w[1].1 - w[0].1) * (t - w[0].0) / (w[1].0 - w[0].0).max(1e-6))
}

fn spawn_one(commands: &mut Commands, assets: &AssetServer, effect: &str, mesh_name: &str, pos: Vec3, radius: f32, sound: &str, sound_distance: f32, seed: u32, group: &str) {
    let Some(j) = crate::data::try_json(&assets_dir().join(format!("fx/{effect}.json"))) else { return };
    let chunk = &j["Primitive"][0]["CommonPropertiesChunk"];
    let Some((base, uv, idx)) = crate::data::mesh_geometry(assets_dir(), mesh_name) else { return };
    let rgb = &chunk["ColorFaderChunk"]["ColorInterpolator3Chunk"];
    commands.spawn((
        Scenario,
        Cloud {
            sim: Sim::new(&base, shift_params(&chunk["MeshChunk"]), seed),
            effect: effect.to_string(),
            radius,
            age: 0.0,
            acc: 0.0,
            colours: ["Value1Interpolator", "Value2Interpolator", "Value3Interpolator"].map(|k| crate::fx::curve_keys(&rgb[k])),
            uv,
            idx,
            sound_distance,
            mesh: None,
            model: crate::data::model(&format!("{mesh_name}.glb")),
            route: MeteorEmitter { group: group.into(), next: 0, forward: true, started: false },
            origin: pos,
            fade: 1.0,
        },
        Transform::from_translation(pos),
        Visibility::default(),
        AudioPlayer::new(assets.load(crate::audio::sound(sound))),
        PlaybackSettings::LOOP.with_volume(Volume::Linear(0.0)),
    ));
}

/// Nebula volumes of a battle's script (game x, y polygons): each 'Setup Nebula' names its polygon in the script's volumes.
/// PROVISIONAL: every setup counts for 'Unit is Within any Nebula', whatever its cloud or storm effect.
pub fn polygons(environment: &Value, volumes: &Value, shift: &StormShift) -> Vec<crate::rules::Region> {
    environment["nebulae"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|n| volumes[n["Polygon Name"].as_str().unwrap_or("")].is_array())
        .map(|n| {
            let mut polygon = crate::rules::Region::from_json(&volumes[n["Polygon Name"].as_str().unwrap_or("")]);
            let offset = shift.0.get(n["New Nebula Name"].as_str().unwrap_or("")).map_or(Vec3::ZERO, |s| s.0);
            polygon.0.iter_mut().for_each(|p| *p += Vec2::new(offset.x, -offset.z));
            polygon
        })
        .collect()
}

/// Forgets the last battle's nebula state at a battle start (`scenario::reset_sim`); `spawn` then sets up the new map's.
pub fn reset(world: &mut World) {
    world.remove_resource::<Storms>();
    world.remove_resource::<WeatherDamage>();
    world.insert_resource(StormShift::default());
    world.insert_resource(MeteorPlans::default());
    world.insert_resource(InNebula::default());
}

/// Spawns every nebula setup of a map (`map["nebulae"]`, tools/export_nebulae.py).
pub fn spawn(commands: &mut Commands, assets: &AssetServer, fxl: &fx::FxLib, map: &Value) {
    commands.insert_resource(Storms::from_json(&map["nebulae"]));
    let damage = crate::data::read_json(&assets_dir().join("data/nebula.json"));
    commands.insert_resource(WeatherDamage(serde_json::from_value(damage).expect("nebula weather damage tables")));
    commands.insert_resource(StormShift::default());
    let mut seed = 0x9e37_79b9u32;
    for n in map["nebulae"].as_array().into_iter().flatten() {
        let dist = n["sound_distance"].as_f64().unwrap_or(300.0) as f32;
        let points = |k: &str| n[k]["points"].as_array().cloned().unwrap_or_default();
        let radius = |p: &Value| p["magnitude"].as_f64().unwrap_or(0.0) as f32;
        if n["cloud"]["effect"] == "Nebula" {
            for p in points("cloud") {
                seed = seed.wrapping_mul(0x19660d).wrapping_add(0x3c6ef35f);
                spawn_one(commands, assets, "Nebula", "OvalNebula", game_to_bevy(&p["pos"]), radius(&p), "Ambience_Nebula", dist, seed, n["name"].as_str().unwrap_or_default());
            }
        }
        if n["storm"]["effect"] == "SolarStorm" {
            for p in points("storm") {
                seed = seed.wrapping_mul(0x19660d).wrapping_add(0x3c6ef35f);
                spawn_one(
                    commands,
                    assets,
                    "SolarStorm",
                    "GeoSolar",
                    game_to_bevy(&p["pos"]),
                    radius(&p),
                    "Ambience_SolarStorm_Loop",
                    dist,
                    seed,
                    n["name"].as_str().unwrap_or_default(),
                );
            }
        }
        if n["meteors"]["on"] == true {
            for p in points("meteors") {
                let pos = game_to_bevy(&p["pos"]);
                if let Some(e) = fx::spawn(commands, fxl, "MeteorStorm", None, Transform::from_translation(pos), Transform::from_translation(pos), false) {
                    let group = n["name"].as_str().unwrap_or_default().to_string();
                    commands.entity(e).insert(MeteorEmitter { group, next: 0, forward: true, started: false });
                }
            }
        }
    }
}

/// A ship inside a nebula whose cloud drains is slowed by how deep it is. The multiplier on top speed and
/// thrust is the 3-D distance to the cloud's centre over its radius, clamped to 0..1 (0 at the centre, 1 at the rim), instant and with
/// no recovery time; the deepest nebula counts. Not modelled: the hulls the original exempts.
pub fn depth_factor(distance: f32, radius: f32) -> f32 {
    if radius > 0.0 { (distance / radius).clamp(0.0, 1.0) } else { 1.0 }
}

fn slowdown(storms: Option<Res<Storms>>, shift: Res<StormShift>, lib: Res<crate::data::Library>, mut ships: Query<(&mut crate::Ship, &Transform)>) {
    let Some(storms) = storms else { return };
    for (mut ship, tf) in &mut ships {
        let mut q = 1.0f32;
        let fuel = lib.classes[ship.class].fuel;
        for n in &storms.0 {
            let Some(&(centre, radius)) = n.cloud.points.first().filter(|_| n.cloud.drain && !fuel) else { continue };
            let offset = shift.0.get(&n.name).copied().unwrap_or_default().0;
            if !n.holds(tf.translation, offset) {
                continue;
            }
            q = q.min(depth_factor(tf.translation.distance(centre + offset), radius));
        }
        if ship.sail_energy != q {
            ship.sail_energy = q;
        }
    }
}

pub fn plugin(app: &mut App) {
    app.add_message::<MeteorRoute>()
        .add_message::<StormFlash>()
        .init_resource::<MeteorPlans>()
        .init_resource::<StormShift>()
        .init_resource::<InNebula>()
        .add_systems(Update, update.run_if(in_state(crate::menu::Screen::Battle)))
        .add_systems(
            FixedUpdate,
            (route_meteors, move_meteors, storms, slowdown)
                .chain()
                .in_set(crate::battle::Step::Fields)
                .after(crate::field::integrate)
                .run_if(in_state(crate::menu::Screen::Battle)),
        );
}

fn update(
    active: Option<Res<crate::rules::BattleScript>>,
    mut commands: Commands,
    time: Res<Time>,
    assets: Res<AssetServer>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut mats: ResMut<Assets<fx::EffectMaterial>>,
    cam: Single<&GlobalTransform, (With<Camera3d>, With<crate::MainCamera>)>,
    mut clouds: Query<(Entity, &mut Cloud, &GlobalTransform, Option<&mut AudioSink>)>,
) {
    let cam = cam.translation();
    for (e, mut c, gt, sink) in &mut clouds {
        if c.mesh.is_none() {
            let m = meshes.add(crate::fx::placeholder_mesh());
            let mat = mats.add(fx::additive_material(assets.load(GltfAssetLabel::Texture(0).from_asset(c.model.clone()))));
            commands.entity(e).insert((Mesh3d(m.clone()), MeshMaterial3d(mat), NoFrustumCulling));
            c.mesh = Some(m);
        }
        c.acc += time.delta_secs().min(0.25);
        while c.acc >= TICK {
            c.acc -= TICK;
            c.age += TICK;
            c.sim.tick();
        }
        let centre = gt.translation();
        // 'Set Nebula Fadeout Distance': clouds fade out over that distance beyond it (PROVISIONAL linear ramp).
        let fade = active.as_ref().and_then(|s| s.script.nebula_fade).map_or(1.0, |d| (1.0 - ((cam.distance(centre) - c.radius) - d) / d.max(1.0)).clamp(0.0, 1.0));
        c.fade = fade;
        let rgb = [0, 1, 2].map(|i| looped(&c.colours[i], c.age) * fade);
        let (mut pos, mut uv, mut col) = (vec![], vec![], vec![]);
        for i in 0..c.sim.v.len() {
            let p = c.sim.pos(i);
            let world = p * c.radius * SIZE; // GLB positions are already Bevy axes
            // FADE_EDGES (PROVISIONAL): silhouettes fade, faces toward the camera stay solid.
            let facing = (centre + world - cam).normalize_or_zero().dot(world.normalize_or_zero()).abs();
            pos.push(world.to_array());
            uv.push([c.uv[i][0] + c.sim.spin, c.uv[i][1]]);
            // ONE/ONE ignores texture/colour alpha; edge fading modulates RGB instead.
            col.push([rgb[0] * facing, rgb[1] * facing, rgb[2] * facing, 1.0]);
        }
        if let Some(handle) = c.mesh.as_ref() {
            fx::set_ribbons_if_changed(&mut meshes, handle, pos, uv, col, c.idx.clone());
        }
        if let Some(mut sink) = sink {
            let distance = (cam.distance(centre) - c.radius).max(0.0);
            sink.set_volume(Volume::Linear(0.25 * (1.0 - distance / c.sound_distance).clamp(0.0, 1.0) * crate::menu::volume(crate::menu::Setting::Effects))); // PROVISIONAL: loop level 0.25 is eyeballed
        }
    }
}

#[cfg(test)]
mod tests;
