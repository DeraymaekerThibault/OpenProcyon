//! Whales (docs/re/dragons.md "Space animals", #962): the ship physics with the whale's own hull, free in height, steered by a
//! 0.5 s think along a waypoint list (the belt rocks' path controller, `waypoints::PathFollower`) with the ship rudder law; a pitch bob
//! and a pitch trim that tilt the body, so its thrust climbs and dives; no avoidance; contact as a push apart by mass (`contact`).
use bevy::math::ops;
use bevy::prelude::*;
use serde_json::Value;

use crate::waypoints::{PathFollower, Think};

/// A whale's hull (`environment.whale.physics`, `Animal_SpaceWhale.wot`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hull {
    pub phys: crate::data::Physics,
    /// 'Max Dive Pitch': the bob's pitch rate at its peak (rad/s).
    pub dive_pitch: f32,
    /// 'Max Climb Pitch': the most the trim may tilt the body (rad).
    pub climb_pitch: f32,
    /// 'Dive Time': seconds of one half cycle of the bob.
    pub dive_time: f32,
}
impl Hull {
    /// The hull of an import made before it was exported (#962): the spec's rounded values (docs/re/dragons.md "Space animals"), not
    /// the retail record; an import has the exact ones.
    pub const FALLBACK: Hull = Hull {
        phys: crate::data::Physics { mass: 2000.0, thrust: 30000.0, max_speed: 11.1, rot_friction: 20.0, max_ang_acc: 30.5 },
        dive_pitch: 0.5,
        climb_pitch: 0.7,
        dive_time: 2.5,
    };
    /// From `environment.whale.physics`; a missing field keeps the fallback's.
    pub fn from_json(v: &Value) -> Hull {
        let r = Hull::FALLBACK;
        let num = |k: &str, d: f32| v[k].as_f64().map_or(d, |x| x as f32);
        Hull {
            phys: crate::data::Physics {
                mass: num("Mass", r.phys.mass),
                thrust: num("MaxThrust", r.phys.thrust),
                max_speed: num("MaxSpeed", r.phys.max_speed),
                rot_friction: num("RotationalFriction", r.phys.rot_friction),
                max_ang_acc: num("MaxAngularAcceleration", r.phys.max_ang_acc),
            },
            dive_pitch: num("Max Dive Pitch", r.dive_pitch),
            climb_pitch: num("Max Climb Pitch", r.climb_pitch),
            dive_time: num("Dive Time", r.dive_time),
        }
    }
    /// Steps of the bob's half cycle: trunc(Dive Time / 0.033).
    fn bob_steps(&self) -> u32 {
        (self.dive_time / crate::TICK_SECS).max(0.0) as u32
    }
}

/// A whale's movement state. Its velocity is the one the physics carries; `SpaceAnimal::velocity` shows it while the whale moves.
#[derive(Component, Clone)]
pub struct Swim {
    pub hull: Hull,
    /// The collision box (local, Bevy axes; the WOT's MinExtents/MaxExtents).
    pub bounds: [Vec3; 2],
    /// What a rule last set (`set_speed`): 0..1 of the top speed. 0 at creation, so a whale no rule sets never moves.
    pub throttle: f32,
    pub follow: PathFollower,
    velocity: Vec3,
    heading: f32,
    ang_vel: f32,
    /// The rudder the last think set, held until the next.
    rudder: f32,
    /// The point the last think steered for: what the trim climbs or dives toward.
    aim: Option<Vec3>,
    /// A `teleport loop` path finished: at the next think the whale is put here (its first point) and starts again.
    teleport: Option<Vec3>,
    /// The bob: its accumulated pitch, its step counter k (0..N-1) and its sign.
    bob: f32,
    k: u32,
    sign: f32,
    /// The trim's accumulated pitch.
    trim: f32,
    /// The draws made at its first tick: the swim clip's start phase (a fraction of the clip) and k's start.
    pub(crate) phase: Option<f32>,
}

