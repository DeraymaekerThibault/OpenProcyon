//! What a nebula does to the objects in it (docs/re/nebula-landmark.md section 3): its inside and left lists, refreshed every
//! 1.5 s, the slow-down of draining clouds, trapping, lightning, meteors, wind damage and the wind force. Every roll is drawn
//! from the battle generator, in the original's order: per nebula, the lightning pulse (one draw, then the bolt's points), then
//! one meteor roll per listed ship (plus the section draw on a hit); per tick, one wind-torque draw per ship the wind pushes.
use bevy::prelude::*;

use super::{StormFlash, StormShift, Storms, WeatherDamage};
use crate::combat::Rng;
use crate::{TICK_SECS as TICK, fx};

/// The inside lists are rebuilt when more than this much game time has passed since the last rebuild (s).
pub const REFRESH_SECS: f32 = 1.5;
// Terrain_Nebula.wot constants.
const LIGHTNING_MIN_SHIP_DISTANCE: f32 = 50.0;
const LIGHTNING_MIN_LENGTH: f32 = 100.0;
const LIGHTNING_HEIGHT: f32 = 200.0;
const METEOR_HIT_MODIFIER: f32 = 80.0;
/// Tries of the lightning point sampler (the last try is used anyway).
const LIGHTNING_TRIES: usize = 50;
/// The authored Wind Magnitude is stored times this.
pub const WIND_SCALE: f32 = 1000.0;
/// No wind (force or damage) within this fraction of the radius from the centre.
const WIND_CALM: f32 = 0.05;
/// The torque kick: 8 x the wind force x a draw, acting this far from the ship toward the centre.
const WIND_KICK: f32 = 8.0;
const WIND_KICK_LEVER: f32 = 10.0;

/// One nebula's run-time lists and clocks (parallel to `Storms`).
#[derive(Clone, Debug, Default)]
pub struct Lists {
    /// The objects inside at the last refresh (ships, then bases and armed islands), plus those a trapping nebula keeps.
    pub inside: Vec<Entity>,
    /// The objects that were inside at the refresh before and are not now; a trapping nebula folds them back into `inside`.
    pub left: Vec<Entity>,
    /// 'Set All Nebulas To Trap Objects' sets this flag on every nebula.
    pub trapping: bool,
    pub(super) since_refresh: f32,
    /// Seconds since the last lightning pulse, meteor pulse and wind-damage pulse.
    pub(super) since: [f32; 3],
}

impl Lists {
    /// One refresh: the old inside list becomes the left list, every object `found` inside now (in scan order) is listed and taken
    /// off the left list; a trapping nebula then lists the left ones again, so nothing it ever held leaves.
    pub fn refresh(&mut self, found: impl IntoIterator<Item = Entity>) {
        self.left = std::mem::take(&mut self.inside);
        for e in found {
            self.inside.push(e);
            self.left.retain(|x| *x != e);
        }
        if self.trapping {
            self.inside.append(&mut self.left);
        }
    }
}

/// The lists of every nebula of the battle, in `Storms` order.
#[derive(Resource, Default)]
pub struct NebulaLists(pub Vec<Lists>);

/// The objects on any nebula's inside list, for 'Unit is Within any Nebula'.
#[derive(Resource, Default)]
pub struct InNebula(pub std::collections::HashSet<Entity>);

/// A clock that fires when more than `period` (no floor) has passed since it last fired; the remainder is dropped.
pub(super) fn due(since: &mut f32, period: f32, dt: f32) -> bool {
    *since += dt;
    let fire = *since > period;
    if fire {
        *since = 0.0;
    }
    fire
}

/// A ship of render radius `radius` (`Class::render_radius`) is hit by a meteor pulse when its draw is under this: 2 x radius / 80.
pub fn meteor_hit_chance(radius: f32) -> f32 {
    2.0 * radius / METEOR_HIT_MODIFIER
}

/// The section a meteor strikes: the generator's value as a signed integer, modulo the section count, made positive.
pub fn meteor_section(bits: u32, sections: usize) -> usize {
    (bits as i32 % sections.max(1) as i32).unsigned_abs() as usize
}

