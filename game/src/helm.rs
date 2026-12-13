//! The helm (#288 "the original's helm"): a ship's single current order and the one system that steers it.
//!
//! A player's command, a rule action and the computer captain set the order the same way, by pushing a new one, which replaces the
//! old; there is no precedence list. One system, `steer` (`helm/steer.rs`), turns the current order, or with none the computer
//! captain's choice at its think (`Choice`, from `ship::ai`), into the ship's course, heading goal, engine order and throttle
//! (`Ship::waypoints`, `goal`, `order`, `throttle`). The dock, tow and grapple routines steer their ship, and the rules' teleport,
//! NIS, clear and abandon actions halt ships, through the helm's movement interface (`sail`, `halt`, ...), where and when they run.
//! Writes outside the helm: the player's commands (the speed buttons, Stop and Hold, the fleet's formations) and 'Set Group Throttle
//! Percent' set the throttle or the engine order, boarding's own routines steer their ship, and the waypoint follower and the
//! collision avoider work the course (the whole list: `STEERS_OK` in `tests/test_layers.py`).
//!
//! The dock, tow, grapple and board orders are orders like the others (step 2d): starting the routine (its component: `docking::Docker`,
//! `docking::Tower`, `boarding::GrappleOrder`, an ordered `boarding::Boarding`) pushes the order, the routine's end ends it, and a new
//! order pushed over it ends the routine, with its side effects, the next time the routine runs (`docking::routine`,
//! `docking::tow_routine`, `boarding::grapple::grapple_orders`). The hold (`ship::HoldPosition`) is no order: it gates path following.

use bevy::prelude::*;

/// The order a ship is carrying out. Every ship has one (`Ship` requires it); `None` leaves the ship to its captain's chooser.
#[derive(Component, Clone, PartialEq, Debug, Default)]
pub enum Order {
    #[default]
    None,
    /// A player's move order to a captain of the human's fleet: it sails to the point, clamped to its border zone when the order was
    /// given (`commands.rs`), and stops there (the helm's formation routine).
    Move(Vec3),
    /// The human's own course for their command ship (a move click, an appended one, a plotted course: `course`): the ship's course
    /// holds its points, clamped as they were given, and it sails on past the last one at the same order and speed.
    Course,
    /// A script's path (`Group to follow path`, `rules::systems::mission_ai::follow_path`): the ship's course holds its points; `looping`
    /// is the whole clamped path, which restarts once the course runs out. A path to its end has none (`Helmsman::stop_at_end`
    /// halts it at the last point, which ends the order: the captain's chooser has the ship again at its next think, #288).
    Path { looping: Option<Vec<Vec3>> },
    /// Not retail: a standing `OP Follow Group` order (`rules::systems::mission_ai` picks the leader, the helm keeps the station).
    Follow(crate::rules::FollowOrder),
    /// A script's attack order ('GroupA to attack GroupB'): the nearest ship of the groups, else the nearest of their rocks, is the
    /// ship's ordered target (`MissionShip::ordered`). `ram` ('GroupA to Ram GroupB'): it is flown bow-on at emergency speed.
    Attack { groups: Vec<String>, ram: bool },
    /// Dock with the ship or base (`docking::Docker` is the routine).
    Dock(Entity),
    /// Tow the ship: sail for it until the tow link is made (`docking::Tower`).
    Tow(Entity),
    /// Grapple the ship: close to harpoon range and fire (`boarding::GrappleOrder`).
    Grapple(Entity),
    /// Board the ship: the fight a player or a rule ordered (`boarding::Boarding`). A computer captain's own grapple-and-board starts a
    /// fight without an order (docs/re/boarding.md §5).
    Board(Entity),
}

impl Order {
    /// A new order: it replaces the current one, whatever that was.
    pub fn push(&mut self, order: Order) {
        if *self != order {
            *self = order;
        }
    }

