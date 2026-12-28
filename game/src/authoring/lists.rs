//! The lists and small rules a tool would otherwise copy from the engine (#931): which guns a bank can swap to, the skies and models
//! a map can name, a new dock point's label, the `rot` of a rotation, and the ids a field marked `x-ref` may name ([`ref_ids`]).
//! Each answers with the code the game runs.

use std::path::Path;

use bevy::math::{Mat3, Quat, Vec3};
use serde_json::Value;

/// The guns of `guns` (the whole `data/weapons/guns.json` as the game reads it: [`super::read_resolved`]) the Arms screen offers in
/// place of the stock gun `stock` on a ship of race `race` (`ship.json` `race`), in table order, the stock gun included: the guns
/// that pass `crew_arms::swaps_for` (the same `Mount Type`, the stock one not fixed; not point defence; not excluded for the race;
/// with no mount type, the same name once a `_Light`, `_Med`, `_Medium` or `_Heavy` ending is dropped, PROVISIONAL), what the skirmish
/// Arms screen lists (a gun without a `Victory Point Cost` costs nothing there). The campaign's screen lists only guns with a price,
/// and of those only the ones its run has unlocked. Empty when `stock` is not in the table or cannot be swapped; an entry the loader
/// cannot read is left out.
pub fn swap_candidates(guns: &Value, stock: &str, race: &str) -> Vec<String> {
    let def = |name: &str, v: &Value| crate::data::gun_from_value(name, v.clone()).ok();
    let Some(s) = guns.get(stock).and_then(|v| def(stock, v)) else { return vec![] };
    let entries = guns.as_object().into_iter().flatten().filter(|(k, _)| !k.starts_with('$'));
    entries
        .filter_map(|(name, v)| Some((name, def(name, v)?)))
        .filter(|(name, g)| crate::crew_arms::swaps_for((stock, &s), (name, g), race))
        .map(|(name, _)| name.clone())
        .collect()
}

/// The skies of `root` (an overlay, or the imported assets) a map's `sky` can name, sorted: the sky models under `models/sky/` (any
/// depth: the battle finds `<sky>.glb` by its file name, `data::AssetIndex`) and the baked cubes a mod adds, `models/sky/<sky>_cube.png`.
/// A name with `_Layer` in it is left out: [`map_sky`] cuts it there, so the battle would look for another sky.
pub fn skies(root: &Path) -> Vec<String> {
    let models =
        crate::data::AssetIndex::scan_models(root).into_iter().filter(|(_, path)| path.starts_with("models/sky/")).filter_map(|(f, _)| f.strip_suffix(".glb").map(String::from));
    let cubes =
        std::fs::read_dir(root.join("models/sky")).into_iter().flatten().flatten().filter_map(|e| e.file_name().into_string().ok()?.strip_suffix("_cube.png").map(String::from));
    let mut out: Vec<String> = models.chain(cubes).filter(|s| !s.contains("_Layer")).collect();
    out.sort();
    out.dedup();
    out
}

/// The sky a battle on the map `map` (its `map.json`) draws: its `sky` without the retail `_LayerN` ending (everything from the last
/// `_Layer` on is dropped: `skybox_05_Layer1` is `skybox_05`), `skybox_07` when it names none.
pub fn map_sky(map: &Value) -> String {
    crate::scenario::map_sky(Some(map))
}

/// Every model of `root` a map object's `scene` (or another field of kind `model`) can name, as `(name, path)` sorted by name: the
/// file name without `.glb` and its path below `root`. The game finds a model by its file name anywhere under `models/`
/// (`data::AssetIndex`); the importer sorts them into `models/<category>/` (`scenery`, `bases`, `ships`, `sky`, ...).
pub fn scene_models(root: &Path) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> =
        crate::data::AssetIndex::scan_models(root).into_iter().filter_map(|(file, path)| Some((file.strip_suffix(".glb")?.to_string(), path))).collect();
    out.sort();
    out
}

