//! The network match's battle line (#750 phase 5 L, `commands::net::BattleNotice`): "Connection lost with <name>." near the top of the
//! battle screen for `SHOW_SECS`, as the original's in-game message. Draws only. PROVISIONAL: its place, font and how long it stays.
use super::widgets::{Ctx, canvas, full_screen, pad};
use crate::commands::net::BattleNotice;
use crate::menu::Screen;
use crate::sprites::{Fonts, HudData};
use bevy::prelude::*;
use bevy::window::PrimaryWindow;

/// How long a line stays.
const SHOW_SECS: f64 = 6.0;

#[derive(Component)]
struct NoticeRoot;

pub fn plugin(app: &mut App) {
    app.add_systems(Update, draw);
}

#[expect(clippy::too_many_arguments, reason = "a Bevy system: one parameter per query or resource it uses")]
fn draw(
    mut commands: Commands,
    notice: Res<BattleNotice>,
    state: Res<State<Screen>>,
    time: Res<Time<Real>>,
    mut since: Local<Option<f64>>,
    roots: Query<Entity, With<NoticeRoot>>,
    (assets, hud, fonts): (Res<AssetServer>, Option<Res<HudData>>, Option<Res<Fonts>>),
    window: Single<Ref<Window>, With<PrimaryWindow>>,
) {
    let now = time.elapsed_secs_f64();
    if notice.is_changed() && notice.text.is_some() {
        *since = Some(now);
    }
    let shown = *state.get() == Screen::Battle && since.is_some_and(|t| now - t < SHOW_SECS);
    if !shown {
        for e in &roots {
            commands.entity(e).despawn();
        }
        return;
    }
    if !roots.is_empty() && !notice.is_changed() && !window.is_changed() {
        return;
    }
    let (Some(hud), Some(fonts), Some(text)) = (hud, fonts, notice.text.as_deref()) else { return };
    for e in &roots {
        commands.entity(e).despawn();
    }
    let (node, scale) = canvas(&window);
    let ctx = Ctx { assets: &assets, hud: &hud, fonts: &fonts, scale, theme: crate::theme::Theme::current(), pad: pad(&window, scale) };
    commands.spawn((NoticeRoot, full_screen(), GlobalZIndex(90), bevy::ui::FocusPolicy::Pass)).with_children(|root| {
        root.spawn(node).with_children(|c| {
            c.spawn((ctx.node(200.0, 92.0, 400.0, 28.0), BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.55))));
            ctx.text(c, "UniversBold14", text, 200.0, 400.0, 106.0, true, Color::srgb(1.0, 0.85, 0.4));
        });
    });
}
