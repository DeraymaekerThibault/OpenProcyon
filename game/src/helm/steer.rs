//! The one helm system (#288): every tick, after the captains (`ship::ai`) and the scripted layer (`rules::systems::mission_ai`) have
//! chosen targets and orders, it runs each ship's routine and writes its course, heading goal, engine order and throttle.

use super::{Choice, Foe, Helmsman, Order};
use crate::EngineOrder;
use crate::combat::{GunStates, Health, Library};
use crate::ship::{FleetPilot, FollowHelm, HoldPosition, Ship, SlotPlan, TargetSlot, ThinkClock, attack};
use bevy::ecs::query::QueryData;
use bevy::math::ops;
use bevy::prelude::*;
use std::collections::{HashMap, HashSet};

/// What the helm's routines keep between ticks, by ship; cleared at every battle start.
#[derive(Default)]
pub struct Memory {
    /// Where an exploring captain is headed (`ship::Explore`).
    explore: crate::ship::Explore,
    /// The attack routine's break-off leg, by ship.
    breakoffs: HashMap<Entity, attack::Breakoff>,
    /// The end of the course a captain last set itself: a course that ends elsewhere is a script's or the player's path.
    courses: HashMap<Entity, Vec3>,
    /// Persistent ships that keep to their path while they fire at a target, until it is gone.
    latched: HashSet<Entity>,
    /// The think clocks of the human captains' border-zone check (`leash`).
    leash: HashMap<Entity, ThinkClock>,
}

/// A ship as the helm reads and steers it.
#[derive(QueryData)]
#[query_data(mutable)]
pub struct Helmed {
    entity: Entity,
    transform: &'static Transform,
    ship: &'static mut Ship,
    health: &'static Health,
    order: &'static mut Order,
    helmsman: &'static mut Helmsman,
    /// None for a lifeboat that left its ship (`lifeboats.rs`).
    mission: Option<&'static crate::campaign::MissionShip>,
    pilot: Option<&'static mut FleetPilot>,
    /// A human's command ship.
    commander: Has<crate::commands::Commander>,
    abandoned: Has<crate::lifeboats::Abandoned>,
    boat: Has<crate::lifeboats::Lifeboat>,
    guns: Option<&'static GunStates>,
}

/// Where a ship is and how it moves, read before any ship is steered: what followers keep station on.
#[derive(Clone, Copy)]
struct Kin {
    tf: Transform,
    heading: f32,
    speed: f32,
    class: usize,
}

