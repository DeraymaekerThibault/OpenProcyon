//! Not retail: the `data/hud/layout.json` format (docs/hud-layout.md): its JSON types, style merging, and the binding names a layout may use,
//! resolved once into typed values ([`Cond`], [`Value`], [`Template`], [`Picture`], [`Tint`], [`Action`], [`List`]) so that a view
//! never looks a name up per frame and every name is checked when the file is read ([`check`], also run by `--check-mod`).
//! Shared code: nothing here draws; the data-drawn view (`layout/` in the binary) builds widgets from it.
use std::collections::HashMap;

use bevy::prelude::*;
use serde::Deserialize;
use serde_json::Value as Json;

use crate::EngineOrder;
use crate::rules::check::{JsonPath, did_you_mean, nearest};
use crate::ship::Formation;

/// The file, under the overlay root.
pub const PATH: &str = "data/hud/layout.json";

pub fn path(root: &std::path::Path) -> std::path::PathBuf {
    root.join(PATH)
}

#[derive(Deserialize, Default, Clone, Debug)]
#[serde(default)]
pub struct Layout {
    pub version: u32,
    /// Font names to overlay paths (`fonts/Chancery.otf`).
    pub fonts: HashMap<String, String>,
    pub styles: HashMap<String, Style>,
    pub screens: Screens,
    pub world: World,
}

#[derive(Deserialize, Default, Clone, Debug)]
#[serde(default)]
pub struct Screens {
    pub battle: Vec<Widget>,
    /// Drawn while the star map is open.
    pub map: Vec<Widget>,
}

#[derive(Deserialize, Default, Clone, Debug)]
#[serde(default)]
pub struct World {
    pub ring: Option<Ring>,
    /// Drawn over every ship whose name banner may show, standing on the point above its sails.
    pub labels: Option<Vec<Widget>>,
    /// The course line's look, read by `course::CourseLook::from_json`.
    pub course: Option<Json>,
}

/// `world.ring`: the picture under the selected ship, the objective mark and the contact pips.
#[derive(Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Ring {
    pub image: String,
    /// Times the ship's selection ring.
    pub radius: f32,
    /// The picture's top faces north (else it turns with the ship).
    pub north: bool,
    pub objective: Option<Mark>,
    pub contacts: Option<Pips>,
}
impl Default for Ring {
    fn default() -> Self {
        Self { image: String::new(), radius: 1.0, north: true, objective: None, contacts: None }
    }
}

#[derive(Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Mark {
    pub image: String,
    /// Distance from the ship in ring radii.
    pub at: f32,
    /// Side of the square picture in ring radii.
    pub size: f32,
}
impl Default for Mark {
    fn default() -> Self {
        Self { image: String::new(), at: 1.25, size: 0.25 }
    }
}

#[derive(Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Pips {
    pub enemy: String,
    pub friend: String,
    pub at: f32,
    pub size: f32,
}
impl Default for Pips {
    fn default() -> Self {
        Self { enemy: String::new(), friend: String::new(), at: 1.12, size: 0.09 }
    }
}

/// A `chart` widget's picture of one kind of object.
#[derive(Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct ChartIcon {
    pub image: String,
    pub size: f32,
    /// Turned with the object's heading.
    pub turn: bool,
}

/// A `chart` widget's place names.
#[derive(Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct ChartText {
    pub font: Option<String>,
    pub font_size: Option<f32>,
    pub colour: Option<String>,
}

/// A paint: a colour (or a colour binding) or a gradient.
#[derive(Deserialize, Clone, Debug)]
#[serde(untagged)]
pub enum Paint {
    Colour(String),
    Gradient(GradientSpec),
}

#[derive(Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct GradientSpec {
    /// Degrees, 0 = top to bottom.
    pub linear: Option<f32>,
    /// Centre in 0..1 of the box.
    pub radial: Option<[f32; 2]>,
    /// Start in degrees clockwise from up.
    pub conic: Option<f32>,
    pub stops: Vec<StopSpec>,
}

#[derive(Deserialize, Clone, Debug)]
#[serde(untagged)]
pub enum StopSpec {
    At(String, f32),
    Even(String),
}

#[derive(Deserialize, Clone, Debug)]
#[serde(untagged)]
pub enum Radius {
    All(f32),
    Corners([f32; 4]),
    Word(String),
}

#[derive(Deserialize, Clone, Debug)]
#[serde(untagged)]
pub enum Shadows {
    One(String, f32, f32, f32),
    Many(Vec<(String, f32, f32, f32)>),
}

/// The drawing keys of a widget (docs/hud-layout.md "Colours and styles"). Every key is optional so styles merge left to right.
#[derive(Deserialize, Default, Clone, Debug)]
#[serde(default)]
pub struct Style {
    pub fill: Option<Paint>,
    pub edge: Option<(Paint, f32)>,
    pub radius: Option<Radius>,
    pub shadow: Option<Shadows>,
    pub opacity: Option<f32>,
    pub tint: Option<String>,
}

const STYLE_KEYS: &[&str] = &["fill", "edge", "radius", "shadow", "opacity", "tint"];

