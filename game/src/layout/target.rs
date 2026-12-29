//! `world.target` (docs/hud-layout.md): widgets on a square box round the marked target, and retail sprite `corners` (the retail
//! chevrons are `content/`'s `data/hud/retail.json`). What is marked is the shared `WorldMarks::reticle` (the aimed target while the
//! player flies the selected ship, else its ordered one).
use bevy::prelude::*;
use bevy::ui::FocusPolicy;

use super::{Ctx, Item, Loaded, Snap, UNIT_H};
use crate::panels::WorldMarks;
use crate::{Library, Ship};

/// The mark's root: the box round the target, sized and placed every frame.
#[derive(Component)]
pub(super) struct TargetRoot;

/// One of the four `corners` (0 bottom-left, then clockwise a quarter turn each), its sprite in it by shares so it turns about the
/// box centre. Sized and placed every frame.
#[derive(Component)]
pub(super) struct TargetCorner(usize);

pub(super) fn spawn(
    mut commands: Commands,
    loaded: Res<Loaded>,
    assets: Res<AssetServer>,
    lib: Res<Library>,
    window: Single<&Window, With<bevy::window::PrimaryWindow>>,
    snap: Res<Snap>,
    roots: Query<Entity, Or<(With<TargetRoot>, With<TargetCorner>)>>,
    mut height: Local<u32>,
) {
    let Some(target) = loaded.0.world.target.as_ref() else { return };
    // Laid out at the window's size: a new size builds it again.
    let h = window.height() as u32;
    if *height == h && !roots.is_empty() {
        return;
    }
    *height = h;
    for e in &roots {
        commands.entity(e).despawn();
    }
    let ctx = Ctx {
        layout: &loaded.0,
        assets: &assets,
        u: window.height().max(1.0) / UNIT_H,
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
    let root =
        commands.spawn((crate::Scenario, TargetRoot, Node { position_type: PositionType::Absolute, ..default() }, Visibility::Hidden, FocusPolicy::Pass, GlobalZIndex(5))).id();
    for w in &target.widgets {
        super::spawn(&mut commands, &ctx, root, w, Some(Item::Target), false);
    }
    // The sprite's own picture belongs at the bottom-left; the others are it turned a quarter, a half and three quarters.
    let art = target.corners.as_ref().and_then(|c| crate::sprites::sprite_in(&assets, snap.skin, &c.sprite, crate::sprites::IDLE));
    if let Some(art) = art {
        let [left, top, width, height] = art.own().fractions();
        for i in 0..4 {
            let turn = UiTransform::from_rotation(Rot2::degrees(-90.0 * i as f32));
            let corner = (TargetCorner(i), crate::Scenario, Node { position_type: PositionType::Absolute, ..default() }, turn, Visibility::Hidden, FocusPolicy::Pass);
            commands.spawn((corner, GlobalZIndex(5))).with_children(|c| {
                c.spawn((art.image_node(), Node { position_type: PositionType::Absolute, left, top, width, height, ..default() }, FocusPolicy::Pass));
            });
        }
    }
}

/// The box: centred on the target, as wide as its hull on screen times `scale`, at least `min` units.
#[expect(clippy::too_many_arguments, reason = "a Bevy system: one parameter per query or resource it uses")]
pub(super) fn place(
    loaded: Res<Loaded>,
    window: Single<&Window, With<bevy::window::PrimaryWindow>>,
    cam: Single<(&Camera, &GlobalTransform), (With<Camera3d>, With<crate::MainCamera>)>,
    marks: Res<WorldMarks>,
    lib: Res<Library>,
    ships: Query<(&GlobalTransform, &Ship)>,
    animals: Query<(&GlobalTransform, &crate::environment::SpaceAnimal)>,
    mut roots: Query<(&mut Node, &mut Visibility), (With<TargetRoot>, Without<TargetCorner>)>,
    mut corners: Query<(&TargetCorner, &mut Node, &mut Visibility), Without<TargetRoot>>,
) {
    let Some(spec) = loaded.0.world.target.as_ref() else { return };
    let (camera, ctf) = *cam;
    let u = window.height().max(1.0) / crate::hud_layout::units_h(spec.units.as_deref()).unwrap_or(UNIT_H);
    let shown = marks.reticle.and_then(|e| {
        let (g, r) = match ships.get(e) {
            Ok((g, ship)) => (g, lib.classes[ship.class].radius),
            Err(_) => animals.get(e).map(|(g, a)| (g, a.radius)).ok()?,
        };
        let p = crate::view::project(camera, ctf, g.translation())?;
        let edge = crate::view::project(camera, ctf, g.translation() + ctf.right() * r).map_or(0.0, |q| (q - p).length());
        Some((p, side(edge, spec.scale, spec.min * u), edge))
    });
    for (TargetCorner(i), mut node, mut vis) in &mut corners {
        let (Some((p, _, edge)), Some(c)) = (shown, spec.corners.as_ref()) else {
            vis.set_if_neq(Visibility::Hidden);
            continue;
        };
        let (side, out) = c.place(edge / u);
        let corner = [Vec2::new(-1.0, 1.0), Vec2::new(-1.0, -1.0), Vec2::new(1.0, -1.0), Vec2::new(1.0, 1.0)][*i];
        let at = p + corner * out * u - Vec2::splat(side * u / 2.0);
        let want = (Val::Px(at.x), Val::Px(at.y), Val::Px(side * u));
        if (node.left, node.top, node.width) != want {
            (node.left, node.top, node.width, node.height) = (want.0, want.1, want.2, want.2);
        }
        vis.set_if_neq(Visibility::Inherited);
    }
    for (mut node, mut vis) in &mut roots {
        let Some((p, side, _)) = shown else {
            vis.set_if_neq(Visibility::Hidden);
            continue;
        };
        let (left, top, size) = (Val::Px((p.x - side / 2.0).round()), Val::Px((p.y - side / 2.0).round()), Val::Px(side.round()));
        if (node.left, node.top, node.width, node.height) != (left, top, size, size) {
            (node.left, node.top, node.width, node.height) = (left, top, size, size);
        }
        vis.set_if_neq(Visibility::Inherited);
    }
}

/// The mark's side in window px: the target's width on screen (`edge` is its radius) times `scale`, at least `min`.
fn side(edge: f32, scale: f32, min: f32) -> f32 {
    (2.0 * edge * scale).max(min)
}

#[cfg(test)]
mod tests {
    use super::side;
    use crate::hud_layout::Corners;

    #[test]
    fn the_mark_spans_the_target_and_never_shrinks_below_its_least_side() {
        assert_eq!(side(50.0, 1.5, 40.0), 150.0);
        assert_eq!(side(5.0, 1.0, 40.0), 40.0, "a far target keeps the least side");
    }

    #[test]
    fn retail_corners_grow_with_the_target_between_their_least_and_most_side() {
        // The classic chevrons, in reference px: side clamp(0.3 r, 16, 40), centre 0.8 max(r, 20) + 0.2 side out along each axis.
        let c = Corners { sprite: "S".into(), size: [0.3, 16.0, 40.0], from: [0.8, 20.0, 0.2] };
        let near = |(a, b): (f32, f32), (x, y): (f32, f32)| (a - x).abs() < 1e-3 && (b - y).abs() < 1e-3;
        assert!(near(c.place(10.0), (16.0, 0.8 * 20.0 + 0.2 * 16.0)), "a far target: the least side, at least 20 out");
        assert!(near(c.place(100.0), (30.0, 80.0 + 6.0)));
        assert!(near(c.place(1000.0), (40.0, 800.0 + 8.0)), "a near one: the most side");
    }
}
