//! Not retail: `pointer` (docs/hud-layout.md): the context cursors and the right-click options menu drawn from the layout. Which
//! cursor shows, when the menu opens, its slots, their hit test and what they do stay in the shared `options_menu.rs`; the menu's
//! slot boxes are its click targets there (`MenuGeometry`), so they take no clicks here.
use bevy::prelude::*;
use bevy::ui::FocusPolicy;
use bevy::window::{CursorOptions, PrimaryWindow};

use super::{Ctx, Item, Loaded, Snap, UNIT_H};
use crate::Library;
use crate::hud_layout::{self as hl, CursorPic};
use crate::options_menu::{HoverCursor, OptionsMenuArt};

/// The layout's cursor picture, drawn on the mouse.
#[derive(Component)]
pub(super) struct LayoutCursor;

/// Draws the layout's picture of the context cursor the shared code chose, or its `default` pointer in battle (the system pointer
/// is hidden then). A context cursor the layout leaves out is the classic view's.
#[expect(clippy::too_many_arguments, reason = "a Bevy system: one parameter per query or resource it uses")]
pub(super) fn cursor(
    mut commands: Commands,
    loaded: Res<Loaded>,
    assets: Res<AssetServer>,
    window: Single<&Window, With<PrimaryWindow>>,
    mut system: Single<&mut CursorOptions, With<PrimaryWindow>>,
    hover: Res<HoverCursor>,
    state: Res<State<crate::menu::Screen>>,
    ig: crate::menu::InGame,
    mut shown: Query<(&mut Node, &mut ImageNode, &mut Visibility), With<LayoutCursor>>,
    mut current: Local<String>,
) {
    let cursors = &loaded.0.pointer.cursors;
    let in_battle = *state.get() == crate::menu::Screen::Battle && ig.page().is_none();
    let pick = match hover.0 {
        Some((sprite, at)) => hl::cursor_key(sprite).and_then(|k| cursors.get(k).map(|c| (k, c, at))),
        None if in_battle => window.cursor_position().and_then(|at| cursors.get(hl::DEFAULT_CURSOR).map(|c| (hl::DEFAULT_CURSOR, c, at))),
        None => None,
    };
    let Some((key, pic, at)) = pick else {
        for (.., mut vis) in &mut shown {
            vis.set_if_neq(Visibility::Hidden);
        }
        return;
    };
    if system.visible {
        system.visible = false;
    }
    let u = window.height().max(1.0) / UNIT_H;
    let node = cursor_node(pic, at, u);
    match shown.single_mut() {
        Ok((mut n, mut img, mut vis)) => {
            if *n != node {
                *n = node;
            }
            if *current != key {
                img.image = assets.load(pic.image.clone());
                key.clone_into(&mut current);
            }
            vis.set_if_neq(Visibility::Inherited);
        }
        Err(_) => {
            key.clone_into(&mut current);
            // Drawn under the pointer: it lets the pointer through to the HUD.
            commands.spawn((LayoutCursor, crate::Scenario, GlobalZIndex(180), FocusPolicy::Pass, ImageNode::new(assets.load(pic.image.clone())), node));
        }
    }
}

/// A cursor picture's node: its `hot` point (default its centre) on the mouse at `at` (window px).
fn cursor_node(pic: &CursorPic, at: Vec2, u: f32) -> Node {
    let size = Vec2::from(pic.size);
    let hot = pic.hot.map_or(size / 2.0, Vec2::from);
    let min = at - hot * u;
    Node {
        position_type: PositionType::Absolute,
        left: Val::Px(min.x.round()),
        top: Val::Px(min.y.round()),
        width: Val::Px((size.x * u).round()),
        height: Val::Px((size.y * u).round()),
        ..default()
    }
}

/// Builds a menu the shared code opened: the backdrop on the menu point and each slot's widgets in its box.
pub(super) fn menu(
    mut commands: Commands,
    loaded: Res<Loaded>,
    assets: Res<AssetServer>,
    lib: Res<Library>,
    window: Single<&Window, With<PrimaryWindow>>,
    snap: Res<Snap>,
    menus: Query<(Entity, &OptionsMenuArt), Added<OptionsMenuArt>>,
) {
    let Some(spec) = loaded.0.pointer.menu.as_ref() else { return };
    let u = window.height().max(1.0) / UNIT_H;
    let ctx = Ctx { layout: &loaded.0, assets: &assets, u, refs: false, skin: snap.skin, snap: &snap, lib: &lib, ship: None, map: None, solid: false, fleet: 0, parent_h: None };
    for (root, art) in &menus {
        // A box of no size on the menu point; everything hangs off it.
        let at = Node { position_type: PositionType::Absolute, left: Val::Px(art.centre.x.round()), top: Val::Px(art.centre.y.round()), ..default() };
        commands.entity(root).insert((at, GlobalZIndex(170), FocusPolicy::Pass));
        for w in &spec.backdrop {
            super::spawn(&mut commands, &ctx, root, w, None, false);
        }
        let n = art.keys.len();
        for i in 0..n {
            let min = spec.slot_at(i, n) * u;
            let side = Val::Px((spec.slot * u).round());
            let node = Node { position_type: PositionType::Absolute, left: Val::Px(min.x.round()), top: Val::Px(min.y.round()), width: side, height: side, ..default() };
            let slot = commands.spawn((node, FocusPolicy::Pass, ChildOf(root))).id();
            for w in &spec.slots {
                super::spawn(&mut commands, &ctx, slot, w, Some(Item::Slot(i)), false);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cursor_puts_its_hot_point_on_the_mouse() {
        let pic = CursorPic { image: String::new(), size: [40.0, 40.0], hot: Some([4.0, 2.0]) };
        let n = cursor_node(&pic, Vec2::new(100.0, 100.0), 0.5);
        assert_eq!((n.left, n.top, n.width), (Val::Px(98.0), Val::Px(99.0), Val::Px(20.0)));
        let centred = cursor_node(&CursorPic { hot: None, ..pic }, Vec2::new(100.0, 100.0), 1.0);
        assert_eq!((centred.left, centred.top), (Val::Px(80.0), Val::Px(80.0)));
    }
}
