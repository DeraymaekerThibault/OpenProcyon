//! `screens.map` (docs/hud-layout.md): while the star map is open, the layout's map widgets are drawn instead of the classic map art.
//! Opening and closing (the `map` action, M, Esc, a click), the sounds, and what the map may show (`starmap::StarmapContents`) stay
//! in `starmap.rs`. The `chart` widget draws the playable square: the mission's backdrop, an optional grid, a picture per kind of
//! object at its place (turned with it when the layout asks), and the place names the mission shows.
use std::collections::HashMap;

use bevy::prelude::*;
use bevy::ui::FocusPolicy;

use super::spec::{ChartIcon, ChartText, Widget};
use super::{Ctx, Loaded, Snap, UNIT_H};
use crate::Library;
use crate::starmap::{MapIconKind, Starmap, StarmapContents};

#[derive(Component)]
pub(super) struct Chart {
    icons: HashMap<String, ChartIcon>,
    labels: Option<ChartText>,
    /// Half the side of the playable square in world units.
    half: f32,
}

/// Rebuilt every frame: the chart's icons and names.
#[derive(Component)]
pub(super) struct ChartDynamic;

#[allow(deprecated)] // Interaction, see pointer.rs
pub(super) fn open(
    mut commands: Commands,
    loaded: Res<Loaded>,
    assets: Res<AssetServer>,
    lib: Res<Library>,
    window: Single<&Window, With<bevy::window::PrimaryWindow>>,
    snap: Res<Snap>,
    opened: Query<(Entity, &Starmap), Added<Starmap>>,
) {
    let Ok((root, map)) = opened.single() else { return };
    // The map covers the screen and takes every click (a click closes it, in `starmap.rs`).
    commands.entity(root).insert((
        Node { position_type: PositionType::Absolute, width: Val::Percent(100.0), height: Val::Percent(100.0), overflow: Overflow::clip(), ..default() },
        Interaction::None,
        FocusPolicy::Block,
        GlobalZIndex(30),
    ));
    let ctx = Ctx {
        layout: &loaded.0,
        assets: &assets,
        u: window.height().max(1.0) / UNIT_H,
        snap: &snap,
        lib: &lib,
        class: 0,
        banks: vec![],
        map: Some((map.backdrop.clone(), map.half)),
    };
    for w in &loaded.0.screens.map {
        super::spawn(&mut commands, &ctx, root, w, None, false);
    }
}

/// The chart's fixed parts: the backdrop and the grid. Icons and names are drawn by `chart`.
pub(super) fn spawn_chart(commands: &mut Commands, c: &Ctx, id: Entity, w: &Widget) {
    let Some((backdrop, half)) = c.map.clone() else {
        warn!("HUD layout: a chart is drawn only on the map screen");
        return;
    };
    commands.entity(id).insert(Chart { icons: w.icons.clone(), labels: w.labels.clone(), half });
    let full = || Node { position_type: PositionType::Absolute, width: Val::Percent(100.0), height: Val::Percent(100.0), ..default() };
    if w.backdrop != Some(false)
        && let Some(map) = backdrop
    {
        let tint = w.own.tint.as_deref().map(super::spec::colour).unwrap_or(Color::WHITE);
        let img = ImageNode { color: tint, image_mode: NodeImageMode::Stretch, ..ImageNode::new(c.assets.load(format!("maps/{map}/backdrop.png"))) };
        commands.spawn((img, full(), ChildOf(id), FocusPolicy::Pass));
    }
    if let Some((paint, width, cells)) = &w.lines {
        let colour = super::first_colour(paint);
        let px = Val::Px((width * c.u).max(1.0).round());
        for i in 1..(*cells).max(1) {
            let at = Val::Percent(100.0 * i as f32 / *cells as f32);
            for vertical in [true, false] {
                let node = if vertical {
                    Node { position_type: PositionType::Absolute, left: at, width: px, height: Val::Percent(100.0), ..default() }
                } else {
                    Node { position_type: PositionType::Absolute, top: at, height: px, width: Val::Percent(100.0), ..default() }
                };
                commands.spawn((node, BackgroundColor(colour), ChildOf(id), FocusPolicy::Pass));
            }
        }
    }
}

