//! `screens.map` (docs/hud-layout.md): the star map's widgets, drawn while it is open (the retail map: `content/data/hud/retail.json`).
//! Opening and closing (the `map` action, M, Esc, a click), the sounds, and what the map may show (`starmap::StarmapContents`) stay
//! in `starmap.rs`. The `chart` widget draws the playable square: the mission's backdrop, an optional grid, a picture per kind of
//! object at its place (a picture, or a retail sprite's frames on the game or the real clock, turned with it when the layout asks), and the place names the mission shows. A widget with `reveal` fades in,
//! children and all, over its share of the map's open animation, whose length is the original's (`starmap::OPEN_SECS`).
use std::collections::HashMap;

use bevy::prelude::*;
use bevy::ui::{BackgroundGradient, BorderGradient, BoxShadow, FocusPolicy, Gradient, ShadowStyle};

use super::{Ctx, Loaded, Snap, UNIT_H};
use crate::Library;
use crate::hud_layout::{ChartText, Widget};
use crate::starmap::{MapIconKind, Starmap, StarmapContents};

/// One kind's picture: a picture file, or a retail sprite's frames (trim-aware, in their untrimmed box).
enum IconArt {
    Image(Handle<Image>),
    Sprite { frames: Vec<crate::sprites::Sprite>, fps: f32, real: bool },
}

struct IconSpec {
    art: IconArt,
    /// The side of the icon's box in the chart's units; 0: a sprite's own untrimmed size.
    size: f32,
    /// Turned with the object's heading.
    turn: bool,
}

#[derive(Component)]
pub(super) struct Chart {
    icons: HashMap<&'static str, IconSpec>,
    labels: Option<ChartText>,
    /// Half the side of the playable square in world units.
    half: f32,
    /// Units per window height of the chart's lengths (icon sides, the names' font size).
    unit_h: f32,
    /// The place names drawn, as (text, px position): they are built again only when these change.
    drawn_labels: Vec<(String, [i32; 2])>,
}

/// Icon `n` of a chart: the chart keeps as many as it has ever needed and moves them, hiding the ones not used this frame. Its node
/// is the icon's box (turned with the object); its one child draws the picture.
#[derive(Component)]
pub(super) struct ChartIconSlot(usize);

