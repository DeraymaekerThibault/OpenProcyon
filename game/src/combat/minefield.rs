//! Mines: their think (target pick and homing, docs/re/gunnery.md "Mine think and homing"), the owner's 100-mine cap, and the mines a
//! map places before the battle starts (Border Dispute, Red Rover): the same homing mines a minelayer drops, resting where the map
//! put them. The map script hands each field to a player (`Set Group/Unit Owner`), which sets the side they fight for.
use super::*;
use crate::Nearest;

/// Seconds between a mine's target picks; the first pick comes this long after the mine was created.
pub(super) const MINE_RESCAN: f32 = 5.0;
/// A mine's speed is multiplied by this after each tick's move.
const MINE_DRAG: f32 = 0.9;
/// A mine slower than this stops.
const MINE_STOP: f32 = 0.001;
/// A mine nudges its height toward its target's only when they differ by at least this much ...
const MINE_RISE_FROM: f32 = 0.05;
/// ... and by at most this much per think.
const MINE_RISE: f32 = 0.03;
/// An owner keeps at most this many mines: creating one more removes the owner's oldest.
pub(super) const MINE_CAP: usize = 100;

/// One tick of a mine's drift from `p`: it moves by its velocity (speed along its facing) for `dt` (one 0.033 s tick), then its speed
/// falls to 0.9 of itself, and to 0 under 0.001. Returns the new position.
pub(super) fn drift(p: Vec3, vel: &mut Vec3, dt: f32) -> Vec3 {
    let to = p + *vel * dt;
    *vel *= MINE_DRAG;
    if vel.length() < MINE_STOP {
        *vel = Vec3::ZERO;
    }
    to
}

/// A mine's target pick from `at`: the nearest candidate (already filtered by relation and visibility) whose centre is within `sight`
/// (plain 3-D centre distance, no target radius added). `candidates` come in spawn order; the first of equally near ones wins.
pub(super) fn pick(at: Vec3, sight: f32, candidates: impl IntoIterator<Item = (Entity, Vec3)>) -> Option<Entity> {
    candidates.into_iter().filter(|(_, p)| p.distance(at) <= sight).nearest_to(at, |c| c.1).map(|c| c.0)
}

/// What a think with a target does to a mine at `at` homing on `point` (a ship's torpedo homing point) at `speed`: its new velocity
/// (`speed` along the 3-D line to the point; the mine turns to face it) and its height change (toward the point by at most 0.03, none
/// when the height gap is under 0.05). None when the target is a cloakable hull fully cloaked (level exactly 1): then the mine neither
/// turns, nor changes speed, nor changes height.
pub(super) fn steer(at: Vec3, point: Vec3, fully_cloaked: bool, speed: f32) -> Option<(Vec3, f32)> {
    if fully_cloaked {
        return None;
    }
    let d = point - at;
    let rise = if d.y.abs() >= MINE_RISE_FROM { d.y.signum() * d.y.abs().min(MINE_RISE) } else { 0.0 };
    Some((d.normalize_or_zero() * speed, rise))
}

/// Of one owner's live mines `(spawn number, entity)`, of which `created` were created this tick, the ones to remove: one oldest for
/// each new mine that took the owner past `MINE_CAP` (an owner a script handed more than 100 placed mines loses one per new mine,
/// not all its extras at once).
pub(super) fn over_cap(mut mines: Vec<(u32, Entity)>, created: usize) -> Vec<Entity> {
    mines.sort_by_key(|m| m.0);
    let extra = mines.len().saturating_sub(MINE_CAP).min(created);
    mines.into_iter().take(extra).map(|m| m.1).collect()
}

/// Counts in the mines created this tick (after the guns and map mines spawned them, before shells move): each gets its think clock,
/// staggered by the world's count of mines of its class created so far (0.05 s x (n mod 10)); then an owner (the mine's side) that
/// now has more than `MINE_CAP` mines loses its oldest, one per new mine. A mine of no player yet (an unowned map mine, side
/// `alliance::NEUTRAL`) counts for no one. The removal is queued, so the old mine still takes part in this tick.
/// PROVISIONAL: whether the class count starts at 0 for the first mine (or counts the new mine itself) is not read.
pub(super) fn enlist(
    mut commands: Commands,
    mut mines: Query<(Entity, &mut Shell), Without<crate::Removed>>,
    order: Query<&crate::scenario::SpawnIndex>,
    mut made: Local<std::collections::HashMap<String, usize>>,
    mut start: crate::scenario::BattleStart,
) {
    if start.is_new() {
        made.clear();
    }
    let new: Vec<Entity> = mines.iter().filter(|(_, s)| matches!(s.payload, Payload::Mine { .. }) && s.mine_scan.clock.is_none()).map(|(e, _)| e).collect();
    if new.is_empty() {
        return;
    }
    let mut owners = vec![];
    for e in crate::scenario::in_spawn_order(&order, new, |e| *e) {
        let Ok((_, mut s)) = mines.get_mut(e) else { continue };
        let n = made.entry(s.bullet.clone()).or_default();
        s.mine_scan.clock = Some(crate::ship::ThinkClock::new(0.0, *n));
        *n += 1;
        if s.side == crate::alliance::NEUTRAL {
            continue;
        }
        match owners.iter_mut().find(|o: &&mut (Side, usize)| o.0 == s.side) {
            Some(o) => o.1 += 1,
            None => owners.push((s.side, 1)),
        }
    }
    for (side, created) in owners {
        let live =
            mines.iter().filter(|(_, s)| matches!(s.payload, Payload::Mine { .. }) && s.side == side).map(|(e, _)| (crate::scenario::SpawnIndex::of(&order, e).0, e)).collect();
        for e in over_cap(live, created) {
            crate::queue_removal(&mut commands, e);
        }
    }
}