impl Style {
    /// `other` over `self`.
    pub fn merged(&self, other: &Style) -> Style {
        Style {
            fill: other.fill.clone().or_else(|| self.fill.clone()),
            edge: other.edge.clone().or_else(|| self.edge.clone()),
            radius: other.radius.clone().or_else(|| self.radius.clone()),
            shadow: other.shadow.clone().or_else(|| self.shadow.clone()),
            opacity: other.opacity.or(self.opacity),
            tint: other.tint.clone().or_else(|| self.tint.clone()),
        }
    }
    /// Every colour the style names, with the key it sits under.
    fn colours(&self) -> Vec<(&'static str, String)> {
        let mut out = vec![];
        let mut paint = |k: &'static str, p: &Paint| match p {
            Paint::Colour(c) => out.push((k, c.clone())),
            Paint::Gradient(g) => out.extend(g.stops.iter().map(|(StopSpec::At(c, _) | StopSpec::Even(c))| (k, c.clone()))),
        };
        if let Some(p) = &self.fill {
            paint("fill", p);
        }
        if let Some((p, _)) = &self.edge {
            paint("edge", p);
        }
        match &self.shadow {
            Some(Shadows::One(c, ..)) => out.push(("shadow", c.clone())),
            Some(Shadows::Many(v)) => out.extend(v.iter().map(|s| ("shadow", s.0.clone()))),
            None => {}
        }
        if let Some(t) = &self.tint {
            out.push(("tint", t.clone()));
        }
        out
    }
}

/// `"style"`: a style name, a list of names, or an inline style.
#[derive(Deserialize, Clone, Debug)]
#[serde(untagged)]
pub enum StyleRef {
    Name(String),
    Names(Vec<String>),
    Inline(Style),
}

#[derive(Deserialize, Default, Clone, Debug)]
#[serde(default)]
pub struct Widget {
    #[serde(rename = "type")]
    pub kind: String,
    pub id: Option<String>,
    pub anchor: Option<String>,
    pub at: [f32; 2],
    pub size: Option<[f32; 2]>,
    pub style: Option<StyleRef>,
    #[serde(flatten)]
    pub own: Style,
    pub hover: Option<StyleRef>,
    pub pressed: Option<StyleRef>,
    /// Merged while the button's `active` condition holds.
    pub on: Option<StyleRef>,
    pub show: Option<String>,
    pub children: Vec<Widget>,
    // text
    pub text: Option<String>,
    pub font: Option<String>,
    pub font_size: Option<f32>,
    pub colour: Option<String>,
    pub align: Option<String>,
    // image
    pub src: Option<String>,
    // gauge
    pub value: Option<String>,
    pub shape: Option<String>,
    pub from: Option<Json>,
    pub to: Option<f32>,
    pub width: Option<f32>,
    pub track: Option<Paint>,
    // button
    pub action: Option<String>,
    pub active: Option<String>,
    // repeat, row, column
    pub over: Option<String>,
    pub max: Option<usize>,
    pub place: Option<String>,
    /// `place: "sides"`: the horizontal distance of the port and starboard columns from the centre, and the row pitch.
    pub grid: Option<[f32; 2]>,
    pub gap: f32,
    pub padding: f32,
    // chart (star map)
    /// The mission's backdrop picture under the chart (default true).
    pub backdrop: Option<bool>,
    /// `[paint, width, cells]`: a grid of `cells` x `cells` over the chart.
    pub lines: Option<(Paint, f32, u32)>,
    /// Pictures per kind: `player`, `ally`, `enemy`, `whale`, `objective`.
    pub icons: HashMap<String, ChartIcon>,
    pub labels: Option<ChartText>,
}

const WIDGET_KEYS: &[&str] = &[
    "type",
    "id",
    "anchor",
    "at",
    "size",
    "style",
    "hover",
    "pressed",
    "on",
    "show",
    "children",
    "text",
    "font",
    "font_size",
    "colour",
    "align",
    "src",
    "value",
    "shape",
    "from",
    "to",
    "width",
    "track",
    "action",
    "active",
    "over",
    "max",
    "place",
    "grid",
    "gap",
    "padding",
    "backdrop",
    "lines",
    "icons",
    "labels",
];
pub const WIDGET_TYPES: &[&str] = &["panel", "row", "column", "text", "image", "gauge", "button", "repeat", "chart"];
pub const ANCHORS: &[&str] = &["top-left", "top", "top-right", "left", "centre", "center", "right", "bottom-left", "bottom", "bottom-right"];
const CHART_KINDS: &[&str] = &["player", "ally", "enemy", "whale", "objective"];

impl Layout {
    /// The style a reference names; an unknown name is no style (reported by [`check`]).
    pub fn style(&self, r: Option<&StyleRef>) -> Style {
        match r {
            None => Style::default(),
            Some(StyleRef::Inline(s)) => s.clone(),
            Some(StyleRef::Name(n)) => self.styles.get(n).cloned().unwrap_or_default(),
            Some(StyleRef::Names(ns)) => ns.iter().fold(Style::default(), |acc, n| acc.merged(&self.styles.get(n).cloned().unwrap_or_default())),
        }
    }
    /// A widget's resting style: its named styles, then its own keys.
    pub fn base_style(&self, w: &Widget) -> Style {
        self.style(w.style.as_ref()).merged(&w.own)
    }
    /// Which HUD parts the layout draws (the classic view draws the rest).
    pub fn parts(&self) -> crate::panels::LayoutHud {
        crate::panels::LayoutHud {
            battle: !self.screens.battle.is_empty(),
            ring: self.world.ring.is_some(),
            labels: self.world.labels.is_some(),
            map: !self.screens.map.is_empty(),
        }
    }
}

/// `#RRGGBB` or `#RRGGBBAA`; anything else is magenta (reported by [`check`]).
pub fn colour(s: &str) -> Color {
    crate::theme::hex(s).unwrap_or(Color::srgb(1.0, 0.0, 1.0))
}

