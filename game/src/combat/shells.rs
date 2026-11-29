//! Shells in flight: motion, torpedo guidance, point defence, hits on ships, bases, scenery and asteroids, and their damage.
use super::*;
use crate::Nearest;
use bevy::math::ops;

#[derive(Component)]
pub struct Shell {
    pub(super) vel: Vec3,
    pub(super) age: f32,
    pub(super) lifetime: f32,
    /// Downward acceleration (units/s^2): the firing gun's `GunDef::shell_gravity`, 0 for straight-flying shells.
    pub(super) gravity: f32,
    pub(super) bullet: String,
    /// The bullet is a torpedo (`BulletDef::torpedo`).
    pub(super) torpedo: bool,
    pub side: Side,
    pub(super) shooter: Entity,
    pub(super) target: Option<Entity>,
    pub(super) angular_velocity: f32,
    pub(super) payload: Payload,
    /// Lob and mine shells: the point they were fired at (a lob bursts descending through its height; a mine settles there).
    pub(super) aim: Option<Vec3>,
    /// Fired by a point-defence gun at a torpedo or mine.
    pub(super) pd: bool,
    /// Remaining projectile hitpoints (`BulletDef::hitpoints`); point-defence bolts wear torpedoes and mines down.
    pub(super) hp: f32,
    /// A warning shot ('Set Group/Unit Warning Shot Mode'): no damage.
    pub(super) harmless: bool,
    /// Fired by a base's guns: its hits on ships take no outgoing difficulty factor (`combat::difficulty`).
    pub(super) base: bool,
    /// The firing gun's ricochet factor for the range band it was fired in (`ricochet_chance`).
    pub(super) ricochet: f32,
    /// A mine's last target pick (`MINE_RESCAN`).
    pub(super) mine_scan: MineScan,
}
/// When a mine last picked a target (its age then) and whom.
#[derive(Clone, Copy, Default)]
pub(super) struct MineScan {
    at: f32,
    prey: Option<Entity>,
}
/// Seconds between a mine's target picks.
const MINE_RESCAN: f32 = 5.0;
impl Shell {
    /// The bullet type it is (`BulletDef` key, e.g. `Bullet_CannonBall_Heavy`).
    pub fn bullet(&self) -> &str {
        &self.bullet
    }
    /// Its bullet type and velocity (Bevy axes), for the battle trace.
    pub fn class_and_velocity(&self) -> (&str, Vec3) {
        (&self.bullet, self.vel)
    }
}

/// Core damage of one hit on a destroyed vital section: `roll` x (sum of core% over destroyed vital sections) / 100.
pub(super) fn core_bleed(class: &Class, hp: &Health, roll: f32) -> f32 {
    let pct: f32 = class.sections.iter().zip(&hp.sections).filter(|(s, h)| s.vital && **h <= 0.0).map(|(s, _)| s.core_pct).sum();
    (roll * pct / 100.0).round()
}

/// One point-defence bolt against a torpedo or mine: it loses the bolt's hitpoints; true once it is destroyed.
pub(super) fn wear_down(threat_hp: &mut f32, bolt_hp: f32) -> bool {
    *threat_hp -= bolt_hp;
    *threat_hp <= 0.0
}

/// One tick's altitude adjustment of a homing torpedo at height `y` toward a target at `target_y`.
pub(super) fn torpedo_height_step(y: f32, target_y: f32) -> f32 {
    let dz = target_y - y;
    if dz.abs() > 0.05 { (y + 0.025 * dz.signum()).clamp(-3.0, 3.0) } else { y }
}

/// One tick of a homing torpedo's guidance.
/// Native launch coast (0.5 s), 20-degree rudder saturation and lead inside 100 units; native WOT physics.
/// PROVISIONAL: uses the remake's planar integrator; the native invalidation timer and altitude tick scheduling remain approximate.
pub(super) fn guide_torpedo(
    mut position: Vec3,
    velocity: &mut Vec3,
    spin: &mut f32,
    age: f32,
    target: Option<(Vec3, Vec3)>,
    thrust: bool,
    physics: &crate::data::Physics,
    dt: f32,
) -> Vec3 {
    let steps = (dt * 60.0).ceil().max(1.0) as usize;
    let h = dt / steps as f32;
    for i in 0..steps {
        let speed = velocity.with_y(0.0).length();
        let mut heading = crate::geom::heading_of(*velocity);
        let mut rudder = 0.0;
        if age + i as f32 * h >= 0.5
            && let Some((point, target_velocity)) = target
        {
            let distance = point.distance(position);
            let aim = point + if distance < 100.0 { target_velocity * (distance / speed.max(0.01)) } else { Vec3::ZERO };
            let delta = aim - position;
            let want = crate::geom::heading_of(delta);
            rudder = (crate::angdiff(want, heading) / 20.0f32.to_radians()).clamp(-1.0, 1.0);
            // Once per tick, a homing torpedo steps its height 0.025 toward the target's when the two
            // differ by more than 0.05, bounded to +/-3 units.
            if i == 0 {
                position.y = torpedo_height_step(position.y, point.y);
            }
        }
        let mut acceleration = rudder * physics.max_ang_acc * (1.0 - 1.0 / (0.1 * speed + 1.0));
        if speed > 0.67 * physics.max_speed {
            acceleration /= 3.0;
        } else if speed < 0.33 * physics.max_speed {
            acceleration *= 5.0 / 3.0;
        }
        acceleration -= spin.signum() * *spin * *spin * physics.rot_friction;
        *spin += acceleration.clamp(-60.0, 60.0) * h;
        heading += *spin * h;
        let speed = crate::approach_speed(speed, if thrust { physics.max_speed } else { 0.0 }, physics.thrust / physics.mass / physics.max_speed, h);
        *velocity = Vec3::new(-ops::sin(heading), 0.0, -ops::cos(heading)) * speed;
        position += *velocity * h;
    }
    position
}

/// What one shell hit on a ship section did beyond the lost hit points.
pub(super) struct ShipHit {
    /// Initial strength of a fire that started.
    pub(super) fire: Option<f32>,
    /// The section went from alive to destroyed with this hit.
    pub(super) lost: bool,
}

/// The `Damage_` sound pool of a section material (`material_key`), None where the original has none.
pub(super) fn damage_pool(key: &str) -> Option<&'static str> {
    match key {
        "Wood" | "Reinforced" => Some("Wood"),
        "Iron" => Some("Metal"),
        "Cloth" => Some("Sail"),
        "Stone" => Some("Stone"),
        _ => None,
    }
}

