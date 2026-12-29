//! `pointer` (docs/hud-layout.md): the context cursors and the right-click options menu drawn from the layout (the retail ones are
//! `content/`'s `data/hud/retail.json`). Which
//! cursor shows, when the menu opens, its slots, their hit test and what they do stay in the shared `options_menu.rs`; the menu's
//! slot boxes are its click targets there (`MenuGeometry`), so they take no clicks here.
use bevy::prelude::*;
use bevy::ui::FocusPolicy;
use bevy::window::{CursorOptions, PrimaryWindow};

use super::{Ctx, Item, Loaded, Snap, UNIT_H, retail};
use crate::Library;
use crate::hud_layout as hl;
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
    snap: Res<Snap>,
    state: Res<State<crate::menu::Screen>>,
    ig: crate::menu::InGame,
    loading: Option<Res<crate::loading::Loading>>,
    dialog: Option<Res<crate::commands::net::NetDialog>>,
    crew: Option<Res<crate::crew_arms::ScreenModel>>,
    mut shown: Query<(&mut Node, &mut ImageNode, &mut Visibility), With<LayoutCursor>>,
    mut current: Local<String>,
) {
    let cursors = &loaded.0.pointer.cursors;
    // No pointer over a loading battle's cover (input is dropped until it lifts); none under a network dialog (#849) or the Crew &
    // Arms screen (#984) either, which are drawn above it: the system pointer shows there.
    let covered = crate::menu::covered(dialog.as_deref(), crew.as_deref());
    let in_battle = crate::menu::battle_owns_pointer(*state.get(), ig.page(), covered) && loading.is_none();
    // A sprite no cursor key stands for (a mod gun's `lob_cursor`): drawn at its own size, centred on the pointer (PROVISIONAL); the
    // plain pointer when the art set lacks it, so the player is never left without one.
    let own;
    let pick = match &hover.0 {
        Some((sprite, at)) => match hl::cursor_key(sprite) {
            Some(k) => cursors.get(k).map(|c| (k, c, *at)),
            None if crate::sprites::sprite_in(&assets, snap.skin, sprite, crate::sprites::IDLE).is_some() => {
                own = hl::CursorPic { image: String::new(), sprite: Some(sprite.to_string()), units: Some("ref".into()), size: [0.0, 0.0], hot: None };
                Some((sprite.as_ref(), &own, *at))
            }
            None => cursors.get(hl::DEFAULT_CURSOR).map(|c| (hl::DEFAULT_CURSOR, c, *at)),
        },
        None if in_battle => window.cursor_position().and_then(|at| cursors.get(hl::DEFAULT_CURSOR).map(|c| (hl::DEFAULT_CURSOR, c, at))),
        None => None,
    };
    let Some((key, pic, at)) = pick else {
        for (.., mut vis) in &mut shown {
            vis.set_if_neq(Visibility::Hidden);
        }
        if loading.is_some() && system.visible {
            system.visible = false;
        }
        return;
    };
    if system.visible {
        system.visible = false;
    }
    let unit_h = hl::units_h(pic.units.as_deref()).unwrap_or(UNIT_H);
    let u = window.height().max(1.0) / unit_h;
    // A retail sprite is placed by its trim in its untrimmed box (the classic cursor's `own().place`).
    let art = pic.sprite.as_deref().and_then(|n| crate::sprites::sprite_in(&assets, snap.skin, n, crate::sprites::IDLE));
    if pic.sprite.is_some() && art.is_none() {
        // The art set lacks it (reported by --check-mod): no cursor drawn.
        for (.., mut vis) in &mut shown {
            vis.set_if_neq(Visibility::Hidden);
        }
        return;
    }
    let k = unit_h / hl::REF_H;
    let size = match &art {
        Some(a) if pic.size == [0.0, 0.0] => a.size * k,
        _ => Vec2::from(pic.size),
    };
    let hot = pic.hot.as_ref().map(|h| Vec2::from(h.resolve(k, &|r| retail(snap.skin, r))));
    let mut node = cursor_node(size, hot, at, u);
    if let Some(a) = &art {
        a.fit(size / k).place(&mut node, window.height().max(1.0) / hl::REF_H, UiRect::DEFAULT);
    }
    let image = || art.as_ref().map_or_else(|| ImageNode::new(assets.load(pic.image.clone())), crate::sprites::Sprite::image_node);
    match shown.single_mut() {
        Ok((mut n, mut img, mut vis)) => {
            if *n != node {
                *n = node;
            }
            if *current != key {
                *img = image();
                key.clone_into(&mut current);
            }
            vis.set_if_neq(Visibility::Inherited);
        }
        Err(_) => {
            key.clone_into(&mut current);
            // Drawn under the pointer: it lets the pointer through to the HUD.
            commands.spawn((LayoutCursor, crate::Scenario, GlobalZIndex(180), FocusPolicy::Pass, image(), node));
        }
    }
}