    /// A script's attack (`ram`: ram) order on `group`. PROVISIONAL: a ship already under an attack order takes the group as one more
    /// (and keeps ramming if it rammed), as the scripted orders did before they shared one slot (#288); the original's attack order names
    /// one target group.
    pub fn attack(&mut self, group: &str, ram: bool) {
        match self {
            Order::Attack { groups, ram: rams } => {
                if !groups.iter().any(|g| g == group) {
                    groups.push(group.to_string());
                }
                *rams |= ram;
            }
            _ => *self = Order::Attack { groups: vec![group.to_string()], ram },
        }
    }

    /// Ends the order if `kind` says it is one of the kinds to end (for the commands that end only some orders, such as the hold).
    pub fn end_if(&mut self, kind: impl FnOnce(&Order) -> bool) {
        if kind(self) {
            *self = Order::None;
        }
    }

    /// Ends a move order (a captain's destination); any other order stands.
    pub fn end_move(&mut self) {
        self.end_if(|o| matches!(o, Order::Move(_)));
    }

    /// Ends an attack order; any other order stands.
    pub fn end_attack(&mut self) {
        self.end_if(|o| matches!(o, Order::Attack { .. }));
    }

    /// The point of a move order.
    pub fn destination(&self) -> Option<Vec3> {
        match self {
            Order::Move(p) => Some(*p),
            _ => None,
        }
    }

    /// The whole path of a looping path order.
    pub fn looping(&self) -> Option<&Vec<Vec3>> {
        match self {
            Order::Path { looping } => looping.as_ref(),
            _ => None,
        }
    }

    /// A follow order.
    pub fn follow(&self) -> Option<&crate::rules::FollowOrder> {
        match self {
            Order::Follow(f) => Some(f),
            _ => None,
        }
    }

    /// The groups an attack order names (none for any other order).
    pub fn groups(&self) -> &[String] {
        match self {
            Order::Attack { groups, .. } => groups,
            _ => &[],
        }
    }

    /// An attack order that rams.
    pub fn rams(&self) -> bool {
        matches!(self, Order::Attack { ram: true, .. })
    }

    /// The ship or base a dock, tow, grapple or board order names: the ship's target while the order lasts (`ship::ai`).
    pub fn routine(&self) -> Option<Entity> {
        match self {
            Order::Dock(e) | Order::Tow(e) | Order::Grapple(e) | Order::Board(e) => Some(*e),
            _ => None,
        }
    }
}

/// A routine's component was inserted on `e`: its order is pushed (the hooks of `docking::Docker`, `docking::Tower`,
/// `boarding::GrappleOrder` and `boarding::Boarding`).
pub(crate) fn routine_started(world: &mut bevy::ecs::world::DeferredWorld, e: Entity, order: Order) {
    if let Some(mut o) = world.get_mut::<Order>(e) {
        o.push(order);
    }
}

/// A routine's component left `e` or was replaced (the routine ended, a new order ended it, or another routine of the same kind took
/// its place: the `on_discard` hooks): its order ends, if it is still the order.
pub(crate) fn routine_ended(world: &mut bevy::ecs::world::DeferredWorld, e: Entity, order: &Order) {
    if let Some(mut o) = world.get_mut::<Order>(e)
        && *o == *order
    {
        *o = Order::None;
    }
}

/// What the helm keeps for one ship between ticks, besides its order. Every ship has one (`Ship` requires it).
#[derive(Component, Clone, PartialEq, Debug, Default)]
pub struct Helmsman {
    /// Halt once the course runs out instead of sailing on (docs/re/movement.md "Path end behaviour"): a script's path to its end
    /// (`Group to follow path`), or a computer captain's chase, which then waits for orders at its last point.
    pub stop_at_end: bool,
    /// The course it was on when a tow took it; it sails on from there once the tow ends.
    pub towed_course: Option<Vec<Vec3>>,
    /// The computer captain's choice at its think this tick (`ship::ai`), taken by `steer` the same tick.
    pub choice: Option<Choice>,
    /// The end of the course the computer captain last set itself (an attack or explore course): a course that ends elsewhere is a
    /// script's or the player's path, and one that ends there is the captain's own (`ship::Course::attack`).
    pub own_course: Option<Vec3>,
}

