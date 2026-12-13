//! Mission AI, the rules' scripted layer over the computer captain (`ship::ai`): sides, hold fire, the targets of attack orders and
//! the leaders of follow orders. The helm steers (`helm::steer`: towing, follow stations, loops, path ends); border zones are the
//! waypoint follower's (`border.rs`).

use super::*;
use crate::EngineOrder;

/// Owners -> sides, hold fire, and the targets and leaders the script's orders name for every unit but the player's. Runs after the
/// captain (`ship::ai`), which picks targets and attacks, and before the helm, which steers.
pub(super) fn mission_ai(
    mission: Option<Res<BattleScript>>,
    rocks: Query<(Entity, &Transform, &Asteroid), Without<Ship>>,
    mut ships: Query<(
        Entity,
        &mut Ship,
        &Transform,
        &Health,
        (&mut MissionShip, &mut crate::helm::Order),
        Has<crate::commands::Commander>,
        Option<&crate::ship::FleetPilot>,
        Has<crate::lifeboats::Abandoned>,
    )>,
    fights: Query<&crate::boarding::Boarding>,
    boats: Query<(), With<crate::lifeboats::Lifeboat>>,
    held: Query<(), With<crate::ship::HoldPosition>>,
    table: crate::alliance::Hostility,
    tows: Option<Res<crate::docking::Tows>>,
) {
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
    for (e, mut ship, tf, h, (mut ms, mut order), primary, pilot, abandoned) in &mut ships {
        if boats.contains(e) {
            continue; // drifts or sits where it was placed; no captain AI
        }
        let hold = ms.stance == Stance::Dummy || sc.holds_fire(&table.owner(ship.side)) || abandoned;
        if ms.hold_fire != hold {
            ms.hold_fire = hold;
        }
        // Not retail: an abandoned hull (`OP Abandon Ship`) takes no orders from its captain and cannot be given speed by a later rule
        // (the helm holds it still).
        if abandoned {
            if ship.cap != 0.0 {
                ship.cap = 0.0;
            }
            ms.ordered = None;
            continue;
        }
        if tows.iter().any(|link| link.1 == e) || primary || h.destroyed || crate::ship::routine_target(&order, fights.get(e).ok()).is_some() || held.contains(e) {
            continue;
        }
        let partner = |x: Entity| tows.iter().any(|t| (t.0 == e && t.1 == x) || (t.1 == e && t.0 == x));
        let near = |pool: &[Unit], pred: &dyn Fn(&Unit) -> bool| {
            pool.iter().filter(|s| s.e != e && s.alive && pred(s) && !partner(s.e)).nearest_to(tf.translation, |a| a.pos).map(|s| s.e)
        };
        // 'GroupA to attack GroupB': the order names the nearest ship of the target, else the nearest of its rocks ('attack Asteroid
        // Belt'); the captain (ship::ai) attacks it. A ship that a fleet order steers (a held formation slot or a move) attacks it from
        // its slot (docs/re/fleet-controls.md "attack in formation", #288).
        let attack = |s: &Unit| order.groups().iter().any(|g| matches(s, g));
        let ordered = near(&snap[..n_ships], &attack).or_else(|| near(&snap[n_ships..], &attack));
        if ms.ordered != ordered {
            ms.ordered = ordered;
        }
        if crate::ship::FleetPilot::is_steering(pilot, &order) || ms.human {
            continue;
        }
        // Not retail: a standing `OP Follow Group` order keeps station on a ship of the group: the one it first chose, until that one
        // is gone (the helm keeps the station). The human's own ship never follows.
        if let Some(mut follow) = order.follow().cloned() {
            let leader = follow.leader.filter(|l| snap[..n_ships].iter().any(|u| u.e == *l && u.alive)).or_else(|| near(&snap[..n_ships], &|s| matches(s, &follow.group)));
            if follow.leader != leader {
                follow.leader = leader;
                order.push(crate::helm::Order::Follow(follow));
            }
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
        let Ok(RuleShipItem { ship: mut sh, transform: tf, helmsman: mut hm, order: mut o, .. }) = ships.get_mut(*e) else { continue };
        // Continuous fleet followers supply leader-relative slots, not cloned path offsets.
        sh.set_course(tf.translation, points.iter().copied());
        let full = std::mem::take(&mut sh.waypoints);
        let from = if closest { (0..full.len()).nearest_to(tf.translation, |a| full[*a]).unwrap_or(0) } else { 0 };
        sh.throttle = None;
        sh.waypoints = full[from..].to_vec();
        sh.order = EngineOrder::Full;
        sh.goal = None;
        hm.stop_at_end = !looping;
        o.push(crate::helm::Order::Path { looping: looping.then_some(full) });
    }
}

/// The points of a mission path (`paths.<name>`), empty when the mission has no such path.
pub(super) fn path_points(paths: &Value, name: &str) -> Vec<Vec3> {
    paths[name].as_array().map(|a| a.iter().map(game_to_bevy).collect()).unwrap_or_default()
}
