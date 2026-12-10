//! The script a battle runs, one resource for every map (#939): a campaign mission's (`maps/<id>/mission.json`, loaded by
//! `campaign::try_load_id`) and a skirmish map's (`maps/<id>/script.json`, `skirmish::load`) alike. What kind of map it is lives in
//! `scenario::Battle { campaign }`, and the campaign's progress (mission id, `--ship`) in `campaign::CampaignRun`: the presence of a
//! script says neither.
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
    /// Team points so far (victory.rs 'Team has X points').
    pub fn points(&self) -> Vec<(String, i32)> {
        self.script.team_points.iter().map(|(t, p)| (t.clone(), *p)).collect()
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