/// The models of [`scene_models`] that can become a new scenery type of their own name (a map object's `type` and `scene` both the
/// model's name), as `(name, path)` sorted by name: every model but the ones the battle draws as something else (skies, HUD markers,
/// guns, ship and base debris, the parts of guns, shells and effects; `data::scenery_model`, PROVISIONAL).
pub fn scenery_models(root: &Path) -> Vec<(String, String)> {
    scene_models(root).into_iter().filter(|(_, path)| crate::data::scenery_model(path)).collect()
}

/// The number of a dock point's `label` (`DockPoint3` is 3; 0 when it has none), which picks the base's crane clip.
pub use crate::docking::dock_number;

/// The label for a new dock point of the scenery type `ty` in `docks` (the parsed `data/docks.json`): `DockPoint<n>`, `n` one more
/// than the highest [`dock_number`] the type's points have, so a new point gets a crane clip of its own.
pub fn next_dock_label(docks: &Value, ty: &str) -> String {
    let labels = docks[ty]["points"].as_array().into_iter().flatten().filter_map(|p| p["label"].as_str());
    format!("DockPoint{}", labels.map(dock_number).max().unwrap_or(0).saturating_add(1))
}

/// The inverse of [`super::game_rotation`]: the nine numbers of a map object's `rot` that give `rotation` (Bevy axes). They are the
/// columns of the rotation in game axes, so `rot[0..3]` is the object's right (starboard) axis, `rot[3..6]` its forward axis and
/// `rot[6..9]` its up axis, each in game axes.
pub fn game_rot(rotation: Quat) -> [f64; 9] {
    let c = Mat3::from_cols(Vec3::X, Vec3::NEG_Z, Vec3::Y);
    let game = c.transpose() * Mat3::from_quat(rotation) * c;
    let [a, b, d] = [game.x_axis, game.y_axis, game.z_axis].map(|v| v.to_array().map(f64::from));
    [a[0], a[1], a[2], b[0], b[1], b[2], d[0], d[1], d[2]]
}

