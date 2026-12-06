//! The network dialogs (#750 phase 4 K): Connection Failed (Different Versions, Game Started, Game Full, Bad Game Data), Connection
//! Lost (and Kicked) and No LAN Connection, each drawn from its retail screen file over whatever screen is showing
//! (`commands::net::NetDialog`). OK runs `Action::NetDialogOk` (back to the game list). In battle the dialog covers the screen (the
//! original shows Connection Lost full screen there). Draws only.
//! Not retail: under the frame, a panel with why, line by line (the host's refusal lists what differs; #750 decision 2).
//! PROVISIONAL: the panel's place and size.
use super::menu::dialog_frame;
use super::widgets::{Ctx, canvas, full_screen, modal_blocker, pad, stretched_window};
use crate::commands::net::{DialogKind, NetDialog};
use crate::menu::{Action, Screen, strings, text_of};
use crate::sprites::{Fonts, HudData};
use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use serde_json::Value;

#[derive(Component)]
struct DialogRoot;

pub fn plugin(app: &mut App) {
    app.add_systems(Update, draw);
}

/// The retail screen file of each dialog.
fn file(kind: DialogKind) -> &'static str {
    match kind {
        DialogKind::DifferentVersions => "connection_failed_different_versions_screen",
        DialogKind::GameStarted => "connection_failed_game_started",
        DialogKind::GameFull => "connection_failed_game_full_screen",
        DialogKind::BadGameData => "connection_failed_bad_game_data_screen",
        DialogKind::Kicked => "connection_lost_kicked_screen",
        DialogKind::ConnectionLost => "connection_lost_screen",
        DialogKind::NoLan => "error_no_lan_connection",
        DialogKind::JoinFailed => "connection_failed_game_started",
    }
}

/// Lines of why the panel shows (the rest are counted).
const DETAIL_ROWS: usize = 6;

#[expect(clippy::too_many_arguments, reason = "a Bevy system: one parameter per query or resource it uses")]
fn draw(
    mut commands: Commands,
    dialog: Res<NetDialog>,
    state: Res<State<Screen>>,
    roots: Query<Entity, With<DialogRoot>>,
    assets: Res<AssetServer>,
    hud: Option<Res<HudData>>,
    fonts: Option<Res<Fonts>>,
    window: Single<Ref<Window>, With<PrimaryWindow>>,
) {
    if !dialog.is_changed() && !state.is_changed() && !window.is_changed() {
        return;
    }
    for e in &roots {
        commands.entity(e).despawn();
    }
    let Some((kind, why)) = &dialog.0 else { return };
    let (Some(hud), Some(fonts)) = (hud, fonts) else { return };
    let (node, scale) = canvas(&window);
    let ctx = Ctx { assets: &assets, hud: &hud, fonts: &fonts, scale, theme: crate::theme::Theme::current(), pad: pad(&window, scale) };
    let strings = strings();
    let els: Vec<Value> = crate::data::try_load(&format!("menu/{}.json", file(*kind))).unwrap_or_default();
    let battle = *state.get() == Screen::Battle;
    // Over a menu the screen beneath is dimmed, as under the Map Description dialog.
    let back = if battle { Color::BLACK } else { Color::srgba(0.0, 0.0, 0.0, 0.35) };
    commands.spawn((DialogRoot, full_screen(), BackgroundColor(back), GlobalZIndex(200))).with_children(|root| {
        root.spawn(node).with_children(|c| {
            modal_blocker(&ctx, c, ());
            c.spawn((ctx.node(0.0, 0.0, 800.0, 600.0), ZIndex(2))).with_children(|c| {
                if battle {
                    ctx.backdrop(c, "menu/gamelobby.png");
                }
                // Unable To Join Game alone: Game Started's frame without its second line.
                let only = (*kind == DialogKind::JoinFailed).then_some("IDGS_TPFRONTENDTEXT01_UNABLE_TO_JOIN_GAME");
                elements(&ctx, c, &els, strings, only);
                details(&ctx, c, why);
            });
        });
    });
}

/// The dialog's frame, labels and OK button from its screen file. A label whose text the string table lacks is left out, and with
/// `only` every label of another string id.
fn elements(ctx: &Ctx, c: &mut ChildSpawnerCommands, els: &[Value], strings: &Value, only: Option<&str>) {
    for e in els {
        let r: Vec<f32> = e["rect"].as_array().map(|a| a.iter().map(|v| v.as_f64().unwrap_or(0.0) as f32).collect()).unwrap_or_default();
        if r.len() != 4 || e["enabled"] == Value::Bool(false) {
            continue;
        }
        let label = e["text"].as_str().map(|t| text_of(strings, t)).unwrap_or_default();
        let font = e["font"].as_str().unwrap_or("UniversBold14");
        let tint = e["color"].as_array().filter(|c| c.len() == 4).map_or(Color::WHITE, |c| {
            let k = |i: usize| c[i].as_f64().unwrap_or(1.0) as f32;
            Color::srgba(k(0), k(1), k(2), k(3))
        });
        match e["impl"].as_str().unwrap_or("") {
            "Front End Dialog Screen Backdrop" => {
                let [x, y, w, h] = dialog_frame([r[0], r[1], r[2], r[3]]);
                ctx.image(c, "menu/frontenddialogscreen.png", None, x, y, w, h, Color::WHITE);
            }
            "Open Dialog Previous Button" => ctx.text_button(c, [r[0], r[1], r[2], r[3]], &label, font, Action::NetDialogOk),
            "Center Justify Label" if !label.is_empty() && only.is_none_or(|id| e["text"].as_str() == Some(id)) => {
                ctx.text(c, font, &label, r[0], r[2] - r[0], (r[1] + r[3]) / 2.0, true, tint)
            }
            _ => {}
        }
    }
}

/// Not retail: why, under the frame.
fn details(ctx: &Ctx, c: &mut ChildSpawnerCommands, why: &[String]) {
    if why.is_empty() {
        return;
    }
    // Each reason wrapped to the panel (#750 M: an item list or a host's address can be long); the reasons that do not fit are counted.
    let mut lines: Vec<String> = vec![];
    let mut shown = 0;
    for reason in why {
        let wrapped = ctx.lines("Univers10", reason, 552.0);
        if lines.len() + wrapped.len() > DETAIL_ROWS {
            break;
        }
        lines.extend(wrapped);
        shown += 1;
    }
    if shown < why.len() {
        lines.push(format!("and {} more", why.len() - shown));
    }
    let top = 452.0;
    stretched_window(ctx, c, [110.0, top, 690.0, top + 20.0 + lines.len() as f32 * 16.0]);
    for (k, line) in lines.iter().enumerate() {
        ctx.text(c, "Univers10", line, 124.0, 552.0, top + 18.0 + k as f32 * 16.0, false, Color::WHITE);
    }
}