/// The picture of a `ChartIconSlot`.
#[derive(Component)]
pub(super) struct ChartIconArt;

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
        units: UNIT_H,
        skin: snap.skin,
        snap: &snap,
        lib: &lib,
        ship: None,
        map: Some((map.backdrop.clone(), map.half)),
        solid: true,
        fleet: 0,
        players: 0,
        parent_h: None,
        screen: window.size(),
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
    let skin = crate::hud_layout::skin_of(w.skin.as_deref(), c.skin);
    let icons = KINDS
        .iter()
        .filter_map(|(k, _)| {
            let i = w.icons.get(*k)?;
            let art = match &i.sprite {
                // Every frame is loaded now and held, so a frame shows the first time it is due; a kind the art set lacks is not drawn.
                Some(_) => {
                    let frames: Vec<_> = i.frame_names().iter().filter_map(|n| crate::sprites::sprite_in(c.assets, skin, n, crate::sprites::IDLE)).collect();
                    if frames.is_empty() {
                        return None;
                    }
                    IconArt::Sprite { frames, fps: i.fps.unwrap_or(0.0), real: i.clock.as_deref() == Some("real") }
                }
                None => IconArt::Image(c.assets.load(i.image.clone())),
            };
            let size = if i.sprite.is_some() { i.size.max(0.0) } else { i.size.max(1.0) };
            Some((*k, IconSpec { art, size, turn: i.turn }))
        })
        .collect();
    commands.entity(id).insert(Chart { icons, labels: w.labels.clone(), half, unit_h: c.unit_h(), drawn_labels: vec![] });
    let full = || Node { position_type: PositionType::Absolute, width: Val::Percent(100.0), height: Val::Percent(100.0), ..default() };
    if w.backdrop != Some(false)
        && let Some(map) = backdrop
    {
        let tint = c.snap.tint_of(w.own.tint.as_ref(), None);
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

/// An icon drawn this frame: its picture and the part of it shown, the picture's place in the icon's box (shares of it), the box in
/// px in the chart, and the heading it turns by.
type Wanted = (Handle<Image>, Option<Rect>, [Val; 4], Rect, Option<f32>);

/// The icon `spec` draws now for an object at `at` (px in the chart) heading `yaw`; `u` is px per chart unit, `s` px per reference px.
fn icon_now(spec: &IconSpec, at: Vec2, yaw: f32, u: f32, s: f32, snap: &Snap) -> Option<Wanted> {
    let turn = spec.turn.then_some(yaw);
    let whole = [Val::Percent(0.0), Val::Percent(0.0), Val::Percent(100.0), Val::Percent(100.0)];
    match &spec.art {
        IconArt::Image(image) => Some((image.clone(), None, whole, Rect::from_center_size(at, Vec2::splat(spec.size * u)), turn)),
        IconArt::Sprite { frames, fps, real } => {
            // Counted in frame lengths, as the classic map counted its 0.1 s frames.
            let clock = if *real { snap.real_clock } else { snap.clock };
            let n = if *fps > 0.0 { (clock / (1.0 / fps)) as usize % frames.len() } else { 0 };
            let sprite = frames.get(n)?;
            let size = if spec.size > 0.0 { Vec2::splat(spec.size * u) } else { sprite.size * s };
            let view = sprite.own();
            Some((sprite.image.clone(), view.rect, view.fractions(), Rect::from_center_size(at, size), turn))
        }
    }
}

/// The chart's icons and place names this frame. Icons are kept and moved (one slot per icon); place names are built again only
/// when what they say or where they stand changes.
#[allow(clippy::too_many_arguments)]
pub(super) fn chart(
    mut commands: Commands,
    assets: Res<AssetServer>,
    loaded: Res<Loaded>,
    snap: Res<Snap>,
    contents: Res<StarmapContents>,
    window: Single<&Window, With<bevy::window::PrimaryWindow>>,
    mut charts: Query<(Entity, &mut Chart, &ComputedNode, Option<&Children>)>,
    mut slots: Query<(&ChartIconSlot, &mut Node, &mut UiTransform, &mut Visibility, &Children), Without<ChartIconArt>>,
    mut arts: Query<(&mut ImageNode, &mut Node), (With<ChartIconArt>, Without<ChartIconSlot>)>,
    labels: Query<Entity, With<ChartLabel>>,
) {
    let s = window.height().max(1.0) / crate::hud_layout::REF_H;
    for (e, mut chart, computed, children) in &mut charts {
        let u = window.height().max(1.0) / chart.unit_h;
        let size = computed.size() * computed.inverse_scale_factor();
        let wanted: Vec<Wanted> = contents
            .icons
            .iter()
            .filter_map(|icon| {
                let spec = chart.icons.get(kind_name(icon.kind))?;
                let at = on_chart(icon.position, chart.half, size);
                let inside = at.x >= 0.0 && at.y >= 0.0 && at.x <= size.x && at.y <= size.y;
                inside.then(|| icon_now(spec, at, icon.yaw, u, s, &snap)).flatten()
            })
            .collect();
        let mut have = 0;
        for child in children.into_iter().flat_map(|c| c.iter()) {
            let Ok((ChartIconSlot(i), mut node, mut turn, mut vis, inner)) = slots.get_mut(child) else { continue };
            have = have.max(i + 1);
            let Some((image, rect, place, r, yaw)) = wanted.get(*i) else {
                vis.set_if_neq(Visibility::Hidden);
                continue;
            };
            vis.set_if_neq(Visibility::Inherited);
            let next = icon_node(*r);
            if *node != next {
                *node = next;
            }
            let rot = UiTransform::from_rotation(Rot2::radians(-yaw.unwrap_or(0.0)));
            if *turn != rot {
                *turn = rot;
            }
            let Some(Ok((mut img, mut art))) = inner.iter().next().map(|a| arts.get_mut(a)) else { continue };
            if img.image != *image {
                img.image = image.clone();
            }
            if img.rect != *rect {
                img.rect = *rect;
            }
            let next = art_node(*place);
            if *art != next {
                *art = next;
            }
        }
        for (i, (image, rect, place, r, yaw)) in wanted.iter().enumerate().skip(have) {
            let turn = UiTransform::from_rotation(Rot2::radians(-yaw.unwrap_or(0.0)));
            let img = ImageNode { image_mode: NodeImageMode::Stretch, rect: *rect, ..ImageNode::new(image.clone()) };
            commands.spawn((ChartIconSlot(i), icon_node(*r), turn, Visibility::Inherited, ChildOf(e), FocusPolicy::Pass)).with_children(|slot| {
                slot.spawn((ChartIconArt, img, art_node(*place), FocusPolicy::Pass));
            });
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

/// `reveal`: the widget and its children fade in over `[from, to]` of the open animation.
#[derive(Component)]
pub(super) struct Reveal {
    pub from: f32,
    pub to: f32,
}

/// Every colour a node draws with.
#[derive(Clone, PartialEq, Default)]
struct Paints {
    background: Option<BackgroundColor>,
    border: Option<BorderColor>,
    image: Option<Color>,
    text: Option<Color>,
    shadow: Option<BoxShadow>,
    background_gradient: Option<BackgroundGradient>,
    border_gradient: Option<BorderGradient>,
}

fn faded(c: Color, k: f32) -> Color {
    c.with_alpha(c.alpha() * k)
}

fn faded_gradients(gs: &[Gradient], k: f32) -> Vec<Gradient> {
    gs.iter()
        .cloned()
        .map(|mut g| {
            match &mut g {
                Gradient::Linear(l) => l.stops.iter_mut().for_each(|s| s.color = faded(s.color, k)),
                Gradient::Radial(r) => r.stops.iter_mut().for_each(|s| s.color = faded(s.color, k)),
                Gradient::Conic(c) => c.stops.iter_mut().for_each(|s| s.color = faded(s.color, k)),
            }
            g
        })
        .collect()
}

impl Paints {
    /// The same paints at `k` of their alpha.
    fn faded(&self, k: f32) -> Paints {
        Paints {
            background: self.background.map(|b| BackgroundColor(faded(b.0, k))),
            border: self.border.map(|b| BorderColor { top: faded(b.top, k), right: faded(b.right, k), bottom: faded(b.bottom, k), left: faded(b.left, k) }),
            image: self.image.map(|c| faded(c, k)),
            text: self.text.map(|c| faded(c, k)),
            shadow: self.shadow.as_ref().map(|s| BoxShadow(s.0.iter().map(|x| ShadowStyle { color: faded(x.color, k), ..*x }).collect())),
            background_gradient: self.background_gradient.as_ref().map(|g| BackgroundGradient(faded_gradients(&g.0, k))),
            border_gradient: self.border_gradient.as_ref().map(|g| BorderGradient(faded_gradients(&g.0, k))),
        }
    }
}

/// A node being faded in: the paints the view gave it, and the faded ones last written (a node the view paints again meanwhile, on
/// hover say, has new paints to fade).
#[derive(Component)]
pub(super) struct Fading {
    base: Paints,
    written: Paints,
}

pub(super) type PaintQuery<'a> = (
    Option<&'a mut BackgroundColor>,
    Option<&'a mut BorderColor>,
    Option<&'a mut ImageNode>,
    Option<&'a mut TextColor>,
    Option<&'a mut BoxShadow>,
    Option<&'a mut BackgroundGradient>,
    Option<&'a mut BorderGradient>,
    Option<&'a mut Fading>,
);

/// The open animation: each node under the map at the product of its own and its parents' `reveal` alphas, until the map is open.
pub(super) fn reveal(
    mut commands: Commands,
    time: Res<Time<Real>>,
    maps: Query<(Entity, &Starmap)>,
    reveals: Query<&Reveal>,
    children: Query<&Children>,
    mut paints: Query<PaintQuery>,
    mut finished: Local<Option<Entity>>,
) {
    let Ok((root, map)) = maps.single() else { return };
    if *finished == Some(root) {
        return;
    }
    let t = map.opening(time.elapsed_secs());
    let own = |e: Entity| reveals.get(e).map_or(1.0, |r| crate::starmap::reveal(t, r.from, r.to));
    fade_tree(&mut commands, root, 1.0, &own, &children, &mut paints);
    if t >= 1.0 {
        *finished = Some(root);
    }
}

/// Fades the tree under `root` to `alpha` of the paints the view gave it, each node also at its own share `own(node)` and its
/// parents'. A node at full alpha gets its paints back (and loses its `Fading`).
pub(super) fn fade_tree(commands: &mut Commands, root: Entity, alpha: f32, own: &dyn Fn(Entity) -> f32, children: &Query<&Children>, paints: &mut Query<PaintQuery>) {
    let mut stack = vec![(root, alpha)];
    while let Some((e, mut k)) = stack.pop() {
        k *= own(e);
        if let Ok((bg, border, img, text, shadow, bgg, bdg, fading)) = paints.get_mut(e) {
            let now = Paints {
                background: bg.as_deref().copied(),
                border: border.as_deref().copied(),
                image: img.as_ref().map(|i| i.color),
                text: text.as_ref().map(|t| t.0),
                shadow: shadow.as_deref().cloned(),
                background_gradient: bgg.as_deref().cloned(),
                border_gradient: bdg.as_deref().cloned(),
            };
            let base = match &fading {
                Some(f) if f.written == now => f.base.clone(),
                _ => now.clone(),
            };
            if k < 1.0 || fading.is_some() {
                let out = base.faded(k);
                if let (Some(mut c), Some(v)) = (bg, out.background) {
                    *c = v;
                }
                if let (Some(mut c), Some(v)) = (border, out.border) {
                    *c = v;
                }
                if let (Some(mut c), Some(v)) = (img, out.image) {
                    c.color = v;
                }
                if let (Some(mut c), Some(v)) = (text, out.text) {
                    c.0 = v;
                }
                if let (Some(mut c), Some(v)) = (shadow, out.shadow.clone()) {
                    *c = v;
                }
                if let (Some(mut c), Some(v)) = (bgg, out.background_gradient.clone()) {
                    *c = v;
                }
                if let (Some(mut c), Some(v)) = (bdg, out.border_gradient.clone()) {
                    *c = v;
                }
                match (fading, k < 1.0) {
                    (Some(mut f), true) => *f = Fading { base, written: out },
                    (None, true) => {
                        commands.entity(e).insert(Fading { base, written: out });
                    }
                    (_, false) => {
                        commands.entity(e).remove::<Fading>();
                    }
                }
            }
        }
        stack.extend(children.get(e).into_iter().flat_map(|c| c.iter()).map(|c| (c, k)));
    }
}

/// An icon's picture in its box: its left, top, width and height as shares of the box.
fn art_node([left, top, width, height]: [Val; 4]) -> Node {
    Node { position_type: PositionType::Absolute, left, top, width, height, ..default() }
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
    fn a_reveal_fades_its_widget_and_children_in_over_its_share_of_the_open() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins).add_systems(Update, reveal);
        let now = app.world().resource::<Time<Real>>().elapsed_secs();
        let map = app.world_mut().spawn(Starmap { opened: now + 100.0, half: 1.0, backdrop: None }).id();
        let panel = app.world_mut().spawn((Reveal { from: 0.0, to: 1.0 }, BackgroundColor(Color::srgba(1.0, 0.0, 0.0, 0.8)), ChildOf(map))).id();
        let text = app.world_mut().spawn((TextColor(Color::WHITE), ChildOf(panel))).id();
        let plain = app.world_mut().spawn((BackgroundColor(Color::BLACK), ChildOf(map))).id();
        app.update();
        let alpha = |app: &App, e| app.world().get::<BackgroundColor>(e).map(|b| b.0.alpha());
        assert_eq!(alpha(&app, panel), Some(0.0), "not open yet: hidden");
        assert_eq!(app.world().get::<TextColor>(text).unwrap().0.alpha(), 0.0, "children fade with their widget");
        assert_eq!(alpha(&app, plain), Some(1.0), "a widget without reveal shows at once");
        app.world_mut().get_mut::<Starmap>(map).unwrap().opened = now - 10.0;
        app.update();
        assert_eq!(alpha(&app, panel), Some(0.8), "open: the panel's own alpha is back");
        assert_eq!(app.world().get::<TextColor>(text).unwrap().0.alpha(), 1.0);
        assert!(app.world().get::<Fading>(panel).is_none());
    }

    #[test]
    fn the_world_lands_on_the_chart_with_north_up() {
        let size = Vec2::new(200.0, 100.0);
        assert_eq!(on_chart(Vec3::ZERO, 1500.0, size), Vec2::new(100.0, 50.0));
        assert_eq!(on_chart(Vec3::new(-1500.0, 0.0, -1500.0), 1500.0, size), Vec2::ZERO);
        assert!(on_chart(Vec3::new(0.0, 0.0, -750.0), 1500.0, size).y < 50.0, "north is up");
    }

    #[test]
    #[ignore = "needs imported assets"]
    fn every_sprite_of_the_retail_map_is_in_every_art_set() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../content").join(crate::hud_layout::RETAIL);
        let retail: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        let art = crate::hud_layout::check(&retail).art;
        let mut names: Vec<String> = art
            .into_iter()
            .filter(|(at, _)| at.dotted().starts_with("screens.map"))
            .filter_map(|(_, n)| if let crate::hud_layout::ArtName::Sprite(n) = n { Some(n) } else { None })
            .collect();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), 13, "the world-line corner, the alien text and 11 icon pictures: {names:?}");
        for skin in crate::hud_layout::SKINS {
            for n in &names {
                assert!(crate::sprites::meta_in(skin, n, crate::sprites::IDLE).is_some(), "{skin}: {n}");
            }
        }
    }

    #[test]
    #[ignore = "needs imported assets"]
    fn every_retail_name_of_the_cursors_menu_banners_and_chevrons_is_in_every_art_set() {
        use crate::hud_layout::ArtName;
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../content").join(crate::hud_layout::RETAIL);
        let retail: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        let art: Vec<(String, ArtName)> =
            crate::hud_layout::check(&retail).art.into_iter().map(|(at, n)| (at.dotted(), n)).filter(|(at, _)| at.starts_with("pointer") || at.starts_with("world")).collect();
        for part in ["pointer.cursors", "pointer.menu", "world.labels", "world.target"] {
            assert!(art.iter().any(|(at, _)| at.starts_with(part)), "{part} reads retail art");
        }
        for skin in crate::hud_layout::SKINS {
            for (at, n) in &art {
                let found = match n {
                    ArtName::Sprite(n) => crate::sprites::meta_in(skin, n, crate::sprites::IDLE).is_some(),
                    ArtName::Offset(n) => crate::sprites::offset_in(skin, n).is_some(),
                    ArtName::Slice(g) => crate::sprites::slice_caps(g, skin).is_some(),
                    ArtName::Value(g, k) => crate::sprites::value_in(skin, g, k).is_some(),
                    ArtName::BarPart(_) => true,
                };
                assert!(found, "{skin}: {at}: {n:?}");
            }
        }
    }

    #[test]
    fn map_icons_run_their_frames_on_their_clock_in_their_own_box() {
        let sprite = |i: usize| crate::sprites::Sprite { image: Handle::default(), size: Vec2::new(20.0 + i as f32, 10.0), trim: default(), scale: 1.0 };
        let frames = |real| IconArt::Sprite { frames: (0..4).map(sprite).collect(), fps: 10.0, real };
        let at = Vec2::new(100.0, 60.0);
        let snap = Snap { clock: 0.05, real_clock: 0.25, ..default() };
        let spec = IconSpec { art: frames(true), size: 0.0, turn: true };
        let (_, rect, place, r, yaw) = icon_now(&spec, at, 0.5, 1.0, 0.75, &snap).unwrap();
        assert_eq!(r.size(), Vec2::new(22.0, 10.0) * 0.75, "frame 2 at 0.25 s of real time (0.1 s a frame), its own untrimmed size");
        assert_eq!(r.center(), at, "centred on its point");
        assert_eq!(yaw, Some(0.5), "turned with the object");
        assert_eq!((rect, place[2]), (None, Val::Percent(100.0)), "an untrimmed sprite fills its box");
        let game = IconSpec { art: frames(false), size: 0.0, turn: false };
        let (_, _, _, r, yaw) = icon_now(&game, at, 0.5, 1.0, 1.0, &snap).unwrap();
        assert_eq!((r.size().x, yaw), (20.0, None), "frame 0 at 0.05 s of game time; not turned");
        let sized = IconSpec { art: frames(true), size: 12.0, turn: false };
        assert_eq!(icon_now(&sized, at, 0.0, 2.0, 1.0, &snap).unwrap().3.size(), Vec2::splat(24.0), "a given side, in the chart's units");
        let picture = IconSpec { art: IconArt::Image(Handle::default()), size: 8.0, turn: true };
        assert_eq!(icon_now(&picture, at, 0.0, 1.5, 1.0, &snap).unwrap().3.size(), Vec2::splat(12.0));
    }
}
