//! The scenery types of an asset folder (`authoring::scenery_types`): every world object `type` the folder's files name, with what
//! the engine has for it. Read from the files the spawner reads; nothing is written.

use std::collections::BTreeMap;
use std::path::Path;

use crate::scenario::SceneryKind;

/// One scenery type of a folder, as [`scenery_types`] finds it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SceneryType {
    /// The `type` of a map object (`objects[].type`), which keys the per-type tables.
    pub name: String,
    /// What the type is, from its name (`scenario::scenery_kind`, PROVISIONAL).
    pub kind: SceneryKind,
    /// Whether an object of this type gets an owner from its `player` (`scenario::takes_owner`).
    pub takes_owner: bool,
    /// Every `scene` (the model, `models/<scene>.glb`) the maps of the folder pair with this type, sorted; the type itself names no
    /// model, so a type no map uses has none.
    pub scenes: Vec<String>,
    /// Objects of this type in all the folder's maps.
    pub uses: usize,
    /// The type is a key of `data/collision.json`: ships and shells hit it.
    pub has_collision: bool,
    /// The type is a key of `data/docks.json`: ships can dock at it.
    pub has_docks: bool,
    /// The type is a key of `data/scenery.json`: its scene origin is known (`scenario::scenery_transform`).
    pub has_origin: bool,
    /// A ship class of this name exists (`ships/<type>/ship.json`) and has guns, and the type is one the spawner arms
    /// (`scenario::may_be_armed`): objects of it fire, take damage and (but for islands) can be boarded.
    pub armed: bool,
}

/// Whether map objects of the scenery type `ty` are armed ([`SceneryType::armed`]) when its ship class `ships/<ty>/ship.json` is
/// `class` (a value the tool holds, saved or not; `None`: there is no such class): the type is one the spawner arms
/// (`scenario::may_be_armed`) and the class has guns. Armed objects fire, take damage and (but for islands) can be boarded.
pub fn is_armed(ty: &str, class: Option<&serde_json::Value>) -> bool {
    crate::scenario::may_be_armed(ty) && class.is_some_and(|c| c["guns"].as_object().is_some_and(|g| !g.is_empty()))
}

/// The scenery types of `root` (an overlay [`super::overlay_into`] built, or the imported assets), sorted by name: every `type` of
/// the `objects` of its `maps/<id>/map.json` files and every key of `data/collision.json`, `data/docks.json` and
/// `data/scenery.json`. A missing folder or file only makes the list shorter.
pub fn scenery_types(root: &Path) -> Vec<SceneryType> {
    let table = |rel: &str| {
        crate::data::try_json(&root.join(rel)).and_then(|v| v.as_object().map(|o| o.keys().filter(|k| *k != "$schema").cloned().collect::<Vec<_>>())).unwrap_or_default()
    };
    let (collision, docks, origins) = (table("data/collision.json"), table("data/docks.json"), table("data/scenery.json"));
    let mut found: BTreeMap<String, (std::collections::BTreeSet<String>, usize)> = BTreeMap::new();
    let mut maps: Vec<_> = std::fs::read_dir(root.join("maps")).into_iter().flatten().flatten().map(|e| e.path().join("map.json")).filter(|p| p.is_file()).collect();
    maps.sort();
    for map in maps {
        let Some(map) = crate::data::try_json(&map) else { continue };
        for o in map["objects"].as_array().into_iter().flatten() {
            let Some(ty) = o["type"].as_str().filter(|t| !t.is_empty()) else { continue };
            let entry = found.entry(ty.to_string()).or_default();
            entry.1 += 1;
            if let Some(scene) = o["scene"].as_str().filter(|s| !s.is_empty()) {
                entry.0.insert(scene.to_string());
            }
        }
    }
    for name in collision.iter().chain(&docks).chain(&origins) {
        found.entry(name.clone()).or_default();
    }
    found
        .into_iter()
        .map(|(name, (scenes, uses))| {
            let armed = is_armed(&name, crate::data::try_json(&root.join("ships").join(&name).join("ship.json")).as_ref());
            SceneryType {
                kind: crate::scenario::scenery_kind(&name),
                takes_owner: crate::scenario::takes_owner(&name),
                scenes: scenes.into_iter().collect(),
                uses,
                has_collision: collision.contains(&name),
                has_docks: docks.contains(&name),
                has_origin: origins.contains(&name),
                armed,
                name,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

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
        let types = scenery_types(&root);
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
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn armed_needs_an_armable_type_and_a_class_with_guns() {
        let guns = json!({"guns": {"M": {"gun": "G"}}});
        assert!(is_armed("Base_Tower", Some(&guns)) && is_armed("Asteroid_Big_Armed", Some(&guns)));
        assert!(!is_armed("Base_Tower", None) && !is_armed("Base_Tower", Some(&json!({"guns": {}}))) && !is_armed("Base_Tower", Some(&json!({}))));
        assert!(!is_armed("Rock_A", Some(&guns)), "a type the spawner never arms");
    }
}
