//! Shells in flight: motion, torpedo guidance, point defence, hits on ships, bases, scenery and asteroids, and their damage.
use super::*;
use crate::stats::{Kind, Tally};
use bevy::math::ops;

#[derive(Component)]
#[require(crate::field::FieldVelocity)]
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
    /// Lob and mine shells: the point they were fired at (a lob bursts descending through its height).
    pub(super) aim: Option<Vec3>,
    /// Fired by a point-defence gun at a torpedo or mine.
    pub(super) pd: bool,
    /// Remaining projectile hitpoints (`BulletDef::hitpoints`); point-defence bolts wear torpedoes and mines down.
    pub(super) hp: f32,
    /// A warning shot ('Set Group/Unit Warning Shot Mode'): no damage.
    pub(super) harmless: bool,
    /// The firing gun's ricochet factor for the range band it was fired in (`ricochet_chance`).
    pub(super) ricochet: f32,
    /// A mine's think clock and target (`minefield::think`).
    pub(super) mine_scan: MineScan,
    /// The separations of its bullet's `cluster` that went off, one bit each.
    pub(super) split: u32,
}
/// A mine's AI: its think clock (set when the mine is counted in, `minefield::enlist`), when it last picked a target (its age then)
/// and whom.
#[derive(Clone, Copy, Default)]
pub(super) struct MineScan {
    pub(super) clock: Option<crate::ship::ThinkClock>,
    pub(super) at: f32,
    pub(super) prey: Option<Entity>,
}
impl Shell {
    /// The bullet type it is (`BulletDef` key, e.g. `Bullet_CannonBall_Heavy`).
    pub fn bullet(&self) -> &str {
        &self.bullet
    }
    /// The bullet is a torpedo (the only shell the fields act on).
    pub fn is_torpedo(&self) -> bool {
        self.torpedo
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

/// Whether point defence shoots at a shell: a torpedo or a mine (`torpedo`: `BulletDef::torpedo`, today the name prefix).
pub(super) fn interceptable(torpedo: bool, payload: &Payload) -> bool {
    torpedo || payload.mine.is_some()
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

/// What one hit on a section did beyond the lost hit points.
pub(super) struct HitOutcome {
    /// Initial strength of a fire that started.
    pub(super) fire: Option<f32>,
    /// The sections the hit (with its spill) brought from standing to 0 hit points, in index order.
    pub(super) fallen: Vec<usize>,
    /// The whole core hit points the hit took (the battle statistics' damage, `stats::Tally::Core`).
    pub(super) core: f32,
    /// Mounted guns whose section the hit brought down (with its spill), each a gun kill (`stats::Kind::Gun`).
    pub(super) guns: u32,
    /// The criticals the hit picked, (section, index in its `criticals` list). Nothing in play reads them yet: in the original they
    /// feed a per-section counter for the debug overlay and the HUD's critical text (docs/re/hud.md, not built).
    pub(super) criticals: Vec<(usize, usize)>,
}

/// The whole core hit points lost from `before` to `after`. PROVISIONAL: the fraction is dropped and a core below 0 counts as 0.
pub(super) fn core_lost(before: f32, after: f32) -> f32 {
    (before.max(0.0) - after.max(0.0)).max(0.0).trunc()
}

/// The mounted guns of `class` on the sections `fallen` (a hit's sections brought down).
pub(super) fn guns_on(class: &Class, fallen: &[usize]) -> u32 {
    class.mounts.iter().filter(|m| m.parent.is_some_and(|p| fallen.contains(&p))).count() as u32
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

/// One section roll: uniform in `lo..hi`, rounded to a whole number of hit points.
pub(super) fn damage_roll(lo: f32, hi: f32, rng: &mut Rng) -> f32 {
    rng.range(lo, hi).round()
}

/// A bullet's damage values for one material with lower and upper times `f` (the difficulty factor, a beam's ramp).
pub(super) fn scaled(d: [f32; 5], f: f32) -> [f32; 5] {
    [d[0] * f, d[1] * f, d[2], d[3], d[4]]
}

/// What one hit brings to a section, by the section (its material): [lower, upper, crit chance, fire chance, fire strength], the
/// difficulty factor (and a blast's distance or a beam's ramp) already applied to lower and upper. A spill rolls afresh on each
/// neighbour's own material, so the routine asks again for every section it reaches.
pub(super) type Potential<'a> = &'a dyn Fn(&crate::data::Section) -> [f32; 5];

/// The per-kind part of the one hit routine (#950): whether the struck object can catch fire (ships only) and its crew's critical factor.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Profile {
    pub(super) burns: bool,
    /// E in a section's critical chance (1 - E) x the bullet's chance (`crew_critical`); islands and dragons have none.
    pub(super) crew: f32,
}

impl Profile {
    /// An island (base, volcano, armed asteroid) or a dragon: never burns, crew factor 0.
    pub(super) const UNCREWED: Self = Self { burns: false, crew: 0.0 };
    /// A ship hit by anything but a shell or a beam (no ignition roll on those paths): its engineers' critical factor.
    pub(super) fn ship(ship: &Ship) -> Self {
        Self { burns: false, crew: crew_critical(ship) }
    }
}

/// A ship's engineers lower its critical chance (docs/re/crew.md): E = the mean over the engineer post's slots of the per-crewman
/// factor (1.125 for an empty slot, up to 1.5) minus 1, so a default crew gives 0.125. `Ship::crew_speed` holds that mean relative to
/// the 1.125 hand. PROVISIONAL: a class with no engineer post takes its captain stand-in's factor here (the speed rule); the original's
/// value there is not read to the end (crew.md, UNSURE).
pub(super) fn crew_critical(ship: &Ship) -> f32 {
    ship.crew_speed * 1.125 - 1.0
}

/// A hull floor share `invuln` of `max` holds `left`? (`Invulnerable Percent`, the rules' Set Group/Unit Vulnerability: 0 is none.)
/// Hit points are whole numbers; the small margin keeps a floor of 0.1 x 130 from turning away a hit that lands on 13 exactly.
fn above_floor(left: f32, max: f32, invuln: f32) -> bool {
    invuln <= 0.0 || left >= invuln * max - 1e-3
}

/// One hit as it walks a body's sections: what it is, the floor, and what it has done so far.
struct Walk<'a> {
    class: &'a Class,
    damage: Potential<'a>,
    invuln: f32,
    crew: f32,
    seen: Vec<usize>,
    criticals: Vec<(usize, usize)>,
}

impl Walk<'_> {
    /// Section `j`'s share of the hit, `dmg` whole hit points with critical chance `crit`: a section already at 0 takes nothing, the
    /// script floor drops the share whole when it would cross it, and on a section with a critical list a critical is picked when the
    /// roll (1 - crew factor) x `crit` succeeds or when the section reaches 0. True when the section is at 0 afterwards.
    /// PROVISIONAL: the critical roll is drawn before the pick, also on the hit that brings the section to 0 (the order is not read).
    fn strike(&mut self, hp: &mut Health, j: usize, dmg: f32, crit: f32, rng: &mut Rng) -> bool {
        let sec = &self.class.sections[j];
        let was = hp.sections[j];
        let left = (was - dmg).max(0.0);
        if was > 0.0 && above_floor(left, sec.hp, self.invuln) {
            hp.sections[j] = left;
            if !sec.criticals.is_empty() {
                let rolled = rng.f() < ((1.0 - self.crew) * crit).clamp(0.0, 1.0);
                if rolled || left == 0.0 {
                    let n = sec.criticals.len();
                    self.criticals.push((j, (rng.f() * n as f32) as usize % n));
                }
            }
        }
        hp.sections[j] == 0.0
    }

    /// The core bleed of a hit on a dead vital section: `roll` x the summed core% of the dead vital sections, clamped at 0; dropped
    /// whole when it would cross the floor. PROVISIONAL: the floor's hold on the core is read from the section rule, not measured.
    fn bleed(&self, hp: &mut Health, roll: f32) {
        let core = (hp.core - core_bleed(self.class, hp, roll)).max(0.0);
        if above_floor(core, self.class.core_hp, self.invuln) {
            hp.core = core;
        }
    }

    /// A section left at 0 (already dead or not) passes the hit on to each neighbour not yet reached: `share` (0.4 per level) of a fresh
    /// roll on that neighbour's own material, and on again from any neighbour left at 0. A dead vital neighbour bleeds the core by its
    /// share. PROVISIONAL: the share is rounded to whole hit points after scaling, and the bleed takes the share, not another roll.
    fn spill(&mut self, hp: &mut Health, k: usize, share: f32, rng: &mut Rng) {
        let class = self.class;
        for &n in &class.sections[k].adjacent {
            if self.seen.contains(&n) || n >= hp.sections.len() {
                continue;
            }
            self.seen.push(n);
            let [lo, hi, crit, ..] = (self.damage)(&class.sections[n]);
            let dmg = (share * rng.range(lo, hi)).round();
            let dead = self.strike(hp, n, dmg, crit, rng);
            if dead && dmg > 0.0 && class.sections[n].vital {
                self.bleed(hp, dmg);
            }
            if dead {
                self.spill(hp, n, 0.4 * share, rng);
            }
        }
    }
}

/// The one hit routine (#950) of every object that holds damage sections (ships, islands: bases, volcanoes, armed asteroids, and dragons): a
/// hit on section `k` (`damage`: the hit's values for a section, `Potential`). The roll comes off the section (a section at 0 takes nothing;
/// the script floor `invuln` drops a share whole when it would cross it), a critical may be picked, a vital section at 0 bleeds the core,
/// and a section left at 0 spills to its neighbours, each rolling afresh. Nothing here depends on the kind but `kind`: only ships catch
/// fire (islands never do; nor does mission 9's one lifeboat), and only ships' crews lower the critical chance. An island has no vital
/// section, or one (the large and small armed asteroids), so its core falls only through that one; the destroyed check after the hit is
/// `combat::deaths`.
pub(super) fn apply_hit(class: &Class, hp: &mut Health, k: usize, damage: Potential, invuln: f32, kind: Profile, rng: &mut Rng) -> HitOutcome {
    let [lo, hi, crit, fire_p, fire_str] = damage(&class.sections[k]);
    let (core, before) = (hp.core, hp.sections.clone());
    hp.struck = true;
    let mut walk = Walk { class, damage, invuln, crew: kind.crew, seen: vec![k], criticals: vec![] };
    // The roll is rounded to a whole number (nearest; the rounding mode is not confirmed), after the
    // difficulty factor has scaled `lo` and `hi`.
    let roll = damage_roll(lo, hi, rng);
    let dead = walk.strike(hp, k, roll, crit, rng);
    // Retail ignition roll per hit: chance > 0 and roll <= chance starts a fire of the bullet's initial strength; a fully protected
    // ship (floor 1.0) takes none.
    let fire = (kind.burns && invuln < 1.0 && fire_p > 0.0 && rng.f() <= fire_p && hp.sections[k] > 0.0).then_some(fire_str);
    // Retail: every hit that leaves a vital section at 0 HP (the killing hit and later ones) takes
    // a fresh damage roll x the summed core% of all destroyed vital sections / 100 off the core (rounding provisional), clamped at 0.
    if dead && class.sections[k].vital {
        walk.bleed(hp, rng.range(lo, hi));
    }
    if dead {
        walk.spill(hp, k, 0.4, rng);
    }
    let fallen: Vec<usize> = (0..before.len()).filter(|j| before[*j] > 0.0 && hp.sections[*j] <= 0.0).collect();
    HitOutcome { fire, core: core_lost(core, hp.core), guns: guns_on(class, &fallen), fallen, criticals: walk.criticals }
}

/// Not retail: a repair shell's hit on section `k` of a friendly ship (#257): one roll between its `repair` values for the section's
/// material (`material_key`; a material it leaves out restores none), rounded as a damage roll, added to the section, never above
/// its maximum. A destroyed ship, or a section at 0, mends nothing and draws no roll (as the crew's repairs, `damage_control`). The
/// core is not mended. Returns the hit points restored.
pub(super) fn repair_section(class: &Class, hp: &mut Health, k: usize, repair: &std::collections::HashMap<String, [f32; 2]>, rng: &mut Rng) -> f32 {
    let sec = &class.sections[k];
    if hp.destroyed || hp.sections[k] <= 0.0 {
        return 0.0;
    }
    let [lo, hi] = repair.get(material_key(&sec.material)).copied().unwrap_or_default();
    let before = hp.sections[k];
    hp.sections[k] = (before + damage_roll(lo, hi, rng)).min(sec.hp);
    hp.sections[k] - before
}

/// The material effect a struck section throws (decoded): wood and reinforced wood splinter, stone throws chunks, iron, cloth and
/// dragon nothing; only for shells whose upper damage on that material is strictly over 10 (the lower damage does not matter).
fn splinter_fx(key: &str, upper: f32) -> Option<&'static str> {
    match key {
        _ if upper <= 10.0 => None,
        "Wood" | "Reinforced" => Some("Splintering_Wood"),
        "Stone" => Some("Rock_Chunks"),
        _ => None,
    }
}

