//! What a ship class is and what it is built from (`authoring::class_role`, `authoring::class_geometry`), decided where the loader and
//! the spawner decide it. Nothing is written.

use std::path::Path;

use serde_json::Value;

use crate::data::derive::Facts;
use crate::scenario::{ClassKind, SceneryKind};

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

/// What a map object of the ship class `id` of `root` (an overlay [`super::overlay_into`] built, or the imported assets) is, when the
/// class's `ship.json` is `ship`: a merged value, or the file as a tool holds it, saved or not, `extends` and all. A value that
/// `extends` a class of `root` is merged over it first, by the overlay's own merge (`modding::extend`, [`super::extend`]), so the
/// answer is the one the game gives once the file is saved: the class's own `kind` / `takes_owner` / `armed`, else the class it extends,
/// else its id (`scenario::ClassKind`; the name rule is PROVISIONAL).
///
/// A merged value that has lost its `extends` gives the same answer as long as it came from the overlay's merge: the overlay's own
/// `ships/<id>/ship.json`, [`super::read_merged`] / [`super::resolve_doc`] of it, or [`super::extend`]'s result all carry the kind keys
/// the class inherits (the merge writes them, `scenario::ClassKind::fill`), so pass such a value as it is. Only a value merged some
/// other way lacks them; pass the class's own document, `extends` and all, instead.
pub fn class_kind(root: &Path, id: &str, ship: &Value) -> ClassKind {
    ClassKind::of(id, &merged_class(root, id, ship))
}

/// `ship` (the `ship.json` of class `id`) merged over the class of `root` it `extends`, as the overlay merges it; `ship` itself when it
/// extends nothing, or a class `root` has not (or the merge fails: the overlay then skips the file and reports why).
pub(super) fn merged_class<'a>(root: &Path, id: &str, ship: &'a Value) -> std::borrow::Cow<'a, Value> {
    let parent = ship["extends"].as_str().filter(|p| crate::modding::is_name(p));
    let parent = parent.and_then(|p| crate::data::try_json(&root.join("ships").join(p).join("ship.json")));
    match parent.and_then(|p| crate::modding::extend(p, ship, &format!("ships/{id}/ship.json"), Some(root)).ok()) {
        Some((merged, _)) => std::borrow::Cow::Owned(merged),
        None => std::borrow::Cow::Borrowed(ship),
    }
}

/// What the ship class `id` of `root` (an overlay [`super::overlay_into`] built, or the imported assets) whose `ship.json` is `ship`
/// (a merged value the tool holds, saved or not; `extends` is resolved as [`class_kind`] does; then only the kind keys, `model`,
/// `geometry` and `scene` are read) is.
///
/// The spawner and the mission setup decide what a map object of a class does by [`class_kind`] (the class's own `kind`, else the class
/// it extends, else its name: `Base_...`, `Island...`, `Asteroid...`, `..._Wrecked`; PROVISIONAL), so that comes first and gives the
/// kind. A class of kind `other` is scenery when the loader draws it with the scenery model its `scene` names because it has no
/// `model.glb` of its own ([`super::class_models`]: `drawn` is not its own model); every other class is a ship. On the retail data
/// both rules agree: the bases, volcanoes and armed asteroids are the classes without a hull model (drawn with their scenery model
/// where the import has it), the wrecks have one. PROVISIONAL, as the name rule.
pub fn class_role(root: &Path, id: &str, ship: &Value) -> ClassRole {
    let ship = &merged_class(root, id, ship);
    match ClassKind::of(id, ship).kind {
        SceneryKind::Other => {
            // With no `scene` the loader's lookup gives the class's own model path, so the comparison stays the loader's.
            let own = crate::data::ship_models(root, id, ship["model"].as_str(), ship["geometry"].as_str(), None).0;
            if super::class_models(root, id, ship).drawn == own { ClassRole::Ship } else { ClassRole::Scenery(SceneryKind::Other) }
        }
        kind => ClassRole::Scenery(kind),
    }
}

