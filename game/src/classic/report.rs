//! The report offer (#833 phase C, `report::Offer`). Draws only.
//! Not retail: the original has no reports. After a bad end of a network match, a panel above the Connection Lost dialog's frame;
//! after a crash, the same panel over the main menu, dimmed, until the player answers. It says what the report holds and that names
//! and addresses are hidden, with Send Report, View (the report in a text viewer), What Is Kept (`docs/relay-data.md`) and, for a
//! crash, No Thanks (a match's offer goes with its dialog's OK).
//! PROVISIONAL: the panel's place, size and words.
use super::widgets::{Ctx, canvas, full_screen, modal_blocker, pad, stretched_window};
use crate::menu::{Action, Screen};
use crate::report::{Offer, Sending, Why};
use crate::sprites::{Fonts, HudData};
use bevy::prelude::*;
use bevy::window::PrimaryWindow;

#[derive(Component)]
struct ReportRoot;

pub fn plugin(app: &mut App) {
    app.add_systems(Update, draw);
}

/// The panel, in the 800x600 canvas: a match's above the dialog frame (which starts at y 185); a crash's in the middle of the main
/// menu, clear of the logo and Single Player.
fn panel(why: Why) -> [f32; 4] {
    match why {
        Why::Match => [110.0, 40.0, 690.0, 176.0],
        Why::Crash => [110.0, 230.0, 690.0, 366.0],
    }
}
const TEXT_W: f32 = 690.0 - 110.0 - 28.0;

/// The panel's lines: what is offered, what the report holds, and where it is.
fn lines(offer: &Offer) -> Vec<String> {
    let ask = match offer.why {
        Why::Match => "Send a report of this game to the OpenProcyon developers? It helps find what went wrong.",
        Why::Crash => "The game stopped with an error last time. Send a report of that run to the developers?",
    };
    let parts: Vec<String> = offer.report.parts.iter().map(|(name, bytes)| format!("{name} ({} KB)", bytes.div_ceil(1024).max(1))).collect();
    let holds = format!("It holds {}. Your home folder, user name, the players' names and IP addresses are left out.", parts.join(" and "));
    let state = match &offer.sending {
        Sending::Ready => String::new(),
        Sending::Busy(_) => format!("Sending the report ({} KB)...", offer.kb()),
        Sending::Sent(id) => format!("Report sent ({id}). Thank you."),
        Sending::Failed(why) => format!("The report was not sent: {why}."),
    };
    [ask.to_string(), holds, state].into_iter().filter(|l| !l.is_empty()).collect()
}

#[expect(clippy::too_many_arguments, reason = "a Bevy system: one parameter per query or resource it uses")]
fn draw(
    mut commands: Commands,
    offer: Option<Res<Offer>>,
    dialog: Res<crate::commands::net::NetDialog>,
    state: Res<State<Screen>>,
    roots: Query<Entity, With<ReportRoot>>,
    assets: Res<AssetServer>,
    hud: Option<Res<HudData>>,
    fonts: Option<Res<Fonts>>,
    window: Single<Ref<Window>, With<PrimaryWindow>>,
) {
    let changed = offer.as_ref().is_some_and(|o| o.is_changed()) || offer.is_none() && !roots.is_empty();
    if !changed && !dialog.is_changed() && !state.is_changed() && !window.is_changed() {
        return;
    }
    for e in &roots {
        commands.entity(e).despawn();
    }
    let Some(offer) = offer else { return };
    // A match's offer shows with its Connection Lost dialog; a crash's on the main menu, when no dialog shows.
    let shown = match offer.why {
        Why::Match => dialog.0.is_some(),
        Why::Crash => *state.get() == Screen::Main && dialog.0.is_none(),
    };
    let (Some(hud), Some(fonts)) = (hud, fonts) else { return };
    if !shown {
        return;
    }
    let (node, scale) = canvas(&window);
    let ctx = Ctx { assets: &assets, hud: &hud, fonts: &fonts, scale, theme: crate::theme::Theme::current(), pad: pad(&window, scale) };
    let mut text: Vec<String> = vec![];
    for line in lines(&offer) {
        text.extend(ctx.lines("Univers10", &line, TEXT_W));
    }
    // The crash's panel stands alone over the menu: dimmed beneath, and nothing else can be clicked until it is answered.
    let crash = offer.why == Why::Crash;
    let back = if crash { Color::srgba(0.0, 0.0, 0.0, 0.35) } else { Color::NONE };
    commands.spawn((ReportRoot, full_screen(), BackgroundColor(back), GlobalZIndex(201))).with_children(|root| {
        root.spawn(node).with_children(|c| {
            if crash {
                modal_blocker(&ctx, c, ());
            }
            c.spawn((ctx.node(0.0, 0.0, 800.0, 600.0), ZIndex(2))).with_children(|c| {
                let at = panel(offer.why);
                stretched_window(&ctx, c, at);
                for (k, line) in text.iter().take(6).enumerate() {
                    ctx.text(c, "Univers10", line, at[0] + 14.0, TEXT_W, at[1] + 18.0 + k as f32 * 15.0, false, Color::WHITE);
                }
                for (rect, label, action) in buttons(&offer) {
                    ctx.text_button(c, rect, label, "Univers12", action);
                }
            });
        });
    });
}

