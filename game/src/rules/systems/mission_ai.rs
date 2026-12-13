//! Mission AI, the rules' scripted layer over the computer captain (`ship::ai`): sides, hold fire, attack orders, tows, follow
//! orders and path following. Border zones are the waypoint follower's (`border.rs`).

use super::*;
use crate::EngineOrder;

/// Owners -> sides, hold fire, the script's attack orders and scripted movement for every unit but the player's; towing. Runs after
/// the captain (`ship::ai`), which picks targets and attacks.
pub(super) fn mission_ai(
    mission: Option<Res<BattleScript>>,
    lib: Res<Library>,
    rocks: Query<(Entity, &Transform, &Asteroid), Without<Ship>>,
    mut ships: Query<(
        Entity,
        &mut Ship,
        &mut Transform,
        &Health,
        (&mut MissionShip, &mut crate::helm::Order),
        Has<crate::commands::Commander>,
        Option<&crate::ship::FleetPilot>,
        Has<crate::lifeboats::Abandoned>,
    )>,
    busy: Query<(), crate::ship::CaptainBusy>,
    boats: Query<(), With<crate::lifeboats::Lifeboat>>,
    held: Query<(), With<crate::ship::HoldPosition>>,
    (spawn_order, table, captains): (Query<&crate::scenario::SpawnIndex>, crate::alliance::Hostility, Query<&crate::ship::TargetSlot>),
    tows: Option<Res<crate::docking::Tows>>,
) {
    let key = |e: Entity| crate::scenario::SpawnIndex::of(&spawn_order, e);
    let Some(mission) = mission else { return };
    let sc = &mission.script;
    let tows = tows.as_deref().map_or(&[][..], |t| &t.0[..]);
    // Targets for orders and hostility: ships, then rocks (rocks only answer attack orders, never hostility); tagged with TWT groups.
    let unit = |e, id, name: &str, owner: &str, pos, alive| Unit { name: name.into(), owner: owner.into(), alive, visible: alive, ..Unit::new(e, id, pos) };
    // Lifeboats (mission 4's pre-placed ones) are left out: the relation test makes them friendly to everyone, so an attack order that
    // named one would only be dropped by the captain (`ship::ai`), and they lead no follower.
    let mut snap: Vec<Unit> = ships
        .iter()
        .filter(|s| !boats.contains(s.0))
        .map(|(e, s, tf, h, (m, _), ..)| unit(e, m.id, &m.name, &table.owner(s.side), tf.translation, !h.destroyed && m.visible))
        .collect();
    let n_ships = snap.len();
    snap.extend(rocks.iter().map(|(e, tf, a)| unit(e, a.id, &a.kind, &a.group, tf.translation, a.hp > 0.0)));
    sc.tag(&mut snap);
    // Where each ship is, which way it points and how fast it goes: what `OP Follow Group` keeps station on.
    let kin: std::collections::HashMap<Entity, (Vec3, f32, f32, usize)> = ships.iter().map(|s| (s.0, (s.2.translation, s.1.heading, s.1.speed, s.1.class))).collect();
    // Followers given the same station on the same group line up one behind the other instead of fighting for one slot: each ship's
    // place in that line, in spawn order.
    let mut line: Vec<(crate::scenario::SpawnIndex, Entity, String, Station, u32)> =
        ships.iter().filter(|s| !s.3.destroyed).filter_map(|s| s.4.1.follow().map(|f| (key(s.0), s.0, f.group.clone(), f.station, f.distance.to_bits()))).collect();
    line.sort_by_key(|l| (l.0, l.1));
    let place_in_line = |e: Entity| {
        let Some(me) = line.iter().find(|l| l.1 == e) else { return 0 };
        line.iter().take_while(|l| l.1 != e).filter(|l| (&l.2, l.3, l.4) == (&me.2, me.3, me.4)).count()
    };
    for (e, mut ship, tf, h, (mut ms, mut order), primary, pilot, abandoned) in &mut ships {
        if boats.contains(e) {
            continue; // drifts or sits where it was placed; no captain AI
        }
        let hold = ms.stance == Stance::Dummy || sc.holds_fire(&table.owner(ship.side)) || abandoned;
        if ms.hold_fire != hold {
            ms.hold_fire = hold;
        }
        // Not retail: an abandoned hull (`OP Abandon Ship`) takes no orders from its captain and cannot be given speed by a later rule.
        if abandoned {
            if ship.cap != 0.0 {
                ship.cap = 0.0;
            }
            ship.halt();
            ship.throttle = None;
            ms.ordered = None;
            continue;
        }
        if tows.iter().any(|link| link.1 == e) {
            // PROVISIONAL: the original's towee after release is not traced; it resumes its course (mission 10's convoy leader).
            if ms.towed_course.is_none() && ship.order == EngineOrder::Full && !ship.waypoints.is_empty() {
                ms.towed_course = Some(std::mem::take(&mut ship.waypoints));
            }
            ship.waypoints.clear();
            ship.order = EngineOrder::Stop;
            ship.goal = None;
            continue; // Movement/turning come from the shared tow constraint, not a rigid teleport.
        }
        if ms.towed_course.is_some() && !h.destroyed {
            // The course it was given before the tow (clamped then) is taken up again as it was.
            ship.waypoints = ms.towed_course.take().unwrap_or_default();
            ship.order = EngineOrder::Full;
        }
        if primary || h.destroyed || busy.contains(e) || held.contains(e) {
            continue;
        }
        // A fleet order steers it (a held formation slot or a move): the formation routine moves it, and a script's attack order still
        // names its target, which it attacks from its slot (docs/re/fleet-controls.md "attack in formation", #288).
        let in_formation = crate::ship::FleetPilot::is_steering(pilot, &order);
        // The captain's attack throttle stands between its thinks; without a target the ship sails at the rules' throttle, if any.
        if !in_formation && captains.get(e).ok().and_then(crate::ship::TargetSlot::target).is_none() && ship.throttle != ms.throttle {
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
        let partner = |x: Entity| tows.iter().any(|t| (t.0 == e && t.1 == x) || (t.1 == e && t.0 == x));
        let near = |pool: &[Unit], pred: &dyn Fn(&Unit) -> bool| {
            pool.iter().filter(|s| s.e != e && s.alive && pred(s) && !partner(s.e)).nearest_to(tf.translation, |a| a.pos).map(|s| s.e)
        };
        // 'GroupA to attack GroupB': the order names the nearest ship of the target, else the nearest of its rocks ('attack Asteroid
        // Belt'); the captain (ship::ai) attacks it.
        let attack = |s: &Unit| order.groups().iter().any(|g| matches(s, g));
        let ordered = near(&snap[..n_ships], &attack).or_else(|| near(&snap[n_ships..], &attack));
        if ms.ordered != ordered {
            ms.ordered = ordered;
        }
        if in_formation {
            continue;
        }
        // Not retail: a standing `OP Follow Group` order. The ship keeps its station beside, ahead of or astern of a ship of the group
        // (the one it first chose, until that one is gone) as a fleet's follower holds its formation slot (`ship::follow_speed`); it still
        // fires at its target. The human's own ship never follows. PROVISIONAL: the station is the leader's position plus an offset in its
        // frame, with no allowance for the leader's turn rate; ships that share a station stand a hull and 10 units further out each.
        if !ms.human
            && let Some(mut follow) = order.follow().cloned()
        {
            let leader = follow.leader.filter(|l| snap[..n_ships].iter().any(|u| u.e == *l && u.alive)).or_else(|| near(&snap[..n_ships], &|s| matches(s, &follow.group)));
            if follow.leader != leader {
                follow.leader = leader;
                order.push(crate::helm::Order::Follow(follow.clone()));
            }
            if let Some(&(lpos, lheading, lspeed, lclass)) = leader.and_then(|l| kin.get(&l)) {
                let class = &lib.classes[ship.class];
                let here = tf.translation;
                let out = follow.distance + place_in_line(e) as f32 * (2.0 * class.radius + 10.0);
                let slot = (lpos + Quat::from_rotation_y(lheading) * follow.station.offset(out)).with_y(here.y);
                let top = crate::ship::max_speed(&ship, class, h);
                let to = slot - here;
                let error = crate::ship::follow_error(to, ship.heading);
                let aim = crate::ship::steer_round(here, slot, lpos, class.radius + lib.classes[lclass].radius);
                let wanted = crate::ship::follow_speed(true, to.length(), lspeed, top, error);
                let helm = crate::ship::FollowHelm { top, max_share: 1.0, emergency_over_top: false };
                crate::ship::follow_station(&mut ship, aim, to.length(), Some(lheading), wanted, helm);
                ms.stop_at_end = false;
            } else {
                // Nothing to follow (the group is gone): stand still until a ship of it shows up.
                ship.halt();
                ship.throttle = None;
            }
            continue;
        }
        if ms.human {
            continue; // a human-captained ship (Captain_Human) moves on the human fleet's orders (ship.rs fleet_follow)
        }
        // A ship its captain sends after a target is not at a path end.
        if ms.stop_at_end && order.looping().is_none() && captains.get(e).ok().and_then(crate::ship::TargetSlot::target).is_none() {
            // Retail path end (docs/re/movement.md): throttle holds the speed fraction while turned off the point, else full; the last point
            // of the path counts as reached inside 2 x the ship's radius, then the throttle is 0.
            // PROVISIONAL: `class.radius` stands in for the original's radius field. A finished chase (remake AI) likewise waits for orders.
            let class = &lib.classes[ship.class];
            if let Some(&wp) = ship.waypoints.first() {
                let last = ship.waypoints.len() == 1;
                let to_last = ship.waypoints.last().map_or(0.0, |p| p.distance(tf.translation));
                if !(last && to_last < 2.0 * class.radius) {
                    let top = crate::ship::max_speed(&ship, class, h);
                    let fraction = crate::ship::speed_fraction(ship.speed, top);
                    let d = wp - tf.translation;
                    let error = crate::ship::angdiff(crate::geom::heading_of(d), ship.heading);
                    ship.throttle = Some(crate::ship::path_end::throttle(fraction, error, to_last, class.radius, false));
                    continue;
                }
            }
            ship.throttle = None;
            ship.waypoints.clear();
            ms.stop_at_end = false;
            ship.order = EngineOrder::Stop;
            ship.goal = None;
        }
    }
}

/// `Group to follow path` by mover (#951): when the group's first member is a ship of a fleet whose other members keep formation on
/// their leader, the fleet's leader alone takes the path and the fleet follows it in formation; otherwise each member takes it in its own
/// mover: a ship or a dragon on the waypoint follower (its border zone clamps every point; a loop restarts with the clamped points; only
/// `loop` loops), the group's whales together on their path controller with the follow mode as it is (`swim::flock`: offsets from and
/// closest start to their centroid). Ships and dragons each choose their closest start themselves. Rocks take it on their path controller (`apply`, through
/// `AsteroidSetup`). `fleet`: the rule `Group to follow path` (a ship's own setup path never goes to its leader). PROVISIONAL: "a fleet with members" is read as a fleet holding
/// formation (`FleetPilot::hold` on a member other than the leader): this engine puts every ship of an owner in one fleet roster.
#[allow(clippy::too_many_arguments)]
pub(super) fn follow_path(
    ships: &mut Query<RuleShip>,
    animals: &mut apply::Animals,
    dragons: &mut apply::Dragons,
    fleets: Option<&crate::ship::Fleets>,
    fleet: bool,
    units: &[Entity],
    points: &[Vec3],
    closest: bool,
    mode: crate::combat::PathMode,
) {
    let looping = mode == crate::combat::PathMode::Loop;
    let leader = units.first().filter(|_| fleet).and_then(|first| {
        let fleet = fleets?.groups.get(&ships.get(*first).ok()?.ship.side).filter(|f| f.members.contains(first))?;
        let formation = fleet.members.iter().skip(1).any(|m| ships.get(*m).ok().and_then(|s| s.pilot).is_some_and(|p| p.hold));
        formation.then(|| fleet.members[0]).filter(|l| ships.contains(*l))
    });
    let members = leader.as_slice().iter().chain(if leader.is_some() { &[][..] } else { units });
    // The group's whales, read before any of them is moved.
    let whales: Vec<Entity> = members.clone().copied().filter(|e| animals.get(*e).is_ok_and(|a| a.4.is_some())).collect();
    let at: Vec<Vec3> = whales.iter().filter_map(|e| animals.get(*e).ok()).map(|a| a.2.translation).collect();
    let (paths, start) = crate::environment::swim::flock(&at, points, closest);
    for (e, path) in whales.iter().zip(paths) {
        if let Ok((.., Some(mut swim))) = animals.get_mut(*e) {
            swim.set_path(path, start, mode);
        }
    }
    for e in members {
        if let Ok((_, _, tf, ..)) = animals.get(*e) {
            if let Ok((mut d, _)) = dragons.get_mut(*e) {
                d.set_course(tf.translation, points, closest, looping);
            }
            continue;
        }
        let Ok(RuleShipItem { ship: mut sh, transform: tf, mission: mut ms, order: mut o, .. }) = ships.get_mut(*e) else { continue };
        // Continuous fleet followers supply leader-relative slots, not cloned path offsets.
        sh.set_course(tf.translation, points.iter().copied());
        let full = std::mem::take(&mut sh.waypoints);
        let from = if closest { (0..full.len()).nearest_to(tf.translation, |a| full[*a]).unwrap_or(0) } else { 0 };
        sh.throttle = None;
        sh.waypoints = full[from..].to_vec();
        sh.order = EngineOrder::Full;
        sh.goal = None;
        ms.stop_at_end = !looping;
        o.push(crate::helm::Order::Path { looping: looping.then_some(full) });
    }
}

/// The points of a mission path (`paths.<name>`), empty when the mission has no such path.
pub(super) fn path_points(paths: &Value, name: &str) -> Vec<Vec3> {
    paths[name].as_array().map(|a| a.iter().map(game_to_bevy).collect()).unwrap_or_default()
}