pub(super) fn damage_sfx(pool: &str, at: Vec3, rng: &mut Rng) -> Sfx {
    Sfx { name: format!("Damage_{pool}0{}", rng.variant(5)), at: Some(at), vol: 1.0, max: 600.0 }
}

/// `Invulnerable Percent` (rules' Set Group/Unit Vulnerability) as a hull floor: hits and fires do their full damage, but neither the
/// core nor any section drops below that share of its hit points through them (1.0: no damage, no fires), so a protected ship keeps
/// its sails, masts, helm and guns. PROVISIONAL: inferred from the campaign's values (mission 4's towed tender at 0.1 after an 80%
/// damage action, the player held at 10% through scripted chases, 45% through mission 3's storm); not verified against the original.
/// A part already below the floor (`before`) stays where it is.
pub(super) fn floor_hull(class: &Class, hp: &mut Health, before: (f32, &[f32]), invuln: f32) {
    if invuln <= 0.0 {
        return;
    }
    hp.core = hp.core.max(before.0.min(invuln * class.core_hp));
    for ((now, was), sec) in hp.sections.iter_mut().zip(before.1).zip(&class.sections) {
        *now = now.max(was.min(invuln * sec.hp));
    }
}

/// One section roll: uniform in `lo..hi`, rounded to a whole number of hit points.
pub(super) fn damage_roll(lo: f32, hi: f32, rng: &mut Rng) -> f32 {
    rng.range(lo, hi).round()
}

pub(super) fn apply_ship_hit(class: &Class, hp: &mut Health, k: usize, damage: [f32; 5], invuln: f32, fire_free: bool, rng: &mut Rng) -> ShipHit {
    let [lo, hi, _crit, fire_p, fire_str] = damage;
    let protected = invuln >= 1.0;
    let scale = if protected { 0.0 } else { 1.0 };
    let (was, core, secs) = (hp.sections[k], hp.core, hp.sections.clone());
    // The roll is rounded to a whole number (nearest; the rounding mode is not confirmed), after the
    // difficulty factor has scaled `lo` and `hi`.
    let roll = damage_roll(lo, hi, rng);
    hp.sections[k] = (was - scale * roll).max(0.0);
    // Retail ignition roll per hit: chance > 0 and roll <= chance starts a fire of the bullet's initial strength.
    let fire = (!protected && fire_p > 0.0 && rng.f() <= fire_p && hp.sections[k] > 0.0 && fire_free).then_some(fire_str);
    // Retail: every hit that leaves a vital section at 0 HP (the killing hit and later ones) takes
    // a fresh damage roll x the summed core% of all destroyed vital sections / 100 off the core (rounding provisional).
    if !protected && class.sections[k].vital && hp.sections[k] == 0.0 {
        hp.core -= core_bleed(class, hp, rng.range(lo, hi));
    }
    if hp.sections[k] == 0.0 {
        spill(class, hp, k, 0.4 * roll * scale, &mut vec![k]);
    }
    floor_hull(class, hp, (core, &secs), invuln);
    ShipHit { fire, lost: was > 0.0 && hp.sections[k] == 0.0 }
}

/// A shell's `roll` on base part `k`: base parts take the same hit routine as hulls, so a part left at 0 spills to its neighbours.
/// The parts this hit brought down. PROVISIONAL: no difficulty factor (not measured for bases).
pub(super) fn apply_base_hit(class: &Class, hp: &mut Health, k: usize, roll: f32) -> Vec<usize> {
    let was_up: Vec<bool> = hp.sections.iter().map(|h| *h > 0.0).collect();
    hp.sections[k] = (hp.sections[k] - roll).max(0.0);
    if hp.sections[k] == 0.0 {
        spill(class, hp, k, 0.4 * roll, &mut vec![k]);
    }
    (0..was_up.len()).filter(|j| was_up[*j] && hp.sections[*j] == 0.0).collect()
}

/// The material effect a struck section throws (decoded): wood and reinforced wood splinter, stone throws chunks, iron and cloth
/// nothing; only for shells whose upper damage on that material is over 10. The caller rolls the 50 % chance.
fn splinter_fx(key: &str, upper: f32) -> Option<&'static str> {
    match key {
        _ if upper <= 10.0 => None,
        "Wood" | "Reinforced" => Some("Splintering_Wood"),
        "Stone" => Some("Rock_Chunks"),
        _ => None,
    }
}

/// A base part brought down plays its destruct effect at once at the effect's point in the base frame (start times are ignored on
/// this path), or `ShipExplosion_Medium` at the part's centre when it has none (decoded). The explosion sound and debris come
/// from `damage_fx`.
pub(super) fn base_parts_burst(commands: &mut Commands, fxl: &FxLib, class: &Class, btf: &Transform, fallen: Vec<usize>) {
    for sec in fallen.into_iter().map(|j| &class.sections[j]) {
        let (name, local) = match sec.destruct.as_ref().and_then(|d| d.fx.as_deref().map(|n| (n, d.point))) {
            Some((n, point)) => (n, point),
            None => ("ShipExplosion_Medium", (sec.min + sec.max) / 2.0),
        };
        let at = Transform::from_translation(btf.transform_point(local));
        fx::spawn(commands, fxl, name, None, at, at, true);
    }
}

/// The chance a shell striking a section glances off it unharmed, from the gun's range-band factor,
/// the section's material and the angle in degrees between the shell's flight (relative to the target) reversed and the face's normal
/// (0 head-on, 90 grazing).
pub(super) fn ricochet_chance(factor: f32, material: &str, angle: f32) -> f32 {
    let m = match material {
        "Reinforced" => 25.0,
        "Iron" | "Stone" => 50.0,
        "Cloth" => -100.0,
        _ => 0.0,
    };
    ((factor + m + angle) / 100.0).clamp(0.0, 1.0)
}

fn ricochet_sound(sfx: &mut MessageWriter<Sfx>, bd: &BulletDef, key: &str, at: Vec3) {
    if let Some(name) = bd.ricochet_snd.get(key) {
        sfx.write(Sfx { name: name.clone(), at: Some(at), vol: 1.0, max: 600.0 });
    }
}

/// Rolls a ricochet for shell `s` striking a face with world normal `n` at `at`, `target` the struck body's velocity. On a
/// ricochet the shell mirrors off the face at 0.6 of its speed, keeps flying and plays its ricochet sound for the material.
/// PROVISIONAL: the small extra effect the original also plays is not identified; the sound's range is the warning shot's.
#[allow(clippy::too_many_arguments)]
fn ricochet(s: &mut Shell, tf: &mut Transform, bd: &BulletDef, key: &str, at: Vec3, n: Vec3, target: Vec3, force: bool, rng: &mut Rng, sfx: &mut MessageWriter<Sfx>) -> bool {
    let angle = (target - s.vel).angle_between(n).to_degrees();
    // `force`: a mine meeting an allied hull glances off whatever the roll says (the roll is still drawn).
    if s.harmless || (rng.f() >= ricochet_chance(s.ricochet, key, angle) && !force) {
        return false;
    }
    s.vel = (s.vel - 2.0 * s.vel.dot(n) * n) * 0.6;
    tf.translation = at + n * 0.05;
    tf.look_to(s.vel, Vec3::Y);
    ricochet_sound(sfx, bd, key, at);
    true
}

