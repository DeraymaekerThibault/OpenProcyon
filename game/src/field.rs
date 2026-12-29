//! Field forces: black holes, etherium currents and gravity charge wells (docs/re/effects.md "Black holes", docs/re/nebula-landmark.md
//! "Etherium currents", docs/re/gunnery.md "Gravity charge well"). Each field's law stays with its owner (`blackhole::Pull`,
//! `environment::Current`, `combat::lob::GravWell`); this module owns the one routine every field force goes through and the
//! separate field velocity it drives.
//!
//! The shared routine: a force is cut to its part in the hull's horizontal plane (hulls are level in the simulation, so the
//! world's), scaled by the object's response g and divided by its mass ([`FieldVelocity::push`] with [`ship_response`],
//! [`ROCK_RESPONSE`] or [`TORPEDO_RESPONSE`] over mass). Once per tick the gathered acceleration feeds the field velocity
//! ([`FieldVelocity::step`]): a -= k v; v += dt a; position += dt v; a = 0; a field velocity under [`SNAP`] is set to 0. A
//! not-movable object (`collision::Pinned`) gathers the force and steps its velocity but its position writes are dropped.
//! A force at a point of a hull also turns it: [`yaw_push`] (the rigid-box torque and +-60 limit of ship contacts).
//!
//! Tick order: [`forces`] (every field adds its force, the hole's core kills), then [`integrate`], both in `Step::Fields`; a
//! further field force (the nebula wind) goes between the two.
use bevy::prelude::*;

use crate::blackhole::{Pull, Swallowed};
use crate::collision::Pinned;
use crate::combat::lob::GravWell;
use crate::combat::{Asteroid, Destroyed, Shell};
use crate::environment::Current;
use crate::{Health, Ship};

/// A field velocity under this (units/s) is set to 0 each tick, so a pull of less than `SNAP / dt` (3.0 units/s² at 30 Hz) only
/// creeps the object one tick's worth of it.
pub const SNAP: f32 = 0.1;
/// Response g of a rock: its acceleration is force x 0.1 / mass (rock mass from its definition).
pub const ROCK_RESPONSE: f32 = 0.1;
/// Response g of a torpedo: force x 0.6 / mass (the torpedo's physics mass).
pub const TORPEDO_RESPONSE: f32 = 0.6;
/// Drag rate of a rock's field velocity (1/s). PROVISIONAL: a rock's rate is not read. No retail field gives a rock more than
/// 0.4 units/s², far under the snap, so it never keeps a field velocity; the rate only stops a modded light rock from drifting forever.
pub const ROCK_RATE: f32 = 1.0;
/// Lever arm of the current's yaw push: the push acts this far ahead of the hull's centre.
const CURRENT_LEVER: f32 = 10.0;
/// The current's yaw push is this fraction of its force, times |cos| of the angle between the push and the hull's forward axis.
const CURRENT_YAW: f32 = 0.1;

/// The velocity fields give an object, beside its own (engine, belt or guidance) velocity; `accel` gathers this tick's forces.
#[derive(Component, Default, Clone, Copy, Debug, PartialEq)]
pub struct FieldVelocity {
    pub velocity: Vec3,
    pub accel: Vec3,
}

impl FieldVelocity {
    /// The shared force routine: `force` (Bevy axes) cut to the horizontal plane, times `per_force` (the response g over the
    /// object's mass: [`ship_response`], `ROCK_RESPONSE / mass`, `TORPEDO_RESPONSE / mass`).
    pub fn push(&mut self, force: Vec3, per_force: f32) {
        self.accel += force.with_y(0.0) * per_force;
    }

    /// One tick of `dt` with the object's drag rate `rate` (1/s): the displacement to add to its position (drop it for a
    /// not-movable object). The gathered acceleration is used up.
    pub fn step(&mut self, rate: f32, dt: f32) -> Vec3 {
        self.accel -= self.velocity * rate;
        self.velocity += self.accel * dt;
        let step = self.velocity * dt;
        self.accel = Vec3::ZERO;
        if self.velocity.length() < SNAP {
            self.velocity = Vec3::ZERO;
        }
        step
    }
}

/// Acceleration per unit of field force on a ship (also whales and dragons in the original): min(0.31546 x bow, 0.0005 x mass) /
/// mass, `bow` the collision box's forward extent (`blackhole::hull_factor`).
pub fn ship_response(class: &crate::data::Class) -> f32 {
    crate::blackhole::hull_factor(class.bow, class.phys.mass)
}

