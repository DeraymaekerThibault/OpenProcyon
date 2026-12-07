//! Classic presentation: the faithful retail look (default). Views only: state, rules and input live in the shared modules
//! (`menu.rs`, `panels.rs`, `options_menu.rs`, ...). Other views live in other crates; see docs/development.md "Layers".
use bevy::prelude::*;

mod console;
pub mod crew_arms;
pub mod menu;
mod net_dialog;
pub(crate) mod report;
mod ropes;
pub mod setup;
mod ship_preview;
mod waiting;
mod widgets;
mod world_hud;

pub fn plugin(app: &mut App) {
    app.add_plugins((menu::plugin, widgets::plugin, crew_arms::plugin, ship_preview::plugin, console::plugin, world_hud::plugin, ropes::plugin)).add_plugins((
        waiting::plugin,
        net_dialog::plugin,
        report::plugin,
    ));
}
