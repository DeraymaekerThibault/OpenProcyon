//! Dev autopilot for `--script mission` (tools/autoplay.py): steers the human's ship through a campaign mission from what its rules
//! wait for. A test driver for unattended runs, not game behaviour; all its tuning is PROVISIONAL.
use crate::EngineOrder;
use crate::campaign::{MissionBase, MissionShip};
use crate::combat::{ArmedBase, Asteroid, Health, Library};
use crate::docking::DockMsg;
use crate::rules::BattleScript;
use crate::rules::{RuleShip, RuleWorld, Script, Unit, Want, live_tasks, player_hits};
use crate::{Config, Nearest, PlayerShip, Ship, game_to_bevy};
use bevy::math::ops;
use bevy::prelude::*;
use serde_json::Value;

/// What the autopilot reads and writes beyond its system's other arguments.
#[derive(bevy::ecs::system::SystemParam)]
pub struct Extra<'w, 's> {
    bases:
        Query<'w, 's, (Entity, &'static MissionBase, &'static Transform, Option<(&'static ArmedBase, &'static Health)>), (Without<Ship>, Without<crate::environment::SpaceAnimal>)>,
    dock: MessageWriter<'w, DockMsg>,
    board: MessageWriter<'w, crate::boarding::BoardMsg>,
    /// Non-empty while the player's ship is running a dock sequence.
    docking_player: Query<'w, 's, (), (With<PlayerShip>, With<crate::docking::Docker>)>,
    /// Non-empty while the player's ship is sailing to pick up a tow.
    towing_player: Query<'w, 's, (), (With<PlayerShip>, With<crate::docking::Tower>)>,
    /// Spawned lifeboats (pre-placed ones carry a `MissionShip` and are rule units).
    lifeboats: Query<'w, 's, (&'static Transform, &'static Ship), (With<crate::lifeboats::Lifeboat>, Without<MissionShip>)>,
    /// The player's guns (the dev autopilot fires mission 9's Star Mortar).
    player_guns: Query<'w, 's, &'static crate::combat::GunStates, With<PlayerShip>>,
    /// Island and base collision: the dev autopilot's line-of-sight test for a firing position.
    land: Query<'w, 's, (&'static crate::collision::Obstacle, Option<&'static Visibility>), (Without<Ship>, Without<Asteroid>, Without<crate::environment::SpaceAnimal>)>,
    /// Whether the dev autopilot last ordered its fleet to run (formation held, cease fire).
    fleet_fleeing: Local<'s, bool>,
    /// The dev autopilot's memory between frames.
    pilot: Local<'s, State>,
}

/// The bot's copy of the command ship's attack click, the spot clicked and its lobbed shot (its `ship::TargetSlot` and
/// `combat::ManualFire`), loaded each frame and written back at the end of `drive`.
#[derive(Clone, Default, PartialEq)]
pub struct Target(pub Option<Entity>, pub Option<Vec3>, pub Shot);
#[derive(Clone, Copy, Default, PartialEq)]
pub struct Shot {
    pub shot: Option<(usize, Vec3)>,
}

type Rocks<'w, 's> = Query<'w, 's, (Entity, &'static Transform, &'static Asteroid), (Without<Ship>, Without<crate::environment::SpaceAnimal>)>;

/// `--script mission`, outside mission 1's scripted opening: the bot's orders for one frame (fleet, docking, towing, steering), right
/// after the rule dispatcher `update`, on the world snapshot it took.
#[expect(clippy::too_many_arguments, reason = "a Bevy system: one parameter per query or resource it uses")]
pub fn drive(
    cfg: Res<Config>,
    lib: Res<Library>,
    mission: Option<ResMut<BattleScript>>,
    snapshot: Res<RuleWorld>,
    mut commands: Commands,
    mut ships: Query<RuleShip>,
    mut command: Query<(&mut crate::ship::TargetSlot, &mut crate::combat::ManualFire), With<crate::PlayerShip>>,
    rocks: Rocks,
    (alliances, tows): (Option<ResMut<crate::alliance::Alliances>>, Option<ResMut<crate::docking::Tows>>),
    mut extra: Extra,
) {
    let Some(mut mission) = mission else { return };
    let mission = &mut *mission;
    // Not during mission 1's scripted opening (briefing.rs): the player sails the rules' arrival path into the fleet meanwhile.
    if cfg.script != Some(super::Script::Mission) || mission.opening.is_some() {
        return;
    }
    // The script holds the battle's alliance table only while the rule update runs: borrow it for this frame too, or every
    // `Script::hostile` reads an empty table (the bot chased mission 2's allied Lyoness instead of sailing for the objective).
    // The same for the tow links (`Script::tows`, the kidnapper and tow tasks).
    let (Some(mut alliances), Some(mut tows)) = (alliances, tows) else { return };
    mission.script.lend(&mut alliances);
    mission.script.lend_tows(&mut tows);
    drive_lent(&lib, mission, &snapshot, &mut commands, &mut ships, &mut command, &rocks, &mut extra);
    mission.script.lend(&mut alliances);
    mission.script.lend_tows(&mut tows);
}