/// What a computer captain decided at a think, for the routine its chooser runs (`steer`): attack its target, explore, keep a path
/// or stop. The target itself is the ship's `ship::TargetSlot`.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Choice {
    /// The chooser's routine steers the ship: false under a follow order, whose station the helm keeps instead, and under a path
    /// order, which the helm keeps the ship to (the chooser only fills an empty order, #288).
    pub steers: bool,
    /// It holds a target.
    pub target: bool,
    /// Where the target is, when it holds one: what the attack routine steers for.
    pub foe: Option<Foe>,
    /// Its stance is Persistent: on a path it keeps to the path and fires at its target without turning to it.
    pub persistent: bool,
    /// With no target it explores the map (an Aggressive computer ship with no order that names a target).
    pub explores: bool,
    /// The script's ram order names its target.
    pub ram: bool,
}

/// A captain's target as its attack routine reads it: position, radius, whether it is a base, and the aim point.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Foe {
    pub pos: Vec3,
    pub radius: f32,
    pub base: bool,
    pub aim: Vec3,
}

/// The human's course for their command ship (`Order::Course`) from `pos`: a move click (`append`: added after the course it has,
/// else replacing it) or a plotted course. Each point is clamped to the ship's border zone as it is given (`Ship::set_course`,
/// `Ship::add_waypoint`); a stopped ship sails at Ahead Full, as in the original. Returns the last point stored. `release` false
/// (a course plotted and closed with Enter): a dock, tow, grapple or board order stands, as Enter never ended one (`commands::Kind::Course`).
pub fn course(ship: &mut crate::Ship, order: &mut Order, pos: Vec3, points: &[Vec3], append: bool, release: bool) -> Option<Vec3> {
    if release || order.routine().is_none() {
        order.push(Order::Course);
    }
    if append {
        for p in points {
            let end = ship.waypoints.len();
            ship.add_waypoint(pos, end, *p);
        }
    } else {
        ship.set_course(pos, points.iter().copied());
    }
    if ship.order == crate::EngineOrder::Stop || ship.throttle == Some(0.0) {
        ship.throttle = None;
        ship.order = crate::EngineOrder::Full;
    }
    ship.waypoints.last().copied()
}

/// Backspace's cancel: the course ends (a captain's also stops); an order to a captain ends with it (`commands.rs`).
pub fn cancel_course(ship: &mut crate::Ship, order: &mut Order, captain: bool) {
    ship.waypoints.clear();
    order.end_if(|o| matches!(o, Order::Course));
    if captain {
        ship.order = crate::EngineOrder::Stop;
    }
}

/// A script's path order (`Group to follow path`, `rules::systems::mission_ai::follow_path`) for a ship at `pos`: its course is the
/// path, each point clamped to its border zone as it is given, from the point nearest the ship when `closest`; it sails at Ahead
/// Full at its own speed (a manual throttle ends) and, unless `looping` (the whole clamped path, restarted once the course runs out),
/// halts at the path's end.
pub fn path(ship: &mut crate::Ship, helmsman: &mut Helmsman, order: &mut Order, pos: Vec3, points: &[Vec3], closest: bool, looping: bool) {
    let full: Vec<Vec3> = points.iter().map(|p| ship.zone.clamp(pos, *p)).collect();
    let from = if closest { crate::nearest(0..full.len(), pos, |i| full[*i]).unwrap_or(0) } else { 0 };
    ship.throttle = None;
    sail(ship, full[from..].to_vec(), crate::EngineOrder::Full);
    // Started past the first point, the point it starts at is a middle point: the line through it needs the one before (`ship::reached`).
    ship.taken = from.checked_sub(1).map(|b| (full[b], full[from]));
    helmsman.stop_at_end = !looping;
    order.push(Order::Path { looping: looping.then_some(full) });
}

