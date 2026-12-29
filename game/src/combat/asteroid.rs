//! Asteroids: scripted path motion, breakup on destruction and the demo field.
use super::*;

/// A breakup child, for drawing only. `slot` is its place in the parent's child list. `at` is where the parent broke.
/// The simulation does not read it: fragment count, colliders, motion, damage and timing are unchanged.
#[derive(Component, Copy, Clone, Debug)]
pub struct BreakShard {
    pub slot: u8,
    /// Where the parent broke.
    pub at: Vec3,
    /// The parent's full size (twice its radius), so chips can be a fraction of it.
    pub extent: f32,
    pub parent: Entity,
}

/// Ordinary asteroid state; authored strength, breakup and rule-driven physics (docs/re/asteroids.md).
#[derive(Component)]
#[require(crate::collision::Drift, crate::field::FieldVelocity)]
pub struct Asteroid {
    pub kind: String,
    /// TWT group from the map export; also the rules' owner of the rock. `id`: TWT world object id (fragments keep their parent's).
    pub group: String,
    pub id: i64,
    pub radius: f32,
    pub mass: f32,
    pub hp: f32,
    pub velocity: Vec3,
    /// The rock's speed cap: drawn at belt setup, or the speed a fragment or a ship contact gave it (docs/re/asteroids.md).
    pub speed: f32,
    /// The rock's own acceleration (the object definition's `acceleration`), applied along `thrust`.
    pub acceleration: f32,
    /// Direction of the push on the rock each tick: toward its current path point, or away from the ship that touched it.
    pub thrust: Vec3,
    pub axis: Vec3,
    pub tumble: f32,
    /// The rock's path controller: its own offset copy of the belt path and its 0.5 s think clock.
    pub follow: PathFollower,
}

impl Asteroid {
    pub fn angular_velocity(&self) -> Vec3 {
        self.axis * self.tumble
    }
    pub fn add_contact_spin(&mut self, delta: f32) {
        let spin = self.angular_velocity() + Vec3::Y * delta;
        self.tumble = spin.length();
        self.axis = spin.try_normalize().unwrap_or(Vec3::X);
    }
    pub fn new(kind: &str, group: &str, defs: &crate::data::AsteroidDefs) -> Option<Self> {
        let d = defs.0.get(kind)?;
        Some(Self {
            kind: kind.into(),
            group: group.into(),
            id: -1,
            radius: d.radius,
            mass: d.mass,
            hp: d.hp,
            velocity: Vec3::ZERO,
            speed: 0.0,
            acceleration: d.acceleration,
            thrust: Vec3::ZERO,
            axis: Vec3::X,
            tumble: 0.0,
            follow: PathFollower::default(),
        })
    }
    /// A 30 hit point rock at rest with no path (test worlds).
    #[cfg(test)]
    pub(crate) fn new_for_test() -> Self {
        Self {
            kind: "Asteroid_Med".into(),
            group: "rocks".into(),
            id: -1,
            radius: 1.0,
            mass: 20000.0,
            hp: 30.0,
            velocity: Vec3::ZERO,
            speed: 0.0,
            acceleration: 0.0,
            thrust: Vec3::ZERO,
            axis: Vec3::X,
            tumble: 0.0,
            follow: PathFollower::default(),
        }
    }
    /// Takes `amount` off the rock's hit points; true only on the positive to non-positive change.
    pub fn damage(&mut self, amount: f32) -> bool {
        if self.hp <= 0.0 {
            return false;
        }
        self.hp = (self.hp - amount).max(0.0);
        self.hp == 0.0
    }
    /// `damage` by the shooter/ramming ship `by` of player `side`: the `Destroyed` message to send when this hit broke the rock.
    pub fn strike(&mut self, amount: f32, by: Entity, side: Option<Side>, victim: Entity) -> Option<Destroyed> {
        self.damage(amount).then_some(Destroyed { by, victim, side })
    }
    pub fn unit(&self, e: Entity, tf: &Transform) -> crate::rules::Unit {
        crate::rules::Unit { name: self.kind.as_str().into(), owner: self.group.as_str().into(), alive: self.hp > 0.0, ..crate::rules::Unit::new(e, self.id, tf.translation) }
    }
}

/// A belt's speed and tumble intervals, drawn for each rock at its setup (`Setup Asteroid Belt`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BeltDraw {
    pub speed: [f32; 2],
    pub tumble: [f32; 2],
}