/// A lightning pulse makes a bolt when bit 2 of its draw is set (one pulse in two).
pub fn bolt_drawn(bits: u32) -> bool {
    bits & 4 != 0
}

/// The swirl of the wind: the direction to the centre turned by 36 degrees about the vertical while the nebula traps, else 60.
/// PROVISIONAL: the sense of the turn (here counter-clockwise seen from above) is not checked.
pub fn swirl_degrees(trapping: bool) -> f32 {
    if trapping { 36.0 } else { 60.0 }
}

/// The wind force (Bevy axes) on an object at `at` in a nebula with this centre and radius, or none within 5 % of the radius from
/// the centre: the vector to the centre turned about the vertical by the swirl, normalised, times the strength (authored x 1000),
/// plus the nebula's own velocity divided by the tick. Also the unit vector toward the centre (the torque kick's lever).
pub fn wind_force(at: Vec3, centre: Vec3, radius: f32, strength: f32, trapping: bool, velocity: Vec3) -> Option<(Vec3, Vec3)> {
    let to = centre - at;
    if to.length() <= WIND_CALM * radius {
        return None;
    }
    let turned = Quat::from_rotation_y(swirl_degrees(trapping).to_radians()) * to;
    Some((turned.normalize_or_zero() * strength + velocity / TICK, to.normalize_or_zero()))
}

/// One point of a bolt: per try one draw per polygon vertex (its weight) and one for the height; the point is the weighted mean of
/// the vertices (moved by `offset`), its height uniform within 200 of `height`. Retried while within 50 of any of `avoid`, at most
/// 50 tries (the last is used anyway). None for a polygon without vertices.
pub fn lightning_point(poly: &[Vec2], offset: Vec3, height: f32, avoid: &[Vec3], rng: &mut Rng) -> Option<Vec3> {
    if poly.is_empty() {
        return None;
    }
    let mut at = Vec3::ZERO;
    for _ in 0..LIGHTNING_TRIES {
        let (mut sum, mut weight) = (Vec2::ZERO, 0.0);
        for v in poly {
            let w = rng.f();
            sum += *v * w;
            weight += w;
        }
        let p = if weight > 0.0 { sum / weight } else { poly[0] };
        let h = height + (2.0 * rng.f() - 1.0) * LIGHTNING_HEIGHT;
        at = Vec3::new(p.x + offset.x, h, -p.y + offset.z);
        if avoid.iter().all(|o| o.distance(at) >= LIGHTNING_MIN_SHIP_DISTANCE) {
            break;
        }
    }
    Some(at)
}

/// A bolt's two ends: the first point, then a second sampled the same way, again while closer than 100 to the first, at most 50
/// times (the last is used even if short).
pub fn lightning_segment(poly: &[Vec2], offset: Vec3, height: f32, avoid: &[Vec3], rng: &mut Rng) -> Option<(Vec3, Vec3)> {
    let a = lightning_point(poly, offset, height, avoid, rng)?;
    let mut b = a;
    for _ in 0..LIGHTNING_TRIES {
        b = lightning_point(poly, offset, height, avoid, rng)?;
        if a.distance(b) >= LIGHTNING_MIN_LENGTH {
            break;
        }
    }
    Some((a, b))
}

/// The slow-down factor of a ship on a draining nebula's inside list: clamp(1 - distance / radius, 0, 1), 1 at the centre. Its
/// thrust and top speed are multiplied by 1 - factor (`Ship::sail_energy`).
pub fn depth_factor(distance: f32, radius: f32) -> f32 {
    if radius > 0.0 { (1.0 - distance / radius).clamp(0.0, 1.0) } else { 0.0 }
}

/// Every nebula object is an obstacle for the computer captains: it has no collision shape, so it is the default unit bounding
/// sphere, (centre, radius 1). PROVISIONAL: the sphere sits at the polygon's centre (moved with the nebula), not at the nebula
/// object's map position, which is not exported.
pub fn avoid_spheres(storms: &Storms, shift: &StormShift) -> Vec<(Vec3, f32)> {
    storms.0.iter().filter(|n| !n.region.0.is_empty()).map(|n| (n.centre + shift.0.get(&n.name).map_or(Vec3::ZERO, |s| s.0), 1.0)).collect()
}