// The ship's movement interface (#288 "only the current routine writes rudder and throttle, through the ship's one movement
// interface"): the routines that steer outside `steer` (the dock, tow and grapple routines) and the rules' halts (teleport, the
// opening NIS, Clear, abandon) write a ship's course, heading goal, engine order and throttle only through these, where and when they
// run (docking's final glide halts through it too). Boarding's own routines are the exception; the player's speed buttons and 'Set
// Group Throttle Percent' set the throttle (`Ship::set_throttle`). `STEERS_OK` in `tests/test_layers.py` lists who else writes.

/// Sails for `course` as it is (a routine's own leg, or points clamped when they were given) at `order`, with no heading goal.
pub fn sail(ship: &mut crate::Ship, course: Vec<Vec3>, order: crate::EngineOrder) {
    ship.waypoints = course;
    ship.goal = None;
    ship.order = order;
}

/// Sails from `pos` for `points`, each clamped to the ship's border zone as it is given (`Ship::set_course`), at `order`, with no
/// heading goal.
pub fn sail_from(ship: &mut crate::Ship, pos: Vec3, points: impl IntoIterator<Item = Vec3>, order: crate::EngineOrder) {
    ship.set_course(pos, points);
    ship.goal = None;
    ship.order = order;
}

/// Steers from `pos` for `point`, clamped as `sail_from`, at `order`; the heading goal stands (the grapple's approach).
pub fn steer_to(ship: &mut crate::Ship, pos: Vec3, point: Vec3, order: crate::EngineOrder) {
    ship.set_course(pos, [point]);
    ship.order = order;
}

/// Halts: the course and the heading goal end and the engines stop (the speed bleeds off on its own); the throttle stands. The Hold
/// and Stop orders' effect on the controls too (a held ship does not steer or follow a path: `ship::HoldPosition`).
pub fn halt(ship: &mut crate::Ship) {
    ship.waypoints.clear();
    ship.goal = None;
    ship.order = crate::EngineOrder::Stop;
}

/// All Stop: the engines stop; the course and the heading goal stand.
pub fn stop(ship: &mut crate::Ship) {
    ship.order = crate::EngineOrder::Stop;
}

/// The course ends; the heading goal and the engine order stand.
pub fn drop_course(ship: &mut crate::Ship) {
    ship.waypoints.clear();
}

/// Sets the throttle: a share of the top speed, or None for the engine order's own speed.
pub fn throttle(ship: &mut crate::Ship, share: Option<f32>) {
    ship.throttle = share;
}

mod steer;
pub use steer::steer;

