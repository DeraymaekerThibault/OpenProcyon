//! Not retail: point lights placed on models in JSON, so a mod's lanterns, lit windows and fires light what is around them (the
//! original's only lights in a battle are the map's sun and its ambient colour; its lamps are emissive textures that light nothing).
//! A ship's `lights` key (`ship.json`) and `data/lights.json` (map scenery by type) list them in the model's frame. The ship's
//! entries may name the section they sit on, so the light goes out with it. Presentation only: nothing here reaches the simulation.
//! `lamps.rs` spawns them and keeps the number the renderer handles at once bounded.
use super::ships::point;
use super::*;
use schemars::JsonSchema;
use serde::Deserialize;
use std::collections::BTreeMap;

/// The scenery file's asset path.
pub const SCENERY_LIGHTS: &str = "data/lights.json";

/// One entry of a `lights` list.
#[derive(Clone, Deserialize, JsonSchema)]
pub(crate) struct LampDoc {
    /// Model frame, game axes (x starboard, y forward, z up): the convention of a gun's `pos`.
    #[schemars(title = "Position")]
    pub(crate) pos: [f64; 3],
    /// Linear RGB, each 0..1 (or above for an over-bright light). Default `[1, 0.6, 0.3]`, a warm lantern.
    #[schemars(title = "Colour")]
    pub(crate) color: Option<[f64; 3]>,
    /// Intensity in lumens (the unit of the render profile's effect lights). Default 60000.
    #[schemars(title = "Intensity (lumens)")]
    pub(crate) lumens: Option<f64>,
    /// Distance (world units) past which the light is cut off; it fades to nothing there. Default 25.
    #[schemars(title = "Range")]
    pub(crate) range: Option<f64>,
    /// Apparent size of the source in world units (broader highlights). Default 0.
    #[schemars(title = "Source size")]
    pub(crate) radius: Option<f64>,
    /// Share of the intensity that flickers, 0..1 (a flame). Default 0, steady.
    #[schemars(title = "Flicker")]
    pub(crate) flicker: Option<f64>,
    /// Camera distance (world units) past which the light is off: it fades out over the last fifth of it. Default 350.
    #[schemars(title = "Visible up to")]
    pub(crate) view: Option<f64>,
    /// Ships only: the layer of the section the light sits on (a section's `layer` in `ship.json`, case ignored). The light goes
    /// out when that section is destroyed. Without it the light burns until the ship is destroyed.
    #[schemars(title = "Goes out with section")]
    pub(crate) section: Option<String>,
}

/// A light as the game places it: in the model's frame (Bevy axes), its section resolved for a ship.
#[derive(Clone, Debug, PartialEq)]
pub struct Lamp {
    pub pos: Vec3,
    pub color: Color,
    pub lumens: f32,
    pub range: f32,
    pub radius: f32,
    pub flicker: f32,
    /// Camera distance past which it is off.
    pub view: f32,
    /// The index of the section it goes out with (ships).
    pub section: Option<usize>,
}

/// Default colour: a warm lantern. Engine choice, not the original's.
const DEFAULT_COLOR: [f64; 3] = [1.0, 0.6, 0.3];
/// Default intensity (lumens). PROVISIONAL taste: lights a few world units of deck around a lantern under the default exposure.
const DEFAULT_LUMENS: f64 = 60_000.0;
/// Default cut-off distance (world units). Engine choice: about a lamp post's pool of light at the scale of a town.
const DEFAULT_RANGE: f64 = 25.0;
/// Default camera distance past which a light is off. PROVISIONAL: past the classic camera's usual distance from what it follows,
/// so a town is lit as the player sails up to it and dark (and free) from across the map.
const DEFAULT_VIEW: f64 = 350.0;
/// The longest range a light may have: past it the light's sphere covers so much of the screen that one light costs like many.
pub const MAX_RANGE: f32 = 400.0;

/// The entries as lamps. `layers` are the ship's section layers (`None` for scenery, which has no sections to name). `context`
/// names the file and the key, e.g. `ships/X/ship.json: lights`.
pub(crate) fn lamps(docs: &[LampDoc], layers: Option<&[&str]>, context: &str) -> Result<Vec<Lamp>, String> {
    docs.iter()
        .enumerate()
        .map(|(i, d)| {
            let numbers = d.pos.iter().chain(d.color.iter().flatten()).chain([&d.lumens, &d.range, &d.radius, &d.flicker, &d.view].into_iter().flatten());
            if !numbers.clone().all(|v| v.is_finite()) {
                return Err(format!("{context}[{i}]: every number must be finite"));
            }
            if numbers.skip(3).any(|v| *v < 0.0) {
                return Err(format!("{context}[{i}]: color, lumens, range, radius, flicker and view cannot be negative"));
            }
            let range = d.range.unwrap_or(DEFAULT_RANGE) as f32;
            if range <= 0.0 || range > MAX_RANGE {
                return Err(format!("{context}[{i}].range: {range} is outside 0 < range <= {MAX_RANGE}"));
            }
            let section = match (&d.section, layers) {
                (None, _) => None,
                (Some(s), None) => return Err(format!("{context}[{i}].section: {s:?}: scenery lights have no section (only a ship's do)")),
                (Some(s), Some(layers)) => match layers.iter().position(|l| l.eq_ignore_ascii_case(s)) {
                    Some(n) => Some(n),
                    None => return Err(format!("{context}[{i}].section: {s:?} is the layer of no section of this ship (sections: {})", layers.join(", "))),
                },
            };
            let c = d.color.unwrap_or(DEFAULT_COLOR);
            Ok(Lamp {
                pos: point(d.pos),
                color: Color::linear_rgb(c[0] as f32, c[1] as f32, c[2] as f32),
                lumens: d.lumens.unwrap_or(DEFAULT_LUMENS) as f32,
                range,
                radius: d.radius.unwrap_or(0.0) as f32,
                flicker: d.flicker.unwrap_or(0.0).min(1.0) as f32,
                view: d.view.unwrap_or(DEFAULT_VIEW) as f32,
                section,
            })
        })
        .collect()
}

