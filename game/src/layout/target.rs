//! Not retail: `world.target` (docs/hud-layout.md): widgets on a square box round the marked target, in place of the classic
//! chevrons. What is marked is the shared `WorldMarks::reticle` (the aimed target while the player flies the selected ship, else its
//! ordered one), so the mark shows and hides exactly as the classic chevrons do.
use bevy::prelude::*;
use bevy::ui::FocusPolicy;

use super::{Ctx, Item, Loaded, Snap, UNIT_H};
use crate::panels::WorldMarks;
use crate::{Library, Ship};

/// The mark's root: the box round the target, sized and placed every frame.
#[derive(Component)]
pub(super) struct TargetRoot;

pub(super) fn spawn(
    mut commands: Commands,
    loaded: Res<Loaded>,
    assets: Res<AssetServer>,
    lib: Res<Library>,
    window: Single<&Window, With<bevy::window::PrimaryWindow>>,
    snap: Res<Snap>,
    roots: Query<Entity, With<TargetRoot>>,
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
        refs: false,
        skin: snap.skin,
        snap: &snap,
        lib: &lib,
        ship: None,
        map: None,
        solid: false,
        fleet: 0,
        parent_h: None,
    };
    let root =
        commands.spawn((crate::Scenario, TargetRoot, Node { position_type: PositionType::Absolute, ..default() }, Visibility::Hidden, FocusPolicy::Pass, GlobalZIndex(5))).id();
    for w in &target.widgets {
        super::spawn(&mut commands, &ctx, root, w, Some(Item::Target), false);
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
    mut roots: Query<(&mut Node, &mut Visibility), With<TargetRoot>>,
) {
    let Some(spec) = loaded.0.world.target.as_ref() else { return };
    let (camera, ctf) = *cam;
    let u = window.height().max(1.0) / UNIT_H;
    let shown = marks.reticle.and_then(|e| {
        let (g, r) = match ships.get(e) {
            Ok((g, ship)) => (g, lib.classes[ship.class].radius),
            Err(_) => animals.get(e).map(|(g, a)| (g, a.radius)).ok()?,
        };
        let p = crate::view::project(camera, ctf, g.translation())?;
        let edge = crate::view::project(camera, ctf, g.translation() + ctf.right() * r).map_or(0.0, |q| (q - p).length());
        Some((p, side(edge, spec.scale, spec.min * u)))
    });
    for (mut node, mut vis) in &mut roots {
        let Some((p, side)) = shown else {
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

    #[test]
    fn the_mark_spans_the_target_and_never_shrinks_below_its_least_side() {
        assert_eq!(side(50.0, 1.5, 40.0), 150.0);
        assert_eq!(side(5.0, 1.0, 40.0), 40.0, "a far target keeps the least side");
    }
}
