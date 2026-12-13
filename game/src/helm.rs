//! The helm (#288 "the original's helm"): a ship's single current order and the one system that steers it.
//!
//! A player's command, a rule action and the computer captain set the order the same way, by pushing a new one, which replaces the
//! old; there is no precedence list. One system, `steer` (`helm/steer.rs`), turns the current order, or with none the computer
//! captain's choice at its think (`Choice`, from `ship::ai`), into the ship's course, heading goal, engine order and throttle
//! (`Ship::waypoints`, `goal`, `order`, `throttle`). Writes outside it: the speed buttons and 'Set Group Throttle Percent' set the
//! throttle, docking's, towing's, grappling's and boarding's own routines steer their ship, and the rules' teleport, NIS and clear
//! actions halt ships.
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