/// The hit layers and model hardpoints the loader builds the ship class `id` of `root` from, for its `ship.json` value `ship` (merged,
/// or with `extends`, saved or not, resolved as [`class_kind`] does; then only `model`, `geometry` and `scene` are read), in the shape `data::derive::read` gives for a model:
///
/// - `layers`: the class's `geometry.json` (its own folder's, or that of the folder `geometry` names, or, for a class that `extends`
///   another and has neither, its parent's, through the chain: the merge writes the key, [`super::extend`]; the game's bases, islands
///   and asteroids have one), sorted by layer name, each with its box and triangles in game axes; for a class with no geometry.json, the
///   layers of the model its points come from ([`super::class_models`] `points`), in the model's order.
/// - `points`: the hardpoint nodes of that model; none when it is missing (the retail bases, whose mounts' `pos` and `rot` are written
///   in `ship.json`).
///
/// An error is a [`super::Finding`] with the loader's message: a geometry.json that is missing (and no model to derive from) or
/// unreadable.
pub fn class_geometry(root: &Path, id: &str, ship: &Value) -> Result<Facts, super::Finding> {
    let ship = &merged_class(root, id, ship);
    let points = super::class_models(root, id, ship).points;
    let facts = std::fs::read(root.join(&points)).ok().and_then(|b| crate::data::derive::read(&b));
    let (layers, _) = crate::data::hit_layers(root, id, ship["geometry"].as_str(), facts.as_ref(), &points).map_err(|e| super::failure("", e))?;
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

    /// #927 and #928: a class that only `extends` an armed asteroid, under a name the name rule reads as nothing, is an owned, armed
    /// asteroid with its parent's table entries, for the loader, the overlay and the authoring calls alike (an unsaved value too); a
    /// class's own key wins over its parent, and its own table entry (a `null` one too) over the inherited one.
    #[test]
    fn a_class_that_extends_an_armed_asteroid_is_one_under_any_name() {
        let dir = folder("extends-kind");
        let (base, m, root) = (dir.join("base"), dir.join("mod"), dir.join("overlay"));
        let armed = json!({"scene": "RockArmed", "geometry": "Asteroid_Big_Armed", "guns": {"M": {"gun": "G", "arc_deg": 90, "pos": [0, 0, 0], "rot": [0, 0, 0]}}});
        put(&base, "ships/Asteroid_Big_Armed/ship.json", armed.to_string().as_bytes());
        put(&base, "ships/Asteroid_Big_Armed/geometry.json", b"{}");
        put(&base, "ships/Base_Fort/ship.json", b"{\"race\": \"Navy\"}");
        let entry = |n: i64| json!({"Asteroid_Big_Armed": n, "Rock_Mine": 7, "Rock_Null": n});
        for rel in super::super::class_tables() {
            put(&base, rel, entry(1).to_string().as_bytes());
        }
        put(&base, "data/docks.json", json!({"Asteroid_Big_Armed": [1], "Rock_Null": null}).to_string().as_bytes());
        put(&m, "ships/Rock_Gun/ship.json", b"{\"extends\": \"Asteroid_Big_Armed\"}");
        put(&m, "ships/Rock_Calm/ship.json", b"{\"extends\": \"Rock_Gun\", \"armed\": false}");
        put(&m, "ships/Rock_Mine/ship.json", b"{\"extends\": \"Asteroid_Big_Armed\"}");
        put(&m, "ships/Rock_Null/ship.json", b"{\"extends\": \"Asteroid_Big_Armed\"}");
        put(&m, "ships/Base_Fort/ship.json", b"{\"extends\": \"Base_Fort\", \"points\": 5}");
        crate::authoring::overlay_into(&base, std::slice::from_ref(&m), &root).unwrap();
        let ship = |id: &str| crate::data::try_json(&root.join(format!("ships/{id}/ship.json"))).unwrap();
        let owned_armed_rock = ClassKind { kind: SceneryKind::Asteroid, takes_owner: true, armed: true };
        assert_eq!(ClassKind::by_name("Rock_Gun"), ClassKind { kind: SceneryKind::Other, takes_owner: false, armed: false }, "the name says nothing");
        // the loader, the overlay's merged file and the authoring calls, saved and unsaved
        assert_eq!(crate::data::try_load_class_without_weapons(&root, "Rock_Gun").unwrap().kind, owned_armed_rock);
        assert_eq!(ClassKind::in_root(&root, "Rock_Gun"), owned_armed_rock);
        let unsaved = json!({"extends": "Asteroid_Big_Armed"});
        for (r, v) in [(&root, ship("Rock_Gun")), (&root, unsaved.clone()), (&base, unsaved.clone())] {
            assert_eq!(class_kind(r, "Rock_Gun", &v), owned_armed_rock, "{v}");
            assert_eq!(class_role(r, "Rock_Gun", &v), ClassRole::Scenery(SceneryKind::Asteroid), "{v}");
            assert!(super::super::is_armed(r, "Rock_Gun", Some(&v)), "the parent's guns and its armed: {v}");
        }
        // a key of the class wins over its parent, and the rest still comes down the chain
        let calm = ClassKind { armed: false, ..owned_armed_rock };
        assert_eq!(crate::data::try_load_class_without_weapons(&root, "Rock_Calm").unwrap().kind, calm);
        assert_eq!(class_kind(&root, "Rock_Calm", &json!({"extends": "Rock_Gun", "armed": false})), calm);
        assert_eq!(class_kind(&root, "Rock_Gun", &json!({"extends": "Asteroid_Big_Armed", "kind": "island"})).kind, SceneryKind::Island, "unsaved edit");
        // a class extending its own id is changed in place: no keys written, the name rule as before
        assert!(ship("Base_Fort").get("kind").is_none());
        assert_eq!(ClassKind::in_root(&root, "Base_Fort"), ClassKind::by_name("Base_Fort"));
        // the tables: inherited through the chain; an own entry, even null, stays
        for rel in super::super::class_tables() {
            let t = crate::data::try_json(&root.join(rel)).unwrap();
            let parent = &t["Asteroid_Big_Armed"];
            assert!(t["Rock_Gun"] == *parent && t["Rock_Calm"] == *parent && !parent.is_null(), "{rel}: {t}");
            assert_eq!(t["Rock_Mine"], if *rel == "data/docks.json" { json!([1]) } else { json!(7) }, "{rel}");
            assert!(t.get("Base_Fort").is_none(), "{rel}");
        }
        let docks = crate::data::try_json(&root.join("data/docks.json")).unwrap();
        assert!(docks.get("Rock_Null").is_some_and(Value::is_null), "a null entry is the class's own");
        let (types, problems) = crate::authoring::scenery_types(&root);
        assert!(problems.is_empty(), "{problems:?}");
        let gun = types.iter().find(|t| t.name == "Rock_Gun").expect("a scenery class is listed");
        assert_eq!((gun.kind, gun.takes_owner, gun.armed, gun.class_scene.as_deref()), (SceneryKind::Asteroid, true, true, Some("RockArmed")));
        assert_eq!(gun.tables, super::super::class_tables(), "every table, through extends");
        assert!(gun.has_collision && gun.has_docks && gun.has_origin && gun.uses == 0);
        assert!(types.iter().all(|t| t.name != "Base_Fort" || t.kind == SceneryKind::Base));
        // #935: the whole resolved kind, as `class_kind` gives it (the name rule for a type with no class)
        for t in &types {
            let class = crate::data::try_json(&root.join(format!("ships/{}/ship.json", t.name)));
            let kind = class.map_or_else(|| ClassKind::by_name(&t.name), |s| class_kind(&root, &t.name, &s));
            assert_eq!((t.class_kind, t.kind, t.takes_owner), (kind, kind.kind, kind.takes_owner), "{}", t.name);
        }
        assert_eq!(gun.class_kind, owned_armed_rock);
        std::fs::remove_dir_all(&dir).unwrap();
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
        assert!(class_geometry(&root, "Base_Y", &json!({})).err().unwrap().message.contains("geometry.json"), "nothing to build it from");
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