/// Runs the helm once on `world`, keeping its state between calls (unit tests).
#[cfg(test)]
pub(crate) fn steer_now(world: &mut World) {
    world.run_system_cached(steer).unwrap();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_order_replaces_the_old_one() {
        let mut o = Order::Move(Vec3::X);
        o.push(Order::Path { looping: Some(vec![Vec3::Z]) });
        assert_eq!((o.destination(), o.looping()), (None, Some(&vec![Vec3::Z])));
        o.attack("Pirates", false);
        assert_eq!((o.looping(), o.groups()), (None, &["Pirates".to_string()][..]), "an attack order ends the path");
        o.push(Order::None);
        assert!(o.groups().is_empty());
    }

    #[test]
    fn an_attack_order_on_an_attacking_ship_adds_its_group_and_keeps_the_ram() {
        let mut o = Order::None;
        o.attack("A", true);
        o.attack("B", false);
        o.attack("A", false);
        assert_eq!(o, Order::Attack { groups: vec!["A".into(), "B".into()], ram: true });
    }

    #[test]
    fn the_humans_course_is_an_order_that_a_cancel_ends() {
        let mut ship = crate::Ship::new(0, crate::Side::Player);
        let mut o = Order::Attack { groups: vec!["A".into()], ram: false };
        assert_eq!(course(&mut ship, &mut o, Vec3::ZERO, &[Vec3::X], false, true), Some(Vec3::X));
        assert_eq!((&o, ship.order), (&Order::Course, crate::EngineOrder::Full), "it replaces the order; a stopped ship sails at Full");
        assert_eq!(course(&mut ship, &mut o, Vec3::ZERO, &[Vec3::Z], true, true), Some(Vec3::Z));
        assert_eq!(ship.waypoints, [Vec3::X, Vec3::Z], "appended");
        course(&mut ship, &mut o, Vec3::ZERO, &[Vec3::Y], false, true);
        assert_eq!(ship.waypoints, [Vec3::Y], "replaced");
        cancel_course(&mut ship, &mut o, false);
        assert_eq!((&o, ship.waypoints.len(), ship.order), (&Order::None, 0, crate::EngineOrder::Full), "the command ship keeps its speed");
    }

    #[test]
    fn the_movement_interface_writes_only_what_it_says() {
        use crate::EngineOrder::*;
        let mut ship = crate::Ship::new(0, crate::Side::Player);
        ship.goal = Some(1.0);
        steer_to(&mut ship, Vec3::ZERO, Vec3::X, Slow);
        assert_eq!((&ship.waypoints[..], ship.goal, ship.order), (&[Vec3::X][..], Some(1.0), Slow), "steer_to keeps the heading goal");
        stop(&mut ship);
        assert_eq!((ship.waypoints.len(), ship.goal, ship.order), (1, Some(1.0), Stop), "stop keeps the course and goal");
        drop_course(&mut ship);
        assert_eq!((ship.waypoints.len(), ship.goal), (0, Some(1.0)), "drop_course keeps the goal");
        sail_from(&mut ship, Vec3::ZERO, [Vec3::Z], Emergency);
        assert_eq!((&ship.waypoints[..], ship.goal, ship.order), (&[Vec3::Z][..], None, Emergency), "sailing ends the heading goal");
        throttle(&mut ship, Some(0.3));
        halt(&mut ship);
        assert_eq!((ship.waypoints.len(), ship.goal, ship.order, ship.throttle), (0, None, Stop, Some(0.3)), "halt leaves the throttle");
    }

    #[test]
    fn a_path_order_starts_at_the_nearest_point_and_keeps_the_whole_loop() {
        let mut ship = crate::Ship { throttle: Some(0.2), ..crate::Ship::new(0, crate::Side::Player) };
        let (mut helmsman, mut order) = (Helmsman::default(), Order::None);
        let points = [Vec3::new(0.0, 0.0, -100.0), Vec3::new(100.0, 0.0, 0.0), Vec3::new(0.0, 0.0, 100.0)];
        path(&mut ship, &mut helmsman, &mut order, Vec3::new(90.0, 0.0, 0.0), &points, true, true);
        assert_eq!((&ship.waypoints[..], ship.order, ship.throttle), (&points[1..], crate::EngineOrder::Full, None));
        assert_eq!((order.looping(), helmsman.stop_at_end), (Some(&points.to_vec()), false));
        path(&mut ship, &mut helmsman, &mut order, Vec3::new(90.0, 0.0, 0.0), &points, false, false);
        assert_eq!((ship.waypoints.len(), order.looping(), helmsman.stop_at_end), (3, None, true), "to its end, from its first point");
    }

    #[test]
    fn ending_one_kind_leaves_the_others() {
        let mut o = Order::Attack { groups: vec!["A".into()], ram: false };
        o.end_move();
        assert!(o.rams() || !o.groups().is_empty());
        o.end_attack();
        assert_eq!(o, Order::None);
        o.push(Order::Move(Vec3::X));
        o.end_attack();
        assert_eq!(o.destination(), Some(Vec3::X));
    }
}
