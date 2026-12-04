//! Not retail: `screens.chat` and `screens.plate` (docs/hud-layout.md): the Chat History panel and the selected ship's name plate,
//! drawn from the layout under the HUD root (the layout's battle screen, or the classic one when the layout leaves it out).
//! What the log holds, opening it (the `chat` action), the wheel over the panel, scrolling to the newest line and the thumb's place
//! are shared (`panels::ChatLog`, `chat_capture_wheel`, `chat_scroll`, `chat_follow`); the layout only says how they look.
use bevy::prelude::*;
use bevy::ui::FocusPolicy;

use super::{Ctx, Live, Loaded, Snap, UNIT_H, px};
use crate::Library;
use crate::hud_layout::{Cond, Flag, Style, Widget};
use crate::panels::{ChatList, ChatLog, ChatPanel, ChatThumb, HudRoot, Solid};

/// A part this view hangs on the HUD root (the chat panel's or the plate's holder).
#[derive(Component)]
pub(super) struct Attached;

/// The lines of a `chat` widget: how they are written, and how many of the log's lines are drawn.
#[derive(Component)]
pub(super) struct ChatLines {
    font: Handle<Font>,
    size: f32,
    /// Every line in this colour, else each in its own.
    colour: Option<Color>,
    gap: f32,
    drawn: Option<usize>,
}

/// A full-screen holder that shows while `show` holds, so the part's own `show` and placement work as anywhere else.
fn holder(commands: &mut Commands, root: Entity, show: Flag) -> Entity {
    let node = Node { position_type: PositionType::Absolute, width: Val::Percent(100.0), height: Val::Percent(100.0), ..default() };
    let live = Live {
        base: Style::default(),
        hover: None,
        pressed: None,
        on: None,
        active: None,
        when: vec![],
        show: Some(Cond::Flag(show)),
        item: None,
        art: None,
        style: Style::default(),
        paints_fill: false,
        last: None,
        display: node.display,
        unit_h: UNIT_H,
    };
    commands.spawn((Attached, node, live, ChildOf(root), FocusPolicy::Pass)).id()
}

/// Builds the chat panel and the name plate under the HUD root, again when the root is rebuilt or the window's height changes.
#[allow(deprecated)] // Interaction, see pointer.rs
#[allow(clippy::too_many_arguments)]
pub(super) fn build(
    mut commands: Commands,
    loaded: Res<Loaded>,
    assets: Res<AssetServer>,
    lib: Res<Library>,
    window: Single<&Window, With<bevy::window::PrimaryWindow>>,
    snap: Res<Snap>,
    roots: Query<Entity, With<HudRoot>>,
    old: Query<Entity, With<Attached>>,
    mut last: Local<Option<(Entity, u32)>>,
) {
    let Some(root) = roots.iter().next() else { return };
    let key = (root, window.height() as u32);
    if *last == Some(key) {
        return;
    }
    *last = Some(key);
    for e in &old {
        commands.entity(e).try_despawn();
    }
    let ctx = Ctx {
        layout: &loaded.0,
        assets: &assets,
        u: window.height().max(1.0) / UNIT_H,
        refs: false,
        skin: snap.skin,
        snap: &snap,
        lib: &lib,
        ship: None,
        map: None,
        solid: true,
        fleet: 0,
        parent_h: None,
        screen: window.size(),
    };
    if let Some(w) = &loaded.0.screens.chat {
        let hold = holder(&mut commands, root, Flag::ChatOpen);
        if let Some(panel) = super::spawn(&mut commands, &ctx, hold, w, None, false) {
            // The panel takes the clicks and the wheel over it, as the classic one does.
            commands.entity(panel).insert((ChatPanel, Interaction::None, FocusPolicy::Block, Solid, GlobalZIndex(20)));
        }
    }
    if let Some(w) = &loaded.0.screens.plate {
        let hold = holder(&mut commands, root, Flag::SelectedOther);
        super::spawn(&mut commands, &ctx, hold, w, None, false);
    }
}

/// A `chat` widget: the scrolling list of lines filling its box (less the thumb's width and `gap` on the right), and the thumb, which
/// runs from the box's top to its bottom as the list scrolls.
pub(super) fn spawn_lines(commands: &mut Commands, c: &Ctx, id: Entity, w: &Widget) {
    let [_, h] = w.size.as_ref().map_or([0.0, 0.0], |p| c.resolve(p, c.skin, None));
    // The thumb stands at the box's top-right corner, moved by its own `at` (the classic thumb stands past the lines' right edge).
    let thumb = w.thumb.as_deref().map(|t| Widget { anchor: Some("top-right".into()), ..t.clone() });
    let [tw, th] = thumb.as_ref().and_then(|t| t.size.as_ref()).map_or([0.0, 0.0], |p| c.resolve(p, c.skin, None));
    let right = if thumb.is_some() { tw + w.gap } else { 0.0 };
    let list = Node {
        position_type: PositionType::Absolute,
        left: Val::Px(0.0),
        top: Val::Px(0.0),
        bottom: Val::Px(0.0),
        right: px(right, c.u),
        overflow: Overflow::scroll_y(),
        flex_direction: FlexDirection::Column,
        ..default()
    };
    let lines = ChatLines {
        font: c.assets.load(super::font_path(c.layout, w.font.as_deref())),
        size: w.font_size.unwrap_or(14.0) * c.u,
        colour: w.colour.as_deref().map(crate::hud_layout::colour),
        gap: (w.gap * c.u).round(),
        drawn: None,
    };
    commands.spawn((ChatList, lines, list, ScrollPosition(Vec2::new(0.0, 1.0e6)), ChildOf(id), FocusPolicy::Pass));
    if let Some(t) = thumb
        && let Some(e) = super::spawn(commands, c, id, &t, None, false)
    {
        commands.entity(e).insert(ChatThumb { top: 0.0, travel: ((h - th) * c.u).max(0.0) });
    }
}

/// Writes the log's lines into every `chat` widget when lines come (new ones scroll into view through the shared `chat_follow`).
pub(super) fn lines(mut commands: Commands, log: Res<ChatLog>, mut lists: Query<(Entity, &mut ChatLines, Option<&Children>)>) {
    for (e, mut l, children) in &mut lists {
        if l.drawn == Some(log.lines.len()) {
            continue;
        }
        l.drawn = Some(log.lines.len());
        for c in children.into_iter().flat_map(|c| c.iter()) {
            commands.entity(c).despawn();
        }
        for line in &log.lines {
            let [r, g, b, a] = line.colour;
            commands.spawn((
                Text::new(line.text.clone()),
                TextFont { font: l.font.clone().into(), font_size: FontSize::Px(l.size), ..default() },
                TextColor(l.colour.unwrap_or(Color::srgba(r, g, b, a))),
                TextLayout::new(Justify::Left, LineBreak::WordBoundary),
                Node { flex_shrink: 0.0, margin: UiRect::bottom(Val::Px(l.gap)), ..default() },
                ChildOf(e),
                FocusPolicy::Pass,
            ));
        }
    }
}
