//! A ship's single current order (#288 "the original's helm"): a player's command, a rule action and the computer captain set it the
//! same way, by pushing a new order, which replaces the old one; there is no precedence list. With no order the computer captain's
//! chooser picks what the ship does (`ship::ai`). The routines that carry an order out still live with their owners (the fleet's
//! followers in `ship::fleet_follow`, the scripted layer in `rules::systems::mission_ai`, the attack in `ship::ai`).
//!
//! Not in the slot yet (#288 step 2, later parts): the command ship's own course (its `Ship::waypoints`), the dock, tow, grapple and
//! board routines (their components, `ship::CaptainBusy`), the hold (`ship::HoldPosition`, which gates path following and is no
//! order), and the path end's halt (`MissionShip::stop_at_end`).

use bevy::prelude::*;

/// The order a ship is carrying out. Every ship has one (`Ship` requires it); `None` leaves the ship to its captain's chooser.
#[derive(Component, Clone, PartialEq, Debug, Default)]
pub enum Order {
    #[default]
    None,
    /// A player's move order to a captain of the human's fleet: it sails to the point, clamped to its border zone when the order was
    /// given (`commands.rs`), and stops there (`ship::fleet_follow`).
    Move(Vec3),
    /// A script's path (`Group to follow path`, `rules::systems::mission_ai::follow_path`): the ship's course holds its points; `looping`
    /// is the whole clamped path, which restarts once the course runs out. A path to its end has none (`MissionShip::stop_at_end`
    /// halts it at the last point).
    Path { looping: Option<Vec<Vec3>> },
    /// Not retail: a standing `OP Follow Group` order (`rules::systems::mission_ai` keeps the station).
    Follow(crate::rules::FollowOrder),
    /// A script's attack order ('GroupA to attack GroupB'): the nearest ship of the groups, else the nearest of their rocks, is the
    /// ship's ordered target (`MissionShip::ordered`). `ram` ('GroupA to Ram GroupB'): it is flown bow-on at emergency speed.
    Attack { groups: Vec<String>, ram: bool },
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