#[derive(Message)]
pub struct AsteroidSetup {
    pub units: Vec<Entity>,
    /// `Setup Asteroid Belt`'s draws; None for `Group to follow path`, which gives the rocks the path alone (#951).
    pub draw: Option<BeltDraw>,
    pub path: Vec<Vec3>,
    pub closest: bool,
    pub mode: PathMode,
}

pub use crate::waypoints::PathMode;
use crate::waypoints::{PathFollower, Think};

/// Belt setup and motion (docs/re/asteroids.md). Setup, in group order: each rock draws speed, tumble rate, direction (velocity and
/// speed cap) and tumble axis from the battle stream; then every rock gets its own offset path and the mode; then the start points.
/// Each tick a live rock takes its physics step, then its path controller thinks if its 0.5 s clock is due.
pub fn asteroid_motion(
    time: Res<Time>,
    mut setups: MessageReader<AsteroidSetup>,
    (mut rng, spawn_order): (ResMut<SimRng>, Query<&crate::scenario::SpawnIndex>),
    mut rocks: Query<(Entity, &mut Asteroid, &mut Transform, &mut crate::collision::Drift)>,
) {
    for setup in setups.read() {
        assert!(
            setup.draw.is_none_or(|d| d.speed.iter().chain(&d.tumble).all(|v| v.is_finite() && *v >= 0.0) && d.speed[0] <= d.speed[1] && d.tumble[0] <= d.tumble[1]),
            "Invalid asteroid setup intervals"
        );
        let group: Vec<Entity> =
            crate::scenario::in_spawn_order(&spawn_order, setup.units.iter().copied(), |e| *e).into_iter().filter(|e| rocks.get(*e).is_ok_and(|r| r.1.hp > 0.0)).collect();
        // `Group to follow path` (no draws) gives the path alone: the rocks keep their speed and tumble.
        for &e in group.iter().filter(|_| setup.draw.is_some()) {
            let Ok((_, mut rock, _, mut drift)) = rocks.get_mut(e) else { continue };
            let Some(d) = setup.draw else { continue };
            drift.0 = Vec3::ZERO; // A new rule-controlled velocity replaces previous contact motion.
            let speed = rng.range(d.speed[0], d.speed[1]);
            rock.tumble = rng.range(d.tumble[0], d.tumble[1]);
            rock.velocity = rng.direction() * speed;
            rock.speed = speed;
            rock.axis = rng.direction();
        }
        for &e in &group {
            let Ok((_, mut rock, tf, _)) = rocks.get_mut(e) else { continue };
            rock.follow.set(crate::waypoints::offset_path(&setup.path, tf.translation), 0, setup.mode);
        }
        if setup.closest && !group.is_empty() {
            let centroid = group.iter().filter_map(|e| rocks.get(*e).ok()).map(|r| r.2.translation).sum::<Vec3>() / group.len() as f32;
            for &e in &group {
                let Ok((_, mut rock, tf, _)) = rocks.get_mut(e) else { continue };
                rock.follow.next = crate::waypoints::find_closest_point(&setup.path, centroid, &rock.follow.path, tf.translation);
            }
        }
    }
    let dt = time.delta_secs();
    let now = time.elapsed_secs();
    for (e, mut rock, mut tf, _) in &mut rocks {
        if rock.hp <= 0.0 {
            continue;
        }
        let r = &mut *rock;
        physics(&mut tf.translation, &mut r.velocity, r.thrust, r.acceleration, r.speed, dt);
        // PROVISIONAL world-axis multiplication order; native axis-angle rate is recovered.
        tf.rotation = (Quat::from_axis_angle(r.axis, r.tumble * dt) * tf.rotation).normalize();
        if r.follow.due(now, crate::scenario::SpawnIndex::of(&spawn_order, e).0 as usize) {
            let think = r.follow.think(tf.translation);
            steer(&mut tf.translation, &mut r.thrust, think);
        }
    }
}

/// A rock acting on its controller's think: thrust = the unit vector to the point it aims at; a teleport moves it to the first
/// point and keeps velocity and thrust; no path keeps the thrust (a rock a ship touched flies away on it).
pub fn steer(pos: &mut Vec3, thrust: &mut Vec3, think: Think) {
    match think {
        Think::Aim(point) => {
            if let Some(dir) = (point - *pos).try_normalize() {
                *thrust = dir;
            }
        }
        Think::Teleport(first) => *pos = first,
        Think::Idle => {}
    }
}

