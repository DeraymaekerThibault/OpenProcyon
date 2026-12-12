//! The border zone of the waypoint follower ships and dragons share (#951, docs/re/movement.md "Border zone"): every waypoint a ship
//! or dragon is given is clamped to its zone when it is given (`Zone::clamp`, through `Ship::set_course` and `Dragon::set_course`),
//! and nothing steers one that is already outside back in. With no rule-set polygon the zone is the map's world box, buffer band included (`world_min`..`world_max`, else the square of
//! `world_half`), so no ship is ever sent off the map. A human captain's ship outside its zone has its throttle zeroed at every think
//! (`think`); the helmsman's line is `crew.rs`'s. PROVISIONAL: the default zone's exact edge is not yet checked against a stored
//! waypoint in play.
use bevy::prelude::*;

use crate::rules::Region;

/// The world box's half side when a battle has no map (`data::MapDoc::half`'s default).
pub const DEFAULT_HALF: f32 = 1000.0;

/// A map's world box in game axes (x, y): a ship's default border zone.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WorldBox {
    pub min: Vec2,
    pub max: Vec2,
}
impl WorldBox {
    /// The square of half side `half` round the origin.
    pub fn square(half: f32) -> Self {
        WorldBox { min: Vec2::splat(-half), max: Vec2::splat(half) }
    }
    /// A map's box (`data::MapDoc::world_box`).
    pub fn of_map(doc: &crate::data::MapDoc) -> Self {
        let (lo, hi) = doc.world_box();
        WorldBox { min: Vec2::new(lo[0] as f32, lo[1] as f32), max: Vec2::new(hi[0] as f32, hi[1] as f32) }
    }
}
impl Default for WorldBox {
    fn default() -> Self {
        WorldBox::square(DEFAULT_HALF)
    }
}

/// The battle's world box. Battle setup inserts it; a ship takes it into its zone when it is created (`Ship`'s insert hook).
#[derive(Resource, Clone, Copy, Debug, PartialEq)]
pub struct Playable(pub WorldBox);

/// One ship's border zone (`Set/Clear Group/Unit Border Zone`, `Set Group/Unit Border Zone Return Point`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Zone {
    /// The rules' polygon (game axes x, y), or None for the world box.
    pub polygon: Option<Region>,
    /// The map's world box (`Playable`).
    pub world: WorldBox,
    /// A fixed return point: a waypoint given while outside becomes this.
    pub return_point: Option<Vec3>,
    /// Where the ship last was inside the zone (kept only while no fixed return point is set): the return point otherwise.
    pub last_inside: Option<Vec3>,
}

/// Game axes (x, y) of a Bevy position.
fn flat(p: Vec3) -> Vec2 {
    Vec2::new(p.x, -p.z)
}

impl Zone {
    /// Whether a Bevy-space position lies inside the zone (its height does not count). The box's edge counts as inside.
    pub fn contains(&self, p: Vec3) -> bool {
        let q = flat(p);
        match &self.polygon {
            Some(r) => r.contains(q),
            None => q.cmpge(self.world.min).all() && q.cmple(self.world.max).all(),
        }
    }

    /// A new shape (`Set/Clear Group/Unit Border Zone`): the last inside point of the old one does not carry over.
    pub fn set_polygon(&mut self, polygon: Option<Region>) {
        if self.polygon != polygon {
            self.polygon = polygon;
            self.last_inside = None;
        }
    }

    /// Remembers `pos` as the last inside point while it is inside and no fixed return point is set.
    pub fn note(&mut self, pos: Vec3) {
        if self.return_point.is_none() && self.contains(pos) && self.last_inside != Some(pos) {
            self.last_inside = Some(pos);
        }
    }

    /// The waypoint a ship at `pos` is given for `to`: kept inside the zone; moved to where the line from `pos` toward it leaves the
    /// zone when it lies outside; while the ship itself is outside, its return point (the fixed one, else the last inside point).
    /// PROVISIONAL: a ship outside that was never inside (and has no fixed point) keeps the waypoint; the original's start value of
    /// the last inside point is not known.
    pub fn clamp(&mut self, pos: Vec3, to: Vec3) -> Vec3 {
        if !self.contains(pos) {
            return self.return_point.or(self.last_inside).unwrap_or(to);
        }
        self.note(pos);
        if self.contains(to) { to } else { self.exit(pos, to) }
    }

