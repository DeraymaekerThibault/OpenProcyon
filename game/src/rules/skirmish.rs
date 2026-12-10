//! Not retail: a skirmish map's own script (`maps/<id>/script.json`), the same interpreter as the campaign, driving the map's convoys, timers,
//! team points and its end rules. It runs in the one rule update (`systems::update`): the same units, events and effects.
use bevy::prelude::*;
use serde_json::Value;
use std::collections::HashMap;

use super::*;

/// The map's script (`script.json`, already read: `data`) as the battle's script. `teams`: (team name id, its players).
pub fn load(map: &str, data: &Value, teams: Vec<(String, Vec<String>)>) -> BattleScript {
    let dir = crate::assets_dir().join(format!("maps/{map}"));
    // Optional speech lines, end messages and ship names, as a mission's `media.json`.
    let media = crate::data::try_json(&dir.join("media.json")).unwrap_or(Value::Null);
    let mut script = Script::new(data, media);
    script.set_teams(teams);
    // `--fire-rule` / `--start-at` work in a skirmish as in a mission: the script's first step runs them.
    crate::campaign::apply_start(&mut script);
    BattleScript::new(map, data.clone(), script)
}

/// Whether a rule script has an end rule: a rule with 'End Game' or 'Goto Next Level' among its actions.
pub fn has_end_rule(data: &Value) -> bool {
    data["rules"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|r| r["actions"].as_array().into_iter().flatten())
        .any(|a| matches!(a["Type"].as_str(), Some("End Game" | "Goto Next Level")))
}

/// The rules' names of the map-placed ships ('Setup Ship' names) by world-object id; none when the script lists no ships.
pub fn ship_names(data: &Value) -> Option<HashMap<i64, String>> {
    Some(data["ships"].as_array()?.iter().filter_map(|s| Some((s["id"].as_i64()?, s["name"].as_str()?.to_string()))).collect())
}
