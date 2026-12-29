//! Not retail: the `data/hud/layout.json` format (docs/hud-layout.md): its JSON types, style merging, and the binding names a layout may use,
//! resolved once into typed values ([`Cond`], [`Value`], [`Template`], [`Picture`], [`Tint`], [`Action`], [`List`]) so that a view
//! never looks a name up per frame and every name is checked when the file is read ([`check`], also run by `--check-mod`).
//! Shared code: nothing here draws; the data-drawn view (`layout/` in the binary) builds widgets from it.
use std::collections::HashMap;

use bevy::prelude::*;
use serde::Deserialize;
use serde_json::Value as Json;

use crate::EngineOrder;
use crate::rules::check::{JsonPath, Segment, did_you_mean, nearest};
use crate::ship::Formation;

/// The file, under the overlay root.
pub const PATH: &str = "data/hud/layout.json";
/// The retail layout (`content/`): the parts a layout leaves out are drawn from it ([`fill_parts`]).
pub const RETAIL: &str = "data/hud/retail.json";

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
    pub pointer: Pointer,
}

/// `pointer`: what is drawn under the mouse.
#[derive(Deserialize, Default, Clone, Debug)]
#[serde(default)]
pub struct Pointer {
    /// Pictures by cursor key ([`CURSORS`], and `default` for the plain pointer in battle); a key left out stays classic.
    pub cursors: HashMap<String, CursorPic>,
    /// The right-click options menu.
    pub menu: Option<Menu>,
}

/// One cursor: its picture (an overlay `image`, or a retail `sprite` in the player's art set, placed by its trim), its size and the
/// point of it that sits on the mouse (from its top-left; default its centre), in its `units`.
#[derive(Deserialize, Default, Clone, Debug)]
#[serde(default)]
pub struct CursorPic {
    pub image: String,
    pub sprite: Option<String>,
    /// `layout` (default) or `ref` (retail reference px, as `units` on a widget).
    pub units: Option<String>,
    /// Default for a sprite: its untrimmed size.
    pub size: [f32; 2],
    /// A pair: numbers, or retail terms (`"-@Offset_Cursor_Dock_With_WorldObject_Under_Cursor"`, read in the player's art set).
    pub hot: Option<Pair>,
}

/// The cursor keys a layout may draw, with the classic cursor sprite each one replaces (`options_menu::HoverCursor`).
pub const CURSORS: &[(&str, &str)] = &[
    ("focus", "Cursor_Focus_On_WorldObject_Under_Cursor"),
    ("select_command", "Cursor_PrimaryShip_Select"),
    ("select_other", "Cursor_SecondaryShip_Select"),
    ("dock", "Cursor_Dock_With_WorldObject_Under_Cursor"),
    ("cant", "Cursor_Cant_Do_Anything_To_WorldObject_Under_Cursor"),
    ("attack", "Cursor_PrimaryShip_AttackShip"),
    ("attack_order", "Cursor_SecondaryShip_AttackShip"),
    ("lob_grav", "Cursor_PrimaryShip_SetLobTarget_GravCharge"),
    ("lob_grav_no", "Cursor_PrimaryShip_SetLobTarget_GravCharge_HAS_NO_FIRING_SOLUTION"),
    ("lob_nova", "Cursor_PrimaryShip_SetLobTarget_NovaMortar"),
    ("lob_nova_no", "Cursor_PrimaryShip_SetLobTarget_NovaMortar_HAS_NO_FIRING_SOLUTION"),
    ("lob_star", "Cursor_PrimaryShip_SetLobTarget_StarMortar"),
    ("lob_star_no", "Cursor_PrimaryShip_SetLobTarget_StarMortar_HAS_NO_FIRING_SOLUTION"),
];
/// The plain pointer's key.
pub const DEFAULT_CURSOR: &str = "default";

/// The classic cursor sprite a cursor key replaces.
pub fn cursor_sprite(k: &str) -> Option<&'static str> {
    CURSORS.iter().find(|(n, _)| *n == k).map(|(_, s)| *s)
}

/// The cursor key of a classic cursor sprite.
pub fn cursor_key(sprite: &str) -> Option<&'static str> {
    CURSORS.iter().find(|(_, s)| *s == sprite).map(|(k, _)| *k)
}

/// `pointer.menu`: the options menu as widgets round the click point. Which slots it has and what they do stay the classic
/// menu's (`options_menu.rs`); the layout says where the slots stand and how everything looks.
#[derive(Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Menu {
    /// Side of a slot's square box (the click target), layout units.
    pub slot: f32,
    /// Distance of the slot centres from the menu point.
    pub ring: f32,
    /// Where the first slot stands, degrees clockwise from up; the others follow clockwise, evenly spread.
    pub start: f32,
    /// `ring` (default: `slot`, `ring` and `start` place the slots) or `offsets`: each slot is its retail icon's untrimmed box at the
    /// art set's hud.hdt `OPTIONS_MENU_SLOT_OFFSET_<i>_OF_<n>` from the menu point, in reference px (the retail menu), and its click
    /// target there too.
    pub place: Option<String>,
    /// Hung on the menu point (anchor them `centre`).
    pub backdrop: Vec<Widget>,
    /// Drawn in each slot's box, with `item` the slot.
    pub slots: Vec<Widget>,
}
impl Default for Menu {
    fn default() -> Self {
        Self { slot: 56.0, ring: 64.0, start: 0.0, place: None, backdrop: vec![], slots: vec![] }
    }
}
impl Menu {
    /// The slots stand at the retail offsets, each its icon's box (`place: "offsets"`).
    pub fn at_offsets(&self) -> bool {
        self.place.as_deref() == Some("offsets")
    }
    /// The top-left of slot `i` of `n`, from the menu point, layout units.
    pub fn slot_at(&self, i: usize, n: usize) -> Vec2 {
        let a = (self.start + 360.0 * i as f32 / n.max(1) as f32).to_radians();
        Vec2::new(bevy::math::ops::sin(a), -bevy::math::ops::cos(a)) * self.ring - Vec2::splat(self.slot / 2.0)
    }
}

/// `world.target`: widgets on a square box round the marked target.
#[derive(Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Target {
    /// The box's least side, layout units (else it is as wide as the target's hull on screen).
    pub min: f32,
    /// Times the target's width on screen.
    pub scale: f32,
    pub widgets: Vec<Widget>,
    /// `layout` (default) or `ref`: the units of `min` and of `corners`' numbers.
    pub units: Option<String>,
    /// Four copies of a retail sprite round the target, its own picture the bottom-left one and the others turned a quarter each.
    pub corners: Option<Corners>,
}
impl Default for Target {
    fn default() -> Self {
        Self { min: 48.0, scale: 1.0, widgets: vec![], units: None, corners: None }
    }
}

/// `world.target.corners`, with `r` the target's radius on screen (units): each corner is a square `clamp(size[0] * r, size[1],
/// size[2])` units wide, its centre `from[0] * max(r, from[1]) + from[2] * side` units from the target's centre along both axes.
#[derive(Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Corners {
    pub sprite: String,
    pub size: [f32; 3],
    pub from: [f32; 3],
}
impl Corners {
    /// A corner's side and its centre's distance from the target's centre along each axis, for a target `r` units wide from its
    /// centre.
    pub fn place(&self, r: f32) -> (f32, f32) {
        let [k, lo, hi] = self.size;
        let side = (k * r).clamp(lo, hi.max(lo));
        (side, self.from[0] * r.max(self.from[1]) + self.from[2] * side)
    }
}

#[derive(Deserialize, Default, Clone, Debug)]
#[serde(default)]
pub struct Screens {
    pub battle: Vec<Widget>,
    /// Drawn while the star map is open.
    pub map: Vec<Widget>,
    /// The Chat History panel, drawn while the log is open; its `chat` widget holds the lines.
    pub chat: Option<Widget>,
    /// The selected ship's name plate, drawn while a ship other than the command ship is selected.
    pub plate: Option<Widget>,
    /// Drawn over the whole window on a root of its own, in list order, whatever the battle HUD shows (cinematics, the HUD hidden)
    /// and before the player's ship exists: the mission overlay, the battle notice, the end line, the loading cover. Each widget shows by its own `show`.
    pub messages: Vec<Widget>,
}

#[derive(Deserialize, Default, Clone, Debug)]
#[serde(default)]
pub struct World {
    pub ring: Option<Ring>,
    /// Drawn over every ship whose name banner may show, standing on the point above its sails.
    pub labels: Option<Vec<Widget>>,
    /// The course line's look, read by `course::CourseLook::from_json`.
    pub course: Option<Json>,
    /// The mark on the target, in place of the classic chevrons.
    pub target: Option<Target>,
    /// Drawn over the target of every live boarding fight.
    pub boarding: Option<BoardingBar>,
}

/// `world.boarding`: widgets on the point of every live boarding fight's target ship, `item` the fight.
#[derive(Deserialize, Clone, Debug)]
#[serde(default)]
pub struct BoardingBar {
    /// The farthest the camera may be from the target for the widgets to show, world units.
    pub near: f32,
    pub widgets: Vec<Widget>,
}
impl Default for BoardingBar {
    fn default() -> Self {
        Self { near: 250.0, widgets: vec![] }
    }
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

/// A `chart` widget's picture of one kind of object (`image`), or a `radar` widget's (`sprite`).
#[derive(Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct ChartIcon {
    pub image: String,
    /// A retail HUD sprite (a radar's icons; a map's, drawn trim-aware in its untrimmed box).
    pub sprite: Option<String>,
    /// The side of the icon's box; 0 (unset) for a map sprite: its own untrimmed size.
    pub size: f32,
    /// Turned with the object's heading.
    pub turn: bool,
    /// A map sprite's animation: `{frame}` in its name runs 0..frames-1 at `fps`, on the `clock` (`game` or `real`).
    pub frames: Option<u32>,
    pub fps: Option<f32>,
    pub clock: Option<String>,
}

impl ChartIcon {
    /// The sprite names of a map icon: each frame's, or the one name.
    pub fn frame_names(&self) -> Vec<String> {
        match (&self.sprite, self.frames) {
            (Some(s), Some(n)) => (0..n).map(|i| s.replace("{frame}", &i.to_string())).collect(),
            (Some(s), None) => vec![s.clone()],
            (None, _) => vec![],
        }
    }
}

/// `scroll`: copies of an image strewn over its parent and scrolling right, each wrapping back past the left edge when it leaves on
/// the right (the star map's alien text).
#[derive(Deserialize, Clone, Debug, PartialEq)]
pub struct Scroll {
    pub count: u32,
    /// Each copy's speed in the widget's units a second, spread between these two.
    pub speed: [f32; 2],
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
    pub opacity: Option<Opacity>,
    pub tint: Option<TintSpec>,
}

/// An `opacity`: a fixed share (0..1), or a value binding the paints follow (`"mission.fade"`).
#[derive(Deserialize, Clone, Debug, PartialEq)]
#[serde(untagged)]
pub enum Opacity {
    Fixed(f32),
    By(String),
}

/// A `tint`: a colour (or `{item.colour}`), or a colour between `stops` by a value binding (`{"by": "pulse", "stops": [...]}`).
#[derive(Deserialize, Clone, Debug, PartialEq)]
#[serde(untagged)]
pub enum TintSpec {
    Colour(String),
    By { by: String, stops: Vec<String> },
}
impl TintSpec {
    /// The fixed colour or colour binding, when it is one.
    pub fn colour(&self) -> Option<&str> {
        match self {
            TintSpec::Colour(c) => Some(c),
            TintSpec::By { .. } => None,
        }
    }
}

/// The colour `v` (0..1) of the way along `stops`, mixed in sRGB as the classic HUD's tints are.
pub fn mix(stops: &[Color], v: f32) -> Color {
    match stops {
        [] => Color::WHITE,
        [one] => *one,
        _ => {
            let t = v.clamp(0.0, 1.0) * (stops.len() - 1) as f32;
            let i = (t.floor() as usize).min(stops.len() - 2);
            let (a, b, f) = (stops[i].to_srgba(), stops[i + 1].to_srgba(), t - i as f32);
            Color::srgba(a.red + (b.red - a.red) * f, a.green + (b.green - a.green) * f, a.blue + (b.blue - a.blue) * f, a.alpha + (b.alpha - a.alpha) * f)
        }
    }
}

/// One entry of `when`: a style merged while its condition holds.
#[derive(Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct When {
    #[serde(rename = "if")]
    pub cond: String,
    #[serde(flatten)]
    pub style: Style,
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
            opacity: other.opacity.clone().or_else(|| self.opacity.clone()),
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
        match &self.tint {
            Some(TintSpec::Colour(t)) => out.push(("tint", t.clone())),
            Some(TintSpec::By { stops, .. }) => out.extend(stops.iter().map(|c| ("tint", c.clone()))),
            None => {}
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
    Inline(Box<Style>),
}

#[derive(Deserialize, Default, Clone, Debug)]
#[serde(default)]
pub struct Widget {
    #[serde(rename = "type")]
    pub kind: String,
    pub id: Option<String>,
    pub anchor: Option<String>,
    pub at: Pair,
    pub size: Option<Pair>,
    /// `"ref"`: this widget's and its children's lengths are retail reference px (1/960 of the window height), every edge on a whole
    /// pixel; `"canvas"`: the retail front-end screens' 800x600 canvas (1/600 of the window height, retail terms read as its px);
    /// `"layout"` (the default) is 1/1080 of the window height.
    pub units: Option<String>,
    pub style: Option<StyleRef>,
    #[serde(flatten)]
    pub own: Style,
    pub hover: Option<StyleRef>,
    pub pressed: Option<StyleRef>,
    /// Merged while the button's `active` condition holds.
    pub on: Option<StyleRef>,
    /// Styles merged, in order, while their conditions hold (after `hover`, `pressed` and `on`).
    pub when: Vec<When>,
    pub show: Option<String>,
    pub children: Vec<Widget>,
    // text
    pub text: Option<String>,
    pub font: Option<String>,
    pub font_size: Option<f32>,
    pub colour: Option<String>,
    pub align: Option<String>,
    /// A text's lines break at its box's width, and stand at the box's edge on its anchor's side (top, middle or bottom).
    pub wrap: Option<bool>,
    /// A line through the middle of a text, as wide as the text: `{"colour": "#d91a1a", "width": 2}` (a player out of the battle).
    pub strike: Option<Strike>,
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
    /// `place: "sides"`: the horizontal distance of the port and starboard columns from the centre, and the row pitch; `"stack"`:
    /// the step from one item to the next; `"pairs"`: the width the two columns share, and the row pitch.
    pub grid: Option<Pair>,
    pub gap: f32,
    pub padding: Padding,
    /// The least size of a widget that fits its contents (a `row`, `column` or `panel` without `size`).
    pub min: Option<Pair>,
    // chart (star map)
    /// The mission's backdrop picture under the chart (default true).
    pub backdrop: Option<bool>,
    /// `[paint, width, cells]`: a grid of `cells` x `cells` over the chart.
    pub lines: Option<(Paint, f32, u32)>,
    /// Pictures per kind: `player`, `ally`, `enemy`, `whale`, `objective`.
    pub icons: HashMap<String, ChartIcon>,
    pub labels: Option<ChartText>,
    // image
    /// How a picture fills its box: `stretch` (default), `contain`, `cover`, or `none` (its own size in px, centred).
    pub fit: Option<String>,
    // star map
    /// `[from, to]`: the widget fades in over this part (0..1) of the star map's open animation.
    pub reveal: Option<[f32; 2]>,
    // chat
    /// A `chat` widget's scroll thumb: a widget that runs down its right edge.
    pub thumb: Option<Box<Widget>>,
    // sprite (image, button)
    /// A retail HUD sprite by name, drawn trim-aware in its untrimmed box (`"{ship.icon}"` or names with bindings follow the game).
    pub sprite: Option<String>,
    /// The sprite shown (with its own hover/pressed art) while the widget's `active` condition holds.
    pub on_sprite: Option<String>,
    /// The sprite's `CursorOver`/`CursorDown` art while hovered/pressed (default: on a button).
    pub states: Option<bool>,
    /// `false`: nothing is drawn while idle (only hover, pressed and `on_sprite` art).
    pub idle: Option<bool>,
    /// `true`: art past the widget's box is not drawn.
    pub clip: Option<bool>,
    /// The art set the sprite and the widget's `@` terms are read in: `player` (default), `menu` (the front-end Navy set) or a set.
    pub skin: Option<String>,
    /// An animation: the sprite's `{frame}` filled with each of these (a count `n`: 0..n-1; a list: its texts), one at a time.
    pub frames: Option<Json>,
    /// Frames a second, looping on game time (stopped while paused).
    pub fps: Option<f32>,
    /// A value binding 0..1 that picks the frame `round(v * (n - 1))` instead of a clock.
    pub by: Option<String>,
    /// The clock `fps` runs on: `game` (default; stops while paused) or `real` (the star map's).
    pub clock: Option<String>,
    /// `x`, `y` or `xy`: the sprite mirrored across its box (the star map's world-line quarters).
    pub flip: Option<String>,
    /// Copies of the image scrolling across its parent (`Scroll`).
    pub scroll: Option<Scroll>,
    /// A radar's full range (the shared `Contacts`' length 1) as a share of its box's width, from its centre.
    pub range: Option<f32>,
    /// `true`: the sprite's untrimmed box is cut to the widget's box (from its top-left) instead of stretched over it.
    pub crop: Option<bool>,
    /// An `image` drawn as a group of `data/hud/slices.json` (`"tooltip"`): its end caps kept, its middle stretched over the box.
    pub slice: Option<String>,
    /// `edges`: both edges of the box on whole pixels (tiles that share their edges, as the classic HUD's part boxes); `box`
    /// (default): its place and its size rounded on their own.
    pub snap: Option<String>,
    /// A vertically centred widget on a screen (anchor `left`, `centre` or `right`) never stands lower than this far above the
    /// screen's bottom (the ship bar above its toggle).
    pub floor: Option<Len>,
}

/// A row's or column's room inside its edges: one number for all four, or `[top, right, bottom, left]` lengths (numbers or retail
/// terms: `"0.5 * @ShipNameBackdrop_Left_WhiteBanner.w + 4"`).
#[derive(Deserialize, Clone, Debug)]
#[serde(untagged)]
pub enum Padding {
    All(f32),
    Sides([Len; 4]),
}
impl Default for Padding {
    fn default() -> Self {
        Padding::All(0.0)
    }
}

/// A widget's `at` or `size`: two lengths, or one expression of retail pairs (`"@COMPASS_WINDOW_BACKGROUND"`, `"@Name.size"`).
#[derive(Deserialize, Clone, Debug, PartialEq)]
#[serde(untagged)]
pub enum Pair {
    Two([Len; 2]),
    Expr(String),
}
impl Default for Pair {
    fn default() -> Self {
        Pair::Two([Len::Num(0.0), Len::Num(0.0)])
    }
}

/// One length: a number in the widget's units, or an expression of retail terms (`"@Move_ToggleWeaponBar_Detail_Down.y -
/// @WeaponBar_ToggleDetail.h"`).
#[derive(Deserialize, Clone, Debug, PartialEq)]
#[serde(untagged)]
pub enum Len {
    Num(f32),
    Expr(String),
}

/// A text's `strike`: the line's colour and its thickness (a length, so `@value(...)` reads it from hud.hdt).
#[derive(Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Strike {
    pub colour: String,
    pub width: Len,
}