/// One physics step of a rock (docs/re/asteroids.md): the position moves by the velocity it had, then the velocity gains
/// `acceleration x thrust x dt` and is cut back to the speed cap. The push is constant, so there is no slowing on approach.
pub fn physics(pos: &mut Vec3, velocity: &mut Vec3, thrust: Vec3, acceleration: f32, cap: f32, dt: f32) {
    *pos += *velocity * dt;
    *velocity += thrust * (acceleration * dt);
    *velocity = velocity.clamp_length_max(cap);
}

/// A ship touching a rock (docs/re/asteroids.md): the rock leaves its belt for good (waypoints cleared) and flies away from the
/// ship at a quarter of the centre distance per second; that is also its new speed cap, so the push keeps it there.
pub fn knock_off(rock: &mut Asteroid, rock_centre: Vec3, ship_centre: Vec3) {
    let away = rock_centre - ship_centre;
    rock.follow.clear();
    rock.velocity = away * 0.25;
    rock.speed = rock.velocity.length();
    rock.thrust = away.normalize_or_zero();
}

/// Waypoint following for the nebula's meteor emitters (belt rocks use `waypoints::PathFollower` and `physics`). PROVISIONAL: straight legs replace the native
/// path controller. Moves `pos` toward `path[*next]` by `speed * dt` and, on reaching it, applies
/// `mode` at the path end. Returns the velocity and whether the object has stopped for good (`to end` at the last point).
/// Callers must pass a non-empty path with `*next` in range.
pub fn follow_path(pos: &mut Vec3, path: &[Vec3], next: &mut usize, forward: &mut bool, mode: PathMode, speed: f32, dt: f32) -> (Vec3, bool) {
    let Some(&point) = path.get(*next) else { return (Vec3::ZERO, true) };
    let delta = point - *pos;
    let velocity = delta.normalize_or_zero() * speed;
    *pos += delta.normalize_or_zero() * (speed * dt).min(delta.length());
    if delta.length() > speed * dt {
        return (velocity, false);
    }
    let last = path.len() - 1;
    match (mode, *forward) {
        (_, true) if *next < last => *next += 1,
        (PathMode::Loop, true) => *next = 0,
        (PathMode::Teleport, true) => {
            *pos = path[0];
            *next = 1.min(last);
        }
        (PathMode::EndToEnd, true) => {
            *forward = false;
            *next = last.saturating_sub(1);
        }
        (PathMode::EndToEnd, false) if *next > 0 => *next -= 1,
        (PathMode::EndToEnd, false) => {
            *forward = true;
            *next = 1.min(last);
        }
        _ => return (Vec3::ZERO, true),
    }
    (velocity, false)
}