/// A cursor picture's node: `size` units with its `hot` point (default its centre) on the mouse at `at` (window px), `u` px a unit.
fn cursor_node(size: Vec2, hot: Option<Vec2>, at: Vec2, u: f32) -> Node {
    let hot = hot.unwrap_or(size / 2.0);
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
    let ctx = Ctx {
        layout: &loaded.0,
        assets: &assets,
        u,
        units: UNIT_H,
        skin: snap.skin,
        snap: &snap,
        lib: &lib,
        ship: None,
        map: None,
        solid: false,
        fleet: 0,
        players: 0,
        parent_h: None,
        screen: window.size(),
    };
    for (root, art) in &menus {
        // A box of no size on the menu point; everything hangs off it.
        let at = Node { position_type: PositionType::Absolute, left: Val::Px(art.centre.x.round()), top: Val::Px(art.centre.y.round()), ..default() };
        commands.entity(root).insert((at, GlobalZIndex(170), FocusPolicy::Pass));
        for w in &spec.backdrop {
            super::spawn(&mut commands, &ctx, root, w, None, false);
        }
        let n = art.keys.len();
        let s = window.height().max(1.0) / hl::REF_H;
        for (i, &(sprite, _, at)) in art.slots.iter().enumerate().take(n) {
            let (min, size) = if spec.at_offsets() {
                // The retail icon's box at its slot offset (the shared hit test uses the same box).
                (at * s, crate::sprites::meta_in(snap.skin, sprite, crate::sprites::IDLE).map_or(Vec2::ZERO, |m| m.size) * s)
            } else {
                (spec.slot_at(i, n) * u, Vec2::splat(spec.slot * u))
            };
            let node = Node {
                position_type: PositionType::Absolute,
                left: Val::Px(min.x.round()),
                top: Val::Px(min.y.round()),
                width: Val::Px(size.x.round()),
                height: Val::Px(size.y.round()),
                ..default()
            };
            let slot = commands.spawn((node, FocusPolicy::Pass, ChildOf(root))).id();
            for w in &spec.slots {
                super::spawn(&mut commands, &ctx, slot, w, Some(Item::Slot(i)), false);
            }
        }
    }
}

/// For the pointer tests across views (in `main.rs`): an app that runs the layout's pointer with a `default` and an `attack`
/// cursor, the shared pointer systems, the menu states and a 1280x720 primary window.
#[cfg(test)]
pub(crate) fn test_app() -> (App, Entity) {
    let mut layout = hl::Layout::default();
    layout.pointer.cursors.insert(hl::DEFAULT_CURSOR.into(), hl::CursorPic { image: "cursor.png".into(), size: [8.0, 8.0], ..default() });
    layout.pointer.cursors.insert("attack".into(), hl::CursorPic { image: "attack.png".into(), size: [8.0, 8.0], ..default() });
    let mut app = App::new();
    app.add_plugins((bevy::app::TaskPoolPlugin::default(), AssetPlugin::default(), bevy::state::app::StatesPlugin))
        .init_asset::<Image>()
        .init_state::<crate::menu::Screen>()
        .add_sub_state::<crate::menu::Overlay>()
        .insert_resource(Loaded(std::sync::Arc::new(layout)))
        .init_resource::<Snap>()
        .init_resource::<crate::commands::net::NetDialog>()
        .add_systems(PostUpdate, cursor);
    crate::options_menu::pointer_plugin(&mut app);
    let window = Window { resolution: (1280, 720).into(), ..default() };
    let win = app.world_mut().spawn((window, CursorOptions::default(), PrimaryWindow)).id();
    (app, win)
}