/// The mines' think, after their drift (`shells`): every 16 ticks (0.528 s, `ship::ThinkClock`) a mine re-picks its target if more
/// than `MINE_RESCAN` seconds passed since the last pick: the nearest hostile ship it can see (a fully cloaked ship its owner does not
/// know is left out) within its sight. Between picks the stored target is kept whatever its state, until the ship is gone. With a
/// target, it homes (`steer`). A mine with no target does not move under its own power.
/// PROVISIONAL: wrecks and ships a mission rule hides are left out of the pick, as before (the original's visibility filter is only
/// read for the cloak).
pub(super) fn think(
    lib: Res<Library>,
    table: crate::alliance::Hostility,
    order: Query<&crate::scenario::SpawnIndex>,
    mut mines: Query<(Entity, &mut Shell, &mut Transform), (Without<Ship>, Without<crate::Joining>, Without<crate::Removed>)>,
    ships: Query<(Entity, &Transform, &Ship, &Health, Option<&crate::campaign::MissionShip>, Option<&crate::cloak::Cloak>), Without<crate::lifeboats::Lifeboat>>,
) {
    let mut mines: Vec<_> = mines.iter_mut().filter(|(_, s, _)| matches!(s.payload, Payload::Mine { .. })).collect();
    if mines.is_empty() {
        return;
    }
    mines.sort_by_key(|(e, ..)| order.get(*e).ok().copied());
    let candidates: Vec<_> = crate::scenario::in_spawn_order(&order, ships.iter(), |x| x.0);
    for (_, s, tf) in &mut mines {
        let Payload::Mine { sight, speed } = s.payload else { continue };
        let age = s.age;
        if s.mine_scan.clock.as_mut().and_then(|c| c.due(age)).is_none() {
            continue;
        }
        let at = tf.translation;
        if age - s.mine_scan.at > MINE_RESCAN {
            s.mine_scan.at = age;
            let side = s.side;
            let seen = candidates
                .iter()
                .filter(|(_, _, sh, h, m, c)| !h.destroyed && table.hostile(sh.side, side) && m.is_none_or(|m| m.visible) && c.is_none_or(|c| !c.hidden_from(side, &table)))
                .map(|(e, t, ..)| (*e, t.translation));
            s.mine_scan.prey = pick(at, sight, seen);
        }
        // A target that is gone is dropped (the original's world-release message); a wreck or a hidden ship is still homed on
        // until then or the next pick, though no hit is found on either.
        s.mine_scan.prey = s.mine_scan.prey.filter(|p| ships.contains(*p));
        let Some((_, stf, ship, _, _, cloak)) = s.mine_scan.prey.and_then(|p| ships.get(p).ok()) else { continue };
        let point = stf.transform_point(lib.classes[ship.class].homing_point);
        let Some((vel, rise)) = steer(at, point, cloak.is_some_and(|c| c.level() == 1.0), speed) else { continue };
        s.vel = vel;
        tf.translation.y += rise;
        if vel != Vec3::ZERO {
            tf.look_to(vel, Vec3::Y);
        }
    }
}

/// A mine the map placed (a `Bullet_StarMine_*` world object); `id` is its world-object id, which the script's groups name.
#[derive(Component)]
pub struct MapMine {
    pub id: i64,
    pub bullet: String,
    /// The player the script gave it to; empty until then.
    pub owner: String,
    /// The side that owner fights for, once the script has given it one.
    pub side: Option<Side>,
}

impl MapMine {
    pub fn unit(&self, e: Entity, tf: &Transform) -> crate::rules::Unit {
        crate::rules::Unit { name: self.bullet.as_str().into(), owner: self.owner.as_str().into(), ..crate::rules::Unit::new(e, self.id, tf.translation) }
    }
}

