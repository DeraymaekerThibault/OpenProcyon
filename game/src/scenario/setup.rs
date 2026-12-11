//! A map's placement setups: the `*State Init* Setup Ship` and `*State Init* Setup Island` actions of its rule file, read the same
//! way for every map. The original applies both on every map, campaign mission or not (docs/re/campaign.md "Placement setups"). The rest of each action (a ship's stance and path) runs as an ordinary rule (`rules::eval`).
use crate::boarding::{Boardable, Skill};
use crate::combat::IslandGunnery;
use crate::crew_arms::CrewArms;
use bevy::prelude::*;
use serde_json::Value;
use std::collections::HashMap;

/// What a `Setup Ship` gives the placed ship with its `World Object ID`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShipSetup {
    /// `Crew Skill Level`: the generic crew of a computer's ship (boarding strength, handling, sight; docs/re/crew.md).
    pub skill: Skill,
    /// `Boardable`: the ship's Can Be Boarded flag at the start (off unless the field says TRUE).
    pub boardable: bool,
}

/// What a `Setup Island` gives the base or island with its `World Object ID`.
#[derive(Clone, Debug, PartialEq)]
pub struct IslandSetup {
    /// `Player/Owner`; none when the field is missing (the map object's own player then owns it).
    pub owner: Option<String>,
    /// `Combat Strength`: what boarders must wear down; none when the field is missing.
    pub strength: Option<i32>,
    /// `Gunnery Level` and `AI Stance`: how its guns shoot.
    pub gunnery: IslandGunnery,
}

impl ShipSetup {
    /// What a ship no Setup Ship names starts with, on every map (#939 step 9): boardable, as every placed object starts (the original's
    /// default, read), and the Average generic crew on a computer's ship that brings no named crew (PROVISIONAL: the level the original
    /// gives such a ship is not read; no retail map places a ship without a Setup Ship).
    pub const UNSET: ShipSetup = ShipSetup { skill: Skill::Average, boardable: true };

    fn read(a: &Value) -> Self {
        ShipSetup { skill: Skill::parse(a["Crew Skill Level"].as_str().unwrap_or_default()), boardable: crate::data::wot_flag(&a["Boardable"]) }
    }

    /// Adjusts the ship `e` (class `class`) and its crew and arms record: the Boardable flag always, and on a computer's ship whose
    /// fleet brings no named crew (`generic`) the setup's generic crew (`CrewArms::generic`). A human's ship, or one whose fleet was built
    /// in the lobby, keeps the crew of its record. Returns the record to insert.
    pub fn apply(self, commands: &mut Commands, e: Entity, class: &str, record: CrewArms, generic: bool) -> CrewArms {
        let generic = generic && record.crew.iter().all(Vec::is_empty);
        commands.entity(e).insert(Boardable::ship(class, if generic { self.skill } else { Skill::Average }, self.boardable));
        if generic { CrewArms { generic: Some(self.skill), ..record } } else { record }
    }
}

impl IslandSetup {
    /// What a base no Setup Island names starts with, on every map (#939 step 9): the map object's own player; no combat strength, so it
    /// takes no part in boarding (the field is what seeds a base's strength, docs/re/boarding.md §1); the unscaled burst spread (factor
    /// 1, what the `CREW SKILL LEVEL` placeholder leaves) and the Aggressive stance. PROVISIONAL: the original's values for an object
    /// without one are not read (an island without one aims perfectly, docs/re/volcanoes.md, and `scenario::spawn` places it apart).
    /// Before the spawn paths merged, a skirmish base without one had strength 50 and fired at factor 0.5; every retail skirmish base
    /// has a Setup Island, so only mods' maps without a script see the difference.
    pub const UNSET: IslandSetup = IslandSetup { owner: None, strength: None, gunnery: IslandGunnery { accuracy: 1.0, silent: false, neutral: false } };

    fn read(a: &Value) -> Self {
        // The original's stance table (#940): Aggressive (the default), Neutral and Dummy; any other text, such as the "AI STANCE"
        // placeholder every shipped plain island and volcano carries, or an empty field, means no scanning at all, so the island
        // never picks a target. PROVISIONAL: a setup without the field keeps the default (no retail setup leaves it out).
        let stance = a["AI Stance"].as_str().map(str::to_lowercase);
        let named = |name: &str| stance.as_deref().is_some_and(|s| s.contains(name));
        let (aggressive, neutral) = (stance.is_none() || named("aggressive"), named("neutral"));
        IslandSetup {
            owner: a["Player/Owner"].as_str().map(String::from),
            strength: a["Combat Strength"].as_i64().map(|s| s as i32),
            gunnery: IslandGunnery {
                // Green/Average/Elite scale the spread by 0.7/0.4/0.1; the "CREW SKILL LEVEL" placeholder leaves it at 1.
                accuracy: match a["Gunnery Level"].as_str().unwrap_or_default() {
                    "Green" => 0.7,
                    "Average" => 0.4,
                    "Elite" => 0.1,
                    _ => 1.0,
                },
                silent: !aggressive && !neutral,
                neutral,
            },
        }
    }
}