#[expect(clippy::too_many_arguments, reason = "a step of the autopilot system: takes the system's queries and resources")]
fn drive_lent(
    lib: &Library,
    mission: &mut BattleScript,
    snapshot: &RuleWorld,
    commands: &mut Commands,
    ships: &mut Query<RuleShip>,
    command: &mut Query<(&mut crate::ship::TargetSlot, &mut crate::combat::ManualFire), With<crate::PlayerShip>>,
    rocks: &Rocks,
    extra: &mut Extra,
) {
    let world = snapshot.0.as_slice();
    let loaded = command.single().ok().map_or_else(Target::default, |(slot, fire)| {
        let o = slot.ordered();
        Target(o.map(|o| o.0), o.and_then(|o| o.1), Shot { shot: fire.shot })
    });
    let mut manual = loaded.clone();
    let target = &mut manual;
    mission.script.crew_screen = false; // keep the default crew and arms (missions 3+ open the screen after their first NIS)
    // PROCYON_AUTOINVULN also keeps the player's fleet from being boarded: a pirate captured mission 4's flagship while the
    // invulnerable bot fought it, leaving the run on a stranded stand-in ship.
    if std::env::var_os("PROCYON_AUTOINVULN").is_some()
        && let Some(owner) = world.iter().find(|u| u.primary).map(|u| u.owner.clone())
    {
        let side = mission.script.alliances.side_or_neutral(&owner);
        for s in ships.iter().filter(|s| s.ship.side == side && !s.boat) {
            extra.board.write(crate::boarding::BoardMsg::Boardable(s.entity, false));
        }
    }
    autopilot_dock(&mission.script, world, &mission.data, extra);
    autopilot_tow(&mission.script, world, &mission.data, extra);
    // While running, the fleet follows in formation with cease fire, as a player would order from the fleet bar: left to their
    // own captains the escorts stay and fight a battle they cannot win (mission 3's ambush). Released when the run ends.
    let flee = fleeing(&mission.script);
    if flee != *extra.fleet_fleeing {
        *extra.fleet_fleeing = flee;
        commands.queue(move |w: &mut World| {
            let owner = w.resource::<crate::ship::Fleets>().local;
            let Some(fleet) = w.resource::<crate::ship::Fleets>().groups.get(&owner).cloned() else { return };
            let kind = if fleet.formation == crate::ship::Formation::None { crate::ship::Formation::Column } else { fleet.formation };
            crate::ship::set_formation(w, owner, Some(kind), flee);
            if fleet.cease_fire != flee {
                crate::ship::fleet_help(w, owner, false); // toggles cease fire
            }
        });
    }
    // A ship that is docking or sailing to a tow steers itself (docking.rs); steering it as well would fight the approach.
    if extra.docking_player.is_empty() && extra.towing_player.is_empty() {
        let from = world.iter().find(|u| u.primary).map_or(Vec3::ZERO, |u| u.pos);
        let owners: Vec<(Vec3, crate::names::Owner)> = extra.lifeboats.iter().map(|(tf, b)| (tf.translation, mission.script.alliances.owner(b.side))).collect();
        let boats: Vec<(Vec3, &str)> = owners.iter().map(|(at, o)| (*at, o.as_str())).collect();
        // The player's mortar mounts (mission 9's StarHammer carries Star and Nova mortars on different arcs).
        let mortars: Vec<Mortar> = ships
            .iter()
            .find(|s| s.primary)
            .and_then(|s| {
                let guns = extra.player_guns.get(s.entity).ok()?;
                let mounts = lib.classes[s.ship.class].mounts.iter().enumerate().filter(|(i, _)| guns.gun(*i).contains("Mortar"));
                Some(
                    mounts
                        .map(|(i, m)| Mortar { bank: m.bank, range: lib.guns.get(guns.gun(i)).map_or(0.0, |d| d.range[2]), rot: s.transform.rotation * m.rot, arc: m.arc })
                        .collect(),
                )
            })
            .unwrap_or_default();
        // Where the player's base-capable guns point, as angles off the bow (no mortar, torpedo, harpoon, mine or point defence):
        // the autopilot turns one of them, not always the bow, on a gun tower or gate.
        let guns: Vec<f32> = ships
            .iter()
            .find(|s| s.primary)
            .and_then(|s| {
                let guns = extra.player_guns.get(s.entity).ok()?;
                let base_gun = |i: usize| {
                    let g = guns.gun(i);
                    !["Mortar", "Torpedo", "Harpoon", "Mine"].iter().any(|k| g.contains(k)) && lib.guns.get(g).is_some_and(|d| !d.point_defense)
                };
                Some(lib.classes[s.ship.class].mounts.iter().enumerate().filter(|(i, _)| base_gun(*i)).map(|(_, m)| mount_angle(m.rot)).collect())
            })
            .unwrap_or_default();
        // The effective range of the player's guns when every one of them is fixed forward (a Hunter's beam): it fights from a stand-off.
        let fixed_reach = ships.iter().find(|s| s.primary).and_then(|s| {
            let guns = extra.player_guns.get(s.entity).ok()?;
            let live = lib.classes[s.ship.class].mounts.iter().enumerate().filter_map(|(i, m)| Some((m, lib.guns.get(guns.gun(i))?)));
            forward_fixed_reach(live.filter(|(_, d)| !d.point_defense).map(|(m, d)| (mount_angle(m.rot), m.arc, d.range[0])))
        });
        let sight = Sight { fixed_reach, guns, land: extra.land.iter().filter(|(_, v)| *v != Some(&Visibility::Hidden)).map(|(o, _)| o).collect() };
        // Armed bases that still have a live mission section, with the world and base-local point the player's guns aim at: one they
        // can see past the islands from here (`combat::live_tower_point`).
        let gun = from + Vec3::Y * GUN_HEIGHT;
        let base_ids: Vec<(Entity, Vec3, Vec3)> = extra
            .bases
            .iter()
            .filter_map(|(e, _, tf, armed)| {
                let p = armed.and_then(|(a, h)| crate::combat::live_tower_point(&lib.classes[a.class], h, tf, |p| sight.clear(gun, p)))?;
                Some((e, p, tf.to_matrix().inverse().transform_point3(p)))
            })
            .collect();
        let course = |ships: &Query<RuleShip>| ships.iter().find(|s| s.primary).map(|s| (s.entity, s.ship.waypoints.clone()));
        let before = course(ships);
        autopilot(&mission.script, world, &mission.data, rocks, &base_ids, &boats, ships, target, &mortars, &sight, lib, &mut extra.pilot);
        // A new course from the autopilot is a move order, as a player's click: it ends a hold (mission 1 holds the player's ship at
        // its tender cutscene and never releases it; a player clicks on the water).
        if let Some((e, now)) = course(ships)
            && !now.is_empty()
            && before.is_none_or(|b| b.1 != now)
        {
            crate::ship::release_hold(commands, e);
        }
    }
    // A new target, the fleet bar's attack order, as a player would give it: the escorts join the fight instead of trailing in formation
    // (`ship::fleet_help` ignores a target their captains may not attack). Not while running (cease fire above).
    let aim = target.0.filter(|_| !flee);
    if *target != loaded
        && let Ok((mut slot, mut fire)) = command.single_mut()
    {
        if (target.0, target.1) != (loaded.0, loaded.1) {
            *slot = crate::ship::TargetSlot::order(target.0, target.1);
        }
        fire.shot = target.2.shot;
        // The bot has no click to give a volley: its guns keep firing at its target (the engine's auto fire).
        fire.auto = true;
    }
    if aim != extra.pilot.helped {
        extra.pilot.helped = aim;
        if aim.is_some() {
            commands.queue(|w: &mut World| {
                let owner = w.resource::<crate::ship::Fleets>().local;
                crate::ship::fleet_help(w, owner, true);
            });
        }
    }
}

/// How far ahead the dev autopilot sets its waypoint while leaving a volume (PROVISIONAL).
const LEAVE_STEP: f32 = 400.0;
/// One of the player's mortar mounts as the dev autopilot sees it: its bank, maximum range, world rotation and arc (radians).
struct Mortar {
    bank: usize,
    range: f32,
    rot: Quat,
    arc: f32,
}

/// What the dev autopilot knows to aim from a good spot: the player's base-capable guns (angles off the bow) and the islands' and bases'
/// collision, which stops every shell (`combat::shells`).
struct Sight<'a> {
    /// Some(effective range) when the primary's only weapons are forward-fixed guns (`forward_fixed_reach`).
    fixed_reach: Option<f32>,
    guns: Vec<f32>,
    land: Vec<&'a crate::collision::Obstacle>,
}

/// Height of the player's guns above the sailing plane for the autopilot's line-of-sight test (PROVISIONAL: a typical deck height).
const GUN_HEIGHT: f32 = 4.0;
/// Within this range a hostile ship the island hides is approached from a spot that sees it, `FOE_SPOT` from it (PROVISIONAL).
const FOE_SIGHT_RANGE: f32 = 400.0;
const FOE_SPOT: f32 = 90.0;
/// How far short of the aim point the first collision may lie and still count as a hit on it (a base's section sits just inside its hull).
const SIGHT_SLACK: f32 = 1.5;