/// The helm: each ship's routine, in spawn order (an exploring captain draws from the battle's seeded generator). In this order, as
/// the routines stood before they shared one system (#288), each one only where the order and the guards still in place leave it the
/// ship (a dock, tow, grapple or board order's routine, or a boarding fight, has it; the hold; the command ship; formation):
/// - the computer captain's chooser at its think (`Choice`): attack, explore, keep a path, or stop;
/// - the scripted layer's (a script runs on the map): an abandoned hull's halt, a tow's hold, a script's throttle and loop, a follow
///   order's station, a path end;
/// - the border zone (`leash`);
/// - the hold and the fleet's formation and move orders.
///
/// The last two ran after the dock and tow routines (`Step::Routines`) before; they now run before them, so a dock or tow that ends
/// there is seen one tick later, and a held ship a dock routine steers is no longer halted after it (a dock order ends a hold in the
/// original, #288).
#[allow(clippy::type_complexity, clippy::too_many_arguments)]
pub fn steer(
    (time, lib, cfg, fleets, script, tows): (
        Option<Res<Time>>,
        Res<Library>,
        Option<Res<crate::Config>>,
        Option<Res<crate::ship::Fleets>>,
        Option<Res<crate::rules::BattleScript>>,
        Option<Res<crate::docking::Tows>>,
    ),
    mut ships: Query<Helmed>,
    (fights, held, slots, spawn_order, scans, cloaks): (
        Query<&crate::boarding::Boarding>,
        Query<(), With<HoldPosition>>,
        Query<&TargetSlot>,
        Query<&crate::scenario::SpawnIndex>,
        Query<&crate::environment::ScanFactor>,
        Query<&crate::cloak::Cloak>,
    ),
    holes: Query<(&Transform, &crate::blackhole::Pull), Without<Ship>>,
    storms: (Option<Res<crate::nebula::Storms>>, Option<Res<crate::nebula::StormShift>>),
    (mut rng, mut start, mut mem): (Option<ResMut<crate::combat::SimRng>>, crate::scenario::BattleStart, Local<Memory>),
) {
    if start.is_new() {
        *mem = default();
    }
    let (now, dt) = time.as_deref().map_or((0.0, 0.0), |t| (t.elapsed_secs(), t.delta_secs()));
    let holes = crate::ship::hole_list(&holes, storms.0.as_deref(), storms.1.as_deref());
    let tows = tows.as_deref().map_or(&[][..], |t| &t.0[..]);
    let kin: HashMap<Entity, Kin> = ships.iter().map(|s| (s.entity, Kin { tf: *s.transform, heading: s.ship.heading, speed: s.ship.speed, class: s.ship.class })).collect();
    mem.breakoffs.retain(|e, _| kin.contains_key(e));
    mem.leash.retain(|e, _| kin.contains_key(e));
    // Each fleet member's leader, for fleets whose leader is in play.
    let leaders: HashMap<Entity, Entity> = fleets
        .iter()
        .flat_map(|f| f.groups.values())
        .filter_map(|f| f.members.first().filter(|l| kin.contains_key(l)).map(|l| (f, *l)))
        .flat_map(|(f, l)| f.members.iter().map(move |m| (*m, l)))
        .collect();
    // Ships that keep station on the same group at the same station line up one behind the other, in spawn order.
    let key = |e: Entity| crate::scenario::SpawnIndex::of(&spawn_order, e);
    let mut line: Vec<(crate::scenario::SpawnIndex, Entity, String, crate::rules::Station, u32)> = ships
        .iter()
        .filter(|s| !s.health.destroyed)
        .filter_map(|s| s.order.follow().map(|f| (key(s.entity), s.entity, f.group.clone(), f.station, f.distance.to_bits())))
        .collect();
    line.sort_by_key(|l| (l.0, l.1));
    let place_in_line = |e: Entity| {
        let Some(me) = line.iter().find(|l| l.1 == e) else { return 0 };
        line.iter().take_while(|l| l.1 != e).filter(|l| (&l.2, l.3, l.4) == (&me.2, me.3, me.4)).count()
    };
    let map = cfg.as_deref().and_then(|c| c.map.clone());
    for mut s in crate::scenario::in_spawn_order(&spawn_order, ships.iter_mut(), |s| s.entity) {
        let e = s.entity;
        let here = s.transform.translation;
        let target = slots.get(e).ok().and_then(TargetSlot::target);
        if let Some(choice) = s.helmsman.choice.take() {
            let scan = lib.classes[s.ship.class].sight * scans.get(e).map_or(1.0, |f| f.0);
            let submerged = cloaks.get(e).is_ok_and(|c| c.state == crate::cloak::State::Full);
            // Whether it set a course (a world without the battle's generator, such as a unit test's, explores nowhere).
            let mut explore = |ship: &mut Ship, mem: &mut Memory| {
                let Some(rng) = rng.as_deref_mut() else { return false };
                let goal = mem.explore.goal(&map, e, here, scan, &mut rng.explore);
                ship.set_course(here, [goal]);
                (ship.goal, ship.order) = (None, EngineOrder::Emergency);
                true
            };
            let ctx = Chooser { e, here, key: key(e), now, lib: &lib, holes: &holes, submerged };
            chooser(&ctx, choice, &mut s, &mut mem, &mut explore);
        }
        // A dock, tow, grapple or board order's routine steers the ship, or a boarding fight holds it.
        let routine = crate::ship::routine_target(&s.order, fights.get(e).ok()).is_some();
        if script.is_some() && !s.boat && s.mission.is_some() {
            scripted(&mut s, &lib, tows, &kin, target, routine || held.contains(e), place_in_line(e));
        }
        leash(&mut s, &mut mem.leash, now, key(e).0 as usize);
        if held.contains(e) {
            super::halt(&mut s.ship);
        }
        if let Some(&leader) = leaders.get(&e) {
            formation(&mut s, &lib, &kin, leader, routine, held.contains(e), dt);
        }
    }
}

/// What the chooser's routine reads besides the ship.
struct Chooser<'a> {
    e: Entity,
    here: Vec3,
    key: crate::scenario::SpawnIndex,
    now: f32,
    lib: &'a Library,
    holes: &'a [(Vec3, f32)],
    submerged: bool,
}