/// Stops as (colour, position 0..1): given positions, else spread evenly.
pub fn stops(spec: &[StopSpec]) -> Vec<(Color, f32)> {
    let n = spec.len().max(2) - 1;
    spec.iter()
        .enumerate()
        .map(|(i, s)| match s {
            StopSpec::At(c, t) => (colour(c), *t),
            StopSpec::Even(c) => (colour(c), i as f32 / n as f32),
        })
        .collect()
}

// ---- bindings -------------------------------------------------------------------------------------------------------------

/// What `item.` stands for where a binding is used: nothing, or the item of a `repeat` (or a ship under a label).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Scope {
    None,
    Gun,
    Fleet,
    Engine,
    Formation,
    Ship,
}
impl Scope {
    fn name(self) -> &'static str {
        match self {
            Scope::None => "outside a repeat",
            Scope::Gun => "in a repeat over guns",
            Scope::Fleet => "in a repeat over fleet",
            Scope::Engine => "in a repeat over engine_orders",
            Scope::Formation => "in a repeat over formations",
            Scope::Ship => "in a ship label",
        }
    }
}

/// A yes/no fact of the frame (docs/hud-layout.md "Conditions").
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Flag {
    Paused,
    Cinematic,
    WeaponsShown,
    Direct,
    ShipsOpen,
    CommandsOpen,
    ChatOpen,
    AdvancedMovement,
    SpeedControl,
    HeadSpeaking,
    HeadNamed,
    Docking,
    Boarding,
    AutoFire,
    Radar,
    CeaseFire,
    MapHasObjectives,
    GunReady,
    GunRecharging,
    GunDestroyed,
    GunOutOfRange,
    GunArmed,
    GunVolley,
    RowSelected,
    RowDocking,
    RowBoarding,
    /// The engine order or formation of the item is the active one.
    ItemActive,
    /// The item has something to show (a fleet row or gun bank that exists); used by `repeat` cells, not named in files.
    ItemExists,
    ShipFriendly,
    ShipEnemy,
    ShipPlayer,
}

use Scope as S;
const ANY: &[Scope] = &[];
/// (name, flag, scopes it is valid in; empty for any).
const FLAGS: &[(&str, Flag, &[Scope])] = &[
    ("paused", Flag::Paused, ANY),
    ("cinematic", Flag::Cinematic, ANY),
    ("weapons_shown", Flag::WeaponsShown, ANY),
    ("direct", Flag::Direct, ANY),
    ("ships_open", Flag::ShipsOpen, ANY),
    ("commands_open", Flag::CommandsOpen, ANY),
    ("chat_open", Flag::ChatOpen, ANY),
    ("advanced_movement", Flag::AdvancedMovement, ANY),
    ("speed_control", Flag::SpeedControl, ANY),
    ("head.speaking", Flag::HeadSpeaking, ANY),
    ("head.named", Flag::HeadNamed, ANY),
    ("docking", Flag::Docking, ANY),
    ("boarding", Flag::Boarding, ANY),
    ("auto_fire", Flag::AutoFire, ANY),
    ("radar", Flag::Radar, ANY),
    ("cease_fire", Flag::CeaseFire, ANY),
    ("map.has_objectives", Flag::MapHasObjectives, ANY),
    ("item.ready", Flag::GunReady, &[S::Gun]),
    ("item.recharging", Flag::GunRecharging, &[S::Gun]),
    ("item.destroyed", Flag::GunDestroyed, &[S::Gun]),
    ("item.out_of_range", Flag::GunOutOfRange, &[S::Gun]),
    ("item.armed", Flag::GunArmed, &[S::Gun]),
    ("item.volley", Flag::GunVolley, &[S::Gun]),
    ("item.selected", Flag::RowSelected, &[S::Fleet]),
    ("item.docking", Flag::RowDocking, &[S::Fleet]),
    ("item.boarding", Flag::RowBoarding, &[S::Fleet]),
    ("item.active", Flag::ItemActive, &[S::Engine, S::Formation]),
    ("item.friendly", Flag::ShipFriendly, &[S::Ship]),
    ("item.enemy", Flag::ShipEnemy, &[S::Ship]),
    ("item.player", Flag::ShipPlayer, &[S::Ship]),
];

/// A condition: `!name` negates, `a & b` needs both, `a | b` either (`&` binds tighter).
#[derive(Clone, PartialEq, Debug)]
pub enum Cond {
    Flag(Flag),
    /// The ordered engine order is this one.
    Engine(EngineOrder),
    /// The ordered engine order is this one or above.
    EngineAtLeast(EngineOrder),
    Not(Box<Cond>),
    All(Vec<Cond>),
    Any(Vec<Cond>),
}

/// A value 0..1.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Value {
    Hull,
    Crew,
    Sail,
    HeadOpen,
    GunRecharge,
    /// A fleet row's or a labelled ship's hull share.
    ItemHealth,
}
const VALUES: &[(&str, Value, &[Scope])] = &[
    ("ship.hull", Value::Hull, ANY),
    ("ship.crew", Value::Crew, ANY),
    ("ship.sail", Value::Sail, ANY),
    ("head.open", Value::HeadOpen, ANY),
    ("item.recharge", Value::GunRecharge, &[S::Gun]),
    ("item.health", Value::ItemHealth, &[S::Fleet, S::Ship]),
];

