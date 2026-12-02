//! Data-drawn HUD (not retail; docs/hud-layout.md): with `data/hud/layout.json` in the overlay (`panels::LayoutHud`) this view builds
//! the battle HUD from that file instead of the classic retail panels, and draws `world.ring` under the ship instead of the classic
//! indicator. Views only draw: every button is tagged with the shared marker of its action (`PauseButton`, `FleetButton`, `GunButton`,
//! `EngineTab`, ...), so clicks go through the same shared systems as the classic HUD, and every value is read from shared state.
mod labels;
mod map;
mod ring;
pub mod spec;

use std::sync::Arc;

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use bevy::ui::{BorderGradient, BoxShadow, FocusPolicy, ShadowStyle};

use crate::combat::{self, BankState, GunStates, Health};
use crate::panels::{FleetRow, HudRoot, HudSet, LayoutHud, Solid};
use crate::ship::Formation;
use crate::{EngineOrder, Library, PlayerShip, Ship};
use spec::{Layout, Paint, Radius, Shadows, Style, Widget};

/// Layout units per window: 1 unit is 1/1080 of the window height.
const UNIT_H: f32 = 1080.0;

pub fn plugin(app: &mut App) {
    let Some(layout) = load() else { return };
    // Tell the classic view which parts this layout draws; it draws the rest.
    let parts =
        LayoutHud { battle: !layout.screens.battle.is_empty(), ring: layout.world.ring.is_some(), labels: layout.world.labels.is_some(), map: !layout.screens.map.is_empty() };
    let draws = move |part: fn(&LayoutHud) -> bool| move || part(&parts);
    app.insert_resource(parts).insert_resource(Loaded(Arc::new(layout))).init_resource::<Snap>().add_systems(
        Update,
        (
            build.before(HudSet).after(crate::sprites::choose_skin).run_if(draws(|p| p.battle)),
            (snapshot, labels::spawn.run_if(draws(|p| p.labels)), map::open.run_if(draws(|p| p.map)), apply, gauges, texts, images, tints).chain().after(HudSet),
            (labels::place.run_if(draws(|p| p.labels)), map::chart.run_if(draws(|p| p.map))).after(crate::camera).after(apply),
            ring::update.after(crate::camera).before(crate::sky).in_set(crate::battle::BattleActive).run_if(draws(|p| p.ring)),
        )
            .run_if(in_state(crate::menu::Screen::Battle)),
    );
}

#[derive(Resource)]
struct Loaded(Arc<Layout>);

fn load() -> Option<Layout> {
    let path = LayoutHud::path(crate::assets_dir());
    let text = std::fs::read_to_string(&path).ok()?;
    match serde_json::from_str::<Layout>(&text) {
        Ok(l) => {
            for c in spec::bad_colours(&l) {
                warn!("HUD layout: '{c}' is not a #RRGGBB or #RRGGBBAA colour");
            }
            Some(l)
        }
        Err(e) => {
            error!("HUD layout {}: {e}; the classic HUD is drawn", path.display());
            None
        }
    }
}

// ---- what the widgets read, gathered once a frame --------------------------------------------------------------------------

#[derive(Clone, Default)]
struct GunSnap {
    state: Option<BankState>,
    recharge: f32,
    armed: bool,
    volley: bool,
    icon: String,
}

/// Everything a binding can name, this frame.
#[derive(Resource, Default)]
struct Snap {
    paused: bool,
    cinematic: bool,
    weapons_shown: bool,
    direct: bool,
    ships_open: bool,
    commands_open: bool,
    chat_open: bool,
    advanced: bool,
    speed_control: bool,
    speaking: bool,
    head_open: f32,
    docking: bool,
    boarding: bool,
    auto_fire: bool,
    radar: bool,
    engine: EngineOrder,
    hull: f32,
    crew: f32,
    sail: f32,
    ship_name: String,
    ship_class: String,
    ship_icon: String,
    outline: String,
    portrait: Option<String>,
    guns: Vec<GunSnap>,
    fleet: Vec<FleetRow>,
    formation: Option<Formation>,
    cease_fire: bool,
    /// Every ship a label may stand on.
    ships: std::collections::HashMap<Entity, ShipSnap>,
    /// The star map's "Objectives:" text.
    map_objectives: Option<String>,
}

#[derive(Clone, Default)]
struct ShipSnap {
    name: String,
    health: f32,
    friendly: bool,
    player: bool,
    colour: Color,
}

/// The item a widget inside a `repeat` stands for.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Item {
    /// Index into `Snap::guns`.
    Gun(usize),
    Fleet(usize),
    Engine(EngineOrder),
    Formation(Formation),
    /// A ship under a `world.labels` label.
    Ship(Entity),
}

#[derive(SystemParam)]
struct Sources<'w, 's> {
    lib: Res<'w, Library>,
    vtime: Res<'w, Time<Virtual>>,
    mission: Option<Res<'w, crate::campaign::Mission>>,
    toggles: Res<'w, crate::panels::Toggles>,
    fleet: Res<'w, crate::panels::FleetHud>,
    chat: Res<'w, crate::panels::ChatLog>,
    plot: Option<Res<'w, crate::course::Plot>>,
    speed: Option<Res<'w, crate::panels::SpeedControl>>,
    head: Res<'w, crate::panels::HeadState>,
    armed: Option<Res<'w, combat::ArmedBank>>,
    #[allow(clippy::type_complexity)]
    player: Query<
        'w,
        's,
        (
            Entity,
            &'static Ship,
            &'static Health,
            &'static GunStates,
            &'static crate::boarding::Boardable,
            Option<&'static combat::ManualFire>,
            Option<&'static crate::ShipName>,
            Option<&'static crate::campaign::MissionShip>,
            Option<&'static crate::docking::Docker>,
            Option<&'static crate::boarding::Boarding>,
        ),
        With<PlayerShip>,
    >,
    fights: Query<'w, 's, &'static crate::boarding::Boarding>,
    #[allow(clippy::type_complexity)]
    ships: Query<
        'w,
        's,
        (
            Entity,
            &'static Ship,
            &'static Health,
            Option<&'static crate::campaign::MissionShip>,
            Option<&'static crate::ShipName>,
            Option<&'static crate::scenario::PlayerColor>,
            Has<PlayerShip>,
        ),
    >,
    table: crate::alliance::Viewer<'w>,
    map: Res<'w, crate::starmap::StarmapContents>,
}