/// The computer captain's routine at its think (docs/re/movement.md "Computer captains"): with a target it attacks it (`ship::attack`:
/// the routine and its range, the course and the throttle), turning away from a black hole first; with none an Aggressive ship
/// explores and the others keep a course they were given or stop dead. It steers only for an empty order or an attack order: a ship on
/// a script's path keeps to it and fires at its target without turning to it (#288); for it the chooser only keeps the Persistent
/// latch. A Persistent ship that has done so with a target
/// held keeps doing so until the target is gone, and holds its position when the path ends (PROVISIONAL). A finished chase waits for
/// orders at its last point (`Helmsman::stop_at_end`).
fn chooser(c: &Chooser, choice: Choice, s: &mut HelmedItem, mem: &mut Memory, explore: &mut dyn FnMut(&mut Ship, &mut Memory) -> bool) {
    let (e, ship) = (c.e, &mut *s.ship);
    if choice.steers {
        ship.throttle = None;
    }
    // A course the captain did not set itself and the ship is still under way on: a script's path or one the player drew. An ended
    // path (no waypoints left) or leftover points of a stopped ship are none.
    let path = ship.order != EngineOrder::Stop && ship.waypoints.last().is_some_and(|p| mem.courses.get(&e) != Some(p));
    if !choice.target {
        mem.latched.remove(&e);
    } else if choice.persistent && (path || mem.latched.contains(&e)) {
        mem.latched.insert(e);
        if !path {
            (ship.goal, ship.order) = (None, EngineOrder::Stop);
        }
        return;
    }
    if !choice.steers {
        return;
    }
    let Some(Foe { pos: foe_pos, radius: foe_radius, base: foe_base, aim: foe_aim }) = choice.foe else {
        // With no target an Aggressive ship explores (a ship on a script's or the player's path keeps to it, on every map:
        // PROVISIONAL); the others keep a path or stop dead.
        if choice.explores && !path {
            if explore(ship, mem)
                && let Some(p) = ship.waypoints.first()
            {
                mem.courses.insert(e, *p);
            }
        } else if !path {
            (ship.goal, ship.order) = (None, EngineOrder::Stop);
            ship.waypoints.clear();
        }
        return;
    };
    let kept = std::mem::take(&mut ship.waypoints); // contact: drop any exploring course (the quadrant is kept for later)
    if let Some(away) = crate::ship::flee(c.holes, c.here) {
        (ship.goal, ship.order) = (Some(away), EngineOrder::Emergency);
        return;
    }
    let class = &c.lib.classes[ship.class];
    // A script's ram order ('OP Ram') rams its ordered target.
    let plan = attack::plan(c.lib, class, s.health, s.guns).map(|(r, range)| (if choice.ram { attack::Routine::Ram } else { r }, range));
    let Some((routine, range)) = plan else {
        (ship.goal, ship.order) = (None, EngineOrder::Stop);
        return;
    };
    if routine == attack::Routine::Ram && foe_base {
        // The original: no gun left and a base to attack, so explore instead. PROVISIONAL, as before #288: this course is not recorded
        // as the captain's own, so the next think takes it for a path.
        explore(ship, mem);
        return;
    }
    let r = if foe_base { range[1] } else { range[0] };
    let gap = attack::range_gap(routine, c.here, class.radius, foe_pos, foe_radius, foe_aim);
    let at = if routine == attack::Routine::Ram { foe_pos } else { foe_aim };
    let ranges = if routine == attack::Routine::Frontal { attack::frontal_ranges(r, c.submerged) } else { (r, r) };
    let breakoff = mem.breakoffs.entry(e).or_default();
    let Some(course) = attack::course_to(routine, c.here, ship.heading, at, gap, ranges, c.now, breakoff) else {
        ship.waypoints = kept; // no new course: the one it held stands (clamped when it was given), with its speed order
        return;
    };
    ship.throttle = if routine == attack::Routine::Standoff && breakoff.is_none() {
        attack::standoff_throttle(gap, r)
    } else {
        attack::throttle(routine, c.key, c.here, ship.heading, course[0])
    };
    ship.set_course(c.here, course);
    mem.courses.insert(e, *ship.waypoints.last().unwrap_or(&c.here));
    (ship.goal, ship.order) = (None, EngineOrder::Emergency);
    s.helmsman.stop_at_end = true;
}