/// A text binding.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Text {
    ShipName,
    ShipClass,
    /// "2x", "Paused".
    SpeedLabel,
    HeadName,
    MapObjectives,
    /// A fleet row's, an engine order's or a labelled ship's name.
    ItemName,
    /// An engine order's or a formation's key (`full`, `line_abreast`).
    ItemKey,
}
const TEXTS: &[(&str, Text, &[Scope])] = &[
    ("ship.name", Text::ShipName, ANY),
    ("ship.class", Text::ShipClass, ANY),
    ("speed.label", Text::SpeedLabel, ANY),
    ("head.name", Text::HeadName, ANY),
    ("map.objectives", Text::MapObjectives, ANY),
    ("item.name", Text::ItemName, &[S::Fleet, S::Engine, S::Ship]),
    ("item.key", Text::ItemKey, &[S::Engine, S::Formation]),
];

/// A text with bindings in braces: `"Captain of the {ship.name}"`.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Template(pub Vec<Piece>);
#[derive(Clone, PartialEq, Debug)]
pub enum Piece {
    Plain(String),
    Bound(Text),
}
impl Template {
    /// Whether any part changes with the game.
    pub fn is_live(&self) -> bool {
        self.0.iter().any(|p| matches!(p, Piece::Bound(_)))
    }
    /// The text, with `bound` filling each binding.
    pub fn fill(&self, mut bound: impl FnMut(Text) -> String) -> String {
        self.0
            .iter()
            .map(|p| match p {
                Piece::Plain(s) => s.clone(),
                Piece::Bound(t) => bound(*t),
            })
            .collect()
    }
}

/// A picture binding (a sprite name of the retail HUD art).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Picture {
    ShipIcon,
    ShipOutline,
    HeadPortrait,
    ItemIcon,
}
const PICTURES: &[(&str, Picture, &[Scope])] = &[
    ("ship.icon", Picture::ShipIcon, ANY),
    ("ship.outline", Picture::ShipOutline, ANY),
    ("head.portrait", Picture::HeadPortrait, ANY),
    ("item.icon", Picture::ItemIcon, &[S::Gun, S::Fleet]),
];

/// A colour, or the colour binding `{item.colour}` (a labelled ship's banner colour).
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Tint {
    Fixed(Color),
    ItemColour,
}

/// What a button does (the shared input code acts on the marker the view tags it with).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Action {
    Pause,
    PanicFire,
    ToggleWeapons,
    Ships,
    Commands,
    Chat,
    Movement,
    Ship,
    Map,
    Attack,
    CeaseFire,
    SpeedSlower,
    SpeedFaster,
    Engine(EngineOrder),
    /// The item's own action: fire or arm a gun bank, select a fleet row, order an engine order or a formation.
    Item,
}
const ACTIONS: &[(&str, Action, &[Scope])] = &[
    ("pause", Action::Pause, ANY),
    ("panic_fire", Action::PanicFire, ANY),
    ("toggle_weapons", Action::ToggleWeapons, ANY),
    ("ships", Action::Ships, ANY),
    ("commands", Action::Commands, ANY),
    ("chat", Action::Chat, ANY),
    ("movement", Action::Movement, ANY),
    ("ship", Action::Ship, ANY),
    ("map", Action::Map, ANY),
    ("attack", Action::Attack, ANY),
    ("cease_fire", Action::CeaseFire, ANY),
    ("speed.slower", Action::SpeedSlower, ANY),
    ("speed.faster", Action::SpeedFaster, ANY),
    ("item", Action::Item, &[S::Gun, S::Fleet, S::Engine, S::Formation]),
];

/// The list a `repeat` goes over.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum List {
    Guns,
    Fleet,
    EngineOrders,
    Formations,
}
impl List {
    pub fn scope(self) -> Scope {
        match self {
            List::Guns => Scope::Gun,
            List::Fleet => Scope::Fleet,
            List::EngineOrders => Scope::Engine,
            List::Formations => Scope::Formation,
        }
    }
}
const LISTS: &[(&str, List, &[Scope])] =
    &[("guns", List::Guns, ANY), ("fleet", List::Fleet, ANY), ("engine_orders", List::EngineOrders, ANY), ("formations", List::Formations, ANY)];

pub fn engine_order(s: &str) -> Option<EngineOrder> {
    match s {
        "stop" => Some(EngineOrder::Stop),
        "slow" => Some(EngineOrder::Slow),
        "full" => Some(EngineOrder::Full),
        "emergency" => Some(EngineOrder::Emergency),
        _ => None,
    }
}

/// An engine order's name and key.
pub fn engine_name(o: EngineOrder) -> &'static str {
    ["Stop", "Slow", "Full", "Emergency"][o.index()]
}

/// A formation's key (`line_abreast`).
pub fn formation_key(f: Formation) -> String {
    serde_json::to_value(f).ok().and_then(|v| v.as_str().map(String::from)).unwrap_or_default()
}

/// Looks `name` up in `table`; the error says why it cannot be used here.
fn find<T: Copy>(what: &str, table: &[(&str, T, &[Scope])], name: &str, scope: Scope) -> Result<T, String> {
    match table.iter().find(|(n, ..)| *n == name) {
        Some((_, t, scopes)) if scopes.is_empty() || scopes.contains(&scope) => Ok(*t),
        Some(_) => Err(format!("{what} '{name}' cannot be used {}", scope.name())),
        None => Err(format!("no {what} '{name}'{}", did_you_mean(nearest(name, table.iter().map(|(n, ..)| *n))))),
    }
}