/// A hit that leaves its section at 0 hit points (already dead or not) passes 0.4 x its damage on
/// to every neighbouring section, and on from any of those left at 0, each section once per hit.
fn spill(class: &Class, hp: &mut Health, k: usize, damage: f32, seen: &mut Vec<usize>) {
    for &n in &class.sections[k].adjacent {
        if seen.contains(&n) || n >= hp.sections.len() {
            continue;
        }
        seen.push(n);
        hp.sections[n] = (hp.sections[n] - damage).max(0.0);
        if damage > 0.0 && class.sections[n].vital && hp.sections[n] == 0.0 {
            hp.core -= core_bleed(class, hp, damage);
        }
        if hp.sections[n] == 0.0 {
            spill(class, hp, n, 0.4 * damage, seen);
        }
    }
}

/// What a shell struck, for the `EffectStarted` message of its impact effect: the ship or base and the outward surface normal where
/// the hit routine found one (a rock, a dragon or the ground have none: the effect then keeps facing back along the flight).
#[derive(Clone, Copy, Default)]
pub(super) struct Surface {
    pub body: Option<Entity>,
    pub normal: Option<Vec3>,
    pub material: Option<&'static str>,
}

/// The bullet's impact effect at `at`, facing back along its flight. On a ship (`host`) it is attached to the hull, so it rides along
/// with the ship (decoded) instead of staying where the ship was. `struck` tells the profile blocks what was hit (presentation only).
pub(super) fn hit_fx(commands: &mut Commands, fxl: &FxLib, bd: &BulletDef, at: Vec3, vel: Vec3, host: Option<(Entity, &Transform)>, struck: Surface) {
    if let Some(n) = &bd.hit_fx {
        let t = Transform::from_translation(at).looking_to(-vel, Vec3::Y);
        let origin = fx::Origin { forward: struck.normal, host: struck.body.or(host.map(|h| h.0)), material: struck.material, ..default() };
        spawn_on(commands, fxl, n, t, host, origin);
    }
}

/// Spawns effect `name` at world pose `world`, parented to `host` when given.
fn spawn_on(commands: &mut Commands, fxl: &FxLib, name: &str, world: Transform, host: Option<(Entity, &Transform)>, origin: fx::Origin) {
    match host {
        Some((ship, stf)) => {
            let local = Transform::from_matrix(stf.to_matrix().inverse() * world.to_matrix());
            fx::spawn_with(commands, fxl, name, Some(ship), local, world, true, origin);
        }
        None => {
            fx::spawn_with(commands, fxl, name, None, world, world, true, origin);
        }
    }
}

pub(super) type ShipTargets<'w, 's> = Query<
    'w,
    's,
    (Entity, &'static Transform, &'static Ship, &'static mut Health, &'static mut Fires, Option<&'static crate::campaign::MissionShip>, Option<&'static crate::collision::Drift>),
    Without<crate::lifeboats::Lifeboat>,
>;

/// How long a shell's rejection list holds its firer, and the period at which the list is emptied again: the list is checked every
/// tick and emptied on the first tick whose age since the last reset is 1.0 s or more (31 ticks of 0.033 s, so 1.023 s).
pub(super) const REJECTION_RESET: f32 = 1.0;

/// Whether a shell of age `age` (the sum of its ticks) still cannot touch its firer. Only the firer is on the list, and the first
/// reset empties it for good, so the exemption is the shell's first second; after that the firer is struck like any other object.
pub(super) fn firer_exempt(age: f32) -> bool {
    age < REJECTION_RESET
}

/// The nearest ship the segment `p0..p1` strikes. `skip` is what the shell's rejection list rules out.
pub(super) fn nearest_ship_hit(ships: &ShipTargets, lib: &Library, skip: impl Fn(Entity, Side) -> bool, p0: Vec3, p1: Vec3) -> Option<(Entity, f32, usize, Vec3)> {
    let mut best: Option<(Entity, f32, usize, Vec3)> = None;
    for (entity, tf, ship, hp, _, mission, _) in ships.iter() {
        if hp.destroyed || skip(entity, ship.side) || mission.is_some_and(|m| !m.visible) {
            continue;
        }
        let class = &lib.classes[ship.class];
        if segment_distance(tf.translation, p0, p1) > class.hull_bound * tf.scale.max_element() {
            continue;
        }
        let inv = tf.to_matrix().inverse();
        let (a, b) = (inv.transform_point3(p0), inv.transform_point3(p1));
        if let Some((t, section)) = ship_segment_hit(class, hp, a, b)
            && best.as_ref().is_none_or(|hit| t < hit.1)
        {
            best = Some((entity, t, section, p0 + (p1 - p0) * t));
        }
    }
    best
}