fn snapshot(src: Sources, mut snap: ResMut<Snap>) {
    let Ok((e, ship, health, guns, crew, fire, name, ms, dock, board)) = src.player.single() else { return };
    let class = &src.lib.classes[ship.class];
    let mission = src.mission.as_deref();
    let s = &mut *snap;
    s.paused = src.vtime.is_paused();
    s.cinematic = crate::panels::cinematic(mission) || crate::rules::console::hud_hidden();
    s.weapons_shown = src.toggles.weapons;
    s.direct = src.fleet.direct;
    s.ships_open = src.fleet.ships;
    s.commands_open = src.fleet.commands;
    s.chat_open = src.chat.open;
    s.advanced = src.plot.as_ref().is_some_and(|p| p.advanced);
    s.speed_control = src.speed.is_some();
    s.speaking = src.head.speaking;
    s.head_open = src.head.open;
    s.portrait = src.head.speaker.clone();
    s.docking = dock.is_some_and(|d| d.shows_status());
    s.boarding = board.is_some_and(|f| f.live()) || src.fights.iter().any(|f| f.live() && f.target() == e);
    s.auto_fire = fire.is_some_and(|f| f.auto);
    s.radar = mission.is_none_or(|m| m.script.radar);
    s.engine = ship.order;
    let gauge = |g| crate::panels::gauge_value(g, &src.lib, ship, health, crew, guns);
    s.hull = gauge(crate::panels::Gauge::Health);
    s.crew = gauge(crate::panels::Gauge::Combat);
    s.sail = gauge(crate::panels::Gauge::Sail);
    s.ship_name = name.map(|n| n.0.clone()).or_else(|| ms.map(|m| m.name.clone())).unwrap_or_else(|| class.name.clone());
    s.ship_class = class.name.clone();
    s.ship_icon = class.icon("ShipBar");
    s.outline = class.icon("WeaponBar");
    let volley = fire.and_then(|f| f.bank);
    s.guns = combat::banks(&src.lib, class)
        .into_iter()
        .map(|(bank, first)| GunSnap {
            state: Some(combat::bank_state(guns, class, health, bank)),
            recharge: gauge(crate::panels::Gauge::Recharge(bank)),
            armed: src.armed.as_ref().is_some_and(|a| a.0 == Some(bank)),
            volley: volley == Some(bank),
            icon: combat::gun_icon(guns.gun(first)),
        })
        .collect();
    s.fleet = src.fleet.rows.clone();
    s.formation = src.fleet.active;
    s.cease_fire = src.fleet.cease_fire;
    s.ships = src
        .ships
        .iter()
        .map(|(e, sh, h, ms, named, owner, player)| {
            let friendly = src.table.friendly(sh.side);
            let snap = ShipSnap {
                name: crate::panels::banner_text(&src.lib, sh, ms, named),
                health: crate::panels::hull_share(&src.lib.classes[sh.class], h),
                friendly,
                player,
                colour: crate::panels::banner_tint(friendly, ms, owner),
            };
            (e, snap)
        })
        .collect();
    s.map_objectives = src.map.objective.clone();
}

impl Snap {
    /// A condition (`!` negates); unknown names are false.
    fn cond(&self, name: &str, item: Option<Item>) -> bool {
        if name.contains('|') {
            return name.split('|').any(|n| self.cond(n.trim(), item));
        }
        if name.contains('&') {
            return name.split('&').all(|n| self.cond(n.trim(), item));
        }
        if let Some(rest) = name.strip_prefix('!') {
            return !self.cond(rest, item);
        }
        if let Some(order) = name.strip_prefix("engine.at_least.") {
            return engine_order(order).is_some_and(|o| self.engine.index() >= o.index());
        }
        if let Some(order) = name.strip_prefix("engine.") {
            return engine_order(order) == Some(self.engine);
        }
        let gun = |f: &dyn Fn(&GunSnap) -> bool| match item {
            Some(Item::Gun(i)) => self.guns.get(i).is_some_and(f),
            _ => false,
        };
        let ship = |f: &dyn Fn(&ShipSnap) -> bool| match item {
            Some(Item::Ship(e)) => self.ships.get(&e).is_some_and(f),
            _ => false,
        };
        let row = |f: &dyn Fn(&FleetRow) -> bool| match item {
            Some(Item::Fleet(i)) => self.fleet.get(i).is_some_and(f),
            _ => false,
        };
        match name {
            "paused" => self.paused,
            "cinematic" => self.cinematic,
            "weapons_shown" => self.weapons_shown,
            "direct" => self.direct,
            "ships_open" => self.ships_open,
            "commands_open" => self.commands_open,
            "chat_open" => self.chat_open,
            "advanced_movement" => self.advanced,
            "speed_control" => self.speed_control,
            "head.speaking" => self.speaking,
            "head.named" => self.portrait.as_deref().is_some_and(|p| !speaker_name(p).is_empty()),
            "docking" => self.docking,
            "boarding" => self.boarding,
            "auto_fire" => self.auto_fire,
            "radar" => self.radar,
            "cease_fire" => self.cease_fire,
            "item.ready" => gun(&|g| g.state == Some(BankState::Ready)),
            "item.recharging" => gun(&|g| g.state == Some(BankState::Recharging)),
            "item.destroyed" => gun(&|g| g.state == Some(BankState::Destroyed)),
            "item.out_of_range" => gun(&|g| g.state == Some(BankState::OutOfRange)),
            "item.armed" => gun(&|g| g.armed),
            "item.volley" => gun(&|g| g.volley),
            "item.selected" => row(&|r| r.selected),
            "item.friendly" => ship(&|s| s.friendly),
            "item.enemy" => ship(&|s| !s.friendly),
            "item.player" => ship(&|s| s.player),
            "map.has_objectives" => self.map_objectives.as_ref().is_some_and(|t| !t.is_empty()),
            "item.docking" => row(&|r| r.status == "Docking"),
            "item.boarding" => row(&|r| r.status == "Boarding"),
            "item.active" => match item {
                Some(Item::Formation(f)) => self.formation == Some(f),
                Some(Item::Engine(o)) => self.engine == o,
                _ => false,
            },
            "item.exists" => match item {
                Some(Item::Fleet(i)) => i < self.fleet.len(),
                Some(Item::Gun(i)) => i < self.guns.len(),
                _ => true,
            },
            _ => false,
        }
    }