impl Cond {
    pub fn parse(s: &str, scope: Scope) -> Result<Cond, String> {
        if s.contains('|') {
            return s.split('|').map(|p| Cond::parse(p.trim(), scope)).collect::<Result<_, _>>().map(Cond::Any);
        }
        if s.contains('&') {
            return s.split('&').map(|p| Cond::parse(p.trim(), scope)).collect::<Result<_, _>>().map(Cond::All);
        }
        if let Some(rest) = s.strip_prefix('!') {
            return Cond::parse(rest.trim(), scope).map(|c| Cond::Not(Box::new(c)));
        }
        if let Some(o) = s.strip_prefix("engine.at_least.") {
            return engine_order(o).map(Cond::EngineAtLeast).ok_or_else(|| format!("no engine order '{o}' (stop, slow, full, emergency)"));
        }
        if let Some(o) = s.strip_prefix("engine.") {
            return engine_order(o).map(Cond::Engine).ok_or_else(|| format!("no engine order '{o}' (stop, slow, full, emergency)"));
        }
        find("condition", FLAGS, s, scope).map(Cond::Flag)
    }
    /// Whether the condition holds, with `flag` answering each fact and `engine` the ordered engine order.
    pub fn holds(&self, flag: &dyn Fn(Flag) -> bool, engine: EngineOrder) -> bool {
        match self {
            Cond::Flag(f) => flag(*f),
            Cond::Engine(o) => engine == *o,
            Cond::EngineAtLeast(o) => engine.index() >= o.index(),
            Cond::Not(c) => !c.holds(flag, engine),
            Cond::All(cs) => cs.iter().all(|c| c.holds(flag, engine)),
            Cond::Any(cs) => cs.iter().any(|c| c.holds(flag, engine)),
        }
    }
}

impl Value {
    pub fn parse(s: &str, scope: Scope) -> Result<Value, String> {
        find("value", VALUES, s, scope)
    }
}
impl Picture {
    pub fn parse(s: &str, scope: Scope) -> Result<Picture, String> {
        find("picture", PICTURES, s, scope)
    }
}
impl Action {
    pub fn parse(s: &str, scope: Scope) -> Result<Action, String> {
        if let Some(o) = s.strip_prefix("engine.") {
            return engine_order(o).map(Action::Engine).ok_or_else(|| format!("no engine order '{o}' (stop, slow, full, emergency)"));
        }
        find("action", ACTIONS, s, scope)
    }
}
impl List {
    pub fn parse(s: &str) -> Result<List, String> {
        find("list", LISTS, s, Scope::None)
    }
}
impl Template {
    /// Text with `{binding}` holes; an unknown binding is the first error (the rest of the text still parses).
    pub fn parse(s: &str, scope: Scope) -> (Template, Vec<String>) {
        let (mut out, mut errors, mut rest) = (vec![], vec![], s);
        while let Some(open) = rest.find('{') {
            if open > 0 {
                out.push(Piece::Plain(rest[..open].to_string()));
            }
            let Some(close) = rest[open..].find('}') else {
                errors.push(format!("'{{' without '}}' in \"{s}\""));
                rest = &rest[open..];
                break;
            };
            match find("text", TEXTS, &rest[open + 1..open + close], scope) {
                Ok(t) => out.push(Piece::Bound(t)),
                Err(e) => errors.push(e),
            }
            rest = &rest[open + close + 1..];
        }
        if !rest.is_empty() {
            out.push(Piece::Plain(rest.to_string()));
        }
        (Template(out), errors)
    }
}
impl Tint {
    pub fn parse(s: &str, scope: Scope) -> Result<Tint, String> {
        match s {
            "{item.colour}" if scope == Scope::Ship => Ok(Tint::ItemColour),
            "{item.colour}" => Err(format!("colour '{{item.colour}}' cannot be used {}", scope.name())),
            c => crate::theme::hex(c).map(Tint::Fixed).ok_or_else(|| format!("'{c}' is not a #RRGGBB or #RRGGBBAA colour")),
        }
    }
}

/// What a picture source names: a live picture binding (`"{ship.icon}"`), or an overlay path, filled once per item where it has
/// braces (`"hud/my/formation_{item.key}.png"`).
#[derive(Clone, PartialEq, Debug)]
pub enum Source {
    Bound(Picture),
    Path(Template),
}
impl Source {
    pub fn parse(s: &str, scope: Scope) -> (Source, Vec<String>) {
        if let Some(name) = s.strip_prefix('{').and_then(|r| r.strip_suffix('}')).filter(|n| !n.contains('{')) {
            // A whole-text binding is a picture binding when one has that name, else a text (a path made of one binding).
            if PICTURES.iter().any(|(n, ..)| *n == name) {
                return match Picture::parse(name, scope) {
                    Ok(p) => (Source::Bound(p), vec![]),
                    Err(e) => (Source::Path(Template::default()), vec![e]),
                };
            }
        }
        let (t, e) = Template::parse(s, scope);
        (Source::Path(t), e)
    }
}

// ---- checking -------------------------------------------------------------------------------------------------------------

/// One thing [`check`] found.
#[derive(Clone, Debug, PartialEq)]
pub struct Problem {
    pub at: JsonPath,
    /// The game cannot do what the file says (an unknown name, a wrong value); else a warning (a key nothing reads).
    pub error: bool,
    pub message: String,
}

/// Everything [`check`] found, and every overlay file the layout names (pictures and fonts) with where it names it.
#[derive(Default, Debug)]
pub struct Report {
    pub problems: Vec<Problem>,
    pub files: Vec<(JsonPath, String)>,
}

