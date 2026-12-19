//! Tests of the retail actions #960 settles (docs/re/campaign.md "Rule actions"): the objective point on a ship, team points, the
//! most-points winner, the actions that do nothing, the human captain and the team objective. Synthetic missions; no imported assets.

use super::fixtures::{e, script_with};
use super::*;
use bevy::prelude::*;
use serde_json::json;

/// Ship `n` of `owner` at game (x, y).
fn ship(n: u32, owner: &str, x: f32, y: f32) -> Unit {
    Unit { owner: owner.into(), speed: Some(0.0), ..Unit::new(e(n), -1, Vec3::new(x, 0.0, -y)) }
}
fn act(s: &mut Script, a: serde_json::Value, w: &[Unit]) -> Vec<Fx> {
    let mut out = vec![];
    s.act(&a, w, &mut out, "test");
    out
}

/// A snapshot: the objective stays where the ship was when the action ran, and running it again keeps the first position.
#[test]
fn the_objective_point_on_a_ship_is_a_snapshot_of_its_first_run() {
    let mut s = script_with(json!({"players": ["Player0 Group"], "points": [{"Name": "harbour", "Position": [0.0, 0.0, 0.0]}], "rules": []}));
    let on_ship = json!({"Type": "Set Current Objective Point On Ship", "Group Name": "g"});
    let mut w = vec![Unit { primary: false, ..ship(1, "g", 10.0, 20.0) }, ship(2, "g", 500.0, 500.0)];
    act(&mut s, on_ship.clone(), &w);
    let at = |s: &Script| s.objective().map(|(name, at)| (name.to_string(), at));
    assert_eq!(at(&s), Some((eval::SHIP_POINT.into(), Vec3::new(10.0, 0.0, -20.0))), "the group's first ship, where it is now");
    w[0].pos += Vec3::new(100.0, 0.0, 0.0);
    assert_eq!(at(&s).unwrap().1, Vec3::new(10.0, 0.0, -20.0), "the point does not follow the ship");
    act(&mut s, on_ship, &w);
    assert_eq!(at(&s).unwrap().1, Vec3::new(10.0, 0.0, -20.0), "a second run points at the first run's point");
    assert_eq!(s.points.as_array().unwrap().len(), 3, "each run appends a point");
    // A group without a ship changes nothing.
    act(&mut s, json!({"Type": "Set Current Objective Point", "Objective Point": "harbour"}), &w);
    act(&mut s, json!({"Type": "Set Current Objective Point On Ship", "Group Name": "nobody"}), &w);
    assert_eq!(at(&s).unwrap().0, "harbour");
    // A map without points still gets the point.
    let mut s = script_with(json!({"players": ["Player0 Group"], "rules": []}));
    act(&mut s, json!({"Type": "Set Current Objective Point On Ship", "Group Name": "g"}), &w);
    assert_eq!(at(&s).map(|(name, _)| name), Some(eval::SHIP_POINT.into()));
}

/// Grant Team X Points shares the points over the team's players; Team has X points sums their scores.
#[test]
fn team_points_are_shared_over_the_teams_players_and_summed() {
    let mut s = script_with(json!({"players": ["a1", "a2", "a3", "a4", "b1"], "rules": []}));
    s.set_teams(vec![("A".into(), vec!["a1".into(), "a2".into(), "a3".into(), "a4".into()]), ("B".into(), vec!["b1".into()])]);
    act(&mut s, json!({"Type": "Grant Team X Points", "Team Name": "A", "Points": 10}), &[]);
    act(&mut s, json!({"Type": "Grant Team X Points", "Team Name": "Nobody", "Points": 10}), &[]);
    assert!(["a1", "a2", "a3", "a4"].iter().all(|p| s.scores.get(*p) == Some(&2.5)), "{:?}", s.scores);
    assert_eq!((s.team_score("A"), s.team_score("B")), (10.0, 0.0));
    let has = |s: &mut Script, team: &str, x: f32| s.cond(&json!({"Type": "Team has X points", "Team Name": team, "Points": x}), &[], false);
    assert!(has(&mut s, "A", 10.0) && !has(&mut s, "A", 10.5) && !has(&mut s, "B", 1.0));
    // Shares that do not divide evenly still add up to the points granted (Convoy Raid's 350 with three players).
    s.set_teams(vec![("C".into(), vec!["a1".into(), "a2".into(), "b1".into()])]);
    s.scores.clear();
    for points in [100, 100, 50, 100] {
        act(&mut s, json!({"Type": "Grant Team X Points", "Team Name": "C", "Points": points}), &[]);
    }
    assert!(has(&mut s, "C", 350.0) && !has(&mut s, "C", 350.01), "{}", s.team_score("C"));
}