    fn value(&self, name: &str, item: Option<Item>) -> f32 {
        match (name, item) {
            ("ship.hull", _) => self.hull,
            ("ship.crew", _) => self.crew,
            ("ship.sail", _) => self.sail,
            ("head.open", _) => self.head_open,
            ("item.recharge", Some(Item::Gun(i))) => self.guns.get(i).map_or(0.0, |g| g.recharge),
            ("item.health", Some(Item::Fleet(i))) => self.fleet.get(i).map_or(0.0, |r| r.health),
            ("item.health", Some(Item::Ship(e))) => self.ships.get(&e).map_or(0.0, |s| s.health),
            _ => 0.0,
        }
    }

    fn text(&self, name: &str, item: Option<Item>) -> String {
        match (name, item) {
            ("ship.name", _) => self.ship_name.clone(),
            ("ship.class", _) => self.ship_class.clone(),
            ("head.name", _) => self.portrait.as_deref().map(speaker_name).unwrap_or_default(),
            ("item.name", Some(Item::Fleet(i))) => self.fleet.get(i).map(|r| r.name.clone()).unwrap_or_default(),
            ("item.name", Some(Item::Ship(e))) => self.ships.get(&e).map(|s| s.name.clone()).unwrap_or_default(),
            ("map.objectives", _) => self.map_objectives.clone().unwrap_or_default(),
            ("item.name", Some(Item::Engine(o))) => engine_name(o).to_string(),
            ("item.key", Some(Item::Engine(o))) => engine_name(o).to_lowercase(),
            ("item.key", Some(Item::Formation(f))) => serde_json::to_value(f).ok().and_then(|v| v.as_str().map(String::from)).unwrap_or_default(),
            _ => String::new(),
        }
    }

    /// The sprite name (`hud/sprites/<name>/...`) a picture binding shows.
    fn image(&self, name: &str, item: Option<Item>) -> Option<String> {
        match (name, item) {
            ("ship.icon", _) => Some(self.ship_icon.clone()),
            ("ship.outline", _) => Some(self.outline.clone()),
            ("head.portrait", _) => self.portrait.clone(),
            ("item.icon", Some(Item::Gun(i))) => self.guns.get(i).map(|g| g.icon.clone()),
            ("item.icon", Some(Item::Fleet(i))) => self.fleet.get(i).map(|r| r.icon.clone()),
            _ => None,
        }
    }

    /// A colour: `#RRGGBB[AA]`, or the binding `{item.colour}` (a labelled ship's banner colour: its team or the mission's banner).
    fn colour(&self, s: &str, item: Option<Item>) -> Color {
        match (s, item) {
            ("{item.colour}", Some(Item::Ship(e))) => self.ships.get(&e).map_or(Color::WHITE, |s| s.colour),
            (c, _) if c.starts_with('{') => Color::WHITE,
            (c, _) => spec::colour(c),
        }
    }

    /// Fills `{binding}` holes in a text.
    fn fill(&self, template: &str, item: Option<Item>) -> String {
        let mut out = String::new();
        let mut rest = template;
        while let Some(open) = rest.find('{') {
            out.push_str(&rest[..open]);
            let Some(close) = rest[open..].find('}') else { break };
            out.push_str(&self.text(&rest[open + 1..open + close], item));
            rest = &rest[open + close + 1..];
        }
        out.push_str(rest);
        out
    }
}

fn engine_order(s: &str) -> Option<EngineOrder> {
    match s {
        "stop" => Some(EngineOrder::Stop),
        "slow" => Some(EngineOrder::Slow),
        "full" => Some(EngineOrder::Full),
        "emergency" => Some(EngineOrder::Emergency),
        _ => None,
    }
}

fn engine_name(o: EngineOrder) -> &'static str {
    ["Stop", "Slow", "Full", "Emergency"][o.index()]
}

/// "TalkingHead_Character_Admiral_Hoyt_Stern" -> "Admiral Hoyt": the name part of a face sprite (its last word is the mood when
/// there is more than one).
fn speaker_name(sprite: &str) -> String {
    // Crew callouts show a crew face (`CrewFace_Navy_0`), which names nobody.
    let Some(sprite) = sprite.strip_prefix("TalkingHead_Character_") else { return String::new() };
    let words: Vec<&str> = sprite.split('_').collect();
    let keep = if words.len() > 1 { &words[..words.len() - 1] } else { &words[..] };
    keep.join(" ")
}

// ---- building ---------------------------------------------------------------------------------------------------------

#[derive(Component)]
struct LayoutRoot;

/// A drawn widget: its styles per state and its show condition.
#[derive(Component)]
struct Live {
    base: Style,
    hover: Option<Style>,
    pressed: Option<Style>,
    on: Option<Style>,
    active: Option<String>,
    show: Option<String>,
    item: Option<Item>,
    /// Whether `base.fill` paints this node (not on gauges, whose fill is the filled part).
    paints_fill: bool,
    /// Last applied (hover/pressed state, on) and whether it was applied at all.
    last: Option<(u8, bool, u32)>,
    /// How the node lays out while shown; a hidden widget leaves the layout (`Display::None`), so a list closes up.
    display: Display,
}

#[derive(Component)]
struct GaugeFill {
    value: String,
    item: Option<Item>,
    kind: GaugeKind,
    last: f32,
}

#[derive(Clone)]
enum GaugeKind {
    /// Grows from this edge.
    Bar(&'static str),
    /// Degrees clockwise from up, the filled colour (a gradient's first stop), the ring width in px.
    Arc { from: f32, to: f32, colour: Color },
}

#[derive(Component)]
struct BoundText {
    template: String,
    item: Option<Item>,
}

/// A text's colour or a picture's tint from a colour binding (`{item.colour}`).
#[derive(Component)]
struct BoundTint {
    colour: String,
    item: Option<Item>,
}

#[derive(Component)]
struct BoundImage {
    binding: String,
    item: Option<Item>,
    last: Option<String>,
}

struct Ctx<'a> {
    layout: &'a Layout,
    assets: &'a AssetServer,
    u: f32,
    snap: &'a Snap,
    lib: &'a Library,
    class: usize,
    /// The command ship's selectable banks, in `combat::banks` order.
    banks: Vec<usize>,
    /// The open star map's backdrop picture and half side of its playable square (charts only).
    map: Option<(Option<String>, f32)>,
}