/// A hull's own drag rate k = MaxThrust / (MaxSpeed x Mass) (1/s).
pub fn drag_rate(phys: &crate::data::Physics) -> f32 {
    phys.thrust / (phys.max_speed * phys.mass).max(1e-6)
}

/// Turn acceleration (rad/s², limited to +-60) on a ship of `class` from `force` (Bevy axes, absolute) acting at `lever` (world
/// offset from the hull's centre): the rigid-box torque of ship contacts, `collision::turn_accel` with the force per unit mass.
/// Add it times the tick to `Ship::ang_vel`. The bow turns toward a force applied ahead of the centre.
pub fn yaw_push(class: &crate::data::Class, lever: Vec3, force: Vec3) -> f32 {
    crate::collision::turn_accel(lever, force / class.phys.mass, crate::collision::box_size(class))
}

/// The current's yaw push on a hull heading `forward` (unit, horizontal) under a push `unit` (unit, horizontal) of `magnitude`:
/// 0.1 x magnitude x |cos| along the push, 10 units ahead of the centre.
fn current_yaw(class: &crate::data::Class, forward: Vec3, unit: Vec3, magnitude: f32) -> f32 {
    yaw_push(class, forward * CURRENT_LEVER, unit * (CURRENT_YAW * magnitude * unit.dot(forward).abs()))
}

type HoleQuery<'w, 's> = Query<'w, 's, (Entity, &'static Transform, &'static Pull), (Without<Ship>, Without<Asteroid>, Without<Shell>)>;
type WellQuery<'w, 's> = Query<'w, 's, (&'static Transform, &'static GravWell), (Without<Ship>, Without<Asteroid>, Without<Shell>, Without<crate::Joining>)>;