/// The scripted layer's routines, on a map with a script (every tick): an abandoned hull is held still; a towed ship keeps the course
/// it was on for later and is moved by the tow alone; a ship with no target sails at the rules' throttle; a looping path restarts once
/// it runs out; a follow order keeps its station; and a path to its end halts at its last point. `busy`: a dock, tow, grapple or board
/// order's routine, a boarding fight or the hold has the ship. `place`: the ship's place in the line of ships that keep the same station.
fn scripted(s: &mut HelmedItem, lib: &Library, tows: &[(Entity, Entity)], kin: &HashMap<Entity, Kin>, target: Option<Entity>, busy: bool, place: usize) {
    let (e, here, h) = (s.entity, s.transform.translation, s.health);
    let Some(ms) = s.mission else { return };
    let (ship, order, helmsman) = (&mut *s.ship, &mut *s.order, &mut *s.helmsman);
    // Not retail: an abandoned hull (`OP Abandon Ship`) takes no orders from its captain and cannot be given speed by a later rule.
    if s.abandoned {
        super::halt(ship);
        ship.throttle = None;
        return;
    }
    if tows.iter().any(|link| link.1 == e) {
        // PROVISIONAL: the original's towee after release is not traced; it resumes its course (mission 10's convoy leader).
        if helmsman.towed_course.is_none() && ship.order == EngineOrder::Full && !ship.waypoints.is_empty() {
            helmsman.towed_course = Some(std::mem::take(&mut ship.waypoints));
        }
        ship.waypoints.clear();
        ship.order = EngineOrder::Stop;
        ship.goal = None;
        return; // Movement/turning come from the shared tow constraint, not a rigid teleport.
    }
    if helmsman.towed_course.is_some() && !h.destroyed {
        // The course it was given before the tow (clamped then) is taken up again as it was.
        ship.waypoints = helmsman.towed_course.take().unwrap_or_default();
        ship.order = EngineOrder::Full;
    }
    if s.commander || h.destroyed || busy {
        return;
    }
    // A fleet order steers it (a held formation slot or a move): the formation routine moves it (docs/re/fleet-controls.md "attack
    // in formation", #288).
    let in_formation = FleetPilot::is_steering(s.pilot.as_deref(), order);
    // A path order is the ship's routine whatever its target (the captain's chooser fills only an empty order, #288).
    let path = matches!(order, Order::Path { .. });
    // The captain's attack throttle stands between its thinks; without a target, or on a path, the ship sails at the rules' throttle, if
    // any.
    if !in_formation && (target.is_none() || path) && ship.throttle != ms.throttle {
        ship.throttle = ms.throttle;
    }
    // loops: restart an exhausted path (its points were clamped when the path was given)
    if !in_formation
        && ship.waypoints.is_empty()
        && let Some(p) = order.looping().cloned()
    {
        ship.waypoints = p;
        ship.order = EngineOrder::Full;
    }
    if in_formation {
        return;
    }
    // Not retail: a standing `OP Follow Group` order. The ship keeps its station beside, ahead of or astern of its leader
    // (`rules::systems::mission_ai` picks it) as a fleet's follower holds its formation slot (`ship::follow_speed`); it still fires at
    // its target. The human's own ship never follows. PROVISIONAL: the station is the leader's position plus an offset in its frame,
    // with no allowance for the leader's turn rate; ships that share a station stand a hull and 10 units further out each.
    if !ms.human
        && let Some(follow) = order.follow()
    {
        if let Some(leader) = follow.leader.and_then(|l| kin.get(&l)) {
            let class = &lib.classes[ship.class];
            let out = follow.distance + place as f32 * (2.0 * class.radius + 10.0);
            let slot = (leader.tf.translation + Quat::from_rotation_y(leader.heading) * follow.station.offset(out)).with_y(here.y);
            let top = crate::ship::max_speed(ship, class, h);
            let to = slot - here;
            let error = crate::ship::follow_error(to, ship.heading);
            let aim = crate::ship::steer_round(here, slot, leader.tf.translation, class.radius + lib.classes[leader.class].radius);
            let wanted = crate::ship::follow_speed(true, to.length(), leader.speed, top, error);
            let helm = FollowHelm { top, max_share: 1.0, emergency_over_top: false };
            crate::ship::follow_station(ship, aim, to.length(), Some(leader.heading), wanted, helm);
            helmsman.stop_at_end = false;
        } else {
            // Nothing to follow (the group is gone): stand still until a ship of it shows up.
            super::halt(ship);
            ship.throttle = None;
        }
        return;
    }
    if ms.human {
        return; // a human-captained ship (Captain_Human) moves on the human fleet's orders (the formation routine)
    }
    // A ship its captain sends after a target is not at a path end; one on a path order is.
    if helmsman.stop_at_end && order.looping().is_none() && (target.is_none() || path) {
        // Retail path end (docs/re/movement.md): throttle holds the speed fraction while turned off the point, else full; the last point
        // of the path counts as reached inside 2 x the ship's radius, then the throttle is 0.
        // PROVISIONAL: `class.radius` stands in for the original's radius field. A finished chase (remake AI) likewise waits for orders.
        let class = &lib.classes[ship.class];
        if let Some(&wp) = ship.waypoints.first() {
            let last = ship.waypoints.len() == 1;
            let to_last = ship.waypoints.last().map_or(0.0, |p| p.distance(here));
            if !(last && to_last < 2.0 * class.radius) {
                let top = crate::ship::max_speed(ship, class, h);
                let fraction = crate::ship::speed_fraction(ship.speed, top);
                let error = crate::ship::angdiff(crate::geom::heading_of(wp - here), ship.heading);
                ship.throttle = Some(crate::ship::path_end::throttle(fraction, error, to_last, class.radius, false));
                return;
            }
        }
        ship.throttle = None;
        ship.waypoints.clear();
        helmsman.stop_at_end = false;
        ship.order = EngineOrder::Stop;
        ship.goal = None;
        // The path routine is over, and its order with it: the captain's chooser has the ship again at its next think (#288; PROVISIONAL:
        // the original's path end is read as the end of the follow-path routine).
        order.end_if(|o| matches!(o, Order::Path { .. }));
    }
}

