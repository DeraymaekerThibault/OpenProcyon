//! What a ship class is and what it is built from (`authoring::class_role`, `authoring::class_geometry`), decided where the loader and
//! the spawner decide it. Nothing is written.

use std::path::Path;

use serde_json::Value;

use crate::data::derive::Facts;
use crate::scenario::SceneryKind;

/// What a ship class of an asset folder is ([`class_role`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClassRole {
    /// A ship: a fleet screen pick, a mission ship, a lifeboat.
    Ship,
    /// The class of a static object a map places by its `type` (`objects[].type` names the class): a base, an island, an asteroid, a
    /// wreck; or [`SceneryKind::Other`], a class with no hull model of its own that the loader draws with a scenery model, whose name
    /// the spawner does not read as an object it arms or owns.
    Scenery(SceneryKind),
}

/// What the ship class `id` of `root` (an overlay [`super::overlay_into`] built, or the imported assets) whose `ship.json` is `ship`
/// (a merged value the tool holds, saved or not; only `model`, `geometry` and `scene` are read) is.
///
/// The engine has no field that says it. The spawner and the mission setup decide what a map object of a class does by the class's
/// name ([`crate::scenario::scenery_kind`]: `Base_...`, `Island...`, `Asteroid...`, `..._Wrecked`; PROVISIONAL), so that rule comes
/// first and gives the kind. A class whose name it does not know is scenery when the loader draws it with the scenery model its `scene`
/// names because it has no `model.glb` of its own ([`super::class_models`]: `drawn` is not its own model); every other class is a ship.
/// On the retail data both rules agree: the bases, volcanoes and armed asteroids are the classes without a hull model (drawn with their
/// scenery model where the import has it), the wrecks have one. PROVISIONAL, as `scenery_kind`.
pub fn class_role(root: &Path, id: &str, ship: &Value) -> ClassRole {
    match crate::scenario::scenery_kind(id) {
        SceneryKind::Other => {
            // With no `scene` the loader's lookup gives the class's own model path, so the comparison stays the loader's.
            let own = crate::data::ship_models(root, id, ship["model"].as_str(), ship["geometry"].as_str(), None).0;
            if super::class_models(root, id, ship).drawn == own { ClassRole::Ship } else { ClassRole::Scenery(SceneryKind::Other) }
        }
        kind => ClassRole::Scenery(kind),
    }
}