fn kind_name(k: MapIconKind) -> &'static str {
    match k {
        MapIconKind::PlayerShip => "player",
        MapIconKind::AlliedShip => "ally",
        MapIconKind::EnemyShip => "enemy",
        MapIconKind::Whale => "whale",
        MapIconKind::Objective => "objective",
    }
}

/// World position (Bevy x, z) to a point in a chart of `size` px: the square's centre is the world's, north (-z) is up.
fn on_chart(p: Vec3, half: f32, size: Vec2) -> Vec2 {
    Vec2::new(p.x + half, p.z + half) / (2.0 * half) * size
}

pub(super) fn chart(
    mut commands: Commands,
    assets: Res<AssetServer>,
    loaded: Res<Loaded>,
    contents: Res<StarmapContents>,
    window: Single<&Window, With<bevy::window::PrimaryWindow>>,
    charts: Query<(Entity, &Chart, &ComputedNode)>,
    old: Query<Entity, With<ChartDynamic>>,
) {
    for e in &old {
        commands.entity(e).despawn();
    }
    let u = window.height().max(1.0) / UNIT_H;
    for (e, chart, computed) in &charts {
        let size = computed.size() * computed.inverse_scale_factor();
        for icon in &contents.icons {
            let Some(look) = chart.icons.get(kind_name(icon.kind)) else { continue };
            let at = on_chart(icon.position, chart.half, size);
            if at.x < 0.0 || at.y < 0.0 || at.x > size.x || at.y > size.y {
                continue;
            }
            let side = look.size.max(1.0) * u;
            let img = ImageNode { image_mode: NodeImageMode::Stretch, ..ImageNode::new(assets.load(look.image.clone())) };
            let node = Node {
                position_type: PositionType::Absolute,
                left: Val::Px((at.x - side / 2.0).round()),
                top: Val::Px((at.y - side / 2.0).round()),
                width: Val::Px(side.round()),
                height: Val::Px(side.round()),
                ..default()
            };
            let turn = if look.turn { UiTransform::from_rotation(Rot2::radians(-icon.yaw)) } else { UiTransform::default() };
            commands.spawn((ChartDynamic, img, node, turn, ChildOf(e), FocusPolicy::Pass));
        }
        let Some(text) = &chart.labels else { continue };
        let font =
            text.font.as_deref().and_then(|n| loaded.0.fonts.get(n).cloned().or_else(|| n.ends_with(".otf").then(|| n.to_string()))).unwrap_or_else(|| "fonts/Sans.otf".into());
        let colour = text.colour.as_deref().map(super::spec::colour).unwrap_or(Color::WHITE);
        for label in &contents.labels {
            let at = on_chart(label.position, chart.half, size);
            commands
                .spawn((
                    ChartDynamic,
                    Node {
                        position_type: PositionType::Absolute,
                        left: Val::Px(at.x.round()),
                        top: Val::Px(at.y.round()),
                        width: Val::Px(0.0),
                        justify_content: JustifyContent::Center,
                        overflow: Overflow::visible(),
                        ..default()
                    },
                    ChildOf(e),
                    FocusPolicy::Pass,
                ))
                .with_children(|p| {
                    p.spawn((
                        Text::new(label.text.clone()),
                        TextFont { font: assets.load::<Font>(font.clone()).into(), font_size: FontSize::Px(text.font_size.unwrap_or(16.0) * u), ..default() },
                        TextColor(colour),
                        TextLayout::new(Justify::Center, LineBreak::NoWrap),
                        Node { flex_shrink: 0.0, ..default() },
                    ));
                });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_world_lands_on_the_chart_with_north_up() {
        let size = Vec2::new(200.0, 100.0);
        assert_eq!(on_chart(Vec3::ZERO, 1500.0, size), Vec2::new(100.0, 50.0));
        assert_eq!(on_chart(Vec3::new(-1500.0, 0.0, -1500.0), 1500.0, size), Vec2::ZERO);
        assert!(on_chart(Vec3::new(0.0, 0.0, -750.0), 1500.0, size).y < 50.0, "north is up");
    }
}