pub fn asteroid_deaths(
    mut commands: Commands,
    mut killed: MessageReader<Destroyed>,
    rocks: Query<(&Asteroid, &Transform, &crate::collision::Drift)>,
    defs: Res<crate::data::AsteroidDefs>,
    shapes: Res<crate::collision::Shapes>,
    assets: Res<AssetServer>,
    fxl: Res<FxLib>,
    (mut rng, spawn_order): (ResMut<SimRng>, Query<&crate::scenario::SpawnIndex>),
    mut sfx: MessageWriter<Sfx>,
    mut commanders: Query<&mut crate::ship::TargetSlot, With<crate::commands::Commander>>,
) {
    for death in crate::scenario::in_spawn_order(&spawn_order, killed.read(), |d| d.victim) {
        let Ok((parent, tf, drift)) = rocks.get(death.victim) else { continue };
        let def = &defs.0[&parent.kind];
        // PROVISIONAL: default effect scale and existing explosion pool until the native caller is fully traced.
        fx::spawn(&mut commands, &fxl, &def.effect, None, Transform::from_translation(tf.translation), Transform::from_translation(tf.translation), true);
        sfx.write(Sfx { name: "Explosion_Med01".into(), at: Some(tf.translation), vol: 1.0, max: 6000.0 });
        for (slot, kind) in def.children.iter().enumerate().filter(|(_, kind)| !kind.is_empty()) {
            let d = &defs.0[kind];
            let direction = [Vec3::X, Vec3::NEG_X, Vec3::NEG_Z, Vec3::Z, Vec3::Y, Vec3::NEG_Y, Vec3::ZERO, Vec3::ZERO, Vec3::ZERO, Vec3::ZERO][slot];
            // PROVISIONAL: interpret the native collision-size field as radius; fragment orientation starts at identity.
            let child_tf = Transform::from_translation(tf.translation + direction * d.radius * 1.1);
            // PROVISIONAL: children inherit the named rule group; native owner inheritance is confirmed, group insertion is not.
            let mut child = Asteroid::new(kind, &parent.group, &defs).unwrap();
            child.id = parent.id;
            // Native stationary-parent ejection range; moving-parent velocity inheritance remains provisional.
            child.velocity = parent.velocity + drift.0 + direction * (0.8 + rng.f() * d.mass / 60000.0 * 2.2);
            child.speed = child.velocity.length();
            child.axis = rng.direction();
            child.tumble = rng.f() * std::f32::consts::FRAC_PI_2;
            let mut entity = commands.spawn((crate::Scenario, child, child_tf, crate::data::scene(&assets, &format!("{}.glb", d.scene))));
            if let Some(body) = shapes.obstacle(kind, &child_tf) {
                entity.insert(body);
            }
            // Visual only: which slice of the parent this child is, and where the rock broke. Nothing in the simulation reads it.
            entity.insert(BreakShard { slot: slot as u8, at: tf.translation, extent: (parent.radius * 2.0).max(1.0), parent: death.victim });
        }
        // A command ship's attack click on the rock ends with it.
        for mut slot in &mut commanders {
            if slot.ordered().is_some_and(|o| o.0 == death.victim) {
                slot.0 = None;
            }
        }
        crate::queue_removal(&mut commands, death.victim);
    }
}

/// `--script asteroid`: frame a belt rock, then destroy it to smoke-test breakup and effects.
/// `--script asteroid-damage`: same framing, then take half the rock's hit points and leave it intact so crack drawing can be checked.
pub fn asteroid_demo(
    cfg: Res<crate::Config>,
    mut commands: Commands,
    mut orbit: ResMut<crate::Orbit>,
    player: Single<Entity, With<crate::PlayerShip>>,
    mut rocks: Query<(Entity, &mut Asteroid, &Transform, Option<&BreakShard>)>,
    mut selected: Local<Option<Entity>>,
    mut child: Local<Option<Entity>>,
    mut killed: MessageWriter<Destroyed>,
) {
    let damage_only = cfg.script == Some(crate::smoke::Script::AsteroidDamage);
    if cfg.script != Some(crate::smoke::Script::Asteroid) && !damage_only {
        return;
    }
    if cfg.frame == 90
        && let Some((e, _, tf, _)) = rocks.iter().find(|(_, a, _, _)| a.group == "Asteroid Belt" && a.kind == "Asteroid_Large")
    {
        *selected = Some(e);
        orbit.focus = Some(commands.spawn((crate::Scenario, *tf)).id());
        orbit.dist = 95.0;
        orbit.pitch = 0.35;
    }
    // After the break, frame one child rock so a later shot can show cracks on the split-off piece.
    if !damage_only
        && cfg.frame == 210
        && let Some((e, _, tf, _)) = rocks.iter().find(|(_, a, _, shard)| shard.is_some() && a.hp > 0.0)
    {
        *child = Some(e);
        orbit.focus = Some(commands.spawn((crate::Scenario, *tf)).id());
        orbit.dist = 55.0;
    }
    if !damage_only
        && cfg.frame == 230
        && let Some(e) = *child
        && let Ok((_, mut rock, _, _)) = rocks.get_mut(e)
    {
        let half = (rock.hp * 0.5).max(0.0);
        let _ = rock.strike(half, *player, Some(Side::Player), e);
    }
    if damage_only
        && cfg.frame == 120
        && let Some(e) = *selected
        && let Ok((_, mut rock, _, _)) = rocks.get_mut(e)
    {
        let half = (rock.hp * 0.5).max(0.0);
        let _ = rock.strike(half, *player, Some(Side::Player), e);
    }
    if !damage_only
        && cfg.frame == 180
        && let Some(e) = *selected
        && let Ok((_, mut rock, _, _)) = rocks.get_mut(e)
        && let Some(d) = rock.strike(f32::MAX, *player, Some(Side::Player), e)
    {
        killed.write(d);
    }
}

#[cfg(test)]
mod tests;
