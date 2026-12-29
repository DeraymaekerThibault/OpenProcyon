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

/// Tests across the views: what the classic view draws against what the layout draws over it (only `main.rs` may use both).
#[cfg(test)]
mod tests {
    /// #849: over every button of the report panel the system pointer shows, both the match's offer (over a battle, with its
    /// Connection Lost dialog) and the crash's (on the main menu), even when the battle's pointer was hidden for a ship just before.
    #[test]
    fn the_pointer_shows_over_every_button_of_the_report_panel() {
        use crate::classic::report::{buttons, canvas_to_window};
        use crate::commands::net::{DialogKind, NetDialog};
        use crate::layout::{pointer_app as test_app, pointer_seen as seen};
        use crate::menu::Screen;
        use crate::report::{Hide, Offer, Sending, Why, build};
        use bevy::prelude::*;
        use bevy::window::{CursorOptions, PrimaryWindow};
        let (mut app, win) = test_app();
        let at = |app: &mut App, p: Vec2| app.world_mut().get_mut::<Window>(win).unwrap().set_cursor_position(Some(p));
        let report = || build(None, None, "openprocyon.log", "INFO hello\n", &[], &Hide::default());

        // In a battle the layout draws the pointer and the system one hides; over an enemy, its attack cursor.
        app.world_mut().resource_mut::<NextState<Screen>>().set(Screen::Battle);
        at(&mut app, Vec2::new(640.0, 360.0));
        app.update();
        assert_eq!(seen(&mut app), Some("drawn"), "the battle's own pointer");
        let attack = (std::borrow::Cow::Borrowed(openprocyon::hud_layout::cursor_sprite("attack").unwrap()), Vec2::new(640.0, 100.0));

        // The match ends badly: Connection Lost and the match's offer above it, over the battle.
        let states = || [("ready", Sending::Ready), ("failed", Sending::Failed("no relay answered".into())), ("sent", Sending::Sent("x".into()))];
        let offer = |why, sending| Offer { sending, ..Offer::new(why, report()) };
        let mut checked = 0;
        for (state, sending) in states() {
            let match_offer = offer(Why::Match, sending);
            let list = buttons(&match_offer);
            app.world_mut().resource_mut::<NetDialog>().show(DialogKind::ConnectionLost, "player 2 left");
            app.insert_resource(match_offer);
            for (rect, label, _) in list {
                // The frame before, the pointer hovered a ship under the panel.
                app.insert_resource(crate::options_menu::HoverCursor(Some(attack.clone())));
                app.world_mut().query_filtered::<&mut CursorOptions, With<PrimaryWindow>>().single_mut(app.world_mut()).unwrap().visible = false;
                let p = canvas_to_window(app.world().get::<Window>(win).unwrap(), Vec2::new(rect[0] + rect[2], rect[1] + rect[3]) / 2.0);
                at(&mut app, p);
                app.update();
                assert_eq!(seen(&mut app), Some("system"), "over the match offer's {label} ({state})");
                checked += 1;
            }
        }

        // A crash's offer, on the main menu after a battle hid the system pointer.
        app.world_mut().resource_mut::<NetDialog>().0 = None;
        app.world_mut().resource_mut::<NextState<Screen>>().set(Screen::Main);
        for (state, sending) in states() {
            let crash = offer(Why::Crash, sending);
            let list = buttons(&crash);
            app.insert_resource(crash);
            for (rect, label, _) in list {
                app.world_mut().query_filtered::<&mut CursorOptions, With<PrimaryWindow>>().single_mut(app.world_mut()).unwrap().visible = false;
                let p = canvas_to_window(app.world().get::<Window>(win).unwrap(), Vec2::new(rect[0] + rect[2], rect[1] + rect[3]) / 2.0);
                at(&mut app, p);
                app.update();
                assert_eq!(seen(&mut app), Some("system"), "over the crash offer's {label} ({state})");
                checked += 1;
            }
        }
        // Send Report/Try Again, View, What Is Kept while ready or failed, two once sent; the crash's adds No Thanks or Close.
        assert_eq!(checked, 3 + 3 + 2 + 4 + 4 + 3);
    }
}
