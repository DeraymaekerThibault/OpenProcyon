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
    mut shown: Query<(&mut Node, &mut ImageNode, &mut Visibility), With<LayoutCursor>>,
    mut current: Local<String>,
) {
    let cursors = &loaded.0.pointer.cursors;
    // No pointer over a loading battle's cover (input is dropped until it lifts); none under a network dialog either, which is drawn
    // above it: the system pointer shows there (#849).
    let in_battle = crate::menu::battle_owns_pointer(*state.get(), ig.page(), dialog.is_some_and(|d| d.0.is_some())) && loading.is_none();
    let pick = match hover.0 {
        Some((sprite, at)) => hl::cursor_key(sprite).and_then(|k| cursors.get(k).map(|c| (k, c, at))),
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
        refs: false,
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

#[cfg(test)]
mod tests {
    use super::*;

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

    /// The pointer seen this frame: the system pointer, or the layout's drawn one (`None`: no pointer at all).
    fn seen(app: &mut App) -> Option<&'static str> {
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

    /// #849: over every button of the report panel the system pointer shows, both the match's offer (over a battle, with its
    /// Connection Lost dialog) and the crash's (on the main menu), even when the battle's pointer was hidden for a ship just before.
    #[test]
    fn the_pointer_shows_over_every_button_of_the_report_panel() {
        use crate::classic::report::{buttons, canvas_to_window};
        use crate::commands::net::{DialogKind, NetDialog};
        use crate::menu::Screen;
        use crate::report::{Hide, Offer, Sending, Why, build};
        let mut layout = hl::Layout::default();
        layout.pointer.cursors.insert(hl::DEFAULT_CURSOR.into(), hl::CursorPic { image: "cursor.png".into(), size: [8.0, 8.0], ..default() });
        layout.pointer.cursors.insert("attack".into(), hl::CursorPic { image: "attack.png".into(), size: [8.0, 8.0], ..default() });
        let mut app = App::new();
        app.add_plugins((bevy::app::TaskPoolPlugin::default(), AssetPlugin::default(), bevy::state::app::StatesPlugin))
            .init_asset::<Image>()
            .init_state::<Screen>()
            .add_sub_state::<crate::menu::Overlay>()
            .insert_resource(Loaded(std::sync::Arc::new(layout)))
            .init_resource::<Snap>()
            .init_resource::<NetDialog>()
            .add_systems(PostUpdate, cursor);
        crate::options_menu::pointer_plugin(&mut app);
        let window = Window { resolution: (1280, 720).into(), ..default() };
        let win = app.world_mut().spawn((window, CursorOptions::default(), PrimaryWindow)).id();
        let at = |app: &mut App, p: Vec2| app.world_mut().get_mut::<Window>(win).unwrap().set_cursor_position(Some(p));
        let report = || build(None, None, "openprocyon.log", "INFO hello\n", &[], &Hide::default());

        // In a battle the layout draws the pointer and the system one hides; over an enemy, its attack cursor.
        app.world_mut().resource_mut::<NextState<Screen>>().set(Screen::Battle);
        at(&mut app, Vec2::new(640.0, 360.0));
        app.update();
        assert_eq!(seen(&mut app), Some("drawn"), "the battle's own pointer");
        let attack = (hl::cursor_sprite("attack").unwrap(), Vec2::new(640.0, 100.0));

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
                app.insert_resource(crate::options_menu::HoverCursor(Some(attack)));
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
