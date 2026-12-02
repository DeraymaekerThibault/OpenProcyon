//! The `data/hud/layout.json` format (docs/hud-layout.md): parsing, colours and paints, and style merging. Nothing here draws.
use std::collections::HashMap;

use bevy::prelude::*;
use serde::Deserialize;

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

/// A paint: a colour or a gradient.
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
    pub from: Option<serde_json::Value>,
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
    pub icons: std::collections::HashMap<String, ChartIcon>,
    pub labels: Option<ChartText>,
}

impl Layout {
    pub fn style(&self, r: Option<&StyleRef>) -> Style {
        match r {
            None => Style::default(),
            Some(StyleRef::Inline(s)) => s.clone(),
            Some(StyleRef::Name(n)) => self.styles.get(n).cloned().unwrap_or_else(|| {
                warn!("HUD layout: no style '{n}'");
                Style::default()
            }),
            Some(StyleRef::Names(ns)) => ns.iter().fold(Style::default(), |acc, n| acc.merged(&self.style(Some(&StyleRef::Name(n.clone()))))),
        }
    }
    /// A widget's resting style: its named styles, then its own keys.
    pub fn base_style(&self, w: &Widget) -> Style {
        self.style(w.style.as_ref()).merged(&w.own)
    }
}

/// `#RRGGBB` or `#RRGGBBAA`; anything else is magenta (and reported once by the caller's check).
pub fn colour(s: &str) -> Color {
    parse_colour(s).unwrap_or(Color::srgb(1.0, 0.0, 1.0))
}

pub fn parse_colour(s: &str) -> Option<Color> {
    crate::theme::hex(s)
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

/// A paint as a Bevy gradient, or `None` for a plain colour (see `paint_colour`).
pub fn gradient(p: &Paint) -> Option<bevy::ui::Gradient> {
    use bevy::ui::{AngularColorStop, ColorStop, ConicGradient, Gradient, LinearGradient, RadialGradient, RadialGradientShape, UiPosition};
    let Paint::Gradient(g) = p else { return None };
    let st = stops(&g.stops);
    if let Some(c) = g.radial {
        let pos = UiPosition::anchor(Vec2::new(c[0] - 0.5, c[1] - 0.5));
        return Some(Gradient::Radial(RadialGradient::new(pos, RadialGradientShape::FarthestCorner, st.iter().map(|(c, t)| ColorStop::percent(*c, t * 100.0)).collect())));
    }
    if let Some(start) = g.conic {
        let mut cg = ConicGradient::new(UiPosition::CENTER, st.iter().map(|(c, t)| AngularColorStop::new(*c, t * std::f32::consts::TAU)).collect());
        cg.start = start.to_radians();
        return Some(Gradient::Conic(cg));
    }
    // CSS angles: 0 points up (bottom to top); the layout's 0 is top to bottom.
    let angle = (g.linear.unwrap_or(0.0) + 180.0).to_radians();
    Some(Gradient::Linear(LinearGradient { angle, stops: st.iter().map(|(c, t)| ColorStop::percent(*c, t * 100.0)).collect(), ..default() }))
}

pub fn paint_colour(p: &Paint) -> Option<Color> {
    match p {
        Paint::Colour(c) => Some(colour(c)),
        Paint::Gradient(_) => None,
    }
}

/// Every colour string a layout holds, for `--check-mod`.
pub fn bad_colours(l: &Layout) -> Vec<String> {
    let mut bad = vec![];
    let paint = |p: &Option<Paint>, bad: &mut Vec<String>| match p {
        Some(Paint::Colour(c)) if parse_colour(c).is_none() && !c.starts_with('{') => bad.push(c.clone()),
        Some(Paint::Gradient(g)) => {
            for s in &g.stops {
                let (StopSpec::At(c, _) | StopSpec::Even(c)) = s;
                if parse_colour(c).is_none() {
                    bad.push(c.clone());
                }
            }
        }
        _ => {}
    };
    fn style_paints(s: &Style) -> Vec<Option<Paint>> {
        vec![s.fill.clone(), s.edge.as_ref().map(|e| e.0.clone())]
    }
    for s in l.styles.values() {
        for p in style_paints(s) {
            paint(&p, &mut bad);
        }
    }
    fn walk(w: &Widget, f: &mut dyn FnMut(&Option<Paint>)) {
        for p in style_paints(&w.own) {
            f(&p);
        }
        f(&w.track);
        if let Some(c) = &w.colour {
            f(&Some(Paint::Colour(c.clone())));
        }
        for c in &w.children {
            walk(c, f);
        }
    }
    for w in l.screens.battle.iter().chain(&l.screens.map).chain(l.world.labels.iter().flatten()) {
        walk(w, &mut |p| paint(p, &mut bad));
    }
    bad
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_parse_with_and_without_alpha() {
        assert_eq!(parse_colour("#ff0000"), Some(Color::srgb_u8(255, 0, 0)));
        assert_eq!(parse_colour("#00ff0080"), Some(Color::srgba_u8(0, 255, 0, 128)));
        assert_eq!(parse_colour("red"), None);
        assert_eq!(parse_colour("#12345"), None);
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
        assert!(bad_colours(&l).is_empty());
    }

    #[test]
    fn stops_spread_evenly_or_where_given() {
        let s = stops(&[StopSpec::Even("#000000".into()), StopSpec::Even("#ffffff".into()), StopSpec::At("#ff0000".into(), 0.25)]);
        assert_eq!(s.iter().map(|x| x.1).collect::<Vec<_>>(), vec![0.0, 0.5, 0.25]);
    }
}