impl Sight<'_> {
    /// Whether a shell from `a` reaches `b`: no island or base surface before the last `SIGHT_SLACK` units.
    fn clear(&self, a: Vec3, b: Vec3) -> bool {
        let len = a.distance(b);
        self.land.iter().filter_map(|o| o.segment_hit(a, b)).all(|t| (1.0 - t) * len <= SIGHT_SLACK)
    }
    /// Open water: no island under or over the point.
    fn open(&self, at: Vec3) -> bool {
        let (a, b) = (at.with_y(60.0), at.with_y(-60.0));
        self.land.iter().all(|o| o.segment_hit(a, b).is_none())
    }
    /// The open-water point `radius` from `target` nearest `from` with a clear shot at `target`; island geometry hides a stockade or a
    /// moored ship from most sides, so the autopilot sails round to one that sees it.
    fn firing_spot(&self, target: Vec3, from: Vec3, radius: f32) -> Option<Vec3> {
        const BEARINGS: usize = 36;
        (0..BEARINGS)
            .map(|i| {
                let a = i as f32 / BEARINGS as f32 * std::f32::consts::TAU;
                target.with_y(0.0) + Vec3::new(ops::cos(a), 0.0, ops::sin(a)) * radius
            })
            .filter(|c| self.open(*c) && self.clear(*c + Vec3::Y * GUN_HEIGHT, target))
            .min_by(|a, b| a.distance_squared(from).total_cmp(&b.distance_squared(from)))
    }
}

/// Widest arc (radians) and largest angle off the bow for a gun to count as fixed forward (PROVISIONAL).
const FIXED_ARC: f32 = 0.6;
const FIXED_OFF_BOW: f32 = 0.3;
/// A forward-fixed fighter holds at this share of its guns' effective range, and backs off inside `STAND_CLOSE` of it (PROVISIONAL).
const STAND_HOLD: f32 = 0.7;
const STAND_CLOSE: f32 = 0.4;

/// The smallest effective range of the guns `(angle off the bow, arc, effective range)` when there is at least one and every one is fixed
/// forward (a narrow arc about the bow); None otherwise.
fn forward_fixed_reach(guns: impl Iterator<Item = (f32, f32, f32)>) -> Option<f32> {
    let mut reach: Option<f32> = None;
    for (angle, arc, range) in guns {
        if arc > FIXED_ARC || angle.abs() > FIXED_OFF_BOW {
            return None;
        }
        reach = Some(reach.map_or(range, |r| r.min(range)));
    }
    reach.filter(|r| *r > 0.0)
}

/// Fighting a ship with only a forward gun: `(point to steer for, heading to hold)`. Out of the stand-off it sails at the foe; in the band
/// it stops steering for a point and holds the bow on it (the gun bears, and it keeps turning to track); too close, it sails out to the
/// stand-off distance.
fn forward_stand(pos: Vec3, foe: Vec3, reach: f32) -> (Vec3, Option<f32>) {
    let (hold, d) = (reach * STAND_HOLD, pos.distance(foe));
    if d > hold {
        (foe, None)
    } else if d < hold * STAND_CLOSE {
        (pos + (pos - foe).normalize_or(Vec3::X) * hold, None)
    } else {
        (pos, Some(crate::geom::heading_of(foe - pos)))
    }
}

/// A mount's rest direction as an angle off the bow, in the heading convention (0 = bow, -Z; positive turns about +Y).
fn mount_angle(rot: Quat) -> f32 {
    let d = rot * Vec3::NEG_Z;
    crate::geom::heading_of(d)
}

/// The heading that turns the gun nearest the bow (of `guns`, angles off the bow) onto `bow_on`, the heading that points the bow at the
/// target. Mission 2's sloop holds bow-on with its forward Lancer; mission 6's command ship has only broadside guns and must turn its side
/// to the stockade gate. No guns: bow-on.
fn tower_face(bow_on: f32, guns: &[f32]) -> f32 {
    guns.iter().copied().min_by(|a, b| a.abs().total_cmp(&b.abs())).map_or(bow_on, |a| bow_on - a)
}

/// Fraction of the mortar's maximum range the dev autopilot fires from (PROVISIONAL).
const LOB_REACH: f32 = 0.8;
/// Distance at which the dev autopilot counts the objective point as reached (PROVISIONAL).
const POINT_REACHED: f32 = 150.0;

/// How far from a defended objective point the dev autopilot looks for its attackers (PROVISIONAL).
const DEFEND_RADIUS: f32 = 600.0;

/// True for an objective text that tells the player to guard something (dev autopilot heuristic, PROVISIONAL: English task texts).
fn defend_task(text: &str) -> bool {
    let t = text.to_ascii_lowercase();
    ["defend", "protect", "keep the pirates from"].iter().any(|w| t.contains(w))
}

/// Where the objective marker is: a ship it follows ('Set Current Objective Point On Ship', mission 9's St Roch), else the point.
fn objective_at(sc: &Script, data: &Value) -> Option<Vec3> {
    sc.point_pos.or_else(|| sc.point.map(|i| game_to_bevy(&data["points"][i]["Position"])))
}

/// A task to dock, by its name or its text (mission 9's "M09E - Return To Ship" reads "Return to and dock with Command Ship").
fn is_dock_task(name: &str, text: &str) -> bool {
    name.to_ascii_lowercase().contains("dock") || text.to_ascii_lowercase().contains("dock")
}

/// The dev autopilot is running for the objective point instead of fighting (see `flee_task`).
fn fleeing(sc: &Script) -> bool {
    (sc.point.is_some() || sc.point_pos.is_some()) && live_tasks(sc).any(|(_, text)| flee_task(text))
}

/// True for an objective text that tells the player to get away rather than fight (dev autopilot heuristic, PROVISIONAL: English task texts).
fn flee_task(text: &str) -> bool {
    let t = text.to_ascii_lowercase();
    ["take cover", "avoid", "escape", "flee", "alive", "retreat"].iter().any(|w| t.contains(w))
}

/// `--script mission`: for any active task named `Tow<name>` (mission 2's `TowCoventry`), orders a tow of the ship whose name ends with
/// `<name>` (as the menu's Tow would) unless the player already tows or is on the way; once linked, the autopilot sails for the objective point.
/// The bot's progress check: where the ship was at the last check, and a detour it is on.
/// The bot's memory between frames (one per `update` system, so it starts fresh with each app).
#[derive(Default)]
pub(super) struct State {
    stuck: Option<Stuck>,
    /// (last call, since when, the damage then) for the tower hold.
    tower_stall: Option<(f32, f32, f32)>,
    /// The ship being fought and its stall cell (as `tower_stall`), and a ship given up on until a game time (`FIGHT_GIVE_UP_SECS`).
    fight_stall: Option<(Entity, Option<(f32, f32, f32)>)>,
    given_up: Option<(Entity, f32)>,
    /// The game minute last logged.
    minute: u32,
    /// What the bot did last frame (`autopilot` logs a change).
    intent: &'static str,
    /// Route cells: whether a hull there touches land (filled as the planner asks).
    blocked: std::collections::HashMap<(i32, i32), bool>,
    /// The target the fleet was last ordered to attack.
    helped: Option<Entity>,
    /// The planned route: the goal's cell and the path to it.
    route: Option<((i32, i32), Vec<Vec3>)>,
}