/// A shell's section hit (after the ricochet roll failed) on a ship, island or base `host`: the material effect at the hit point with
/// the shell's orientation, riding on the struck object, when the material and damage qualify (`splinter_fx`) and the cosmetic gate
/// passes (`fx::spawn_section_fx`: a draw from the effect stream, then the camera within 300 units; #964). No draw at all when the
/// material or damage does not qualify. Gravity charges never get here on a ship (they burst on the hull).
fn section_fx(commands: &mut Commands, bd: &BulletDef, key: &str, at: Vec3, vel: Vec3, (host, htf): (Entity, &Transform)) {
    if let Some(name) = splinter_fx(key, bd.damage[key][1]) {
        let world = Transform::from_translation(at).looking_to(vel.normalize_or(Vec3::NEG_Z), Vec3::Y);
        fx::spawn_section_fx(commands, name, world, Some((host, *htf)));
    }
}

/// The scar a shell with a decal size leaves on section `k` (material `material`) of `owner` at world point `at`, travelling along
/// `vel` (#964). None when the owner is dying (`hp.destroyed`: a dying object counts as fully invulnerable from the moment its kill
/// begins); full script invulnerability is the caller's.
fn scar(bd: &BulletDef, hp: &Health, material: &str, k: usize, (owner, otf): (Entity, &Transform), at: Vec3, vel: Vec3) -> Option<crate::decals::Scar> {
    let size = bd.decal.filter(|_| !hp.destroyed)?;
    let inv = otf.to_matrix().inverse();
    Some(crate::decals::Scar {
        owner,
        section: k,
        local: inv.transform_point3(at),
        dir: inv.transform_vector3(vel).normalize_or_zero(),
        material: crate::combat::material_key(material),
        size,
        scattered: false,
    })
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

/// The ricochet material of a belt rock: its term is -100, so only a gun factor above 100 minus the impact angle can glance off one.
/// PROVISIONAL: the original plays no known ricochet sound or effect off a rock; none is in the bullet data under this key.
pub(super) const ROCK: &str = "Rock";

/// The chance a shell striking a section glances off it unharmed, from the gun's range-band factor,
/// the section's material and the angle in degrees between the shell's flight (relative to the target) reversed and the face's normal
/// (0 head-on, 90 grazing).
pub(super) fn ricochet_chance(factor: f32, material: &str, angle: f32) -> f32 {
    let m = match material {
        "Reinforced" => 25.0,
        "Iron" | "Stone" => 50.0,
        "Cloth" | ROCK => -100.0,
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
#[expect(clippy::too_many_arguments, reason = "one ricochet: the shell, its bullet and the struck surface, all per call")]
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

/// What a shell struck, for the `EffectStarted` message of its impact effect: the body and the outward surface normal where
/// the hit routine found one (a dragon or the ground have none: the effect then keeps facing back along the flight).
/// Not retail: a rock hit fills this too, so the optional asteroid dressing can place cracks at the impact.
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
    (mut rng, spawn_order, difficulty, mut tally, slots): (
        ResMut<SimRng>,
        Query<&crate::scenario::SpawnIndex>,
        super::DamageScale,
        crate::stats::Tallies,
        Query<&crate::ship::TargetSlot>,
    ),
    mut sfx: MessageWriter<Sfx>,
    mut hits: MessageWriter<Hit>,
    mut destroyed: MessageWriter<Destroyed>,
    mut rocks: Query<(Entity, &Transform, &mut Asteroid, &crate::collision::Drift), Without<Shell>>,
    animals: Query<(Entity, &Transform, &crate::environment::SpaceAnimal), Without<Shell>>,
    mut bases: Query<(Entity, &Transform, &ArmedBase, &mut Health, &crate::campaign::MissionBase, Option<&Visibility>), (Without<Shell>, Without<Ship>)>,
    table: crate::alliance::Hostility,
    mut q: Query<(Entity, &mut Shell, &mut Transform), (Without<Ship>, Without<crate::Joining>)>,
    // Shells pass through lifeboats (no weapon-vs-lifeboat response is registered in the original; PROVISIONAL, docs/re/lifeboats.md §2.4).
    mut ships: ShipTargets,
    mut detonate: MessageWriter<Detonate>,
    (mut dragons, mut scars, mut shoot, land, tethers, mut tethered, mut fuses): (
        Query<(&crate::dragons::Dragon, &mut Health), (Without<Ship>, Without<ArmedBase>)>,
        MessageWriter<crate::decals::Scar>,
        MessageWriter<Shoot>,
        Query<(Entity, &crate::collision::Obstacle, Option<&Visibility>), (Without<Shell>, Without<Ship>, Without<Asteroid>)>,
        Query<&Tether>,
        MessageWriter<Tethered>,
        Query<&mut super::Fuse>,
    ),
) {
    let dt = time.delta_secs();
    // Torpedoes and mines in flight, for point-defence intercepts; each is shot down at most once.
    let threats: Vec<(Entity, Vec3, Side)> = q.iter().filter(|(_, s, _)| interceptable(s.torpedo, &s.payload)).map(|(e, s, t)| (e, t.translation, s.side)).collect();
    let mut threat_hp: std::collections::HashMap<Entity, f32> = q.iter().filter(|(e, ..)| threats.iter().any(|t| t.0 == *e)).map(|(e, s, _)| (e, s.hp)).collect();
    let mut downed: Vec<Entity> = vec![];
    for (e, mut s, mut tf) in crate::scenario::in_spawn_order(&spawn_order, q.iter_mut(), |x| x.0) {
        if downed.contains(&e) {
            continue;
        }
        let p0 = tf.translation;
        let bd = &lib.bullets[&s.bullet];
        // Climbing before this step's gravity: a separation at the apex goes off the step it starts to fall.
        let rising = s.vel.y > 0.0;
        s.vel.y -= s.gravity * dt;
        // Not retail: the player's order to set it off (`fuse`), once, in this step.
        let lit = fuses.get_mut(e).ok().is_some_and(|mut f| f.lit && std::mem::take(&mut f.lit));
        // A cluster bullet's separations, each once (the Nova mortar's: at the top of its arc into five secondaries, each a star
        // blast when it comes down, with a flash), a `manual` one also when the player sets it off. The parent is gone after any that
        // does not keep it.
        let mut spent = false;
        for (i, sep) in bd.cluster.iter().enumerate() {
            if s.split & (1 << i) != 0 || !((lit && sep.manual) || lob::separates(sep, rising, s.vel.y, s.age, p0, s.aim)) {
                continue;
            }
            s.split |= 1 << i;
            if let Some(name) = &sep.effect {
                let at = Transform::from_translation(p0);
                fx::spawn(&mut commands, &fxl, name, None, at, at, true);
            }
            if let Some((name, vol, max)) = &sep.sound {
                sfx.write(Sfx { name: name.clone(), at: Some(p0), vol: *vol, max: *max });
            }
            // The firing ship's target (its target slot), for the children that fly at it.
            let aimed = matches!(sep.aim, ClusterAim::Target | ClusterAim::Lob);
            let picked = aimed.then(|| slots.get(s.shooter).ok().and_then(|t| t.target())).flatten();
            // As a torpedo's target: a hostile ship that is not destroyed and the script shows, else such an island or base.
            let target = picked.and_then(|t| {
                let ship = ships.get(t).ok().filter(|(_, _, ship, hp, _, mission, _)| !hp.destroyed && table.hostile(ship.side, s.side) && mission.is_none_or(|m| m.visible));
                let base = || bases.get(t).ok().filter(|(.., hp, base, v)| !hp.destroyed && *v != Some(&Visibility::Hidden) && table.hostile(base.side, s.side));
                ship.map(|x| x.1.translation).or_else(|| base().map(|x| x.1.translation))
            });
            let (side, shooter, ricochet) = (s.side, s.shooter, s.ricochet);
            let child_target = if target.is_some() { picked } else { s.target };
            for (from, vel, gravity, aim) in lob::children(sep, p0, s.vel, s.gravity, s.aim, target) {
                shoot.write(Shoot { bullet: sep.bullet.clone(), from, vel, side, shooter, target: child_target, gravity, aim, ricochet, tether: None });
            }
            spent |= !sep.keep_parent;
        }
        // Not retail: a `detonate` bullet set off bursts where it is, as a lob shell landing (a warning shot only vanishes).
        if !spent && lit && bd.detonate {
            if !s.harmless {
                detonate.write(Detonate { bullet: s.bullet.clone(), at: p0, shooter: Some(s.shooter), owner: Some(s.side) });
            }
            spent = true;
        }
        if spent {
            crate::queue_removal(&mut commands, e);
            continue;
        }
        let p1 = if s.payload.mine.is_some() {
            // A mine drifts along its facing at its own speed, which only its think sets (`minefield::think`, after this step).
            minefield::drift(p0, &mut s.vel, dt)
        } else if let Some(physics) = &bd.physics {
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
                .or_else(|| s.target.and_then(|target| animals.get(target).ok()).filter(|(_, _, animal)| animal.visible).map(|(_, tf, animal)| (tf.translation, animal.velocity)))
                // An island or base (a captain's or player's target handed to a torpedo launcher, #955): its position. PROVISIONAL: which
                // islands a torpedo gives up on is not read; a dead, hidden or no longer hostile one is, as a ship.
                .or_else(|| {
                    s.target
                        .and_then(|target| bases.get(target).ok())
                        .filter(|(.., h, base, v)| !h.destroyed && *v != Some(&Visibility::Hidden) && table.hostile(base.side, s.side))
                        .map(|(_, tf, ..)| (tf.translation, Vec3::ZERO))
                });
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
                tally.write(Tally::Kill { by: Some(s.side), kind: Kind::Shot, n: 1 });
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
        if let Some(a) = s.aim.filter(|a| s.payload.mine.is_none() && s.vel.y < 0.0 && p1.y <= a.y) {
            let t = if (p0.y - p1.y).abs() > 1e-4 { ((p0.y - a.y) / (p0.y - p1.y)).clamp(0.0, 1.0) } else { 1.0 };
            detonate.write(Detonate { bullet: s.bullet.clone(), at: p0.lerp(p1, t), shooter: Some(s.shooter), owner: Some(s.side) });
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
            .filter(|(ae, _, a)| a.visible && exempt != Some(*ae))
            .filter_map(|(ae, atf, a)| seg_sphere(p0, p1, atf.translation, a.radius).map(|t| (t, ae)))
            .min_by(|a, b| a.0.total_cmp(&b.0));
        if let Some((t, ae)) = animal.filter(|a| best.as_ref().is_none_or(|b| a.0 < b.0) && rock.is_none_or(|r| a.0 < r.0)) {
            hits.write(Hit { shooter: s.shooter, victim: ae, side: Some(s.side), gun: true });
            // A dragon takes the hit through the one hit routine on its one section (#950): the factor by owners (no dragon is a human
            // player's), no ignition (only ships burn). It is never destroyed. PROVISIONAL: the hit is found on the dragon's sphere, not
            // its section mesh. Whales have no damage sections: a shell only stops on one.
            if let Ok((d, mut hp)) = dragons.get_mut(ae)
                && !s.harmless
                && !d.class(&lib).sections.is_empty()
            {
                let class = d.class(&lib);
                let scale = difficulty.of(Some((s.shooter, s.side)), None);
                let outcome = apply_hit(class, &mut hp, 0, &|sec| scaled(bd.damage[material_key(&sec.material)], scale), 0.0, Profile::UNCREWED, &mut rng);
                tally.hit(Some(s.side), ae, outcome.core, outcome.guns);
            }
            hit_fx(&mut commands, &fxl, bd, p0 + (p1 - p0) * t, s.vel, None, Surface::default());
            crate::queue_removal(&mut commands, e);
            continue;
        }
        // A rock (docs/re/asteroids.md "Gunfire"): the ricochet roll first, (gun factor - 100 + impact angle) / 100 (never with the
        // retail guns), then one Stone roll off its whole hit points, the shell's impact sound and the stone damage sound set,
        // killing or not.
        if let Some((t, re)) = rock.filter(|r| best.as_ref().is_none_or(|b| r.0 < b.0))
            && let Ok((_, rtf, mut rk, drift)) = rocks.get_mut(re)
        {
            let at = p0 + (p1 - p0) * t;
            let n = (at - rtf.translation).try_normalize().unwrap_or(-s.vel.normalize_or_zero());
            if ricochet(&mut s, &mut tf, bd, ROCK, at, n, rk.velocity + drift.0, false, &mut rng, &mut sfx) {
                continue;
            }
            let [lo, hi, ..] = bd.damage["Stone"];
            hits.write(Hit { shooter: s.shooter, victim: re, side: Some(s.side), gun: true });
            // Whole hit points: the roll is rounded (PROVISIONAL rounding mode, as for ship sections). A warning shot does no damage.
            if !s.harmless
                && let Some(d) = rk.strike(rng.range(lo, hi).round(), s.shooter, Some(s.side), re)
            {
                destroyed.write(d);
            }
            // PROVISIONAL: the shell's impact sound for the Stone material stands for its sound on a rock.
            sfx.write_batch(bd.impact_sound("Stone", at, &mut rng));
            sfx.write(damage_sfx("Stone", at, &mut rng));
            // Presentation only: the impact effect keeps its world pose, and the message carries the rock and the outward normal.
            hit_fx(&mut commands, &fxl, bd, at, s.vel, None, Surface { body: Some(re), normal: Some(n), material: Some("Stone") });
            crate::queue_removal(&mut commands, e);
            continue;
        }
        // Island sections (gun towers, rings, rock): any shot that meets one damages it, whoever owns the island (#950, no side test;
        // only a mine glances off allied objects; PROVISIONAL: read, not measured in play). An island's own shots leave it freely for
        // the first second (the rejection list); an island a rule has hidden is not there (as its land is not). A dead island's sections
        // still stop shells but take no damage.
        let base_hit = bases
            .iter()
            .filter(|(be, .., v)| exempt != Some(*be) && *v != Some(&Visibility::Hidden))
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
            && let Ok((_, btf, ab, mut hp, mb, _)) = bases.get_mut(be)
        {
            let class = &lib.classes[ab.class];
            let sec = &class.sections[k];
            let key = material_key(&sec.material);
            let at = p0 + (p1 - p0) * t;
            let inv = btf.to_matrix().inverse();
            let normal = seg_mesh_hit(inv.transform_point3(p0), inv.transform_point3(p1), sec).map(|(_, n)| (btf.rotation * n).normalize());
            // A mine glances off an island allied with the mine's side, as off an allied hull.
            let allied = s.payload.mine.is_some() && table.allied(s.side, mb.side);
            if let Some(n) = normal
                && ricochet(&mut s, &mut tf, bd, key, at, n, Vec3::ZERO, allied, &mut rng, &mut sfx)
            {
                continue;
            }
            if s.harmless || hp.destroyed {
                // A warning shot glances off (the bullet's ricochet sound for the struck material); a dead island's part only stops
                // the shot (its impact sound and effect).
                if s.harmless {
                    ricochet_sound(&mut sfx, bd, key, at);
                } else {
                    sfx.write_batch(bd.impact_sound(key, at, &mut rng));
                }
                hit_fx(&mut commands, &fxl, bd, at, s.vel, None, Surface::default());
                crate::queue_removal(&mut commands, e);
                continue;
            }
            hits.write(Hit { shooter: s.shooter, victim: be, side: Some(s.side), gun: true });
            let scale = difficulty.of(Some((s.shooter, s.side)), Some((be, mb.side)));
            // Ignition follows the routine and only ships burn: an island takes no ignition roll.
            let outcome = apply_hit(class, &mut hp, k, &|sec| scaled(bd.damage[material_key(&sec.material)], scale), 0.0, Profile::UNCREWED, &mut rng);
            tally.hit(Some(s.side), be, outcome.core, outcome.guns);
            sfx.write_batch(bd.impact_sound(key, at, &mut rng));
            base_parts_burst(&mut commands, &fxl, class, btf, outcome.fallen);
            hit_fx(&mut commands, &fxl, bd, at, s.vel, None, Surface { body: Some(be), normal, material: Some(key) });
            section_fx(&mut commands, bd, key, at, s.vel, (be, btf));
            scars.write_batch(scar(bd, &hp, &class.sections[k].material, k, (be, btf), at, s.vel));
            // A star mortar bursts where it struck, after its direct hit.
            if s.payload.blast.is_some() {
                detonate.write(Detonate { bullet: s.bullet.clone(), at, shooter: Some(s.shooter), owner: Some(s.side) });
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
            let allied_hull = s.payload.mine.is_some() && table.allied(s.side, ship.side);
            if let Some(n) = hull_normal
                && ricochet(&mut s, &mut tf, bd, key, at, n, hull, allied_hull, &mut rng, &mut sfx)
            {
                continue;
            }
        }
        // Not retail: a repair shell (#257) heals the struck section of a friendly ship and does nothing to a hostile one; on either
        // it is spent with its impact sound and effect: no damage, net or burst. A warning shot glances off as any (below).
        if let (Some((_, k, at)), Some(si), Some(repair), false) = (best, best_ship, &bd.repair, s.harmless)
            && let Ok((se, stf, ship, mut hp, ..)) = ships.get_mut(si)
        {
            let class = &lib.classes[ship.class];
            let key = material_key(&class.sections[k].material);
            if table.allied(s.side, ship.side) {
                repair_section(class, &mut hp, k, repair, &mut rng);
            }
            sfx.write_batch(bd.impact_sound(key, at, &mut rng));
            hit_fx(&mut commands, &fxl, bd, at, s.vel, Some((se, stf)), Surface { body: Some(se), normal: hull_normal, material: Some(key) });
            crate::queue_removal(&mut commands, e);
            continue;
        }
        // A gravity charge (a gravity well its only payload) bursts on the hull it strikes, a Nova is spent there (star mortars hit,
        // then burst, below; so does a well carried with a blast or by a mine, #257); warning shots splash harmlessly.
        let charge = s.payload.grav.is_some() && s.payload.blast.is_none() && s.payload.mine.is_none();
        if let (Some((_, k, at)), true) = (best, s.harmless || s.payload.nova || charge) {
            if s.harmless {
                // A warning shot glances off: the bullet's ricochet sound for the struck material.
                let material = best_ship.and_then(|si| ships.get(si).ok()).map(|x| lib.classes[x.2.class].sections[k].material.clone()).unwrap_or_default();
                let key = material_key(&material);
                ricochet_sound(&mut sfx, bd, key, at);
                hit_fx(&mut commands, &fxl, bd, at, s.vel, None, Surface::default());
            } else if s.payload.bursts() {
                detonate.write(Detonate { bullet: s.bullet.clone(), at, shooter: Some(s.shooter), owner: Some(s.side) });
            }
            crate::queue_removal(&mut commands, e);
            continue;
        }
        if let (Some((_, k, at)), Some(si)) = (best, best_ship) {
            let (se, stf, ship, mut hp, mut fires, mission, _) = ships.get_mut(si).unwrap();
            let scale = difficulty.of(Some((s.shooter, s.side)), Some((se, ship.side)));
            let target = ShipTarget { entity: se, transform: stf, class: &lib.classes[ship.class], invuln: mission.map_or(0.0, |m| m.invuln), crew: crew_critical(ship) };
            let surface = Surface { body: Some(se), normal: hull_normal, material: Some(material_key(&target.class.sections[k].material)) };
            hit_ship(&mut commands, &fxl, &mut rng, (&mut sfx, &mut hits, &mut scars, &mut tally), bd, &s, target, &mut hp, &mut fires, k, at, 1.0, scale);
            if let Ok(t) = tethers.get(e) {
                tethered.write(Tethered { tether: t.0, victim: se, at });
            }
            hit_fx(&mut commands, &fxl, bd, at, s.vel, Some((se, stf)), surface);
            if s.payload.bursts() {
                detonate.write(Detonate { bullet: s.bullet.clone(), at, shooter: Some(s.shooter), owner: Some(s.side) });
            }
            crate::queue_removal(&mut commands, e);
        } else if let Some(t) = ground {
            // Land: the shot is spent with its impact; explosive and lobbed shells burst there. A hit on the island or base mesh
            // between sections plays only the shell's own impact effect (#964): no material effect, no scar.
            let at = p0.lerp(p1, t.min(1.0));
            if !s.harmless && (s.aim.is_some() || s.payload.any()) {
                detonate.write(Detonate { bullet: s.bullet.clone(), at, shooter: Some(s.shooter), owner: Some(s.side) });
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
            // A shell faces its flight; a mine at rest keeps the way it last faced.
            if s.vel != Vec3::ZERO {
                tf.look_to(s.vel, Vec3::Y);
            }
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
/// between random vertices of the nearest cloth section's own mesh (the effect's ASSIGN_RANDOM_POSITIONS_FROM_MESH_VERTEXES).
pub(super) const NET_ON_SAIL: &str = "EnergyNetOnSail";

fn is_cloth(s: &crate::data::Section) -> bool {
    material_key(&s.material) == "Cloth"
}

/// The section a net hit at world point `at` lands on: the single cloth section whose box centre is nearest, including a sail that is
/// already destroyed. A hull hit also takes the nearest cloth section. None when the ship has no cloth section: no net, no slowdown.
pub(super) fn net_section(class: &crate::data::Class, tf: &Transform, at: Vec3) -> Option<usize> {
    crate::collision::nearest_section_matching(class, tf, at, |i| is_cloth(&class.sections[i]))
}

/// Vertices of the net's section (`net_section`) for a hit at hull-space `local`. Empty when the ship has no cloth section.
#[cfg(test)]
fn net_sail_vertices(class: &crate::data::Class, tf: &Transform, local: Vec3) -> Vec<Vec3> {
    net_section(class, tf, tf.transform_point(local)).map_or(vec![], |i| class.sections[i].tris.iter().flatten().copied().collect())
}

fn net_on_sail(commands: &mut Commands, fxl: &FxLib, class: &crate::data::Class, ship: Entity, stf: &Transform, section: usize) {
    let vertices: Vec<Vec3> = class.sections[section].tris.iter().flatten().copied().collect();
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
    /// Script vulnerability: 'Invulnerable Percent' 1.0 takes no damage and no fire; partial values are a floor a hit may not cross (`apply_hit`).
    pub(super) invuln: f32,
    /// Its engineers' critical factor (`crew_critical`).
    pub(super) crew: f32,
}

/// A shell striking section `k` of a ship at `at`: damage, fire, hull scar and sounds (the impact effect is the caller's). `power`
/// multiplies the damage roll (1 for shells; a beam's ramp, `combat/beam.rs`), `scale` is the difficulty factor (`combat::difficulty`, `side_damage_scale`).
#[expect(clippy::too_many_arguments, reason = "one hit: the world handles it needs plus the hit's own facts")]
pub(super) fn hit_ship(
    commands: &mut Commands,
    fxl: &FxLib,
    rng: &mut Rng,
    (sfx, hits, scars, tally): (&mut MessageWriter<Sfx>, &mut MessageWriter<Hit>, &mut MessageWriter<crate::decals::Scar>, &mut crate::stats::Tallies),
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
    let ShipTarget { entity: se, transform: stf, class, invuln, crew } = target;
    let sec = &class.sections[k];
    let key = material_key(&sec.material);
    hits.write(Hit { shooter: s.shooter, victim: se, side: Some(s.side), gun: true });
    if let Some((duration, dissipated)) = bd.net {
        // The net lies on the nearest cloth section and holds the ship only while that sail stands; a ship with no sail gets none (#781).
        let section = net_section(class, stf, at);
        commands.entity(se).queue(move |mut w: EntityWorldMut| {
            // A net hit orders a cloaking or cloaked ship to decloak. PROVISIONAL: also on a ship with no sail (not read).
            if let Some(mut c) = w.get_mut::<crate::cloak::Cloak>() {
                c.stop();
            }
            let Some(section) = section else { return };
            let net = status::Net { left: duration, dissipated, section };
            if let Some(mut n) = w.get_mut::<status::Netted>() {
                n.0.push(net);
            } else {
                w.insert(status::Netted(vec![net]));
            }
        });
        if let Some(section) = section {
            net_on_sail(commands, fxl, class, se, stf, section);
        }
    }
    if s.torpedo {
        info!("Torpedo hit {} ({}){}", class.name, sec.label, if invuln >= 1.0 { " [training: invulnerable]" } else { "" });
    }
    // Decoded: no check for an existing fire on the section, so one section can burn several fires.
    // This one ship, a lifeboat of mission 9, never catches fire.
    let kind = Profile { burns: class.name != "Ship_Navy_Lifeboat_Mission9", crew };
    let outcome = apply_hit(class, hp, k, &|sec| scaled(bd.damage[material_key(&sec.material)], scale * power), invuln, kind, rng);
    tally.hit(Some(s.side), se, outcome.core, outcome.guns);
    for &(j, c) in &outcome.criticals {
        debug!("critical on {} of {}: {}", class.sections[j].label, class.name, class.sections[j].criticals[c]);
    }
    if invuln < 1.0 {
        scars.write_batch(scar(bd, hp, &sec.material, k, (se, stf), at, s.vel));
    }
    section_fx(commands, bd, key, at, s.vel, (se, stf));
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
    if outcome.fallen.contains(&k) {
        // Retail pool per section material (Damage_<Wood|Metal|Sail|Stone>01-05, 600 units). PROVISIONAL: played on section loss.
        if let Some(p) = damage_pool(key) {
            sfx.write(damage_sfx(p, at, rng));
        }
        info!("{} of {} destroyed", sec.label, class.name);
    }
}

#[cfg(test)]
mod net_sail_tests {
    use super::net_sail_vertices;
    use crate::data::{Class, Section};
    use bevy::prelude::{Transform, Vec3};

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

    fn verts(class: &Class, local: Vec3) -> Vec<Vec3> {
        net_sail_vertices(class, &Transform::IDENTITY, local)
    }

    #[test]
    fn a_hit_uses_only_the_nearest_cloth_section() {
        let class = class(vec![
            hull(Vec3::ZERO),
            cloth("mast_1_cloth", Vec3::new(0.0, 0.0, -10.0)),
            cloth("mast_2_cloth", Vec3::new(0.0, 0.0, 10.0)),
            cloth("Mast_2_top", Vec3::new(0.0, 4.0, 10.0)),
        ]);
        let v = verts(&class, Vec3::new(0.0, 0.0, 10.0));
        assert_eq!(v.len(), 3, "only the nearest section, not the rest of the mast");
        assert!(v.iter().all(|p| (p.z - 10.0).abs() < 1.5 && p.y.abs() < 1.5), "{v:?}");
        let hull_hit = verts(&class, Vec3::new(0.0, 0.0, 8.0));
        assert_eq!(hull_hit.len(), 3);
        assert!(hull_hit.iter().all(|p| (p.z - 10.0).abs() < 1.5 && p.y.abs() < 1.5), "{hull_hit:?}");
    }

    #[test]
    fn a_destroyed_sail_still_takes_the_net() {
        let class = class(vec![hull(Vec3::ZERO), cloth("mast_1_cloth", Vec3::new(0.0, 0.0, -10.0)), cloth("mast_2_cloth", Vec3::new(0.0, 0.0, 10.0))]);
        // The helper no longer reads hit points: a destroyed sail is still the nearest cloth section.
        let v = verts(&class, Vec3::new(0.0, 0.0, 10.0));
        assert_eq!(v.len(), 3, "the destroyed sail still takes the net");
        assert!(v.iter().all(|p| (p.z - 10.0).abs() < 1.5), "{v:?}");
    }

    #[test]
    fn no_net_is_drawn_when_the_ship_has_no_cloth() {
        let class = class(vec![hull(Vec3::ZERO)]);
        assert!(verts(&class, Vec3::ZERO).is_empty());
    }
}

#[cfg(test)]
mod section_fx_tests {
    use super::splinter_fx;

    /// #964: the material effect needs the shell's upper damage on that material strictly above 10; iron, cloth and dragon have none.
    #[test]
    fn only_wood_and_stone_struck_harder_than_10_throw_an_effect() {
        assert_eq!(splinter_fx("Wood", 10.0), None);
        assert_eq!(splinter_fx("Wood", 11.0), Some("Splintering_Wood"));
        assert_eq!(splinter_fx("Reinforced", 11.0), Some("Splintering_Wood"));
        assert_eq!(splinter_fx("Stone", 11.0), Some("Rock_Chunks"));
        for key in ["Iron", "Cloth", "Dragon"] {
            assert_eq!(splinter_fx(key, 100.0), None, "{key}");
        }
    }
}
