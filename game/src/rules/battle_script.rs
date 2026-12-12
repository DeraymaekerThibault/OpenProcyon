//! The script a battle runs, one resource for every map (#939), read by one loader (`BattleScript::load`) from the map's rule file:
//! `maps/<id>/mission.json` for a mission, else `maps/<id>/script.json`. What kind of map it is lives in `scenario::Battle { campaign }`,
//! and the campaign's progress (mission id, `--ship`) in `campaign::CampaignRun`: the presence of a script says neither.
use bevy::prelude::*;
use serde_json::Value;

use super::Script;

#[derive(Resource)]
pub struct BattleScript {
    /// The map the script belongs to (its folder under `maps/`).
    pub map: String,
    /// The map's rule file as read: its paths, volumes, points, environment and map text (and for a mission, its ships and players).
    pub data: Value,
    /// Mission 1's scripted opening while it plays (`briefing`); none on every other map.
    pub opening: Option<crate::briefing::Opening>,
    pub script: Script,
}

impl BattleScript {
    /// A running script of the rule file `data` of map `map`, without an opening.
    pub fn new(map: &str, data: Value, script: Script) -> Self {
        BattleScript { map: map.into(), data, opening: None, script }
    }

    /// The script of map `map`, from its rule file, the same way for every map: `mission.json` with its `media.json` (both required) for a
    /// mission, else `script.json` with its optional `media.json` (speech lines, end messages). None: the map has no rule file. The
    /// script's teams are the map's (`map_teams`); a lobby that moves players between teams sets them again (`Script::set_teams`). A
    /// `mission.json` a mod adds or overrides is checked as `--check-mission` does and its findings logged; retail files are not
    /// re-checked. Err: which mission file (and which mod provides it) is missing or invalid; an unreadable `script.json` is logged and
    /// the map plays without it.
    pub fn load(map: &str) -> Result<Option<Self>, String> {
        let dir = crate::assets_dir().join(format!("maps/{map}"));
        let mission = dir.join("mission.json").is_file();
        let (data, media) = if mission {
            read_mission_files(&dir)?
        } else if dir.join("script.json").is_file() {
            // A skirmish map whose script does not read plays without it, as before the loaders merged: the lobby does not check the
            // script, and a network match would otherwise send every machine back to the menu. The log says why.
            let from = crate::data::mod_of(&dir.join("script.json"));
            match crate::data::load_as::<Value>(&dir.join("script.json"), from.as_deref()) {
                Ok(data) => (data, crate::data::try_json(&dir.join("media.json")).unwrap_or(Value::Null)),
                Err(e) => {
                    eprintln!("error: {e}; map {map:?} plays without its script");
                    return Ok(None);
                }
            }
        } else {
            return Ok(None);
        };
        let file = dir.join(if mission { "mission.json" } else { "script.json" });
        if mission && let Some(from) = crate::data::mod_of(&file) {
            for line in check_log_lines(map, &from, &dir) {
                eprintln!("{line}");
            }
        }
        let mut script = Script::new(&data, media);
        // A mission's 'End Game' with no winner action is a defeat for everyone (`Script::mission`).
        script.mission = mission;
        script.set_teams(crate::data::map_json(map).map(|m| map_teams(&m)).unwrap_or_default());
        // The scripted opening NIS (briefing.rs) only exists for mission 1; later missions start at once and run their own NIS rules.
        // A mod's `mission01` without the data it reads starts without the opening.
        script.briefing_opening = mission
            && map == "mission01"
            && match crate::briefing::opening_problem(&data) {
                None => true,
                Some(why) => {
                    eprintln!("error: mod {}: maps/mission01/mission.json: {why}; the mission starts without the scripted opening", crate::data::mod_of(&file).unwrap_or_default());
                    false
                }
            };
        apply_start(&mut script);
        Ok(Some(BattleScript { opening: script.briefing_opening.then(Default::default), ..BattleScript::new(map, data, script) }))
    }

    /// `load` for callers that cannot go on without the script (the retail missions in tests).
    pub fn load_id(map: &str) -> Self {
        Self::load(map).and_then(|s| s.ok_or_else(|| format!("maps/{map} has no rule file"))).unwrap_or_else(|e| panic!("{e}"))
    }
    /// The rule file's named paths.
    pub fn paths(&self) -> &Value {
        &self.data["paths"]
    }
    /// The rule file's map text (the place names the star map labels).
    pub fn map_text(&self) -> &Value {
        &self.data["map_text"]
    }
    /// The rule file's environment block (space whale and dragon definitions, nebulae).
    pub fn environment(&self) -> &Value {
        &self.data["environment"]
    }
    /// The rule file's named polygons (`volumes`: nebula outlines, zones).
    pub fn volumes(&self) -> &Value {
        &self.data["volumes"]
    }
    /// Position of the rules' current objective point (None for 'NO OBJECTIVE POINT').
    pub fn objective_point(&self) -> Option<Vec3> {
        self.script.point_pos.or_else(|| self.script.point.map(|i| crate::game_to_bevy(&self.data["points"][i]["Position"])))
    }
}