/// The border zone (#288 "the leash"), every tick: each ship remembers its last inside point, and at every think of a human captain's
/// ship (the command ship, or one the rules gave `Captain_Human`) that is outside its zone the throttle is set to 0. It is not
/// steered: it coasts, and a throttle the player gives it lasts until the next think. (Its waypoints were clamped when they were given:
/// `Ship::set_course`.)
fn leash(s: &mut HelmedItem, clocks: &mut HashMap<Entity, ThinkClock>, now: f32, number: usize) {
    if s.health.destroyed {
        return;
    }
    let (pos, ship) = (s.transform.translation, &mut *s.ship);
    ship.zone.note(pos);
    if !(s.commander || s.mission.is_some_and(|m| m.human)) {
        return;
    }
    let due = clocks.entry(s.entity).or_insert_with(|| ThinkClock::new(now, number)).due(now).is_some();
    if due && !ship.zone.contains(pos) && ship.throttle != Some(0.0) {
        ship.throttle = Some(0.0);
    }
}

/// A fleet member's routine (docs/re/fleet-controls.md): a held formation slot, re-planned every `ship::REPLAN` s, or a captain's
/// move order. A ship a dock, tow, grapple or board order's routine or a boarding fight has (`busy`) leaves its slot and its move order.
fn formation(s: &mut HelmedItem, lib: &Library, kin: &HashMap<Entity, Kin>, leader: Entity, busy: bool, held: bool, dt: f32) {
    let e = s.entity;
    if busy {
        s.ship.throttle = None;
        if let Some(p) = s.pilot.as_deref_mut() {
            p.hold = false;
        }
        s.order.end_move();
        return;
    }
    if e == leader || held {
        return;
    }
    let (Some(pilot), Some(l)) = (s.pilot.as_deref_mut(), kin.get(&leader)) else { return };
    let (here, ship) = (s.transform.translation, &mut *s.ship);
    // Retail: a follower's speeds are shares of its own top speed at full throttle, which is its Emergency speed, so it
    // closes on its slot at Emergency and keeps up with a leader at Emergency (docs/re/fleet-controls.md "Follower speed").
    let full = crate::ship::max_speed(ship, &lib.classes[ship.class], s.health);
    let max = full * EngineOrder::Emergency.fraction();
    let leader_velocity = Vec3::new(-ops::sin(l.heading), 0.0, -ops::cos(l.heading)) * l.speed;
    pilot.replan_in -= dt;
    if !pilot.hold {
        pilot.plan = None;
    } else if let Some(plan) = pilot.plan.as_mut() {
        plan.age += dt;
    }
    if pilot.replan_in <= 0.0 {
        pilot.replan_in = crate::ship::REPLAN;
        if pilot.hold {
            pilot.plan = Some(SlotPlan { point: l.tf.translation + l.tf.rotation * pilot.slot, velocity: leader_velocity, age: 0.0 });
        }
    }
    let goal = if pilot.hold { pilot.plan.map(|p| p.goal()) } else { s.order.destination() };
    let Some(goal) = goal else { return };
    // PROVISIONAL: captain movement keeps altitude; the shared integrator has no vertical thrust.
    let goal = goal.with_y(here.y);
    let distance = here.distance(goal);
    let clearance = lib.classes[ship.class].radius + lib.classes[l.class].radius;
    let aim = crate::ship::steer_round(here, goal, l.tf.translation, clearance);
    let heading_error = crate::ship::follow_error(goal - here, ship.heading);
    let wanted = crate::ship::follow_speed(pilot.hold, distance, l.speed, max, heading_error);
    let heading = if pilot.hold { Some(crate::geom::heading_of(l.tf.rotation * Vec3::NEG_Z)) } else { None };
    let helm = FollowHelm { top: full, max_share: EngineOrder::Emergency.fraction(), emergency_over_top: true };
    crate::ship::follow_station(ship, aim, distance, heading, wanted, helm);
}