type Key = (u32, usize, Vec<usize>);

fn build(
    mut commands: Commands,
    loaded: Res<Loaded>,
    assets: Res<AssetServer>,
    lib: Res<Library>,
    window: Single<&Window, With<bevy::window::PrimaryWindow>>,
    player: Single<(&Ship, &GunStates), With<PlayerShip>>,
    old: Query<Entity, With<LayoutRoot>>,
    snap: Res<Snap>,
    mut last: Local<Option<Key>>,
) {
    let (ship, _) = *player;
    let class = &lib.classes[ship.class];
    let banks: Vec<usize> = combat::banks(&lib, class).iter().map(|b| b.0).collect();
    let key = (window.height() as u32, ship.class, banks.clone());
    if last.as_ref() == Some(&key) && !old.is_empty() {
        return;
    }
    *last = Some(key);
    for e in &old {
        commands.entity(e).despawn();
    }
    let ctx = Ctx { layout: &loaded.0, assets: &assets, u: window.height().max(1.0) / UNIT_H, snap: &snap, lib: &lib, class: ship.class, banks, map: None };
    let root = commands
        .spawn((
            crate::Scenario,
            HudRoot,
            LayoutRoot,
            Node { position_type: PositionType::Absolute, width: Val::Percent(100.0), height: Val::Percent(100.0), ..default() },
            GlobalZIndex(10),
            FocusPolicy::Pass,
        ))
        .id();
    for w in &loaded.0.screens.battle {
        spawn(&mut commands, &ctx, root, w, None, false);
    }
}

fn px(v: f32, u: f32) -> Val {
    Val::Px((v * u).round())
}

/// A widget's node: its box, placed by `anchor` and `at` in an absolute parent, or as the next item of a flowing (row/column) one.
fn node_for(w: &Widget, u: f32, in_flow: bool) -> Node {
    let [sw, sh] = w.size.unwrap_or([0.0, 0.0]);
    // A placed text without a size gets a box of no size, so `align` places the text on its point (centred by default); in a row
    // or column it takes its own size.
    let free = if w.kind == "text" && !in_flow { Val::Px(0.0) } else { Val::Auto };
    let mut n = Node { width: if w.size.is_some() { px(sw, u) } else { free }, height: if w.size.is_some() { px(sh, u) } else { free }, ..default() };
    if in_flow {
        n.position_type = PositionType::Relative;
    } else {
        n.position_type = PositionType::Absolute;
        let a = w.anchor.as_deref().unwrap_or("top-left");
        let [x, y] = w.at;
        let (h, v) = match a {
            "top-left" => ("left", "top"),
            "top" => ("centre", "top"),
            "top-right" => ("right", "top"),
            "left" => ("left", "centre"),
            "centre" | "center" => ("centre", "centre"),
            "right" => ("right", "centre"),
            "bottom-left" => ("left", "bottom"),
            "bottom" => ("centre", "bottom"),
            "bottom-right" => ("right", "bottom"),
            other => {
                warn!("HUD layout: unknown anchor '{other}'");
                ("left", "top")
            }
        };
        match h {
            "left" => n.left = px(x, u),
            "right" => n.right = px(-x, u),
            _ => {
                n.left = Val::Percent(50.0);
                n.margin.left = px(x - sw / 2.0, u);
            }
        }
        match v {
            "top" => n.top = px(y, u),
            "bottom" => n.bottom = px(-y, u),
            _ => {
                n.top = Val::Percent(50.0);
                n.margin.top = px(y - sh / 2.0, u);
            }
        }
    }
    if matches!(w.kind.as_str(), "row" | "column") {
        n.display = Display::Flex;
        n.flex_direction = if w.kind == "row" { FlexDirection::Row } else { FlexDirection::Column };
        n.column_gap = px(w.gap, u);
        n.row_gap = px(w.gap, u);
        n.padding = UiRect::all(px(w.padding, u));
        n.align_items = AlignItems::Center;
        n.justify_content = match w.align.as_deref() {
            Some("start") => JustifyContent::FlexStart,
            Some("end") => JustifyContent::FlexEnd,
            _ => JustifyContent::Center,
        };
    }
    n
}

#[allow(deprecated)] // Interaction, see pointer.rs
fn spawn(commands: &mut Commands, c: &Ctx, parent: Entity, w: &Widget, item: Option<Item>, in_flow: bool) {
    if w.kind == "repeat" {
        return spawn_repeat(commands, c, parent, w, in_flow);
    }
    let u = c.u;
    let mut node = node_for(w, u, in_flow);
    let base = c.layout.base_style(w);
    let gauge = w.kind == "gauge";
    shape_node(&mut node, &base, u);
    if w.kind == "chart" {
        // Icons near the edge stay inside the chart.
        node.overflow = Overflow::clip();
    }
    if w.kind == "text" {
        // The widget's box aligns the text in it: a box of no width centres the text on its point.
        node.display = Display::Flex;
        node.justify_content = match w.align.as_deref() {
            Some("left") | Some("start") => JustifyContent::FlexStart,
            Some("right") | Some("end") => JustifyContent::FlexEnd,
            _ => JustifyContent::Center,
        };
        node.align_items = AlignItems::Center;
        node.overflow = Overflow::visible();
    }
    let state = |r: &Option<spec::StyleRef>| r.as_ref().map(|r| base.merged(&c.layout.style(Some(r))));
    let live = Live {
        base: base.clone(),
        hover: state(&w.hover),
        pressed: state(&w.pressed),
        on: state(&w.on),
        active: w.active.clone(),
        show: w.show.clone(),
        item,
        paints_fill: !gauge,
        last: None,
        display: node.display,
    };
    let mut e = commands.spawn((node, live, ChildOf(parent), FocusPolicy::Pass));
    // A placed widget without a size (a row that fits its contents) centres on its anchor point by its own size.
    if !in_flow && w.size.is_none() && w.kind != "text" {
        let (h, v) = anchor_centres(w.anchor.as_deref().unwrap_or("top-left"));
        if h || v {
            e.insert(UiTransform { translation: Val2::new(Val::Percent(if h { -50.0 } else { 0.0 }), Val::Percent(if v { -50.0 } else { 0.0 })), ..default() });
        }
    }
    if let Some(id) = &w.id {
        e.insert(Name::new(id.clone()));
    }
    if let Some(action) = &w.action {
        e.insert((Interaction::None, FocusPolicy::Block, Solid));
        tag_action(&mut e, action, item, &c.banks);
    } else if !gauge && base.fill.is_some() {
        // A painted panel takes the clicks that land on it, as the classic HUD's art does.
        e.insert((Interaction::None, FocusPolicy::Block, Solid));
    }
    let id = e.id();
    match w.kind.as_str() {
        "panel" | "row" | "column" | "button" => {}
        "text" => spawn_text(commands, c, id, w, &base, item),
        "image" => spawn_image(commands, c, id, w, &base, item),
        "gauge" => spawn_gauge(commands, c, id, w, &base, item),
        "chart" => map::spawn_chart(commands, c, id, w),
        other => warn!("HUD layout: unknown widget type '{other}'"),
    }
    let flow = matches!(w.kind.as_str(), "row" | "column");
    for child in &w.children {
        spawn(commands, c, id, child, item, flow);
    }
}

