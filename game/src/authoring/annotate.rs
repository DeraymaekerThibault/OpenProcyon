//! The `x-origin` and `x-default-from` annotations of the published ship, gun and bullet schemas (`authoring::schemas`).
//!
//! - `x-origin`: `"retail"` (the original has the value; the importer writes it) or `"engine"` (an extension for mods; the keys of
//!   `ENGINE_SHIP_KEYS` / `ENGINE_GUN_KEYS`, plus `$schema` and `set`, which are no data of the game).
//! - `x-required-new` (guns and bullets: set in `authoring::schemas`, on the entry; the ship: here, on the schema's root, from
//!   `SHIP_REQUIRED_NEW`, PROVISIONAL): the fields a NEW entry must set.
//! - `x-default-from`: where the engine takes the value when the file leaves the key out, from the `SHIP_FILLS` table next to the
//!   ship loader (`data/ships.rs`): `model`, `race_and_size`, `navy_cutter`, `hull`, `weapon_panel`, `ship_id`; and from the
//!   `GUN_FILLS` table next to the gun loader (`data/weapons.rs`): `bullet`. A key so marked drops the `"default": null` schemars
//!   writes for an optional field: the value is not null, it comes from that source.
use serde_json::Value;

use crate::data::{ENGINE_GUN_KEYS, ENGINE_SHIP_KEYS, Fill, GUN_FILLS, SHIP_FILLS, SHIP_REQUIRED_NEW};

/// Ship keys the schema lists that are not game data: the editor hint and the overlay merge's `set`.
const FILE_ONLY: [&str; 2] = ["$schema", "set"];

fn origin(engine: bool) -> Value {
    Value::from(if engine { "engine" } else { "retail" })
}

/// The `#/$defs/<name>` a property's schema points to, wherever the reference sits in it (`anyOf`, `items`, `additionalProperties`).
pub(super) fn def_name(node: &Value) -> Option<String> {
    match node {
        Value::Object(map) => map
            .get("$ref")
            .and_then(Value::as_str)
            .and_then(|r| r.strip_prefix("#/$defs/"))
            .map(String::from)
            .or_else(|| map.iter().filter(|(k, _)| !matches!(k.as_str(), "properties" | "x-origin" | "x-default-from")).find_map(|(_, v)| def_name(v))),
        Value::Array(items) => items.iter().find_map(def_name),
        _ => None,
    }
}

/// Marks every property of `props` (a schema's `properties`) with its origin.
fn mark(props: &mut Value, engine: &dyn Fn(&str) -> bool) {
    for (key, node) in props.as_object_mut().into_iter().flatten() {
        node["x-origin"] = origin(engine(key));
    }
}

/// Marks `node` as filled from `fill`, dropping a null `default` (an optional field's `None`, which is not what the loader uses).
fn fill_from(node: &mut Value, fill: Fill) {
    node["x-default-from"] = fill.name().into();
    if let Some(map) = node.as_object_mut()
        && map.get("default").is_some_and(Value::is_null)
    {
        map.remove("default");
    }
}

/// `ship.schema.json`: origins of every key, and `x-default-from` on every key (and nested key) of `SHIP_FILLS`.
pub fn ship(schema: &mut Value) {
    schema["x-required-new"] = SHIP_REQUIRED_NEW.into();
    mark(&mut schema["properties"], &|k| ENGINE_SHIP_KEYS.contains(&k) || FILE_ONLY.contains(&k));
    for (path, fill) in SHIP_FILLS {
        let mut parts = path.split('.');
        let (Some(top), sub) = (parts.next(), parts.next()) else { continue };
        let name = match sub {
            None => {
                fill_from(&mut schema["properties"][top], *fill);
                continue;
            }
            Some(_) => def_name(&schema["properties"][top]),
        };
        if let (Some(name), Some(sub)) = (name, sub) {
            fill_from(&mut schema["$defs"][name.as_str()]["properties"][sub], *fill);
        }
    }
}

/// `guns.schema.json` and `bullets.schema.json` (a file of entries, `$defs.entry`): origins of the entry's keys, and `x-default-from`
/// on the keys of `fills`.
pub fn weapons(schema: &mut Value, engine_keys: &[&str], fills: &[(&str, Fill)]) {
    schema["properties"]["$schema"]["x-origin"] = origin(true);
    mark(&mut schema["$defs"]["entry"]["properties"], &|k| engine_keys.contains(&k));
    for (key, fill) in fills {
        fill_from(&mut schema["$defs"]["entry"]["properties"][*key], *fill);
    }
}

/// Annotates the loader's schemas (`data::schemas()` order: ship, guns, bullets, ...).
pub fn all(schemas: &mut [(&'static str, Value)]) {
    for (name, schema) in schemas {
        match *name {
            "ship.schema.json" => ship(schema),
            "guns.schema.json" => weapons(schema, ENGINE_GUN_KEYS, GUN_FILLS),
            "bullets.schema.json" => weapons(schema, &[], &[]),
            _ => {}
        }
    }
}
