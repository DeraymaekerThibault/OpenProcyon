//! Waiting For Players (`Waiting For Players Screen.tst`, #750 phase 4 J): from a network game's Launch until its first tick runs,
//! the lobby backdrop over the loaded battle with one row per seated player, each marked once that machine's battle has loaded
//! (`commands::net::WaitingForPlayers`), and a bar of how many have. Draws only.
//! PROVISIONAL: the original shows this screen while it loads, with its own loading bar; this engine loads first and waits after,
//! so the screen appears once this machine's battle has loaded and the bar counts machines. Both lobbies reach it (the spec does
//! not say how a joined machine does in the original). Row positions are ours.
use super::widgets::{Ctx, GOLD, canvas, full_screen, heading, pad, stretched_window};
use crate::commands::net::WaitingForPlayers;
use crate::menu::strings;
use crate::sprites::{BODY_FONT, Fonts, HudData};
use bevy::prelude::*;
use bevy::window::PrimaryWindow;

/// The screen's root.
#[derive(Component)]
struct WaitingRoot;

pub fn plugin(app: &mut App) {
    app.add_systems(Update, draw);
}

/// The list's area in the layout ('Waiting For Players Button') and the bar's ('Loading Bar Button').
const LIST: [f32; 4] = [175.0, 140.0, 625.0, 478.0];
const BAR: [f32; 4] = [272.0, 520.0, 528.0, 548.0];

#[allow(deprecated)] // Interaction, see pointer.rs
fn draw(
    mut commands: Commands,
    waiting: Option<Res<WaitingForPlayers>>,
    roots: Query<Entity, With<WaitingRoot>>,
    assets: Res<AssetServer>,
    hud: Option<Res<HudData>>,
    fonts: Option<Res<Fonts>>,
    window: Single<Ref<Window>, With<PrimaryWindow>>,
) {
    let Some(waiting) = waiting else {
        for e in &roots {
            commands.entity(e).despawn();
        }
        return;
    };
    if !waiting.is_changed() && !window.is_changed() && !roots.is_empty() {
        return;
    }
    let (Some(hud), Some(fonts)) = (hud, fonts) else { return };
    for e in &roots {
        commands.entity(e).despawn();
    }
    let (node, scale) = canvas(&window);
    let ctx = Ctx { assets: &assets, hud: &hud, fonts: &fonts, scale, theme: crate::theme::Theme::current(), pad: pad(&window, scale) };
    let text = |id: &str| strings()[id].as_str().unwrap_or(id).to_string();
    // Solid: clicks stop here, not on the battle under it. Below the in-game menu (100), so Escape's Quit stays in reach while a
    // machine never loads.
    commands.spawn((WaitingRoot, Interaction::None, crate::panels::Solid, full_screen(), BackgroundColor(Color::BLACK), GlobalZIndex(95))).with_children(|root| {
        root.spawn(node).with_children(|c| {
            ctx.backdrop(c, "menu/gamelobby.png");
            stretched_window(&ctx, c, LIST);
            c.spawn((ctx.node(LIST[0] + 4.0, LIST[1] + 2.0, LIST[2] - LIST[0] - 8.0, 30.0), BackgroundColor(heading())));
            let title = text("IDGS_TPFRONTENDTEXT02_WAITING_FOR_OTHER_PLAYERS");
            ctx.text(c, "UniversBold14", &title, LIST[0], LIST[2] - LIST[0], LIST[1] + 17.0, true, Color::WHITE);
            for (i, (name, loaded)) in waiting.0.iter().enumerate() {
                let y = LIST[1] + 56.0 + i as f32 * 32.0;
                ctx.text(c, BODY_FONT, &ctx.fit(BODY_FONT, name, 216.0), LIST[0] + 24.0, 220.0, y, false, if *loaded { GOLD } else { Color::WHITE });
                let state = if *loaded { "Loaded".to_string() } else { text("IDGS_TPFRONTENDTEXT_SCREENS_LOADING") };
                ctx.text(c, "Univers10", &state, LIST[0] + 250.0, 170.0, y, false, if *loaded { GOLD } else { Color::srgb(0.7, 0.7, 0.7) });
            }
            let total = waiting.0.len().max(1) as f32;
            let done = waiting.0.iter().filter(|(_, l)| *l).count() as f32;
            let [l, t, r, b] = BAR;
            c.spawn((ctx.node(l, t, r - l, b - t), BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.6))));
            c.spawn((ctx.node(l + 2.0, t + 2.0, (r - l - 4.0) * done / total, b - t - 4.0), BackgroundColor(GOLD)));
        });
    });
}