pub(super) fn shells(
    mut commands: Commands,
    time: Res<Time>,
    lib: Res<Library>,
    fxl: Res<FxLib>,
    (mut rng, spawn_order, difficulty): (ResMut<SimRng>, Query<&crate::scenario::SpawnIndex>, super::DamageScale),
    mut sfx: MessageWriter<Sfx>,
    mut hits: MessageWriter<Hit>,
    mut destroyed: MessageWriter<Destroyed>,
    mut rocks: Query<(Entity, &Transform, &mut Asteroid, &crate::collision::Drift), Without<Shell>>,
    animals: Query<(Entity, &Transform, &crate::environment::SpaceAnimal), Without<Shell>>,
    mut bases: Query<(Entity, &Transform, &ArmedBase, &mut Health, &crate::campaign::MissionBase, Option<&BaseSide>), (Without<Shell>, Without<Ship>)>,
    table: crate::alliance::Hostility,
    mut q: Query<(Entity, &mut Shell, &mut Transform), (Without<Ship>, Without<crate::Joining>)>,
    // Shells pass through lifeboats (no weapon-vs-lifeboat response is registered in the original; PROVISIONAL, docs/re/lifeboats.md §2.4).
    mut ships: ShipTargets,
    mut detonate: MessageWriter<Detonate>,
    (mut dragons, mut scars, mut shoot, land): (
        Query<&mut crate::dragons::Dragon>,
        MessageWriter<crate::decals::Scar>,
        MessageWriter<Shoot>,
        Query<(Entity, &crate::collision::Obstacle, Option<&Visibility>), (Without<Shell>, Without<Ship>, Without<Asteroid>)>,
    ),
) {
    let dt = time.delta_secs();
    // Torpedoes and mines in flight, for point-defence intercepts; each is shot down at most once.
    let threats: Vec<(Entity, Vec3, Side)> =
        q.iter().filter(|(_, s, _)| s.torpedo || matches!(s.payload, Payload::Mine { .. })).map(|(e, s, t)| (e, t.translation, s.side)).collect();
    let mut threat_hp: std::collections::HashMap<Entity, f32> = q.iter().filter(|(e, ..)| threats.iter().any(|t| t.0 == *e)).map(|(e, s, _)| (e, s.hp)).collect();
    let mut downed: Vec<Entity> = vec![];
    for (e, mut s, mut tf) in crate::scenario::in_spawn_order(&spawn_order, q.iter_mut(), |x| x.0) {
        if downed.contains(&e) {
            continue;
        }
        let p0 = tf.translation;
        let bd = &lib.bullets[&s.bullet];
        let rising = s.vel.y >= 0.0;
        s.vel.y -= s.gravity * dt;
        // A Nova mortar splits at the top of its arc into five secondaries (each a star blast when it comes down), with a flash.
        if matches!(s.payload, Payload::Nova) && rising && s.vel.y < 0.0 {
            let at = Transform::from_translation(p0);
            fx::spawn(&mut commands, &fxl, "Lancer_Muzzle_Flash", None, at, at, true);
            sfx.write(Sfx { name: "Weapon_Novamortar_Detonate".into(), at: Some(p0), vol: 1.0, max: 900.0 });
            for vel in lob::nova_split(s.vel) {
                let (bullet, side, shooter, target, gravity, aim, ricochet) = (lob::NOVA_SECONDARY.into(), s.side, s.shooter, s.target, s.gravity, s.aim, s.ricochet);
                shoot.write(Shoot { bullet, from: p0, vel, side, shooter, target, gravity, aim, ricochet });
            }
            crate::queue_removal(&mut commands, e);
            continue;
        }
        // Mines (MineAI sight, MinePhysics max speed): home on the nearest hostile ship in sight, else coast to rest at the drop point.
        // PROVISIONAL: the original's mine steering/drag is unknown.
        if let Payload::Mine { sight, speed } = s.payload {
            // A mine picks its target only every MINE_RESCAN seconds, the first time that long after it was
            // laid, and between picks keeps chasing the stored one while it is alive and not cloaked.
            if s.age - s.mine_scan.at > MINE_RESCAN {
                s.mine_scan.at = s.age;
                s.mine_scan.prey = ships
                    .iter()
                    .filter(|(_, t, sh, h, _, m, _)| {
                        !h.destroyed && table.hostile(sh.side, s.side) && m.is_none_or(|m| m.visible) && t.translation.distance(p0) < sight + lib.classes[sh.class].radius
                    })
                    .map(|(se, t, ..)| (se, t.translation))
                    .nearest_to(p0, |a| a.1)
                    .map(|a| a.0);
            }
            let prey = s.mine_scan.prey.and_then(|c| ships.get(c).ok()).filter(|(_, _, _, h, _, m, _)| !h.destroyed && m.is_none_or(|m| m.visible)).map(|(_, t, ..)| t.translation);
            s.vel = match prey {
                Some(p) => s.vel.lerp((p - p0).normalize_or_zero() * speed, (3.0 * dt).min(1.0)),
                None if s.aim.is_none_or(|a| a.distance(p0) < 2.0) || s.age > 3.0 => s.vel * ops::exp(-1.5 * dt),
                None => s.vel,
            };
        }
        let p1 = if let Some(physics) = &bd.physics {
            let target = s
                .target
                .and_then(|target| ships.get(target).ok())
                .filter(|(_, _, ship, health, _, mission, _)| !health.destroyed && table.hostile(ship.side, s.side) && mission.is_none_or(|m| m.visible))
                .map(|(_, tf, ship, _, _, _, drift)| {
                    let point = tf.transform_point(lib.classes[ship.class].homing_point);
                    let velocity = Vec3::new(-ops::sin(ship.heading), 0.0, -ops::cos(ship.heading)) * ship.speed + drift.map_or(Vec3::ZERO, |d| d.0);
                    (point, velocity)
                })
                .or_else(|| {
                    s.target.and_then(|target| rocks.get(target).ok()).filter(|(_, _, rock, _)| rock.hp > 0.0).map(|(_, tf, rock, drift)| (tf.translation, rock.velocity + drift.0))
                })
                .or_else(|| s.target.and_then(|target| animals.get(target).ok()).filter(|(_, _, animal)| animal.visible).map(|(_, tf, animal)| (tf.translation, animal.velocity)));
            // A torpedo whose target is gone (destroyed, despawned, released or cloaked) keeps its thrust and flies straight on until
            // its lifetime ends, then goes off with its impact (#712). PROVISIONAL: the reporter's play of the original; the decoded
            // reading had it cut thrust and come to rest, which in play reads as a torpedo hanging in space.
            if target.is_none() {
                s.target = None;
            }
            let mut velocity = s.vel;
            let mut spin = s.angular_velocity;
            let position = guide_torpedo(p0, &mut velocity, &mut spin, s.age, target, true, physics, dt);
            s.vel = velocity;
            s.angular_velocity = spin;
            position
        } else {
            p0 + s.vel * dt
        };
        s.age += dt;
        // Point defence: the bolt meets a hostile torpedo or mine on its way and is spent; the threat loses the bolt's hitpoints and
        // is destroyed at zero. PROVISIONAL: hitpoint-for-hitpoint exchange inferred from the WOT values, not verified in the original.
        if s.pd
            && let Some(&(te, tp, _)) = threats.iter().find(|t| t.2 != s.side && !downed.contains(&t.0) && segment_distance(t.1, p0, p1) < 2.5)
        // PROVISIONAL: point-defence hit radius 2.5 is eyeballed
        {
            crate::queue_removal(&mut commands, e);
            let at = Transform::from_translation(tp);
            if wear_down(threat_hp.entry(te).or_insert(1.0), s.hp) {
                downed.push(te);
                crate::queue_removal(&mut commands, te);
                fx::spawn(&mut commands, &fxl, "Explosion_Light", None, at, at, true);
                sfx.write(Sfx { name: "Explosion_Med01".to_string(), at: Some(tp), vol: 0.8, max: 600.0 });
            } else if let Some(fx_name) = &bd.hit_fx {
                fx::spawn(&mut commands, &fxl, fx_name, None, at, at, true);
            }
            continue;
        }
        let exempt = firer_exempt(s.age).then_some(s.shooter);
        // Islands and bases: every projectile's step is swept against their collision triangles, so
        // nothing beyond the first land it meets can be hit; an island's or base's own shots leave it freely for the first
        // second (the firer is on the shell's rejection list). A gun tower's section a hair past the surface still counts.
        let ground = land.iter().filter(|(oe, _, v)| exempt != Some(*oe) && *v != Some(&Visibility::Hidden)).filter_map(|(_, o, _)| o.segment_hit(p0, p1)).min_by(f32::total_cmp);
        let p1 = ground.map_or(p1, |t| p0.lerp(p1, (t + 0.5 / p0.distance(p1).max(1e-3)).min(1.0))); // PROVISIONAL: the 0.5-unit overshoot past the surface is eyeballed
        // Lob shells burst where they come down through the height they were aimed at.
        if let Some(a) = s.aim.filter(|a| !matches!(s.payload, Payload::Mine { .. }) && s.vel.y < 0.0 && p1.y <= a.y) {
            let t = if (p0.y - p1.y).abs() > 1e-4 { ((p0.y - a.y) / (p0.y - p1.y)).clamp(0.0, 1.0) } else { 1.0 };
            detonate.write(Detonate { bullet: s.bullet.clone(), at: p0.lerp(p1, t), shooter: Some(s.shooter), owner: Some((s.side, s.base)) });
            crate::queue_removal(&mut commands, e);
            continue;
        }
        // A shell has no side test against ships; only its rejection list, which holds the firer for the
        // first second, keeps it off a hull. Allied hulls are struck like enemy ones; only a mine glances off an allied hull (below).
        let hit = nearest_ship_hit(&ships, &lib, |ship, _| exempt == Some(ship), p0, p1);
        let best = hit.map(|(_, t, section, at)| (t, section, at));
        let best_ship = hit.map(|(entity, ..)| entity);
        let rock = rocks
            .iter()
            .filter(|(_, _, rk, _)| rk.hp > 0.0)
            .filter_map(|(re, rtf, rk, _)| seg_sphere(p0, p1, rtf.translation, rk.radius).map(|t| (t, re)))
            .min_by(|a, b| a.0.total_cmp(&b.0));
        let animal = animals
            .iter()
            .filter(|(ae, _, a)| a.visible && !a.dead && exempt != Some(*ae))
            .filter_map(|(ae, atf, a)| seg_sphere(p0, p1, atf.translation, a.radius).map(|t| (t, ae)))
            .min_by(|a, b| a.0.total_cmp(&b.0));
        if let Some((t, ae)) = animal.filter(|a| best.as_ref().is_none_or(|b| a.0 < b.0) && rock.is_none_or(|r| a.0 < r.0)) {
            hits.write(Hit { shooter: s.shooter, victim: ae });
            // Dragons have one 'Dragon Scale' section (500 HP). PROVISIONAL: whales have no exported strength/damage model; impacts
            // consume shells but do not invent ship-style HP.
            if let Ok(mut d) = dragons.get_mut(ae)
                && !s.harmless
            {
                let [lo, hi, ..] = bd.damage["Dragon"];
                // Retail rolls the same difficulty factor against a dragon as against a computer ship (decoded; not measured on a dragon).
                d.hurt(rng.range(lo, hi).round() * difficulty.of(Some((s.shooter, s.side)), None, s.base));
            }
            hit_fx(&mut commands, &fxl, bd, p0 + (p1 - p0) * t, s.vel, None, Surface::default());
            crate::queue_removal(&mut commands, e);
            continue;
        }
        if let Some((t, re)) = rock.filter(|r| best.as_ref().is_none_or(|b| r.0 < b.0)) {
            let at = p0 + (p1 - p0) * t;
            let [lo, hi, ..] = bd.damage["Stone"];
            hits.write(Hit { shooter: s.shooter, victim: re });
            if let Ok((_, _, mut rk, _)) = rocks.get_mut(re) {
                if let Some(d) = rk.strike(rng.range(lo, hi), s.shooter, re) {
                    destroyed.write(d);
                } else {
                    sfx.write(Sfx { name: format!("Damage_Stone0{}", rng.variant(5)), at: Some(at), vol: 1.0, max: 600.0 });
                }
            }
            hit_fx(&mut commands, &fxl, bd, at, s.vel, None, Surface::default());
            crate::queue_removal(&mut commands, e);
            continue;
        }
        // Island gun towers: hit only by the side the base's owner is hostile to (neutral islands let shells pass).
        let base_hit = bases
            .iter()
            .filter(|(.., hp, mb, side)| !hp.destroyed && table.base_side(Some(mb), *side).is_some_and(|b| table.hostile(b, s.side)))
            .filter_map(|(be, btf, ab, bhp, ..)| {
                let class = &lib.classes[ab.class];
                let inv = btf.to_matrix().inverse();
                let (a, b) = (inv.transform_point3(p0), inv.transform_point3(p1));
                // A destroyed mission part (building, ring) no longer stops shells.
                class
                    .sections
                    .iter()
                    .enumerate()
                    .filter(|(k, sec)| !sec.mission || bhp.sections[*k] > 0.0)
                    .filter_map(|(k, sec)| seg_mesh(a, b, sec).map(|t| (t, k, be)))
                    .min_by(|x, y| x.0.total_cmp(&y.0))
            })
            .min_by(|x, y| x.0.total_cmp(&y.0));
        if let Some((t, k, be)) = base_hit.filter(|b| best.as_ref().is_none_or(|x| b.0 < x.0))
            && let Ok((_, btf, ab, mut hp, ..)) = bases.get_mut(be)
        {
            let sec = &lib.classes[ab.class].sections[k];
            let key = material_key(&sec.material);
            let [lo, hi, ..] = bd.damage[key];
            let at = p0 + (p1 - p0) * t;
            let inv = btf.to_matrix().inverse();
            let normal = seg_mesh_hit(inv.transform_point3(p0), inv.transform_point3(p1), sec).map(|(_, n)| (btf.rotation * n).normalize());
            if let Some(n) = normal
                && ricochet(&mut s, &mut tf, bd, key, at, n, Vec3::ZERO, false, &mut rng, &mut sfx)
            {
                continue;
            }
            hits.write(Hit { shooter: s.shooter, victim: be });
            let class = &lib.classes[ab.class];
            let fallen = apply_base_hit(class, &mut hp, k, rng.range(lo, hi));
            sfx.write_batch(bd.impact_sound(key, at, &mut rng));
            base_parts_burst(&mut commands, &fxl, class, btf, fallen);
            hit_fx(&mut commands, &fxl, bd, at, s.vel, None, Surface { body: Some(be), normal, material: Some(key) });
            // Decoded: a struck wood section splinters and a stone one throws chunks, half the time (the original also needs the
            // hit within 300 of the camera; not gated here, far hits are unseen anyway).
            if let Some(name) = splinter_fx(key, hi).filter(|_| rng.f() < 0.5) {
                let t = Transform::from_translation(at);
                fx::spawn(&mut commands, &fxl, name, None, t, t, true);
            }
            // A star mortar bursts where it struck, after its direct hit.
            if matches!(s.payload, Payload::Blast { .. }) {
                detonate.write(Detonate { bullet: s.bullet.clone(), at, shooter: Some(s.shooter), owner: Some((s.side, s.base)) });
            }
            crate::queue_removal(&mut commands, e);
            continue;
        }
        // A shell striking a hull section may glance off it unharmed (all shells, bursting ones too).
        let mut hull_normal = None;
        if let (Some((_, k, at)), Some(si)) = (best, best_ship)
            && let Ok((_, stf, ship, _, _, _, drift)) = ships.get(si)
        {
            let class = &lib.classes[ship.class];
            let inv = stf.to_matrix().inverse();
            let hull = Vec3::new(-ops::sin(ship.heading), 0.0, -ops::cos(ship.heading)) * ship.speed + drift.map_or(Vec3::ZERO, |d| d.0);
            let key = material_key(&class.sections[k].material);
            hull_normal = seg_mesh_hit(inv.transform_point3(p0), inv.transform_point3(p1), &class.sections[k]).map(|(_, n)| (stf.rotation * n).normalize());
            // A mine bounces off any ship allied with the mine's side (its own included).
            let allied_hull = matches!(s.payload, Payload::Mine { .. }) && table.allied(s.side, ship.side);
            if let Some(n) = hull_normal
                && ricochet(&mut s, &mut tf, bd, key, at, n, hull, allied_hull, &mut rng, &mut sfx)
            {
                continue;
            }
        }
        // A gravity charge bursts on the hull it strikes, a Nova is spent there (star mortars hit, then burst, below); warning shots
        // splash harmlessly.
        if let (Some((_, k, at)), true) = (best, s.harmless || matches!(s.payload, Payload::Nova | Payload::Grav { .. })) {
            if s.harmless {
                // A warning shot glances off: the bullet's ricochet sound for the struck material.
                let material = best_ship.and_then(|si| ships.get(si).ok()).map(|x| lib.classes[x.2.class].sections[k].material.clone()).unwrap_or_default();
                let key = material_key(&material);
                ricochet_sound(&mut sfx, bd, key, at);
                hit_fx(&mut commands, &fxl, bd, at, s.vel, None, Surface::default());
            } else if !matches!(s.payload, Payload::Nova) {
                detonate.write(Detonate { bullet: s.bullet.clone(), at, shooter: Some(s.shooter), owner: Some((s.side, s.base)) });
            }
            crate::queue_removal(&mut commands, e);
            continue;
        }
        if let (Some((_, k, at)), Some(si)) = (best, best_ship) {
            let (se, stf, ship, mut hp, mut fires, mission, _) = ships.get_mut(si).unwrap();
            let scale = difficulty.of(Some((s.shooter, s.side)), Some((se, ship.side)), s.base);
            let target = ShipTarget { entity: se, transform: stf, class: &lib.classes[ship.class], invuln: mission.map_or(0.0, |m| m.invuln) };
            let surface = Surface { body: Some(se), normal: hull_normal, material: Some(material_key(&target.class.sections[k].material)) };
            hit_ship(&mut commands, &fxl, &mut rng, (&mut sfx, &mut hits, &mut scars), bd, &s, target, &mut hp, &mut fires, k, at, 1.0, scale);
            hit_fx(&mut commands, &fxl, bd, at, s.vel, Some((se, stf)), surface);
            if matches!(s.payload, Payload::Blast { .. }) {
                detonate.write(Detonate { bullet: s.bullet.clone(), at, shooter: Some(s.shooter), owner: Some((s.side, s.base)) });
            }
            crate::queue_removal(&mut commands, e);
        } else if let Some(t) = ground {
            // Land: the shot is spent with its impact; explosive and lobbed shells burst there. PROVISIONAL (not decoded): the
            // island hit effect the original shows half the time near the player, and how a section hit ricochets.
            let at = p0.lerp(p1, t.min(1.0));
            if !s.harmless && (s.aim.is_some() || matches!(s.payload, Payload::Blast { .. } | Payload::Nova | Payload::Grav { .. } | Payload::Mine { .. })) {
                detonate.write(Detonate { bullet: s.bullet.clone(), at, shooter: Some(s.shooter), owner: Some((s.side, s.base)) });
            } else {
                sfx.write_batch(bd.impact_sound("Stone", at, &mut rng));
                hit_fx(&mut commands, &fxl, bd, at, s.vel, None, Surface::default());
            }
            crate::queue_removal(&mut commands, e);
        } else if s.age > s.lifetime {
            // A torpedo that runs out of time goes off where it is: its impact effect and sound, no damage (docs/re/gunnery.md
            // "Shell lifetime"). Its sound pools are the same for every material; "Wood" is the damage table's default.
            if s.torpedo {
                sfx.write_batch(bd.impact_sound("Wood", p0, &mut rng));
                hit_fx(&mut commands, &fxl, bd, p0, s.vel, None, Surface::default());
            }
            crate::queue_removal(&mut commands, e);
        } else {
            tf.translation = p1;
            tf.look_to(s.vel, Vec3::Y);
            // The out-of-map test follows the step, so a shell that fell through the floor is queued with its new position.
            if crate::below_floor(p1) {
                crate::queue_removal(&mut commands, e);
            }
        }
    }
    // Torpedoes and mines keep the wear from point-defence bolts that did not finish them this frame.
    for (e, mut s, _) in &mut q {
        if let Some(&hp) = threat_hp.get(&e) {
            s.hp = hp;
        }
    }
}

