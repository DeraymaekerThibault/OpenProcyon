//! The scenery types of an asset folder (`authoring::scenery_types`): every world object `type` the folder's files name, with what
//! the engine has for it. Read from the files the spawner reads; nothing is written.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use serde_json::Value;

use super::Finding;
use crate::scenario::{ClassKind, SceneryKind};

/// One scenery type of a folder, as [`scenery_types`] finds it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SceneryType {
    /// The `type` of a map object (`objects[].type`), which keys the per-type tables.
    pub name: String,
    /// What the type is: its ship class's kind (`kind`, else the class it extends, else its name), or for a type with no class its
    /// name (`scenario::ClassKind`; the name rule is PROVISIONAL).
    pub kind: SceneryKind,
    /// Whether an object of this type gets an owner from its `player` (`scenario::ClassKind`, as `kind`).
    pub takes_owner: bool,
    /// The type's whole resolved kind, `kind` and `takes_owner` above included: [`super::class_kind`] of its class, or for a type with
    /// no class its name ([`ClassKind::by_name`]). Its `armed` says only that the class is an armed kind; [`SceneryType::armed`] also
    /// needs guns.
    pub class_kind: ClassKind,
    /// Every `scene` (the model, `models/<scene>.glb`) the maps of the folder pair with this type, sorted; the type itself names no
    /// model, so a type no map uses has none.
    pub scenes: Vec<String>,
    /// The `scene` of the type's ship class (`ships/<type>/ship.json`): the scenery model the class is drawn with when it has no
    /// `model.glb` of its own, and the one a new map object of the type can name. `None` with no class or no `scene`.
    pub class_scene: Option<String>,
    /// Objects of this type in all the folder's maps.
    pub uses: usize,
    /// The type is a key of `data/collision.json`: ships and shells hit it.
    pub has_collision: bool,
    /// The type is a key of `data/docks.json`: ships can dock at it.
    pub has_docks: bool,
    /// The type is a key of `data/scenery.json`: its scene origin is known (`scenario::scenery_transform`).
    pub has_origin: bool,
    /// Every table of [`super::class_tables`] the type is a key of, in that list's order (entries a class inherits through `extends`
    /// included: the overlay writes them).
    pub tables: Vec<&'static str>,
    /// A ship class of this name exists (`ships/<type>/ship.json`) and has guns, and the class is armed (`scenario::ClassKind`):
    /// objects of it fire, take damage and (but for islands) can be boarded.
    pub armed: bool,
}

/// Whether map objects of the scenery type `ty` of `root` are armed ([`SceneryType::armed`]) when its ship class `ships/<ty>/ship.json`
/// is `class` (a value the tool holds, saved or not, `extends` and all: resolved as [`super::class_kind`] does; `None`: there is no
/// such class): the class is armed (its `armed`, else the class it extends, else its name) and has guns. Armed objects fire, take
/// damage and (but for islands) can be boarded.
pub fn is_armed(root: &Path, ty: &str, class: Option<&Value>) -> bool {
    class.map(|c| super::classes::merged_class(root, ty, c)).is_some_and(|c| ClassKind::of(ty, &c).armed && c["guns"].as_object().is_some_and(|g| !g.is_empty()))
}