/// The ids a field marked `"x-ref": kind` may name in `root` (an overlay, or the imported assets), sorted: what a picker offers.
/// `None` for the kinds that are not a list of a folder: `race` and `fleet_type` (fixed names and numbers: [`super::Race`]), `team`
/// (the map's own `teams`), and `message`, `speech` and `ship_name` (the entries of the mission's own `media.json`); and for a kind not
/// in [`super::REF_KINDS`]. Per kind:
///
/// - `ship_class`: [`super::ship_classes`]; `scenery_type`: [`super::scenery_types`]; `map`: the folders of `maps/`;
/// - `gun` / `bullet`: the entries of `data/weapons/guns.json` / `bullets.json`;
/// - `effect`: `fx/<name>.json`; `sound`: the sound index's names (lower case, as the game looks them up);
/// - `model`: [`scene_models`]' names, without `.glb` (a field whose values end in `.glb`, docs/data-format.md, writes the extension);
/// - `sky`: [`skies`]; `sprite`: the folders of `hud/sprites/`; `ship_icon`: those named `ShipBar_ShipIcon_<art>`, whole;
/// - `string_id`: the keys of `menu/strings.json`.
///
/// With the ids, a [`super::Finding`] for each file that is there but does not read (`guns.json` that does not parse, say): its ids
/// are missing. A missing file or folder lists nothing and is no error.
pub fn ref_ids(root: &Path, kind: &str) -> Option<(Vec<String>, Vec<super::Finding>)> {
    let mut problems = vec![];
    let mut keys = |rel: &str| -> Vec<String> {
        let doc = match root.join(rel).is_file().then(|| super::read_resolved(root, rel)) {
            Some(Ok(doc)) => doc,
            Some(Err(f)) => {
                problems.push(f);
                Value::Null
            }
            None => Value::Null,
        };
        doc.as_object().into_iter().flatten().map(|(k, _)| k.clone()).filter(|k| !k.starts_with('$')).collect()
    };
    let entries = |rel: &str| -> Vec<String> { std::fs::read_dir(root.join(rel)).into_iter().flatten().flatten().filter_map(|e| e.file_name().into_string().ok()).collect() };
    let folders = |rel: &str| -> Vec<String> {
        std::fs::read_dir(root.join(rel)).into_iter().flatten().flatten().filter(|e| e.path().is_dir()).filter_map(|e| e.file_name().into_string().ok()).collect()
    };
    let mut out = match kind {
        "ship_class" => super::ship_classes(root),
        "scenery_type" => {
            let (types, found) = super::scenery_types(root);
            problems.extend(found);
            types.into_iter().map(|t| t.name).collect()
        }
        "map" => folders("maps"),
        "gun" => keys("data/weapons/guns.json"),
        "bullet" => keys("data/weapons/bullets.json"),
        "effect" => entries("fx").into_iter().filter_map(|f| f.strip_suffix(".json").map(String::from)).collect(),
        "sound" => crate::data::AssetIndex::scan_sounds(root).into_keys().collect(),
        "model" => scene_models(root).into_iter().map(|(name, _)| name).collect(),
        "sky" => skies(root),
        "sprite" => folders("hud/sprites"),
        "ship_icon" => folders("hud/sprites").into_iter().filter(|f| f.starts_with("ShipBar_ShipIcon_")).collect(),
        "string_id" => keys("menu/strings.json"),
        _ => return None,
    };
    out.sort();
    out.dedup();
    Some((out, problems))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn swap_candidates_are_the_arms_screens_rule() {
        // each entry over the keys the loader needs of a gun
        let full = json!({"MuzzleSpeed": 1, "TimeBetweenBursts": 1, "BulletsPerBurst": 1, "DuringBurstReloadTime": 1, "EffectiveRange_Range": 100, "LongRange_Range": 1,
            "MaximumRange_Range": 1, "EffectiveRange_AccuracyDeviation": 1, "LongRange_AccuracyDeviation": 1, "MaximumRange_AccuracyDeviation": 1, "BulletAffectedByGravity": false,
            "BulletTypeName_Primary": "B", "visual": {"pivot": [0, 0, 0], "muzzles": [[0, 0, 0]]}, "HorizontalRotationSpeed": 1, "VerticalRotationSpeed": 1, "VerticalMinAngle": 0,
            "VerticalMaxAngle": 1});
        let mut guns = json!({
            "$schema": "x",
            "Gun_Cannon_Light": {"Mount Type": "Light Mount", "Victory Point Cost": 5},
            "Gun_Fire_Light": {"Mount Type": "Light  Mount", "Victory Point Cost": 7},
            "Gun_Free_Light": {"Mount Type": "Light Mount"},
            "Gun_Pirate_Light": {"Mount Type": "Light Mount", "Victory Point Cost": 7, "Exclusion Race": "Navy"},
            "Gun_Heavy": {"Mount Type": "Heavy Mount", "Victory Point Cost": 9},
            "Gun_PD": {"Mount Type": "Light Mount", "Victory Point Cost": 3, "Is PointDefense Gun": true},
            "Gun_Torpedo": {"Mount Type": "Non-Selectable Torpedo", "Victory Point Cost": 3},
            "Gun_Old_Med": {"Victory Point Cost": 2},
            "Gun_Old_Heavy": {"Victory Point Cost": 4},
            "Gun_Broken_Light": {"Mount Type": "Light Mount", "Victory Point Cost": 1, "MuzzleSpeed": "fast"},
        });
        for (_, g) in guns.as_object_mut().unwrap().iter_mut().filter(|(k, _)| !k.starts_with('$')) {
            let mut entry = full.clone();
            entry.as_object_mut().unwrap().extend(g.as_object().unwrap().clone());
            *g = entry;
        }
        assert_eq!(swap_candidates(&guns, "Gun_Cannon_Light", "Navy"), ["Gun_Cannon_Light", "Gun_Fire_Light", "Gun_Free_Light"], "priced or not");
        assert_eq!(swap_candidates(&guns, "Gun_Cannon_Light", "Pirate"), ["Gun_Cannon_Light", "Gun_Fire_Light", "Gun_Free_Light", "Gun_Pirate_Light"]);
        assert!(swap_candidates(&guns, "Gun_Torpedo", "Navy").is_empty(), "a fixed mount cannot be swapped");
        assert!(swap_candidates(&guns, "Gun_PD", "Navy").is_empty(), "point defence is not on the Arms screen");
        assert_eq!(swap_candidates(&guns, "Gun_Old_Med", "Navy"), ["Gun_Old_Med", "Gun_Old_Heavy"], "no mount type: the name family");
        assert!(swap_candidates(&guns, "Nowhere", "Navy").is_empty());
        assert!(!swap_candidates(&guns, "Gun_Cannon_Light", "Navy").contains(&"Gun_Broken_Light".to_string()), "an entry the loader refuses");
    }

    #[test]
    fn skies_models_and_ids_come_from_the_folders() {
        let root = std::env::temp_dir().join(format!("procyon-lists-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let put = |rel: &str, text: &str| {
            let p = root.join(rel);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, text).unwrap();
        };
        put("models/sky/skybox_05.glb", "x");
        put("models/sky/skybox_05_cube.png", "x");
        put("models/sky/mine_cube.png", "x");
        put("models/sky/notes.txt", "x");
        put("models/sky/mod/nebula.glb", "x");
        put("models/sky/skybox_09_Layer1.glb", "x");
        put("models/scenery/Rock.glb", "x");
        put("models/bases/BaseFort.glb", "x");
        put("fx/Smoke.json", "{}");
        put("hud/sprites/ShipBar_ShipIcon_Cutter/NoCursor.png", "x");
        put("hud/sprites/Face_Jim/NoCursor.png", "x");
        put("menu/strings.json", r#"{"IDGS_A": "a", "MOD_X_B": "b"}"#);
        put("data/weapons/guns.json", r#"{"$schema": "x", "G": {}, "H": {"extends": "G"}}"#);
        put("sound/ui/Click.ogg", "x");
        put("maps/red/map.json", "{}");
        assert_eq!(skies(&root), ["mine", "nebula", "skybox_05"]);
        assert_eq!(map_sky(&json!({"sky": "skybox_05_Layer1"})), "skybox_05");
        assert_eq!(map_sky(&json!({})), "skybox_07");
        assert_eq!(
            scene_models(&root),
            [
                ("BaseFort".to_string(), "models/bases/BaseFort.glb".to_string()),
                ("Rock".into(), "models/scenery/Rock.glb".into()),
                ("nebula".into(), "models/sky/mod/nebula.glb".into()),
                ("skybox_05".into(), "models/sky/skybox_05.glb".into()),
                ("skybox_09_Layer1".into(), "models/sky/skybox_09_Layer1.glb".into())
            ]
        );
        // what can become a scenery type of its own: not the skies, HUD markers, guns, debris or `_Layer` parts (#1042)
        for rel in [
            "models/ui/MARKER.glb",
            "models/weapons/gun_X.glb",
            "models/debris/Mast.glb",
            "models/mymod/Shell_Layer1.glb",
            "models/bases/BaseFortBroken1.glb",
            "models/mymod/Tower.glb",
        ] {
            put(rel, "x");
        }
        let names = |list: Vec<(String, String)>| list.into_iter().map(|(name, _)| name).collect::<Vec<_>>();
        assert_eq!(names(scenery_models(&root)), ["BaseFort", "Rock", "Tower"]);
        assert_eq!(scene_models(&root).len(), 11, "scene_models still lists every model");
        let ids = |kind: &str| {
            let (ids, problems) = ref_ids(&root, kind).unwrap();
            assert!(problems.is_empty(), "{kind}: {problems:?}");
            ids
        };
        assert_eq!(ids("gun"), ["G", "H"]);
        assert_eq!(ids("effect"), ["Smoke"]);
        assert_eq!(ids("sprite"), ["Face_Jim", "ShipBar_ShipIcon_Cutter"]);
        assert_eq!(ids("ship_icon"), ["ShipBar_ShipIcon_Cutter"]);
        assert_eq!(ids("string_id"), ["IDGS_A", "MOD_X_B"]);
        assert_eq!(ids("sound"), ["click"]);
        assert_eq!(ids("map"), ["red"]);
        assert_eq!(ids("sky"), ["mine", "nebula", "skybox_05"]);
        assert!(ids("bullet").is_empty() && ids("ship_class").is_empty());
        // a file that is there but does not read is reported; a missing one is not (#931)
        put("data/weapons/guns.json", "broken: no JSON");
        let (guns, problems) = ref_ids(&root, "gun").unwrap();
        assert!(guns.is_empty() && problems.len() == 1 && problems[0].file == "data/weapons/guns.json", "{problems:?}");
        assert!(ref_ids(&root, "bullet").unwrap().1.is_empty(), "no bullets.json: nothing to report");
        for kind in ["race", "fleet_type", "team", "message", "speech", "ship_name", "nonsense"] {
            assert_eq!(ref_ids(&root, kind), None, "{kind}");
        }
        for kind in super::super::REF_KINDS {
            assert!(ref_ids(&root, kind).is_some() || ["race", "fleet_type", "team", "message", "speech", "ship_name"].contains(&kind), "{kind}");
        }
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// The retail import: every model the maps place as a scene can become a scenery type, and every model listed draws as one: a
    /// glTF whose scene 0 (what the spawner loads) reaches a mesh, and whose triangles make a collision entry (#1042).
    #[test]
    #[ignore = "needs imported assets"]
    fn retail_scenery_models() {
        let root = crate::authoring::base_assets().expect("imported assets (make assets)");
        let listed = scenery_models(&root);
        assert!(!listed.is_empty() && listed.len() < scene_models(&root).len());
        for entry in std::fs::read_dir(root.join("maps")).unwrap().flatten() {
            let map = crate::data::try_json(&entry.path().join("map.json")).unwrap_or_default();
            for scene in map["objects"].as_array().into_iter().flatten().filter_map(|o| o["scene"].as_str()) {
                assert!(listed.iter().any(|(name, _)| name == scene), "{:?}: the scene {scene} is not listed", entry.file_name());
            }
        }
        for (name, path) in &listed {
            let bytes = std::fs::read(root.join(path)).unwrap();
            let (doc, _) = crate::data::glb_json(&bytes).unwrap_or_else(|| panic!("{name}: no glTF"));
            let nodes = &doc["nodes"];
            let roots = doc["scenes"][0]["nodes"].as_array().unwrap_or_else(|| panic!("{name}: no scene 0"));
            let mut stack: Vec<u64> = roots.iter().filter_map(Value::as_u64).collect();
            let (mut mesh, mut seen) = (false, std::collections::HashSet::new());
            while let Some(n) = stack.pop() {
                let node = nodes.get(n as usize).unwrap_or_else(|| panic!("{name}: node {n} is not there"));
                if seen.insert(n) {
                    mesh |= node.get("mesh").is_some();
                    stack.extend(node["children"].as_array().into_iter().flatten().filter_map(Value::as_u64));
                }
            }
            assert!(mesh, "{name}: scene 0 draws no mesh");
            super::super::scenery_collision(&bytes).unwrap_or_else(|e| panic!("{name}: {}", e.message));
        }
    }

    #[test]
    fn dock_labels_continue_the_count() {
        assert_eq!(next_dock_label(&Value::Null, "T"), "DockPoint1");
        assert_eq!(next_dock_label(&json!({"T": {"points": [{"label": "DockPoint1"}, {"label": "Berth7"}, {}]}}), "T"), "DockPoint8");
        assert_eq!((dock_number("DockPoint3"), dock_number("Dock"), dock_number("")), (3, 0, 0));
        assert_eq!(next_dock_label(&json!({"T": {"points": [{"label": "DockPoint4294967295"}]}}), "T"), "DockPoint4294967295", "no overflow");
    }

    #[test]
    fn game_rot_is_the_inverse_of_game_rotation() {
        let identity = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];
        assert_eq!(game_rot(super::super::game_rotation(&json!(identity))), identity);
        for rot in [[0.0, 1.0, 0.0, -1.0, 0.0, 0.0, 0.0, 0.0, 1.0], [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, -1.0, 0.0]] {
            let q = super::super::game_rotation(&json!(rot));
            let back = game_rot(q);
            for k in 0..9 {
                assert!((back[k] - rot[k]).abs() < 1e-6, "{rot:?} -> {back:?}");
            }
        }
        // forward in the file is the object's +y; a quarter turn to starboard faces +x (Bevy +x)
        let q = super::super::game_rotation(&json!([0.0, -1.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0]));
        assert!((q * Vec3::NEG_Z - Vec3::X).length() < 1e-6);
    }
}
