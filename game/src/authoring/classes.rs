//! What a ship class is built from (`authoring::class_geometry`), decided where the loader decides it. Nothing is written.

use std::path::Path;

use serde_json::Value;

use crate::data::derive::Facts;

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

    /// The retail classes: the layers come from geometry.json and hold every section's layer.
    #[test]
    #[ignore = "needs imported assets"]
    fn retail_classes() {
        let root = crate::authoring::base_assets().expect("imported assets (make assets)");
        for id in crate::data::ship_ids(&root) {
            let ship = crate::authoring::read_merged(&root, &format!("ships/{id}/ship.json")).unwrap();
            let facts = class_geometry(&root, &id, &ship).unwrap_or_else(|e| panic!("{id}: {e}"));
            assert!(!facts.layers.is_empty(), "{id}: no layers");
            let sections = ship["sections"].as_object().into_iter().flatten();
            for (label, s) in sections {
                let layer = s["layer"].as_str().unwrap();
                assert!(facts.layers.iter().any(|l| l.name == layer), "{id}: section {label} names layer {layer}, not in its geometry");
            }
        }
    }
}