type ShipQuery<'w, 's> = Query<'w, 's, (Entity, &'static mut Transform, &'static crate::Ship, &'static crate::combat::Health, Option<&'static crate::campaign::MissionShip>)>;
type Listed<'a> = (Entity, &'a Transform, &'a crate::Ship, &'a crate::combat::Health, Option<&'a crate::campaign::MissionShip>);

/// A listed ship the weather acts on: not destroyed, not hidden by the rules.
fn listed<'a>(ships: &'a ShipQuery, e: Entity) -> Option<Listed<'a>> {
    ships.get(e).ok().filter(|(_, _, _, h, ms)| !h.destroyed && ms.is_none_or(|m| m.visible))
}

/// Per tick and nebula: the 1.5 s membership refresh, the trapped objects carried along, then the lightning, meteor and
/// wind-damage pulses. Destroyed ships and ships the rules hide are never listed (PROVISIONAL), nor are mines, shells, rocks,
/// animals and other nebulae.
pub(super) fn storms(
    time: Res<Time>,
    lib: Res<crate::combat::Library>,
    active: Option<Res<crate::rules::BattleScript>>,
    (setups, damage, shift, fxl): (Option<Res<Storms>>, Option<Res<WeatherDamage>>, Res<StormShift>, Option<Res<fx::FxLib>>),
    mut commands: Commands,
    mut ships: ShipQuery,
    bases: Query<(Entity, &Transform, &crate::combat::Health), (With<crate::combat::ArmedBase>, Without<crate::Ship>)>,
    (mut strike, mut sfx, mut flashes): (MessageWriter<crate::combat::Strike>, MessageWriter<crate::audio::Sfx>, MessageWriter<StormFlash>),
    (mut rng, spawn_order): (ResMut<crate::combat::SimRng>, Query<&crate::scenario::SpawnIndex>),
    (mut lists, mut inside, mut cosmetic): (ResMut<NebulaLists>, ResMut<InNebula>, Local<Rng>),
) {
    inside.0.clear();
    let Some(map) = setups else {
        lists.0.clear();
        return;
    };
    if map.is_changed() || lists.0.len() != map.0.len() {
        lists.0 = vec![Lists::default(); map.0.len()];
    }
    let trap = active.as_ref().is_some_and(|s| s.script.nebula_trap);
    let dt = time.delta_secs();
    for (n, l) in map.0.iter().zip(lists.0.iter_mut()) {
        let (offset, step) = shift.0.get(&n.name).copied().unwrap_or_default();
        l.trapping = trap;
        if due(&mut l.since_refresh, REFRESH_SECS, dt) {
            // A destroyed or removed object leaves the lists (a trapping nebula would otherwise keep it for good).
            let standing = |e: &Entity| listed(&ships, *e).is_some() || bases.get(*e).is_ok_and(|b| !b.2.destroyed);
            l.inside.retain(standing);
            l.left.retain(standing);
            let found_ships = crate::scenario::in_spawn_order(&spawn_order, ships.iter(), |x| x.0)
                .into_iter()
                .filter(|(_, tf, _, h, ms)| !h.destroyed && ms.is_none_or(|m| m.visible) && n.contains(tf.translation, offset));
            let found_bases =
                crate::scenario::in_spawn_order(&spawn_order, bases.iter(), |x| x.0).into_iter().filter(|(_, tf, h)| !h.destroyed && n.contains(tf.translation, offset));
            let found: Vec<Entity> = found_ships.map(|x| x.0).chain(found_bases.map(|x| x.0)).collect();
            l.refresh(found);
        }
        inside.0.extend(l.inside.iter().copied());
        // A trapping nebula carries what it holds by its own move this tick (PROVISIONAL: ships only; bases do not move).
        if l.trapping && step != Vec3::ZERO {
            for &e in &l.inside {
                if let Ok((_, mut tf, _, h, ms)) = ships.get_mut(e)
                    && !h.destroyed
                    && ms.is_none_or(|m| m.visible)
                {
                    tf.translation += step;
                }
            }
        }
        let Some(damage) = damage.as_deref() else { continue };
        let (storm, meteors) = (&n.storm, &n.meteors);
        // Lightning: one draw per pulse; bit 2 makes a bolt.
        if storm.lightning && due(&mut l.since[0], storm.lightning_recharge, dt) && bolt_drawn(rng.bits()) {
            let avoid: Vec<Vec3> = l.inside.iter().filter_map(|e| ships.get(*e).map(|s| s.1.translation).or_else(|_| bases.get(*e).map(|b| b.1.translation)).ok()).collect();
            if let Some((a, b)) = lightning_segment(&n.region.0, offset, n.centre.y + offset.y, &avoid, &mut rng) {
                let hit = l
                    .inside
                    .iter()
                    .filter_map(|e| listed(&ships, *e))
                    .filter_map(|(e, tf, ship, h, _)| {
                        let inv = tf.to_matrix().inverse();
                        crate::combat::ship_segment_hit(&lib.classes[ship.class], h, inv.transform_point3(a), inv.transform_point3(b)).map(|(t, section)| (t, e, section))
                    })
                    .min_by(|x, y| x.0.total_cmp(&y.0));
                let at = hit.map_or(a.lerp(b, 0.5), |(t, ..)| a.lerp(b, t));
                if let Some((_, victim, section)) = hit {
                    strike.write(crate::combat::Strike { victim, damage: damage.0["lightning"].clone(), section });
                    sfx.write(crate::audio::Sfx { name: format!("Solar_Storm_Lightning_ShipImpact0{}", cosmetic.variant(6)), at: Some(at), vol: 1.0, max: 800.0 });
                }
                flashes.write(StormFlash { at, from: a, to: b, hit: hit.is_some() });
                // The bolt effect plays whether or not it hits (PROVISIONAL: a miss plays it at the bolt's middle).
                if let Some(fxl) = fxl.as_deref() {
                    let tf = Transform::from_translation(at);
                    fx::spawn(&mut commands, fxl, "Lightning", None, tf, tf, true);
                }
            }
        }
        // Meteors: one draw per listed ship, and one more for the section of a hit.
        if meteors.on && due(&mut l.since[1], meteors.recharge, dt) {
            for e in &l.inside {
                let Some((e, tf, ship, ..)) = listed(&ships, *e) else { continue };
                let class = &lib.classes[ship.class];
                if class.sections.is_empty() || rng.f() >= meteor_hit_chance(class.render_radius) {
                    continue;
                }
                let section = meteor_section(rng.bits(), class.sections.len());
                let s = &class.sections[section];
                let hit = tf.transform_point((s.min + s.max) / 2.0);
                strike.write(crate::combat::Strike { victim: e, damage: damage.0["meteor"].clone(), section });
                sfx.write(crate::audio::Sfx { name: format!("Damage_Stone0{}", cosmetic.variant(5)), at: Some(hit), vol: 1.0, max: 600.0 });
                if let Some(fxl) = fxl.as_deref() {
                    let t = Transform::from_translation(hit);
                    fx::spawn(&mut commands, fxl, "Explosion_Light", None, t, t, true);
                }
            }
        }
        // Wind damage: every cloth section of every listed ship beyond 5 % of the radius, once per pulse (every tick at period 0).
        if storm.winds && due(&mut l.since[2], storm.wind_damage_frequency, dt) {
            for e in &l.inside {
                let Some((e, tf, ship, ..)) = listed(&ships, *e) else { continue };
                if tf.translation.distance(n.centre + offset) <= WIND_CALM * n.radius {
                    continue;
                }
                for (section, _) in lib.classes[ship.class].sections.iter().enumerate().filter(|(_, s)| s.material.contains("Cloth")) {
                    strike.write(crate::combat::Strike { victim: e, damage: damage.0["wind"].clone(), section });
                }
            }
        }
        // Not retail: sheet lightning inside a storm with lightning, heard when near. Presentation only (cosmetic draws).
        if storm.lightning && cosmetic.f() < dt * 0.4 {
            let c = n.centre + offset;
            sfx.write(crate::audio::Sfx { name: format!("Solar_Storm_Lightning0{}", cosmetic.variant(8)), at: Some(c), vol: 0.8, max: 1500.0 }); // PROVISIONAL: lightning sound level and range are eyeballed
            flashes.write(StormFlash { at: c, from: c, to: c, hit: false });
        }
    }
}