/// The panel's buttons, left to right: their box in the 800x600 canvas, label and action.
pub(crate) fn buttons(offer: &Offer) -> Vec<([f32; 4], &'static str, Action)> {
    let mut list = vec![];
    if !matches!(offer.sending, Sending::Busy(_) | Sending::Sent(_)) {
        let send = if matches!(offer.sending, Sending::Failed(_)) { "Try Again" } else { "Send Report" };
        list.push((send, 110.0, Action::SendReport));
    }
    list.push(("View", 60.0, Action::ViewReport));
    list.push(("What Is Kept", 110.0, Action::ReportInfo));
    if offer.why == Why::Crash {
        let done = matches!(offer.sending, Sending::Sent(_));
        list.push((if done { "Close" } else { "No Thanks" }, 90.0, Action::DropReport));
    }
    let at = panel(offer.why);
    let (top, bottom) = (at[3] - 32.0, at[3] - 10.0);
    let mut x = at[0] + 14.0;
    list.into_iter()
        .map(|(label, w, action)| {
            let rect = [x, top, x + w, bottom];
            x += w + 10.0;
            (rect, label, action)
        })
        .collect()
}

/// Where a point of the 800x600 canvas falls in the window (the canvas is centred and scaled to fit, `widgets::canvas`).
#[cfg(test)]
pub(crate) fn canvas_to_window(window: &Window, at: Vec2) -> Vec2 {
    let (node, scale) = canvas(window);
    let px = |v: Val| if let Val::Px(p) = v { p } else { 0.0 };
    Vec2::new(px(node.left), px(node.top)) + at * scale
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::report::{Hide, build};

    #[test]
    fn the_panel_says_what_the_report_holds_and_where_it_is() {
        let csvs = [("desync-120-p1.csv".to_string(), "x".repeat(3000))];
        let mut offer = Offer::new(Why::Match, build(Some("K7QXM"), Some(1), "openprocyon.log", "INFO hello\n", &csvs, &Hide::default()));
        let l = lines(&offer);
        assert_eq!(l.len(), 2);
        assert!(l[1].starts_with("It holds openprocyon.log (1 KB) and desync-120-p1.csv (3 KB)."), "{}", l[1]);
        offer.sending = Sending::Failed("this relay does not take reports".into());
        assert_eq!(lines(&offer)[2], "The report was not sent: this relay does not take reports.");
        offer.sending = Sending::Sent("20261205T201402Z-K7QXM-p1-3f9a01c2".into());
        assert_eq!(lines(&offer)[2], "Report sent (20261205T201402Z-K7QXM-p1-3f9a01c2). Thank you.");
    }
}
