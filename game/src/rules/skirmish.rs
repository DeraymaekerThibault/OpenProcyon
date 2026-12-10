//! Not retail: a skirmish map's own script (`maps/<id>/script.json`), the same interpreter as the campaign, driving the map's convoys, timers and
//! team points. It runs in the campaign's rule update (`systems::update`): the same units, events and effects. Retail maps keep their end rules with
//! victory.rs (`without_end_rules`); a map that opts in with `"victory": "script"` lets its own rules end the game (`script_end`).
use bevy::prelude::*;
use serde_json::Value;
use std::collections::HashMap;

use super::*;

/// The map's script (`script.json`, already read: `data`) as the battle's script. `teams`: (team name id, its players).
pub fn load(map: &str, data: &Value, teams: Vec<(String, Vec<String>)>) -> BattleScript {
    let dir = crate::assets_dir().join(format!("maps/{map}"));
    // Optional speech lines, end messages and ship names, as a mission's `media.json`.
    let media = crate::data::try_json(&dir.join("media.json")).unwrap_or(Value::Null);
    let decides = script_decides(data);
    // A retail map's end rules stay with victory.rs; a map that opts in lets its own end rules (and team objectives) decide.
    let rules = if decides { data.clone() } else { without_end_rules(data) };
    let mut script = Script::new(&rules, media);
    script.set_teams(teams);
    script.decide_game(decides);
    // `--fire-rule` / `--start-at` work in a skirmish as in a mission: the script's first step runs them.
    crate::campaign::apply_start(&mut script);
    BattleScript::new(map, data.clone(), script)
}

/// The rules' names of the map-placed ships ('Setup Ship' names) by world-object id; none when the script lists no ships.
pub fn ship_names(data: &Value) -> Option<HashMap<i64, String>> {
    Some(data["ships"].as_array()?.iter().filter_map(|s| Some((s["id"].as_i64()?, s["name"].as_str()?.to_string()))).collect())
}

/// `"victory": "script"` (or `"objectives"`) in a map's `script.json`: the script's own end rules decide the game.
pub fn script_decides(data: &Value) -> bool {
    matches!(data["victory"].as_str(), Some("script" | "objectives"))
}