/// Whether an anchor centres the widget across (x) and down (y).
fn anchor_centres(a: &str) -> (bool, bool) {
    (matches!(a, "top" | "centre" | "center" | "bottom"), matches!(a, "left" | "centre" | "center" | "right"))
}

fn spawn_repeat(commands: &mut Commands, c: &Ctx, parent: Entity, w: &Widget, in_flow: bool) {
    let over = w.over.as_deref().unwrap_or("");
    let items: Vec<Item> = match over {
        "guns" => (0..c.banks.len()).map(Item::Gun).collect(),
        "fleet" => (0..w.max.unwrap_or(10)).map(Item::Fleet).collect(),
        "engine_orders" => EngineOrder::ALL.iter().copied().map(Item::Engine).collect(),
        "formations" => Formation::BUTTONS.iter().copied().map(Item::Formation).collect(),
        other => {
            warn!("HUD layout: no list '{other}'");
            vec![]
        }
    };
    let items: Vec<Item> = items.into_iter().take(w.max.unwrap_or(usize::MAX)).collect();
    let places = (w.place.as_deref() == Some("sides") && over == "guns").then(|| side_places(c, items.len(), w.grid.unwrap_or([40.0, 36.0])));
    for (i, item) in items.iter().enumerate() {
        // Each item is a box of the repeat's size holding the repeat's children; it hides when its row is empty.
        let mut cell = Widget { kind: "panel".into(), size: w.size, anchor: w.anchor.clone(), at: w.at, show: Some("item.exists".into()), ..default() };
        if let Some(p) = places.as_ref().and_then(|p| p.get(i)) {
            cell.at = [w.at[0] + p[0], w.at[1] + p[1]];
        }
        let flow = in_flow && places.is_none();
        let mut node = node_for(&cell, c.u, flow);
        shape_node(&mut node, &Style::default(), c.u);
        let live = Live {
            base: Style::default(),
            hover: None,
            pressed: None,
            on: None,
            active: None,
            show: cell.show.clone(),
            item: Some(*item),
            paints_fill: false,
            last: None,
            display: node.display,
        };
        let id = commands.spawn((node, live, ChildOf(parent), FocusPolicy::Pass)).id();
        for child in &w.children {
            spawn(commands, c, id, child, Some(*item), false);
        }
    }
}

/// `place: "sides"`: gun banks in three columns by where their guns stand (port, centre line, starboard), bow first, as offsets
/// from the repeat's `at` (`grid`: column distance, row pitch). The centre line's bow banks go above the broadsides, its stern
/// banks below them.
fn side_places(c: &Ctx, n: usize, grid: [f32; 2]) -> Vec<[f32; 2]> {
    let class = &c.lib.classes[c.class];
    let banks = combat::banks(c.lib, class);
    let mean = |bank: usize| {
        let ps: Vec<Vec3> = class.mounts.iter().filter(|m| m.bank == bank).map(|m| m.pos).collect();
        ps.iter().copied().sum::<Vec3>() / ps.len().max(1) as f32
    };
    let side_of = |p: Vec3| {
        if p.x < -0.5 {
            -1
        } else if p.x > 0.5 {
            1
        } else {
            0
        }
    };
    let mut out = vec![[0.0, 0.0]; n];
    let spots: Vec<(usize, i32, f32)> = banks.iter().take(n).enumerate().map(|(i, b)| (i, side_of(mean(b.0)), mean(b.0).z)).collect();
    let rows = |s: i32| {
        let mut v: Vec<&(usize, i32, f32)> = spots.iter().filter(|x| x.1 == s).collect();
        v.sort_by(|a, b| a.2.total_cmp(&b.2));
        v
    };
    let (port, star, centre) = (rows(-1), rows(1), rows(0));
    let beam_z: Vec<f32> = port.iter().chain(star.iter()).map(|x| x.2).collect();
    let fore = beam_z.iter().copied().fold(f32::INFINITY, f32::min);
    let bow: Vec<_> = centre.iter().filter(|x| beam_z.is_empty() || x.2 <= fore).collect();
    let stern: Vec<_> = centre.iter().filter(|x| !(beam_z.is_empty() || x.2 <= fore)).collect();
    let top = bow.len() as f32;
    for (r, s) in bow.iter().enumerate() {
        out[s.0] = [0.0, r as f32 * grid[1]];
    }
    for (side, list) in [(-1.0, &port), (1.0, &star)] {
        for (r, s) in list.iter().enumerate() {
            out[s.0] = [side * grid[0], (top + r as f32) * grid[1]];
        }
    }
    let below = top + port.len().max(star.len()) as f32;
    for (r, s) in stern.iter().enumerate() {
        out[s.0] = [0.0, (below + r as f32) * grid[1]];
    }
    out
}

