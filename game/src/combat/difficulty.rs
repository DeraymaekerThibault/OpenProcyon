//! The difficulty factor on damage (docs/re/movement.md "Difficulty"), one rule for every damage path: shells, beams, blasts, fires,
//! rams, strikes and the rules' damage, on ships and islands alike (#950). Every hit is scaled by owners only: x incoming when the struck
//! object belongs to a human player, else x outgoing when the attacker does (a shot carries its gun's owner, a base's guns their base's
//! owner: no exception for bases); a hit with no attacker (fire, strikes, scripted damage) is scaled only through the victim. A networked
//! match takes no factor at all, as in the original.
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;

use crate::Side;

/// Damage factor on a human player's own ships per difficulty (Easy, Normal, Hard). Measured on retail (1-vs-1 skirmishes).
pub const INCOMING_BY_DIFFICULTY: [f32; 3] = [0.25, 0.5, 1.0];
/// Damage factor of a human player's hits on other ships per difficulty (Easy, Normal, Hard). Measured on retail.
pub const OUTGOING_BY_DIFFICULTY: [f32; 3] = [3.0, 2.0, 1.0];

/// The factor of one hit. `level`: 0 Easy, 1 Normal, 2 Hard. `networked`: the original skips the factor in a networked game.
/// PROVISIONAL: computer-vs-computer, allied and hostile-base-on-player hits are not measured (x1 and the incoming factor here); the
/// factor on hits on and by bases is read from the hit routine, not measured (#950).
pub fn factor(level: u8, networked: bool, attacker_human: bool, victim_human: bool) -> f32 {
    let d = level.min(2) as usize;
    if networked {
        1.0
    } else if victim_human {
        INCOMING_BY_DIFFICULTY[d]
    } else if attacker_human {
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
    /// A match (`Players::is_match`, more than one human player).
    pub fn networked(&self) -> bool {
        self.players.is_some_and(|p| p.is_match())
    }
    /// Whether a ship of owner `side` belongs to a human player (`commands::Players`). Without a players table (unit tests, a battle
    /// before setup) `ship::is_human_ship`'s fallback decides.
    pub fn human(&self, member: Option<&crate::ship::FleetMember>, side: Side) -> bool {
        match self.players {
            Some(p) => p.human_side(side),
            None => crate::ship::is_human_ship(side, member, None, self.fleets),
        }
    }
    /// The factor of a hit by an attacker (`Some(human)`; `None`: no attacker) on a victim (`victim_human`).
    pub fn scale(&self, attacker_human: Option<bool>, victim_human: bool) -> f32 {
        factor(self.level, self.networked(), attacker_human.unwrap_or(false), victim_human)
    }
}

/// The difficulty factor for systems that deal damage: looks the attacker's and the victim's owners up by entity.
#[derive(SystemParam)]
pub struct DamageScale<'w, 's> {
    difficulty: Res<'w, crate::scenario::Difficulty>,
    players: Option<Res<'w, crate::commands::Players>>,
    fleets: Option<Res<'w, crate::ship::Fleets>>,
    members: Query<'w, 's, &'static crate::ship::FleetMember>,
}

impl DamageScale<'_, '_> {
    pub fn factors(&self) -> Factors<'_> {
        Factors::new(self.difficulty.0, self.players.as_deref(), self.fleets.as_deref())
    }
    /// Whether `e` (on `side`) belongs to a human player.
    pub fn human(&self, e: Entity, side: Side) -> bool {
        self.factors().human(self.members.get(e).ok(), side)
    }
    /// The factor of a hit by `attacker` (entity and owner's side; `None`: no attacker) on `victim` (entity and owner's side; `None`:
    /// a dragon).
    pub fn of(&self, attacker: Option<(Entity, Side)>, victim: Option<(Entity, Side)>) -> f32 {
        let attacker = attacker.map(|(e, s)| self.human(e, s));
        self.factors().scale(attacker, victim.is_some_and(|(e, s)| self.human(e, s)))
    }
}
