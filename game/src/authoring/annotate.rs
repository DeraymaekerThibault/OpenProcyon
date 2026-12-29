//! The `x-origin` and `x-default-from` annotations of the published ship, gun and bullet schemas (`authoring::schemas`).
//!
//! - `x-origin`: `"retail"` (the original has the value; the importer writes it) or `"engine"` (an extension for mods; the keys of
//!   `ENGINE_SHIP_KEYS` / `ENGINE_GUN_KEYS` / `ENGINE_BULLET_KEYS`, plus `$schema` and `set`, which are no data of the game).
//! - `x-required-new` (guns and bullets: set in `authoring::schemas`, on the entry; the ship: here, on the schema's root, from
//!   `SHIP_REQUIRED_NEW`, PROVISIONAL): the fields a NEW entry must set.
//! - `x-default-from`: where the engine takes the value when the file leaves the key out, from the `SHIP_FILLS` table next to the
//!   ship loader (`data/ships.rs`): `model`, `race_and_size`, `navy_cutter`, `hull`, `weapon_panel`, `ship_id`; and from the
//!   `GUN_FILLS` table next to the gun loader (`data/weapons.rs`): `bullet`, `gun_name`. A key so marked drops the `"default": null` schemars
//!   writes for an optional field: the value is not null, it comes from that source.
//! - `x-ref` (every schema; set on the field next to the loader's type, see [`REF_KINDS`]): the kind of thing a string names.
use serde_json::Value;

use crate::data::{ENGINE_BULLET_KEYS, ENGINE_GUN_KEYS, ENGINE_SHIP_KEYS, Fill, GUN_FILLS, SHIP_FILLS, SHIP_REQUIRED_NEW};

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
            "bullets.schema.json" => weapons(schema, ENGINE_BULLET_KEYS, &[]),
            _ => {}
        }
    }
}

/// The values of `x-ref`, the marker on a string field that names another thing (docs/data-format.md "Fields that name another
/// thing"): a picker of that kind fits it. Every published schema and the rule schema's kinds use only these.
pub const REF_KINDS: [&str; 18] = [
    "ship_class",
    "scenery_type",
    "gun",
    "bullet",
    "effect",
    "sound",
    "model",
    "sky",
    "sprite",
    "ship_icon",
    "race",
    "fleet_type",
    "string_id",
    "map",
    "team",
    "message",
    "speech",
    "ship_name",
];

/// Moves an `x-ref` written on a list or a table (a field such as `engine_snd` or `impact_snd`) down to the strings it holds
/// (`items`, `additionalProperties`), so the marker always sits on the string that names. A table of any value gets
/// `additionalProperties: {"x-ref": ...}`, which accepts what `true` did.
pub fn sink_refs(node: &mut Value) {
    match node {
        Value::Object(map) => {
            if let Some(kind) = map.get("x-ref").cloned() {
                for key in ["items", "additionalProperties"] {
                    match map.get_mut(key) {
                        Some(Value::Bool(true)) => {
                            map.insert(key.into(), serde_json::json!({"x-ref": kind}));
                        }
                        Some(inner @ Value::Object(_)) => inner["x-ref"] = kind.clone(),
                        _ => continue,
                    }
                    map.remove("x-ref");
                }
            }
            map.values_mut().for_each(sink_refs);
        }
        Value::Array(items) => items.iter_mut().for_each(sink_refs),
        _ => {}
    }
}