#[allow(deprecated)] // Interaction, see pointer.rs
fn tag_action(e: &mut EntityCommands, action: &str, item: Option<Item>, banks: &[usize]) {
    use crate::panels::*;
    match (action, item) {
        ("pause", _) => {
            e.insert(PauseButton);
        }
        ("panic_fire", _) => {
            e.insert(PanicButton);
        }
        ("toggle_weapons", _) => {
            e.insert(ToggleButton);
        }
        ("ships", _) => {
            e.insert(FleetButton::Ships);
        }
        ("commands", _) => {
            e.insert(FleetButton::Commands);
        }
        ("chat", _) => {
            e.insert(FleetButton::Chat);
        }
        ("movement", _) => {
            e.insert(MovementButton);
        }
        ("ship", _) => {
            e.insert(ShipIconButton);
        }
        ("map", _) => {
            e.insert(RadarButton);
        }
        ("attack", _) => {
            e.insert(FleetButton::Attack);
        }
        ("cease_fire", _) => {
            e.insert(FleetButton::CeaseFire);
        }
        ("speed.slower", _) => {
            e.insert(SpeedButton::Slower);
        }
        ("speed.faster", _) => {
            e.insert(SpeedButton::Faster);
        }
        ("item", Some(Item::Gun(i))) => {
            if let Some(bank) = banks.get(i) {
                e.insert(GunButton(*bank));
            }
        }
        ("item", Some(Item::Fleet(i))) => {
            e.insert(FleetButton::Slot(i));
        }
        ("item", Some(Item::Engine(o))) => {
            e.insert(EngineTab(o));
        }
        ("item", Some(Item::Formation(f))) => {
            e.insert(FleetButton::Formation(f));
        }
        (a, _) if a.starts_with("engine.") => match engine_order(&a["engine.".len()..]) {
            Some(o) => {
                e.insert(EngineTab(o));
            }
            None => warn!("HUD layout: no action '{a}'"),
        },
        (a, _) => warn!("HUD layout: no action '{a}'"),
    }
}

fn font(c: &Ctx, name: Option<&str>) -> Handle<Font> {
    let path = name.and_then(|n| c.layout.fonts.get(n).cloned().or_else(|| n.ends_with(".otf").then(|| n.to_string()))).unwrap_or_else(|| "fonts/Sans.otf".into());
    c.assets.load(path)
}

fn spawn_text(commands: &mut Commands, c: &Ctx, parent: Entity, w: &Widget, base: &Style, item: Option<Item>) {
    let template = w.text.clone().unwrap_or_default();
    let tint = base.tint.as_deref().map(spec::colour).unwrap_or(Color::WHITE);
    let colour = w.colour.as_deref().map(|s| c.snap.colour(s, item)).unwrap_or(Color::WHITE);
    let (a, b) = (colour.to_linear(), tint.to_linear());
    let colour = Color::LinearRgba(LinearRgba::new(a.red * b.red, a.green * b.green, a.blue * b.blue, a.alpha * b.alpha));
    let justify = match w.align.as_deref() {
        Some("left") | Some("start") => Justify::Left,
        Some("right") | Some("end") => Justify::Right,
        _ => Justify::Center,
    };
    let size = w.font_size.unwrap_or(16.0) * c.u;
    let mut e = commands.spawn((
        Text::new(c.snap.fill(&template, item)),
        TextFont { font: font(c, w.font.as_deref()).into(), font_size: FontSize::Px(size), ..default() },
        TextColor(colour),
        TextLayout::new(justify, LineBreak::NoWrap),
        Node { flex_shrink: 0.0, ..default() },
        ChildOf(parent),
        FocusPolicy::Pass,
    ));
    if template.trim() == "{speed.label}" {
        e.insert(crate::panels::SpeedLabel);
    } else if template.contains('{') {
        e.insert(BoundText { template, item });
    }
    if let Some(binding) = w.colour.as_ref().filter(|c| c.starts_with('{')) {
        e.insert(BoundTint { colour: binding.clone(), item });
    }
}

fn spawn_image(commands: &mut Commands, c: &Ctx, parent: Entity, w: &Widget, base: &Style, item: Option<Item>) {
    let src = w.src.clone().unwrap_or_default();
    let tint = base.tint.as_deref().map(|t| c.snap.colour(t, item)).unwrap_or(Color::WHITE);
    let bound_tint = base.tint.as_ref().filter(|t| t.starts_with('{')).map(|t| BoundTint { colour: t.clone(), item });
    let full = Node { position_type: PositionType::Absolute, width: Val::Percent(100.0), height: Val::Percent(100.0), ..default() };
    // `{binding}` alone is a live picture; braces inside a path are filled once per item (`formation_{item.key}.png`).
    if let Some(binding) = src.strip_prefix('{').and_then(|s| s.strip_suffix('}')).filter(|b| !b.contains('{')) {
        let img = ImageNode { color: tint, image_mode: NodeImageMode::Stretch, ..default() };
        let mut e = commands.spawn((img, full, BoundImage { binding: binding.to_string(), item, last: None }, ChildOf(parent), FocusPolicy::Pass));
        if let Some(t) = bound_tint {
            e.insert(t);
        }
    } else {
        let img = ImageNode { color: tint, image_mode: NodeImageMode::Stretch, ..ImageNode::new(c.assets.load(c.snap.fill(&src, item))) };
        let mut e = commands.spawn((img, full, ChildOf(parent), FocusPolicy::Pass));
        if let Some(t) = bound_tint {
            e.insert(t);
        }
    }
}

fn first_colour(p: &Paint) -> Color {
    match p {
        Paint::Colour(c) => spec::colour(c),
        Paint::Gradient(g) => spec::stops(&g.stops).first().map_or(Color::WHITE, |s| s.0),
    }
}

/// A paint with colour bindings (`{item.colour}`) filled in.
fn resolved(p: &Paint, snap: &Snap, item: Option<Item>) -> Paint {
    match p {
        Paint::Colour(c) if c.starts_with('{') => {
            let [r, g, b, a] = snap.colour(c, item).to_srgba().to_u8_array();
            Paint::Colour(format!("#{r:02x}{g:02x}{b:02x}{a:02x}"))
        }
        p => p.clone(),
    }
}