/// The map's teams (`map.json` `teams`, by index) with their players: the map players (`players`) whose `team` is that index. The same
/// on every map, a mission's included (#939 step 7); an import without teams gives none, and a team condition then holds for nobody.
pub fn map_teams(map: &Value) -> Vec<(String, Vec<String>)> {
    let players = map["players"].as_array().map_or(&[][..], Vec::as_slice);
    map["teams"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
        .map(|(i, t)| {
            let names = players.iter().filter(|p| p["team"].as_i64() == Some(i as i64)).filter_map(|p| p["name"].as_str().map(String::from)).collect();
            (t["name_id"].as_str().unwrap_or_default().to_string(), names)
        })
        .collect()
}

/// Not retail: debug launch options (`--fire-rule`, `--start-at`), set once by `run` and applied to every script loaded (`BattleScript::load`).
static START: std::sync::OnceLock<(Vec<String>, Option<(f32, f32)>)> = std::sync::OnceLock::new();
/// Hands the debug launch options to a script about to run. The first `step` consumes them (`Script::fire_start_rules`).
pub fn apply_start(script: &mut Script) {
    apply_start_options(script, START.get());
}
/// `apply_start` with the options given (a test's; the real ones are process-wide).
pub fn apply_start_options(script: &mut Script, options: Option<&(Vec<String>, Option<(f32, f32)>)>) {
    if let Some((rules, at)) = options {
        (script.start_rules, script.start_at) = (rules.clone(), *at);
    }
}
/// Whether `--fire-rule` or `--start-at` was given.
pub fn start_requested() -> bool {
    START.get().is_some_and(|(rules, at)| !rules.is_empty() || at.is_some())
}
pub fn set_start(rules: Vec<String>, at: Option<(f32, f32)>) {
    let _ = START.set((rules, at));
}

/// The findings of `rules::cli::report_lines` for a mission of mod `from`, each prefixed with the mod: what `BattleScript::load` logs.
fn check_log_lines(id: &str, from: &str, dir: &std::path::Path) -> Vec<String> {
    super::cli::report_lines(id, dir).into_iter().map(|l| format!("mod {from}: {l}")).collect()
}

/// `mission.json` and `media.json` of a map folder; the error names the file and the mod that provides it.
fn read_mission_files(dir: &std::path::Path) -> Result<(Value, Value), String> {
    let from = ["mission", "media", "map"].iter().find_map(|n| crate::data::mod_of(&dir.join(format!("{n}.json"))));
    let read = |name: &str| crate::data::load_as::<Value>(&dir.join(format!("{name}.json")), from.as_deref()).map_err(|e| e.to_string());
    Ok((read("mission")?, read("media")?))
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

/// The rules' names of the map-placed ships ('Setup Ship' names) by world-object id; none when the rule file lists no ships.
pub fn ship_names(data: &Value) -> Option<std::collections::HashMap<i64, String>> {
    Some(data["ships"].as_array()?.iter().filter_map(|s| Some((s["id"].as_i64()?, s["name"].as_str()?.to_string()))).collect())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    #[test]
    fn a_mod_mission_with_a_bad_rule_is_reported_with_its_file_and_mod() {
        let dir = std::env::temp_dir().join(format!("procyon-modmission-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let rules = json!({"players": [], "rules": [{"name": "R", "Run Once": true, "conditions": [{"Type": "World Initialize"}], "actions": [{"Type": "Nonsense"}]}]});
        std::fs::write(dir.join("mission.json"), rules.to_string()).unwrap();
        let lines = super::check_log_lines("mymission", "my-mod", &dir);
        assert!(lines.iter().all(|l| l.starts_with("mod my-mod: mymission")), "{lines:?}");
        assert!(lines.iter().any(|l| l.contains("mymission/mission.json: ERROR: rule \"R\"") && l.contains("unknown action Type")), "{lines:?}");
        assert!(lines.last().is_some_and(|l| l.ends_with("errors, 1 warnings") || l.contains(" errors, ")), "a count line closes the report: {lines:?}");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_missing_or_invalid_mission_file_is_an_error_naming_the_file_not_a_panic() {
        let dir = std::env::temp_dir().join(format!("procyon-load-{}", std::process::id())).join("maps/m1");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("mission.json"), "{\"rules\": []}").unwrap();
        let err = super::read_mission_files(&dir).unwrap_err();
        assert!(err.contains("media.json"), "{err}");
        std::fs::write(dir.join("media.json"), "not json").unwrap();
        let err = super::read_mission_files(&dir).unwrap_err();
        assert!(err.contains("media.json"), "{err}");
        std::fs::write(dir.join("media.json"), "{}").unwrap();
        std::fs::write(dir.join("mission.json"), "").unwrap();
        assert!(super::read_mission_files(&dir).unwrap_err().contains("mission.json"));
        std::fs::write(dir.join("mission.json"), "{}").unwrap();
        assert!(super::read_mission_files(&dir).is_ok());
        std::fs::remove_dir_all(dir.parent().unwrap().parent().unwrap()).unwrap();
    }
}