/// Turns each new map mine into a resting mine shell (`enlist` counts it in). Until the script names an owner it belongs to no player
/// (`alliance::NEUTRAL`): allied with every ship, so it damages none, and outside every owner's cap.
pub(super) fn arm(mut commands: Commands, assets: Res<AssetServer>, lib: Res<Library>, fxl: Res<FxLib>, mines: Query<(Entity, &MapMine, &Transform), Added<MapMine>>) {
    for (e, mine, tf) in &mines {
        let Some(b) = lib.bullets.get(&mine.bullet) else { continue };
        commands.entity(e).insert((
            Shell {
                vel: Vec3::ZERO,
                age: 0.0,
                lifetime: b.lifetime,
                gravity: 0.0,
                bullet: mine.bullet.clone(),
                torpedo: b.torpedo,
                side: mine.side.unwrap_or(crate::alliance::NEUTRAL),
                shooter: e,
                target: None,
                angular_velocity: 0.0,
                payload: b.payload,
                aim: Some(tf.translation),
                pd: false,
                hp: b.hitpoints,
                harmless: false,
                base: false,
                ricochet: 0.0,
                mine_scan: Default::default(),
            },
            Transient,
        ));
        if let Some((name, vol, max)) = &b.travel_snd {
            commands.entity(e).insert(crate::audio::Travel { name: name.clone(), vol: *vol, max: *max });
        }
        if let Some(glb) = &b.glb {
            commands.entity(e).insert(crate::data::scene(&assets, glb));
        }
        if let Some(n) = &b.bullet_fx {
            fx::spawn(&mut commands, &fxl, n, Some(e), Transform::default(), *tf, false);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `ticks` ticks of drift from the origin with velocity `vel`; the distance covered and the velocity left.
    fn drift_for(mut vel: Vec3, ticks: usize) -> (f32, Vec3) {
        let mut p = Vec3::ZERO;
        for _ in 0..ticks {
            p = drift(p, &mut vel, crate::TICK_SECS);
        }
        (p.length(), vel)
    }

    #[test]
    fn a_target_two_units_above_lifts_the_mine_003_per_think_and_a_004_gap_not_at_all() {
        let (_, rise) = steer(Vec3::ZERO, Vec3::new(30.0, 2.0, 0.0), false, 20.0).unwrap();
        assert_eq!(rise, 0.03);
        let (_, sink) = steer(Vec3::ZERO, Vec3::new(30.0, -2.0, 0.0), false, 20.0).unwrap();
        assert_eq!(sink, -0.03);
        let (_, rise) = steer(Vec3::ZERO, Vec3::new(30.0, 0.04, 0.0), false, 20.0).unwrap();
        assert_eq!(rise, 0.0, "no move below a 0.05 gap");
        let (_, rise) = steer(Vec3::ZERO, Vec3::new(30.0, 0.05, 0.0), false, 20.0).unwrap();
        assert_eq!(rise, 0.03, "a gap of exactly 0.05 moves");
    }

    #[test]
    fn a_fully_cloaked_target_gets_no_turn_no_speed_no_height_and_the_old_speed_still_decays() {
        assert_eq!(steer(Vec3::ZERO, Vec3::new(30.0, 2.0, 0.0), true, 20.0), None);
        // The speed of the last think runs down as with no target.
        let (_, vel) = drift_for(Vec3::X * 20.0, 1);
        assert!((vel.x - 18.0).abs() < 1e-5);
    }

    #[test]
    fn one_think_toward_a_target_100_away_moves_538_in_16_ticks_and_650_in_40() {
        let (vel, rise) = steer(Vec3::ZERO, Vec3::new(100.0, 0.0, 0.0), false, 20.0).unwrap();
        assert_eq!((vel, rise), (Vec3::X * 20.0, 0.0), "a think sets the speed to 20 along the line, it does not add");
        let (moved, _) = drift_for(vel, 16);
        assert!((moved - 5.38).abs() < 0.005, "{moved}");
        let (moved, _) = drift_for(vel, 40);
        assert!((moved - 6.50).abs() < 0.005, "{moved}");
        let (moved, left) = drift_for(vel, 400);
        assert!(moved < 6.6 && left == Vec3::ZERO, "it comes to rest short of 6.6: {moved}");
    }

    #[test]
    fn a_mine_with_no_speed_does_not_move() {
        assert_eq!(drift_for(Vec3::ZERO, 50), (0.0, Vec3::ZERO));
    }

    #[test]
    fn a_target_50_0_away_at_the_5_s_mark_is_kept_and_50_5_is_cleared() {
        let e = Entity::from_raw_u32(7).unwrap();
        assert_eq!(pick(Vec3::ZERO, 50.0, [(e, Vec3::new(50.0, 0.0, 0.0))]), Some(e));
        assert_eq!(pick(Vec3::ZERO, 50.0, [(e, Vec3::new(50.5, 0.0, 0.0))]), None);
        // Plain 3-D centre distance: height counts.
        assert_eq!(pick(Vec3::ZERO, 50.0, [(e, Vec3::new(49.9, 5.0, 0.0))]), None);
    }

    #[test]
    fn the_pick_is_the_nearest_in_sight() {
        let (a, b) = (Entity::from_raw_u32(1).unwrap(), Entity::from_raw_u32(2).unwrap());
        assert_eq!(pick(Vec3::ZERO, 50.0, [(a, Vec3::new(40.0, 0.0, 0.0)), (b, Vec3::new(0.0, 0.0, -20.0))]), Some(b));
    }

    fn mine(side: Side) -> Shell {
        Shell {
            vel: Vec3::ZERO,
            age: 0.0,
            lifetime: 1e6,
            gravity: 0.0,
            bullet: "Bullet_StarMine_Med".into(),
            torpedo: false,
            side,
            shooter: Entity::PLACEHOLDER,
            target: None,
            angular_velocity: 0.0,
            payload: Payload::Mine { sight: 50.0, speed: 20.0 },
            aim: None,
            pd: false,
            hp: 20.0,
            harmless: false,
            base: false,
            ricochet: -1000.0,
            mine_scan: Default::default(),
        }
    }

    fn cap_app() -> App {
        let mut app = App::new();
        app.add_systems(Update, (crate::tick_start, enlist).chain());
        app
    }

    #[test]
    fn an_owner_creating_its_101st_mine_loses_its_first() {
        let mut app = cap_app();
        let first = app.world_mut().spawn((mine(Side::Player), crate::scenario::SpawnIndex(0))).id();
        for i in 1..MINE_CAP as u32 {
            app.world_mut().spawn((mine(Side::Player), crate::scenario::SpawnIndex(i)));
        }
        // Another owner's mines do not count against this one's.
        app.world_mut().spawn((mine(Side::Enemy), crate::scenario::SpawnIndex(500)));
        app.update();
        assert!(app.world().get::<crate::Removed>(first).is_none(), "100 mines are allowed");
        app.world_mut().spawn((mine(Side::Player), crate::scenario::SpawnIndex(1000)));
        app.update();
        assert!(app.world().get::<crate::Removed>(first).is_some(), "the 101st removes the first");
        app.update();
        assert!(app.world().get_entity(first).is_err());
        let left = app.world_mut().query::<&Shell>().iter(app.world()).filter(|s| s.side == Side::Player).count();
        assert_eq!(left, MINE_CAP);
    }

    #[test]
    fn each_new_mine_removes_one_old_one_and_unowned_mines_count_for_no_one() {
        let mut app = cap_app();
        // 120 placed mines of no player yet: none goes.
        for i in 0..120 {
            app.world_mut().spawn((mine(crate::alliance::NEUTRAL), crate::scenario::SpawnIndex(i)));
        }
        app.update();
        assert_eq!(app.world_mut().query::<&crate::Removed>().iter(app.world()).count(), 0);
        // An owner a script handed 120 of them loses one per mine it creates, the oldest first.
        let olds: Vec<Entity> = app.world_mut().query::<(Entity, &crate::scenario::SpawnIndex)>().iter(app.world()).filter(|(_, i)| i.0 < 2).map(|(e, _)| e).collect();
        for mut s in app.world_mut().query::<&mut Shell>().iter_mut(app.world_mut()) {
            s.side = Side::Player;
        }
        app.world_mut().spawn((mine(Side::Player), crate::scenario::SpawnIndex(1000)));
        app.update();
        let removed: Vec<Entity> = app.world_mut().query_filtered::<Entity, With<crate::Removed>>().iter(app.world()).collect();
        assert_eq!(removed.len(), 1);
        assert!(olds.contains(&removed[0]) && app.world().get::<crate::scenario::SpawnIndex>(removed[0]).unwrap().0 == 0);
    }

    #[test]
    fn mine_thinks_are_staggered_by_the_class_count_and_come_every_16_ticks() {
        let mut app = cap_app();
        let a = app.world_mut().spawn((mine(Side::Player), crate::scenario::SpawnIndex(0))).id();
        let b = app.world_mut().spawn((mine(Side::Player), crate::scenario::SpawnIndex(1))).id();
        app.update();
        let thinks = |e| {
            let mut clock = app.world().get::<Shell>(e).unwrap().mine_scan.clock.unwrap();
            (1..=40).filter(|k| clock.due(*k as f32 * crate::TICK_SECS).is_some()).collect::<Vec<_>>()
        };
        assert_eq!(thinks(a), [16, 32]);
        assert_eq!(thinks(b), [17, 33], "the second mine of the class starts 0.05 s later");
    }
}