fn spawn_gauge(commands: &mut Commands, c: &Ctx, parent: Entity, w: &Widget, base: &Style, item: Option<Item>) {
    let value = w.value.clone().unwrap_or_default();
    // PROVISIONAL: a gauge's colour binding is read when the gauge is built (a label's are built per ship).
    let fill = resolved(&base.fill.clone().unwrap_or(Paint::Colour("#ffffff".into())), c.snap, item);
    let track = w.track.as_ref().map(|t| resolved(t, c.snap, item));
    let full = || Node { position_type: PositionType::Absolute, width: Val::Percent(100.0), height: Val::Percent(100.0), ..default() };
    if w.shape.as_deref() == Some("arc") {
        let from = w.from.as_ref().and_then(|v| v.as_f64()).unwrap_or(-120.0) as f32;
        let to = w.to.unwrap_or(120.0);
        let width = px(w.width.unwrap_or(3.0), c.u);
        let ring = || Node { border: UiRect::all(width), border_radius: BorderRadius::MAX, ..full() };
        if let Some(track) = &track {
            commands.spawn((ring(), arc_border(from, to, 1.0, first_colour(track)), ChildOf(parent), FocusPolicy::Pass));
        }
        let colour = first_colour(&fill);
        commands.spawn((
            ring(),
            arc_border(from, to, 0.0, colour),
            GaugeFill { value, item, kind: GaugeKind::Arc { from, to, colour }, last: -1.0 },
            ChildOf(parent),
            FocusPolicy::Pass,
        ));
        return;
    }
    let edge: &'static str = match w.from.as_ref().and_then(|v| v.as_str()) {
        Some("right") => "right",
        Some("top") => "top",
        Some("bottom") => "bottom",
        _ => "left",
    };
    if let Some(track) = &track {
        let mut n = full();
        shape_node(&mut n, base, c.u);
        let mut t = commands.spawn((n, ChildOf(parent), FocusPolicy::Pass));
        paint_background(&mut t, track);
    }
    let mut n = full();
    shape_node(&mut n, base, c.u);
    n.border = UiRect::ZERO;
    match edge {
        "right" => n.right = Val::Px(0.0),
        "bottom" => n.bottom = Val::Px(0.0),
        _ => {}
    }
    let mut f = commands.spawn((n, GaugeFill { value, item, kind: GaugeKind::Bar(edge), last: -1.0 }, ChildOf(parent), FocusPolicy::Pass));
    paint_background(&mut f, &fill);
}

/// A ring border filled from `from` over `share` of the way to `to` (degrees clockwise from up).
fn arc_border(from: f32, to: f32, share: f32, colour: Color) -> BorderGradient {
    use bevy::ui::{AngularColorStop, ConicGradient, Gradient, UiPosition};
    let span = ((to - from) * share.clamp(0.0, 1.0)).to_radians().max(0.0);
    let mut g = ConicGradient::new(
        UiPosition::CENTER,
        vec![
            AngularColorStop::new(colour, 0.0),
            AngularColorStop::new(colour, span),
            AngularColorStop::new(Color::NONE, span),
            AngularColorStop::new(Color::NONE, std::f32::consts::TAU),
        ],
    );
    g.start = from.to_radians();
    BorderGradient(vec![Gradient::Conic(g)])
}

/// The box keys of a style (radius and border width) on a node.
fn shape_node(n: &mut Node, s: &Style, u: f32) {
    n.border_radius = match &s.radius {
        None => BorderRadius::ZERO,
        Some(Radius::All(r)) => BorderRadius::all(px(*r, u)),
        Some(Radius::Corners([a, b, cc, d])) => {
            BorderRadius { top_left: px(*a, u).into(), top_right: px(*b, u).into(), bottom_right: px(*cc, u).into(), bottom_left: px(*d, u).into() }
        }
        Some(Radius::Word(w)) => {
            if w != "round" {
                warn!("HUD layout: radius '{w}' (a number, four numbers or \"round\")");
            }
            BorderRadius::MAX
        }
    };
    n.border = s.edge.as_ref().map_or(UiRect::ZERO, |e| UiRect::all(Val::Px((e.1 * u).max(1.0).round())));
}

fn paint_background(e: &mut EntityCommands, p: &Paint) {
    match spec::gradient(p) {
        Some(g) => {
            e.insert((bevy::ui::BackgroundGradient(vec![g]), BackgroundColor(Color::NONE)));
        }
        None => {
            e.insert((BackgroundColor(spec::paint_colour(p).unwrap_or(Color::NONE)), bevy::ui::BackgroundGradient(vec![])));
        }
    }
}

fn faded(c: Color, opacity: f32) -> Color {
    c.with_alpha(c.alpha() * opacity)
}

/// Everything a style draws, on a node built earlier (fill only where the widget is not a gauge).
fn paint_style(e: &mut EntityCommands, s: &Style, u: f32, paints_fill: bool, colour: &dyn Fn(&str) -> Color) {
    let o = s.opacity.unwrap_or(1.0);
    if paints_fill {
        match &s.fill {
            Some(Paint::Colour(c)) => {
                e.insert((BackgroundColor(faded(colour(c), o)), bevy::ui::BackgroundGradient(vec![])));
            }
            Some(p @ Paint::Gradient(_)) => paint_background(e, p),
            None => {
                e.insert((BackgroundColor(Color::NONE), bevy::ui::BackgroundGradient(vec![])));
            }
        }
    }
    match &s.edge {
        Some((Paint::Colour(c), _)) => {
            e.insert((BorderColor::all(faded(colour(c), o)), BorderGradient(vec![])));
        }
        Some((p @ Paint::Gradient(_), _)) => {
            e.insert((BorderColor::all(Color::NONE), BorderGradient(spec::gradient(p).into_iter().collect())));
        }
        None => {
            e.insert((BorderColor::all(Color::NONE), BorderGradient(vec![])));
        }
    }
    let shadows = match &s.shadow {
        None => vec![],
        Some(Shadows::One(c, x, y, b)) => vec![(c.clone(), *x, *y, *b)],
        Some(Shadows::Many(v)) => v.clone(),
    };
    e.insert(BoxShadow(
        shadows
            .into_iter()
            .map(|(c, x, y, b)| ShadowStyle { color: faded(spec::colour(&c), o), x_offset: px(x, u), y_offset: px(y, u), spread_radius: Val::ZERO, blur_radius: px(b, u) })
            .collect(),
    ));
}

