//! Classic presentation: the faithful retail look (default). Views only: state, rules and input live in the shared modules
//! (`menu.rs`, `panels.rs`, `options_menu.rs`, ...). Other views live in other crates; see docs/development.md "Layers".
use bevy::prelude::*;

mod battle_notice;
mod boarding_bar;
mod console;
pub mod crew_arms;
pub mod menu;
mod mission_ui;
mod net_dialog;
pub mod options_menu;
pub mod panels;
mod player_names;
mod ropes;
pub mod setup;
mod ship_preview;
mod starmap;
mod waiting;
mod widgets;
mod world_hud;

pub fn plugin(app: &mut App) {
    app.add_plugins((
        menu::plugin,
        widgets::plugin,
        panels::plugin,
        player_names::plugin,
        options_menu::plugin,
        crew_arms::plugin,
        ship_preview::plugin,
        boarding_bar::plugin,
        console::plugin,
        starmap::plugin,
        world_hud::plugin,
        mission_ui::plugin,
        ropes::plugin,
    ))
    .add_plugins((waiting::plugin, net_dialog::plugin, battle_notice::plugin));
}