/// The hit layers and model hardpoints the loader builds the ship class `id` of `root` from, for its `ship.json` value `ship` (merged,
/// saved or not; only `model`, `geometry` and `scene` are read), in the shape `data::derive::read` gives for a model:
///
/// - `layers`: the class's `geometry.json` (its own folder's, or that of the folder `geometry` names; the game's bases, islands and
///   asteroids have one), sorted by layer name, each with its box and triangles in game axes; for a class with no geometry.json, the
///   layers of the model its points come from ([`super::class_models`] `points`), in the model's order.
/// - `points`: the hardpoint nodes of that model; none when it is missing (the retail bases, whose mounts' `pos` and `rot` are written
///   in `ship.json`).
///
/// An error is the loader's: a geometry.json that is missing (and no model to derive from) or unreadable.
pub fn class_geometry(root: &Path, id: &str, ship: &Value) -> Result<Facts, String> {
    let points = super::class_models(root, id, ship).points;
    let facts = std::fs::read(root.join(&points)).ok().and_then(|b| crate::data::derive::read(&b));
    let (layers, _) = crate::data::hit_layers(root, id, ship["geometry"].as_str(), facts.as_ref(), &points)?;
    Ok(Facts { layers, points: facts.map(|f| f.points).unwrap_or_default() })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn folder(name: &str) -> std::path::PathBuf {
        let root = std::env::temp_dir().join(format!("procyon-classes-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        root
    }

    fn put(root: &Path, rel: &str, bytes: &[u8]) {
        let p = root.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, bytes).unwrap();
    }

    #[test]
    fn the_name_rule_first_then_the_model_the_class_is_drawn_with() {
        let root = folder("role");
        put(&root, "ships/Ship_A/model.glb", b"x");
        put(&root, "models/bases/BaseX.glb", b"x");
        put(&root, "models/scenery/Pillar.glb", b"x");
        let role = |id: &str, ship: Value| class_role(&root, id, &ship);
        assert_eq!(role("Ship_A", json!({"scene": "AShip"})), ClassRole::Ship);
        assert_eq!(role("Ship_A_Feather", json!({"model": "Ship_A"})), ClassRole::Ship, "a variant drawn with another folder's hull");
        assert_eq!(role("Ship_New", json!({})), ClassRole::Ship, "no model yet: still a ship");
        assert_eq!(role("Ship_New", json!({"scene": "Missing"})), ClassRole::Ship, "a scene with no model changes nothing");
        assert_eq!(role("Base_X", json!({"scene": "BaseX"})), ClassRole::Scenery(SceneryKind::Base));
        assert_eq!(role("Island_Volcano_1", json!({})), ClassRole::Scenery(SceneryKind::Island));
        assert_eq!(role("Asteroid_Large_Armed", json!({})), ClassRole::Scenery(SceneryKind::Asteroid));
        assert_eq!(role("Ship_A_Wrecked", json!({"model": "Ship_A"})), ClassRole::Scenery(SceneryKind::Wreck));
        assert_eq!(role("Pillar", json!({"scene": "Pillar"})), ClassRole::Scenery(SceneryKind::Other), "drawn with a scenery model");
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn geometry_json_layers_or_the_models() {
        let root = folder("geometry");
        let geometry = json!({"L2": {"aabb": [[0, 0, 0], [1, 1, 1]], "tris": [0, 0, 0, 1, 0, 0, 0, 1, 0]}, "L1": {"aabb": [[-1, -1, -1], [0, 0, 0]], "tris": []}});
        put(&root, "ships/Base_X/geometry.json", geometry.to_string().as_bytes());
        let facts = class_geometry(&root, "Base_X", &json!({"scene": "BaseX"})).unwrap();
        let names: Vec<&str> = facts.layers.iter().map(|l| l.name.as_str()).collect();
        assert_eq!(names, ["L1", "L2"], "sorted by name");
        assert_eq!((facts.layers[1].aabb, facts.layers[1].tris.len()), ([[0.0; 3], [1.0; 3]], 9));
        assert!(facts.points.is_empty(), "no model of its own: no hardpoint nodes");
        let shared = class_geometry(&root, "Base_X_Variant", &json!({"geometry": "Base_X"})).unwrap();
        assert_eq!(shared.layers.len(), 2, "the folder `geometry` names");
        assert!(class_geometry(&root, "Base_Y", &json!({})).err().unwrap().contains("geometry.json"), "nothing to build it from");
        put(&root, "ships/Base_Bad/geometry.json", b"{\"L\": {\"aabb\": 1}}");
        assert!(class_geometry(&root, "Base_Bad", &json!({})).is_err());
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// The retail bases, islands and asteroids: the layers come from geometry.json, and the role agrees with the scenery kind.
    #[test]
    #[ignore = "needs imported assets"]
    fn retail_classes() {
        let root = crate::authoring::base_assets().expect("imported assets (make assets)");
        let (mut ships, mut scenery) = (0, 0);
        for id in crate::data::ship_ids(&root) {
            let ship = crate::authoring::read_merged(&root, &format!("ships/{id}/ship.json")).unwrap();
            match class_role(&root, &id, &ship) {
                ClassRole::Ship => ships += 1,
                ClassRole::Scenery(kind) => {
                    assert_ne!(kind, SceneryKind::Other, "{id}: every retail scenery class has a name the spawner knows");
                    scenery += 1;
                }
            }
            let facts = class_geometry(&root, &id, &ship).unwrap_or_else(|e| panic!("{id}: {e}"));
            assert!(!facts.layers.is_empty(), "{id}: no layers");
            let sections = ship["sections"].as_object().into_iter().flatten();
            for (label, s) in sections {
                let layer = s["layer"].as_str().unwrap();
                assert!(facts.layers.iter().any(|l| l.name == layer), "{id}: section {label} names layer {layer}, not in its geometry");
            }
        }
        assert!(ships > 0 && scenery > 0);
    }
}