/// The net a hit drapes over the ship: the original's `EnergyNetOnSail` effect, one per hit, riding on the hull, its strands strung
/// between random vertices of the cloth sails on the mast it landed on (the effect's ASSIGN_RANDOM_POSITIONS_FROM_MESH_VERTEXES).
pub(super) const NET_ON_SAIL: &str = "EnergyNetOnSail";

/// Cloth sails that share a mast: `mast_1_cloth` / `Mast1_cloth` group together; a label with no mast number is its own group.
fn mast_group(label: &str) -> String {
    let l = label.to_ascii_lowercase();
    let Some(i) = l.find("mast") else {
        return l;
    };
    let rest = l[i + 4..].trim_start_matches(['_', '-', ' ']);
    let n: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    if n.is_empty() { "mast".into() } else { format!("mast{n}") }
}

fn is_cloth(s: &crate::data::Section) -> bool {
    material_key(&s.material) == "Cloth"
}

fn aabb_distance_squared(s: &crate::data::Section, p: Vec3) -> f32 {
    p.clamp(s.min, s.max).distance_squared(p)
}

fn section_intact(hp: Option<&[f32]>, i: usize) -> bool {
    hp.and_then(|h| h.get(i)).is_none_or(|&v| v > 0.0)
}

/// Vertices of the intact cloth sails on the mast that section `hit` belongs to. A hull hit, or a hit on a mast
/// whose sails are already destroyed, uses the nearest mast that still has an intact sail. `hp` is each section's
/// hit points (`None` treats every sail as intact). Empty when no intact sail remains, so no net is drawn.
fn net_sail_vertices(class: &crate::data::Class, hit: usize, local: Vec3, hp: Option<&[f32]>) -> Vec<Vec3> {
    let sections = &class.sections;
    let cloth_intact = |i: usize, s: &crate::data::Section| is_cloth(s) && section_intact(hp, i);
    let group_intact = |group: &str| sections.iter().enumerate().any(|(i, s)| cloth_intact(i, s) && mast_group(&s.label) == group);
    let nearest_intact = || {
        sections
            .iter()
            .enumerate()
            .filter(|(i, s)| cloth_intact(*i, s))
            .min_by(|(_, a), (_, b)| aabb_distance_squared(a, local).total_cmp(&aabb_distance_squared(b, local)))
            .map(|(i, _)| i)
    };
    let home = if sections.get(hit).is_some_and(is_cloth) && group_intact(&mast_group(&sections[hit].label)) { Some(hit) } else { nearest_intact() };
    let Some(home) = home.and_then(|i| sections.get(i)).filter(|s| is_cloth(s)) else {
        return vec![];
    };
    let group = mast_group(&home.label);
    sections.iter().enumerate().filter(|(i, s)| cloth_intact(*i, s) && mast_group(&s.label) == group).flat_map(|(_, s)| s.tris.iter().flatten().copied()).collect()
}

