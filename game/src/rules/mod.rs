//! Data-driven interpreter for the rule list of World/SinglePlayer/Mission01.twt (docs/re/campaign.md).
//! A rule's conditions are tested in file order up to the first false one, and its actions run when all hold; they are evaluated every
//! frame from the exported records; unsupported types are logged once and treated as false / no-op. `Script::step` is pure (no ECS) so it
//! can be tested. PROVISIONAL: formations/borders are approximated or ignored, docking is docking.rs and camera moves are smoothed guesses. Environment presentation lives in environment.rs.
pub mod battle_script;
pub mod check;
pub mod cli;
pub mod console;
mod eval;
#[cfg(test)]
mod fixtures;
pub mod refs;
mod systems;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_acts;
#[cfg(test)]
mod tests_conds;
#[cfg(test)]
mod tests_ext;

pub use battle_script::{BattleScript, map_teams};
pub use eval::*;
pub use systems::*;

/// The (name, text) of every task that is active and not yet complete: the dev autopilot (`smoke/autopilot.rs`) reads the tasks this way.
pub fn live_tasks(sc: &Script) -> impl Iterator<Item = (&str, &str)> {
    sc.tasks.iter().filter(|t| t.active && !t.complete).map(|t| (t.name.as_str(), t.text.as_str()))
}

/// How often the human's ships have hit `victim` (the dev autopilot's "someone is fighting it" test).
pub fn player_hits(sc: &Script, victim: bevy::prelude::Entity) -> u32 {
    sc.hits_by.get(&(eval::PLAYER.to_string(), victim)).copied().unwrap_or(0)
}