impl Report {
    fn error(&mut self, at: &JsonPath, message: impl Into<String>) {
        self.problems.push(Problem { at: at.clone(), error: true, message: message.into() });
    }
    fn keys(&mut self, at: &JsonPath, v: &Json, known: &[&str]) {
        for k in v.as_object().into_iter().flat_map(|o| o.keys()) {
            if !known.contains(&k.as_str()) {
                let hint = did_you_mean(nearest(k, known.iter().copied()));
                self.problems.push(Problem { at: at.clone().key(k.clone()), error: false, message: format!("unknown key '{k}'{hint}; nothing reads it") });
            }
        }
    }
    fn file(&mut self, at: JsonPath, path: &str) {
        if !path.is_empty() && !path.contains('{') {
            self.files.push((at, path.to_string()));
        }
    }
}

/// Everything wrong with a layout file's JSON as the game reads it: keys nothing reads, unknown widget types, anchors, styles,
/// bindings and actions (with where each may be used), and bad colours. Also lists the pictures and fonts it names.
pub fn check(doc: &Json) -> Report {
    let mut r = Report::default();
    let root = JsonPath::default();
    if !doc.is_object() {
        r.error(&root, "the layout is not a JSON object");
        return r;
    }
    let layout: Layout = match serde_json::from_value(doc.clone()) {
        Ok(l) => l,
        Err(e) => {
            r.error(&root, format!("cannot be read: {e}; the classic HUD is drawn"));
            return r;
        }
    };
    r.keys(&root, doc, &["version", "fonts", "styles", "screens", "world"]);
    r.keys(&root.clone().key("screens"), &doc["screens"], &["battle", "map"]);
    r.keys(&root.clone().key("world"), &doc["world"], &["ring", "labels", "course"]);
    for (name, path) in &layout.fonts {
        r.file(root.clone().key("fonts").key(name.clone()), path);
    }
    for (name, s) in &layout.styles {
        let at = root.clone().key("styles").key(name.clone());
        r.keys(&at, &doc["styles"][name], STYLE_KEYS);
        // A named style may be used under a label, where `{item.colour}` is known.
        style_colours(&mut r, &at, s, Scope::Ship);
    }
    for (screen, scope) in [("battle", Scope::None), ("map", Scope::None)] {
        let at = root.clone().key("screens").key(screen);
        for (i, w) in doc["screens"][screen].as_array().into_iter().flatten().enumerate() {
            widget(&mut r, &layout, &at.clone().index(i), w, scope, screen == "map");
        }
    }
    let world = root.clone().key("world");
    for (i, w) in doc["world"]["labels"].as_array().into_iter().flatten().enumerate() {
        widget(&mut r, &layout, &world.clone().key("labels").index(i), w, Scope::Ship, false);
    }
    if let Some(ring) = &layout.world.ring {
        let at = world.clone().key("ring");
        r.keys(&at, &doc["world"]["ring"], &["image", "radius", "north", "objective", "contacts"]);
        r.file(at.clone().key("image"), &ring.image);
        if let Some(o) = &ring.objective {
            r.keys(&at.clone().key("objective"), &doc["world"]["ring"]["objective"], &["image", "at", "size"]);
            r.file(at.clone().key("objective").key("image"), &o.image);
        }
        if let Some(p) = &ring.contacts {
            let c = at.clone().key("contacts");
            r.keys(&c, &doc["world"]["ring"]["contacts"], &["enemy", "friend", "at", "size"]);
            r.file(c.clone().key("enemy"), &p.enemy);
            r.file(c.clone().key("friend"), &p.friend);
        }
    }
    if let Some(course) = &layout.world.course {
        let at = world.clone().key("course");
        r.keys(&at, course, &["dash", "dash_size", "blend", "fade_along", "colour", "marks", "mark_size"]);
        r.keys(&at.clone().key("marks"), &course["marks"], &["accept", "plot", "cancel"]);
        if let Some(d) = course["dash"].as_str() {
            r.file(at.clone().key("dash"), d);
        }
        for k in ["accept", "plot", "cancel"] {
            if let Some(p) = course["marks"][k].as_str() {
                r.file(at.clone().key("marks").key(k), p);
            }
        }
        if let Some(c) = course["colour"].as_str()
            && crate::theme::hex(c).is_none()
        {
            r.error(&at.clone().key("colour"), format!("'{c}' is not a #RRGGBB or #RRGGBBAA colour"));
        }
        if let Some(b) = course["blend"].as_str()
            && !matches!(b, "add" | "alpha")
        {
            r.error(&at.clone().key("blend"), format!("blend '{b}' (add or alpha)"));
        }
    }
    r
}

fn style_colours(r: &mut Report, at: &JsonPath, s: &Style, scope: Scope) {
    for (key, c) in s.colours() {
        if let Err(e) = Tint::parse(&c, scope) {
            r.error(&at.clone().key(key), e);
        }
    }
    if let Some(Radius::Word(w)) = &s.radius
        && w != "round"
    {
        r.error(&at.clone().key("radius"), format!("radius '{w}' (a number, four numbers or \"round\")"));
    }
}

fn style_ref(r: &mut Report, layout: &Layout, at: &JsonPath, s: &Option<StyleRef>, scope: Scope) {
    let names: Vec<&String> = match s {
        None => vec![],
        Some(StyleRef::Name(n)) => vec![n],
        Some(StyleRef::Names(ns)) => ns.iter().collect(),
        Some(StyleRef::Inline(st)) => {
            style_colours(r, at, st, scope);
            vec![]
        }
    };
    for n in names {
        if !layout.styles.contains_key(n) {
            let hint = did_you_mean(nearest(n, layout.styles.keys().map(String::as_str)));
            r.error(at, format!("no style '{n}'{hint}"));
        }
    }
}