/// Route grid cell size (units), hull clearance added to the ship's radius, the planner's cell budget and how far (cells) the goal may move
/// before a new plan. PROVISIONAL bot tuning.
const CELL: f32 = 20.0;
const HULL_MARGIN: f32 = 5.0;
const MAX_EXPAND: usize = 30_000;
const REPLAN_CELLS: i32 = 3;
const WEDGED_CELLS: i32 = 3;
/// Beyond this distance to its goal the bot sails at Emergency Speed (PROVISIONAL bot tuning).
const EMERGENCY_DIST: f32 = 300.0;

fn cell_of(p: Vec3) -> (i32, i32) {
    ((p.x / CELL).floor() as i32, (p.z / CELL).floor() as i32)
}

fn cell_centre(c: (i32, i32)) -> Vec3 {
    Vec3::new((c.0 as f32 + 0.5) * CELL, 0.0, (c.1 as f32 + 0.5) * CELL)
}

/// Whether a hull of radius `hull` in cell `c` touches land (the sailing contact test, `collision::touches`).
fn blocked(memo: &mut std::collections::HashMap<(i32, i32), bool>, land: &[&crate::collision::Obstacle], hull: f32, c: (i32, i32)) -> bool {
    *memo.entry(c).or_insert_with(|| {
        let bounds = [Vec3::new(-hull, -2.0, -hull), Vec3::new(hull, 6.0, hull)];
        crate::collision::touches(bounds, &Transform::from_translation(cell_centre(c)), land)
    })
}

/// Whether the straight course from `a` to `b` stays off land, past the ship's own cell (it may lie against the shore).
fn line_clear(memo: &mut std::collections::HashMap<(i32, i32), bool>, land: &[&crate::collision::Obstacle], hull: f32, a: Vec3, b: Vec3) -> bool {
    let len = a.with_y(0.0).distance(b.with_y(0.0));
    let steps = (len / (CELL * 0.5)).ceil() as i32;
    (2..steps).all(|i| !blocked(memo, land, hull, cell_of(a.lerp(b, i as f32 / steps as f32))))
}

/// A* over the route cells from `from` to `to` (8 neighbours). The start cell may touch land (a ship against the shore) and arriving within
/// two cells of the goal is enough (a base stands on land). None when the budget runs out.
fn plan(memo: &mut std::collections::HashMap<(i32, i32), bool>, land: &[&crate::collision::Obstacle], hull: f32, from: Vec3, to: Vec3) -> Option<Vec<Vec3>> {
    use std::cmp::Reverse;
    let (start, goal) = (cell_of(from), cell_of(to));
    let near = |c: (i32, i32), e: (i32, i32)| (c.0 - e.0).abs() <= 2 && (c.1 - e.1).abs() <= 2;
    let h = |c: (i32, i32)| (((c.0 - goal.0).pow(2) + (c.1 - goal.1).pow(2)) as f32).sqrt();
    let mut open = std::collections::BinaryHeap::new();
    let mut came: std::collections::HashMap<(i32, i32), ((i32, i32), f32)> = std::collections::HashMap::from([(start, (start, 0.0))]);
    open.push((Reverse((h(start) * 1000.0) as i64), start));
    let mut expanded = 0;
    while let Some((_, c)) = open.pop() {
        if near(c, goal) {
            let mut path = vec![to];
            let mut k = c;
            while k != start {
                path.push(cell_centre(k));
                k = came[&k].0;
            }
            path.reverse();
            return Some(path);
        }
        expanded += 1;
        if expanded > MAX_EXPAND {
            return None;
        }
        let g = came[&c].1;
        for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1), (1, 1), (1, -1), (-1, 1), (-1, -1)] {
            let n = (c.0 + dx, c.1 + dz);
            if blocked(memo, land, hull, n) {
                continue;
            }
            let ng = g + if dx != 0 && dz != 0 { std::f32::consts::SQRT_2 } else { 1.0 };
            if came.get(&n).is_none_or(|(_, old)| ng < *old) {
                came.insert(n, (c, ng));
                open.push((Reverse(((ng + h(n)) * 1000.0) as i64), n));
            }
        }
    }
    None
}

/// Where to steer for `goal`: the goal itself when the straight course is clear, else the farthest point of the planned route the ship can
/// sail to in a straight line (the plan is kept until the goal moves `REPLAN_CELLS`). No route found: the goal (`unstick` takes over).
fn route(st: &mut State, land: &[&crate::collision::Obstacle], hull: f32, from: Vec3, goal: Vec3) -> Vec3 {
    if line_clear(&mut st.blocked, land, hull, from, goal) {
        st.route = None;
        return goal;
    }
    let gc = cell_of(goal);
    if st.route.as_ref().is_none_or(|(c, _)| (c.0 - gc.0).abs() > REPLAN_CELLS || (c.1 - gc.1).abs() > REPLAN_CELLS) {
        let path = plan(&mut st.blocked, land, hull, from, goal);
        info!("autopilot route to {goal:.0}: {}", path.as_ref().map_or("none found".into(), |p| format!("{} points", p.len())));
        st.route = Some((gc, path.unwrap_or_default())); // a failed plan is kept too, not retried every frame
    }
    let Some((cell, path)) = st.route.take() else { return goal };
    if path.is_empty() {
        st.route = Some((cell, path)); // the failed plan stays, or every tick would search again
        return goal;
    }
    let next = path.iter().rev().find(|q| line_clear(&mut st.blocked, land, hull, from, **q)).copied().unwrap_or(path[0]);
    st.route = Some((gc, path));
    next
}

/// The ship wedged at `at` steering for `toward`: the next WEDGED_CELLS cells that way count as land from now on, and the route is planned
/// again. A gap the grid thinks open but the ship cannot pass (a tow behind it, a shore the hull box misses) was otherwise planned through
/// again after every detour (mission 11).
fn wedged(st: &mut State, at: Vec3, toward: Vec3) {
    let dir = (toward - at).with_y(0.0).normalize_or_zero();
    for i in 1..=WEDGED_CELLS {
        st.blocked.insert(cell_of(at + dir * CELL * i as f32), true);
    }
    st.route = None;
}

#[derive(Default)]
struct Stuck {
    since: f32,
    at: Vec3,
    detour: Option<(f32, Vec3)>,
    side: f32,
    /// Detours since the ship last got nearer its goal, and the nearest it got.
    tries: u32,
    best: f32,
}