fn net_on_sails(commands: &mut Commands, fxl: &FxLib, class: &crate::data::Class, ship: Entity, stf: &Transform, hit: usize, local: Vec3, hp: &[f32]) {
    let vertices = net_sail_vertices(class, hit, local, Some(hp));
    if vertices.is_empty() {
        return;
    }
    if let Some(net) = fx::spawn(commands, fxl, NET_ON_SAIL, Some(ship), Transform::IDENTITY, *stf, true) {
        commands.entity(net).queue(move |mut w: EntityWorldMut| {
            if let Some(mut f) = w.get_mut::<fx::Fx>() {
                f.vertices = vertices;
            }
        });
    }
}

/// The ship a shell struck.
pub(super) struct ShipTarget<'a> {
    pub(super) entity: Entity,
    pub(super) transform: &'a Transform,
    pub(super) class: &'a crate::data::Class,
    /// Script vulnerability: 'Invulnerable Percent' 1.0 takes no damage and no fire; partial values are a hull floor (`floor_hull`).
    pub(super) invuln: f32,
}

/// A shell striking section `k` of a ship at `at`: damage, fire, hull scar and sounds (the impact effect is the caller's). `power`
/// multiplies the damage roll (1 for shells; a beam's ramp, `combat/beam.rs`), `scale` is the difficulty factor (`combat::difficulty`, `side_damage_scale`).
#[allow(clippy::too_many_arguments)]
/// Damage rules of one shell hit on section `k` (`damage` = [lower, upper, crit, fire chance, fire strength]).
/// Criticals are not modelled: in the original they only feed a tally and crew speech (docs/re/movement.md).
pub(super) fn hit_ship(
    commands: &mut Commands,
    fxl: &FxLib,
    rng: &mut Rng,
    (sfx, hits, scars): (&mut MessageWriter<Sfx>, &mut MessageWriter<Hit>, &mut MessageWriter<crate::decals::Scar>),
    bd: &crate::data::BulletDef,
    s: &Shell,
    target: ShipTarget,
    hp: &mut Health,
    fires: &mut Fires,
    k: usize,
    at: Vec3,
    power: f32,
    scale: f32,
) {
    let ShipTarget { entity: se, transform: stf, class, invuln } = target;
    let sec = &class.sections[k];
    let key = material_key(&sec.material);
    // Criticals are not modelled: in the original they only feed a tally and crew speech (docs/re/movement.md).
    let mut damage = bd.damage[key];
    damage[0] *= scale * power;
    damage[1] *= scale * power;
    hits.write(Hit { shooter: s.shooter, victim: se });
    if let Some((duration, dissipated)) = bd.net {
        commands.entity(se).queue(move |mut w: EntityWorldMut| {
            // A net hit orders a cloaking or cloaked ship to decloak.
            if let Some(mut c) = w.get_mut::<crate::cloak::Cloak>() {
                c.stop();
            }
            if let Some(mut n) = w.get_mut::<status::Netted>() {
                n.0.push((duration, dissipated));
            } else {
                w.insert(status::Netted(vec![(duration, dissipated)]));
            }
        });
        let local = stf.to_matrix().inverse().transform_point3(at);
        net_on_sails(commands, fxl, class, se, stf, k, local, &hp.sections);
    }
    if s.torpedo {
        info!("Torpedo hit {} ({}){}", class.name, sec.label, if invuln >= 1.0 { " [training: invulnerable]" } else { "" });
    }
    // Decoded: no check for an existing fire on the section, so one section can burn several fires.
    // This one ship, a lifeboat of mission 9, never catches fire.
    let outcome = apply_ship_hit(class, hp, k, damage, invuln, class.name != "Ship_Navy_Lifeboat_Mission9", rng);
    if let (Some(size), true) = (bd.decal, invuln < 1.0) {
        let inv = stf.to_matrix().inverse();
        let material = if sec.material.contains("Cloth") { "Cloth" } else { key };
        scars.write(crate::decals::Scar { ship: se, section: k, local: inv.transform_point3(at), dir: inv.transform_vector3(s.vel).normalize_or_zero(), material, size });
    }
    if let Some(name) = splinter_fx(key, bd.damage[key][1]).filter(|_| rng.f() < 0.5) {
        spawn_on(commands, fxl, name, Transform::from_translation(at), Some((se, stf)), fx::Origin { host: Some(se), ..default() });
    }
    if let Some(fire_str) = outcome.fire {
        // The flame takes the shell's orientation (its up axis tilts with a steep shot), in the hull's frame. PROVISIONAL: the original's
        // conversion of that basis into the hull's frame was not decoded.
        let world = Transform::from_translation(at).looking_to(s.vel.normalize_or(Vec3::NEG_Z), Vec3::Y);
        let local = Transform::from_matrix(stf.to_matrix().inverse() * world.to_matrix());
        let fx = fx::spawn(commands, fxl, "FireOnShip", Some(se), local, world, false);
        if let Some(e) = fx {
            let sc = fire_scale(fire_str);
            commands.entity(e).queue(move |mut w: EntityWorldMut| {
                if let Some(mut f) = w.get_mut::<fx::Fx>() {
                    f.rate_scale = sc;
                }
            });
        }
        info!("fire on {} of {}", sec.label, class.name);
        fires.list.push(Fire { sec: k, intensity: fire_str, state: FireState::Burning, fx });
    }
    sfx.write_batch(bd.impact_sound(key, at, rng));
    if outcome.lost {
        // Retail pool per section material (Damage_<Wood|Metal|Sail|Stone>01-05, 600 units). PROVISIONAL: played on section loss.
        if let Some(p) = damage_pool(key) {
            sfx.write(damage_sfx(p, at, rng));
        }
        info!("{} of {} destroyed", sec.label, class.name);
    }
}

