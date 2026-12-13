//! `world.boarding` (docs/hud-layout.md): a widget tree over the target of every live boarding fight, `item` the fight (the retail
//! boarding status bar is `content/`'s `data/hud/retail.json`). It shows while the camera is within the part's `near` of the target,
//! and not in a cinematic, as the original's 'Max Boarding Info Visible World Distance' (PROVISIONAL: the distance is eyeballed).
use bevy::prelude::*;
use bevy::ui::FocusPolicy;

use super::{Ctx, Item, Loaded, Snap, UNIT_H};
use crate::Library;

/// A fight's root: a box of no size on the target's point; the layout's widgets hang from it by their anchors.
#[derive(Component)]
pub(super) struct Bar {
    boarder: Entity,
}

/// Builds a tree for each fight the snapshot has and none yet, and takes away the trees of fights that ended (or all of them when the
/// window's height changes: they are laid out at its size).
#[expect(clippy::too_many_arguments, reason = "a Bevy system: one parameter per query or resource it uses")]
pub(super) fn spawn(
    mut commands: Commands,
    loaded: Res<Loaded>,
    assets: Res<AssetServer>,
    lib: Res<Library>,
    window: Single<&Window, With<bevy::window::PrimaryWindow>>,
    snap: Res<Snap>,
    bars: Query<(Entity, &Bar)>,
    mut height: Local<u32>,
) {
    let Some(part) = loaded.0.world.boarding.as_ref() else { return };
    let resized = *height != window.height() as u32;
    *height = window.height() as u32;
    for (e, bar) in &bars {
        if resized || !snap.fights.contains_key(&bar.boarder) {
            commands.entity(e).despawn();
        }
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
    for &boarder in snap.fights.keys() {
        if !resized && bars.iter().any(|(_, b)| b.boarder == boarder) {
            continue;
        }
        let root = commands
            .spawn((
                crate::Scenario,
                Bar { boarder },
                Node { position_type: PositionType::Absolute, width: Val::Px(0.0), height: Val::Px(0.0), ..default() },
                // Over the labels and the HUD's panels, as the classic bar stood.
                GlobalZIndex(120),
                Visibility::Hidden,
                FocusPolicy::Pass,
            ))
            .id();
        for w in &part.widgets {
            super::spawn(&mut commands, &ctx, root, w, Some(Item::Fight(boarder)), false);
        }
    }
}

/// Stands each tree on its target's point while the camera is near it, else hides it.
#[expect(clippy::type_complexity, reason = "a Bevy system's queries")]
pub(super) fn place(
    loaded: Res<Loaded>,
    cam: Single<(&Camera, &GlobalTransform), (With<Camera3d>, With<crate::MainCamera>)>,
    mission: Option<Res<crate::rules::BattleScript>>,
    fights: Query<&crate::boarding::Boarding>,
    targets: Query<&GlobalTransform, Without<Camera3d>>,
    mut bars: Query<(&Bar, &mut Node, &mut Visibility)>,
) {
    let Some(part) = loaded.0.world.boarding.as_ref() else { return };
    let (camera, ctf) = *cam;
    let cinematic = crate::panels::cinematic(mission.as_deref());
    for (bar, mut node, mut vis) in &mut bars {
        let at = fights.get(bar.boarder).ok().and_then(|f| targets.get(f.target()).ok()).map(GlobalTransform::translation);
        let point = at.filter(|p| !cinematic && ctf.translation().distance(*p) <= part.near).and_then(|p| crate::view::project(camera, ctf, p));
        match point {
            Some(p) => {
                if node.left != Val::Px(p.x) || node.top != Val::Px(p.y) {
                    node.left = Val::Px(p.x);
                    node.top = Val::Px(p.y);
                }
                vis.set_if_neq(Visibility::Inherited);
            }
            None => {
                vis.set_if_neq(Visibility::Hidden);
            }
        }
    }
}