/// The pointer seen this frame: the system pointer, or the layout's drawn one (`None`: no pointer at all).
#[cfg(test)]
pub(crate) fn seen(app: &mut App) -> Option<&'static str> {
    let world = app.world_mut();
    let system = world.query_filtered::<&CursorOptions, With<PrimaryWindow>>().single(world).unwrap().visible;
    let drawn = world.query_filtered::<&Visibility, With<LayoutCursor>>().iter(world).any(|v| *v != Visibility::Hidden);
    match (system, drawn) {
        (true, false) => Some("system"),
        (false, true) => Some("drawn"),
        (true, true) => panic!("two pointers at once"),
        (false, false) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// #984: the campaign's Crew & Arms screen covers the battle (and the drawn pointer): the system pointer shows over it, also
    /// when the frame before had a context cursor over a ship.
    #[test]
    fn the_system_pointer_shows_over_the_crew_screen() {
        let (mut app, win) = test_app();
        app.world_mut().resource_mut::<NextState<crate::menu::Screen>>().set(crate::menu::Screen::Battle);
        app.world_mut().get_mut::<Window>(win).unwrap().set_cursor_position(Some(Vec2::new(640.0, 360.0)));
        app.update();
        assert_eq!(seen(&mut app), Some("drawn"), "the battle's own pointer");
        app.insert_resource(crate::options_menu::HoverCursor(Some((hl::cursor_sprite("attack").unwrap().into(), Vec2::new(640.0, 360.0)))));
        app.insert_resource(crate::crew_arms::ScreenModel { open: true, ..default() });
        app.update();
        assert_eq!(seen(&mut app), Some("system"), "over the Crew & Arms screen");
        app.insert_resource(crate::crew_arms::ScreenModel::default());
        app.update();
        assert_eq!(seen(&mut app), Some("drawn"), "the battle's pointer is back when the screen closes");
    }

    #[test]
    fn a_cursor_puts_its_hot_point_on_the_mouse() {
        let size = Vec2::new(40.0, 40.0);
        let n = cursor_node(size, Some(Vec2::new(4.0, 2.0)), Vec2::new(100.0, 100.0), 0.5);
        assert_eq!((n.left, n.top, n.width), (Val::Px(98.0), Val::Px(99.0), Val::Px(20.0)));
        let centred = cursor_node(size, None, Vec2::new(100.0, 100.0), 1.0);
        assert_eq!((centred.left, centred.top), (Val::Px(80.0), Val::Px(80.0)));
    }

    #[test]
    fn a_retail_cursor_hangs_its_sprite_at_its_hud_offset_from_the_mouse() {
        // The classic cursor's top-left stood at the mouse plus `Offset_<sprite>` (reference px): the retail file's `hot` is minus it.
        let hot: hl::Pair = serde_json::from_value(serde_json::json!("-@Offset_Cursor")).unwrap();
        let k = hl::REF_H / hl::REF_H;
        let at = Vec2::from(hot.resolve(k, &|r| matches!(r, hl::Retail::Offset("Offset_Cursor")).then_some(Vec2::new(-16.0, -8.0))));
        // At 720 px a reference px is 0.75 window px.
        let n = cursor_node(Vec2::new(32.0, 32.0), Some(at), Vec2::new(200.0, 100.0), 720.0 / hl::REF_H);
        assert_eq!((n.left, n.top), (Val::Px(188.0), Val::Px(94.0)));
    }
}
