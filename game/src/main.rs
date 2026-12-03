//! Binary: runs the shared game library (`lib.rs`) with the classic (retail) presentation, and the data-drawn HUD a mod may ship
//! (`layout/`, docs/hud-layout.md).
//! Other presentations can live in their own crates and call `openprocyon::run` with their own view plugin (docs/development.md "Layers").

mod classic;
mod layout;

// The view addresses shared code as `crate::menu`, `crate::panels`, ...
pub use openprocyon::*;

fn main() {
    // The data-drawn HUD (`layout`) takes over the battle HUD only when a mod ships `data/hud/layout.json`.
    openprocyon::run(
        |app| {
            classic::plugin(app);
            layout::plugin(app);
        },
        classic::setup::plugin,
    );
}