impl Swim {
    pub fn new(hull: Hull, bounds: [Vec3; 2], heading: f32) -> Self {
        Swim {
            hull,
            bounds,
            throttle: 0.0,
            follow: PathFollower::default(),
            velocity: Vec3::ZERO,
            heading,
            ang_vel: 0.0,
            rudder: 0.0,
            aim: None,
            teleport: None,
            bob: 0.0,
            k: 0,
            sign: -1.0,
            trim: 0.0,
            phase: None,
        }
    }
    /// The rules' Velocity (a whole number of units per second) as the throttle: Velocity / top speed, held to 0..1. The top speed is the
    /// hull's max speed (a whale has no damage, crew or other speed factor).
    pub fn set_speed(&mut self, velocity: f32) {
        let top = self.hull.phys.max_speed;
        self.throttle = if top > 0.0 { (velocity.trunc() / top).clamp(0.0, 1.0) } else { 0.0 };
    }
    /// The two draws of its creation from the battle's stream: the clip's start phase in [0, 1) of its length, then the bob's step counter
    /// in [0, N-1]. PROVISIONAL: the order of the two draws is not read.
    pub fn draw(&mut self, rng: &mut crate::combat::Rng) {
        self.phase = Some(rng.f());
        let n = self.hull.bob_steps().max(1);
        self.k = (rng.f() * n as f32) as u32 % n;
    }
    /// Whether the physics runs: not while |throttle| < 0.01 (no movement, no bob, the clip stops).
    pub fn moving(&self) -> bool {
        self.throttle.abs() >= 0.01
    }
    /// The body's orientation: its heading, then its pitch (bob plus trim) about its side axis.
    pub fn rotation(&self) -> Quat {
        Quat::from_rotation_y(self.heading) * Quat::from_rotation_x(self.bob + self.trim)
    }
    /// The velocity the physics carries (zero while the whale is at rest).
    pub fn velocity(&self) -> Vec3 {
        if self.moving() { self.velocity } else { Vec3::ZERO }
    }

    /// One physics step of `dt` (docs/re/movement.md, the restricted-plane switch off): the rudder turns the heading through the ship
    /// turn law; the bob and the trim tilt the pitch; the thrust (throttle x MaxThrust along the body's forward axis, so a pitched body
    /// climbs or dives) against the linear drag (MaxThrust / Mass / MaxSpeed on the whole velocity) brings the velocity toward
    /// throttle x top speed along the forward axis; the position moves by the new velocity. Nothing while the whale is at rest.
    /// Returns whether it ran.
    pub fn step(&mut self, pos: &mut Vec3, dt: f32) -> bool {
        let ph = self.hull.phys;
        if !self.moving() || ph.max_speed <= 0.0 || ph.mass <= 0.0 {
            return false;
        }
        // PROVISIONAL: no crew factor on the turn (1.0; a ship without crew has 1.125): the whale has no crew.
        self.ang_vel += crate::ship::rudder_accel(self.rudder, 1.0, self.velocity.length(), self.ang_vel, &ph) * dt;
        self.heading += self.ang_vel * dt;
        self.bob_step(dt);
        self.trim_step(*pos);
        let forward = self.rotation() * Vec3::NEG_Z;
        let target = forward * (self.throttle * ph.max_speed);
        self.velocity = target + (self.velocity - target) * ops::exp(-ph.thrust / ph.mass / ph.max_speed * dt);
        *pos += self.velocity * dt;
        true
    }

    /// The bob: N = trunc(Dive Time / 0.033) steps a half cycle; pitch rate = sign x sin(k / N) x Max Dive Pitch, the body tilted by
    /// rate x dt; k counts 0..N-1, and at N it starts again with the sign flipped.
    fn bob_step(&mut self, dt: f32) {
        let n = self.hull.bob_steps();
        if n == 0 {
            return;
        }
        self.bob += self.sign * ops::sin(self.k as f32 / n as f32) * self.hull.dive_pitch * dt;
        self.k += 1;
        if self.k >= n {
            self.k = 0;
            self.sign = -self.sign;
        }
    }

    /// The trim toward the aim's height: error = tan(dz / horizontal distance to the aim) - (tan(fz / horizontal part of f) - bob), f the
    /// body's forward unit vector (tan of the plain ratios, as the original); past 0.05 the body tilts 0.005 rad more toward it, unless
    /// that takes the trim past Max Climb Pitch either way.
    fn trim_step(&mut self, pos: Vec3) {
        let Some(aim) = self.aim else { return };
        let to = aim - pos;
        let forward = self.rotation() * Vec3::NEG_Z;
        let (across, flat) = (to.with_y(0.0).length(), forward.with_y(0.0).length());
        if across <= 0.0 || flat <= 0.0 {
            return;
        }
        let error = ops::tan(to.y / across) - (ops::tan(forward.y / flat) - self.bob);
        if error.abs() > 0.05 {
            let trim = self.trim + 0.005 * error.signum();
            if trim.abs() <= self.hull.climb_pitch {
                self.trim = trim;
            }
        }
    }

