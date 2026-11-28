//! The difficulty factor on damage (docs/re/movement.md "Difficulty"), one rule for every damage path: shells, beams, blasts, fires,
//! rams, strikes and the rules' damage. Every hit is scaled by owner: x incoming when the struck ship belongs to a human player, else
//! x outgoing when the attacker does (not a base's guns: measured x1); a hit with no attacker (fire, strikes, scripted damage) is
//! scaled only through the victim. A networked match takes no factor at all, as in the original.
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;

use crate::Side;

/// Damage factor on a human player's own ships per difficulty (Easy, Normal, Hard). Measured on retail (1-vs-1 skirmishes).
pub const INCOMING_BY_DIFFICULTY: [f32; 3] = [0.25, 0.5, 1.0];
/// Damage factor of a human player's hits on other ships per difficulty (Easy, Normal, Hard). Measured on retail.
pub const OUTGOING_BY_DIFFICULTY: [f32; 3] = [3.0, 2.0, 1.0];

/// The factor of one hit. `level`: 0 Easy, 1 Normal, 2 Hard. `networked`: the original skips the factor in a networked game.
/// PROVISIONAL: computer-vs-computer, allied and hostile-base-on-player hits are not measured (x1 and the incoming factor here).
pub fn factor(level: u8, networked: bool, attacker_human: bool, victim_human: bool, base: bool) -> f32 {
    let d = level.min(2) as usize;
    if networked {
        1.0
    } else if victim_human {
        INCOMING_BY_DIFFICULTY[d]
    } else if attacker_human && !base {
        OUTGOING_BY_DIFFICULTY[d]
    } else {
        1.0
    }
}

/// What the rule needs besides the hit: the battle's level and who plays. Copyable, for code that holds the ships mutably (the
/// rules' damage action).
#[derive(Clone, Copy)]
pub struct Factors<'a> {
    pub level: u8,
    players: Option<&'a crate::commands::Players>,
    fleets: Option<&'a crate::ship::Fleets>,
}

impl<'a> Factors<'a> {
    pub fn new(level: u8, players: Option<&'a crate::commands::Players>, fleets: Option<&'a crate::ship::Fleets>) -> Self {
        Self { level, players: players.filter(|p| !p.list.is_empty()), fleets }
    }
    /// A match with more than one human player. PROVISIONAL: until phase 4 has a network flag, that is the only kind of match that is
    /// networked (there is no hot seat).
    pub fn networked(&self) -> bool {
        self.players.is_some_and(|p| p.list.values().filter(|p| p.human).count() > 1)
    }
    /// Whether a ship (its mission owner, else its fleet's, on `side`) belongs to a human player (`commands::Players`). Without a
    /// players table (unit tests, a battle before setup) `ship::is_human_ship`'s fallback decides.
    pub fn human(&self, mission_owner: Option<&crate::names::Owner>, member: Option<&crate::ship::FleetMember>, side: Side) -> bool {
        match (mission_owner.or(member.map(|m| &m.0)), self.players) {
            (Some(owner), Some(p)) => p.human_owner(owner),
            _ => crate::ship::is_human_ship(side, member, self.players, self.fleets),
        }
    }
    /// The factor of a hit by an attacker (`Some(human)`; `None`: no attacker) on a victim (`victim_human`).
    pub fn scale(&self, attacker_human: Option<bool>, victim_human: bool, base: bool) -> f32 {
        factor(self.level, self.networked(), attacker_human.unwrap_or(false), victim_human, base)
    }
}

/// The difficulty factor for systems that deal damage: looks the attacker's and the victim's owners up by entity.
#[derive(SystemParam)]
pub struct DamageScale<'w, 's> {
    difficulty: Res<'w, crate::scenario::Difficulty>,
    players: Option<Res<'w, crate::commands::Players>>,
    fleets: Option<Res<'w, crate::ship::Fleets>>,
    owners: Query<'w, 's, (Option<&'static crate::campaign::MissionShip>, Option<&'static crate::ship::FleetMember>)>,
}

impl DamageScale<'_, '_> {
    pub fn factors(&self) -> Factors<'_> {
        Factors::new(self.difficulty.0, self.players.as_deref(), self.fleets.as_deref())
    }
    /// Whether `e` (on `side`) belongs to a human player.
    pub fn human(&self, e: Entity, side: Side) -> bool {
        let (ms, member) = self.owners.get(e).unwrap_or((None, None));
        self.factors().human(ms.map(|m| &m.owner), member, side)
    }
    /// The factor of a hit by `attacker` (entity and side; `None`: no attacker) on `victim` (`None`: not a ship, a dragon). `base`: the
    /// attacker is a base's gun.
    pub fn of(&self, attacker: Option<(Entity, Side)>, victim: Option<(Entity, Side)>, base: bool) -> f32 {
        let attacker = attacker.map(|(e, s)| self.human(e, s));
        self.factors().scale(attacker, victim.is_some_and(|(e, s)| self.human(e, s)), base)
    }
}