/// Every `Setup Ship` and `Setup Island` of a rule file (a mission's `mission.json`, a skirmish map's `script.json`), by world-object
/// id. When two setups name one object, the first in rule order counts (PROVISIONAL: which one the original keeps is not checked).
#[derive(Default, Debug)]
pub struct Setups {
    ships: HashMap<i64, ShipSetup>,
    islands: HashMap<i64, IslandSetup>,
}

impl Setups {
    pub fn read(rules: &Value) -> Self {
        use crate::rules::{Role, RuleType};
        let mut setups = Setups::default();
        for a in rules["rules"].as_array().into_iter().flatten().flat_map(|r| r["actions"].as_array().into_iter().flatten()) {
            let Some(id) = a["World Object ID"].as_i64() else { continue };
            match RuleType::of(Role::Action, a) {
                Some(RuleType::StateInitSetupShip) => {
                    setups.ships.entry(id).or_insert_with(|| ShipSetup::read(a));
                }
                Some(RuleType::StateInitSetupIsland) => {
                    setups.islands.entry(id).or_insert_with(|| IslandSetup::read(a));
                }
                _ => {}
            }
        }
        setups
    }
    pub fn ship(&self, id: i64) -> Option<ShipSetup> {
        self.ships.get(&id).copied()
    }
    pub fn island(&self, id: i64) -> Option<&IslandSetup> {
        self.islands.get(&id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn rules(actions: Value) -> Value {
        json!({"rules": [{"name": "init", "conditions": [{"Type": "World Initialize"}], "actions": actions}]})
    }

    #[test]
    fn ship_setups_give_skill_and_boardable_by_id() {
        let s = Setups::read(&rules(json!([
            {"Type": "*State Init* Setup Ship", "World Object ID": 7, "Crew Skill Level": "Elite", "Boardable": "FALSE"},
            {"Type": "*State Init* Setup Ship", "World Object ID": 8, "Crew Skill Level": "Green", "Boardable": "TRUE"},
            {"Type": "*State Init* Setup Ship", "World Object ID": 9},
            {"Type": "*State Init* Setup Ship", "World Object ID": 7, "Crew Skill Level": "Green", "Boardable": "TRUE"},
        ])));
        assert_eq!(s.ship(7), Some(ShipSetup { skill: Skill::Elite, boardable: false }), "the first setup of an id counts");
        assert_eq!(s.ship(8), Some(ShipSetup { skill: Skill::Green, boardable: true }));
        assert_eq!(s.ship(9), Some(ShipSetup { skill: Skill::Average, boardable: false }), "no fields: Average, not boardable");
        assert_eq!(s.ship(10), None);
        assert!(s.island(7).is_none(), "a ship setup is not an island setup");
    }

    #[test]
    fn island_setups_give_owner_strength_gunnery_and_stance() {
        let s = Setups::read(&rules(json!([
            {"Type": "*State Init* Setup Island", "World Object ID": 4, "Combat Strength": 100, "Player/Owner": "navybase", "Gunnery Level": "Elite", "AI Stance": "Stance_Aggressive"},
            {"Type": "*State Init* Setup Island", "World Object ID": 5, "Gunnery Level": "CREW SKILL LEVEL", "AI Stance": "Stance_Dummy"},
            {"Type": "*State Init* Setup Island", "World Object ID": 6, "Gunnery Level": "Green", "AI Stance": "Stance_Neutral"},
            {"Type": "*State Init* Setup Island", "World Object ID": 3, "Gunnery Level": "Average"},
            {"Type": "*State Init* Setup Island", "World Object ID": 8, "Player/Owner": "NO PLAYER", "AI Stance": "AI STANCE"},
            {"Type": "*State Init* Setup Island", "World Object ID": 9, "Player/Owner": "Norville", "AI Stance": ""},
            {"Type": "Set Group/Unit Boardable", "Group Name": "x", "Boolean": "TRUE"},
        ])));
        let base = s.island(4).unwrap();
        assert_eq!((base.owner.as_deref(), base.strength), (Some("navybase"), Some(100)));
        assert_eq!((base.gunnery.accuracy, base.gunnery.silent, base.gunnery.neutral), (0.1, false, false));
        let dummy = s.island(5).unwrap();
        assert_eq!((dummy.owner.as_deref(), dummy.strength), (None, None), "missing fields stay missing");
        assert_eq!((dummy.gunnery.accuracy, dummy.gunnery.silent, dummy.gunnery.neutral), (1.0, true, false), "the placeholder leaves the spread at 1");
        let neutral = s.island(6).unwrap();
        assert_eq!((neutral.gunnery.accuracy, neutral.gunnery.silent, neutral.gunnery.neutral), (0.7, false, true));
        let unset = s.island(3).unwrap().gunnery;
        assert_eq!((unset.accuracy, unset.silent, unset.neutral), (0.4, false, false), "no stance field: the Aggressive default");
        for id in [8, 9] {
            let g = s.island(id).unwrap().gunnery;
            assert!(g.silent && !g.neutral, "#940: a stance the table does not know (the placeholder, an empty field) scans nothing");
        }
        assert!(s.ship(4).is_none());
    }

    #[test]
    fn a_file_without_rules_has_no_setups() {
        let s = Setups::read(&json!({}));
        assert!(s.ship(1).is_none() && s.island(1).is_none());
    }
}