    /// One think at `pos`: a finished `teleport loop` puts the whale on its first point and starts again; then the path controller
    /// (arrival by crossing, the follow mode past the last point) and, while the path runs, the rudder for the point it aims at:
    /// rudder = heading error / 20 degrees, held to +-1, kept until the next think. No path: nothing changes. The heights of the points
    /// are not steered to (the trim climbs toward them).
    pub fn think(&mut self, pos: &mut Vec3) {
        if let Some(first) = self.teleport.take() {
            *pos = first;
        }
        match self.follow.think(*pos) {
            Think::Idle => {}
            Think::Teleport(first) => self.teleport = Some(first),
            Think::Aim(point) => {
                self.aim = Some(point);
                // On the point itself (just teleported there) there is no bearing: the rudder stays.
                if (point - *pos).with_y(0.0).length_squared() > 0.0 {
                    let error = crate::geom::angdiff(crate::geom::heading_of(point - *pos), self.heading);
                    self.rudder = (error / crate::ship::HELM_FULL).clamp(-1.0, 1.0);
                }
            }
        }
    }
    /// A new path from a rule (`flock`): the path, start index and mode; a finished `teleport loop` and the old aim are dropped.
    pub fn set_path(&mut self, path: Vec<Vec3>, next: usize, mode: crate::waypoints::PathMode) {
        self.follow.set(path, next, mode);
        (self.teleport, self.aim) = (None, None);
    }
    /// Teleported (`Teleport Group/Unit`): a pending `teleport loop` jump is dropped, so the rule's position stands.
    pub fn placed(&mut self) {
        self.teleport = None;
    }
}

/// 'Setup Space Animal Flock' (and `Group to follow path`) for the whales of a group at `at`: each member's own path, the path moved by
/// its offset from the group's centroid (all three axes, read when the rule runs), and the start index: with `closest` the path point
/// nearest the centroid (3-D, first on ties), the same for every member, else 0. PROVISIONAL: `Group to follow path` on whales is read as
/// building the list the same way.
pub fn flock(at: &[Vec3], path: &[Vec3], closest: bool) -> (Vec<Vec<Vec3>>, usize) {
    if at.is_empty() {
        return (vec![], 0);
    }
    let centroid = at.iter().sum::<Vec3>() / at.len() as f32;
    let start = if closest { (0..path.len()).min_by(|&a, &b| path[a].distance_squared(centroid).total_cmp(&path[b].distance_squared(centroid))).unwrap_or(0) } else { 0 };
    (at.iter().map(|p| path.iter().map(|q| *q + (*p - centroid)).collect()).collect(), start)
}

/// How far box `a` moves away from box `b` in full (`collision::tree::push`): None when they do not touch.
fn touch(a: &crate::collision::tree::Box3, b: &crate::collision::tree::Box3) -> Option<Vec3> {
    crate::collision::tree::overlap(b, a).map(crate::collision::tree::push).filter(|p| *p != Vec3::ZERO)
}

/// Splits the full push `push` of a body of mass `ma` away from one of mass `mb` (None: it cannot move) into the two moves: the first
/// by push x mb / (ma + mb), the second by -push x ma / (ma + mb).
fn share(push: Vec3, ma: f32, mb: Option<f32>) -> (Vec3, Vec3) {
    match mb {
        // Two massless bodies (a mod's hull): half each.
        Some(mb) if ma + mb <= 0.0 => (push * 0.5, -push * 0.5),
        Some(mb) => (push * (mb / (ma + mb)), -push * (ma / (ma + mb))),
        None => (push, Vec3::ZERO),
    }
}