/// PROVISIONAL bot tuning: a ship heading for a goal farther than STUCK_GOAL that moved less than STUCK_MOVE in STUCK_SECS is
/// pressed against land (missions 2 and 3 wedge on islands). Under 1 unit/s: mission 11's flagship sails at 2.1, and the old 40 units read
/// every turn as wedged, sending it off on detours away from "Pursue Silver 2". It backs off to one side, DETOUR_STEP further each time it wedges again
/// without getting PROGRESS nearer the goal, so it works along an island chain; after MAX_TRIES it tries the other side. A detour
/// lasts until reached or its length at DETOUR_SPEED units a second has passed.
const STUCK_SECS: f32 = 20.0;
const STUCK_MOVE: f32 = 20.0;
const STUCK_GOAL: f32 = 150.0;
const DETOUR_STEP: f32 = 250.0;
const DETOUR_SPEED: f32 = 4.0;
const PROGRESS: f32 = 200.0;
const MAX_TRIES: u32 = 4;
/// How long a stalled tower hold sails for its new hold point.
const DETOUR_SECS: f32 = 30.0;

/// PROVISIONAL bot tuning: a tower hold whose target's damage has not changed for HOLD_STALL_SECS moves TOWER_ROUND radians round it.
const HOLD_STALL_SECS: f32 = 30.0;
/// PROVISIONAL bot tuning: a fight that lands no damage for FIGHT_STALL_SECS (an invulnerable or unreachable ship) is left for
/// FIGHT_GIVE_UP_SECS so the bot gets on with the objectives instead of circling that ship for the rest of the run.
const FIGHT_STALL_SECS: f32 = 90.0;
const FIGHT_GIVE_UP_SECS: f32 = 120.0;
/// A tower hold or firing spot this close counts as reached: stop and turn a gun on (PROVISIONAL).
const SPOT_REACHED: f32 = 20.0;
const TOWER_ROUND: f32 = 1.0;

/// True once a hold has gone `secs` without the target's damage changing; a gap in the calls (the hold was left) starts over.
fn hold_stalled(time: f32, damage: f32, secs: f32, cell: &mut Option<(f32, f32, f32)>) -> bool {
    let lock = cell;
    let (last, since, then) = lock.get_or_insert((time, time, damage));
    if time < *last || time - *last > 2.0 || (damage - *then).abs() > 1e-4 {
        (*since, *then) = (time, damage);
    }
    *last = time;
    if time - *since >= secs {
        *since = time;
        return true;
    }
    false
}

/// True once the fight with `foe` has gone FIGHT_STALL_SECS without its damage changing; a new foe or a gap in the calls starts over.
fn fight_stalled(time: f32, foe: Entity, damage: f32, cell: &mut Option<(Entity, Option<(f32, f32, f32)>)>) -> bool {
    let (e, stall) = cell.get_or_insert((foe, None));
    if *e != foe {
        (*e, *stall) = (foe, None);
    }
    hold_stalled(time, damage, FIGHT_STALL_SECS, stall)
}

/// Sends the bot to `d` for DETOUR_SECS, whatever its goal.
fn start_detour(time: f32, d: Vec3, cell: &mut Option<Stuck>) {
    let lock = cell;
    let st = lock.get_or_insert_with(|| Stuck { since: time, at: d, side: 1.0, best: f32::MAX, ..default() });
    st.detour = Some((time + DETOUR_SECS, d));
    info!("autopilot hold stalled; detour to {d:.0}");
}

/// A detour point while the ship is wedged on its way to `goal`, else None (the goal stands).
fn unstick(time: f32, pos: Vec3, goal: Option<Vec3>, cell: &mut Option<Stuck>) -> Option<Vec3> {
    let lock = cell;
    let st = lock.get_or_insert_with(|| Stuck { since: time, at: pos, side: 1.0, best: f32::MAX, ..default() });
    // A new run (game time went back) starts over.
    if time < st.since {
        *st = Stuck { since: time, at: pos, side: 1.0, best: f32::MAX, ..default() };
    }
    if let Some((until, d)) = st.detour {
        if time < until && d.distance(pos) > 40.0 {
            return Some(d);
        }
        st.detour = None;
        st.since = time;
        st.at = pos;
    }
    let goal = goal.filter(|g| g.distance(pos) > STUCK_GOAL)?;
    if pos.distance(st.at) >= STUCK_MOVE {
        st.since = time;
        st.at = pos;
        return None;
    }
    if time - st.since < STUCK_SECS {
        return None;
    }
    let dist = goal.distance(pos);
    if dist < st.best - PROGRESS {
        st.tries = 0;
    }
    st.best = st.best.min(dist);
    st.tries += 1;
    if st.tries > MAX_TRIES {
        st.tries = 1;
        st.side = -st.side;
    }
    let to = (goal - pos).with_y(0.0).normalize_or_zero();
    let side = Vec3::new(-to.z, 0.0, to.x) * st.side;
    let step = DETOUR_STEP * st.tries as f32;
    let d = pos + (side - to * 0.5) * step;
    st.detour = Some((time + step / DETOUR_SPEED, d));
    info!("autopilot stuck at {pos:.0} heading for {goal:.0}; detour to {d:.0}");
    Some(d)
}

/// The ship a `Tow...` task asks the player to tow: the one the task name ends with, else the named ship its text mentions (mission 4's
/// "Tow tender to safety" reads "Tow the RLS Bachanalia to the Rally Point"). A task whose text alone starts with "Tow" counts
/// too: mission 4's "MO4 free stuck sloop" reads "Tow the RLS Yorkshire Clear of the Island it has Run Aground On.". The text may
/// misspell the name (mission 4's "Tow the RLS Indominable ..." for the RLS Indomitable), so the first six letters of the name's last
/// word are enough.
fn task_towee<'a>(name: &str, text: &str, w: &'a [Unit], player: Entity) -> Option<&'a Unit> {
    let name = name.strip_prefix("Tow").filter(|n| !n.is_empty());
    if name.is_none() && !text.starts_with("Tow ") {
        return None;
    }
    let candidates = || w.iter().filter(|u| u.alive && u.e != player && !u.name.is_empty());
    let stem = |u: &&Unit| u.name.rsplit(' ').next().and_then(|w| w.get(..6)).is_some_and(|w| text.contains(w));
    name.and_then(|n| candidates().find(|u| u.name.ends_with(n))).or_else(|| candidates().find(|u| text.contains(u.name.as_str()))).or_else(|| candidates().find(stem))
}

fn autopilot_tow(sc: &Script, w: &[Unit], data: &Value, extra: &mut Extra) {
    let Some(p) = w.iter().find(|u| u.primary && u.alive) else { return };
    if sc.nis || !extra.towing_player.is_empty() || !extra.docking_player.is_empty() || sc.tows().iter().any(|t| t.0 == p.e) {
        return;
    }
    if let Some(towee) = live_tasks(sc).find_map(|(name, text)| task_towee(name, text, w, p.e)) {
        extra.dock.write(DockMsg::TowStart { tower: p.e, towee: towee.e });
        return;
    }
    // Otherwise a visible ship an unfired rule waits for the player to tow (mission 11's SS Harvester at the black hole), once the
    // objective point is reached or there is none: like `wants`, it never outranks the point. Mission 11's tow rule has no gate, and
    // sailing for the Harvester straight after Cydonia skipped the pirate trap that starts the ambush.
    if objective_at(sc, data).is_some_and(|at| at.distance(p.pos) > POINT_REACHED) {
        return;
    }
    let towee = sc
        .wants(w)
        .into_iter()
        .filter_map(|x| match x {
            Want::Tow(e) => w.iter().find(|u| u.e == e && u.visible),
            _ => None,
        })
        .nearest_to(p.pos, |u| u.pos);
    if let Some(towee) = towee {
        extra.dock.write(DockMsg::TowStart { tower: p.e, towee: towee.e });
    }
}