/// Every field adds its force to the objects it touches, and a hole's core destroys ships and rocks. Fields have no friend/foe
/// filter and do not look at a ship's state (under way, docked, sinking, towed or pinned); hidden ships are skipped. Mines,
/// ordinary shells, whales and dragons are in none of the three fields.
pub fn forces(
    mut commands: Commands,
    lib: Res<crate::combat::Library>,
    (holes, wells, currents): (HoleQuery, WellQuery, Query<&Current>),
    mut ships: Query<(
        Entity,
        &mut Ship,
        &Transform,
        &mut Health,
        &mut FieldVelocity,
        Option<&mut crate::cloak::Cloak>,
        &crate::campaign::MissionShip,
        (Has<Pinned>, Option<&crate::docking::Docker>),
    )>,
    mut rocks: Query<(Entity, &mut Asteroid, &Transform, &mut FieldVelocity, Option<&Visibility>), Without<Ship>>,
    mut torpedoes: Query<(&Shell, &Transform, &mut FieldVelocity), (Without<Ship>, Without<Asteroid>)>,
    (time, mut broken, spawn_order): (Res<Time>, MessageWriter<Destroyed>, Query<&crate::scenario::SpawnIndex>),
) {
    let dt = time.delta_secs();
    for (e, mut ship, tf, mut health, mut field, mut cloak, mission, (pinned, docker)) in &mut ships {
        if !mission.visible {
            continue;
        }
        let class = &lib.classes[ship.class];
        let g = ship_response(class);
        let at = tf.translation;
        for (_, hole, pull) in &holes {
            match pull.at(hole.translation, at) {
                Some(force) => field.push(force, g),
                None => {
                    // The core: the hull's core hit points go to 0 every tick it is inside (the destruction itself begins once).
                    if !health.destroyed {
                        commands.entity(e).insert(Swallowed); // combat::deaths sinks it with no credit
                    }
                    health.core = 0.0;
                }
            }
        }
        for (well, w) in &wells {
            let to_centre = (well.translation - at).with_y(0.0);
            if to_centre.length() < w.radius {
                // A cloaked ship inside a gravity charge's well is ordered to decloak every tick.
                if let Some(c) = cloak.as_deref_mut() {
                    c.stop();
                }
                field.push(to_centre.normalize_or_zero() * w.force(to_centre.length()), g);
            }
        }
        let forward = Vec3::new(-bevy::math::ops::sin(ship.heading), 0.0, -bevy::math::ops::cos(ship.heading));
        for c in &currents {
            let Some((unit, magnitude)) = c.push(at) else { continue };
            field.push(unit * magnitude, g);
            // PROVISIONAL: a hull the helm does not steer (pinned or docked) takes no yaw push, so no turn rate builds up undamped.
            if !pinned && !docker.is_some_and(crate::docking::Docker::is_docked) {
                ship.ang_vel += current_yaw(class, forward, unit, magnitude) * dt;
            }
        }
    }
    // Rocks in spawn order: a rock the core destroys sends its `Destroyed` in a fixed order.
    for re in crate::scenario::in_spawn_order(&spawn_order, rocks.iter().map(|r| r.0), |e| *e) {
        let Ok((_, mut rock, tf, mut field, visible)) = rocks.get_mut(re) else { continue };
        // PROVISIONAL: a hidden rock is left alone (as by collisions), so the core never breaks a rock the rules have not shown.
        if rock.hp <= 0.0 || visible == Some(&Visibility::Hidden) {
            continue;
        }
        let per_force = ROCK_RESPONSE / rock.mass.max(1e-6);
        for (hole_e, hole, pull) in &holes {
            match pull.at(hole.translation, tf.translation) {
                Some(force) => field.push(force, per_force),
                // The core takes all the rock's hit points; the killer is the hole (no owner, so nobody is credited).
                None => {
                    let hp = rock.hp;
                    if let Some(d) = rock.strike(hp, hole_e, None, re) {
                        broken.write(d);
                    }
                }
            }
        }
        for (well, w) in &wells {
            let to_centre = (well.translation - tf.translation).with_y(0.0);
            if to_centre.length() < w.radius {
                field.push(to_centre.normalize_or_zero() * w.force(to_centre.length()), per_force);
            }
        }
    }
    for (shell, tf, mut field) in &mut torpedoes {
        let Some(mass) = shell.is_torpedo().then(|| lib.bullets.get(shell.bullet())).flatten().and_then(|b| b.physics.as_ref()).map(|p| p.mass) else { continue };
        let per_force = TORPEDO_RESPONSE / mass.max(1e-6);
        // A hole's core does nothing to a torpedo.
        for (_, hole, pull) in &holes {
            if let Some(force) = pull.at(hole.translation, tf.translation) {
                field.push(force, per_force);
            }
        }
        for (well, w) in &wells {
            let to_centre = (well.translation - tf.translation).with_y(0.0);
            if to_centre.length() < w.radius {
                field.push(to_centre.normalize_or_zero() * w.force(to_centre.length()), per_force);
            }
        }
        // PROVISIONAL: no yaw push on a torpedo (the remake has no box for it; its heading follows its guidance).
        for c in &currents {
            if let Some((unit, magnitude)) = c.push(tf.translation) {
                field.push(unit * magnitude, per_force);
            }
        }
    }
}

/// One tick of every field velocity: ships at their hull's drag rate, torpedoes at their physics' rate, rocks at `ROCK_RATE`.
/// Not-movable objects keep their velocity but do not move. PROVISIONAL: a torpedo's field move is not swept for hits (the shell
/// sweep covers its own flight only) and its guidance does not see it.
pub fn integrate(
    time: Res<Time>,
    lib: Res<crate::combat::Library>,
    mut ships: Query<(&Ship, &mut Transform, &mut FieldVelocity, Has<Pinned>)>,
    mut rocks: Query<(&mut Transform, &mut FieldVelocity, Has<Pinned>), (With<Asteroid>, Without<Ship>)>,
    mut torpedoes: Query<(&Shell, &mut Transform, &mut FieldVelocity), (Without<Ship>, Without<Asteroid>)>,
) {
    let dt = time.delta_secs();
    for (ship, mut tf, mut field, pinned) in &mut ships {
        if *field == FieldVelocity::default() {
            continue;
        }
        let step = field.step(drag_rate(&lib.classes[ship.class].phys), dt);
        if !pinned {
            tf.translation += step;
        }
    }
    for (mut tf, mut field, pinned) in &mut rocks {
        if *field == FieldVelocity::default() {
            continue;
        }
        let step = field.step(ROCK_RATE, dt);
        if !pinned {
            tf.translation += step;
        }
    }
    for (shell, mut tf, mut field) in &mut torpedoes {
        if *field == FieldVelocity::default() {
            continue;
        }
        let rate = lib.bullets.get(shell.bullet()).and_then(|b| b.physics.as_ref()).map_or(0.0, drag_rate);
        tf.translation += field.step(rate, dt);
    }
}

#[cfg(test)]
mod tests;
