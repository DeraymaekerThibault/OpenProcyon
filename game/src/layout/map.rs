//! Not retail: `screens.map` (docs/hud-layout.md): while the star map is open, the layout's map widgets are drawn instead of the classic map art.
//! Opening and closing (the `map` action, M, Esc, a click), the sounds, and what the map may show (`starmap::StarmapContents`) stay
//! in `starmap.rs`. The `chart` widget draws the playable square: the mission's backdrop, an optional grid, a picture per kind of
//! object at its place (turned with it when the layout asks), and the place names the mission shows.
use std::collections::HashMap;

use bevy::prelude::*;
use bevy::ui::FocusPolicy;

use super::{Ctx, Loaded, Snap, UNIT_H};
use crate::Library;
use crate::hud_layout::{ChartText, Widget};
use crate::starmap::{MapIconKind, Starmap, StarmapContents};

#[derive(Component)]
pub(super) struct Chart {
    /// Per kind of object: its picture, side in layout units and whether it turns with the object.
    icons: HashMap<&'static str, (Handle<Image>, f32, bool)>,
    labels: Option<ChartText>,
    /// Half the side of the playable square in world units.
    half: f32,
    /// The place names drawn, as (text, px position): they are built again only when these change.
    drawn_labels: Vec<(String, [i32; 2])>,
}

/// Icon `n` of a chart: the chart keeps as many as it has ever needed and moves them, hiding the ones not used this frame.
#[derive(Component)]
pub(super) struct ChartIconSlot(usize);

/// A place name on a chart.
#[derive(Component)]
pub(super) struct ChartLabel;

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
        ship: None,
        map: Some((map.backdrop.clone(), map.half)),
        solid: true,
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
    let icons = KINDS.iter().filter_map(|(k, _)| w.icons.get(*k).map(|i| (*k, (c.assets.load(i.image.clone()), i.size.max(1.0), i.turn)))).collect();
    commands.entity(id).insert(Chart { icons, labels: w.labels.clone(), half, drawn_labels: vec![] });
    let full = || Node { position_type: PositionType::Absolute, width: Val::Percent(100.0), height: Val::Percent(100.0), ..default() };
    if w.backdrop != Some(false)
        && let Some(map) = backdrop
    {
        let tint = w.own.tint.as_deref().map(crate::hud_layout::colour).unwrap_or(Color::WHITE);
        let img = ImageNode { color: tint, image_mode: NodeImageMode::Stretch, ..ImageNode::new(c.assets.load(format!("maps/{map}/backdrop.png"))) };
        commands.spawn((img, full(), ChildOf(id), FocusPolicy::Pass));
    }
    if let Some((paint, width, cells)) = &w.lines {
        let colour = super::first_colour(paint, c.snap, None);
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

/// The layout's name of each kind of map object.
const KINDS: [(&str, MapIconKind); 5] = [
    ("player", MapIconKind::PlayerShip),
    ("ally", MapIconKind::AlliedShip),
    ("enemy", MapIconKind::EnemyShip),
    ("whale", MapIconKind::Whale),
    ("objective", MapIconKind::Objective),
];

fn kind_name(k: MapIconKind) -> &'static str {
    KINDS.iter().find(|(_, kind)| *kind == k).map_or("", |(n, _)| n)
}

/// World position (Bevy x, z) to a point in a chart of `size` px: the square's centre is the world's, north (-z) is up.
fn on_chart(p: Vec3, half: f32, size: Vec2) -> Vec2 {
    Vec2::new(p.x + half, p.z + half) / (2.0 * half) * size
}