#[cfg(test)]
mod net_sail_tests {
    use super::{mast_group, net_sail_vertices};
    use crate::data::{Class, Section};
    use bevy::prelude::Vec3;

    fn tri(at: Vec3) -> [Vec3; 3] {
        [at, at + Vec3::X, at + Vec3::Z]
    }

    fn cloth(label: &str, at: Vec3) -> Section {
        Section { label: label.into(), material: "Sail Cloth".into(), min: at - Vec3::ONE, max: at + Vec3::ONE, tris: vec![tri(at)], ..Default::default() }
    }

    fn hull(at: Vec3) -> Section {
        Section { label: "Bow_wood".into(), material: "Hull Wood".into(), min: at - Vec3::ONE, max: at + Vec3::ONE, tris: vec![tri(at)], ..Default::default() }
    }

    fn class(sections: Vec<Section>) -> Class {
        let mut c = crate::fixed_tests::synthetic_class();
        c.sections = sections;
        c
    }

    #[test]
    fn mast_labels_group_by_number() {
        assert_eq!(mast_group("mast_1_cloth"), "mast1");
        assert_eq!(mast_group("Mast1_cloth"), "mast1");
        assert_eq!(mast_group("Mast_2_cloth"), "mast2");
        assert_eq!(mast_group("mast_cloth"), "mast");
        assert_eq!(mast_group("Sail_front_cloth"), "sail_front_cloth");
        assert_eq!(mast_group("Port_sail_cloth"), "port_sail_cloth");
    }