/// The wind force of every nebula with winds on, through the shared field routine (`field::FieldVelocity::push` with the hull's
/// response), on each listed ship inside its sphere and polygon now and beyond 5 % of its radius; then the torque kick: 8 x the
/// force x one battle draw, at a point 10 units from the ship toward the centre (`field::yaw_push`). Runs between
/// `field::forces` and `field::integrate`.
pub(super) fn wind(
    time: Res<Time>,
    lib: Res<crate::combat::Library>,
    (setups, lists, shift): (Option<Res<Storms>>, Res<NebulaLists>, Res<StormShift>),
    mut rng: ResMut<crate::combat::SimRng>,
    mut ships: Query<(
        &mut crate::Ship,
        &Transform,
        &crate::combat::Health,
        &mut crate::field::FieldVelocity,
        Option<&crate::campaign::MissionShip>,
        (Has<crate::collision::Pinned>, Option<&crate::docking::Docker>),
    )>,
) {
    let Some(map) = setups else { return };
    let dt = time.delta_secs();
    for (n, l) in map.0.iter().zip(&lists.0) {
        if !n.storm.winds {
            continue;
        }
        let (offset, step) = shift.0.get(&n.name).copied().unwrap_or_default();
        let velocity = if dt > 0.0 { step / dt } else { Vec3::ZERO };
        for &e in &l.inside {
            let Ok((mut ship, tf, h, mut field, mission, (pinned, docker))) = ships.get_mut(e) else { continue };
            let at = tf.translation;
            if h.destroyed || mission.is_some_and(|m| !m.visible) || !n.contains(at, offset) {
                continue;
            }
            let Some((force, toward)) = wind_force(at, n.centre + offset, n.radius, n.storm.wind_magnitude * WIND_SCALE, l.trapping, velocity) else { continue };
            let class = &lib.classes[ship.class];
            field.push(force, crate::field::ship_response(class));
            let u = rng.f();
            // PROVISIONAL: a hull the helm does not steer (pinned or docked) takes no turn, as with the current's yaw push.
            if !pinned && !docker.is_some_and(crate::docking::Docker::is_docked) {
                ship.ang_vel += crate::field::yaw_push(class, toward * WIND_KICK_LEVER, force * (WIND_KICK * u)) * dt;
            }
        }
    }
}

