//! Not retail: `world.labels` (docs/hud-layout.md): a widget tree over every ship, standing on the point above its sails, in place of the classic
//! name ribbons. Which ships get one and when it shows follow the classic banner: `WorldMarks::banners` (alive, visible to the mission,
//! seen by the player, HUD on), the `N` toggle, and 'On When Close' (within `BANNER_NEAR` of the camera). PROVISIONAL: the classic
//! banner fades over a second; a layout label appears and disappears at once, when that fade would start.
use bevy::prelude::*;
use bevy::ui::FocusPolicy;

use super::{Ctx, Item, Loaded, Snap, UNIT_H};
use crate::panels::{BANNER_NEAR, Toggles, WorldMarks, banner_height};
use crate::{Library, Ship};

/// On a ship that has its label.
#[derive(Component)]
pub(super) struct Labelled;

/// A label's root: a box of no size on the point above `ship`; the layout's widgets hang from it by their anchors.
#[derive(Component)]
pub(super) struct Label {
    ship: Entity,
}

#[expect(clippy::too_many_arguments, reason = "a Bevy system: one parameter per query or resource it uses")]
pub(super) fn spawn(
    mut commands: Commands,
    loaded: Res<Loaded>,
    assets: Res<AssetServer>,
    lib: Res<Library>,
    window: Single<&Window, With<bevy::window::PrimaryWindow>>,
    snap: Res<Snap>,
    ships: Query<Entity, (With<Ship>, Without<Labelled>)>,
    labelled: Query<Entity, With<Labelled>>,
    labels: Query<Entity, With<Label>>,
    mut height: Local<u32>,
) {
    let Some(widgets) = loaded.0.world.labels.as_ref() else { return };
    // Labels are laid out at the window's size: a new size builds them again.
    if *height != window.height() as u32 {
        *height = window.height() as u32;
        for e in &labels {
            commands.entity(e).despawn();
        }
        for e in &labelled {
            commands.entity(e).remove::<Labelled>();
        }
        return;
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
    for ship in &ships {
        commands.entity(ship).insert(Labelled);
        let root = commands
            .spawn((
                crate::Scenario,
                Label { ship },
                Node { position_type: PositionType::Absolute, width: Val::Px(0.0), height: Val::Px(0.0), ..default() },
                Visibility::Hidden,
                FocusPolicy::Pass,
            ))
            .id();
        for w in widgets {
            super::spawn(&mut commands, &ctx, root, w, Some(Item::Ship(ship)), false);
        }
    }
}

pub(super) fn place(
    mut commands: Commands,
    cam: Single<(&Camera, &GlobalTransform), (With<Camera3d>, With<crate::MainCamera>)>,
    marks: Res<WorldMarks>,
    toggles: Res<Toggles>,
    lib: Res<Library>,
    ships: Query<(&GlobalTransform, &Ship)>,
    mut labels: Query<(Entity, &Label, &mut Node, &mut Visibility)>,
) {
    let (camera, ctf) = *cam;
    for (e, label, mut node, mut vis) in &mut labels {
        let Ok((g, ship)) = ships.get(label.ship) else {
            commands.entity(e).despawn();
            continue;
        };
        let near = toggles.names && ctf.translation().distance(g.translation()) <= BANNER_NEAR;
        let point =
            (near && marks.banners.contains(&label.ship)).then(|| crate::view::project(camera, ctf, g.translation() + Vec3::Y * banner_height(&lib.classes[ship.class]))).flatten();
        match point {
            Some(p) => {
                if node.left != Val::Px(p.x.round()) || node.top != Val::Px(p.y.round()) {
                    node.left = Val::Px(p.x.round());
                    node.top = Val::Px(p.y.round());
                }
                vis.set_if_neq(Visibility::Inherited);
            }
            None => {
                vis.set_if_neq(Visibility::Hidden);
            }
        }
    }
}