/// Reads `data/lights.json`: the lights of map scenery by type (`{"<scenery type>": [{pos, color?, lumens?, ...}, ...]}`). A type
/// with a bad entry is left out; each problem is returned with its file and field (the game prints them, `--check-mod` reports them).
pub fn read_scenery(root: &std::path::Path) -> (HashMap<String, Vec<Lamp>>, Vec<String>) {
    let mut out = HashMap::new();
    let mut problems = vec![];
    let path = root.join(SCENERY_LIGHTS);
    if !path.is_file() {
        return (out, problems);
    }
    let mut file = match load::<BTreeMap<String, Value>>(&path) {
        Ok(f) => f,
        Err(e) => return (out, vec![format!("{SCENERY_LIGHTS}: {e}; no scenery lights")]),
    };
    file.remove("$schema"); // an editor hint (`docs/modding.md` "JSON schemas"), not a scenery type
    // A null entry (a mod's `"Type": null` merged in) is no entry.
    for (ty, list) in file.into_iter().filter(|(_, l)| !l.is_null()) {
        let parsed =
            serde_json::from_value::<Vec<LampDoc>>(list).map_err(|e| format!("{SCENERY_LIGHTS}: {ty:?}: {e}")).and_then(|d| lamps(&d, None, &format!("{SCENERY_LIGHTS}: {ty:?}")));
        match parsed {
            Ok(l) => {
                out.insert(ty, l);
            }
            Err(e) => problems.push(format!("{e}; the lights of {ty:?} are left out")),
        }
    }
    (out, problems)
}

/// [`read_scenery`], printing its problems: what the battle uses.
pub fn load_scenery(root: &std::path::Path) -> HashMap<String, Vec<Lamp>> {
    let (lamps, problems) = read_scenery(root);
    for p in problems {
        eprintln!("error: {p}");
    }
    lamps
}

/// The schema of `data/lights.json`: an object of light lists by scenery type.
pub(super) fn schema() -> Value {
    super::weapons::table_schema::<Vec<LampDoc>>(SCENERY_LIGHTS)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn docs(v: Value) -> Vec<LampDoc> {
        serde_json::from_value(v).unwrap()
    }

    #[test]
    fn an_entry_needs_only_its_place_and_the_rest_has_defaults() {
        let l = &lamps(&docs(serde_json::json!([{"pos": [1, 2, 3]}])), None, "f").unwrap()[0];
        assert_eq!(l.pos, point([1.0, 2.0, 3.0]), "game axes, as a gun's pos");
        assert_eq!((l.lumens, l.range, l.radius, l.flicker, l.view, l.section), (60_000.0, 25.0, 0.0, 0.0, 350.0, None));
        assert_eq!(l.color, Color::linear_rgb(1.0, 0.6, 0.3));
    }

    #[test]
    fn a_ship_light_names_its_section_by_layer() {
        let layers = ["Hull_Layer1", "Hull_Layer2"];
        let l = lamps(&docs(serde_json::json!([{"pos": [0, 0, 0], "section": "hull_layer2", "flicker": 3}])), Some(&layers), "f").unwrap();
        assert_eq!((l[0].section, l[0].flicker), (Some(1), 1.0), "case is ignored; flicker is at most all of it");
        let e = lamps(&docs(serde_json::json!([{"pos": [0, 0, 0]}, {"pos": [0, 0, 0], "section": "Mast"}])), Some(&layers), "ships/X/ship.json: lights").unwrap_err();
        assert!(e.contains("ships/X/ship.json: lights[1].section") && e.contains("Mast") && e.contains("Hull_Layer1"), "{e}");
        let e = lamps(&docs(serde_json::json!([{"pos": [0, 0, 0], "section": "Hull_Layer1"}])), None, "data/lights.json: \"Town\"").unwrap_err();
        assert!(e.contains("scenery lights have no section"), "{e}");
    }

    #[test]
    fn bad_numbers_are_named_by_their_place_in_the_list() {
        for (bad, says) in [
            (serde_json::json!({"pos": [0, 0, 0], "range": 0}), "range"),
            (serde_json::json!({"pos": [0, 0, 0], "range": 5000}), "range"),
            (serde_json::json!({"pos": [0, 0, 0], "lumens": -1}), "negative"),
        ] {
            let e = lamps(&docs(serde_json::json!([bad])), None, "f").unwrap_err();
            assert!(e.starts_with("f[0]") && e.contains(says), "{e}");
        }
    }

    #[test]
    fn scenery_lights_load_by_type_and_a_bad_type_is_left_out() {
        let dir = std::env::temp_dir().join(format!("procyon-lamps-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("data")).unwrap();
        let file = r#"{"$schema": "x", "Town": [{"pos": [0, 0, 1], "lumens": 5}], "Pier": [{"lumens": 1}]}"#;
        std::fs::write(dir.join(SCENERY_LIGHTS), file).unwrap();
        let (loaded, problems) = read_scenery(&dir);
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(loaded.keys().collect::<Vec<_>>(), ["Town"]);
        assert_eq!(loaded["Town"][0].lumens, 5.0);
        assert!(problems.len() == 1 && problems[0].contains("\"Pier\"") && problems[0].contains("pos"), "{problems:?}");
    }
}