/// Each tick, every draining nebula gives each ship on its inside list its depth factor and each ship on its left list 0; the ship
/// keeps the last factor a nebula gave it. Hulls with the Dark Matter engine are never slowed. Thrust and top speed are multiplied
/// by 1 - factor (`Ship::sail_energy`).
pub(super) fn slowdown(
    setups: Option<Res<Storms>>,
    lists: Res<NebulaLists>,
    shift: Res<StormShift>,
    lib: Res<crate::data::Library>,
    mut ships: Query<(&mut crate::Ship, &Transform)>,
) {
    let Some(map) = setups else { return };
    for (n, l) in map.0.iter().zip(&lists.0).filter(|(n, _)| n.cloud.drain) {
        let centre = n.centre + shift.0.get(&n.name).map_or(Vec3::ZERO, |s| s.0);
        let factors = l.inside.iter().map(|e| (e, None)).chain(l.left.iter().map(|e| (e, Some(0.0))));
        for (&e, fixed) in factors {
            let Ok((mut ship, tf)) = ships.get_mut(e) else { continue };
            if lib.classes[ship.class].dark_matter {
                continue;
            }
            let q = 1.0 - fixed.unwrap_or_else(|| depth_factor(tf.translation.distance(centre), n.radius));
            if ship.sail_energy != q {
                ship.sail_energy = q;
            }
        }
    }
}