/// `--script mission`: for any active task named `Dock...` (mission 2's camps), once the player is near the task's objective point
/// (the point carries the task's name), orders the dock with the base nearest that point, as a click on it would. Mission 1's
/// tender has its own hook above.
fn autopilot_dock(sc: &Script, w: &[Unit], data: &Value, extra: &mut Extra) {
    const NEAR: f32 = 600.0;
    const BASE_RANGE: f32 = 400.0;
    let Some(p) = w.iter().find(|u| u.primary && u.alive) else { return };
    if !extra.docking_player.is_empty() || sc.nis || sc.task_active("Dock With Tender") {
        return;
    }
    for (task, _) in live_tasks(sc).filter(|(name, text)| is_dock_task(name, text)) {
        // A task whose objective point carries its name (mission 2's camps): the base nearest that point.
        let Some(at) = data["points"].as_array().and_then(|a| a.iter().find(|x| x["Name"] == task)).map(|x| game_to_bevy(&x["Position"])) else { continue };
        if at.distance(p.pos) > NEAR {
            continue;
        }
        let base = extra.bases.iter().filter(|(_, _, tf, _)| tf.translation.distance(at) < BASE_RANGE).nearest_to(at, |b| b.2.translation);
        if let Some((dockee, ..)) = base {
            extra.dock.write(DockMsg::Dock { docker: p.e, dockee });
            return;
        }
    }
    // Otherwise whatever an unfired rule waits for the player to dock with, once the player is near it: while a task says to dock, or
    // when the target sits at the objective point (mission 5's "Deliver Supplies to Alamein" is a dock at Alamein).
    let point = objective_at(sc, data);
    if let Some((dockee, at)) = dock_target(sc, w, p.pos).filter(|(_, at)| at.distance(p.pos) < NEAR)
        && (live_tasks(sc).any(|(name, text)| is_dock_task(name, text)) || point.is_some_and(|q| q.distance(at) < BASE_RANGE))
    {
        extra.dock.write(DockMsg::Dock { docker: p.e, dockee });
    }
}

/// The nearest of the rules' dock targets (`Script::dock_targets`) and where it is.
fn dock_target(sc: &Script, w: &[Unit], from: Vec3) -> Option<(Entity, Vec3)> {
    sc.dock_targets(w).into_iter().filter_map(|e| w.iter().find(|u| u.e == e && u.alive).map(|u| (e, u.pos))).nearest_to(from, |t| t.1)
}