/// The scenery types of `root` (an overlay [`super::overlay_into`] built, or the imported assets), sorted by name: every `type` of
/// the `objects` of its `maps/<id>/map.json` files, every key of the tables of [`super::class_tables`], and every ship class that is
/// scenery ([`super::class_role`]), so a new class can be placed on a map before any map or table names it. With the list, a
/// [`Finding`] for each of those files that is there but does not read (its types are missing from the list); a missing folder or
/// file only makes the list shorter.
pub fn scenery_types(root: &Path) -> (Vec<SceneryType>, Vec<Finding>) {
    let mut problems = vec![];
    let mut read = |rel: &str| {
        super::read_present(root, rel).unwrap_or_else(|f| {
            problems.push(f);
            None
        })
    };
    let mut table = |rel: &str| -> BTreeSet<String> {
        read(rel).and_then(|v| v.as_object().map(|o| o.iter().filter(|(k, v)| *k != "$schema" && !v.is_null()).map(|(k, _)| k.clone()).collect())).unwrap_or_default()
    };
    let tables: Vec<(&'static str, BTreeSet<String>)> = super::class_tables().iter().map(|rel| (*rel, table(rel))).collect();
    let mut found: BTreeMap<String, (BTreeSet<String>, usize)> = BTreeMap::new();
    let mut maps: Vec<String> =
        std::fs::read_dir(root.join("maps")).into_iter().flatten().flatten().filter_map(|e| Some(format!("maps/{}/map.json", e.file_name().to_str()?))).collect();
    maps.sort();
    for map in maps {
        let Some(map) = read(&map) else { continue };
        for o in map["objects"].as_array().into_iter().flatten() {
            let Some(ty) = o["type"].as_str().filter(|t| !t.is_empty()) else { continue };
            let entry = found.entry(ty.to_string()).or_default();
            entry.1 += 1;
            if let Some(scene) = o["scene"].as_str().filter(|s| !s.is_empty()) {
                entry.0.insert(scene.to_string());
            }
        }
    }
    for (_, keys) in &tables {
        for name in keys {
            found.entry(name.clone()).or_default();
        }
    }
    let mut classes: BTreeMap<String, Value> = BTreeMap::new();
    for id in crate::data::ship_ids(root).into_iter().filter(|id| crate::modding::is_name(id)) {
        if let Some(ship) = read(&format!("ships/{id}/ship.json")) {
            classes.insert(id, ship);
        }
    }
    for (id, ship) in &classes {
        if matches!(super::class_role(root, id, ship), super::ClassRole::Scenery(_)) {
            found.entry(id.clone()).or_default();
        }
    }
    // A type spelled in another case than its class folder still finds it where the file system ignores case, as before.
    let class = |name: &str| {
        classes.get(name).cloned().or_else(|| crate::modding::is_name(name).then(|| super::read_present(root, &format!("ships/{name}/ship.json")).ok().flatten()).flatten())
    };
    let has = |rel: &str, name: &str| tables.iter().any(|(r, keys)| *r == rel && keys.contains(name));
    let list = found
        .into_iter()
        .map(|(name, (scenes, uses))| {
            // `extends` resolved once, as `class_role` and `is_armed` resolve it (a root whose files are not merged yet).
            let ship = class(&name).map(|s| super::classes::merged_class(root, &name, &s).into_owned());
            let kind = ship.as_ref().map_or_else(|| ClassKind::by_name(&name), |s| ClassKind::of(&name, s));
            SceneryType {
                kind: kind.kind,
                takes_owner: kind.takes_owner,
                class_kind: kind,
                scenes: scenes.into_iter().collect(),
                class_scene: ship.as_ref().and_then(|s| s["scene"].as_str()).filter(|s| !s.is_empty()).map(String::from),
                uses,
                has_collision: has("data/collision.json", &name),
                has_docks: has("data/docks.json", &name),
                has_origin: has("data/scenery.json", &name),
                tables: tables.iter().filter(|(_, keys)| keys.contains(&name)).map(|(rel, _)| *rel).collect(),
                armed: is_armed(root, &name, ship.as_ref()),
                name,
            }
        })
        .collect();
    (list, problems)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn types_come_from_the_maps_and_the_per_type_tables() {
        let root = std::env::temp_dir().join(format!("procyon-scenery-types-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let put = |rel: &str, v: Value| {
            let p = root.join(rel);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, v.to_string()).unwrap();
        };
        put("maps/a/map.json", json!({"objects": [{"type": "Rock_A", "scene": "scenery/rock_a"}, {"type": "Rock_A", "scene": "scenery/rock_b"}, {"type": "Base_Tower"}]}));
        put("maps/b/map.json", json!({"objects": [{"type": "Rock_A", "scene": "scenery/rock_a"}]}));
        put("data/collision.json", json!({"$schema": "x", "Rock_A": {}, "Island_Lone": {}}));
        put("data/docks.json", json!({"Base_Tower": []}));
        put("data/scenery.json", json!({"Rock_A": {"scene_origin": [0, 0, 1]}}));
        put("ships/Base_Tower/ship.json", json!({"guns": {"M": {"gun": "G", "arc_deg": 90}}}));
        let (types, problems) = scenery_types(&root);
        assert!(problems.is_empty(), "{problems:?}");
        let names: Vec<&str> = types.iter().map(|t| t.name.as_str()).collect();
        assert_eq!(names, ["Base_Tower", "Island_Lone", "Rock_A"]);
        let rock = &types[2];
        assert_eq!(
            (rock.scenes.as_slice(), rock.uses, rock.has_collision, rock.has_docks, rock.has_origin),
            (&["scenery/rock_a".to_string(), "scenery/rock_b".to_string()][..], 3, true, false, true)
        );
        assert_eq!((rock.kind, rock.takes_owner, rock.armed), (SceneryKind::Other, false, false));
        let base = &types[0];
        assert_eq!((base.kind, base.takes_owner, base.armed, base.has_docks, base.uses), (SceneryKind::Base, true, true, true, 1));
        assert_eq!((types[1].kind, types[1].uses, types[1].scenes.len()), (SceneryKind::Island, 0, 0));
        // a file that is there but does not read is reported, and the rest is still listed (#931)
        std::fs::write(root.join("maps/b/map.json"), "{ not json").unwrap();
        std::fs::write(root.join("data/docks.json"), "[").unwrap();
        put("ships/Rock_Bad/ship.json", json!({}));
        std::fs::write(root.join("ships/Rock_Bad/ship.json"), "nope").unwrap();
        let (types, problems) = scenery_types(&root);
        let files: Vec<&str> = problems.iter().map(|f| f.file.as_str()).collect();
        assert_eq!(files, ["data/docks.json", "maps/b/map.json", "ships/Rock_Bad/ship.json"]);
        assert!(problems.iter().all(|f| f.level == crate::rules::check::Level::Error && !f.message.is_empty()), "{problems:?}");
        let rock = types.iter().find(|t| t.name == "Rock_A").unwrap();
        assert_eq!((rock.uses, rock.has_docks), (2, false), "map b and the docks table are left out");
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn armed_needs_an_armable_type_and_a_class_with_guns() {
        let guns = json!({"guns": {"M": {"gun": "G"}}});
        let root = Path::new("no-such-folder");
        let is_armed = |ty: &str, class: Option<&Value>| is_armed(root, ty, class);
        assert!(is_armed("Base_Tower", Some(&guns)) && is_armed("Asteroid_Big_Armed", Some(&guns)));
        assert!(!is_armed("Base_Tower", None) && !is_armed("Base_Tower", Some(&json!({"guns": {}}))) && !is_armed("Base_Tower", Some(&json!({}))));
        assert!(!is_armed("Rock_A", Some(&guns)), "a type the spawner never arms");
    }
}