    #[test]
    fn a_hit_on_one_mast_uses_only_that_mast_sails() {
        let class = class(vec![
            hull(Vec3::ZERO),
            cloth("mast_1_cloth", Vec3::new(0.0, 0.0, -10.0)),
            cloth("mast_2_cloth", Vec3::new(0.0, 0.0, 10.0)),
            cloth("Mast_2_top", Vec3::new(0.0, 4.0, 10.0)),
        ]);
        let v = net_sail_vertices(&class, 2, Vec3::new(0.0, 0.0, 10.0), None);
        assert_eq!(v.len(), 6, "mast 2 and its top sail, three vertices each");
        assert!(v.iter().all(|p| (p.z - 10.0).abs() < 1.5), "{v:?}");
        let v1 = net_sail_vertices(&class, 1, Vec3::new(0.0, 0.0, -10.0), None);
        assert_eq!(v1.len(), 3);
        assert!(v1.iter().all(|p| (p.z + 10.0).abs() < 1.5), "{v1:?}");
    }

    #[test]
    fn a_hull_hit_uses_the_nearest_mast() {
        let class = class(vec![hull(Vec3::ZERO), cloth("mast_1_cloth", Vec3::new(0.0, 0.0, -10.0)), cloth("mast_2_cloth", Vec3::new(0.0, 0.0, 10.0))]);
        let v = net_sail_vertices(&class, 0, Vec3::new(0.0, 0.0, 8.0), None);
        assert_eq!(v.len(), 3);
        assert!(v.iter().all(|p| (p.z - 10.0).abs() < 1.5), "{v:?}");
    }

    #[test]
    fn a_hit_on_a_destroyed_mast_uses_the_nearest_intact_sail() {
        let class = class(vec![
            hull(Vec3::ZERO),
            cloth("mast_1_cloth", Vec3::new(0.0, 0.0, -10.0)),
            cloth("mast_2_cloth", Vec3::new(0.0, 0.0, 10.0)),
            cloth("Mast_2_top", Vec3::new(0.0, 4.0, 10.0)),
        ]);
        // mast 2 and its top sail are gone; the hit is still on mast 2
        let hp = [1.0, 1.0, 0.0, 0.0];
        let v = net_sail_vertices(&class, 2, Vec3::new(0.0, 0.0, 10.0), Some(&hp));
        assert_eq!(v.len(), 3, "redirects to the intact mast 1 sail");
        assert!(v.iter().all(|p| (p.z + 10.0).abs() < 1.5), "{v:?}");
        // one sail of the hit mast still stands: stay on that mast
        let hp = [1.0, 1.0, 0.0, 1.0];
        let v = net_sail_vertices(&class, 2, Vec3::new(0.0, 0.0, 10.0), Some(&hp));
        assert_eq!(v.len(), 3, "the remaining top sail of mast 2");
        assert!(v.iter().all(|p| (p.z - 10.0).abs() < 1.5 && p.y > 0.0), "{v:?}");
    }

    #[test]
    fn no_net_is_drawn_when_no_sail_is_intact() {
        let class = class(vec![hull(Vec3::ZERO), cloth("mast_1_cloth", Vec3::new(0.0, 0.0, -10.0)), cloth("mast_2_cloth", Vec3::new(0.0, 0.0, 10.0))]);
        let hp = [1.0, 0.0, 0.0];
        assert!(net_sail_vertices(&class, 1, Vec3::new(0.0, 0.0, -10.0), Some(&hp)).is_empty());
        assert!(net_sail_vertices(&class, 0, Vec3::ZERO, Some(&hp)).is_empty(), "a hull hit also draws nothing");
    }
}