/// `--script mission`: follows the objective point, then closes on the nearest hostile and targets it (smoke test of the rules).
fn autopilot(
    sc: &Script,
    w: &[Unit],
    data: &Value,
    rocks: &Query<(Entity, &Transform, &Asteroid), (Without<Ship>, Without<crate::environment::SpaceAnimal>)>,
    bases: &[(Entity, Vec3, Vec3)],
    lifeboats: &[(Vec3, &str)],
    ships: &mut Query<RuleShip>,
    target: &mut Target,
    mortars: &[Mortar],
    sight: &Sight,
    lib: &Library,
    st: &mut State,
) {
    /// Distance the dev autopilot stops from a live gun tower, bow on it (PROVISIONAL; the retail test fires from 100 units).
    const TOWER_HOLD: f32 = 110.0;
    /// Closest the autopilot lets itself creep to a gun tower before backing out (PROVISIONAL).
    const TOWER_MIN: f32 = 70.0;
    if sc.nis || sc.ended.is_some() {
        return;
    }
    let Some(p) = w.iter().find(|u| u.primary && u.alive) else { return };
    let skipped = st.given_up.filter(|(_, until)| sc.time < *until).map(|(e, _)| e);
    // Ships only: whales count as hostile until the reprimand rule (PROVISIONAL default), and chasing them stalled the run after Objective 3.
    let foe = w.iter().filter(|u| u.alive && u.visible && sc.hostile(&u.owner, &p.owner) && ships.contains(u.e) && Some(u.e) != skipped).nearest_to(p.pos, |a| a.pos);
    // An enemy towing a friendly ship away (mission 10's Plunder takes the convoy's lead ship) comes first, wherever it is: the convoy
    // waits until the tow breaks. Only once it is visible: mission 1's hidden Pirate Schooner tows the tender in distress from the start,
    // and chasing it then pulls the player away from the fleet before the opening is over.
    let kidnapper = sc.tows().iter().find_map(|&(tower, towee)| {
        let (t, v) = (w.iter().find(|u| u.e == tower)?, w.iter().find(|u| u.e == towee)?);
        (t.alive && t.visible && sc.hostile(&t.owner, &p.owner) && !sc.hostile(&v.owner, &p.owner)).then_some(t)
    });
    // A task to defend what sits at the objective point (mission 12's "Defend Her Majesty Aboard Parliament"): the enemy closest to that
    // point comes before whatever attacks the player, or the boarders capture it while the bot duels submarines.
    let raider = objective_at(sc, data).filter(|_| live_tasks(sc).any(|(_, text)| defend_task(text))).and_then(|at| {
        w.iter().filter(|u| u.alive && u.visible && sc.hostile(&u.owner, &p.owner) && ships.contains(u.e)).nearest_to(at, |u| u.pos).filter(|u| u.pos.distance(at) < DEFEND_RADIUS)
    });
    // What the unfired rules wait for (`Script::wants`): a volume to enter or a unit to shoot (mission 5's blockaders) is where to sail
    // once the objective point is reached or there is none (mission 4's and 8's searches). It never outranks the point: optional
    // rules (mission 1's whales) would pull the bot off its course.
    let wants = sc.wants(w);
    let wanted_hit = wants
        .iter()
        .filter_map(|x| match x {
            Want::Hit(e) => w.iter().find(|u| u.e == *e),
            _ => None,
        })
        .nearest_to(p.pos, |u| u.pos);
    let wanted_at = wants
        .iter()
        .filter_map(|x| match x {
            Want::Reach(at) => Some(*at),
            _ => None,
        })
        .chain(wanted_hit.map(|u| u.pos))
        .nearest_to(p.pos, |a| *a);
    // A shell the rules want landed in a volume (mission 9's Dark Matter): close to within the mortar's reach, then fire it at the
    // centroid as a click with the lob cursor would. Gunnery drops the shot once fired; the next follows until the rule fires.
    // A mount whose arc covers the point fires; with none, the ship turns its bow on it (an immobile ship may never manage).
    let range = mortars.iter().map(|m| m.range).fold(0.0, f32::max);
    let covering = |at: Vec3| {
        mortars
            .iter()
            .find(|m| {
                let local = m.rot.inverse() * (at - p.pos).with_y(0.0);
                at.distance(p.pos) < m.range && crate::geom::arc_covers(local, m.arc)
            })
            .map(|m| m.bank)
    };
    let lob_points: Vec<Vec3> = wants
        .iter()
        .filter_map(|x| match x {
            Want::Lob(at) => Some(*at),
            _ => None,
        })
        .filter(|_| !fleeing(sc) && !mortars.is_empty())
        .collect();
    // The first point (the nearest is listed first) a mount covers, else the nearest one to sail or turn for.
    let lob = lob_points.iter().find_map(|at| covering(*at).map(|bank| (*at, range, Some(bank)))).or_else(|| lob_points.first().map(|at| (*at, range, None)));
    if let Some((at, _, Some(bank))) = lob
        && target.2.shot.is_none()
    {
        target.2.shot = Some((bank, at));
    }
    let kidnapper = kidnapper.or(raider);
    // Hostile bases (mission 2's island gun towers) must be shot down before they can be docked.
    let tower = w
        .iter()
        .filter(|u| u.alive && sc.hostile(&u.owner, &p.owner))
        .filter_map(|u| bases.iter().find(|b| b.0 == u.e).copied())
        .filter(|(_, at, _)| at.distance(p.pos) < 900.0)
        .min_by(|a, b| a.1.distance(p.pos).total_cmp(&b.1.distance(p.pos)));
    target.1 = None; // no click point unless a tower is the target (set below)
    let dock = sc.task_active("Dock With Tender");
    let shoot_rocks = sc.task_active("Destroy Asteroids");
    let rock = rocks.iter().filter(|(_, _, a)| a.group == "Asteroid Belt" && a.hp > 0.0).nearest_to(p.pos, |a| a.1.translation);
    let mut face: Option<f32> = None; // hold position with the bow on this heading (a gun tower in reach)
    // A task that says to run (mission 3's "Take Cover in the Asteroid Field", "Avoid the Pirate Trap"): sail for the objective point and
    // leave the enemy alone. The player cannot sink under PROCYON_AUTOINVULN, so fighting there never ends and the escorts die.
    let flee = fleeing(sc);
    let foe = foe.filter(|_| !flee);
    let tower = tower.filter(|_| !flee);
    // A tower or gate the island hides from here, with the nearest open-water spot that sees it.
    let tower_spot = tower.filter(|t| !sight.clear(p.pos + Vec3::Y * GUN_HEIGHT, t.1)).and_then(|t| sight.firing_spot(t.1, p.pos, TOWER_HOLD - 15.0).map(|s| (t, s)));
    // What the bot is doing this frame, logged when it changes.
    let intent;
    let goal = if let (true, Some((e, tf, _))) = (shoot_rocks, rock.filter(|r| r.1.translation.distance(p.pos) < 400.0)) {
        intent = "shoot a rock";
        target.0 = Some(e);
        Some(tf.translation)
    } else if let Some((at, range, covered)) = lob {
        intent = "mortar a volume";
        // In reach: hold; with no mount covering the point, bow on it (gunnery drops a shot outside the mount's arc).
        let d = at.distance(p.pos);
        let stopped = ships.iter().find(|s| s.primary).is_some_and(|s| s.ship.speed.abs() < 0.1);
        if covered.is_none() && (d <= range * LOB_REACH || (d < range && stopped)) {
            face = Some(crate::geom::heading_of(at - p.pos));
        }
        Some(if face.is_some() || covered.is_some() { p.pos } else { at })
    } else if let Some(from) = wants.iter().find_map(|x| match x {
        Want::Leave(at) => Some(*at),
        _ => None,
    }) {
        intent = "leave a volume";
        // Out of the volume, straight away from its centre (mission 11: dragging the galleon clear of the black hole).
        Some(p.pos + (p.pos - from).normalize_or(Vec3::X) * LEAVE_STEP)
    } else if let Some(foe) = kidnapper.filter(|_| !flee).or(foe.filter(|f| f.pos.distance(p.pos) < 700.0)) {
        intent = "fight a ship";
        target.0 = Some(foe.e);
        if fight_stalled(sc.time, foe.e, foe.damage, &mut st.fight_stall) {
            info!("autopilot fight with {} stalled; back to the objectives for {FIGHT_GIVE_UP_SECS:.0} s", foe.name);
            st.given_up = Some((foe.e, sc.time + FIGHT_GIVE_UP_SECS));
        }
        // A ship moored behind an island (mission 6's pirates round the stockade) is not shot through it: sail round to a spot that
        // sees it once close; farther out, straight at it.
        let hidden = foe.pos.distance(p.pos) < FOE_SIGHT_RANGE && !sight.clear(p.pos + Vec3::Y * GUN_HEIGHT, foe.pos + Vec3::Y * GUN_HEIGHT);
        let spot = hidden.then(|| sight.firing_spot(foe.pos + Vec3::Y * GUN_HEIGHT, p.pos, FOE_SPOT)).flatten();
        match (spot, sight.fixed_reach) {
            // A forward-fixed gun (the Hunter's beam) needs the bow on the foe for its charge and hold: a stand-off, not a charge through it.
            (None, Some(reach)) if !hidden => {
                let (go, bow_on) = forward_stand(p.pos, foe.pos, reach);
                face = bow_on;
                Some(go)
            }
            (spot, _) => Some(spot.unwrap_or(foe.pos)),
        }
    } else if let Some(((e, at, local), spot)) = tower_spot {
        intent = "shoot a base from a firing spot";
        // The tower or gate is behind the island from here: sail to the nearest open-water spot that sees it. Once there, stop and
        // turn a gun onto it: creeping forward (order 1) from the spot slid the hull along the island and the guns never bore.
        target.0 = Some(e);
        target.1 = Some(local);
        if spot.distance(p.pos) < SPOT_REACHED {
            face = Some(tower_face(crate::geom::heading_of(at - p.pos), &sight.guns));
        }
        Some(if face.is_some() { p.pos } else { spot })
    } else if let Some((e, at, local)) = tower {
        intent = "shoot a base";
        // Aim at the tower being approached, as a click on it would: without a click point the guns pick the tower nearest the
        // island centre, which can be the other one, out of the Lancer's arc or range.
        target.0 = Some(e);
        target.1 = Some(local);
        // Straight at the live tower, then hold with the gun nearest the bow on it (the bow itself for a forward gun), keeping that heading.
        // Holding creeps forward (order 1), so a ship that closes inside `TOWER_MIN` (roof too steep above, hull against the island)
        // sails back out to the hold distance before it turns bow-on again.
        let at = at.with_y(0.0);
        let off = p.pos - at;
        let d = off.length();
        let backing_out = ships.iter().find(|s| s.primary).is_some_and(|s| !s.ship.waypoints.is_empty());
        // Up to SPOT_REACHED beyond the hold distance counts: a hull pinned on the island just outside it never closed the gap.
        if (TOWER_MIN..=TOWER_HOLD + SPOT_REACHED).contains(&d) && (!backing_out || d >= TOWER_HOLD - 15.0) {
            // Heading 0 faces -Z, rotating about +Y; turned so a gun that can hit bases bears.
            face = Some(tower_face(crate::geom::heading_of(at - p.pos), &sight.guns));
            // A hold that lands no hit (hull pinned on the island with the tower out of the gun's reach) moves round the tower.
            let damage = w.iter().find(|u| u.e == e).map_or(0.0, |u| u.damage);
            if hold_stalled(sc.time, damage, HOLD_STALL_SECS, &mut st.tower_stall) {
                let round = Quat::from_rotation_y(TOWER_ROUND) * off.normalize_or(Vec3::X);
                start_detour(sc.time, at + round * TOWER_HOLD * 1.3, &mut st.stuck);
            }
        }
        Some(if face.is_some() { p.pos } else { at + off.normalize_or(Vec3::X) * TOWER_HOLD })
    } else if let Some((at, _)) = lifeboats.iter().filter(|b| sc.hostile(b.1, &p.owner) && b.0.distance(p.pos) < 1500.0).nearest_to(p.pos, |b| b.0) {
        intent = "collect a lifeboat";
        Some(*at) // touching an enemy lifeboat collects it (mission 2's PickUpLifeboats counts it as a capture)
    } else if dock {
        intent = "dock with the tender";
        w.iter().find(|u| u.name == "RLS Bounty").map(|u| u.pos)
    } else {
        intent = "objective point, then what the rules wait for";
        // No objective point (mission 8's "Dock with Mining Camp"): sail for what the rules wait for the player to dock with.
        // An objective point already reached that nothing answers (mission 5's "Dock @ Elzrand" waits for a warning shot) gives way
        // to what the rules want.
        objective_at(sc, data)
            .filter(|at| at.distance(p.pos) > POINT_REACHED || wanted_at.is_none())
            .or_else(|| live_tasks(sc).any(|(name, text)| is_dock_task(name, text)).then(|| dock_target(sc, w, p.pos).map(|t| t.1)).flatten())
            .or(wanted_at)
            // Still nowhere to go (mission 10's "Defend Merchant Fleet"): stay with the nearest friendly ship outside the player's fleet.
            // Only once the ship is idle: a course the rules gave (mission 1's "Player Ordered Around Archipelago" path) wins.
            .or_else(|| {
                let idle = ships.iter().find(|s| s.primary).is_some_and(|s| s.ship.waypoints.is_empty());
                w.iter()
                    .filter(|_| idle)
                    .filter(|u| u.alive && u.visible && u.owner != p.owner && !sc.hostile(&u.owner, &p.owner) && ships.contains(u.e))
                    .nearest_to(p.pos, |u| u.pos)
                    .filter(|u| u.pos.distance(p.pos) < 2000.0)
                    .map(|u| u.pos)
            })
    };
    // Sailing for a unit the rules want shot (the fallback below the objective point): it is the target as well.
    if let (Some(g), Some(u)) = (goal, wanted_hit)
        && g == u.pos
    {
        target.0 = Some(u.e);
    }
    if std::mem::replace(&mut st.intent, intent) != intent {
        info!("autopilot intent: {intent} (target {:?}, goal {:.0?})", target.0.and_then(|e| w.iter().find(|u| u.e == e)).map(|u| u.name.as_str()), goal);
    }
    // Once a game minute: what the bot is after, for reading a stalled autoplay log.
    let minute = (sc.time / 60.0) as u32;
    if std::mem::replace(&mut st.minute, minute) != minute {
        let helm = ships
            .iter()
            .find(|s| s.primary)
            .map(|s| (s.ship.order, s.ship.waypoints.first().map(|w| w.round()), s.ship.throttle, s.ship.speed, s.ship.cap, s.ship.heading, face, mortars.len(), target.2.shot));
        let target_damage = target.0.and_then(|e| w.iter().find(|u| u.e == e)).map(|u| (u.name.as_str(), u.damage));
        info!(
            "autopilot t={:.0} pos={:.0} goal={:.0?} target={:?} target_name_damage={:?} helm(order,wp,throttle,speed,cap,heading,face,mortar,shot)={:?} wants={:?}",
            sc.time,
            p.pos,
            goal,
            target.0,
            target_damage,
            helm,
            (wants.len(), &wants[..wants.len().min(6)])
        );
    }
    // Dev shortcut for end-to-end runs: PROCYON_AUTOKILL=1 sinks the pirate once the player is close.
    if std::env::var_os("PROCYON_AUTOKILL").is_some()
        && let Some(wr) = w.iter().find(|u| u.name == "Warrior" && u.alive && u.visible && u.pos.distance(p.pos) < 250.0 && player_hits(sc, u.e) >= 3)
        && let Ok(mut x) = ships.get_mut(wr.e)
    {
        x.health.core = 0.0;
    }
    // Dev switch for unattended runs (tools/autoplay.py): PROCYON_AUTOINVULN=1 keeps the player's fleet (every ship the player owns) from
    // taking damage, so the bot survives mission 2's island towers and mission 3's escort outlives the chase, and the later rules get
    // exercised. Re-applied every tick, overriding the rules' own vulnerability changes for those ships; a "lost" outcome then only
    // comes from rules that do not need a player ship to sink.
    if std::env::var_os("PROCYON_AUTOINVULN").is_some() {
        for mut s in ships.iter_mut().filter(|s| !s.boat && s.ship.side == sc.alliances.side_or_neutral(&p.owner)) {
            s.mission.invuln = 1.0;
        }
    }
    // Round the islands rather than into them (a human plans their own route; the original has no planner for ships).
    let hull = ships.iter().find(|s| s.primary).map_or(10.0, |s| lib.classes[s.ship.class].radius) + HULL_MARGIN;
    let unrouted = goal;
    let goal = if face.is_none() { goal.map(|g| route(st, &sight.land, hull, p.pos, g)) } else { goal };
    let before = st.stuck.as_ref().and_then(|s| s.detour.map(|d| d.1));
    let detour = unstick(sc.time, p.pos, goal.filter(|_| face.is_none()), &mut st.stuck);
    if let (Some(_), Some(g)) = (detour.filter(|d| Some(*d) != before), goal) {
        wedged(st, p.pos, g);
    }
    if detour.is_some() {
        face = None;
    }
    let goal = detour.or(goal);
    if let Some(mut s) = ships.iter_mut().find(|s| s.primary)
        && let Some(g) = goal
    {
        if let Some(h) = face {
            s.ship.waypoints.clear();
            s.ship.goal = Some(h);
            s.ship.order = EngineOrder::Slow;
            s.ship.throttle = None;
        } else if g.distance(p.pos) > 60.0 || unrouted.is_some_and(|u| u.distance(p.pos) > 60.0) || foe.is_none() {
            // Near the goal itself (not a route point on the way, mission 6's shore) the bot creeps instead (order 1).
            s.ship.set_course(p.pos, [g]);
            // Emergency Speed while the goal is far (a human's "+"; the computer captains run in at it too), Ahead Full for the last stretch
            // so the slower Emergency turn does not overshoot it.
            s.ship.order = if unrouted.is_some_and(|u| u.distance(p.pos) > EMERGENCY_DIST) { EngineOrder::Emergency } else { EngineOrder::Full };
            s.ship.goal = None;
            s.ship.throttle = None; // a move order releases a manual throttle (the opening NIS leaves it at 0)
        } else {
            s.ship.waypoints.clear();
            s.ship.order = EngineOrder::Slow;
        }
    }
}

#[cfg(test)]
mod tests;