fn widget(r: &mut Report, layout: &Layout, at: &JsonPath, v: &Json, scope: Scope, on_map: bool) {
    r.keys(at, v, WIDGET_KEYS.iter().chain(STYLE_KEYS).copied().collect::<Vec<_>>().as_slice());
    let w: Widget = match serde_json::from_value(v.clone()) {
        Ok(w) => w,
        Err(e) => return r.error(at, format!("cannot be read: {e}")),
    };
    let key = |k: &str| at.clone().key(k);
    if !WIDGET_TYPES.contains(&w.kind.as_str()) {
        let hint = did_you_mean(nearest(&w.kind, WIDGET_TYPES.iter().copied()));
        r.error(&key("type"), format!("no widget type '{}'{hint}", w.kind));
    }
    if w.kind == "chart" && !on_map {
        r.error(&key("type"), "a chart is drawn only on the map screen (screens.map)");
    }
    if let Some(a) = &w.anchor
        && !ANCHORS.contains(&a.as_str())
    {
        r.error(&key("anchor"), format!("no anchor '{a}'{}", did_you_mean(nearest(a, ANCHORS.iter().copied()))));
    }
    style_colours(r, at, &w.own, scope);
    for (k, s) in [("style", &w.style), ("hover", &w.hover), ("pressed", &w.pressed), ("on", &w.on)] {
        style_ref(r, layout, &key(k), s, scope);
    }
    for (k, c) in [("show", &w.show), ("active", &w.active)] {
        if let Some(c) = c
            && let Err(e) = Cond::parse(c, scope)
        {
            r.error(&key(k), e);
        }
    }
    if let Some(t) = &w.text {
        for e in Template::parse(t, scope).1 {
            r.error(&key("text"), e);
        }
    }
    if let Some(c) = &w.colour
        && let Err(e) = Tint::parse(c, scope)
    {
        r.error(&key("colour"), e);
    }
    if let Some(f) = &w.font
        && !layout.fonts.contains_key(f)
    {
        r.file(key("font"), f);
    }
    if let Some(s) = &w.src {
        let (src, errors) = Source::parse(s, scope);
        for e in errors {
            r.error(&key("src"), e);
        }
        if matches!(src, Source::Path(ref t) if !t.is_live()) {
            r.file(key("src"), s);
        }
    }
    if let Some(v) = &w.value
        && let Err(e) = Value::parse(v, scope)
    {
        r.error(&key("value"), e);
    }
    if let Some(Paint::Colour(c)) = &w.track
        && let Err(e) = Tint::parse(c, scope)
    {
        r.error(&key("track"), e);
    }
    if let Some(a) = &w.action
        && let Err(e) = Action::parse(a, scope)
    {
        r.error(&key("action"), e);
    }
    if let Some(s) = &w.shape
        && !matches!(s.as_str(), "bar" | "arc")
    {
        r.error(&key("shape"), format!("shape '{s}' (bar or arc)"));
    }
    if let Some(a) = &w.align
        && !matches!(a.as_str(), "left" | "start" | "centre" | "center" | "right" | "end")
    {
        r.error(&key("align"), format!("align '{a}' (left, centre, right; start, centre, end in a row or column)"));
    }
    for k in w.icons.keys() {
        if !CHART_KINDS.contains(&k.as_str()) {
            r.error(&key("icons").key(k.clone()), format!("no map icon kind '{k}' ({})", CHART_KINDS.join(", ")));
        }
    }
    for (k, icon) in &w.icons {
        r.file(key("icons").key(k.clone()).key("image"), &icon.image);
    }
    let mut child_scope = scope;
    if w.kind == "repeat" {
        match w.over.as_deref().map(List::parse) {
            Some(Ok(l)) => child_scope = l.scope(),
            Some(Err(e)) => r.error(&key("over"), e),
            None => r.error(at, "a repeat needs `over` (guns, fleet, engine_orders, formations)"),
        }
        if scope != Scope::None {
            r.error(at, format!("a repeat cannot be used {}", scope.name()));
        }
        if w.place.as_deref().is_some_and(|p| p != "sides") || (w.place.is_some() && w.over.as_deref() != Some("guns")) {
            r.error(&key("place"), "place \"sides\" is only for a repeat over guns");
        }
    }
    for (i, c) in v["children"].as_array().into_iter().flatten().enumerate() {
        widget(r, layout, &key("children").index(i), c, child_scope, on_map);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn messages(doc: Json) -> Vec<String> {
        check(&doc).problems.into_iter().map(|p| format!("{}: {}", p.at.dotted(), p.message)).collect()
    }

    #[test]
    fn widget_keys_and_styles_merge() {
        let l: Layout = serde_json::from_str(
            r##"{"styles": {"glass": {"fill": "#102030", "radius": 14}, "lit": {"edge": ["#ffffff", 1]}},
                "screens": {"battle": [{"type": "panel", "style": ["glass", "lit"], "radius": 6, "size": [10, 20],
                                         "children": [{"type": "gauge", "value": "ship.hull", "shape": "arc", "from": -120, "to": 120}]}]}}"##,
        )
        .unwrap();
        let w = &l.screens.battle[0];
        let s = l.base_style(w);
        assert!(matches!(s.fill, Some(Paint::Colour(ref c)) if c == "#102030"));
        assert!(s.edge.is_some());
        assert!(matches!(s.radius, Some(Radius::All(r)) if r == 6.0));
        assert_eq!(w.children[0].value.as_deref(), Some("ship.hull"));
    }

    #[test]
    fn stops_spread_evenly_or_where_given() {
        let s = stops(&[StopSpec::Even("#000000".into()), StopSpec::Even("#ffffff".into()), StopSpec::At("#ff0000".into(), 0.25)]);
        assert_eq!(s.iter().map(|x| x.1).collect::<Vec<_>>(), vec![0.0, 0.5, 0.25]);
    }

    #[test]
    fn conditions_parse_once_and_hold_from_the_frame() {
        let c = Cond::parse("engine.slow | paused & engine.at_least.full", Scope::None).unwrap();
        let paused = |f: Flag| f == Flag::Paused;
        assert!(c.holds(&paused, EngineOrder::Emergency));
        assert!(!c.holds(&paused, EngineOrder::Stop));
        assert!(c.holds(&|_| false, EngineOrder::Slow));
        assert!(Cond::parse("!item.ready", Scope::Gun).unwrap().holds(&|_| false, EngineOrder::Stop));
        assert_eq!(Cond::parse("pasued", Scope::None).unwrap_err(), "no condition 'pasued' (did you mean 'paused'?)");
        assert_eq!(Cond::parse("item.ready", Scope::Fleet).unwrap_err(), "condition 'item.ready' cannot be used in a repeat over fleet");
        assert!(Cond::parse("engine.warp", Scope::None).is_err());
    }

    #[test]
    fn templates_fill_their_bindings() {
        let (t, errors) = Template::parse("Speed {speed.label} of the {ship.name}", Scope::None);
        assert!(errors.is_empty() && t.is_live());
        assert_eq!(t.fill(|b| format!("<{b:?}>")), "Speed <SpeedLabel> of the <ShipName>");
        let (_, errors) = Template::parse("{ship.nam}", Scope::None);
        assert_eq!(errors, ["no text 'ship.nam' (did you mean 'ship.name'?)"]);
        assert_eq!(Source::parse("{ship.icon}", Scope::None).0, Source::Bound(Picture::ShipIcon));
        assert!(matches!(Source::parse("hud/x/formation_{item.key}.png", Scope::Formation).0, Source::Path(ref t) if t.is_live()));
    }

    #[test]
    fn check_names_every_problem_with_its_place() {
        let found = messages(serde_json::json!({
            "styles": {"glass": {"fill": "#10203"}},
            "screens": {"battle": [
                {"type": "pannel", "anchor": "middle", "style": "glas", "colour": "#fff"},
                {"type": "repeat", "over": "guns", "children": [
                    {"type": "button", "action": "item", "show": "item.selected", "children": [{"type": "text", "text": "{item.name}"}]}]},
                {"type": "gauge", "value": "ship.hul", "shap": "bar"}
            ]},
            "world": {"labels": [{"type": "text", "text": "{item.name}", "colour": "{item.colour}"}], "course": {"blend": "multiply"}}
        }));
        let expected = [
            "styles.glass.fill: '#10203' is not a #RRGGBB or #RRGGBBAA colour",
            "screens.battle[0].type: no widget type 'pannel' (did you mean 'panel'?)",
            "screens.battle[0].anchor: no anchor 'middle'",
            "screens.battle[0].colour: '#fff' is not a #RRGGBB or #RRGGBBAA colour",
            "screens.battle[0].style: no style 'glas' (did you mean 'glass'?)",
            "screens.battle[1].children[0].show: condition 'item.selected' cannot be used in a repeat over guns",
            "screens.battle[1].children[0].children[0].text: text 'item.name' cannot be used in a repeat over guns",
            "screens.battle[2].shap: unknown key 'shap' (did you mean 'shape'?); nothing reads it",
            "screens.battle[2].value: no value 'ship.hul' (did you mean 'ship.hull'?)",
            "world.course.blend: blend 'multiply' (add or alpha)",
        ];
        for e in expected {
            assert!(found.iter().any(|f| f == e), "missing {e:?} in {found:#?}");
        }
        assert_eq!(found.len(), expected.len(), "{found:#?}");
    }

    #[test]
    fn check_lists_the_files_a_layout_names() {
        let r = check(&serde_json::json!({
            "fonts": {"title": "fonts/Chancery.otf"},
            "screens": {"battle": [{"type": "image", "src": "hud/my/frame.png"}, {"type": "image", "src": "{ship.icon}"},
                                   {"type": "text", "text": "x", "font": "title"}]},
            "world": {"ring": {"image": "hud/my/ring.png"}}
        }));
        assert!(r.problems.is_empty(), "{:?}", r.problems);
        let mut files: Vec<&str> = r.files.iter().map(|f| f.1.as_str()).collect();
        files.sort();
        assert_eq!(files, ["fonts/Chancery.otf", "hud/my/frame.png", "hud/my/ring.png"]);
    }

    /// The example mods' layouts stay valid as the binding names change.
    #[test]
    fn the_example_mods_layouts_have_no_problems() {
        let mods = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../mods");
        let mut seen = 0;
        for m in std::fs::read_dir(&mods).into_iter().flatten().flatten() {
            let Some(doc) = crate::data::try_json(&path(&m.path())) else { continue };
            seen += 1;
            let r = check(&doc);
            assert!(r.problems.is_empty(), "{}: {:#?}", m.path().display(), r.problems);
        }
        assert!(seen > 0, "no mod in mods/ ships a layout");
    }
}
