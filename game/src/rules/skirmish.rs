//! Not retail: a skirmish map's own script (`maps/<id>/script.json`), the same interpreter as the campaign, driving the map's convoys, timers and
//! team points. It runs in the campaign's rule update (`systems::update`): the same units, events and effects. Retail maps keep their end rules with
//! victory.rs (`without_end_rules`); a map that opts in with `"victory": "script"` lets its own rules end the game (`script_end`).
use bevy::prelude::*;
use serde_json::Value;
use std::collections::HashMap;

use super::eval::schema;
use super::*;

/// The map's script (`script.json`, already read: `data`) as the battle's script. `teams`: (team name id, its players).
pub fn load(map: &str, data: &Value, teams: Vec<(String, Vec<String>)>) -> BattleScript {
    let dir = crate::assets_dir().join(format!("maps/{map}"));
    // Optional speech lines, end messages and ship names, as a mission's `media.json`.
    let media = crate::data::try_json(&dir.join("media.json")).unwrap_or(Value::Null);
    let decides = script_decides(data);
    warn_campaign_only(map, data);
    // A retail map's end rules stay with victory.rs; a map that opts in lets its own end rules (and team objectives) decide.
    let rules = without_campaign_only_actions(&if decides { data.clone() } else { without_end_rules(data) });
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

/// The rule file without its campaign-only actions (the schema marks them): they do nothing in a skirmish (`warn_campaign_only`), so
/// the state they would set (a cutscene, the Crew & Arms screen, the objective point) never reaches the battle's script, which every
/// map shares (`BattleScript`). Until #939 step 7 lets every rule act on every map, as in the original.
fn without_campaign_only_actions(data: &Value) -> Value {
    let mut data = data.clone();
    for r in data["rules"].as_array_mut().into_iter().flatten() {
        if let Some(actions) = r["actions"].as_array_mut() {
            actions.retain(|a| !schema::lookup(schema::Role::Action, a["Type"].as_str().unwrap_or("")).is_some_and(|d| d.campaign_only));
        }
    }
    data
}

/// A skirmish has no cutscene camera, mission HUD or player-ship handoff: a rule that uses a campaign-only Type (the rule schema marks
/// them, `--check-mission` reports them as errors) changes nothing there. Say so once per rule and Type when the map loads.
fn warn_campaign_only(map: &str, data: &Value) {
    let mut seen = std::collections::HashSet::new();
    for r in data["rules"].as_array().into_iter().flatten() {
        for (role, key) in [(schema::Role::Condition, "conditions"), (schema::Role::Action, "actions")] {
            for e in r[key].as_array().into_iter().flatten() {
                let (rule, ty) = (r["name"].as_str().unwrap_or("").trim(), e["Type"].as_str().unwrap_or(""));
                if schema::lookup(role, ty).is_some_and(|d| d.campaign_only) && seen.insert((rule.to_string(), ty.to_string())) {
                    warn!("map '{map}': rule '{rule}' uses '{ty}', which only campaign missions support; it does nothing in a skirmish");
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    /// #939 step 5: a skirmish map's script shares the one script resource, so the campaign-only actions it names are left out at
    /// load: a cutscene or the Crew & Arms screen never starts on a skirmish map, while the rule's other actions still run. Asset-free.
    #[test]
    fn a_skirmish_script_runs_its_rules_without_their_campaign_only_actions() {
        let data = serde_json::json!({"rules": [{"name": "start", "Run Once": true, "conditions": [{"Type": "World Initialize"}], "actions": [
            {"Type": "NIS Start", "All Objects Visible": "TRUE", "Open NIS bars instantly": "TRUE"},
            {"Type": "Open Crew and Arms Screens"},
            {"Type": "Set Flag Action", "Flag Name": "started", "Boolean Value": "TRUE"}
        ]}]});
        let mut battle = super::load("no_such_map", &data, vec![]);
        battle.script.step(&[], 0.1, false);
        assert!(battle.script.flag("started"), "the rule fired");
        assert!(!battle.script.nis && !battle.script.crew_screen);
        assert_eq!(battle.data, data, "the rule file itself is kept as read");
    }
}
