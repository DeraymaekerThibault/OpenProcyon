//! Not retail: `screens.messages` (docs/hud-layout.md "Messages"): the lines drawn over the whole window whatever the battle HUD
//! shows, on a root of their own that the shared HUD systems do not hide, built whether or not the player's ship exists. What they
//! say and when they show is shared (`rules::MissionScreen`, `commands::net::BattleNotice`, `scenario::EndLine`, `loading::Loading`);
//! the layout only says how they look.
use bevy::prelude::*;
use bevy::ui::FocusPolicy;

use super::{Ctx, Loaded, Snap, UNIT_H};
use crate::Library;

/// The message layer's root: above the battle HUD, the chat panel and the star map, below the options menu (170) and the cursor (180).
#[derive(Component)]
pub(super) struct MessagesRoot;
const Z: i32 = 160;

/// Builds `screens.messages` once a battle, again when the window's height or the player's art set changes (a restart despawns it
/// with the `Scenario`).
pub(super) fn build(
    mut commands: Commands,
    loaded: Res<Loaded>,
    assets: Res<AssetServer>,
    lib: Res<Library>,
    window: Single<&Window, With<bevy::window::PrimaryWindow>>,
    snap: Res<Snap>,
    old: Query<Entity, With<MessagesRoot>>,
    mut last: Local<(u32, &'static str)>,
) {
    let now = (window.height() as u32, snap.skin);
    if *last == now && !old.is_empty() || loaded.0.screens.messages.is_empty() {
        return;
    }
    *last = now;
    for e in &old {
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
        parent_h: Some(super::screen_h()),
        screen: window.size(),
    };
    let node = Node { position_type: PositionType::Absolute, width: Val::Percent(100.0), height: Val::Percent(100.0), ..default() };
    let root = commands.spawn((crate::Scenario, MessagesRoot, node, GlobalZIndex(Z), FocusPolicy::Pass)).id();
    for w in &loaded.0.screens.messages {
        super::spawn(&mut commands, &ctx, root, w, None, false);
    }
}