/// Team With Most Points Wins: two players of one team tied on top leave the winner as it was; one clear top player's team wins.
#[test]
fn the_team_with_most_points_wins_only_with_one_top_entry() {
    let mut s = script_with(json!({"players": ["a1", "a2", "b1"], "rules": []}));
    s.set_teams(vec![("A".into(), vec!["a1".into(), "a2".into()]), ("B".into(), vec!["b1".into()])]);
    let wins = json!({"Type": "Team With Most Points Wins"});
    act(&mut s, wins.clone(), &[]);
    assert!(s.end.is_none(), "everyone at 0: every player ties");
    s.scores.extend([("a1".into(), 5.0), ("a2".into(), 5.0), ("b1".into(), 3.0)]);
    act(&mut s, wins.clone(), &[]);
    assert!(s.end.is_none(), "two players of team A tied on top: two entries, no winner");
    s.scores.insert("b1".into(), 6.0);
    act(&mut s, wins, &[]);
    assert_eq!(s.end.as_ref().map(|e| e.kind.clone()), Some(EndKind::Team("B".into())), "one clear top player: its team wins");
}

/// Set Ships Slowdown Factor and Set Group Formation are accepted and do nothing: no effect, no warning.
#[test]
fn the_slowdown_and_group_formation_actions_do_nothing() {
    let mut s = script_with(json!({"players": ["Player0 Group"], "rules": []}));
    let w = [ship(1, "g", 0.0, 0.0)];
    let out = [
        act(&mut s, json!({"Type": "Set Ships Slowdown Factor", "Group Name": "g", "Slowdown Factor": 0.5}), &w),
        act(&mut s, json!({"Type": "Set Group Formation", "Group Name": "g"}), &w),
    ];
    assert!(out.iter().all(Vec::is_empty) && s.warned.is_empty(), "{:?}", s.warned);
}

/// Captain_Human hands every ship member to the human (one effect, applied per ship); another captain only stores the flag.
#[test]
fn the_human_captain_hands_each_ship_to_the_human() {
    let mut s = script_with(json!({"players": ["Player0 Group"], "rules": []}));
    let w = [ship(1, "g", 0.0, 0.0), ship(2, "g", 0.0, 0.0)];
    let out = act(&mut s, json!({"Type": "Set Group/Unit AI Captain", "Group/Unit Name": "g", "AI Stance": "Captain_Human"}), &w);
    assert!(matches!(&out[..], [Fx::Captain(u, true)] if u == &[e(1), e(2)]));
    let out = act(&mut s, json!({"Type": "Set Group/Unit AI Captain", "Group/Unit Name": "g", "AI Stance": "Captain_AI"}), &w);
    assert!(matches!(&out[..], [Fx::Captain(_, false)]));
}

/// Setup Team Objective acts only for the teams of the battle's humans.
#[test]
fn a_team_objective_is_set_only_for_the_humans_team() {
    let mut s = script_with(json!({"players": ["navy", "pirate"], "points": [{"Name": "target", "Position": [1.0, 2.0, 0.0]}], "rules": []}));
    s.set_teams(vec![("NAVY".into(), vec!["navy".into()]), ("PIRATES".into(), vec!["pirate".into()])]);
    s.set_humans(vec!["navy".into()]);
    for team in ["NAVY", "PIRATES"] {
        act(&mut s, json!({"Type": "Setup Team Objective", "Team Name": team, "Objective Point": "target", "Objective Task": ""}), &[]);
    }
    assert!(s.team_objective("NAVY").unwrap().0.is_some(), "the human's team");
    assert!(s.team_objective("PIRATES").is_none(), "another team is not touched");
}