/// The chart's icons and place names this frame. Icons are kept and moved (one slot per icon); place names are built again only
/// when what they say or where they stand changes.
pub(super) fn chart(
    mut commands: Commands,
    assets: Res<AssetServer>,
    loaded: Res<Loaded>,
    contents: Res<StarmapContents>,
    window: Single<&Window, With<bevy::window::PrimaryWindow>>,
    mut charts: Query<(Entity, &mut Chart, &ComputedNode, Option<&Children>)>,
    mut slots: Query<(&ChartIconSlot, &mut Node, &mut ImageNode, &mut UiTransform, &mut Visibility)>,
    labels: Query<Entity, With<ChartLabel>>,
) {
    let u = window.height().max(1.0) / UNIT_H;
    for (e, mut chart, computed, children) in &mut charts {
        let size = computed.size() * computed.inverse_scale_factor();
        // This frame's icons: (picture, px box, turn).
        let wanted: Vec<(Handle<Image>, Rect, Option<f32>)> = contents
            .icons
            .iter()
            .filter_map(|icon| {
                let (image, side, turn) = chart.icons.get(kind_name(icon.kind))?;
                let at = on_chart(icon.position, chart.half, size);
                let inside = at.x >= 0.0 && at.y >= 0.0 && at.x <= size.x && at.y <= size.y;
                inside.then(|| (image.clone(), Rect::from_center_size(at, Vec2::splat(side * u)), turn.then_some(icon.yaw)))
            })
            .collect();
        let mut have = 0;
        for child in children.into_iter().flat_map(|c| c.iter()) {
            let Ok((ChartIconSlot(i), mut node, mut img, mut turn, mut vis)) = slots.get_mut(child) else { continue };
            have = have.max(i + 1);
            let Some((image, rect, yaw)) = wanted.get(*i) else {
                vis.set_if_neq(Visibility::Hidden);
                continue;
            };
            vis.set_if_neq(Visibility::Inherited);
            if img.image != *image {
                img.image = image.clone();
            }
            let next = icon_node(*rect);
            if *node != next {
                *node = next;
            }
            let rot = UiTransform::from_rotation(Rot2::radians(-yaw.unwrap_or(0.0)));
            if *turn != rot {
                *turn = rot;
            }
        }
        for (i, (image, rect, yaw)) in wanted.iter().enumerate().skip(have) {
            let img = ImageNode { image_mode: NodeImageMode::Stretch, ..ImageNode::new(image.clone()) };
            let turn = UiTransform::from_rotation(Rot2::radians(-yaw.unwrap_or(0.0)));
            commands.spawn((ChartIconSlot(i), img, icon_node(*rect), turn, Visibility::Inherited, ChildOf(e), FocusPolicy::Pass));
        }
        let Some(text) = chart.labels.clone() else { continue };
        let drawn: Vec<(String, [i32; 2])> = contents
            .labels
            .iter()
            .map(|l| {
                let at = on_chart(l.position, chart.half, size).round();
                (l.text.clone(), [at.x as i32, at.y as i32])
            })
            .collect();
        if drawn == chart.drawn_labels {
            continue;
        }
        for child in children.into_iter().flat_map(|c| c.iter()) {
            if labels.contains(child) {
                commands.entity(child).despawn();
            }
        }
        let font = super::font_path(&loaded.0, text.font.as_deref());
        let colour = text.colour.as_deref().map(crate::hud_layout::colour).unwrap_or(Color::WHITE);
        for (label, [x, y]) in &drawn {
            commands
                .spawn((
                    ChartLabel,
                    Node {
                        position_type: PositionType::Absolute,
                        left: Val::Px(*x as f32),
                        top: Val::Px(*y as f32),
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
                        Text::new(label.clone()),
                        TextFont { font: assets.load::<Font>(font.clone()).into(), font_size: FontSize::Px(text.font_size.unwrap_or(16.0) * u), ..default() },
                        TextColor(colour),
                        TextLayout::new(Justify::Center, LineBreak::NoWrap),
                        Node { flex_shrink: 0.0, ..default() },
                    ));
                });
        }
        chart.drawn_labels = drawn;
    }
}

/// An icon's node: its box in the chart, in px.
fn icon_node(r: Rect) -> Node {
    Node {
        position_type: PositionType::Absolute,
        left: Val::Px(r.min.x.round()),
        top: Val::Px(r.min.y.round()),
        width: Val::Px(r.width().round()),
        height: Val::Px(r.height().round()),
        ..default()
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