    /// Where the line from `from` (inside) toward `to` (outside) first leaves the zone; the height is `to`'s.
    fn exit(&self, from: Vec3, to: Vec3) -> Vec3 {
        let (a, d) = (flat(from), flat(to) - flat(from));
        let t = match &self.polygon {
            None => [(a.x, d.x, self.world.min.x, self.world.max.x), (a.y, d.y, self.world.min.y, self.world.max.y)]
                .into_iter()
                .filter(|(_, dv, ..)| *dv != 0.0)
                .map(|(av, dv, lo, hi)| ((if dv > 0.0 { hi } else { lo }) - av) / dv)
                .fold(1.0_f32, f32::min),
            Some(r) => (0..r.0.len())
                .filter_map(|i| {
                    let (p, q) = (r.0[i], r.0[(i + 1) % r.0.len()]);
                    let e = q - p;
                    let den = d.perp_dot(e);
                    if den == 0.0 {
                        return None;
                    }
                    let t = (p - a).perp_dot(e) / den;
                    let u = (p - a).perp_dot(d) / den;
                    ((0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&u)).then_some(t)
                })
                // No crossing found (the ship on a vertex, a degenerate volume): the ship's own position, never the outside point.
                .reduce(f32::min)
                .unwrap_or(0.0),
        };
        let at = a + d * t.clamp(0.0, 1.0);
        Vec3::new(at.x, to.y, -at.y)
    }
}

/// The battle's world box for a ship or dragon created now: the `Playable` resource's, when battle setup has set one.
pub(crate) fn take_world(mut world: bevy::ecs::world::DeferredWorld, ctx: bevy::ecs::lifecycle::HookContext) {
    let Some(b) = world.get_resource::<Playable>().map(|p| p.0) else { return };
    if let Some(mut ship) = world.get_mut::<crate::Ship>(ctx.entity)
        && ship.zone.world != b
    {
        ship.zone.world = b;
    }
    if let Some(mut dragon) = world.get_mut::<crate::dragons::Dragon>(ctx.entity)
        && dragon.zone.world != b
    {
        dragon.zone.world = b;
    }
}

/// Every tick, after the captains: each ship remembers its last inside point, and at every think of a human captain's ship (the command
/// ship, or one the rules gave `Captain_Human`) that is outside its zone the throttle is set to 0. It is not steered: it coasts, and a
/// throttle the player gives it lasts until the next think.
#[allow(clippy::type_complexity)]
pub fn think(
    time: Res<Time>,
    mut start: crate::scenario::BattleStart,
    mut clocks: Local<std::collections::HashMap<Entity, crate::ship::ThinkClock>>,
    mut ships: Query<(Entity, &Transform, &mut crate::Ship, &crate::combat::Health, Has<crate::commands::Commander>, Option<&crate::campaign::MissionShip>)>,
    spawn_order: Query<&crate::scenario::SpawnIndex>,
) {
    if start.is_new() {
        clocks.clear();
    }
    let now = time.elapsed_secs();
    clocks.retain(|e, _| ships.contains(*e));
    for (e, tf, mut ship, h, commander, ms) in &mut ships {
        if h.destroyed {
            continue;
        }
        let pos = tf.translation;
        ship.zone.note(pos);
        if !(commander || ms.is_some_and(|m| m.human)) {
            continue;
        }
        let number = crate::scenario::SpawnIndex::of(&spawn_order, e).0 as usize;
        let due = clocks.entry(e).or_insert_with(|| crate::ship::ThinkClock::new(now, number)).due(now).is_some();
        if due && !ship.zone.contains(pos) && ship.throttle != Some(0.0) {
            ship.throttle = Some(0.0);
        }
    }
}

#[cfg(test)]
mod tests;