/// A retail number a `@` term reads, in reference px of the widget's art set.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Retail<'a> {
    /// A hud.hdt component's `TopLeft X, Y`.
    Offset(&'a str),
    /// A sprite's untrimmed size.
    Size(&'a str),
    /// A part's box on the composed main bar (`hud/bar/<set>.json`): its top-left, `(x, 0)`.
    BarPart(&'a str),
    /// A part's box size on the composed main bar, `(width, height)`; the whole bar's for `""`.
    BarSize(&'a str),
    /// The window's size (`@screen.size`, `.w`, `.h`), in reference px: no art reads it.
    Screen,
    /// A plain number of hud.hdt, by its group and key (`@value(Player Names Window, PlayerNamesWindow: Flag Pixel Width)`): the
    /// art set's, or the one all sets share. Read as both axes.
    Value(&'a str, &'a str),
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Term<'a> {
    Num(f32),
    Pair(Retail<'a>),
    /// One axis of a retail pair: 0 = x / w, 1 = y / h.
    Axis(Retail<'a>, usize),
}

/// The signed terms of an expression; `pair`: of pairs (`@Name`, `@Name.size`), else of lengths (numbers, `@Name.x`, `.y`, `.w`, `.h`).
fn terms(s: &str, pair: bool) -> Result<Vec<(f32, Term<'_>)>, String> {
    let (mut out, mut rest) = (vec![], s.trim());
    loop {
        let mut sign = 1.0;
        if let Some(r) = rest.strip_prefix('-') {
            (sign, rest) = (-1.0, r);
        } else if let Some(r) = rest.strip_prefix('+').filter(|_| !out.is_empty()) {
            rest = r;
        } else if !out.is_empty() {
            return Err(format!("'{s}': expected + or - before '{rest}'"));
        }
        let end = rest.find(['+', '-']).unwrap_or(rest.len());
        let (k, t) = product(rest[..end].trim(), pair).map_err(|e| format!("'{s}': {e}"))?;
        out.push((sign * k, t));
        rest = rest[end..].trim_start();
        if rest.is_empty() {
            return Ok(out);
        }
    }
}

/// A term times numbers (`2 * @ShipBar_StretchedCenter.h`, `{fleet.rows} * @Name.h`): one retail term or number, and numbers. A text
/// binding standing alone for a number is filled when the widget is built; until then (the check) it counts as 1.
fn product(t: &str, pair: bool) -> Result<(f32, Term<'_>), String> {
    if !t.contains('*') {
        return Ok((1.0, term(t, pair)?));
    }
    let (mut k, mut found) = (1.0, None);
    for f in t.split('*').map(str::trim) {
        if let Ok(v) = f.parse::<f32>() {
            k *= v;
        } else if f.len() > 2 && f.starts_with('{') && f.ends_with('}') && !f[1..f.len() - 1].contains(['{', '}']) {
            // A number binding, filled when the widget is built.
        } else if found.is_some() {
            return Err(format!("'{t}': a product is one term times numbers"));
        } else {
            found = Some(term(f, pair)?);
        }
    }
    match found {
        Some(f) => Ok((k, f)),
        None if !pair => Ok((1.0, Term::Num(k))),
        None => Err(format!("'{t}': a pair is an offset (@Name) or a sprite's size (@Name.size), times numbers")),
    }
}

/// Whether a retail name's only binding is `{faction}` (`ShipName_HUDComponent_Backdrop_Center_{faction}`): fixed for a tree, so
/// `--check-mod` looks it up in each art set with the set's name filled in.
pub fn per_faction(n: &str) -> bool {
    !n.replace("{faction}", "").contains('{')
}

fn term(t: &str, pair: bool) -> Result<Term<'_>, String> {
    let named = |n: &'_ str| -> Result<(), String> {
        // Text bindings in a name (`_{item.bank:02}`) are filled when the widget is built; the rest is a hud.hdt name.
        let (mut plain, mut depth) = (String::new(), 0);
        for c in n.chars() {
            match c {
                '{' => depth += 1,
                '}' => depth -= 1,
                c if depth == 0 => plain.push(c),
                _ => {}
            }
            if !(0..=1).contains(&depth) {
                return Err(format!("'@{n}': unbalanced braces"));
            }
        }
        if depth != 0 {
            Err(format!("'@{n}': unbalanced braces"))
        } else if (plain.is_empty() && !n.contains('{')) || !plain.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
            Err(format!("'@{n}' is not a hud.hdt name"))
        } else {
            Ok(())
        }
    };
    if t.is_empty() {
        return Err("a term is missing".into());
    }
    // The window: `@screen.size`, `@screen.w`, `@screen.h` (the star map's world-line quarters).
    if let Some(a) = t.strip_prefix("@screen.") {
        return match (pair, a) {
            (true, "size") => Ok(Term::Pair(Retail::Screen)),
            (false, "w" | "h") => Ok(Term::Axis(Retail::Screen, usize::from(a == "h"))),
            _ => Err("the window is @screen.size, or @screen.w or .h in a length".into()),
        };
    }
    // The composed main bar's boxes (`hud/bar/<set>.json`): `@bar.size`, `@bar.w`, `@bar.h` (the whole bar), `@bar.NAME` (a part's
    // top-left), `@bar.NAME.size`, and `.x`, `.y`, `.w`, `.h` of a part.
    if let Some(rest) = t.strip_prefix("@bar.") {
        let bad = || format!("'{t}': on the main bar, @bar.size, .w or .h (the whole bar), or @bar.NAME, .size, .x, .y, .w or .h (a part's box)");
        let (n, a) = match rest {
            "size" | "w" | "h" => ("", rest),
            _ => rest.rsplit_once('.').filter(|(_, a)| matches!(*a, "size" | "x" | "y" | "w" | "h")).unwrap_or((rest, "")),
        };
        if !n.is_empty() {
            named(n)?;
        }
        return match (pair, a) {
            (true, "") if !n.is_empty() => Ok(Term::Pair(Retail::BarPart(n))),
            (true, "size") => Ok(Term::Pair(Retail::BarSize(n))),
            (false, "x" | "y") if !n.is_empty() => Ok(Term::Axis(Retail::BarPart(n), usize::from(a == "y"))),
            (false, "w" | "h") => Ok(Term::Axis(Retail::BarSize(n), usize::from(a == "h"))),
            _ => Err(bad()),
        };
    }
    if pair {
        let Some(n) = t.strip_prefix('@') else { return Err(format!("'{t}': a pair is an offset (@Name) or a sprite's size (@Name.size)")) };
        return match n.strip_suffix(".size") {
            Some(n) => named(n).map(|_| Term::Pair(Retail::Size(n))),
            None => named(n).map(|_| Term::Pair(Retail::Offset(n))),
        };
    }
    if let Ok(v) = t.parse::<f32>() {
        return Ok(Term::Num(v));
    }
    // A plain hud.hdt number: `@value(GROUP, KEY)` (stage 4 A4), a length.
    if let Some(inner) = t.strip_prefix("@value(") {
        let bad = || format!("'{t}': a hud.hdt number is @value(GROUP, KEY), a length");
        let (g, k) = inner.strip_suffix(')').and_then(|r| r.split_once(',')).ok_or_else(bad)?;
        let (g, k) = (g.trim(), k.trim());
        return if pair || g.is_empty() || k.is_empty() { Err(bad()) } else { Ok(Term::Axis(Retail::Value(g, k), 0)) };
    }
    let axis = t.strip_prefix('@').and_then(|n| n.rsplit_once('.'));
    let Some((n, a)) = axis.filter(|(_, a)| matches!(*a, "x" | "y" | "w" | "h")) else {
        return Err(format!("'{t}': a length is a number, @Name.x or .y (an offset) or @Name.w or .h (a sprite's size)"));
    };
    named(n)?;
    Ok(match a {
        "x" => Term::Axis(Retail::Offset(n), 0),
        "y" => Term::Axis(Retail::Offset(n), 1),
        "w" => Term::Axis(Retail::Size(n), 0),
        _ => Term::Axis(Retail::Size(n), 1),
    })
}

impl Pair {
    /// The two lengths in the widget's units: retail terms are read by `look` (reference px; a name it lacks reads 0) and times `k`
    /// (widget units per reference px); a term that does not parse (reported by [`check`]) reads 0.
    pub fn resolve(&self, k: f32, look: &dyn Fn(Retail) -> Option<Vec2>) -> [f32; 2] {
        let value = |t: Term, axis: usize| match t {
            Term::Num(v) => v,
            Term::Pair(r) => look(r).map_or(0.0, |v| v[axis]) * k,
            Term::Axis(r, a) => look(r).map_or(0.0, |v| v[a]) * k,
        };
        let sum = |s: &str, pair: bool, axis: usize| terms(s, pair).map_or(0.0, |ts| ts.into_iter().map(|(sign, t)| sign * value(t, axis)).sum());
        match self {
            Pair::Two(ls) => [0, 1].map(|i| match &ls[i] {
                Len::Num(v) => *v,
                Len::Expr(e) => sum(e, false, i),
            }),
            Pair::Expr(e) => [0, 1].map(|i| sum(e, true, i)),
        }
    }
    /// The retail names the pair reads, or why it does not parse.
    pub fn names(&self) -> Result<Vec<Retail<'_>>, String> {
        let exprs: Vec<(&str, bool)> = match self {
            Pair::Two(ls) => ls.iter().filter_map(|l| if let Len::Expr(e) = l { Some((e.as_str(), false)) } else { None }).collect(),
            Pair::Expr(e) => vec![(e.as_str(), true)],
        };
        let mut out = vec![];
        for (e, pair) in exprs {
            out.extend(terms(e, pair)?.into_iter().filter_map(|(_, t)| match t {
                Term::Num(_) => None,
                Term::Pair(r) | Term::Axis(r, _) => Some(r),
            }));
        }
        Ok(out)
    }
    /// The expressions, each with what `fill` makes of it (the text bindings in its names filled for one item).
    pub fn filled(&self, fill: &dyn Fn(&str) -> String) -> Pair {
        let f = |e: &String| if e.contains('{') { fill(e) } else { e.clone() };
        match self {
            Pair::Two(ls) => Pair::Two(ls.clone().map(|l| match l {
                Len::Expr(e) => Len::Expr(f(&e)),
                n => n,
            })),
            Pair::Expr(e) => Pair::Expr(f(e)),
        }
    }
    /// The expressions with text bindings in them.
    pub fn templates(&self) -> Vec<&str> {
        match self {
            Pair::Two(ls) => ls.iter().filter_map(|l| if let Len::Expr(e) = l { Some(e.as_str()) } else { None }).collect(),
            Pair::Expr(e) => vec![e.as_str()],
        }
        .into_iter()
        .filter(|e| e.contains('{'))
        .collect()
    }
    /// Plain numbers only (a pair with retail terms is `None`).
    pub fn numbers(&self) -> Option<[f32; 2]> {
        match self {
            Pair::Two([Len::Num(a), Len::Num(b)]) => Some([*a, *b]),
            _ => None,
        }
    }
}

impl Len {
    /// The length as the second of a pair (the pair's code reads, fills and checks it).
    pub fn as_pair(&self) -> Pair {
        Pair::Two([Len::Num(0.0), self.clone()])
    }
}

/// Reference px per window height (the classic HUD's 640x480 art at 960 px high is 1:1).
pub const REF_H: f32 = 960.0;
/// Layout units per window height.
pub const UNIT_H: f32 = 1080.0;
/// Front-end canvas px per window height (the retail 800x600 screens, such as the journal's).
pub const CANVAS_H: f32 = 600.0;
/// Widget units per window height under `units` (`ref`, `canvas` or `layout`, the default).
pub fn units_h(units: Option<&str>) -> Option<f32> {
    match units {
        None | Some("layout") => Some(UNIT_H),
        Some("ref") => Some(REF_H),
        Some("canvas") => Some(CANVAS_H),
        Some(_) => None,
    }
}

/// The art sets a `skin` may name, besides `player` and `menu`.
pub const SKINS: &[&str] = &["Navy", "Pirate", "Procyon"];
/// The art set a widget's `skin` names, with `player` the player's.
pub fn skin_of(key: Option<&str>, player: &'static str) -> &'static str {
    match key {
        Some("menu") => crate::sprites::MENU_SKIN,
        Some(k) => SKINS.iter().find(|s| **s == k).copied().unwrap_or(player),
        None => player,
    }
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
    "wrap",
    "strike",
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
    "fit",
    "reveal",
    "thumb",
    "units",
    "sprite",
    "on_sprite",
    "states",
    "idle",
    "clip",
    "skin",
    "when",
    "frames",
    "fps",
    "by",
    "range",
    "crop",
    "snap",
    "slice",
    "floor",
    "min",
    "clock",
    "flip",
    "scroll",
];
pub const WIDGET_TYPES: &[&str] = &["panel", "row", "column", "text", "image", "gauge", "button", "repeat", "chart", "chat", "radar"];
/// A radar's icon kinds.
const RADAR_KINDS: &[&str] = &["enemy", "friend"];
pub const FITS: &[&str] = &["stretch", "contain", "cover", "none"];
pub const ANCHORS: &[&str] = &["top-left", "top", "top-right", "left", "centre", "center", "right", "bottom-left", "bottom", "bottom-right"];
const CHART_KINDS: &[&str] = &["player", "ally", "enemy", "whale", "objective"];

impl Layout {
    /// The style a reference names; an unknown name is no style (reported by [`check`]).
    pub fn style(&self, r: Option<&StyleRef>) -> Style {
        match r {
            None => Style::default(),
            Some(StyleRef::Inline(s)) => (**s).clone(),
            Some(StyleRef::Name(n)) => self.styles.get(n).cloned().unwrap_or_default(),
            Some(StyleRef::Names(ns)) => ns.iter().fold(Style::default(), |acc, n| acc.merged(&self.styles.get(n).cloned().unwrap_or_default())),
        }
    }
    /// A widget's resting style: its named styles, then its own keys.
    pub fn base_style(&self, w: &Widget) -> Style {
        self.style(w.style.as_ref()).merged(&w.own)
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
    /// A slot of the options menu.
    Slot,
    /// A row of the ship bar's frame (`fleet_rows`).
    Row,
    /// A row of the player list (`players`).
    Player,
    /// A live boarding fight (`world.boarding`).
    Fight,
}
impl Scope {
    fn name(self) -> &'static str {
        match self {
            Scope::None => "outside a repeat",
            Scope::Gun => "in a repeat over guns",
            Scope::Fleet => "in a repeat over fleet",
            Scope::Engine => "in a repeat over engine_orders",
            Scope::Formation => "in a repeat over formations",
            Scope::Ship => "in a ship label or the target mark",
            Scope::Slot => "in a menu slot",
            Scope::Row => "in a repeat over fleet_rows",
            Scope::Player => "in a repeat over players",
            Scope::Fight => "in world.boarding",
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
    /// The talking head's iris is shut (`head.open` is 0).
    HeadClosed,
    /// The talking head's iris is fully open (`head.open` is 1).
    HeadOpened,
    Docking,
    Boarding,
    AutoFire,
    Radar,
    CeaseFire,
    MapHasObjectives,
    /// A ship other than the command ship is selected (its name plate shows).
    SelectedOther,
    /// The network match's battle notice is showing (`commands::net::BattleNotice`).
    Notice,
    /// The battle is decided and its end line shows (`scenario::EndLine`).
    Ended,
    /// The battle is loading (`loading::Loading`): what it shows is not ready yet.
    Loading,
    /// The mission rules show a full-screen picture (`Open HUD Texture Overlay`: the end credits, the tutorial pages).
    Overlay,
    /// Gameplay speech at the docked talking head shows (the subtitle over the battle).
    MissionSpeech,
    /// A line shows while the cutscene bars are up (either floating head).
    MissionCutscene,
    /// A line shows at the floating talking head at the top left (speech `head` 0).
    MissionTop,
    /// A line shows at the floating talking head at the bottom right (speech `head` 1 in a cutscene).
    MissionBottom,
    /// The floating talking head's line has a speaker's portrait.
    MissionPortrait,
    /// The cutscene bars show.
    MissionBars,
    /// Not retail: `OP Fade` darkens the picture.
    MissionFade,
    /// Never on: retired by #834 (the original has no hint line); kept for format 1.
    MissionHint,
    /// Never on: kept so older layouts load (a battle's end shows the Game Summary since #939 step 8).
    MissionEnd,
    /// Mission one's opening runs.
    Briefing,
    /// A line of the opening plays.
    BriefingLine,
    /// The battle has a player list (a skirmish's lobby slots).
    Players,
    /// The map lets the players change their alliances (the alliance icons are buttons).
    PlayersChangeable,
    /// The player still has a ship afloat.
    PlayerAlive,
    /// The row is the local player's.
    PlayerLocal,
    /// The player and the local player are allied (both ways).
    PlayerAllied,
    GunReady,
    GunRecharging,
    GunDestroyed,
    GunOutOfRange,
    GunArmed,
    GunVolley,
    /// Not retail: the bank has a shell in flight a click on its icon sets off (`combat::FusedBanks`, #257).
    GunDetonate,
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
    /// The open options menu is the enemy, friendly or own-ship variant.
    MenuEnemy,
    MenuFriendly,
    MenuOwn,
    /// A menu slot can be clicked.
    SlotEnabled,
    /// The mouse is on the item: a menu slot, or a gun bank's button (hovered or pressed).
    ItemHover,
    /// The ship bar's last row (its frame's bottom piece).
    RowLast,
    /// The fleet's formation is this one (`formation.<key>`; the formation buttons' active art).
    Formation(Formation),
    /// A boarding fight's target is not the player's side: the player's side boards.
    FightAttacking,
    /// The mission's journal is open (`menu::journal`).
    Journal,
    /// The journal's opening has reached its contents (its title, page and buttons show).
    JournalReady,
    /// The journal has a page before, or after, the one shown.
    JournalHasPrev,
    JournalHasNext,
    /// The journal's book picture is in the assets (`menu/journal_bg.png`: an older import has none).
    JournalBook,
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
    ("head.closed", Flag::HeadClosed, ANY),
    ("head.opened", Flag::HeadOpened, ANY),
    ("docking", Flag::Docking, ANY),
    ("boarding", Flag::Boarding, ANY),
    ("auto_fire", Flag::AutoFire, ANY),
    ("radar", Flag::Radar, ANY),
    ("cease_fire", Flag::CeaseFire, ANY),
    ("map.has_objectives", Flag::MapHasObjectives, ANY),
    ("selected.other", Flag::SelectedOther, ANY),
    ("notice", Flag::Notice, ANY),
    ("ended", Flag::Ended, ANY),
    ("loading", Flag::Loading, ANY),
    ("overlay", Flag::Overlay, ANY),
    ("mission.speech", Flag::MissionSpeech, ANY),
    ("mission.cutscene", Flag::MissionCutscene, ANY),
    ("mission.top", Flag::MissionTop, ANY),
    ("mission.bottom", Flag::MissionBottom, ANY),
    ("mission.portrait", Flag::MissionPortrait, ANY),
    ("mission.bars", Flag::MissionBars, ANY),
    ("mission.fade", Flag::MissionFade, ANY),
    ("mission.hint", Flag::MissionHint, ANY),
    ("mission.end", Flag::MissionEnd, ANY),
    ("briefing", Flag::Briefing, ANY),
    ("briefing.line", Flag::BriefingLine, ANY),
    ("players", Flag::Players, ANY),
    ("players.changeable", Flag::PlayersChangeable, ANY),
    ("item.alive", Flag::PlayerAlive, &[S::Player]),
    ("item.local", Flag::PlayerLocal, &[S::Player]),
    ("item.allied", Flag::PlayerAllied, &[S::Player]),
    ("item.ready", Flag::GunReady, &[S::Gun]),
    ("item.recharging", Flag::GunRecharging, &[S::Gun]),
    ("item.destroyed", Flag::GunDestroyed, &[S::Gun]),
    ("item.out_of_range", Flag::GunOutOfRange, &[S::Gun]),
    ("item.armed", Flag::GunArmed, &[S::Gun]),
    ("item.volley", Flag::GunVolley, &[S::Gun]),
    ("item.detonate", Flag::GunDetonate, &[S::Gun]),
    ("item.selected", Flag::RowSelected, &[S::Fleet]),
    ("item.docking", Flag::RowDocking, &[S::Fleet]),
    ("item.boarding", Flag::RowBoarding, &[S::Fleet]),
    ("item.active", Flag::ItemActive, &[S::Engine, S::Formation]),
    ("item.friendly", Flag::ShipFriendly, &[S::Ship]),
    ("item.enemy", Flag::ShipEnemy, &[S::Ship]),
    ("item.player", Flag::ShipPlayer, &[S::Ship]),
    ("menu.enemy", Flag::MenuEnemy, ANY),
    ("menu.friendly", Flag::MenuFriendly, ANY),
    ("menu.own", Flag::MenuOwn, ANY),
    ("item.enabled", Flag::SlotEnabled, &[S::Slot]),
    ("item.hover", Flag::ItemHover, &[S::Slot, S::Gun]),
    ("item.last", Flag::RowLast, &[S::Row]),
    ("item.attacking", Flag::FightAttacking, &[S::Fight]),
    ("journal", Flag::Journal, ANY),
    ("journal.ready", Flag::JournalReady, ANY),
    ("journal.has_prev", Flag::JournalHasPrev, ANY),
    ("journal.has_next", Flag::JournalHasNext, ANY),
    ("journal.book", Flag::JournalBook, ANY),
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
    /// 0..1 and back twice a second, real time: the beat a waiting volley's bank pulses to (PROVISIONAL, `panels::volley_pulse`).
    Pulse,
    /// The ordered engine order as 0, 1/3, 2/3, 1 (Stop, Slow, Full, Emergency): `by` picks its frame of four.
    EngineLevel,
    /// Not retail: how black `OP Fade` makes the picture, 0..1.
    MissionFade,
    /// A boarding fight's share of strength on the player's side (`boarding::friendly_share`).
    FightShare,
    /// How far the journal has opened.
    JournalOpen,
}
const VALUES: &[(&str, Value, &[Scope])] = &[
    ("ship.hull", Value::Hull, ANY),
    ("ship.crew", Value::Crew, ANY),
    ("ship.sail", Value::Sail, ANY),
    ("head.open", Value::HeadOpen, ANY),
    ("item.recharge", Value::GunRecharge, &[S::Gun]),
    ("item.health", Value::ItemHealth, &[S::Fleet, S::Ship]),
    ("pulse", Value::Pulse, ANY),
    ("engine.level", Value::EngineLevel, ANY),
    ("mission.fade", Value::MissionFade, ANY),
    ("item.share", Value::FightShare, &[S::Fight]),
    ("journal.open", Value::JournalOpen, ANY),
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
    /// The selected ship's name (the name plate's text).
    SelectedName,
    /// A fleet row's, an engine order's or a labelled ship's name.
    ItemName,
    /// An engine order's or a formation's key (`full`, `line_abreast`).
    ItemKey,
    /// A menu slot's retail icon (`OPTIONS_MENU_BUTTON_DOCK`), as the classic menu picks it.
    ItemSprite,
    /// The player's art set in lower case (`navy`, `pirate`, `procyon`), for paths such as `hud/bar/{skin}.png`.
    Skin,
    /// The player's art set as retail names write it (`Navy`, `Pirate`, `Procyon`), for sprites such as
    /// `ShipName_HUDComponent_Backdrop_Left_{faction}`. Fixed for a tree, so such a name is looked up in each art set.
    Faction,
    /// A gun bank's number on its class (`combat::banks`), for retail names such as `@WeaponBar_SlotOffset_From_TopLeft_{item.bank:02}`.
    ItemBank,
    /// The ship bar's rows: two fleet ships a row, at least one ([`ship_bar_rows`]); a number for lengths (`{fleet.rows} * @Name.h`).
    FleetRows,
    /// The network match's battle notice ("Connection lost with Bob.").
    Notice,
    /// The battle's end line ("Game Lost!  Exiting..."), from the string table.
    EndLine,
    /// The name of the mission rules' full-screen picture (`credit01`: `hud/overlay/credit01.png`), empty without one.
    Overlay,
    /// Gameplay speech's line.
    MissionSpeech,
    /// A cutscene's line (either floating head).
    MissionCutscene,
    /// The floating talking head's line at the top left.
    MissionTop,
    /// The floating talking head's line at the bottom right.
    MissionBottom,
    /// Always empty: retired by #834; kept for format 1.
    MissionHint,
    /// Always empty: kept so older layouts load (a battle's end shows the Game Summary since #939 step 8).
    MissionEnd,
    /// The opening's line.
    BriefingLine,
    /// The player list's rows, a number for lengths (`"{players.count} * 23"`).
    PlayersCount,
    /// A player's flag number, for its picture's name (`FrontEnd_Flag_Small_Icon_{item.flag:02}`).
    ItemFlag,
    /// The journal's title, and the text of its page shown.
    JournalTitle,
    JournalText,
    /// The path of the journal's book picture, empty without one (`"src": "{journal.backdrop}"`).
    JournalBackdrop,
}
const TEXTS: &[(&str, Text, &[Scope])] = &[
    ("ship.name", Text::ShipName, ANY),
    ("ship.class", Text::ShipClass, ANY),
    ("speed.label", Text::SpeedLabel, ANY),
    ("head.name", Text::HeadName, ANY),
    ("map.objectives", Text::MapObjectives, ANY),
    ("selected.name", Text::SelectedName, ANY),
    ("skin", Text::Skin, ANY),
    ("faction", Text::Faction, ANY),
    ("item.name", Text::ItemName, &[S::Fleet, S::Engine, S::Ship, S::Player]),
    ("item.key", Text::ItemKey, &[S::Engine, S::Formation, S::Slot]),
    ("item.sprite", Text::ItemSprite, &[S::Slot]),
    ("item.bank", Text::ItemBank, &[S::Gun]),
    ("fleet.rows", Text::FleetRows, ANY),
    ("notice.text", Text::Notice, ANY),
    ("end.line", Text::EndLine, ANY),
    ("overlay.name", Text::Overlay, ANY),
    ("mission.speech", Text::MissionSpeech, ANY),
    ("mission.cutscene", Text::MissionCutscene, ANY),
    ("mission.top", Text::MissionTop, ANY),
    ("mission.bottom", Text::MissionBottom, ANY),
    ("mission.hint", Text::MissionHint, ANY),
    ("mission.end", Text::MissionEnd, ANY),
    ("briefing.line", Text::BriefingLine, ANY),
    ("players.count", Text::PlayersCount, ANY),
    ("item.flag", Text::ItemFlag, &[S::Player]),
    ("journal.title", Text::JournalTitle, ANY),
    ("journal.text", Text::JournalText, ANY),
    ("journal.backdrop", Text::JournalBackdrop, ANY),
];

/// A text with bindings in braces: `"Captain of the {ship.name}"`.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Template(pub Vec<Piece>);
#[derive(Clone, PartialEq, Debug)]
pub enum Piece {
    Plain(String),
    Bound(Text),
    /// `{name:0N}`: the text padded with zeros on the left to `N` characters.
    Padded(Text, usize),
}
impl Template {
    /// Whether any part changes with the game.
    pub fn is_live(&self) -> bool {
        self.0.iter().any(|p| !matches!(p, Piece::Plain(_)))
    }
    /// Whether its only binding is `{faction}`: a retail name fixed for a tree, which `--check-mod` looks up in each art set.
    pub fn per_faction(&self) -> bool {
        self.0.iter().all(|p| matches!(p, Piece::Plain(_) | Piece::Bound(Text::Faction)))
    }
    /// The text, with `bound` filling each binding.
    pub fn fill(&self, mut bound: impl FnMut(Text) -> String) -> String {
        self.0
            .iter()
            .map(|p| match p {
                Piece::Plain(s) => s.clone(),
                Piece::Bound(t) => bound(*t),
                Piece::Padded(t, n) => format!("{:0>n$}", bound(*t)),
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
    /// The cutscene banner's speaker.
    MissionPortrait,
    /// The picture of the journal's page shown.
    JournalPicture,
}
const PICTURES: &[(&str, Picture, &[Scope])] = &[
    ("ship.icon", Picture::ShipIcon, ANY),
    ("ship.outline", Picture::ShipOutline, ANY),
    ("head.portrait", Picture::HeadPortrait, ANY),
    ("item.icon", Picture::ItemIcon, &[S::Gun, S::Fleet]),
    ("mission.portrait", Picture::MissionPortrait, ANY),
    ("journal.picture", Picture::JournalPicture, ANY),
];

/// A colour, or a colour binding: `{item.colour}` (a labelled ship's banner colour), `{mission.speech_colour}` (the speech event's
/// text colour), `{journal.ink}` (the journal's text colour).
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Tint {
    Fixed(Color),
    ItemColour,
    SpeechColour,
    /// The journal's title and text colour: hud.hdt's on the black glass, a dark ink on the book picture.
    JournalInk,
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
    /// A formation button (`formation.<key>`): the fleet takes that formation.
    Formation(Formation),
    /// The retail speed dial: the order nearest the click in the widget's box (shared `panels::engine_input`).
    EngineDial,
    /// The item's own action: fire or arm a gun bank, select a fleet row, order an engine order or a formation, look at a player's
    /// ships.
    Item,
    /// A player's alliance icon: offer, accept, withdraw or break an alliance (shared `alliance::click`).
    Alliance,
    /// The journal's buttons (`menu::journal::JournalButton`).
    JournalPrev,
    JournalNext,
    JournalExit,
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
    ("engine_dial", Action::EngineDial, ANY),
    ("item", Action::Item, &[S::Gun, S::Fleet, S::Engine, S::Formation, S::Player]),
    ("alliance", Action::Alliance, &[S::Player]),
    ("journal.prev", Action::JournalPrev, ANY),
    ("journal.next", Action::JournalNext, ANY),
    ("journal.exit", Action::JournalExit, ANY),
];

/// The list a `repeat` goes over.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum List {
    Guns,
    Fleet,
    EngineOrders,
    Formations,
    /// The ship bar's rows ([`ship_bar_rows`]).
    FleetRows,
    /// The player list's rows (`alliance::Roster`).
    Players,
}
impl List {
    pub fn scope(self) -> Scope {
        match self {
            List::Guns => Scope::Gun,
            List::Fleet => Scope::Fleet,
            List::EngineOrders => Scope::Engine,
            List::Formations => Scope::Formation,
            List::FleetRows => Scope::Row,
            List::Players => Scope::Player,
        }
    }
}
const LISTS: &[(&str, List, &[Scope])] = &[
    ("guns", List::Guns, ANY),
    ("fleet", List::Fleet, ANY),
    ("engine_orders", List::EngineOrders, ANY),
    ("formations", List::Formations, ANY),
    ("fleet_rows", List::FleetRows, ANY),
    ("players", List::Players, ANY),
];

/// The rows of the ship bar for `n` fleet ships: two a row, at least one (the frame's top and bottom pieces).
pub fn ship_bar_rows(n: usize) -> usize {
    n.div_ceil(2).max(1)
}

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

/// The formation button a key names (`formation.<key>`).
fn formation(key: &str) -> Result<Formation, String> {
    Formation::BUTTONS.iter().copied().find(|f| formation_key(*f) == key).ok_or_else(|| {
        let keys: Vec<String> = Formation::BUTTONS.iter().map(|f| formation_key(*f)).collect();
        format!("no formation '{key}' ({})", keys.join(", "))
    })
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
        if let Some(f) = s.strip_prefix("formation.") {
            return formation(f).map(|f| Cond::Flag(Flag::Formation(f)));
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

/// How an animated sprite picks its frame.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Clock {
    /// Frames a second, looping on game time (`false`) or real time (`true`).
    Fps(f32, bool),
    /// `round(v * (n - 1))` of a value 0..1.
    By(Value),
}

impl Widget {
    /// The sprite names of an animation, its sprite's `{frame}` filled with each of `frames` (empty: not animated).
    pub fn frame_names(&self) -> Result<Vec<String>, String> {
        let Some(frames) = &self.frames else {
            return match &self.sprite {
                Some(s) if s.contains("{frame}") => Err("`{frame}` is filled by `frames`: give the widget `frames`".into()),
                _ => Ok(vec![]),
            };
        };
        let texts: Vec<String> = match frames {
            Json::Number(n) => match n.as_u64().filter(|n| (1..=1000).contains(n)) {
                Some(n) => (0..n).map(|i| i.to_string()).collect(),
                None => return Err(format!("frames {n}: a count of 1 or more, or a list of texts")),
            },
            Json::Array(a) if !a.is_empty() && a.iter().all(Json::is_string) => a.iter().filter_map(|t| t.as_str().map(String::from)).collect(),
            _ => return Err("frames is a count of 1 or more, or a list of texts".into()),
        };
        match &self.sprite {
            Some(s) if s.contains("{frame}") => Ok(texts.iter().map(|t| s.replace("{frame}", t)).collect()),
            Some(_) => Err("the sprite's name has no `{frame}` for the frames to fill".into()),
            None => Err("frames animate a `sprite`: give the widget one with `{frame}` in its name".into()),
        }
    }
    /// What picks an animation's frame: `fps` or `by` (`None` when neither or both are given, which the check reports).
    pub fn clock(&self, scope: Scope) -> Option<Clock> {
        match (self.fps, &self.by) {
            (Some(f), None) if f > 0.0 && f.is_finite() => Some(Clock::Fps(f, self.clock.as_deref() == Some("real"))),
            (None, Some(b)) => Value::parse(b, scope).ok().map(Clock::By),
            _ => None,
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
        if let Some(f) = s.strip_prefix("formation.") {
            return formation(f).map(Action::Formation);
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
        /// The widest `{name:0N}`: a typo must not make a text of a billion zeros.
        const MAX_PAD: usize = 9;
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
            let (name, pad) = match rest[open + 1..open + close].split_once(':') {
                Some((name, spec)) => match spec.strip_prefix('0').and_then(|n| n.parse::<usize>().ok()).filter(|n| *n <= MAX_PAD) {
                    Some(n) => (name, Some(n)),
                    None => {
                        errors.push(format!("'{{{name}:{spec}}}': the only format is :0N, zeros up to N characters (N at most {MAX_PAD})"));
                        (name, None)
                    }
                },
                None => (&rest[open + 1..open + close], None),
            };
            match (find("text", TEXTS, name, scope), pad) {
                (Ok(t), Some(n)) => out.push(Piece::Padded(t, n)),
                (Ok(t), None) => out.push(Piece::Bound(t)),
                (Err(e), _) => errors.push(e),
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
            "{item.colour}" if matches!(scope, Scope::Ship | Scope::Player) => Ok(Tint::ItemColour),
            "{item.colour}" => Err(format!("colour '{{item.colour}}' cannot be used {}", scope.name())),
            "{mission.speech_colour}" => Ok(Tint::SpeechColour),
            "{journal.ink}" => Ok(Tint::JournalInk),
            c => crate::theme::hex(c).map(Tint::Fixed).ok_or_else(|| format!("'{c}' is not a #RRGGBB or #RRGGBBAA colour")),
        }
    }
}

/// What a picture source names: a live picture binding (`"{ship.icon}"`), or an overlay path. An image's path with braces follows
/// the game (`"hud/overlay/{overlay.name}.png"`), and draws nothing while a binding in it is empty; in a repeat it is filled once
/// per item (`"hud/my/formation_{item.key}.png"`).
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

/// Everything [`check`] found, every overlay file the layout names (pictures and fonts) and every retail sprite and hud.hdt offset
/// it names by a fixed name, each with where it names it (`--check-mod` looks them up in the imported assets).
#[derive(Default, Debug)]
pub struct Report {
    pub problems: Vec<Problem>,
    pub files: Vec<(JsonPath, String)>,
    pub art: Vec<(JsonPath, ArtName)>,
}

/// A retail name a layout reads: a sprite (`hud/sprites/<name>/<set>.json`) or a hud.hdt offset (`hud/hud.json`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ArtName {
    Sprite(String),
    Offset(String),
    /// A part of the composed main bar (`hud/bar/<set>.json`); `""`: the bar itself.
    BarPart(String),
    /// A group of `data/hud/slices.json`, drawn from its strip `hud/tex/slice_<group>_<set>_nocursor.png`.
    Slice(String),
    /// A plain hud.hdt number: its group and key (`hud/hud.json`).
    Value(String, String),
}
impl ArtName {
    /// The art a retail term reads (`None`: the window, which is not art).
    pub fn of(r: Retail) -> Option<ArtName> {
        match r {
            Retail::Offset(n) => Some(ArtName::Offset(n.to_string())),
            Retail::Size(n) => Some(ArtName::Sprite(n.to_string())),
            Retail::BarPart(n) | Retail::BarSize(n) => Some(ArtName::BarPart(n.to_string())),
            Retail::Value(g, k) => Some(ArtName::Value(g.to_string(), k.to_string())),
            Retail::Screen => None,
        }
    }
}

impl Report {
    fn error(&mut self, at: &JsonPath, message: impl Into<String>) {
        self.problems.push(Problem { at: at.clone(), error: true, message: message.into() });
    }
    fn warn(&mut self, at: &JsonPath, message: impl Into<String>) {
        self.problems.push(Problem { at: at.clone(), error: false, message: message.into() });
    }
    fn keys(&mut self, at: &JsonPath, v: &Json, known: &[&str]) {
        for k in v.as_object().into_iter().flat_map(|o| o.keys()) {
            // `_comment` (any key starting with `_`) is a note for people.
            if !known.contains(&k.as_str()) && !k.starts_with('_') {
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
    r.keys(&root, doc, &["version", "fonts", "styles", "screens", "world", "pointer", "edits"]);
    if doc.get("edits").is_some() {
        r.error(&root.clone().key("edits"), "edits change the layout named by `extends`, and this file has none");
    }
    duplicate_ids(&mut r, doc);
    r.keys(&root.clone().key("screens"), &doc["screens"], &["battle", "map", "chat", "plate", "messages"]);
    r.keys(&root.clone().key("world"), &doc["world"], &["ring", "labels", "course", "target", "boarding"]);
    r.keys(&root.clone().key("pointer"), &doc["pointer"], &["cursors", "menu"]);
    let pointer = root.clone().key("pointer");
    for (k, c) in &layout.pointer.cursors {
        let at = pointer.clone().key("cursors").key(k.clone());
        r.keys(&at, &doc["pointer"]["cursors"][k], &["image", "sprite", "units", "size", "hot"]);
        if k != DEFAULT_CURSOR && cursor_sprite(k).is_none() {
            let names = CURSORS.iter().map(|c| c.0).chain([DEFAULT_CURSOR]);
            r.error(&at, format!("no cursor '{k}'{}", did_you_mean(nearest(k, names))));
        }
        match (&c.sprite, c.image.is_empty()) {
            (Some(n), true) => r.art.push((at.clone().key("sprite"), ArtName::Sprite(n.clone()))),
            (None, false) => r.file(at.clone().key("image"), &c.image),
            _ => r.error(&at, "a cursor is an overlay `image` or a retail `sprite`: give one of them"),
        }
        if c.sprite.is_none() && c.size.iter().any(|v| *v <= 0.0) {
            r.error(&at.clone().key("size"), "an image cursor needs a `size`");
        }
        // `canvas` is for widgets only: a cursor's art and hot spot are drawn in reference px.
        if let Some(u) = c.units.as_ref().filter(|u| !matches!(u.as_str(), "ref" | "layout")) {
            r.error(&at.clone().key("units"), format!("units '{u}' (ref or layout)"));
        }
        match c.hot.as_ref().map(Pair::names) {
            Some(Ok(names)) => r.art.extend(names.into_iter().filter_map(|n| ArtName::of(n).map(|a| (at.clone().key("hot"), a)))),
            Some(Err(e)) => r.error(&at.clone().key("hot"), e),
            None => {}
        }
    }
    if layout.pointer.menu.is_some() {
        let at = pointer.clone().key("menu");
        let m = &doc["pointer"]["menu"];
        r.keys(&at, m, &["slot", "ring", "start", "place", "backdrop", "slots"]);
        if let Some(p) = m["place"].as_str().filter(|p| !matches!(*p, "ring" | "offsets")) {
            r.error(&at.clone().key("place"), format!("place '{p}' (ring or offsets)"));
        }
        for (i, w) in m["backdrop"].as_array().into_iter().flatten().enumerate() {
            widget(&mut r, &layout, &at.clone().key("backdrop").index(i), w, Scope::None, Place::Hud);
        }
        for (i, w) in m["slots"].as_array().into_iter().flatten().enumerate() {
            widget(&mut r, &layout, &at.clone().key("slots").index(i), w, Scope::Slot, Place::Hud);
        }
    }
    for (name, path) in &layout.fonts {
        r.file(root.clone().key("fonts").key(name.clone()), path);
    }
    for (name, s) in &layout.styles {
        let at = root.clone().key("styles").key(name.clone());
        r.keys(&at, &doc["styles"][name], STYLE_KEYS);
        // A named style may be used under a label, where `{item.colour}` is known.
        style_colours(&mut r, &at, s, Scope::Ship);
    }
    for (screen, place) in [("battle", Place::Hud), ("map", Place::Map), ("messages", Place::Hud)] {
        let at = root.clone().key("screens").key(screen);
        for (i, w) in doc["screens"][screen].as_array().into_iter().flatten().enumerate() {
            widget(&mut r, &layout, &at.clone().index(i), w, Scope::None, place);
        }
    }
    for (screen, place) in [("chat", Place::Chat), ("plate", Place::Hud)] {
        let (at, v) = (root.clone().key("screens").key(screen), &doc["screens"][screen]);
        if v.is_null() {
            continue;
        }
        widget(&mut r, &layout, &at, v, Scope::None, place);
        if place == Place::Chat && count_type(v, "chat") != 1 {
            r.warn(&at, "the chat panel needs exactly one `chat` widget to show the lines");
        }
    }
    let world = root.clone().key("world");
    for (i, w) in doc["world"]["labels"].as_array().into_iter().flatten().enumerate() {
        widget(&mut r, &layout, &world.clone().key("labels").index(i), w, Scope::Ship, Place::Hud);
    }
    if layout.world.boarding.is_some() {
        let at = world.clone().key("boarding");
        let b = &doc["world"]["boarding"];
        r.keys(&at, b, &["near", "widgets"]);
        if b["near"].as_f64().is_some_and(|n| n <= 0.0) {
            r.error(&at.clone().key("near"), "near is a distance from the camera, above 0");
        }
        for (i, w) in b["widgets"].as_array().into_iter().flatten().enumerate() {
            widget(&mut r, &layout, &at.clone().key("widgets").index(i), w, Scope::Fight, Place::Hud);
        }
    }
    if layout.world.target.is_some() {
        let at = world.clone().key("target");
        let t = &doc["world"]["target"];
        r.keys(&at, t, &["min", "scale", "widgets", "units", "corners"]);
        if let Some(u) = t["units"].as_str().filter(|u| !matches!(*u, "ref" | "layout")) {
            r.error(&at.clone().key("units"), format!("units '{u}' (ref or layout)"));
        }
        if let Some(c) = layout.world.target.as_ref().and_then(|t| t.corners.as_ref()) {
            let at = at.clone().key("corners");
            r.keys(&at, &t["corners"], &["sprite", "size", "from"]);
            if c.sprite.is_empty() {
                r.error(&at.clone().key("sprite"), "corners draw a retail `sprite`: give its name");
            } else {
                r.art.push((at.clone().key("sprite"), ArtName::Sprite(c.sprite.clone())));
            }
            if c.size.iter().chain(&c.from).any(|v| *v < 0.0) || c.size[1] > c.size[2] {
                r.error(&at, "size is [times the target's radius, least, most] and from [times its radius, least radius, times the side], none below 0");
            }
        }
        for (i, w) in t["widgets"].as_array().into_iter().flatten().enumerate() {
            widget(&mut r, &layout, &at.clone().key("widgets").index(i), w, Scope::Ship, Place::Hud);
        }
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
    if let Some(TintSpec::By { by, stops }) = &s.tint {
        if let Err(e) = Value::parse(by, scope) {
            r.error(&at.clone().key("tint").key("by"), e);
        }
        if stops.len() < 2 {
            r.error(&at.clone().key("tint").key("stops"), "a tint by a value goes between two colours or more");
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

/// Where a widget is drawn, for the widgets and keys only one screen has.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Place {
    Hud,
    /// `screens.map`: `chart` and `reveal`.
    Map,
    /// `screens.chat`: the `chat` widget.
    Chat,
}

/// How many widgets of `kind` a widget's tree has.
fn count_type(v: &Json, kind: &str) -> usize {
    usize::from(v["type"].as_str() == Some(kind)) + v["children"].as_array().into_iter().flatten().map(|c| count_type(c, kind)).sum::<usize>()
}

fn widget(r: &mut Report, layout: &Layout, at: &JsonPath, v: &Json, scope: Scope, place: Place) {
    // A widget an edit put in is reported where the edit has it, and a key an edit set where the edit sets it.
    let at = &v.get(FROM_EDIT).and_then(Json::as_str).map_or_else(|| at.clone(), from_pointer);
    r.keys(at, v, WIDGET_KEYS.iter().chain(STYLE_KEYS).chain(&[FROM_EDIT, SET_BY_EDIT]).copied().collect::<Vec<_>>().as_slice());
    r.keys(&at.clone().key("scroll"), &v["scroll"], &["count", "speed"]);
    let w: Widget = match serde_json::from_value(v.clone()) {
        Ok(w) => w,
        Err(e) => return r.error(at, format!("cannot be read: {e}")),
    };
    let key = |k: &str| v[SET_BY_EDIT].get(k).and_then(Json::as_str).map_or_else(|| at.clone(), from_pointer).key(k);
    if !WIDGET_TYPES.contains(&w.kind.as_str()) {
        let hint = did_you_mean(nearest(&w.kind, WIDGET_TYPES.iter().copied()));
        r.error(&key("type"), format!("no widget type '{}'{hint}", w.kind));
    }
    if w.kind == "chart" && place != Place::Map {
        r.error(&key("type"), "a chart is drawn only on the map screen (screens.map)");
    }
    if w.kind == "radar" && place != Place::Hud {
        r.error(&key("type"), "a radar is drawn only on the battle screen (screens.battle)");
    }
    if w.kind == "radar" && w.size.is_none() {
        r.error(&key("size"), "a radar needs a `size`: the box its range is measured in");
    }
    if let Some(range) = w.range {
        if w.kind != "radar" {
            r.error(&key("range"), "only a radar has a range");
        } else if !(range > 0.0 && range.is_finite()) {
            r.error(&key("range"), format!("range {range}: a share of the box's width, more than 0"));
        }
    }
    if w.floor.is_some() {
        if w.size.is_none() {
            r.error(&key("floor"), "a floor keeps the widget's bottom edge up: give the widget a `size`");
        }
        if !matches!(w.anchor.as_deref(), Some("left" | "centre" | "center" | "right")) {
            r.error(&key("floor"), "a floor is for a vertically centred widget (anchor left, centre or right)");
        }
    }
    if w.grid.is_some() && w.kind != "repeat" {
        r.warn(&key("grid"), "only a repeat reads grid");
    }
    if w.kind == "chat" && place != Place::Chat {
        r.error(&key("type"), "the chat lines are drawn only in the chat panel (screens.chat)");
    }
    if let Some([from, to]) = w.reveal {
        if place != Place::Map {
            r.error(&key("reveal"), "reveal is the star map's open animation (screens.map only)");
        } else if !(0.0 <= from && from <= to && to <= 1.0) {
            r.error(&key("reveal"), format!("reveal [{from}, {to}]: two shares of the open animation, 0 <= from <= to <= 1"));
        }
    }
    if let Some(f) = &w.fit {
        if !FITS.contains(&f.as_str()) {
            r.error(&key("fit"), format!("fit '{f}' (stretch, contain, cover or none)"));
        } else if w.kind != "image" && !(w.kind == "button" && f == "stretch" && w.sprite.is_some()) {
            r.warn(&key("fit"), "only an image reads fit (a button with a sprite reads stretch)");
        }
    }
    if w.thumb.is_some() {
        if w.kind == "chat" {
            widget(r, layout, &key("thumb"), &v["thumb"], scope, place);
        } else {
            r.warn(&key("thumb"), "only a chat widget reads thumb");
        }
    }
    sprite_keys(r, &key, &w, scope);
    if let Some(a) = &w.anchor
        && !ANCHORS.contains(&a.as_str())
    {
        r.error(&key("anchor"), format!("no anchor '{a}'{}", did_you_mean(nearest(a, ANCHORS.iter().copied()))));
    }
    style_colours(r, at, &w.own, scope);
    for (k, s) in [("style", &w.style), ("hover", &w.hover), ("pressed", &w.pressed), ("on", &w.on)] {
        style_ref(r, layout, &key(k), s, scope);
    }
    for (i, when) in w.when.iter().enumerate() {
        let at = key("when").index(i);
        r.keys(&at, &v["when"][i], STYLE_KEYS.iter().chain(&["if"]).copied().collect::<Vec<_>>().as_slice());
        if let Err(e) = Cond::parse(&when.cond, scope) {
            r.error(&at.clone().key("if"), if when.cond.is_empty() { "each `when` needs an `if` condition".into() } else { e });
        }
        style_colours(r, &at, &when.style, scope);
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
    if let Some(o) = v["opacity"].as_str()
        && let Err(e) = Value::parse(o, scope)
    {
        r.error(&key("opacity"), e);
    }
    if w.wrap.is_some() && w.kind != "text" {
        r.warn(&key("wrap"), "only a text reads wrap");
    }
    if let Some(st) = &w.strike {
        if w.kind != "text" {
            r.warn(&key("strike"), "only a text reads strike");
        }
        if let Err(e) = Tint::parse(&st.colour, scope) {
            r.error(&key("strike"), e);
        }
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
        && !matches!(s.as_str(), "bar" | "arc" | "crop")
    {
        r.error(&key("shape"), format!("shape '{s}' (bar, arc or crop)"));
    }
    if w.kind == "gauge" && w.shape.as_deref() == Some("crop") {
        if w.sprite.is_none() {
            r.error(&key("shape"), "a crop gauge shows part of a `sprite`: give it one");
        }
        if w.own.fill.is_some() || w.track.is_some() {
            r.error(&key(if w.track.is_some() { "track" } else { "fill" }), "a crop gauge draws its sprite, not paints (a trough is an image of its own)");
        }
        if let Some(f) = &w.from
            && !f.as_str().is_some_and(|f| matches!(f, "bottom" | "top" | "left" | "right"))
        {
            r.error(&key("from"), format!("from {f} (bottom, top, left or right)"));
        }
    }
    if let Some(a) = &w.align
        && !matches!(a.as_str(), "left" | "start" | "centre" | "center" | "right" | "end")
    {
        r.error(&key("align"), format!("align '{a}' (left, centre, right; start, centre, end in a row or column)"));
    }
    let (kinds, what) = if w.kind == "radar" { (RADAR_KINDS, "radar") } else { (CHART_KINDS, "map") };
    for k in w.icons.keys() {
        if !kinds.contains(&k.as_str()) {
            r.error(&key("icons").key(k.clone()), format!("no {what} icon kind '{k}' ({})", kinds.join(", ")));
        }
    }
    for (k, icon) in &w.icons {
        let at = key("icons").key(k.clone());
        r.keys(&at, &v["icons"][k], &["image", "sprite", "size", "turn", "frames", "fps", "clock"]);
        chart_icon(r, &at, icon, w.kind == "radar");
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
        match (w.place.as_deref(), w.over.as_deref()) {
            (None | Some("stack"), _) | (Some("sides"), Some("guns")) => {}
            (Some("pairs"), Some("fleet")) if w.size.is_some() => {}
            (Some("pairs"), Some("fleet")) => r.error(&key("size"), "place \"pairs\" spreads cells of the repeat's `size`: give it one"),
            (Some("sides"), _) => r.error(&key("place"), "place \"sides\" is only for a repeat over guns"),
            (Some("pairs"), _) => r.error(&key("place"), "place \"pairs\" is only for a repeat over fleet"),
            (Some(p), _) => r.error(&key("place"), format!("place '{p}' (sides, pairs or stack)")),
        }
        if matches!(w.place.as_deref(), Some("pairs" | "stack")) && w.grid.is_none() {
            r.error(&key("grid"), "place \"pairs\" and \"stack\" need a `grid`");
        }
    }
    for (i, c) in v["children"].as_array().into_iter().flatten().enumerate() {
        widget(r, layout, &key("children").index(i), c, child_scope, place);
    }
}

/// A chart's or a radar's picture of one kind of object.
fn chart_icon(r: &mut Report, at: &JsonPath, icon: &ChartIcon, radar: bool) {
    let animated = icon.frames.is_some() || icon.fps.is_some() || icon.clock.is_some();
    match (&icon.sprite, radar) {
        (Some(s), true) => r.art.push((at.clone().key("sprite"), ArtName::Sprite(s.clone()))),
        (None, true) => r.error(at, "a radar icon is a retail `sprite`"),
        (Some(s), false) => {
            if !icon.image.is_empty() {
                r.error(&at.clone().key("image"), "a map icon is an `image` or a `sprite`, not both");
            }
            match (s.contains("{frame}"), icon.frames) {
                (true, None) => r.error(&at.clone().key("sprite"), "`{frame}` is filled by `frames`: give the icon `frames`"),
                (false, Some(_)) => r.error(&at.clone().key("frames"), "the sprite's name has no `{frame}` for the frames to fill"),
                (_, Some(0)) => r.error(&at.clone().key("frames"), "frames 0: a count of 1 or more"),
                (true, Some(_)) if !icon.fps.is_some_and(|f| f > 0.0 && f.is_finite()) => {
                    r.error(&at.clone().key("fps"), "an animated icon needs `fps` (frames a second, more than 0)")
                }
                (false, None) if icon.fps.is_some() || icon.clock.is_some() => r.error(&at.clone().key("fps"), "fps and clock run `frames`: give the icon `frames`"),
                _ => {}
            }
            if let Some(c) = icon.clock.as_deref().filter(|c| !matches!(*c, "game" | "real")) {
                r.error(&at.clone().key("clock"), format!("clock '{c}' (game or real)"));
            }
            if !(s.contains("{frame}") && icon.frames.is_none()) {
                r.art.extend(icon.frame_names().into_iter().map(|n| (at.clone().key("sprite"), ArtName::Sprite(n))));
            }
        }
        (None, false) => r.file(at.clone().key("image"), &icon.image),
    }
    if animated && (radar || icon.sprite.is_none()) {
        r.error(&at.clone().key(if icon.frames.is_some() { "frames" } else { "fps" }), "only a map icon's `sprite` animates");
    }
}

/// `units`, `at`, `size` and the sprite keys (docs/hud-layout.md "Retail art").
fn sprite_keys(r: &mut Report, key: &dyn Fn(&str) -> JsonPath, w: &Widget, scope: Scope) {
    if let Some(u) = &w.units
        && units_h(Some(u)).is_none()
    {
        r.error(&key("units"), format!("units '{u}' (ref, canvas or layout)"));
    }
    let floor = w.floor.as_ref().map(Len::as_pair);
    let strike = w.strike.as_ref().map(|s| s.width.as_pair());
    let padding: Vec<Pair> = match &w.padding {
        Padding::Sides(ls) => ls.iter().map(Len::as_pair).collect(),
        Padding::All(_) => vec![],
    };
    let pads = padding.iter().map(|p| ("padding", Some(p)));
    for (k, p) in [("at", Some(&w.at)), ("size", w.size.as_ref()), ("grid", w.grid.as_ref()), ("floor", floor.as_ref()), ("strike", strike.as_ref()), ("min", w.min.as_ref())]
        .into_iter()
        .chain(pads)
    {
        match p.map(Pair::names) {
            // A name with bindings is looked up when the widget is built (a name the art set lacks reads 0).
            Some(Ok(names)) => r.art.extend(
                names
                    .into_iter()
                    .filter(|n| !matches!(n, Retail::Offset(n) | Retail::Size(n) | Retail::BarPart(n) | Retail::BarSize(n) if (n.contains('{') && !per_faction(n)) || n.is_empty()))
                    .filter_map(|n| ArtName::of(n).map(|a| (key(k), a))),
            ),
            Some(Err(e)) => r.error(&key(k), e),
            None => {}
        }
        for e in p.map(Pair::templates).unwrap_or_default() {
            for e in Template::parse(e, scope).1 {
                r.error(&key(k), e);
            }
        }
    }
    if let Some(sk) = &w.skin
        && !(sk == "player" || sk == "menu" || SKINS.contains(&sk.as_str()))
    {
        r.error(&key("skin"), format!("skin '{sk}' (player, menu, {})", SKINS.join(", ")));
    }
    // A panel's, row's or column's sprite is its backdrop, over its whole box under its children.
    let draws = matches!(w.kind.as_str(), "image" | "button" | "panel" | "row" | "column") || (w.kind == "gauge" && w.shape.as_deref() == Some("crop"));
    // An animation's sprite is each of its frames' names.
    let frames = match w.frame_names() {
        Ok(f) => f,
        Err(e) => {
            r.error(&key(if w.frames.is_some() { "frames" } else { "sprite" }), e);
            vec![]
        }
    };
    if w.frames.is_some() {
        match (w.fps, &w.by) {
            (Some(_), Some(_)) => r.error(&key("by"), "an animation runs by `fps` or `by`, not both"),
            (None, None) => r.error(&key("frames"), "an animation needs `fps` (frames a second) or `by` (a value 0..1 that picks the frame)"),
            (Some(f), None) if !(f > 0.0 && f.is_finite()) => r.error(&key("fps"), format!("fps {f}: more than 0")),
            (None, Some(b)) => {
                if let Err(e) = Value::parse(b, scope) {
                    r.error(&key("by"), e);
                }
            }
            _ => {}
        }
        if w.kind != "image" {
            r.error(&key("frames"), "only an image animates its sprite");
        }
        match w.clock.as_deref() {
            Some("game" | "real") if w.fps.is_none() => r.error(&key("clock"), "clock is the clock `fps` runs on: give the widget `fps`"),
            Some(c) if !matches!(c, "game" | "real") => r.error(&key("clock"), format!("clock '{c}' (game or real)")),
            _ => {}
        }
    } else {
        if w.clock.is_some() {
            r.error(&key("clock"), "clock is the clock `fps` runs on: give the widget `frames` and `fps`");
        }
        for (k, set) in [("fps", w.fps.is_some()), ("by", w.by.is_some())] {
            if set {
                r.error(&key(k), format!("{k} picks a frame of `frames`: give the widget `frames`"));
            }
        }
    }
    // (A name with `{frame}` but no valid `frames` was reported above.)
    let plain = w.sprite.iter().filter(|s| w.frames.is_none() && !s.contains("{frame}")).cloned();
    let sprites: Vec<(&str, String)> = plain.chain(frames).map(|s| ("sprite", s)).chain(w.on_sprite.clone().map(|s| ("on_sprite", s))).collect();
    for (k, s) in &sprites {
        let k = *k;
        if !draws || (k == "on_sprite" && !matches!(w.kind.as_str(), "image" | "button")) {
            r.error(&key(k), if k == "sprite" { "only an image, a button, a crop gauge or a box's backdrop draws a sprite" } else { "only an image or a button has an on_sprite" });
        }
        let (src, errors) = Source::parse(s, scope);
        for e in errors {
            r.error(&key(k), e);
        }
        match src {
            Source::Path(t) if !t.is_live() || t.per_faction() => r.art.push((key(k), ArtName::Sprite(s.clone()))),
            // The command ship's pictures are known when the battle screen is built.
            Source::Bound(Picture::ShipIcon | Picture::ShipOutline) => {}
            _ if k == "sprite" && w.size.is_none() => r.error(&key(k), "a sprite with bindings needs a `size` (its own is not known when the widget is built)"),
            _ => {}
        }
    }
    if let Some(f) = &w.flip {
        if !matches!(f.as_str(), "x" | "y" | "xy") {
            r.error(&key("flip"), format!("flip '{f}' (x, y or xy)"));
        } else if w.kind != "image" || w.sprite.is_none() {
            r.error(&key("flip"), "only an image's `sprite` is flipped");
        }
    }
    if let Some(s) = &w.scroll {
        if w.kind != "image" {
            r.error(&key("scroll"), "only an image scrolls");
        }
        if !(1..=100).contains(&s.count) {
            r.error(&key("scroll").key("count"), format!("count {}: 1 to 100 copies", s.count));
        }
        let [lo, hi] = s.speed;
        if !(lo.is_finite() && hi.is_finite() && 0.0 <= lo && lo <= hi) {
            r.error(&key("scroll").key("speed"), format!("speed [{lo}, {hi}]: the least and the most, 0 <= least <= most"));
        }
    }
    if w.sprite.is_some() && w.src.is_some() {
        r.error(&key("src"), "an image draws either src or sprite, not both");
    }
    if w.on_sprite.is_some() {
        if w.sprite.is_none() {
            r.error(&key("on_sprite"), "on_sprite needs a sprite to show the rest of the time");
        }
        if w.active.is_none() {
            r.error(&key("on_sprite"), "on_sprite shows while `active` holds: give the widget `active`");
        }
    }
    if w.crop == Some(true) && (w.sprite.is_none() || !matches!(w.kind.as_str(), "image" | "button") || w.frames.is_some()) {
        r.error(&key("crop"), "crop cuts a still sprite to its widget's box: only an image or a button with a `sprite` and no frames");
    }
    if let Some(g) = &w.slice {
        if !matches!(w.kind.as_str(), "image" | "panel" | "row" | "column") || w.sprite.is_some() || w.src.is_some() {
            r.error(&key("slice"), "a slice is an `image`'s picture or a panel's, row's or column's backdrop: not with `sprite` or `src`");
        }
        if w.kind == "image" && w.size.is_none() {
            r.error(&key("slice"), "a slice image is stretched over the widget's `size`: give it one");
        }
        if g.is_empty() || !g.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_') {
            r.error(&key("slice"), format!("'{g}' is not a group of data/hud/slices.json (a lower-case name: tooltip, ribbon)"));
        } else {
            r.art.push((key("slice"), ArtName::Slice(g.clone())));
        }
    }
    if w.min.is_some() && (w.size.is_some() || !matches!(w.kind.as_str(), "panel" | "row" | "column")) {
        r.error(&key("min"), "min is the least size of a panel, row or column that fits its contents (no `size`)");
    }
    if matches!(w.padding, Padding::Sides(_)) && !matches!(w.kind.as_str(), "row" | "column") {
        r.error(&key("padding"), "only a row or column reads padding");
    }
    if w.crop == Some(true) && w.size.is_none() {
        r.error(&key("crop"), "crop cuts the sprite to the widget's `size`: give it one");
    }
    match w.snap.as_deref() {
        None | Some("box") => {}
        Some("edges") if w.size.is_some() && w.anchor.as_deref().is_none_or(|a| a == "top-left") => {}
        Some("edges") => r.error(&key("snap"), "snap \"edges\" needs a `size` and the top-left anchor"),
        Some(o) => r.error(&key("snap"), format!("snap '{o}' (box or edges)")),
    }
    for (k, set) in [("states", w.states.is_some()), ("idle", w.idle.is_some())] {
        if set && w.sprite.is_none() {
            r.warn(&key(k), format!("only a sprite reads {k}"));
        } else if set && w.kind != "button" {
            r.warn(&key(k), format!("only a button reads {k} (an image has no hover or pressed state)"));
        }
    }
}

// ---- the retail file under a layout ---------------------------------------------------------------------------------------

/// The parts of a layout, as JSON pointers: each one a layout has replaces the retail one, and the ones it leaves out are drawn from
/// the retail file (docs/hud-layout.md).
pub const PARTS: &[&str] = &[
    "/screens/battle",
    "/screens/map",
    "/screens/chat",
    "/screens/plate",
    "/screens/messages",
    "/world/ring",
    "/world/labels",
    "/world/course",
    "/world/target",
    "/world/boarding",
    "/pointer/cursors",
    "/pointer/menu",
];

/// Puts in `doc` every part of `retail` that `doc` does not have (a part it has, even empty, stays its own), with the retail styles
/// and fonts those parts may name (a name `doc` has keeps `doc`'s).
pub fn fill_parts(doc: &mut Json, retail: &Json) {
    if !doc.is_object() {
        return;
    }
    let mut filled = false;
    // A cursor the layout leaves out keeps the retail file's picture (a layout may give only its `default` pointer).
    if let (Some(from), Some(to)) = (retail.pointer("/pointer/cursors").and_then(Json::as_object), doc.pointer_mut("/pointer/cursors").and_then(Json::as_object_mut)) {
        for (k, v) in from {
            to.entry(k.clone()).or_insert_with(|| v.clone());
        }
    }
    for part in PARTS {
        let (Some(from), None) = (retail.pointer(part), doc.pointer(part)) else { continue };
        let (parent, key) = part.rsplit_once('/').unwrap_or_default();
        let mut slot = &mut *doc;
        for k in parent.split('/').filter(|k| !k.is_empty()) {
            if !slot[k].is_object() {
                slot[k] = Json::Object(Default::default());
            }
            slot = &mut slot[k];
        }
        slot[key] = from.clone();
        filled = true;
    }
    for table in ["styles", "fonts"] {
        let Some(entries) = retail.get(table).and_then(Json::as_object).filter(|_| filled) else { continue };
        if !doc[table].is_object() {
            doc[table] = Json::Object(Default::default());
        }
        for (k, v) in entries {
            doc[table].as_object_mut().into_iter().for_each(|o| {
                o.entry(k.clone()).or_insert_with(|| v.clone());
            });
        }
    }
}

// ---- extends and edits ----------------------------------------------------------------------------------------------------

/// The lists of widgets in a layout, and the single widgets, as JSON pointers.
const WIDGET_LISTS: &[&str] =
    &["/screens/battle", "/screens/map", "/screens/messages", "/world/labels", "/world/target/widgets", "/world/boarding/widgets", "/pointer/menu/backdrop", "/pointer/menu/slots"];
const WIDGET_ONES: &[&str] = &["/screens/chat", "/screens/plate"];
/// The keys of one edit.
pub const EDIT_KEYS: &[&str] = &["id", "set", "remove", "replace", "add", "insert", "before", "after"];
const EDIT_OPS: &[&str] = &["set", "remove", "replace", "add", "insert"];
/// Put on a widget by an edit when checking: where in the file the edit has it (a JSON pointer), so [`check`] reports it there.
const FROM_EDIT: &str = "$edit";
/// Put on a widget by a `set` edit when checking: per key, the pointer of the edit's `set`.
const SET_BY_EDIT: &str = "$set";

/// Where a widget stands: in a list (the list's pointer, its index) or alone under a key (its pointer).
#[derive(Clone, Debug, PartialEq)]
enum Spot {
    InList(String, usize),
    Alone(String),
}
impl Spot {
    fn pointer(&self) -> String {
        match self {
            Spot::InList(list, i) => format!("{list}/{i}"),
            Spot::Alone(p) => p.clone(),
        }
    }
}

/// Every widget with an `id`, in file order.
fn ids(doc: &Json) -> Vec<(String, Spot)> {
    fn walk(doc: &Json, spot: Spot, out: &mut Vec<(String, Spot)>) {
        let p = spot.pointer();
        let Some(w) = doc.pointer(&p).filter(|w| w.is_object()) else { return };
        if let Some(id) = w.get("id").and_then(Json::as_str) {
            out.push((id.to_string(), spot.clone()));
        }
        for i in 0..w.get("children").and_then(Json::as_array).map_or(0, Vec::len) {
            walk(doc, Spot::InList(format!("{p}/children"), i), out);
        }
        if w.get("thumb").is_some_and(Json::is_object) {
            walk(doc, Spot::Alone(format!("{p}/thumb")), out);
        }
    }
    let mut out = vec![];
    for list in WIDGET_LISTS {
        for i in 0..doc.pointer(list).and_then(Json::as_array).map_or(0, Vec::len) {
            walk(doc, Spot::InList(list.to_string(), i), &mut out);
        }
    }
    for one in WIDGET_ONES {
        walk(doc, Spot::Alone(one.to_string()), &mut out);
    }
    out
}

/// A JSON pointer as a path (`/edits/1/insert/0` is `edits[1].insert[0]`).
fn from_pointer(p: &str) -> JsonPath {
    JsonPath(
        p.split('/')
            .skip(1)
            .map(|s| match s.parse::<usize>() {
                Ok(i) => Segment::Index(i),
                Err(_) => Segment::Key(s.replace("~1", "/").replace("~0", "~")),
            })
            .collect(),
    )
}

/// The place [`check`] gives a widget at `spot` (where an edit has it, when one put it in).
fn place_of(doc: &Json, spot: &Spot) -> JsonPath {
    let p = spot.pointer();
    doc.pointer(&p).and_then(|w| w.get(FROM_EDIT)).and_then(Json::as_str).map_or_else(|| from_pointer(&p), from_pointer)
}

/// An `id` on two widgets is an error at the later one: an edit could not tell them apart.
fn duplicate_ids(r: &mut Report, doc: &Json) {
    let all = ids(doc);
    for (n, (id, spot)) in all.iter().enumerate() {
        if let Some((_, first)) = all[..n].iter().find(|(other, _)| other == id) {
            let message = format!("id '{id}' is also the id of {}: an id names one widget, so an edit can find it", place_of(doc, first).dotted());
            r.error(&place_of(doc, spot).key("id"), message);
        }
    }
}

/// Takes a layout's `edits` out of it and applies them in order. An edit that cannot apply is left out and reported at
/// `edits[i]`. `mark`: what an edit puts in carries where the edit has it, so [`check`] reports its problems in the edit.
pub fn apply_edits(doc: &mut Json, mark: bool, r: &mut Report) {
    let Some(edits) = doc.as_object_mut().and_then(|o| o.remove("edits")) else { return };
    let at = JsonPath::default().key("edits");
    let Some(edits) = edits.as_array() else { return r.error(&at, "edits is a list of edits") };
    for (i, e) in edits.iter().enumerate() {
        apply_edit(doc, e, &at.clone().index(i), mark, r);
    }
}

fn apply_edit(doc: &mut Json, e: &Json, at: &JsonPath, mark: bool, r: &mut Report) {
    if !e.is_object() {
        return r.error(at, "an edit is an object: {\"id\": ..., \"set\": {...}} (or remove, replace, add, insert)");
    }
    r.keys(at, e, EDIT_KEYS);
    let key = |k: &str| at.clone().key(k);
    let ops: Vec<&str> = EDIT_OPS.iter().copied().filter(|k| e.get(*k).is_some()).collect();
    let [op] = ops.as_slice() else { return r.error(at, "an edit does one of set, remove, replace, add or insert") };
    let target = if *op == "insert" {
        match (e.get("before"), e.get("after"), e.get("id")) {
            (Some(_), Some(_), _) | (None, None, _) => return r.error(at, "insert goes `before` or `after` a widget id (one of them)"),
            (_, _, Some(_)) => return r.error(&key("id"), "insert names its place with `before` or `after`, not `id`"),
            (Some(_), None, None) => "before",
            (None, Some(_), None) => "after",
        }
    } else {
        if let Some(k) = ["before", "after"].into_iter().find(|k| e.get(*k).is_some()) {
            return r.error(&key(k), format!("only insert reads {k}"));
        }
        "id"
    };
    let Some(id) = e.get(target).and_then(Json::as_str) else { return r.error(&key(target), format!("an edit names the widget it changes by its id (`{target}`, a text)")) };
    let all = ids(doc);
    let spot = match all.iter().filter(|(i, _)| i == id).map(|(_, s)| s.clone()).collect::<Vec<_>>().as_slice() {
        [] => return r.error(&key(target), format!("no widget with id '{id}' in the base layout{}", did_you_mean(nearest(id, all.iter().map(|(i, _)| i.as_str()))))),
        [s] => s.clone(),
        _ => return r.error(&key(target), format!("id '{id}' is on more than one widget of the base layout")),
    };
    let ptr = spot.pointer();
    let put = |w: &Json, from: JsonPath| -> Json {
        let mut w = w.clone();
        if mark && let Some(o) = w.as_object_mut() {
            o.insert(FROM_EDIT.into(), Json::String(from.pointer()));
        }
        w
    };
    let widgets = |k: &str| -> Option<Vec<Json>> {
        let list = e[k].as_array().filter(|l| l.iter().all(Json::is_object))?;
        Some(list.iter().enumerate().map(|(j, w)| put(w, key(k).index(j))).collect())
    };
    match *op {
        "remove" if e["remove"] != Json::Bool(true) => r.error(&key("remove"), "remove is true"),
        "remove" => match spot {
            Spot::InList(list, i) => {
                doc.pointer_mut(&list).and_then(Json::as_array_mut).map(|l| l.remove(i));
            }
            Spot::Alone(p) => {
                let (parent, k) = p.rsplit_once('/').unwrap_or(("", &p));
                doc.pointer_mut(parent).and_then(Json::as_object_mut).map(|o| o.remove(k));
            }
        },
        "replace" if !e["replace"].is_object() => r.error(&key("replace"), "replace is a widget"),
        "replace" => {
            if let Some(slot) = doc.pointer_mut(&ptr) {
                *slot = put(&e["replace"], key("replace"));
            }
        }
        "set" => {
            let (Some(set), Some(w)) = (e["set"].as_object(), doc.pointer_mut(&ptr).and_then(Json::as_object_mut)) else {
                return r.error(&key("set"), "set is an object of the keys to change (null removes a key)");
            };
            for (k, v) in set {
                // `$edit` and `$set` are the check's own marks (where a widget or key came from).
                if k.starts_with('$') {
                    r.error(&key("set").key(k), format!("'{k}' is not a widget key"));
                    continue;
                }
                if v.is_null() {
                    w.remove(k);
                } else {
                    w.insert(k.clone(), v.clone());
                }
                if mark {
                    let marks = w.entry(SET_BY_EDIT).or_insert_with(|| Json::Object(Default::default()));
                    if !marks.is_object() {
                        *marks = Json::Object(Default::default());
                    }
                    marks[k] = Json::String(key("set").pointer());
                }
            }
        }
        "add" => {
            let Some(new) = widgets("add") else { return r.error(&key("add"), "add is a list of widgets") };
            let Some(w) = doc.pointer_mut(&ptr).and_then(Json::as_object_mut) else { return };
            match w.entry("children").or_insert_with(|| Json::Array(vec![])).as_array_mut() {
                Some(children) => children.extend(new),
                None => r.error(&key("add"), format!("widget '{id}' has children that are not a list")),
            }
        }
        _ => {
            let Some(new) = widgets("insert") else { return r.error(&key("insert"), "insert is a list of widgets") };
            let Spot::InList(list, i) = spot else { return r.error(&key(target), format!("widget '{id}' stands alone (a screen of its own): nothing goes before or after it")) };
            let at = if target == "before" { i } else { i + 1 };
            if let Some(l) = doc.pointer_mut(&list).and_then(Json::as_array_mut) {
                l.splice(at..at, new);
            }
        }
    }
}

/// What a layout file with `extends` makes of its base layout `parent`: the file merged over it as every mod file with
/// `extends` is (`modding::extend`: objects key by key, lists and values replaced, then `set`), then its `edits`. `mark` as
/// [`apply_edits`]. An `Err` is a `set` the merge cannot do.
pub fn extend(parent: Json, doc: &Json, mark: bool) -> Result<(Json, Report), String> {
    let mut diff = doc.clone();
    let edits = diff.as_object_mut().and_then(|o| o.remove("edits"));
    let (mut merged, _) = crate::modding::extend(parent, &diff, PATH, None)?;
    let mut r = Report::default();
    if let (Some(edits), Some(o)) = (edits, merged.as_object_mut()) {
        o.insert("edits".into(), edits);
        apply_edits(&mut merged, mark, &mut r);
    }
    Ok((merged, r))
}

/// The layout `name` (`data/hud/<name>.json`) as the overlay makes it from the layers `from..`, top first (`read(i, name)` is
/// layer i's own file, if it has one): a file with `extends` laid over its parent, which is the same layer's (or a lower one's)
/// `<parent>.json`, or for a file naming itself, its file in the layers below. `chain` holds the files being resolved; a file that
/// comes round again is an error, as is a parent no layer has.
pub fn resolve(read: &dyn Fn(usize, &str) -> Option<Json>, layers: usize, name: &str, from: usize, chain: &mut Vec<(String, usize)>) -> Result<Json, String> {
    let Some((layer, doc)) = (from..layers).find_map(|i| read(i, name).map(|d| (i, d))) else {
        return Err(format!("no layout '{name}' below this one (data/hud/{name}.json)"));
    };
    let Some(parent) = doc.get("extends") else { return Ok(doc) };
    let Some(parent) = parent.as_str() else { return Err(format!("data/hud/{name}.json: extends is not a layout name")) };
    let below = if parent == name { layer + 1 } else { layer };
    if chain.contains(&(parent.to_string(), below)) {
        let mut names: Vec<&str> = chain.iter().map(|c| c.0.as_str()).collect();
        names.push(parent);
        return Err(format!("extends goes round in a circle: {}", names.join(" -> ")));
    }
    chain.push((parent.to_string(), below));
    let base = resolve(read, layers, parent, below, chain)?;
    chain.pop();
    extend(base, &doc, false).map(|(merged, _)| merged).map_err(|e| format!("data/hud/{name}.json: {e}"))
}

/// A layout file as a mod ships it. Without `extends` it is [`check`]ed as it is. With it, `base(name)` gives the layout it is laid
/// over (or why there is none: missing, a circle), and the merged layout is checked as one: what an edit puts in or sets is reported
/// where the edit has it, the rest where it stands in the merged layout.
pub fn check_file(doc: &Json, base: &dyn Fn(&str) -> Result<Json, String>) -> Report {
    let Some(ext) = doc.get("extends") else { return check(doc) };
    let mut r = Report::default();
    let at = JsonPath::default().key("extends");
    let Some(name) = ext.as_str() else {
        r.error(&at, "extends names the layout this file changes (\"layout\": the one below it)");
        return r;
    };
    let parent = match base(name) {
        Ok(p) => p,
        Err(e) => {
            r.error(&at, e);
            return r;
        }
    };
    match extend(parent, doc, true) {
        Ok((merged, edits)) => {
            r = edits;
            let found = check(&merged);
            r.problems.extend(found.problems);
            r.files.extend(found.files);
            r.art.extend(found.art);
        }
        Err(e) => r.error(&JsonPath::default().key("set"), e),
    }
    r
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
    fn the_target_cursors_and_menu_are_checked_in_their_own_scopes() {
        let found = messages(serde_json::json!({
            "world": {"target": {"min": 40, "widgets": [{"type": "text", "text": "{item.name}", "show": "item.enemy", "colour": "{item.colour}"}],
                                 "size": 3}},
            "pointer": {
                "cursors": {"atack": {"image": "a.png", "size": [32, 32]}, "default": {"image": "p.png", "size": [24, 24], "hot": [2, 2]}},
                "menu": {"slot": 50, "backdrop": [{"type": "panel", "show": "menu.enemy | item.hover"}],
                         "slots": [{"type": "image", "src": "hud/menu_{item.key}.png", "show": "item.enabled", "hover": {"tint": "#ffffff"}},
                                   {"type": "text", "text": "{item.name}"}]}}
        }));
        assert_eq!(
            found,
            [
                "pointer.cursors.atack: no cursor 'atack' (did you mean 'attack'?)",
                "pointer.menu.backdrop[0].show: condition 'item.hover' cannot be used outside a repeat",
                "pointer.menu.slots[1].text: text 'item.name' cannot be used in a menu slot",
                "world.target.size: unknown key 'size'; nothing reads it",
            ]
        );
        assert_eq!(cursor_key("Cursor_PrimaryShip_AttackShip"), Some("attack"));
        assert_eq!(cursor_sprite("dock"), Some("Cursor_Dock_With_WorldObject_Under_Cursor"));
    }

    #[test]
    fn retail_cursors_and_the_offsets_menu_are_checked() {
        let doc = serde_json::json!({"pointer": {
            "cursors": {
                "dock": {"sprite": "Cursor_Dock", "units": "ref", "hot": "-@Offset_Cursor_Dock"},
                "cant": {"image": "c.png", "sprite": "Cursor_Cant"},
                "attack": {},
                "focus": {"image": "f.png"},
                "select_command": {"sprite": "S", "units": "px", "hot": "@A + @B.x"}},
            "menu": {"place": "offsets", "slots": [{"type": "image", "units": "ref", "sprite": "{item.sprite}", "size": "@{item.sprite}.size"}]}}});
        let mut found = messages(doc.clone());
        found.sort();
        assert_eq!(
            found,
            [
                "pointer.cursors.attack.size: an image cursor needs a `size`",
                "pointer.cursors.attack: a cursor is an overlay `image` or a retail `sprite`: give one of them",
                "pointer.cursors.cant: a cursor is an overlay `image` or a retail `sprite`: give one of them",
                "pointer.cursors.focus.size: an image cursor needs a `size`",
                "pointer.cursors.select_command.hot: '@A + @B.x': '@B.x' is not a hud.hdt name",
                "pointer.cursors.select_command.units: units 'px' (ref or layout)",
            ]
        );
        // --check-mod looks the sprite and its offset up; the slot's name is known only when the menu opens.
        let mut art: Vec<String> = check(&doc).art.into_iter().map(|(k, n)| format!("{}: {n:?}", k.dotted())).collect();
        art.sort();
        assert_eq!(
            art,
            [
                "pointer.cursors.dock.hot: Offset(\"Offset_Cursor_Dock\")",
                "pointer.cursors.dock.sprite: Sprite(\"Cursor_Dock\")",
                "pointer.cursors.select_command.sprite: Sprite(\"S\")",
            ]
        );
        let bad = serde_json::json!({"pointer": {"menu": {"place": "circle"}}});
        assert_eq!(messages(bad), ["pointer.menu.place: place 'circle' (ring or offsets)"]);
        let m: Menu = serde_json::from_value(serde_json::json!({"place": "offsets"})).unwrap();
        assert!(m.at_offsets() && !Menu::default().at_offsets());
    }

    #[test]
    fn menu_slots_stand_evenly_round_the_point_from_start() {
        let m = Menu { slot: 20.0, ring: 50.0, start: 0.0, ..Menu::default() };
        assert!(m.slot_at(0, 4).abs_diff_eq(Vec2::new(-10.0, -60.0), 1e-4), "the first slot is straight up");
        assert!(m.slot_at(1, 4).abs_diff_eq(Vec2::new(40.0, -10.0), 1e-4), "then clockwise");
        let turned = Menu { start: 90.0, ..m };
        assert!(turned.slot_at(0, 3).abs_diff_eq(Vec2::new(40.0, -10.0), 1e-4));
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
    fn stage_two_keys_are_checked_where_they_belong() {
        let found = messages(serde_json::json!({
            "screens": {
                "battle": [{"type": "image", "src": "a.png", "fit": "contain", "reveal": [0, 1]},
                           {"type": "chat"},
                           {"type": "panel", "fit": "cover", "thumb": {"type": "panel"}},
                           {"type": "image", "src": "b.png", "fit": "zoom"},
                           {"type": "text", "text": "{selected.nam}", "show": "selected.other"},
                           {"type": "button", "sprite": "X", "fit": "stretch"}, {"type": "button", "sprite": "X", "fit": "contain"}],
                "map": [{"type": "panel", "reveal": [0.8, 0.2]}, {"type": "panel", "reveal": [0, 0.5]}],
                "chat": {"type": "panel", "show": "chat_open", "children": [
                    {"type": "chat", "font_size": 14, "thumb": {"type": "panel", "size": [6, 20], "fil": "#ffffff"}}]},
                "plate": {"type": "text", "text": "{selected.name}", "reveal": [0, 1]}
            }
        }));
        let expected = [
            "screens.battle[0].reveal: reveal is the star map's open animation (screens.map only)",
            "screens.battle[1].type: the chat lines are drawn only in the chat panel (screens.chat)",
            "screens.battle[2].fit: only an image reads fit (a button with a sprite reads stretch)",
            "screens.battle[2].thumb: only a chat widget reads thumb",
            "screens.battle[3].fit: fit 'zoom' (stretch, contain, cover or none)",
            "screens.battle[4].text: no text 'selected.nam' (did you mean 'selected.name'?)",
            "screens.battle[6].fit: only an image reads fit (a button with a sprite reads stretch)",
            "screens.map[0].reveal: reveal [0.8, 0.2]: two shares of the open animation, 0 <= from <= to <= 1",
            "screens.chat.children[0].thumb.fil: unknown key 'fil'; nothing reads it",
            "screens.plate.reveal: reveal is the star map's open animation (screens.map only)",
        ];
        for e in expected {
            assert!(found.iter().any(|f| f == e), "missing {e:?} in {found:#?}");
        }
        assert_eq!(found.len(), expected.len(), "{found:#?}");
        let no_lines = messages(serde_json::json!({"screens": {"chat": {"type": "panel"}}}));
        assert_eq!(no_lines, ["screens.chat: the chat panel needs exactly one `chat` widget to show the lines"]);
        let mut own = serde_json::json!({"screens": {"chat": {"type": "panel", "id": "mine"}}});
        fill_parts(&mut own, &serde_json::json!({"screens": {"chat": {"type": "panel"}, "plate": {"type": "panel", "id": "plate"}}}));
        assert_eq!((own["screens"]["chat"]["id"].as_str(), own["screens"]["plate"]["id"].as_str()), (Some("mine"), Some("plate")), "chat and plate are parts of their own");
    }

    #[test]
    fn pairs_read_retail_offsets_and_sprite_sizes() {
        let look = |r: Retail| match r {
            Retail::Offset("COMPASS_WINDOW_BACKGROUND") => Some(Vec2::new(18.0, 12.0)),
            Retail::Offset("Move_Down") => Some(Vec2::new(0.0, 30.0)),
            Retail::Size("Detail") => Some(Vec2::new(40.0, 64.0)),
            _ => None,
        };
        let pair = |v: Json| serde_json::from_value::<Pair>(v).unwrap();
        assert_eq!(pair(serde_json::json!([3, 4])).resolve(1.0, &look), [3.0, 4.0], "plain numbers stay in the widget's units");
        assert_eq!(pair(serde_json::json!("@COMPASS_WINDOW_BACKGROUND")).resolve(1.0, &look), [18.0, 12.0]);
        assert_eq!(pair(serde_json::json!("@COMPASS_WINDOW_BACKGROUND + @Detail.size")).resolve(1.0, &look), [58.0, 76.0]);
        assert_eq!(pair(serde_json::json!([0, "@Move_Down.y - @Detail.h"])).resolve(1.0, &look), [0.0, -34.0], "the toggle's arm");
        assert_eq!(pair(serde_json::json!(["-@Detail.w + 2", 1])).resolve(1.0, &look), [-38.0, 1.0]);
        assert_eq!(pair(serde_json::json!("@COMPASS_WINDOW_BACKGROUND")).resolve(1.125, &look), [20.25, 13.5], "in layout units");
        assert_eq!(pair(serde_json::json!("@Nothing")).resolve(1.0, &look), [0.0, 0.0], "a name the set lacks reads 0");
        let arm = pair(serde_json::json!([0, "@Move_Down.y - @Detail.h"]));
        assert_eq!(arm.names().unwrap(), [Retail::Offset("Move_Down"), Retail::Size("Detail")]);
        for (bad, why) in [
            (serde_json::json!("COMPASS"), "a pair is an offset"),
            (serde_json::json!("@A.x"), "is not a hud.hdt name"),
            (serde_json::json!(["@A.z", 0]), "a length is a number"),
            (serde_json::json!(["@A.x @B.y", 0]), "is not a hud.hdt name"),
            (serde_json::json!(["@A.x +", 0]), "a term is missing"),
            (serde_json::json!(["@Slot_{item.bank.x", 0]), "unbalanced braces"),
            (serde_json::json!("@Slot_{a}}"), "unbalanced braces"),
        ] {
            let e = pair(bad.clone()).names().unwrap_err();
            assert!(e.contains(why), "{bad}: {e}");
        }
    }

    #[test]
    fn sprite_keys_are_checked_and_their_names_listed() {
        let doc = serde_json::json!({"screens": {"battle": [
            {"type": "panel", "units": "ref", "skin": "Navy", "children": [
                {"type": "image", "sprite": "Compass_Background", "at": "@COMPASS_WINDOW_BACKGROUND"},
                {"type": "button", "action": "pause", "sprite": "MAINBAR_IS_NOT_PAUSED_BUTTON", "on_sprite": "MAINBAR_IS_PAUSED_BUTTON",
                 "active": "paused", "idle": false, "clip": true},
                {"type": "image", "sprite": "{ship.icon}", "size": "@ShipBar_ShipIcon_Navy_Cutter.size"}]},
            {"type": "text", "text": "a", "units": "px", "sprite": "A", "skin": "Martian"},
            {"type": "image", "sprite": "{head.portrait}", "states": true},
            {"type": "button", "action": "pause", "on_sprite": "B", "src": "x.png", "sprite": "C"},
            {"type": "image", "sprite": "{ship.nam}", "size": [4, 4]},
            {"type": "text", "text": "{skin}", "idle": false}
        ]}});
        let found = messages(doc.clone());
        let expected = [
            "screens.battle[1].units: units 'px' (ref, canvas or layout)",
            "screens.battle[1].skin: skin 'Martian' (player, menu, Navy, Pirate, Procyon)",
            "screens.battle[1].sprite: only an image, a button, a crop gauge or a box's backdrop draws a sprite",
            "screens.battle[2].sprite: a sprite with bindings needs a `size` (its own is not known when the widget is built)",
            "screens.battle[2].states: only a button reads states (an image has no hover or pressed state)",
            "screens.battle[3].src: an image draws either src or sprite, not both",
            "screens.battle[3].on_sprite: on_sprite shows while `active` holds: give the widget `active`",
            "screens.battle[4].sprite: no text 'ship.nam' (did you mean 'ship.name'?)",
            "screens.battle[5].idle: only a sprite reads idle",
        ];
        for e in expected {
            assert!(found.iter().any(|f| f == e), "missing {e:?} in {found:#?}");
        }
        assert_eq!(found.len(), expected.len(), "{found:#?}");
        let art: Vec<(String, ArtName)> = check(&doc).art.into_iter().map(|(at, n)| (at.dotted(), n)).collect();
        let s = |n: &str| ArtName::Sprite(n.into());
        assert!(art.contains(&("screens.battle[0].children[0].sprite".into(), s("Compass_Background"))));
        assert!(art.contains(&("screens.battle[0].children[0].at".into(), ArtName::Offset("COMPASS_WINDOW_BACKGROUND".into()))));
        assert!(art.contains(&("screens.battle[0].children[1].on_sprite".into(), s("MAINBAR_IS_PAUSED_BUTTON"))));
        assert!(art.contains(&("screens.battle[0].children[2].size".into(), s("ShipBar_ShipIcon_Navy_Cutter"))));
        assert!(!art.iter().any(|(_, n)| *n == s("{ship.icon}")), "a bound sprite is not looked up");
        // A name whose only binding is `{faction}` is fixed for a tree: listed as written (`--check-mod` fills each set's name in), and
        // an image of such a sprite is sized by it. A box's sprite is its backdrop.
        let faction = serde_json::json!({"screens": {"plate": {"type": "row", "children": [
            {"type": "image", "sprite": "Plate_Left_{faction}"},
            {"type": "column", "sprite": "Plate_Center_{faction}", "min": "@Plate_Center_{faction}.size"},
            {"type": "image", "sprite": "Plate_{ship.name}"}]}}});
        assert_eq!(messages(faction.clone()), ["screens.plate.children[2].sprite: a sprite with bindings needs a `size` (its own is not known when the widget is built)"]);
        let art: Vec<(String, ArtName)> = check(&faction).art.into_iter().map(|(at, n)| (at.dotted(), n)).collect();
        assert!(art.contains(&("screens.plate.children[0].sprite".into(), s("Plate_Left_{faction}"))), "{art:?}");
        assert!(art.contains(&("screens.plate.children[1].sprite".into(), s("Plate_Center_{faction}"))), "{art:?}");
        assert!(art.contains(&("screens.plate.children[1].min".into(), s("Plate_Center_{faction}"))), "{art:?}");
        assert!(per_faction("Plate_{faction}") && per_faction("Plate") && !per_faction("Plate_{item.bank}_{faction}"));
        assert_eq!(units_h(Some("ref")), Some(REF_H));
        assert_eq!(units_h(Some("canvas")), Some(CANVAS_H));
        assert_eq!(skin_of(Some("menu"), "Pirate"), "Navy");
        assert_eq!(skin_of(Some("player"), "Pirate"), "Pirate");
        assert_eq!(skin_of(Some("Procyon"), "Pirate"), "Procyon");
    }

    fn base() -> Json {
        serde_json::json!({
            "styles": {"glass": {"fill": "#102030"}},
            "screens": {
                "battle": [
                    {"type": "panel", "id": "bar", "at": [0, 0], "children": [
                        {"type": "button", "id": "bar.pause", "action": "pause", "fill": "#808080"},
                        {"type": "button", "id": "bar.chat", "action": "chat"}]},
                    {"type": "panel", "id": "compass"},
                    {"type": "text", "id": "clock", "text": "x"}],
                "plate": {"type": "text", "id": "plate", "text": "{selected.name}"}
            }
        })
    }
    fn ids_of(doc: &Json) -> Vec<String> {
        ids(doc).into_iter().map(|(id, _)| id).collect()
    }

    #[test]
    fn each_edit_kind_changes_the_base_by_id() {
        let file = serde_json::json!({"extends": "layout", "styles": {"lit": {"fill": "#ffffff"}}, "edits": [
            {"id": "bar.pause", "set": {"at": [5, 6], "fill": "#ff0000", "action": null}},
            {"id": "compass", "remove": true},
            {"id": "clock", "replace": {"type": "text", "id": "clock2", "text": "y"}},
            {"id": "bar", "add": [{"type": "button", "id": "bar.map", "action": "map"}]},
            {"before": "bar.chat", "insert": [{"type": "button", "id": "bar.ships", "action": "ships"}]},
            {"after": "bar", "insert": [{"type": "panel", "id": "a"}, {"type": "panel", "id": "b"}]},
            {"id": "plate", "remove": true}
        ]});
        let (merged, r) = extend(base(), &file, false).unwrap();
        assert!(r.problems.is_empty(), "{:?}", r.problems);
        assert_eq!(ids_of(&merged), ["bar", "bar.pause", "bar.ships", "bar.chat", "bar.map", "a", "b", "clock2"]);
        let pause = &merged["screens"]["battle"][0]["children"][0];
        assert_eq!(pause["at"], serde_json::json!([5, 6]), "set replaces a key");
        assert_eq!(pause["fill"], "#ff0000");
        assert!(pause.get("action").is_none(), "null removes a key");
        assert_eq!(pause["type"], "button", "keys not named stay");
        assert!(merged["screens"].get("plate").is_none(), "a screen of its own is removed: the retail part draws");
        assert!(merged["styles"]["glass"].is_object() && merged["styles"]["lit"].is_object(), "styles merge by name");
        assert!(merged.get("extends").is_none() && merged.get("edits").is_none());
        // A file that gives a list replaces it whole, as any mod file over its parent; edits then apply to the new list.
        let (merged, _) = extend(base(), &serde_json::json!({"extends": "layout", "screens": {"battle": [{"type": "panel", "id": "only"}]}}), false).unwrap();
        assert_eq!(ids_of(&merged), ["only", "plate"]);
    }

    #[test]
    fn an_edit_that_cannot_apply_is_reported_at_its_place_and_left_out() {
        let mut doc = base();
        doc["screens"]["battle"].as_array_mut().unwrap().push(serde_json::json!({"type": "panel", "id": "clock"}));
        doc["edits"] = serde_json::json!([
            {"id": "bar.pase", "remove": true},
            {"id": "bar", "remove": true, "set": {}},
            {"insert": [{"type": "panel"}]},
            {"before": "plate", "insert": [{"type": "panel"}]},
            {"id": "compass", "remove": "yes"},
            {"id": "compass", "add": {"type": "panel"}},
            {"id": "clock", "set": {"at": [1, 1]}},
            {"after": "bar", "id": "bar", "insert": []},
            {"id": "bar", "before": "x", "remove": true},
            {"id": 3, "remove": true},
            {"id": "compass", "set": {"show": "paused"}, "colour": "#ffffff"}
        ]);
        let mut r = Report::default();
        apply_edits(&mut doc, false, &mut r);
        let found: Vec<String> = r.problems.iter().map(|p| format!("{}: {}", p.at.dotted(), p.message)).collect();
        assert_eq!(
            found,
            [
                "edits[0].id: no widget with id 'bar.pase' in the base layout (did you mean 'bar.pause'?)",
                "edits[1]: an edit does one of set, remove, replace, add or insert",
                "edits[2]: insert goes `before` or `after` a widget id (one of them)",
                "edits[3].before: widget 'plate' stands alone (a screen of its own): nothing goes before or after it",
                "edits[4].remove: remove is true",
                "edits[5].add: add is a list of widgets",
                "edits[6].id: id 'clock' is on more than one widget of the base layout",
                "edits[7].id: insert names its place with `before` or `after`, not `id`",
                "edits[8].before: only insert reads before",
                "edits[9].id: an edit names the widget it changes by its id (`id`, a text)",
                "edits[10].colour: unknown key 'colour'; nothing reads it",
            ]
        );
        assert!(!r.problems[10].error, "an unknown key is a warning");
        assert_eq!(doc["screens"]["battle"][1]["show"], "paused", "the edit with only an unknown key extra still applies");
        assert_eq!(ids_of(&doc).len(), ids_of(&base()).len() + 1, "nothing else changed");
    }

    #[test]
    fn check_reports_duplicate_ids_and_edits_without_extends() {
        let mut doc = base();
        doc["screens"]["battle"][2]["id"] = "bar.chat".into();
        doc["edits"] = serde_json::json!([]);
        assert_eq!(
            messages(doc),
            [
                "edits: edits change the layout named by `extends`, and this file has none",
                "screens.battle[2].id: id 'bar.chat' is also the id of screens.battle[0].children[1]: an id names one widget, so an edit can find it",
            ]
        );
    }

    #[test]
    fn extends_finds_its_base_below_or_beside_and_refuses_circles() {
        // Layers, top first: a mod, a mod under it, content/.
        let files: Vec<Vec<(&str, Json)>> = vec![
            vec![("layout", serde_json::json!({"extends": "layout", "edits": [{"id": "compass", "remove": true}]}))],
            vec![("layout", serde_json::json!({"extends": "mine", "edits": [{"id": "clock", "set": {"text": "z"}}]})), ("mine", base())],
            vec![("layout", serde_json::json!({"screens": {"battle": [{"type": "panel", "id": "retail"}]}}))],
        ];
        let read = |i: usize, name: &str| files.get(i)?.iter().find(|(n, _)| *n == name).map(|(_, d)| d.clone());
        let top = resolve(&read, 3, "layout", 0, &mut vec![]).unwrap();
        assert_eq!(ids_of(&top), ["bar", "bar.pause", "bar.chat", "clock", "plate"], "the lower mod's edits, then the top one's");
        assert_eq!(top["screens"]["battle"][1]["text"], "z");
        assert_eq!(ids_of(&resolve(&read, 3, "layout", 2, &mut vec![]).unwrap()), ["retail"]);
        assert_eq!(resolve(&read, 3, "layout", 3, &mut vec![]).unwrap_err(), "no layout 'layout' below this one (data/hud/layout.json)");
        let circle: Vec<(&str, Json)> = vec![("layout", serde_json::json!({"extends": "a"})), ("a", serde_json::json!({"extends": "layout"}))];
        let read = |_: usize, name: &str| circle.iter().find(|(n, _)| *n == name).map(|(_, d)| d.clone());
        let e = resolve(&read, 1, "layout", 0, &mut vec![("layout".into(), 0)]).unwrap_err();
        assert_eq!(e, "extends goes round in a circle: layout -> a -> layout");
    }

    #[test]
    fn a_file_with_extends_is_checked_as_one_layout_with_its_edits_placed_in_the_file() {
        let file = serde_json::json!({"extends": "layout", "edits": [
            {"id": "bar.pause", "set": {"show": "pasued"}},
            {"after": "compass", "insert": [{"type": "panel", "id": "bar", "children": [{"type": "text", "text": "{ship.nam}"}]}]},
            {"id": "nothing", "remove": true}
        ]});
        let r = check_file(&file, &|name| if name == "layout" { Ok(base()) } else { Err(format!("no layout '{name}'")) });
        let found: Vec<String> = r.problems.iter().map(|p| format!("{}: {}", p.at.dotted(), p.message)).collect();
        let expected = [
            "edits[2].id: no widget with id 'nothing' in the base layout",
            "edits[1].insert[0].id: id 'bar' is also the id of screens.battle[0]: an id names one widget, so an edit can find it",
            "edits[0].set.show: no condition 'pasued' (did you mean 'paused'?)",
            "edits[1].insert[0].children[0].text: no text 'ship.nam' (did you mean 'ship.name'?)",
        ];
        for e in expected {
            assert!(found.iter().any(|f| f == e), "missing {e:?} in {found:#?}");
        }
        assert_eq!(found.len(), expected.len(), "{found:#?}");
        let missing = check_file(&serde_json::json!({"extends": "retail"}), &|name| Err(format!("no layout '{name}' below this one")));
        assert_eq!(missing.problems[0].at.dotted(), "extends");
        assert_eq!(
            check_file(&serde_json::json!({"extends": 3}), &|_| Ok(base())).problems[0].message,
            "extends names the layout this file changes (\"layout\": the one below it)"
        );
        // The overlay runs the same edits when it lays the file over its base; one that cannot apply is a warning there.
        let (merged, warnings) = crate::modding::extend(base(), &file, PATH, None).unwrap();
        assert_eq!(merged["screens"]["battle"][0]["children"][0]["show"], "pasued");
        assert_eq!(warnings, ["edits[2].id: no widget with id 'nothing' in the base layout"]);
        assert!(merged.get(FROM_EDIT).is_none() && !merged.to_string().contains(SET_BY_EDIT), "the game's layout carries no check marks");
    }

    #[test]
    fn set_refuses_the_checks_own_marks_and_a_widget_holding_one_does_not_stop_the_check() {
        let file = serde_json::json!({"extends": "layout", "edits": [{"id": "compass", "set": {"$set": 1, "at": [1, 1]}}]});
        let r = check_file(&file, &|_| Ok(base()));
        let found: Vec<String> = r.problems.iter().map(|p| format!("{}: {}", p.at.dotted(), p.message)).collect();
        assert!(found.iter().any(|f| f == "edits[0].set.$set: '$set' is not a widget key"), "{found:#?}");
        let mut marked = base();
        marked["screens"]["battle"][1]["$set"] = 1.into();
        // Used to panic writing the mark into the number.
        let r = check_file(&serde_json::json!({"extends": "layout", "edits": [{"id": "compass", "set": {"at": [1, 1]}}]}), &|_| Ok(marked.clone()));
        assert!(r.problems.iter().all(|p| !p.at.dotted().starts_with("edits")), "the edit applies");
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

    #[test]
    fn bank_numbers_fill_retail_names_per_item() {
        let (t, e) = Template::parse("Slot_{item.bank:02}", Scope::Gun);
        assert!(e.is_empty(), "{e:?}");
        assert_eq!(t.fill(|_| "3".into()), "Slot_03");
        assert_eq!(t.fill(|_| "123".into()), "Slot_123", "longer than the width stays whole");
        assert!(Template::parse("{item.bank:2}", Scope::Gun).1[0].contains("the only format is :0N"));
        assert!(Template::parse("{item.bank:0999999999}", Scope::Gun).1[0].contains("N at most 9"), "a typo cannot pad to a billion zeros");
        assert!(Template::parse("{item.bank}", Scope::None).1[0].contains("cannot be used outside a repeat"));
        let look = |r: Retail| match r {
            Retail::Offset("Slot_03") => Some(Vec2::new(80.0, 10.0)),
            Retail::Offset("Icon") => Some(Vec2::new(6.0, 0.0)),
            _ => None,
        };
        let pair: Pair = serde_json::from_value(serde_json::json!("@Slot_{item.bank:02} + @Icon")).unwrap();
        assert_eq!(pair.templates(), ["@Slot_{item.bank:02} + @Icon"]);
        assert_eq!(pair.names().unwrap(), [Retail::Offset("Slot_{item.bank:02}"), Retail::Offset("Icon")], "a name with bindings parses");
        let filled = pair.filled(&|e| Template::parse(e, Scope::Gun).0.fill(|_| "3".into()));
        assert_eq!(filled.resolve(1.0, &look), [86.0, 10.0]);
        assert_eq!(pair.resolve(1.0, &look), [6.0, 0.0], "unfilled, the name with bindings is no name the set has");
    }

    #[test]
    fn slice_two_keys_are_checked() {
        let doc = serde_json::json!({"_comment": "a note", "screens": {"battle": [
            {"type": "image", "sprite": "X", "at": "@Slot_{item.bank:02}", "_comment": "also a note"},
            {"type": "repeat", "over": "guns", "children": [
                {"type": "image", "sprite": "X", "at": "@Slot_{item.bank:02} + @Icon", "when": [
                    {"if": "item.hover", "tint": "#ffffb3"},
                    {"if": "item.volley", "tint": {"by": "pulse", "stops": ["#ffe64d", "#ffffff"]}},
                    {"if": "item.armd", "tint": {"by": "ship.hul", "stops": ["#ffffff"]}},
                    {"tint": "#fff", "fill": "#000000"}]},
                {"type": "gauge", "shape": "crop", "value": "item.recharge"},
                {"type": "gauge", "shape": "crop", "sprite": "Bar", "from": "middle", "track": "#000000"},
                {"type": "text", "text": "a", "sprite": "Bar"}]}]}});
        assert_eq!(
            messages(doc),
            [
                "screens.battle[0].at: text 'item.bank' cannot be used outside a repeat",
                "screens.battle[1].children[0].when[2].if: no condition 'item.armd' (did you mean 'item.armed'?)",
                "screens.battle[1].children[0].when[2].tint.by: no value 'ship.hul' (did you mean 'ship.hull'?)",
                "screens.battle[1].children[0].when[2].tint.stops: a tint by a value goes between two colours or more",
                "screens.battle[1].children[0].when[3].if: each `when` needs an `if` condition",
                "screens.battle[1].children[0].when[3].tint: '#fff' is not a #RRGGBB or #RRGGBBAA colour",
                "screens.battle[1].children[1].shape: a crop gauge shows part of a `sprite`: give it one",
                "screens.battle[1].children[2].track: a crop gauge draws its sprite, not paints (a trough is an image of its own)",
                "screens.battle[1].children[2].from: from \"middle\" (bottom, top, left or right)",
                "screens.battle[1].children[3].sprite: only an image, a button, a crop gauge or a box's backdrop draws a sprite",
            ]
        );
    }

    #[test]
    fn animations_are_checked() {
        let doc = serde_json::json!({"screens": {"battle": [
            {"type": "image", "sprite": "Iris_{frame}", "frames": ["Closed", "Open"], "by": "head.open", "show": "head.opened & !head.closed"},
            {"type": "image", "sprite": "Sweep{frame}", "frames": 10, "fps": 10},
            {"type": "image", "sprite": "Iris_{frame}"},
            {"type": "image", "sprite": "Iris", "frames": 2, "fps": 10},
            {"type": "image", "sprite": "Iris_{frame}", "frames": 0, "fps": 10},
            {"type": "image", "sprite": "Iris_{frame}", "frames": [], "fps": 10},
            {"type": "image", "sprite": "Iris_{frame}", "frames": 2},
            {"type": "image", "sprite": "Iris_{frame}", "frames": 2, "fps": 10, "by": "head.open"},
            {"type": "image", "sprite": "Iris_{frame}", "frames": 2, "fps": -1},
            {"type": "image", "sprite": "Iris_{frame}", "frames": 2, "by": "head.opn"},
            {"type": "image", "sprite": "Iris", "fps": 10},
            {"type": "button", "action": "pause", "sprite": "B_{frame}", "frames": 2, "fps": 1},
            {"type": "image", "sprite": "Face_{frame}{ship.nam}", "frames": 2, "fps": 1, "size": [8, 8]}]}});
        assert_eq!(
            messages(doc.clone()),
            [
                "screens.battle[2].sprite: `{frame}` is filled by `frames`: give the widget `frames`",
                "screens.battle[3].frames: the sprite's name has no `{frame}` for the frames to fill",
                "screens.battle[4].frames: frames 0: a count of 1 or more, or a list of texts",
                "screens.battle[5].frames: frames is a count of 1 or more, or a list of texts",
                "screens.battle[6].frames: an animation needs `fps` (frames a second) or `by` (a value 0..1 that picks the frame)",
                "screens.battle[7].by: an animation runs by `fps` or `by`, not both",
                "screens.battle[8].fps: fps -1: more than 0",
                "screens.battle[9].by: no value 'head.opn' (did you mean 'head.open'?)",
                "screens.battle[10].fps: fps picks a frame of `frames`: give the widget `frames`",
                "screens.battle[11].frames: only an image animates its sprite",
                "screens.battle[12].sprite: no text 'ship.nam' (did you mean 'ship.name'?)",
                "screens.battle[12].sprite: no text 'ship.nam' (did you mean 'ship.name'?)",
            ]
        );
        // Every frame's name is looked up in the import.
        let art: Vec<ArtName> = check(&doc).art.into_iter().filter(|(k, _)| k.dotted() == "screens.battle[0].sprite").map(|(_, n)| n).collect();
        assert_eq!(art, [ArtName::Sprite("Iris_Closed".into()), ArtName::Sprite("Iris_Open".into())]);
    }

    #[test]
    fn bar_terms_read_the_composed_main_bar() {
        let look = |r: Retail| match r {
            Retail::BarPart("MainBar_PanicButton") => Some(Vec2::new(190.0, 0.0)),
            Retail::BarSize("MainBar_PanicButton") => Some(Vec2::new(43.0, 76.0)),
            Retail::BarSize("") => Some(Vec2::new(549.0, 76.0)),
            Retail::Offset("Icon") => Some(Vec2::new(6.0, 5.0)),
            _ => None,
        };
        let pair = |v: Json| serde_json::from_value::<Pair>(v).unwrap();
        assert_eq!(pair(serde_json::json!("@bar.size")).resolve(1.0, &look), [549.0, 76.0], "the whole bar");
        assert_eq!(pair(serde_json::json!("@bar.MainBar_PanicButton")).resolve(1.0, &look), [190.0, 0.0], "a part's top-left");
        assert_eq!(pair(serde_json::json!("@bar.MainBar_PanicButton.size")).resolve(1.0, &look), [43.0, 76.0]);
        assert_eq!(pair(serde_json::json!("@bar.MainBar_PanicButton + @Icon")).resolve(1.0, &look), [196.0, 5.0], "with hud.hdt offsets");
        assert_eq!(pair(serde_json::json!(["@bar.MainBar_PanicButton.x + @bar.MainBar_PanicButton.w", "@bar.h"])).resolve(1.0, &look), [233.0, 76.0]);
        assert_eq!(pair(serde_json::json!("@bar.MainBar_PanicButton + @bar.size")).names().unwrap(), [Retail::BarPart("MainBar_PanicButton"), Retail::BarSize("")]);
        for (bad, why) in [
            (serde_json::json!("@bar.w"), "on the main bar"),
            (serde_json::json!(["@bar.size", 0]), "on the main bar"),
            (serde_json::json!(["@bar.MainBar_PanicButton", 0]), "on the main bar"),
            (serde_json::json!("@bar.Main Bar"), "is not a hud.hdt name"),
        ] {
            let e = pair(bad.clone()).names().unwrap_err();
            assert!(e.contains(why), "{bad}: {e}");
        }
        // The file check lists the parts (not the bar itself) for --check-mod to look up.
        let doc = serde_json::json!({"screens": {"battle": [{"type": "panel", "units": "ref", "size": "@bar.size", "children": [
            {"type": "button", "action": "pause", "sprite": "P", "at": "@bar.P", "size": "@bar.P.size", "crop": true, "snap": "edges", "idle": false}]}]}});
        assert_eq!(messages(doc.clone()), Vec::<String>::new());
        let art: Vec<ArtName> = check(&doc).art.into_iter().filter(|(k, _)| !k.dotted().ends_with("sprite")).map(|(_, n)| n).collect();
        assert_eq!(art, [ArtName::BarPart("P".into()), ArtName::BarPart("P".into())]);
    }

    #[test]
    fn crop_and_snap_are_checked() {
        let doc = serde_json::json!({"screens": {"battle": [
            {"type": "panel", "crop": true, "size": [1, 1]},
            {"type": "image", "sprite": "S{frame}", "frames": 2, "fps": 1, "crop": true, "size": [1, 1]},
            {"type": "image", "sprite": "S", "crop": true},
            {"type": "panel", "snap": "edges"},
            {"type": "panel", "snap": "edges", "size": [1, 1], "anchor": "bottom"},
            {"type": "panel", "snap": "pixels", "size": [1, 1]}]}});
        assert_eq!(
            messages(doc),
            [
                "screens.battle[0].crop: crop cuts a still sprite to its widget's box: only an image or a button with a `sprite` and no frames",
                "screens.battle[1].crop: crop cuts a still sprite to its widget's box: only an image or a button with a `sprite` and no frames",
                "screens.battle[2].crop: crop cuts the sprite to the widget's `size`: give it one",
                "screens.battle[3].snap: snap \"edges\" needs a `size` and the top-left anchor",
                "screens.battle[4].snap: snap \"edges\" needs a `size` and the top-left anchor",
                "screens.battle[5].snap: snap 'pixels' (box or edges)",
            ]
        );
    }

    #[test]
    fn radar_and_dial_keys_are_checked() {
        let doc = serde_json::json!({"screens": {"battle": [
            {"type": "radar", "size": [10, 10], "range": 0.47, "icons": {"enemy": {"sprite": "E"}, "friend": {"sprite": "F"}}},
            {"type": "radar", "range": 0, "icons": {"foe": {"sprite": "E"}}},
            {"type": "panel", "action": "engine_dial", "range": 0.5, "children": [
                {"type": "image", "sprite": "Dial{frame}", "frames": 4, "by": "engine.level"}]},
            {"type": "radar", "size": [10, 10], "icons": {"enemy": {"image": "hud/e.png"}}}],
            "map": [{"type": "radar", "size": [1, 1]}]}});
        assert_eq!(
            messages(doc.clone()),
            [
                "screens.battle[1].size: a radar needs a `size`: the box its range is measured in",
                "screens.battle[1].range: range 0: a share of the box's width, more than 0",
                "screens.battle[1].icons.foe: no radar icon kind 'foe' (enemy, friend)",
                "screens.battle[2].range: only a radar has a range",
                "screens.battle[3].icons.enemy: a radar icon is a retail `sprite`",
                "screens.map[0].type: a radar is drawn only on the battle screen (screens.battle)",
            ]
        );
        // The icons are looked up in the import (in any order: `icons` is a map).
        let mut art: Vec<String> =
            check(&doc).art.into_iter().filter(|(k, _)| k.dotted().starts_with("screens.battle[0]")).map(|(k, n)| format!("{}: {n:?}", k.dotted())).collect();
        art.sort();
        assert_eq!(art, ["screens.battle[0].icons.enemy.sprite: Sprite(\"E\")", "screens.battle[0].icons.friend.sprite: Sprite(\"F\")"]);
        let map: Json = serde_json::json!({"screens": {"map": [{"type": "chart", "icons": {"enemy": {"sprite": "E"}}}]}});
        assert_eq!(messages(map), Vec::<String>::new(), "a map icon may be a retail sprite");
    }

    #[test]
    fn map_icons_animate_their_sprite_frames() {
        let doc = serde_json::json!({"screens": {
            "map": [{"type": "chart", "icons": {
                "player": {"sprite": "P_FRAME{frame}", "frames": 4, "fps": 10, "clock": "real", "turn": true},
                "ally": {"sprite": "A", "image": "a.png"},
                "enemy": {"sprite": "E{frame}"},
                "whale": {"sprite": "W", "frames": 2, "fps": 1, "clok": "real"},
                "objective": {"sprite": "O{frame}", "frames": 2, "clock": "wall"}
            }}, {"type": "chart", "icons": {"enemy": {"image": "e.png", "fps": 10}}}],
            "battle": [{"type": "radar", "size": [10, 10], "icons": {"enemy": {"sprite": "E", "frames": 2}}}]
        }});
        let mut found = messages(doc.clone());
        found.sort();
        assert_eq!(
            found,
            [
                "screens.battle[0].icons.enemy.frames: only a map icon's `sprite` animates",
                "screens.map[0].icons.ally.image: a map icon is an `image` or a `sprite`, not both",
                "screens.map[0].icons.enemy.sprite: `{frame}` is filled by `frames`: give the icon `frames`",
                "screens.map[0].icons.objective.clock: clock 'wall' (game or real)",
                "screens.map[0].icons.objective.fps: an animated icon needs `fps` (frames a second, more than 0)",
                "screens.map[0].icons.whale.clok: unknown key 'clok' (did you mean 'clock'?); nothing reads it",
                "screens.map[0].icons.whale.frames: the sprite's name has no `{frame}` for the frames to fill",
                "screens.map[1].icons.enemy.fps: only a map icon's `sprite` animates",
            ]
        );
        let art: Vec<String> = check(&doc).art.into_iter().filter(|(k, _)| k.dotted().contains("icons.player")).map(|(_, n)| format!("{n:?}")).collect();
        assert_eq!(art, ["Sprite(\"P_FRAME0\")", "Sprite(\"P_FRAME1\")", "Sprite(\"P_FRAME2\")", "Sprite(\"P_FRAME3\")"], "every frame is looked up");
    }

    #[test]
    fn flip_clock_and_scroll_are_checked() {
        let doc = serde_json::json!({"screens": {"map": [
            {"type": "image", "sprite": "S", "flip": "xy", "scroll": {"count": 10, "speed": [10, 100]}},
            {"type": "image", "sprite": "S", "flip": "z"},
            {"type": "image", "src": "a.png", "flip": "x"},
            {"type": "panel", "scroll": {"count": 0, "speed": [5, 1], "sped": 1}},
            {"type": "image", "sprite": "S{frame}", "frames": 2, "fps": 10, "clock": "real"},
            {"type": "image", "sprite": "S{frame}", "frames": 2, "by": "head.open", "clock": "real"},
            {"type": "image", "sprite": "S", "clock": "game"}
        ]}});
        let mut found = messages(doc);
        found.sort();
        assert_eq!(
            found,
            [
                "screens.map[1].flip: flip 'z' (x, y or xy)",
                "screens.map[2].flip: only an image's `sprite` is flipped",
                "screens.map[3].scroll.count: count 0: 1 to 100 copies",
                "screens.map[3].scroll.sped: unknown key 'sped' (did you mean 'speed'?); nothing reads it",
                "screens.map[3].scroll.speed: speed [5, 1]: the least and the most, 0 <= least <= most",
                "screens.map[3].scroll: only an image scrolls",
                "screens.map[5].clock: clock is the clock `fps` runs on: give the widget `fps`",
                "screens.map[6].clock: clock is the clock `fps` runs on: give the widget `frames` and `fps`",
            ]
        );
        let w = |clock: Option<&str>| Widget { fps: Some(10.0), clock: clock.map(String::from), ..Default::default() };
        assert_eq!(w(None).clock(Scope::None), Some(Clock::Fps(10.0, false)), "game time by default (A8)");
        assert_eq!(w(Some("real")).clock(Scope::None), Some(Clock::Fps(10.0, true)));
    }

    #[test]
    fn the_window_is_a_term() {
        let look = |r: Retail| match r {
            Retail::Screen => Some(Vec2::new(1706.0, 960.0)),
            _ => None,
        };
        let pair = |v: Json| serde_json::from_value::<Pair>(v).unwrap();
        assert_eq!(pair(serde_json::json!("0.5 * @screen.size")).resolve(1.0, &look), [853.0, 480.0]);
        assert_eq!(pair(serde_json::json!(["@screen.w - 10", "@screen.h"])).resolve(1.0, &look), [1696.0, 960.0]);
        assert_eq!(pair(serde_json::json!("@screen.size")).names().unwrap(), [Retail::Screen]);
        let found = messages(serde_json::json!({"screens": {"map": [
            {"type": "panel", "size": "@screen.size"},
            {"type": "panel", "size": "@screen.w"},
            {"type": "panel", "size": ["@screen.x", 1]}
        ]}}));
        assert_eq!(
            found,
            [
                "screens.map[1].size: '@screen.w': the window is @screen.size, or @screen.w or .h in a length",
                "screens.map[2].size: '@screen.x': the window is @screen.size, or @screen.w or .h in a length",
            ]
        );
        assert!(check(&serde_json::json!({"screens": {"map": [{"type": "panel", "size": "@screen.size"}]}})).art.is_empty(), "the window is not art");
    }

    #[test]
    fn products_in_expressions() {
        let look = |r: Retail| match r {
            Retail::Size("Mid") => Some(Vec2::new(149.0, 51.0)),
            Retail::Size("Top") => Some(Vec2::new(149.0, 52.0)),
            Retail::BarSize("") => Some(Vec2::new(549.0, 76.0)),
            _ => None,
        };
        let pair = |v: Json| serde_json::from_value::<Pair>(v).unwrap();
        // The ship bar's height for three rows, as the layout fills `{fleet.rows}` when it builds the bar.
        let h = pair(serde_json::json!([0, "@Top.h + {fleet.rows} * @Mid.h - @Mid.h"]));
        assert_eq!(h.filled(&|e| e.replace("{fleet.rows}", "3")).resolve(1.0, &look), [0.0, 154.0]);
        assert_eq!(pair(serde_json::json!(["2 * @Mid.w * 0.5", "@Top.h * 2 - 4"])).resolve(1.0, &look), [149.0, 100.0]);
        assert_eq!(pair(serde_json::json!("2 * @Mid.size")).resolve(1.0, &look), [298.0, 102.0], "a pair times a number");
        assert_eq!(pair(serde_json::json!(["@bar.w - @Top.w", "@bar.h"])).resolve(1.0, &look), [400.0, 76.0]);
        assert_eq!(pair(serde_json::json!("@bar.size")).resolve(1.125, &look), [617.625, 85.5]);
        assert_eq!(h.names().unwrap(), [Retail::Size("Top"), Retail::Size("Mid"), Retail::Size("Mid")], "a number binding is not a name");
        for (bad, why) in [
            (serde_json::json!(["@A.w * @B.h", 0]), "one term times numbers"),
            (serde_json::json!(["2 * @bar.x", 0]), "on the main bar"),
            (serde_json::json!("2 * 3"), "a pair is an offset"),
            (serde_json::json!(["2 *", 0]), "a term is missing"),
        ] {
            let e = pair(bad.clone()).names().unwrap_err();
            assert!(e.contains(why), "{bad}: {e}");
        }
        assert_eq!([0, 1, 2, 3, 4, 10].map(ship_bar_rows), [1, 1, 1, 2, 2, 5], "two ships a row, at least one row");
    }

    #[test]
    fn ship_bar_and_commands_keys_are_checked() {
        let doc = serde_json::json!({"screens": {"battle": [
            {"type": "panel", "anchor": "right", "size": [10, "{fleet.rows} * 4"], "floor": "@Head.h + 2", "children": [
                {"type": "repeat", "over": "fleet_rows", "place": "stack", "grid": [0, 4], "children": [{"type": "panel", "show": "item.last"}]},
                {"type": "repeat", "over": "fleet", "place": "pairs", "size": [4, 4], "grid": ["@Top.w - 8", 4]}]},
            {"type": "panel", "anchor": "bottom", "floor": 3},
            {"type": "repeat", "over": "guns", "place": "pairs", "grid": [1, 1]},
            {"type": "repeat", "over": "fleet", "place": "pairs", "grid": [1, 1]},
            {"type": "repeat", "over": "fleet", "place": "stack"},
            {"type": "repeat", "over": "fleet", "place": "grid", "grid": [1, 1]},
            {"type": "panel", "show": "item.last | formation.convoy", "grid": [1, 1]},
            {"type": "button", "action": "formation.wedge", "active": "formation.line_abreast"},
            {"type": "text", "text": "{fleet.rows} rows of {fleet.row}"}]}});
        assert_eq!(
            messages(doc.clone()),
            [
                "screens.battle[1].floor: a floor keeps the widget's bottom edge up: give the widget a `size`",
                "screens.battle[1].floor: a floor is for a vertically centred widget (anchor left, centre or right)",
                "screens.battle[2].place: place \"pairs\" is only for a repeat over fleet",
                "screens.battle[3].size: place \"pairs\" spreads cells of the repeat's `size`: give it one",
                "screens.battle[4].grid: place \"pairs\" and \"stack\" need a `grid`",
                "screens.battle[5].place: place 'grid' (sides, pairs or stack)",
                "screens.battle[6].grid: only a repeat reads grid",
                "screens.battle[6].show: condition 'item.last' cannot be used outside a repeat",
                "screens.battle[7].action: no formation 'wedge' (line_abreast, echelon_left, echelon_right, column, diamond, convoy)",
                "screens.battle[8].text: no text 'fleet.row' (did you mean 'fleet.rows'?)",
            ]
        );
        let art: Vec<String> = check(&doc).art.into_iter().map(|(k, n)| format!("{}: {n:?}", k.dotted())).collect();
        assert!(art.contains(&"screens.battle[0].floor: Sprite(\"Head\")".to_string()), "{art:?}");
        assert!(art.contains(&"screens.battle[0].children[1].grid: Sprite(\"Top\")".to_string()), "{art:?}");
        assert_eq!(Action::parse("formation.convoy", Scope::None), Ok(Action::Formation(Formation::Convoy)));
        assert_eq!(Cond::parse("formation.column", Scope::None), Ok(Cond::Flag(Flag::Formation(Formation::Column))));
        assert_eq!(List::parse("fleet_rows").map(List::scope), Ok(Scope::Row));
    }

    #[test]
    fn a_tint_by_a_value_mixes_its_stops() {
        let (y, w) = (crate::theme::hex("#ffe64d").unwrap(), Color::WHITE);
        let close = |a: Color, b: Color| (a.to_srgba().to_vec4() - b.to_srgba().to_vec4()).abs().max_element() < 1e-4;
        assert!(close(mix(&[y, w], 0.0), y));
        assert!(close(mix(&[y, w], 1.0), w));
        let half = mix(&[y, w], 0.5).to_srgba();
        assert!((half.blue - (0.302 + 1.0) / 2.0).abs() < 0.01 && half.red == 1.0, "mixed in sRGB as the classic pulse: {half:?}");
        assert!(close(mix(&[y, w, y], 0.75), mix(&[w, y], 0.5)), "more stops share the range");
    }

    #[test]
    fn parts_a_layout_leaves_out_come_from_the_retail_file() {
        let retail = serde_json::json!({"styles": {"r": {"fill": "#000000"}, "shared": {"fill": "#111111"}},
                                        "screens": {"battle": [{"type": "panel", "id": "weapons"}]}});
        // A layout with a battle screen of its own (the sequel HUD) keeps it.
        let mut own = serde_json::json!({"screens": {"battle": [{"type": "panel", "id": "mine"}]}, "world": {"labels": []}});
        fill_parts(&mut own, &retail);
        assert_eq!(own, serde_json::json!({"screens": {"battle": [{"type": "panel", "id": "mine"}]}, "world": {"labels": []}}));
        // One without: the retail battle screen, with the styles it names.
        let mut labels = serde_json::json!({"styles": {"shared": {"fill": "#222222"}}, "world": {"labels": []}});
        fill_parts(&mut labels, &retail);
        assert_eq!(labels["screens"]["battle"][0]["id"], "weapons");
        assert_eq!((labels["styles"]["shared"]["fill"].as_str(), labels["styles"]["r"]["fill"].as_str()), (Some("#222222"), Some("#000000")), "the layout's own name wins");
        let parsed: Layout = serde_json::from_value(labels).unwrap();
        assert!(!parsed.screens.battle.is_empty() && parsed.world.labels.is_some());
        // An emptied battle screen (an edit removed every widget) is the layout's own: nothing comes back.
        let mut empty = serde_json::json!({"screens": {"battle": []}});
        fill_parts(&mut empty, &retail);
        assert_eq!(empty, serde_json::json!({"screens": {"battle": []}}));
    }

    #[test]
    fn slice_is_checked_and_its_group_listed() {
        let doc = serde_json::json!({"screens": {"battle": [
            {"type": "image", "slice": "tooltip", "size": [80, 20]},
            {"type": "button", "slice": "tooltip", "size": [1, 1]},
            {"type": "image", "slice": "tooltip", "src": "hud/x.png", "size": [1, 1]},
            {"type": "image", "slice": "tooltip"},
            {"type": "image", "slice": "Tool Tip", "size": [1, 1]}]}});
        assert_eq!(
            messages(doc.clone()),
            [
                "screens.battle[1].slice: a slice is an `image`'s picture or a panel's, row's or column's backdrop: not with `sprite` or `src`",
                "screens.battle[2].slice: a slice is an `image`'s picture or a panel's, row's or column's backdrop: not with `sprite` or `src`",
                "screens.battle[3].slice: a slice image is stretched over the widget's `size`: give it one",
                "screens.battle[4].slice: 'Tool Tip' is not a group of data/hud/slices.json (a lower-case name: tooltip, ribbon)",
            ]
        );
        // --check-mod looks each group's strip up per art set.
        let art: Vec<ArtName> = check(&doc).art.into_iter().filter(|(k, _)| k.dotted() == "screens.battle[0].slice").map(|(_, n)| n).collect();
        assert_eq!(art, [ArtName::Slice("tooltip".into())]);
    }

    #[test]
    fn min_padding_and_target_corners_are_checked() {
        let doc = serde_json::json!({
            "screens": {"battle": [
                {"type": "row", "slice": "ribbon", "min": ["@L.w + @C.w", "@L.h"], "padding": [0, "0.5 * @L.w + 4", 5, 4]},
                {"type": "row", "size": [1, 1], "min": [1, 1]},
                {"type": "image", "src": "x.png", "size": [1, 1], "min": [1, 1], "padding": [1, 1, 1, 1]},
                {"type": "row", "padding": [0, "@L.x.y", 0, 0]}]},
            "world": {"target": {"units": "ref", "widgets": [], "corners": {"sprite": "", "size": [0.3, 40, 16], "from": [0.8, 20, 0.2]}}}});
        assert_eq!(
            messages(doc.clone()),
            [
                "screens.battle[1].min: min is the least size of a panel, row or column that fits its contents (no `size`)",
                "screens.battle[2].min: min is the least size of a panel, row or column that fits its contents (no `size`)",
                "screens.battle[2].padding: only a row or column reads padding",
                "screens.battle[3].padding: '@L.x.y': '@L.x' is not a hud.hdt name",
                "world.target.corners.sprite: corners draw a retail `sprite`: give its name",
                "world.target.corners: size is [times the target's radius, least, most] and from [times its radius, least radius, times the side], none below 0",
            ]
        );
        let names: Vec<String> = check(&doc).art.into_iter().filter(|(k, _)| k.dotted().starts_with("screens.battle[0]")).map(|(k, n)| format!("{}: {n:?}", k.dotted())).collect();
        assert_eq!(
            names,
            [
                "screens.battle[0].min: Sprite(\"L\")",
                "screens.battle[0].min: Sprite(\"C\")",
                "screens.battle[0].min: Sprite(\"L\")",
                "screens.battle[0].padding: Sprite(\"L\")",
                "screens.battle[0].slice: Slice(\"ribbon\")",
            ]
        );
    }

    #[test]
    fn the_game_speed_mod_adds_its_plate_to_the_retail_main_bar() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let read = |p: &str| serde_json::from_str::<Json>(&std::fs::read_to_string(root.join(p)).unwrap()).unwrap();
        let (retail, layout, speed) = (read("content/data/hud/retail.json"), read("content/data/hud/layout.json"), read("mods/game-speed/data/hud/layout.json"));
        assert_eq!(speed["extends"], "layout", "an edit of the layout below (A7)");
        let content = extend(retail.clone(), &layout, false).unwrap().0;
        let problems = |r: Report| r.problems.into_iter().map(|p| format!("{}: {}", p.at.dotted(), p.message)).collect::<Vec<_>>();
        assert_eq!(problems(check_file(&speed, &|name| if name == "layout" { Ok(content.clone()) } else { Err(name.into()) })), Vec::<String>::new());
        let (merged, report) = extend(content, &speed, false).unwrap();
        assert_eq!(problems(report), Vec::<String>::new());
        let in_bar: Vec<String> = ids(&merged).into_iter().map(|(id, _)| id).filter(|id| id.starts_with("speed")).collect();
        assert_eq!(in_bar, ["speed", "speed.backdrop", "speed.slower", "speed.faster", "speed.label"]);
        let bar = merged["screens"]["battle"].as_array().unwrap().iter().find(|w| w["id"] == "bar").unwrap();
        let plate = bar["children"].as_array().unwrap().last().unwrap();
        assert_eq!((&plate["id"], &plate["show"]), (&serde_json::json!("speed"), &serde_json::json!("speed_control")), "the plate is the main bar's last child");
        // The buttons are the retail layout's speed actions, in the front-end art set.
        let kids = plate["children"].as_array().unwrap();
        assert_eq!(kids.iter().filter(|w| w["skin"] == "menu").map(|w| w["action"].as_str().unwrap()).collect::<Vec<_>>(), ["speed.slower", "speed.faster"]);
    }

    /// The retail layout's ids, frozen when stage 3 ended (docs/hud-layout-stage3.md A5) and as stage 4 adds them: mods' `extends`
    /// edits name them.
    const FROZEN_RETAIL_IDS: &[&str] = &[
        "weapons",
        "weapons.back",
        "weapons.back.art",
        "weapons.outline",
        "weapons.bank",
        "weapons.bank.ready",
        "weapons.bank.recharging",
        "weapons.bank.destroyed",
        "weapons.bank.out_of_range",
        "weapons.bank.icon",
        "weapons.bank.trough",
        "weapons.bank.recharge",
        "weapons.auto_fire",
        "head",
        "head.portrait",
        "head.iris",
        "head.housing",
        "head.light",
        "head.voice",
        "head.voice_off",
        "head.toggle_arm",
        "head.toggle_arm.art",
        "head.toggle",
        "compass",
        "compass.face",
        "compass.sweep",
        "compass.radar",
        "compass.overlay",
        "compass.toggle_arm",
        "compass.toggle_arm.art",
        "compass.toggle",
        "compass.dial",
        "compass.dial.art",
        "commands",
        "commands.centre",
        "commands.left",
        "commands.right",
        "commands.line_abreast",
        "commands.echelon_left",
        "commands.echelon_right",
        "commands.column",
        "commands.diamond",
        "commands.convoy",
        "commands.attack",
        "commands.hold_fire",
        "bar",
        "bar.backdrop",
        "bar.pause",
        "bar.commands",
        "bar.panic",
        "bar.ship",
        "bar.ship.portrait",
        "bar.ship.docking",
        "bar.ship.boarding",
        "bar.hull",
        "bar.hull.fill",
        "bar.crew",
        "bar.crew.fill",
        "bar.sail",
        "bar.sail.fill",
        "bar.chat",
        "bar.movement",
        "ships",
        "ships.top",
        "ships.rows",
        "ships.rows.centre",
        "ships.rows.bottom",
        "ships.slot",
        "ships.slot.back",
        "ships.slot.icon",
        "ships.slot.health",
        "ships.slot.docking",
        "ships.slot.boarding",
        "players",
        "players.centre",
        "players.top",
        "players.bottom",
        "players.row",
        "players.row.flag",
        "players.row.name",
        "players.row.name.text",
        "players.row.name.out",
        "players.row.allied",
        "players.row.allied.change",
        "players.row.allied.out",
        "players.row.enemy",
        "players.row.enemy.change",
        "players.row.enemy.out",
        "chat",
        "chat.top_left",
        "chat.top_centre",
        "chat.top_right",
        "chat.centre_left",
        "chat.centre_centre",
        "chat.centre_right",
        "chat.bottom_left",
        "chat.bottom_centre",
        "chat.bottom_right",
        "chat.lines",
        "chat.thumb",
        "plate",
        "plate.left",
        "plate.centre",
        "plate.name",
        "plate.right",
        "overlay",
        "mission.bar_top",
        "mission.bar_bottom",
        "mission.fade",
        "mission.banner",
        "mission.banner.frame",
        "mission.banner.portrait",
        "mission.banner.line",
        "mission.head_bottom",
        "mission.head_bottom.portrait",
        "mission.head_bottom.frame",
        "mission.head_bottom.line",
        "briefing",
        "briefing.portrait",
        "briefing.frame",
        "briefing.line",
        "briefing.bottom",
        "mission.speech",
        "mission.hint",
        "notice",
        "notice.text",
        "end",
        "journal",
        "journal.canvas",
        "journal.book",
        "journal.glass",
        "journal.picture",
        "journal.title",
        "journal.text",
        "journal.prev",
        "journal.prev.label",
        "journal.next",
        "journal.next.label",
        "loading",
        "loading.text",
        "map.background",
        "map.lines.top_left",
        "map.lines.top_right",
        "map.lines.bottom_left",
        "map.lines.bottom_right",
        "map.backdrop",
        "map.chart",
        "map.alien",
        "map.objectives",
        "map.objectives.title",
        "map.objectives.text",
        "label",
        "label.name",
        "menu.enemy.top_left",
        "menu.enemy.top_right",
        "menu.enemy.bottom_right",
        "menu.enemy.bottom_left",
        "menu.friendly.top_left",
        "menu.friendly.top_right",
        "menu.friendly.bottom_right",
        "menu.friendly.bottom_left",
        "menu.own.top_left",
        "menu.own.top_right",
        "menu.own.bottom_right",
        "menu.own.bottom_left",
        "menu.icon",
        "boarding",
        "boarding.share",
        "boarding.bar",
        "boarding.ours",
        "boarding.theirs",
        "boarding.sword.ours",
        "boarding.sword.theirs",
        "boarding.shield.ours",
        "boarding.shield.theirs",
    ];

    /// Not retail: the fade cover lies over the cutscene bars and under every mission text, so a fade can be spoken over (the
    /// message list's order is its drawing order).
    #[test]
    fn the_retail_fade_cover_is_above_the_bars_and_below_the_mission_texts() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../content");
        let retail: Json = serde_json::from_str(&std::fs::read_to_string(dir.join(RETAIL)).unwrap()).unwrap();
        let ids: Vec<&str> = retail["screens"]["messages"].as_array().unwrap().iter().map(|w| w["id"].as_str().unwrap()).collect();
        let at = |id: &str| ids.iter().position(|i| *i == id).unwrap_or_else(|| panic!("no {id} in {ids:?}"));
        let cover = at("mission.fade");
        assert!(["mission.bar_top", "mission.bar_bottom"].iter().all(|b| at(b) < cover));
        assert!(["mission.banner", "mission.head_bottom", "briefing", "mission.speech", "mission.hint"].iter().all(|t| at(t) > cover));
        assert_eq!(retail["screens"]["messages"][cover]["opacity"], "mission.fade");
    }

    #[test]
    fn the_boarding_bar_is_checked() {
        let found = messages(serde_json::json!({
            "world": {"boarding": {"near": 0, "range": 3, "widgets": [
                {"type": "gauge", "shape": "bar", "value": "item.share", "show": "item.attacking"},
                {"type": "gauge", "shape": "bar", "value": "item.health"}
            ]}},
            "screens": {"battle": [{"type": "panel", "show": "item.attacking"}]}
        }));
        assert_eq!(
            found,
            [
                "screens.battle[0].show: condition 'item.attacking' cannot be used outside a repeat",
                "world.boarding.range: unknown key 'range'; nothing reads it",
                "world.boarding.near: near is a distance from the camera, above 0",
                "world.boarding.widgets[1].value: value 'item.health' cannot be used in world.boarding",
            ]
        );
    }

    #[test]
    fn stage_four_keys_are_checked() {
        let found = messages(serde_json::json!({
            "screens": {"messages": [
                {"type": "panel", "opacity": "mission.fad", "fill": "#000000"},
                {"type": "panel", "opacity": 0.5, "wrap": true},
                {"type": "text", "wrap": true, "text": "{mission.speech}", "colour": "{mission.speech_colour}"},
                {"type": "image", "sprite": "{mission.portrait}", "size": [1, 1], "show": "mission.portrait & briefing.line", "fit": "none"},
                {"type": "panel", "strike": {"colour": "#ff0000", "width": 2}},
                {"type": "text", "text": "x", "strike": {"colour": "{item.colur}", "width": "@value(Player Names Window, PlayerNamesWindow: Cross Out Line Height In Pixels)"}},
                {"type": "repeat", "over": "players", "children": [
                    {"type": "button", "action": "alliance", "show": "item.alive & !item.local & item.allied & players.changeable", "size": ["@value(Player Names Window, PlayerNamesWindow: Flag Pixel Width)", 1]},
                    {"type": "text", "text": "{item.name} {item.flag} {players.count}", "colour": "{item.colour}"}
                ]},
                {"type": "button", "action": "alliance"}
            ]}
        }));
        assert_eq!(
            found,
            [
                "screens.messages[0].opacity: no value 'mission.fad' (did you mean 'mission.fade'?)",
                "screens.messages[1].wrap: only a text reads wrap",
                "screens.messages[4].strike: only a text reads strike",
                "screens.messages[5].strike: '{item.colur}' is not a #RRGGBB or #RRGGBBAA colour",
                "screens.messages[7].action: action 'alliance' cannot be used outside a repeat",
            ]
        );
    }

    #[test]
    fn the_retail_layout_ids_are_frozen() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../content");
        let retail: Json = serde_json::from_str(&std::fs::read_to_string(dir.join(RETAIL)).unwrap()).unwrap();
        let have: std::collections::BTreeSet<String> = ids(&retail).into_iter().map(|(id, _)| id).collect();
        let gone: Vec<&str> = FROZEN_RETAIL_IDS.iter().copied().filter(|id| !have.contains(*id)).collect();
        assert!(gone.is_empty(), "retail.json no longer has {gone:?}: mods edit these ids, keep them (a widget moved keeps its id)");
        let new: Vec<&String> = have.iter().filter(|id| !FROZEN_RETAIL_IDS.contains(&id.as_str())).collect();
        assert!(new.is_empty(), "retail.json has new ids {new:?}: add them to FROZEN_RETAIL_IDS, which freezes them too");
    }

    #[test]
    fn the_shipped_retail_layout_checks_clean() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../content");
        let read = |p: &str| serde_json::from_str::<Json>(&std::fs::read_to_string(dir.join(p)).unwrap()).unwrap();
        let (retail, layout) = (read(RETAIL), read(PATH));
        let problems = |r: Report| r.problems.into_iter().map(|p| format!("{}: {}", p.at.dotted(), p.message)).collect::<Vec<_>>();
        assert_eq!(problems(check(&retail)), Vec::<String>::new());
        assert_eq!(layout["extends"], "retail", "content's layout.json is the retail one, so mods extend \"layout\"");
        assert_eq!(problems(check_file(&layout, &|name| if name == "retail" { Ok(retail.clone()) } else { Err(name.into()) })), Vec::<String>::new());
        let l = serde_json::from_value::<Layout>(retail.clone()).unwrap();
        let has = [
            !l.screens.battle.is_empty(),
            !l.screens.map.is_empty(),
            l.screens.chat.is_some(),
            l.screens.plate.is_some(),
            l.world.labels.is_some(),
            l.world.target.is_some(),
            l.world.boarding.is_some(),
            !l.pointer.cursors.is_empty(),
            l.pointer.menu.is_some(),
        ];
        assert!(has.iter().all(|h| *h), "the retail file draws every part of the classic HUD: {has:?}");
        assert!(l.world.ring.is_none(), "the classic objective indicator's meshes are world rendering, not the retail layout's (A2)");
        // Each top-level part of the battle screen is named for itself, and everything in it starts with its name.
        let battle = serde_json::json!({"screens": {"battle": retail["screens"]["battle"]}});
        let ids_of = |doc: &Json| ids(doc).into_iter().map(|(id, _)| id).collect::<Vec<String>>();
        let battle_ids = ids_of(&battle);
        let parts: Vec<&str> = battle_ids.iter().filter(|id| !id.contains('.')).map(String::as_str).collect();
        // The commands window before the main bar: the bar's rim draws over the window's bottom edge, as the classic HUD drew them.
        assert_eq!(parts, ["weapons", "head", "compass", "commands", "bar", "ships", "players"]);
        assert!(battle_ids.iter().all(|id| parts.iter().any(|p| id == p || id.starts_with(&format!("{p}.")))), "ids follow part.thing (A5): {battle_ids:?}");
        // The other lists name their widgets for their part: `chat.*`, `plate.*`, `menu.*`, `map.*`, `label.*`, `target.*`, `boarding.*`.
        let rest: Vec<String> = ids_of(&retail).into_iter().filter(|id| !battle_ids.contains(id)).collect();
        assert!(
            rest.iter().all(|id| ["chat", "plate", "overlay", "mission", "briefing", "notice", "end", "journal", "loading", "menu.", "map", "label", "target", "boarding"]
                .iter()
                .any(|p| id.starts_with(p))),
            "{rest:?}"
        );
    }
}