// ---- every frame -------------------------------------------------------------------------------------------------------

#[allow(deprecated)] // Interaction, see pointer.rs
fn apply(
    mut commands: Commands,
    snap: Res<Snap>,
    window: Single<&Window, With<bevy::window::PrimaryWindow>>,
    mut q: Query<(Entity, &mut Live, &mut Node, &mut Visibility, Option<&Interaction>)>,
) {
    let u = window.height().max(1.0) / UNIT_H;
    for (e, mut live, mut node, mut vis, interaction) in &mut q {
        let shown = live.show.as_deref().is_none_or(|c| snap.cond(c, live.item));
        vis.set_if_neq(if shown { Visibility::Inherited } else { Visibility::Hidden });
        let display = if shown { live.display } else { Display::None };
        if node.display != display {
            node.display = display;
        }
        let pointer = interaction.map_or(0, |i| match crate::pointer::of(i) {
            crate::pointer::Pointer::Off => 0,
            crate::pointer::Pointer::Over => 1,
            crate::pointer::Pointer::Down => 2,
        });
        let on = live.active.as_deref().is_some_and(|c| snap.cond(c, live.item));
        // A labelled ship's colour is part of the state: its owner (or the mission's banner) can change.
        let tint = match live.item {
            Some(Item::Ship(e)) => snap.ships.get(&e).map_or(0, |s| s.colour.to_srgba().to_u8_array().iter().fold(0u32, |a, b| a << 8 | *b as u32)),
            _ => 0,
        };
        let state = (pointer, on, tint);
        if live.last == Some(state) {
            continue;
        }
        live.last = Some(state);
        let mut s = live.base.clone();
        if on && let Some(st) = &live.on {
            s = s.merged(st);
        }
        match pointer {
            1 => {
                if let Some(st) = &live.hover {
                    s = s.merged(st);
                }
            }
            2 => {
                if let Some(st) = live.pressed.as_ref().or(live.hover.as_ref()) {
                    s = s.merged(st);
                }
            }
            _ => {}
        }
        shape_node(&mut node, &s, u);
        let item = live.item;
        paint_style(&mut commands.entity(e), &s, u, live.paints_fill, &|c| snap.colour(c, item));
    }
}

fn gauges(snap: Res<Snap>, mut q: Query<(&mut GaugeFill, &mut Node, Option<&mut BorderGradient>)>) {
    for (mut g, mut node, border) in &mut q {
        let v = snap.value(&g.value, g.item).clamp(0.0, 1.0);
        if (v - g.last).abs() < 0.002 {
            continue;
        }
        g.last = v;
        match g.kind.clone() {
            GaugeKind::Bar(edge) => {
                if matches!(edge, "top" | "bottom") {
                    node.height = Val::Percent(v * 100.0);
                } else {
                    node.width = Val::Percent(v * 100.0);
                }
            }
            GaugeKind::Arc { from, to, colour } => {
                if let Some(mut b) = border {
                    *b = arc_border(from, to, v, colour);
                }
            }
        }
    }
}

fn tints(snap: Res<Snap>, mut texts: Query<(&BoundTint, &mut TextColor)>, mut images: Query<(&BoundTint, &mut ImageNode), Without<TextColor>>) {
    for (b, mut c) in &mut texts {
        let next = snap.colour(&b.colour, b.item);
        if c.0 != next {
            c.0 = next;
        }
    }
    for (b, mut img) in &mut images {
        let next = snap.colour(&b.colour, b.item);
        if img.color != next {
            img.color = next;
        }
    }
}

fn texts(snap: Res<Snap>, mut q: Query<(&BoundText, &mut Text)>) {
    for (b, mut t) in &mut q {
        let next = snap.fill(&b.template, b.item);
        if t.0 != next {
            t.0 = next;
        }
    }
}

fn images(snap: Res<Snap>, assets: Res<AssetServer>, hud: Option<Res<crate::sprites::HudData>>, mut q: Query<(&mut BoundImage, &mut ImageNode, &mut Visibility)>) {
    let Some(hud) = hud else { return };
    for (mut b, mut img, mut vis) in &mut q {
        let name = snap.image(&b.binding, b.item);
        if name == b.last {
            continue;
        }
        b.last = name.clone();
        match name.and_then(|n| crate::sprites::sprite(&assets, &hud, &n)) {
            Some(art) => {
                img.image = art.image;
                vis.set_if_neq(Visibility::Inherited);
            }
            None => {
                vis.set_if_neq(Visibility::Hidden);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn speaker_names_drop_the_mood() {
        assert_eq!(speaker_name("TalkingHead_Character_Amelia_Happy"), "Amelia");
        assert_eq!(speaker_name("TalkingHead_Character_Admiral_Hoyt_Stern"), "Admiral Hoyt");
        assert_eq!(speaker_name("TalkingHead_Character_1stMate"), "1stMate");
        assert_eq!(speaker_name("CrewFace_Navy_0"), "");
    }

    #[test]
    fn conditions_and_templates_read_the_snapshot() {
        let s = Snap {
            paused: true,
            engine: EngineOrder::Full,
            ship_name: "RLS Centurion".into(),
            guns: vec![GunSnap { state: Some(BankState::Recharging), recharge: 0.4, ..default() }],
            ..default()
        };
        assert!(s.cond("paused", None));
        assert!(!s.cond("!paused", None));
        assert!(s.cond("engine.full", None) && !s.cond("engine.slow", None));
        assert!(s.cond("engine.at_least.slow", None) && !s.cond("engine.at_least.emergency", None));
        assert!(s.cond("item.recharging", Some(Item::Gun(0))) && !s.cond("item.ready", Some(Item::Gun(0))));
        assert!(s.cond("item.active", Some(Item::Engine(EngineOrder::Full))));
        assert_eq!(s.value("item.recharge", Some(Item::Gun(0))), 0.4);
        assert_eq!(s.fill("Captain of the {ship.name}", None), "Captain of the RLS Centurion");
        assert!(!s.cond("no.such.thing", None));
        assert!(s.cond("paused & engine.full", None) && !s.cond("paused & engine.slow", None));
        assert!(s.cond("engine.slow | paused & engine.full", None));
    }
}