/// A whale's contact this tick (docs/re/collision.md "Dragons and whales in contact"), after the ships' collision pass: against a ship, a
/// rock or another whale both bodies are pushed apart along the horizontal contact normal by depth x |cos| (the share of the boxes'
/// 3-D least-penetration normal that is horizontal), each by the other's share of the two masses; against land or a base only the whale
/// is pushed out. No speed change, no damage, no sound; once per tick. Hidden (by the rules), destroyed or non-collidable (`Ghost`) bodies
/// do not touch. A ship that does not move in the ships' pass (pinned, docked, held in a cinematic) does not move here either: the whale
/// takes the whole push. PROVISIONAL: the order of the pairs (each whale in creation order: land, ships, rocks; then whale against whale)
/// is not read; a wreck counts as land (only the whale moves), where the original pushes a wreck and a whale apart by mass.
#[expect(clippy::type_complexity, reason = "Bevy queries spelled out where they are used")]
pub(crate) fn contact(
    lib: Res<crate::combat::Library>,
    shapes: Option<Res<crate::collision::Shapes>>,
    mission: Option<Res<crate::rules::BattleScript>>,
    mut whales: Query<(Entity, &crate::environment::SpaceAnimal, &Swim, &mut Transform), (Without<crate::Ship>, Without<crate::combat::Asteroid>)>,
    mut ships: Query<
        (
            Entity,
            &crate::Ship,
            &mut Transform,
            &crate::combat::Health,
            Option<&crate::docking::Docker>,
            Has<crate::collision::Pinned>,
            Has<crate::collision::Ghost>,
            Option<(&crate::campaign::MissionShip, &crate::helm::Order, &crate::helm::Helmsman)>,
        ),
        Without<crate::environment::SpaceAnimal>,
    >,
    mut rocks: Query<
        (Entity, &crate::combat::Asteroid, &mut Transform, &mut crate::collision::Obstacle, Option<&Visibility>, Has<crate::collision::Ghost>),
        (Without<crate::Ship>, Without<crate::environment::SpaceAnimal>),
    >,
    land: Query<
        (Entity, &crate::collision::Obstacle, Option<&Visibility>, Has<crate::collision::Ghost>),
        (Without<crate::Ship>, Without<crate::combat::Asteroid>, Without<crate::environment::SpaceAnimal>),
    >,
    (spawn_order, scenery_order): (Query<&crate::scenario::SpawnIndex>, Query<&crate::scenario::SceneryIndex>),
) {
    use crate::collision::tree::Box3;
    let order = crate::scenario::in_spawn_order(&spawn_order, whales.iter().filter(|w| w.1.visible).map(|w| w.0), |e| *e);
    if order.is_empty() {
        return;
    }
    let shown = |v: Option<&Visibility>| v != Some(&Visibility::Hidden);
    // As the ships' pass: in a cinematic every ship stops except one on an authored route.
    let cinematic = mission.as_deref().is_some_and(|m| m.script.nis && m.opening.is_none());
    let ship_order = crate::scenario::in_spawn_order(&spawn_order, ships.iter().map(|s| s.0), |e| *e);
    let rock_order = crate::scenario::in_spawn_order(&spawn_order, rocks.iter().map(|r| r.0), |e| *e);
    let land_order: Vec<Entity> = {
        let mut v: Vec<_> = land.iter().map(|(e, ..)| (scenery_order.get(e).ok().copied(), e)).collect();
        v.sort_by_key(|(i, _)| *i);
        v.into_iter().map(|(_, e)| e).collect()
    };
    for &w in &order {
        let Ok((_, _, swim, mut tf)) = whales.get_mut(w) else { continue };
        let (bounds, mass) = (swim.bounds, swim.hull.phys.mass);
        for (_, obstacle, v, ghost) in land.iter_many(&land_order).flatten() {
            if shown(v)
                && !ghost
                && let Some(push) = crate::collision::push_out(bounds, &tf, obstacle)
            {
                tf.translation += push;
            }
        }
        for &s in &ship_order {
            let Ok((_, ship, mut stf, hp, docker, pinned, ghost, ms)) = ships.get_mut(s) else { continue };
            // The rules' visibility, not the drawn one (a cloak hides a ship from one viewer only).
            if hp.destroyed || ghost || ms.is_some_and(|(m, ..)| !m.visible) {
                continue;
            }
            let class = &lib.classes[ship.class];
            let Some(full) = touch(&Box3::placed(bounds, &tf), &Box3::placed(class.collision_bounds, &stf)) else { continue };
            let held = cinematic && !ms.is_some_and(|(_, o, hm)| (hm.stop_at_end || o.looping().is_some()) && !ship.waypoints.is_empty());
            let fixed = pinned || held || docker.is_some_and(|d| d.gliding() || d.is_docked());
            let (mine, theirs) = share(full, mass, (!fixed).then_some(class.phys.mass));
            tf.translation += mine;
            stf.translation += theirs;
        }
        for &r in &rock_order {
            let Ok((_, rock, mut rtf, mut obstacle, v, ghost)) = rocks.get_mut(r) else { continue };
            let Some(rock_bounds) = shapes.as_deref().and_then(|s| s.bounds(&rock.kind)) else { continue };
            if rock.hp <= 0.0 || ghost || !shown(v) {
                continue;
            }
            let Some(full) = touch(&Box3::placed(bounds, &tf), &Box3::placed(rock_bounds, &rtf)) else { continue };
            let (mine, theirs) = share(full, mass, Some(rock.mass));
            tf.translation += mine;
            rtf.translation += theirs;
            obstacle.translate(theirs);
        }
    }
    for i in 0..order.len() {
        for j in i + 1..order.len() {
            let Ok([(_, _, sa, mut ta), (_, _, sb, mut tb)]) = whales.get_many_mut([order[i], order[j]]) else { continue };
            let Some(full) = touch(&Box3::placed(sa.bounds, &ta), &Box3::placed(sb.bounds, &tb)) else { continue };
            let (a, b) = share(full, sa.hull.phys.mass, Some(sb.hull.phys.mass));
            ta.translation += a;
            tb.translation += b;
        }
    }
}

#[cfg(test)]
mod tests;
