use super::*;
use bevy::prelude::*;
use serde_json::Value;
use std::collections::HashMap;
fn unit(name: &str, owner: &str, pos: Vec3) -> Unit {
    Unit { name: name.into(), owner: owner.into(), primary: name == "RLS Comet", ..Unit::new(Entity::PLACEHOLDER, -1, pos) }
}
fn script() -> Script {
    let m = crate::rules::BattleScript::load_id("mission01");
    m.script
}

#[test]
#[ignore = "needs imported assets"]
fn mission_two_sos_rockets_pick_up_by_entering_their_volume_without_clicking() {
    for (rule, set, gate, flag) in
        [("BottleOnePickup1", "Schooner1SOS", "PlayerHasDockedWithCamp", "PlayerHasPickedUpBottleOne"), ("BottleTwoPickup1", "Schooner2SOS", "NotTowed", "BottleTwoNotPickedUp")]
    {
        let mut s = crate::rules::BattleScript::load_id("mission02").script;
        s.rules.retain(|r| r.name == rule);
        s.flags.insert(gate.into(), true);
        let point = crate::game_to_bevy(&s.point_sets[set][0]["pos"]);
        let mut player = unit("RLS Comet", s.player(), point + Vec3::X * 1000.0);
        let (fx, _) = s.step(&[player.clone()], 0.1, false);
        assert!(!fx.iter().any(|f| matches!(f, Fx::Event(..))));
        player.pos = point;
        let (fx, _) = s.step(&[player.clone()], 0.1, false);
        assert!(s.flags[flag], "{rule} should advance story state");
        assert!(fx.iter().any(|f| matches!(f, Fx::Event(p, n, false) if p == set && n == "BottleRocket_Light_Impact")), "pickup releases the beacon");
        assert!(fx.iter().any(|f| matches!(f, Fx::Sound(n) if n == "BottleRocket_Pickup")));
        let (fx, _) = s.step(&[player], 0.1, false);
        assert!(fx.is_empty(), "pickup runs once");
    }
}

#[test]
#[ignore = "needs imported assets"]
fn mission_three_hidden_sloop_does_not_start_the_hunt_at_initialization() {
    let m = crate::rules::BattleScript::load_id("mission03");
    let mut w: Vec<_> = m.data["ships"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| {
            let mut u = unit(s["name"].as_str().unwrap(), s["group"].as_str().unwrap(), crate::game_to_bevy(&s["pos"]));
            u.id = s["id"].as_i64().unwrap();
            u.e = Entity::from_raw_u32(u.id as u32).unwrap();
            u.primary = s["primary"] == true;
            u
        })
        .collect();
    let mut sc = m.script;
    sc.tag(&mut w);
    let hunt = sc.rules.iter().position(|r| r.name == "Sloop triggers hunt").unwrap();
    sc.step(&w, 0.1, false);
    assert!(!sc.fired[hunt], "world-init visibility must apply before spatial triggers");
    for u in &mut w {
        if u.owner == "Pirate Silver" {
            u.visible = false;
        }
    }
    sc.step(&w, 0.1, false);
    assert!(!sc.fired[hunt], "hidden placement must not advance the hunt");
    w.iter_mut().find(|u| u.id == 32).unwrap().visible = true;
    sc.step(&w, 0.1, false);
    assert!(!sc.fired[hunt], "revealing a ship already inside is not entering the hunt trigger");
    let exile = w.iter().position(|u| u.id == 32).unwrap();
    w[exile].pos = crate::game_to_bevy(&sc.paths["Sloop Patrolling"][0]);
    sc.step(&w, 0.1, false);
    assert!(!sc.fired[hunt], "patrolling outside the fleet must not start the hunt");
    let patrol_pos = w[exile].pos;
    w.iter_mut().find(|u| u.primary).unwrap().pos = patrol_pos + Vec3::X * 100.0;
    let (fx, _) = sc.step(&w, 0.1, false);
    assert!(fx.iter().any(|f| matches!(f, Fx::Path { path, .. } if path == "Sloop Retreats")), "spotting Exile orders a retreat, not an attack");
    assert!(sc.holds_fire("Pirate Silver"), "the pirates must not engage before Exile returns");
    assert!(!sc.fired[hunt]);
    w[exile].pos = Vec3::new(1490.0, 0.0, -1480.0);
    let (fx, _) = sc.step(&w, 0.1, false);
    assert!(sc.fired[hunt], "returning through the trigger starts the hunt");
    assert!(fx.iter().any(|f| matches!(f, Fx::Path { path, .. } if path == "Small ships Attack")));
    let intercept: Vec<_> = w.iter().filter(|u| [41, 89].contains(&u.id)).map(|u| u.e).collect();
    let punishers: Vec<_> = w.iter().filter(|u| [422, 423, 424].contains(&u.id)).map(|u| u.e).collect();
    let reserves: Vec<_> = intercept.iter().chain(&punishers).copied().collect();
    for effect in &fx {
        if let Fx::Path { units, .. } | Fx::Stance(units, _) | Fx::Visible(units, true) = effect {
            assert!(units.iter().all(|e| !reserves.contains(e)), "hunt orders must not launch or reveal either reserve fleet");
        }
    }
    let actions = sc.rules.iter().find(|r| r.name == "Player Runs & Big Ships Attack").unwrap().acts.clone();
    let mut fx = vec![];
    for action in actions {
        sc.act(&action, &w, &mut fx, "Player Runs & Big Ships Attack");
    }
    for effect in &fx {
        if let Fx::Attack(units, _) | Fx::Stance(units, _) = effect {
            assert!(units.iter().all(|e| !reserves.contains(e)), "large-fleet orders must not launch either reserve fleet");
        }
    }
    sc.rules.retain(|r| matches!(r.name.as_str(), "Pirates On Intercept Course" | "Player Needs Punishment"));
    sc.fired = vec![false; sc.rules.len()];
    sc.flags.insert("Player Obeying Mission Flow".into(), true);
    let trigger = &sc.volumes["Player Triggers Chase Group"];
    let c = trigger.centroid().unwrap();
    let center = Vec3::new(c.x, 0.0, -c.y);
    assert!(in_volume(trigger, center));
    w.iter_mut().find(|u| u.primary).unwrap().pos = center;
    let (fx, _) = sc.step(&w, 0.1, false);
    assert!(fx.iter().any(|f| matches!(f, Fx::Attack(units, _) if units == &intercept)), "the authored chase trigger launches exactly the two intercept ships");
    assert!(
        !fx.iter().any(|f| matches!(f, Fx::Attack(units, _) | Fx::Stance(units, _) | Fx::Visible(units, true) if units.iter().any(|e| punishers.contains(e)))),
        "normal mission flow must not launch or reveal the Punishers"
    );
    // The alternate retail branch intentionally punishes entering the chase area before the main-fleet encounter.
    w.iter_mut().find(|u| u.primary).unwrap().pos = center + Vec3::X * 10000.0;
    sc.step(&w, 0.1, false);
    sc.flags.insert("Player Obeying Mission Flow".into(), false);
    w.iter_mut().find(|u| u.primary).unwrap().pos = center;
    let (fx, _) = sc.step(&w, 0.1, false);
    assert!(fx.iter().any(|f| matches!(f, Fx::Visible(units, true) if units == &punishers)));
    assert!(fx.iter().any(|f| matches!(f, Fx::Stance(units, Stance::Aggressive) if units == &punishers)));
    assert!(fx.iter().any(|f| matches!(f, Fx::Attack(units, _) if units == &punishers)), "only their own early-entry trigger launches the Punishers");
}

#[test]
#[ignore = "needs imported assets"]
fn mission_three_nebula_entry_tracks_the_travelling_storm() {
    let m = crate::rules::BattleScript::load_id("mission03");
    let mut sc = m.script;
    let mut player = unit("RLS Comet", sc.player(), Vec3::new(600.0, 0.0, 1400.0));
    let cond = serde_json::json!({"Type":"Unit is Within any Nebula", "Unit Name":"Player0 Group,HUMAN CONTROLLED COMMAND SHIP"});
    assert!(!sc.cond(&cond, &[player.clone()], false));
    let mut shift = crate::nebula::StormShift::default();
    shift.0.insert("Solar Storm".into(), (Vec3::X * 1300.0, Vec3::ZERO));
    sc.nebulae = crate::nebula::polygons(&m.data["environment"], &m.data["volumes"], &shift);
    assert!(sc.cond(&cond, &[player.clone()], false), "storm moved over the ship");
    player.pos.x -= 1300.0;
    assert!(!sc.cond(&cond, &[player.clone()], false), "original boundary must no longer count");
    // A ship the storm holds rides the cloud's edge and can sit a step outside the polygon: it still counts (retail inside list).
    sc.in_nebula.insert(player.e);
    assert!(sc.cond(&cond, &[player], false), "a ship the storm holds is within it");
}

#[test]
#[ignore = "needs imported assets"]
fn fleet_rules_emit_real_named_fleet_and_primary_effects() {
    let mut s = script();
    for (name, expected, hold) in
        [("Diamond", crate::ship::Formation::Diamond, true), ("Convoy", crate::ship::Formation::Convoy, true), ("None", crate::ship::Formation::None, false)]
    {
        let mut out = vec![];
        s.act(&serde_json::json!({"Type":"Set FleetFormation Type", "Player Name":"Small Ships (Red Team)", "Formation Type":name, "Hold Formation":if hold { "TRUE" } else { "FALSE" }}), &[], &mut out, "synthetic M1");
        assert!(matches!(&out[0], Fx::Formation(owner, Some(kind), h) if owner == "Small Ships (Red Team)" && *kind == expected && *h == hold));
    }
    let mut out = vec![];
    s.act(&serde_json::json!({"Type":"Set Fleet Hold Formation", "Player Name":"Player", "Hold Formation":"TRUE"}), &[], &mut out, "t");
    assert!(matches!(&out[0], Fx::Formation(owner, None, true) if owner == "Player"));
    for (mission, group, ship) in [(5, "Jim", "RLS Superior"), (9, "Players Ships", "RLS St Roch")] {
        let mut s = crate::rules::BattleScript::load_id(&format!("mission{mission:02}")).script;
        let mut candidate = unit(ship, group, Vec3::ZERO);
        candidate.e = Entity::from_raw_u32(30).unwrap();
        let mut out = vec![];
        s.act(&serde_json::json!({"Type":"Set Fleet Primary Ship", "Group/Unit Name":format!("{group},{ship}")}), &[candidate.clone()], &mut out, "synthetic primary");
        assert!(matches!(&out[0], Fx::Primary(ids) if ids == &[candidate.e]));
    }
}

#[test]
#[ignore = "needs imported assets"]
fn human_captain_actions_hand_over_the_primary_ship() {
    for (mission, rule, ship) in [
        (3, "Setup New Sloop & Essential Ship", "RLS Endurance"),
        (5, "(END NIS) Player Undocks @ Grant  XXXMUSICXXX", "RLS Superior"),
        (9, "Charge Longboat", "Longboat"),
        (9, "Docks with Frigate", "RLS St Roch"),
    ] {
        let m = crate::rules::BattleScript::load_id(&format!("mission{mission:02}"));
        let action = m.data["rules"].as_array().unwrap().iter().find(|r| r["name"] == rule).unwrap()["actions"]
            .as_array()
            .unwrap()
            .iter()
            .find(|a| a["Type"] == "Set Group/Unit AI Captain")
            .unwrap();
        let mut s = m.script;
        let mut candidate = unit(ship, s.player(), Vec3::ZERO);
        candidate.e = Entity::from_raw_u32(30).unwrap();
        let mut out = vec![];
        s.act(action, &[candidate.clone()], &mut out, rule);
        assert!(matches!(&out[0], Fx::Captain(ids, true) if ids == &[candidate.e]), "{rule}");
        assert!(matches!(&out[1], Fx::Primary(ids) if ids == &[candidate.e]), "{rule}");
        let mut ai_action = action.clone();
        ai_action["AI Stance"] = serde_json::json!("Captain_AI");
        out.clear();
        s.act(&ai_action, &[candidate.clone()], &mut out, rule);
        assert_eq!(out.len(), 1, "AI captains must not take player control");
        assert!(matches!(&out[0], Fx::Captain(ids, false) if ids == &[candidate.e]));
    }
}

#[test]
#[ignore = "needs imported assets"]
fn dropping_a_ships_tows_removes_it_as_tower_and_as_towee() {
    let mut sc = script();
    let mut world = World::new();
    let (a, b, c, d) = (world.spawn_empty().id(), world.spawn_empty().id(), world.spawn_empty().id(), world.spawn_empty().id());
    sc.tows.set(a, b, true);
    sc.tows.set(c, a, true);
    sc.tows.set(c, d, true);
    sc.tows.drop_of(a);
    assert_eq!(sc.tows(), &[(c, d)]);
}

#[test]
#[ignore = "needs imported assets"]
fn menu_tow_links_are_kept_per_tower_and_broken() {
    let mut sc = script();
    let mut world = World::new();
    let (a, b, c) = (world.spawn_empty().id(), world.spawn_empty().id(), world.spawn_empty().id());
    assert_eq!(sc.tows.towee_of(a), None);
    sc.tows.set(a, b, true);
    sc.tows.set(a, b, true);
    assert_eq!(sc.tows().iter().filter(|t| **t == (a, b)).count(), 1, "one link per pair");
    assert_eq!(sc.tows.towee_of(a), Some(b));
    sc.tows.set(c, b, true);
    sc.tows.break_tower(a);
    assert_eq!(sc.tows.towee_of(a), None);
    assert_eq!(sc.tows(), &[(c, b)], "other towers keep their links");
    sc.tows.set(c, b, false);
    assert!(sc.tows().is_empty());
}

/// A dock release removes the link between docker and dockee: docking at the own tower ends the tow, docking elsewhere leaves it.
#[test]
fn releasing_a_dock_at_the_own_tower_ends_the_tow_only_there() {
    let data = serde_json::json!({"rules": [], "ships": [], "volumes": null, "environment": {}});
    let mut sc = Script::new(&data, Value::Null);
    let mut world = World::new();
    let (tower, towee, tender) = (world.spawn_empty().id(), world.spawn_empty().id(), world.spawn_empty().id());
    sc.tows.set(tower, towee, true);
    sc.tows.break_between(towee, tender);
    assert_eq!(sc.tows(), &[(tower, towee)], "a dock at another tender leaves the tow");
    sc.tows.break_between(towee, tower);
    assert!(sc.tows().is_empty(), "the towee docking at its tower ends the tow");
    sc.tows.set(tower, towee, true);
    sc.tows.break_between(tower, towee);
    assert!(sc.tows().is_empty(), "so does the tower docking at its towee");
}

/// The original has no run guard and no name check: a repeating rule keeps firing past ten passes in a row, and two rules with one name both run.
#[test]
fn repeating_rules_have_no_run_limit_and_rule_names_need_not_be_unique() {
    let ping = serde_json::json!([{"Type": "Play Special Effect", "File Name": "Ping", "Play As Dialog": "FALSE"}]);
    let data = serde_json::json!({"rules": [
        {"name": "Same name", "Run Once": false, "conditions": [], "actions": ping},
        {"name": "Same name", "Run Once": false, "conditions": [], "actions": ping},
    ], "ships": [], "volumes": null, "environment": {}});
    let mut sc = Script::new(&data, Value::Null);
    let mut sounds = 0;
    for _ in 0..25 {
        let (fx, _) = sc.step(&[], 1.1, false);
        sounds += fx.iter().filter(|f| matches!(f, Fx::Sound(n) if n == "Ping")).count();
    }
    assert_eq!(sounds, 50, "both rules fire on each of 25 passes: no ten-in-a-row stop, no duplicate-name refusal");
}

#[test]
#[ignore = "needs imported assets"]
fn asteroid_setup_selects_named_groups_and_preserves_kill_attribution() {
    let m = crate::rules::BattleScript::load_id("mission01");
    let mut sc = m.script;
    let mut world = World::new();
    let mut belt = unit("Asteroid_Large", "Asteroid Belt", Vec3::ZERO);
    belt.e = world.spawn_empty().id();
    let mut montressor = unit("Asteroid_Med", "Montressor Asteroids", Vec3::ZERO);
    montressor.e = world.spawn_empty().id();
    let mut effects = vec![];
    for r in m.data["rules"].as_array().unwrap() {
        for action in r["actions"].as_array().unwrap().iter().filter(|a| a["Type"] == "Setup Asteroid Belt") {
            sc.act(action, &[belt.clone(), montressor.clone()], &mut effects, "test");
        }
    }
    assert!(effects.iter().any(|e| matches!(e, Fx::Asteroids { units, speed: [0.0, 0.0], tumble: [0.5, 0.9], .. } if units == &[belt.e])));
    assert!(effects.iter().any(|e| matches!(e, Fx::Asteroids { units, tumble: [0.5, 0.75], .. } if units == &[montressor.e])));
    sc.kills.insert((PLAYER.into(), true), 1);
    assert!(sc.cond(&serde_json::json!({"Type":"Player Killed A Object", "Player Name":PLAYER, "World Object Type":"Asteroid"}), &[], false));
}

#[test]
#[ignore = "needs imported assets"]
fn all_rule_condition_and_action_types_are_handled() {
    let m = crate::rules::BattleScript::load_id("mission01");
    let mut s = m.script;
    let w = vec![unit("RLS Comet", PLAYER, Vec3::ZERO)];
    let mut out = vec![];
    for r in m.data["rules"].as_array().unwrap() {
        for c in r["conditions"].as_array().unwrap() {
            s.cond(c, &w, false);
        }
        for a in r["actions"].as_array().unwrap() {
            s.act(a, &w, &mut out, "test");
        }
    }
    assert!(s.warned.iter().all(|x| x.starts_with("formations")), "unhandled: {:?}", s.warned);
}
/// Convoy Raid's own script (maps/convoy_raid/script.json): points by team for convoy kills (credited to the killer's team),
/// per-unit arrivals in the safety area, and each event scored once by its repeating rule.
#[test]
#[ignore = "needs imported assets"]
fn convoy_raid_scores_team_points_once_per_event() {
    let Some(data) = crate::data::try_json(&crate::assets_dir().join("maps/convoy_raid/script.json")) else { return };
    let mut s = Script::new(&data, Value::Null);
    let (navy, pirates) = ("IDGS_TPTEAMNAMES_NAVY", "IDGS_TPTEAMNAMES_PIRATES");
    s.set_teams(vec![(navy.into(), vec!["Navy1".into(), "convoys".into()]), (pirates.into(), vec!["pirate1".into()])]);
    let mut world = World::new();
    let safety = s.volume("convoy safety area").centroid().unwrap();
    let ship = |world: &mut World, id: i64, name: &str| Unit { e: world.spawn_empty().id(), id, ..unit(name, "convoys", Vec3::new(5000.0, 0.0, 5000.0)) };
    // convoy 1: SS Labrador 127 .. SS Nova Scotia 130
    let mut w: Vec<Unit> = (127..=130).map(|id| ship(&mut world, id, "convoy ship")).collect();
    s.tag(&mut w);
    let pts = |s: &Script, t: &str| s.team_points.get(t).copied().unwrap_or(0);
    s.step(&w, 0.1, false);
    assert_eq!((pts(&s, navy), pts(&s, pirates)), (0, 0));
    // two convoy ships reach safety: +100 each, one per rule firing, never again for the same ship
    for u in &mut w[..2] {
        u.pos = Vec3::new(safety.x, 0.0, -safety.y);
    }
    for _ in 0..4 {
        s.step(&w, 0.1, false);
    }
    assert_eq!(pts(&s, navy), 200);
    // a pirate sinks one (+50 to the pirates); the Navy sinking another is a screw-up (+70 to the pirates)
    w[2].alive = false;
    s.record_destroyed("pirate1", w[2].e);
    w[3].alive = false;
    s.record_destroyed("Navy1", w[3].e);
    for _ in 0..3 {
        s.step(&w, 0.1, false);
    }
    assert_eq!((pts(&s, navy), pts(&s, pirates)), (200, 120));
    assert!(s.cond(&serde_json::json!({"Type": "Team has X points", "Team Name": pirates, "Points": 120}), &w, false));
    assert!(!s.cond(&serde_json::json!({"Type": "Team has X points", "Team Name": pirates, "Points": 400}), &w, false));
}

/// Every condition and action the skirmish maps' own scripts use is handled, their end rules included.
#[test]
#[ignore = "needs imported assets"]
fn skirmish_script_rule_types_are_handled() {
    let w = vec![unit("RLS Comet", PLAYER, Vec3::ZERO)];
    for map in [
        "ambush",
        "bayles_stand",
        "border_dispute",
        "convoy_raid",
        "diablo_straight",
        "dragons_nest",
        "iron_war",
        "locusts",
        "mousetrap",
        "red_rover",
        "shadow_dance",
        "storm_front",
        "the_maw",
        "zemyatin",
    ] {
        let Some(data) = crate::data::try_json(&crate::assets_dir().join(format!("maps/{map}/script.json"))) else { return };
        let mut s = Script::new(&data, Value::Null);
        let mut out = vec![];
        for r in data["rules"].as_array().unwrap() {
            for c in r["conditions"].as_array().unwrap() {
                s.cond(c, &w, false);
            }
            for a in r["actions"].as_array().unwrap() {
                s.act(a, &w, &mut out, "test");
            }
        }
        // PROVISIONAL gaps, one map each: Locusts' 'Team Member Enters Volume'.
        assert!(s.warned.iter().all(|x| x.contains("Team Member Enters Volume")), "{map}: unhandled {:?}", s.warned);
    }
}

/// #939 step 8: the retail skirmish maps end through their own scripts. On every map whose end rules wait for the game to be complete
/// (or a team to have no ships), a battle where only the human's ship is left afloat ends within a few seconds with the human among the winners.
#[test]
#[ignore = "needs imported assets"]
fn retail_skirmish_scripts_end_through_their_rules() {
    let mut checked = 0;
    for map in ["border_dispute", "diablo_straight", "dragons_nest", "iron_war", "mousetrap", "red_rover", "shadow_dance", "storm_front", "the_maw", "zemyatin"] {
        let dir = crate::assets_dir().join(format!("maps/{map}"));
        let (Some(data), Some(doc)) = (crate::data::try_json(&dir.join("script.json")), crate::data::try_json(&dir.join("map.json"))) else { return };
        let text = data.to_string();
        if !["Skirmish Game Complete", "Team Game Complete", "Team X has no ships"].iter().any(|c| text.contains(c)) {
            continue;
        }
        let players: Vec<String> = doc["players"].as_array().unwrap().iter().filter(|p| p["playable"] == true).filter_map(|p| p["name"].as_str().map(String::from)).collect();
        let human = players[0].clone();
        let w: Vec<Unit> = players.iter().enumerate().map(|(i, p)| Unit { alive: i == 0, speed: Some(0.0), ..unit(&format!("ship {i}"), p, Vec3::ZERO) }).collect();
        let mut s = Script::new(&data, Value::Null);
        s.set_teams(crate::rules::map_teams(&doc));
        s.set_humans(vec![human.as_str().into()]);
        for _ in 0..50 {
            s.step(&w, 0.1, false);
        }
        let ended = s.ended.clone().unwrap_or_else(|| panic!("{map}: the rules did not end the battle"));
        assert!(ended.for_player(&human).0, "{map}: {human} is not among the winners {:?}", ended.winners);
        checked += 1;
    }
    assert!(checked >= 8, "only {checked} maps end on a complete game");
}

/// A script with no rules of its own, for evaluating single rule records against the given media.
fn bare_script(data: Value, media: Value) -> Script {
    let data = serde_json::json!({"rules": [], "ships": [], "volumes": data, "environment": {}});
    Script::new(&data, media)
}

/// #939 step 8: 'Goto Next Level' ends the battle with the human players as the winners, at the end of the step.
#[test]
fn goto_next_level_makes_the_human_players_the_winners() {
    let mut sc = bare_script(Value::Null, Value::Null);
    sc.act(&serde_json::json!({"Type": "Goto Next Level", "World": "Mission03.twt"}), &[], &mut vec![], "test");
    assert_eq!(sc.won(), None, "decided at the end of the step");
    sc.step(&[], 0.1, false);
    assert_eq!(sc.won(), Some(true));
    assert_eq!(sc.ended.as_ref().map(|e| e.summary), Some(true));
}

#[test]
fn set_ship_name_labels_the_group_from_the_media_string() {
    let mut sc = bare_script(Value::Null, serde_json::json!({"ship_names": {"KEY_SILVER": "Robot Silver"}}));
    let mut world = World::new();
    let mut silver = unit("The Argentum", "Robot Silver", Vec3::ZERO);
    silver.e = world.spawn_empty().id();
    let mut out = vec![];
    let act = serde_json::json!({"Type": "Set Ship Name", "Group/Unit Name": "Robot Silver", "New Ship Name": "KEY_SILVER"});
    sc.act(&act, std::slice::from_ref(&silver), &mut out, "test");
    assert!(matches!(&out[..], [Fx::Label(u, t)] if u == &[silver.e] && t == "Robot Silver"));
    // Unknown string keys are reported, not shown raw.
    let mut out = vec![];
    sc.act(&serde_json::json!({"Type": "Set Ship Name", "Group/Unit Name": "Robot Silver", "New Ship Name": "NOPE"}), &[silver], &mut out, "test");
    assert!(out.is_empty() && sc.warned.contains("ship name 'NOPE'"));
}

#[test]
fn top_speed_percentage_caps_the_named_ships_throttle() {
    let mut sc = bare_script(Value::Null, Value::Null);
    let mut world = World::new();
    let mut player = unit("RLS Comet", PLAYER, Vec3::ZERO);
    player.e = world.spawn_empty().id();
    let mut out = vec![];
    let act = serde_json::json!({"Type": "Set Ship Top Speed Percentage", "Group Name": PLAYER, "Throttle Speed": 0.15});
    sc.act(&act, std::slice::from_ref(&player), &mut out, "test");
    assert!(matches!(&out[..], [Fx::Throttle(u, v)] if u == &[player.e] && (*v - 0.15).abs() < 1e-6));
}

#[test]
#[ignore = "needs imported assets"]
fn unit_within_any_nebula_uses_the_setup_polygons() {
    // Mission 1's only nebula is the 'Clarke' polygon (game x, y); its vertex average lies inside it.
    let m = crate::rules::BattleScript::load_id("mission01");
    let Vec2 { x, y } = Region::from_json(&m.data["volumes"]["Clarke"]).centroid().unwrap();
    let mut world = World::new();
    let mut ship = unit("RLS Comet", PLAYER, Vec3::new(x, 0.0, -y));
    ship.e = world.spawn_empty().id();
    let cond = serde_json::json!({"Type": "Unit is Within any Nebula", "Unit Name": PLAYER});
    let mut sc = m.script;
    assert!(sc.nebulae.len() == 1, "one nebula in mission 1");
    assert!(sc.cond(&cond, std::slice::from_ref(&ship), false));
    ship.pos = Vec3::new(1.0e6, 0.0, 0.0);
    assert!(!sc.cond(&cond, &[ship], false));
}

#[test]
#[ignore = "needs imported assets"]
fn whales_receive_paths_visibility_and_reprimand_after_attack() {
    let mut sc = script();
    let mut world = World::new();
    let mut player = unit("RLS Comet", PLAYER, Vec3::ZERO);
    player.e = world.spawn_empty().id();
    let mut whale = unit("Whales", "Whales", Vec3::X * 100.0);
    whale.e = world.spawn_empty().id();
    whale.groups = vec!["Whales".into()];
    // As spawned: owned by its group until 'Assign Ownership to Whales' hands it to the Whales player.
    let mut second_group = unit("Whales 2", "Whales 2", Vec3::X * 150.0);
    second_group.groups = vec!["Whales 2".into()];
    second_group.e = world.spawn_empty().id();
    let units = [player, whale, second_group];
    assert_eq!(members(&units, "Whales").len(), 1);
    assert_eq!(members(&units, "Whales 2").len(), 1);
    sc.init_done = true;
    sc.flags.insert("All Ships @ Nebula".into(), true);
    let (effects, _) = sc.step(&units, 0.1, false);
    assert!(effects.iter().any(|f| matches!(f, Fx::Path { units: u, path, looping: true, .. } if u.contains(&units[1].e) && path == "Space Whale Path")));
    assert!(effects.iter().any(|f| matches!(f, Fx::Velocity(u, v) if u.contains(&units[1].e) && *v == 12.0)));
    assert!(effects.iter().any(|f| matches!(f, Fx::Visible(u, true) if u.contains(&units[1].e))));
    assert!(sc.hostile(PLAYER, "Whales"));
    sc.record_fire(units[0].e, Some(units[1].e));
    sc.step(&units, 0.1, false);
    assert!(sc.timers.contains_key("WhaleTimer"));
    sc.step(&units, 3.1, false);
    assert!(!sc.hostile(PLAYER, "Whales"));
    assert!(sc.queue.iter().any(|s| s == "M01AMELIA06") || sc.speaking.as_ref().is_some_and(|s| s.0 == "M01AMELIA06"));
}
#[test]
#[ignore = "needs imported assets"]
fn world_init_sets_flags_objective_and_timers_then_world_timer_starts_fleets() {
    let mut s = script();
    let w = vec![unit("RLS Comet", PLAYER, Vec3::ZERO), unit("RLS Sovereign", "Big Ships (Blue Team)", Vec3::X)];
    let (fx, _) = s.step(&w, 0.1, true);
    assert!(s.flags["Player Ships Exists"] && !s.flags["Ships Start Around Archapeligo"]);
    assert_eq!(s.point, Some(0));
    assert!(s.timers.contains_key("World Timer"));
    assert!(fx.iter().any(|f| matches!(f, Fx::Path { path, .. } if path == "Jim Arriving @ Start of Mission")));
    assert!(!s.music.is_empty());
    // timers do not run during the opening briefing: no fleet moves yet
    let (fx, _) = s.step(&w, 47.0, true);
    assert!(!fx.iter().any(|f| matches!(f, Fx::Path { path, .. } if path == "Big Ships (Blue Team)")));
    // the Blue fleet leaves at world timer > 46
    let (fx, _) = s.step(&w, 47.0, false);
    assert!(fx.iter().any(|f| matches!(f, Fx::Path { path, .. } if path == "Big Ships (Blue Team)")));
    assert!(!fx.iter().any(|f| matches!(f, Fx::Path { path, .. } if path == "Small Ships Path Through Archipelago")));
    let (fx, _) = s.step(&w, 5.0, false);
    assert!(fx.iter().any(|f| matches!(f, Fx::Path { path, .. } if path == "Small Ships Path Through Archipelago")));
    assert!(s.flags["Ships Start Around Archapeligo"]);
}
#[test]
#[ignore = "needs imported assets"]
fn alliances_hold_fire_and_run_once() {
    let mut s = script();
    assert!(s.hostile("Pirate Schooner", PLAYER) && !s.hostile(PLAYER, "Big Ships (Blue Team)"));
    let mut out = vec![];
    let w = vec![unit("RLS Comet", PLAYER, Vec3::ZERO)];
    let a =
        serde_json::json!({"Type": "Set alliance between PlayerA and PlayerB to TRUE/FALSE", "PLAYER A": PLAYER, "PLAYER B": "Big Ships (Blue Team)", "SET ALLIANCE TO": "FALSE"});
    s.act(&a, &w, &mut out, "t");
    assert!(s.hostile(PLAYER, "Big Ships (Blue Team)"));
    let a =
        serde_json::json!({"Type": "Set alliance between PlayerA and PlayerB to TRUE/FALSE", "PLAYER A": PLAYER, "PLAYER B": "Big Ships (Blue Team)", "SET ALLIANCE TO": "TRUE"});
    s.act(&a, &w, &mut out, "t");
    assert!(!s.hostile(PLAYER, "Big Ships (Blue Team)"));
}
#[test]
#[ignore = "needs imported assets"]
fn every_mission_loads_and_aliases_the_player_group() {
    for n in 1..=13 {
        let m = crate::rules::BattleScript::load_id(&format!("mission{n:02}"));
        assert!(!m.script.player().is_empty(), "mission {n}");
        if m.script.player() != PLAYER {
            assert!(!m.data["rules"].to_string().is_empty());
            assert!(m.script.rules.iter().all(|r| !format!("{:?}{:?}", r.conds, r.acts).contains(PLAYER)), "mission {n} keeps the Player0 alias");
        }
    }
}
#[test]
#[ignore = "needs imported assets"]
fn dock_rules_emit_effects_and_read_the_docked_relation() {
    let mut s = script();
    let (mut a, mut b) = (unit("Schooner", "Schooner1", Vec3::ZERO), unit("Camp", "Norville", Vec3::X));
    let mut world = World::new();
    (a.e, b.e) = (world.spawn_empty().id(), world.spawn_empty().id());
    let w = [a.clone(), b.clone()];
    let mut out = vec![];
    s.act(&serde_json::json!({"Type": "Dock Ships", "Docking Group": "Schooner1", "Target to Dock to": "Norville"}), &w, &mut out, "t");
    s.act(&serde_json::json!({"Type": "Set Dock Time", "Docking GroupUnit": "Schooner1", "Dock Time": 300.0}), &w, &mut out, "t");
    assert!(matches!(&out[0], Fx::Dock(d, t) if d == &[a.e] && t == &[b.e]));
    assert!(matches!(&out[1], Fx::DockTime(u, secs) if u == &[a.e] && *secs == 300.0));
    let c = serde_json::json!({"Type": "Group/Unit Is Docked", "Dockers Group/Unit Name": "Schooner1", "Targets Group/Unit Name": "Norville"});
    assert!(!s.cond(&c, &w, false));
    // The docker's dock routine says what it is docked with (`docking::Docker::docked_with`).
    let docked = [Unit { docked_at: Some(b.e), ..a.clone() }, b.clone()];
    assert!(s.cond(&c, &docked, false));
    let elsewhere = [Unit { docked_at: Some(a.e), ..a.clone() }, b.clone()];
    assert!(!s.cond(&c, &elsewhere, false));
}
#[test]
#[ignore = "needs imported assets"]
fn boarding_feeds_team_capture_not_the_lifeboat_capture_count() {
    let mut s = crate::rules::BattleScript::load_id("mission06").script;
    let mut world = World::new();
    let mut thief = unit("The Little Thief", "PirateRunner", Vec3::ZERO);
    thief.e = world.spawn_empty().id();
    let pvp = serde_json::json!({"Type": "Player Vs Player capture count", "Player Name A": "PlayerStart", "Player Name B": "PirateRunner", "Equivalence": "Greater Than", "Number Of Captures": 0});
    let team = serde_json::json!({"Type": "Team has captured a ship from Group/Unit", "Team Name": "IDGS_TPTEAMNAMES_TEAM_1", "Group/Unit": "PirateRunSloop,The Little Thief", "Number Of Captures": 0});
    assert!(!s.cond(&pvp, &[thief.clone()], false) && !s.cond(&team, &[thief.clone()], false));
    // boarding.rs reports a ship capture: the unit now belongs to its captor but still counts as taken from the group
    s.record_capture("PlayerStart", thief.e);
    thief.owner = "PlayerStart".into();
    thief.groups = vec!["PirateRunSloop".into()];
    assert!(s.cond(&team, &[thief.clone()], false));
    assert!(!s.cond(&pvp, &[thief], false), "boarding does not increment the lifeboat table");
    // the lifeboat route of the same rule: the table counts, exactly (collector, owner), no ally sharing
    s.lifeboat_saved("PlayerStart", "PirateRunner");
    assert!(s.cond(&pvp, &[], false));
    let eq = |n: u32, eq: &str, a: &str| serde_json::json!({"Type": "Player Vs Player capture count", "Player Name A": a, "Player Name B": "PirateRunner", "Equivalence": eq, "Number Of Captures": n});
    assert!(
        s.cond(&eq(1, "Equal To", "PlayerStart"), &[], false)
            && s.cond(&eq(2, "Less Than", "PlayerStart"), &[], false)
            && !s.cond(&eq(1, "Greater Than", "PlayerStart"), &[], false)
    );
    assert!(!s.cond(&eq(0, "Greater Than", "FoundCutter"), &[], false), "an ally's own count is separate");
    assert!(!s.cond(&eq(0, "Greater Than", "Nobody"), &[], false), "an unknown player is false");
    assert!(!s.cond(&eq(1, "Roughly", "PlayerStart"), &[], false), "an unknown comparison is false");
}
/// #941: mission 6's two routes to the Little Thief each fire their own rule: boarding it starts the capture pause through 'Team has
/// captured' (PirateCapture1), picking up its lifeboat through 'Player Vs Player capture count' (PirateCapture1alt).
#[test]
#[ignore = "needs imported assets"]
fn mission06_little_thief_routes_fire_their_own_rules() {
    let run = |route: &dyn Fn(&mut Script, &mut Unit)| {
        let mut s = crate::rules::BattleScript::load_id("mission06").script;
        let mut thief = Unit { groups: vec!["PirateRunSloop".into()], ..unit("The Little Thief", "PirateRunner", Vec3::ZERO) };
        thief.e = World::new().spawn_empty().id();
        s.step(&[thief.clone()], 0.1, true);
        s.step(&[thief.clone()], 0.1, false);
        assert!(!s.timers.contains_key("CapturePause"), "nothing taken yet");
        route(&mut s, &mut thief);
        s.step(&[thief], 0.1, false);
        let fired = |name: &str| s.rules.iter().zip(&s.runs).any(|(r, runs)| r.name.trim() == name && runs.count > 0);
        (s.timers.contains_key("CapturePause"), fired("PirateCapture1"), fired("PirateCapture1alt"))
    };
    let boarded = run(&|s, thief| {
        s.record_capture("PlayerStart", thief.e);
        thief.owner = "PlayerStart".into();
    });
    assert_eq!(boarded, (true, true, false), "boarding: the team-capture rule, not the lifeboat count");
    let saved = run(&|s, _| s.lifeboat_saved("PlayerStart", "PirateRunner"));
    assert_eq!(saved, (true, false, true), "a lifeboat pickup: the capture count rule");
}
/// #941: mission 12's 'ParliamentCaptured' reads the lifeboat tally only. The Procs boarding the Royal Palace (a base) does not end the
/// mission by itself; the palace's mission section destroyed still does, and so would a Royal Palace lifeboat picked up by the Procs.
#[test]
#[ignore = "needs imported assets"]
fn mission12_boarding_the_palace_does_not_end_the_mission() {
    let start = || {
        let mut s = crate::rules::BattleScript::load_id("mission12").script;
        let mut world = World::new();
        let jim = Unit { primary: true, e: world.spawn_empty().id(), ..unit("Jim", s.player(), Vec3::ZERO) };
        // the palace: TWT id 10 (group 'Parliament'), owner RoyalPalace, its mission section intact
        let palace = Unit { owner: "RoyalPalace".into(), vital: Some([Some(0.0), None, None, Some(0.0)]), ..Unit::new(world.spawn_empty().id(), 10, Vec3::ZERO) };
        let mut w = vec![jim, palace];
        s.tag(&mut w);
        s.step(&w, 0.1, true);
        s.step(&w, 0.1, false);
        assert!(s.ended.is_none(), "the battle runs");
        (s, w)
    };
    let (mut s, mut w) = start();
    s.record_capture("Procs2", w[1].e);
    w[1].owner = "Procs2".into();
    for _ in 0..20 {
        s.step(&w, 0.1, false);
    }
    assert!(s.ended.is_none(), "a boarded palace ends nothing by itself");
    w[1].vital = Some([Some(0.0), None, None, Some(1.0)]);
    s.step(&w, 0.1, false);
    assert_eq!(s.won(), Some(false), "its mission section destroyed is still the defeat");
    let (mut s, w) = start();
    s.lifeboat_saved("Procs", "RoyalPalace");
    s.step(&w, 0.1, false);
    assert_eq!(s.won(), Some(false), "the capture count's own source still ends it");
}
#[test]
#[ignore = "needs imported assets"]
fn player_has_no_lifeboats_follows_the_owners_of_existing_boats() {
    let mut m1 = script();
    let none = serde_json::json!({"Type": "Player has no lifeboats", "Player Name": "Pirate Schooner"});
    assert!(m1.cond(&none, &[], false), "true before any lifeboat exists");
    m1.set_lifeboat_owners(vec!["Pirate Schooner".into(), "Pirate Schooner".into()]);
    assert!(!m1.cond(&none, &[], false));
    assert!(m1.cond(&serde_json::json!({"Type": "Player has no lifeboats", "Player Name": "Small Ships (Red Team)"}), &[], false), "other owners' boats do not count");
    m1.set_lifeboat_owners(vec!["Pirate Schooner".into()]);
    assert!(!m1.cond(&none, &[], false), "one boat is still one");
    m1.set_lifeboat_owners(vec![]);
    assert!(m1.cond(&none, &[], false), "true after the last is collected");
    m1.set_lifeboat_owners(vec!["Nobody".into()]);
    assert!(m1.cond(&serde_json::json!({"Type": "Player has no lifeboats", "Player Name": "Nobody"}), &[], false), "an unknown player is true");
}
#[test]
#[ignore = "needs imported assets"]
fn local_player_scores_only_for_boats_of_players_it_is_not_allied_with() {
    let mut m1 = script(); // player "Player0 Group": allied with 'Navy Tenders', hostile to 'Pirate Schooner'
    m1.lifeboat_saved(PLAYER, "Pirate Schooner");
    assert_eq!(m1.score, 2);
    m1.lifeboat_saved(PLAYER, "Navy Tenders");
    m1.lifeboat_saved(PLAYER, PLAYER);
    m1.lifeboat_saved("Navy Tenders", "Pirate Schooner");
    assert_eq!(m1.score, 2, "allied, own and AI collections score nothing");
    assert_eq!(
        (m1.lifeboats_saved_by(PLAYER, "Pirate Schooner"), m1.lifeboats_saved_by("Navy Tenders", "Pirate Schooner"), m1.lifeboats_saved_by(PLAYER, PLAYER)),
        (1, 1, 1),
        "but the table counts them"
    );
}
#[test]
#[ignore = "needs imported assets"]
fn set_lifeboat_creation_state_targets_the_named_ships() {
    let mut s = script();
    let mut world = World::new();
    let mut warrior = unit("Warrior", "Pirate Schooner", Vec3::ZERO);
    let mut other = unit("RLS Explorer", "Small Ships (Red Team)", Vec3::X);
    warrior.e = world.spawn_empty().id();
    other.e = world.spawn_empty().id();
    let w = [warrior.clone(), other.clone()];
    let mut out = vec![];
    s.act(&serde_json::json!({"Type": "Set Lifeboat Creation State", "Group Name": "Pirate Schooner,Warrior", "Boolean": "TRUE"}), &w, &mut out, "t");
    s.act(&serde_json::json!({"Type": "Set Lifeboat Creation State", "Group Name": "Small Ships (Red Team)", "Boolean": "FALSE"}), &w, &mut out, "t");
    assert!(matches!(&out[0], Fx::Lifeboats(u, true) if u == &[warrior.e]));
    assert!(matches!(&out[1], Fx::Lifeboats(u, false) if u == &[other.e]));
}
#[test]
#[ignore = "needs imported assets"]
fn skip_to_tender_then_volume_and_dock_progress_the_mission() {
    let mut s = script();
    let mut world = World::new();
    let mut w = vec![
        unit("RLS Comet", PLAYER, Vec3::new(975.0, 0.0, -608.0)),
        unit("RLS Explorer", "Small Ships (Red Team)", Vec3::new(905.0, 0.0, -600.0)),
        unit("RLS Bounty", "Navy Tenders", Vec3::new(1076.0, 0.0, -608.0)),
    ];
    for u in &mut w {
        u.e = world.spawn_empty().id();
    }
    s.step(&w, 0.1, true); // world init, as during the opening
    s.skip_to_tender();
    let (fx, _) = s.step(&w, 0.1, false);
    assert!(!fx.iter().any(|f| matches!(f, Fx::Path { path, .. } if path.contains("Archipelago"))), "earlier story rules stay skipped");
    assert!(s.task_active("Dock With Tender") && s.played.is_empty() && s.queue.contains(&"M01JIM00E".to_string()));
    w[0].docked_at = Some(w[2].e);
    s.step(&w, 0.1, false);
    assert_eq!(s.flags.get("Player Has Docked w/ Weapons Tender"), Some(&true));
    assert!(s.queue.contains(&"M01AMELIA12".to_string()));
    assert!(!s.task_active("Dock With Tender") && s.task_active("Destroy Asteroids"));
}
#[test]
#[ignore = "needs imported assets"]
fn destroyed_exit_and_stopped_timer_rules() {
    let mut s = script();
    let mut dead = unit("Ravage", "Pirates", Vec3::ZERO);
    dead.alive = false;
    let c = serde_json::json!({"Type": "Group Destroyed", "Group Name": "Pirates"});
    assert!(s.cond(&c, &[dead], false));
    assert!(!s.cond(&c, &[unit("Ravage", "Pirates", Vec3::ZERO)], false));
    let mut out = vec![];
    s.act(&serde_json::json!({"Type": "Start Timer", "Timer Name": "T"}), &[], &mut out, "t");
    s.act(&serde_json::json!({"Type": "Stop Timer", "Timer Name": "T"}), &[], &mut out, "t");
    s.step(&[], 5.0, false);
    assert_eq!(s.timer("T"), Some(0.0));
}
#[test]
#[ignore = "needs imported assets"]
fn volumes_timers_and_speech_conditions() {
    let mut s = script();
    let vol = s.volumes["Meet @ Clarke"].clone();
    let pts: Vec<(f32, f32)> = vol.0.iter().map(|v| (v.x, v.y)).collect();
    let (x0, x1) = (pts.iter().map(|p| p.0).fold(f32::MAX, f32::min), pts.iter().map(|p| p.0).fold(f32::MIN, f32::max));
    let (y0, y1) = (pts.iter().map(|p| p.1).fold(f32::MAX, f32::min), pts.iter().map(|p| p.1).fold(f32::MIN, f32::max));
    let inner = (0..20)
        .flat_map(|i| (0..20).map(move |j| (i, j)))
        .map(|(i, j)| Vec3::new(x0 + (x1 - x0) * (i as f32 + 0.5) / 20.0, 0.0, -(y0 + (y1 - y0) * (j as f32 + 0.5) / 20.0)))
        .find(|p| in_volume(&vol, *p))
        .expect("a point inside the volume");
    let w = vec![unit("RLS Comet", PLAYER, inner)];
    let c = serde_json::json!({"Type": "Enter Volume", "Group Name": "Player0 Group,HUMAN CONTROLLED COMMAND SHIP", "Volume Name": "Meet @ Clarke"});
    assert!(s.cond(&c, &w, false));
    assert!(!s.cond(&c, &[unit("RLS Comet", PLAYER, Vec3::splat(9999.0))], false));
    let t = serde_json::json!({"Type": "Timer Condition", "Timer Name": "T", "Equivalence": "Greater Than", "Time in seconds": 2});
    assert!(!s.cond(&t, &w, false));
    s.timers.insert("T".into(), 3.0);
    assert!(s.cond(&t, &w, false));
    let sp = serde_json::json!({"Type": "Speech Event Played Once", "Speech Event Name": "M01AMELIA04"});
    assert!(!s.cond(&sp, &w, false));
    s.queue_speech("M01AMELIA04");
    let (_, v) = s.step(&w, 0.1, false);
    assert_eq!(v.as_deref(), Some("M01AMELIA04"));
    s.step(&w, 60.0, false);
    assert!(s.cond(&sp, &w, false));
}
#[test]
#[ignore = "needs imported assets"]
fn speech_events_play_their_twt_file_and_lines_without_audio_still_complete() {
    let mut s = script();
    let w = vec![unit("RLS Comet", PLAYER, Vec3::ZERO)];
    // The TWT speech list maps event M01AMELIA13A to sound M01AMELIA13b (and its own talking head).
    s.queue_speech("M01AMELIA13A");
    let (_, v) = s.step(&w, 0.1, false);
    assert_eq!(v.as_deref(), Some("M01AMELIA13b"));
    assert_eq!(s.face(), Some("TalkingHead_Character_Amelia_Angry"));
    s.step(&w, 30.0, false);
    assert!(s.played.contains("M01AMELIA13A"));
    s.media["speech"]["Silent"] = serde_json::json!({"text": "No file.", "duration": null});
    s.queue.clear(); // rules fired by the steps above may have queued lines
    s.speaking = None;
    s.queue_speech("Silent");
    let (_, v) = s.step(&w, 0.1, false);
    assert!(v.is_none() && s.subtitle == "No file.");
    s.step(&w, 30.0, false);
    assert!(s.played.contains("Silent"));
}

#[test]
#[ignore = "needs imported assets"]
fn twt_groups_alliances_and_setup_stances_drive_later_missions() {
    let m = crate::rules::BattleScript::load_id("mission03");
    let sc = m.script;
    let mut world = World::new();
    // Ships 247 and 362 form the TWT group 'Pirate Barque & Sloop' but are owned by the 'Pirate Silver' player.
    let mut w: Vec<Unit> = [247, 362, 44].into_iter().map(|id| Unit { id, e: world.spawn_empty().id(), ..unit("x", "Pirate Silver", Vec3::ZERO) }).collect();
    sc.tag(&mut w);
    assert_eq!(members(&w, "Pirate Barque & Sloop").len(), 2);
    assert_eq!(members(&w, "Pirate Silver").len(), 1, "the named group must shadow the same-named player");
    assert!(!sc.answers(247, "Pirate Silver", "x", false, "Pirate Silver"));
    assert!(sc.answers(44, "Pirate Silver", "x", false, "Pirate Silver"));
    w.retain(|u| u.id != 44);
    assert!(members(&w, "Pirate Silver").is_empty(), "an absent group must not fall back to all its owner's ships");
    w[0].owner = "Players Ship".into();
    sc.tag(&mut w);
    assert_eq!(members(&w, "Players Ship").len(), 1, "player selectors without a named group still follow ownership");
    // PlayerAllianceInfoVector: only 'Players Ship' and 'Navy' are allied; non-players are never hostile.
    assert!(sc.hostile("Players Ship", "Pirate Silver"));
    assert!(!sc.hostile("Players Ship", "Navy"));
    assert!(!sc.hostile("Players Ship", "NO PLAYER"));
    // '*State Init* Setup Ship' applies its AI stance to the placed ship (mission 2's SS Lady J is a dummy).
    let m2 = crate::rules::BattleScript::load_id("mission02");
    let mut sc2 = m2.script;
    let lady = Unit { id: 61, e: world.spawn_empty().id(), ..unit("SS Lady J", "Schooner2", Vec3::ZERO) };
    let (fx, _) = sc2.step(std::slice::from_ref(&lady), 0.1, false);
    assert!(fx.iter().any(|f| matches!(f, Fx::Stance(u, Stance::Dummy) if u == &[lady.e])));
}

#[test]
#[ignore = "needs imported assets"]
fn volume_entry_and_exit_track_transitions() {
    let mut sc = script();
    sc.volumes = HashMap::from([("V".to_string(), Region::from_json(&serde_json::json!([[0, 0], [10, 0], [10, 10], [0, 10]])))]);
    let mut w = vec![unit("a", "G", Vec3::new(50.0, 0.0, -5.0))];
    let enter = serde_json::json!({"Type": "Enter Volume", "Group Name": "G", "Volume Name": "V"});
    let exit = serde_json::json!({"Type": "Exit Volume", "Group Name": "G", "Volume Name": "V"});
    assert!(!sc.cond(&enter, &w, true));
    assert!(!sc.cond(&exit, &w, true));
    w[0].pos.x = 5.0;
    assert!(sc.cond(&enter, &w, true));
    assert!(!sc.cond(&enter, &w, true));
    assert!(!sc.cond(&exit, &w, true));
    w[0].pos.x = 50.0;
    assert!(sc.cond(&exit, &w, true));
    assert!(!sc.cond(&exit, &w, true));
}

#[test]
#[ignore = "needs imported assets"]
fn all_units_entered_once_remembers_members_that_left_again() {
    let mut sc = script();
    sc.volumes = HashMap::from([("V".to_string(), Region::from_json(&serde_json::json!([[0, 0], [10, 0], [10, 10], [0, 10]])))]);
    let mut world = World::new();
    let mut w = vec![unit("a", "G", Vec3::new(5.0, 0.0, -5.0)), unit("b", "G", Vec3::new(50.0, 0.0, -5.0))];
    w[0].e = world.spawn_empty().id();
    w[1].e = world.spawn_empty().id();
    let c = serde_json::json!({"Type": "All Units from Group have entered trigger volume Once", "Group Name": "G", "Volume Name": "V"});
    assert!(!sc.cond(&c, &w, false));
    w[0].pos.x = 50.0; // a leaves, b enters
    w[1].pos.x = 5.0;
    assert!(sc.cond(&c, &w, false));
}

/// Every rule type of missions 2-13 is interpreted except the features still missing (docs/re/campaign.md "Missions 2-13").
#[test]
#[ignore = "needs imported assets"]
fn later_missions_only_warn_about_known_missing_features() {
    let mut warned = std::collections::BTreeSet::new();
    for id in (2..=13).map(|n| format!("mission{n:02}")).chain(["tutorial".into(), "basic_tutorial".into()]) {
        let m = crate::rules::BattleScript::load_id(&id);
        let mut s = m.script;
        let w = vec![unit("x", PLAYER, Vec3::ZERO)];
        for r in m.data["rules"].as_array().unwrap() {
            for c in r["conditions"].as_array().unwrap() {
                s.cond(c, &w, false);
            }
            for a in r["actions"].as_array().unwrap() {
                s.act(a, &w, &mut vec![], "");
            }
        }
        warned.extend(s.warned.into_iter().map(|x| x.split(" in rule").next().unwrap().to_string()));
    }
    let known: [&str; 0] = [];
    let unknown: Vec<_> = warned.iter().filter(|x| !known.contains(&x.as_str()) && !x.starts_with("ship name")).collect();
    assert!(unknown.is_empty(), "unhandled: {unknown:?}");
}

#[test]
#[ignore = "needs imported assets"]
fn event_effects_and_special_effects_are_forwarded() {
    let mut s = crate::rules::BattleScript::load_id("mission02").script;
    let w = vec![unit("x", PLAYER, Vec3::ZERO)];
    let mut out = vec![];
    s.act(&serde_json::json!({"Type": "Create/Release Event Effect", "Point Set": "Moonfish", "Effect Name": "MoonFish", "Boolean State": "TRUE"}), &w, &mut out, "");
    s.act(&serde_json::json!({"Type": "Play Special Effect", "File Name": "BottleRocket_Pickup", "Play As Dialog": "FALSE"}), &w, &mut out, "");
    assert!(matches!(&out[0], Fx::Event(set, name, true) if set == "Moonfish" && name == "MoonFish"));
    assert!(matches!(&out[1], Fx::Sound(n) if n == "BottleRocket_Pickup"));
    assert!(crate::assets_dir().join(crate::audio::sound("BottleRocket_Pickup")).is_file());
    s.act(&serde_json::json!({"Type": "Open HUD Texture Overlay", "Texture Base Name": "Credit01"}), &w, &mut out, "");
    assert_eq!(s.overlay.as_deref(), Some("credit01"));
    assert!(crate::assets_dir().join("hud/overlay/credit01.png").is_file());
    s.act(&serde_json::json!({"Type": "Close HUD Texture Overlay"}), &w, &mut out, "");
    assert_eq!(s.overlay, None);
}

#[test]
fn polygons_skip_malformed_vertices_and_unknown_volumes_contain_nothing() {
    let square = Region::from_json(&serde_json::json!([[0, 0], [10, 0], "junk", [10, 10], [0], [0, 10]]));
    assert_eq!(square.len(), 4);
    assert!(square.contains(Vec2::new(5.0, 5.0)) && !square.contains(Vec2::new(15.0, 5.0)));
    assert_eq!(square.centroid(), Some(Vec2::new(5.0, 5.0)));
    assert!(Region::from_json(&Value::Null).centroid().is_none());
    let sc = bare_script(serde_json::json!({"Zone": [[0, 0], [10, 0], [10, 10], [0, 10], [null, 3]]}), Value::Null);
    assert!(sc.volume("No Such Volume").is_empty());
    assert!(leash(&sc, "No Such Volume", None, Vec3::new(1e6, 0.0, 0.0)).is_none());
    assert!(leash(&sc, "Zone", None, Vec3::new(5.0, 2.0, -5.0)).is_none(), "inside its zone");
    assert_eq!(leash(&sc, "Zone", None, Vec3::new(50.0, 2.0, -5.0)), Some(Vec3::new(5.0, 2.0, -5.0)), "outside: back to the centre");
}
#[test]
#[ignore = "needs imported assets"]
fn full_tutorial_camera_objective_clears_by_timer_or_by_leaving_the_start_area() {
    // No rule watches the camera: 'Try Out Camera' ends 30 s after line 03D, or when the ship leaves 'Player Wander @ Start'.
    for leave in [false, true] {
        let mut sc = crate::rules::BattleScript::load_id("tutorial").script;
        let mut p = unit("RLS Intrepid", sc.player(), Vec3::new(-1316.7, 0.0, 1407.8)); // the start, in Bevy axes
        p.groups = vec![sc.player().into()];
        p.primary = true;
        let mut units = [p];
        let active = |sc: &Script| sc.tasks.iter().any(|t| t.active && t.name == "Try Out Camera");
        let mut seen = false;
        for i in 0..1000 {
            if leave && seen {
                units[0].pos.x = -1200.0;
            }
            sc.step(&units, 0.25, false);
            seen |= active(&sc);
            if seen && sc.played.contains("MTUTAMELIA04") {
                assert!(!active(&sc));
                assert_eq!(sc.played.contains("MTUTAMELIA03E"), leave, "leave={leave} at t={}", i as f32 * 0.25);
                break;
            }
            assert!(i < 999, "tutorial stuck (leave={leave})");
        }
    }
}

#[test]
fn never_fired_lists_rules_that_did_not_fire_once_repeating_ones_included() {
    let timer = serde_json::json!({"Type": "Timer Condition", "Timer Name": "never started", "Equivalence": ">", "Time in seconds": 1});
    let data = serde_json::json!({"rules": [
        {"name": "Every frame", "Run Once": false, "conditions": [], "actions": []},
        {"name": "Waits ", "conditions": [timer], "actions": []},
        {"name": "Opening NIS 1", "conditions": [timer], "actions": []},
    ], "ships": [], "volumes": null, "environment": {}});
    let mut sc = Script::new(&data, Value::Null);
    sc.briefing_opening = true; // mission 1: briefing.rs plays the opening rules
    assert_eq!(sc.never_fired(), ["Every frame", "Waits"]);
    sc.step(&[], 0.1, false);
    assert_eq!(sc.never_fired(), ["Waits"]);
}

/// Only mission 1's opening rules are replaced by briefing.rs. Mission 8's "Opening NISb" (a World timer rule that plays the line ending
/// its opening cutscene) is an ordinary rule: skipping it left the mission in that cutscene for good.
#[test]
fn opening_nis_rules_run_in_missions_without_the_scripted_briefing() {
    let data = serde_json::json!({"rules": [
        {"name": "Init", "conditions": [{"Type": "World Initialize"}], "actions": [{"Type": "Start Timer", "Timer Name": "World timer"}]},
        {"name": "Opening NISb", "conditions": [{"Type": "Timer Condition", "Timer Name": "World timer", "Equivalence": "Greater Than", "Time in seconds": 1}],
         "actions": [{"Type": "Set Flag Action", "Flag Name": "spoken", "Boolean Value": "TRUE"}]},
    ], "ships": [], "volumes": null, "environment": {}});
    for briefing in [false, true] {
        let mut sc = Script::new(&data, Value::Null);
        sc.briefing_opening = briefing;
        for _ in 0..30 {
            sc.step(&[], 0.1, false);
        }
        assert_eq!(sc.flags.get("spoken").copied().unwrap_or(false), !briefing, "briefing_opening={briefing}");
    }
}

/// The dev autopilot's fallback: an unfired rule whose flag gate holds asks the player to enter its volume or shoot its group; a rule
/// behind an unmet flag, a fail rule and a speech-only warning ask for nothing (missions 4, 5 and 8 stalled without a point).
#[test]
fn wants_lists_what_open_rules_wait_for_the_player_to_do() {
    let vol = serde_json::json!([[100.0, 100.0], [200.0, 100.0], [200.0, 200.0], [100.0, 200.0]]);
    let enter = |name: &str, flag: bool, acts: Value| {
        serde_json::json!({"name": name, "conditions": [
            {"Type": "Flag Condition", "Flag Name": "go", "Boolean Value": if flag { "TRUE" } else { "FALSE" }},
            {"Type": "Enter Volume", "Group Name": "Player0 Group,HUMAN CONTROLLED COMMAND SHIP", "Volume Name": "Search"}], "actions": acts})
    };
    let set = serde_json::json!([{"Type": "Set Flag Action", "Flag Name": "found", "Boolean Value": "TRUE"}]);
    let data = serde_json::json!({"rules": [
        enter("Found Ships", false, set.clone()),
        enter("Locked", true, set.clone()),
        enter("FAIL Mission", false, set),
        enter("Wrong Way Speech", false, serde_json::json!([{"Type": "Play speech event", "Speech Event Name": "x"}])),
        {"name": "Warning Shot", "conditions": [{"Type": "Player has hit Group/Unit at least x Times", "Player Name": PLAYER, "Group/Unit Name": "Blockade", "Number Of Times Hit": 1}],
         "actions": [{"Type": "Set Flag Action", "Flag Name": "shot", "Boolean Value": "TRUE"}]},
    ], "ships": [], "volumes": {"Search": vol}, "environment": {}});
    let sc = Script::new(&data, Value::Null);
    let mut blockader = unit("Blockader", "Blockade", Vec3::new(500.0, 0.0, 0.0));
    blockader.e = Entity::from_raw_u32(7).unwrap();
    let shoot = blockader.e;
    let w = vec![unit("RLS Comet", PLAYER, Vec3::ZERO), blockader];
    // The volume's nearest corner (100, 100), 15 units in toward its centre.
    let corner = 100.0 + 15.0 / 2f32.sqrt();
    let got = sc.wants(&w);
    assert!(matches!(got[0], Want::Reach(v) if v.distance(Vec3::new(corner, 0.0, -corner)) < 1e-3), "{got:?}");
    assert_eq!(got[1..], [Want::Hit(shoot)]);
    // Mission 9's mortar target and mission 11's tow out of the black hole.
    let data2 = serde_json::json!({"rules": [
        {"name": "Ignite", "conditions": [{"Type": "Mission 9 - If Mortar explodes within Area", "Volume Name": "Search"}], "actions": [{"Type": "Start Timer", "Timer Name": "t"}]},
        {"name": "Towing", "conditions": [{"Type": "Is Ship In Tow", "Towing Group": "Player0 Group,HUMAN CONTROLLED COMMAND SHIP", "Target to Tow": "Blockade,Blockader", "Boolean": "TRUE"}],
         "actions": [{"Type": "Set Flag Action", "Flag Name": "towing", "Boolean Value": "TRUE"}]},
        {"name": "Saved", "conditions": [{"Type": "Exit Volume", "Group Name": "Blockade,Blockader", "Volume Name": "Search"}], "actions": [{"Type": "Set Flag Action", "Flag Name": "saved", "Boolean Value": "TRUE"}]},
    ], "ships": [], "volumes": {"Search": vol}, "environment": {}});
    let mut sc2 = Script::new(&data2, Value::Null);
    // The mortar aims at the volume's nearest corner (100, 100), 15 units inside.
    let inward = (Vec2::splat(100.0) + Vec2::splat(50.0).normalize() * 15.0).x;
    let (lob, towee) = (Want::Lob(Vec3::new(inward, 0.0, -inward)), w[1].e);
    let lobs = |v: &[Want]| v.iter().filter(|x| matches!(x, Want::Lob(_))).count();
    let got = sc2.wants(&w);
    assert_eq!((got[0], lobs(&got), *got.last().unwrap()), (lob, 1 + 64, Want::Tow(towee)), "nearest point, the grid, then the tow; nothing to leave");
    let mut inside = w.clone();
    inside[1].pos = Vec3::new(150.0, 0.0, -150.0);
    sc2.tows.0.push((inside[0].e, towee));
    let got = sc2.wants(&inside);
    assert_eq!(*got.last().unwrap(), Want::Leave(Vec3::new(150.0, 0.0, -150.0)), "towed and inside: pull it out");
    // Inside the volume already: only the shot is left.
    let w = vec![unit("RLS Comet", PLAYER, Vec3::new(150.0, 0.0, -150.0)), w[1].clone()];
    assert_eq!(sc.wants(&w), vec![Want::Hit(w[1].e)]);
}

/// "Player0 Group" is every ship the human owns, even where a TWT group named after the human holds only some of them. Mission 5:
/// TWT group "Player" is the starting two ships; the RLS Superior (TWT group "Jim") is handed to the player as command ship by a rule
/// mid-mission, and the warning shot rule asks whether "Player0 Group" is attacking the boats once that command ship has fired.
#[test]
fn the_player_group_is_every_ship_the_human_owns() {
    let data = serde_json::json!({"rules": [
        {"name": "Warning Shot", "conditions": [
            {"Type": "Is Group A attacking Group B", "GroupA Name": PLAYER, "GroupB Name": "Boats"},
            {"Type": "Group/Unit Fired X Shots", "Group/Unit Name": "Player0 Group,HUMAN CONTROLLED COMMAND SHIP", "Number Of Rounds Fired": 0, "Equivalence": "Greater Than"}],
         "actions": [{"Type": "Set Flag Action", "Flag Name": "shot", "Boolean Value": "TRUE"}]},
    ], "ships": [], "volumes": {}, "environment": {},
       "player_start": {"name": "Player"}, "groups": {"Player": [192, 193], "Jim": [195], "Boats": [197]}});
    let mut sc = Script::new(&data, Value::Null);
    let at = |name: &str, owner: &str, id: i64, n: u32| {
        let mut u = unit(name, owner, Vec3::ZERO);
        (u.id, u.e) = (id, Entity::from_raw_u32(n).unwrap());
        u
    };
    let mut w = vec![at("RLS Comet", "Player", 195, 1), at("Sea Sparrow", "Player", 192, 2), at("Boat", "Fishers", 197, 3), at("Other", "Fishers", 300, 4)];
    sc.tag(&mut w);
    let ids = |spec: &str| members(&w, spec).iter().map(|u| u.id).collect::<Vec<_>>();
    assert_eq!(ids("Player"), vec![195, 192], "the command ship of TWT group Jim belongs to the human's group");
    assert_eq!(ids("Jim"), vec![195]);
    assert_eq!(ids("Fishers"), vec![197, 300], "an owner without a group of its name still selects by owner");
    assert!(sc.answers(195, "Player", "RLS Comet", true, "Player"));
    assert!(!sc.answers(300, "Fishers", "Other", false, "Player"));
    sc.record_fire(w[0].e, Some(w[2].e));
    sc.step(&w, 0.1, false);
    assert_eq!(sc.flags.get("shot"), Some(&true), "the command ship's shot at the boats is the group's attack");
}

/// Break Tow ends a tow whichever group is named first: mission 4 and 11 name the towed ship as TowerGroupA and the player as
/// TowerGroupB, and the player stayed hitched to the tender, unable to take the next tow.
#[test]
fn break_tow_matches_either_group_order() {
    let data = serde_json::json!({"rules": [
        {"name": "safe", "conditions": [{"Type": "Flag Condition", "Flag Name": "go", "Boolean Value": "TRUE"}],
         "actions": [{"Type": "Break Tow", "TowerGroupA": "wounded Tender", "TowerGroupB": PLAYER}]},
    ], "ships": [], "volumes": {}, "environment": {}});
    let mut sc = Script::new(&data, Value::Null);
    let (mut me, mut tender) = (unit("RLS Comet", PLAYER, Vec3::ZERO), unit("RLS Bachanalia", "tender side", Vec3::ZERO));
    (me.e, tender.e) = (Entity::from_raw_u32(1).unwrap(), Entity::from_raw_u32(2).unwrap());
    tender.groups = vec!["wounded Tender".into()];
    let w = vec![me, tender];
    sc.tows.set(w[0].e, w[1].e, true);
    sc.flags.insert("go".into(), true);
    sc.step(&w, 0.1, false);
    assert!(sc.tows().is_empty(), "the player's tow of the tender is broken");
}

/// A kill is an event: a repeating rule scores once per kill, by the kind of object destroyed (mission 1's rocks, mission 3's ships).
#[test]
fn killing_an_object_scores_once_per_kill_and_by_kind() {
    let data = |kind: &str| {
        serde_json::json!({"rules": [{"name": "points", "Run Once": false, "Is Active": true,
            "conditions": [{"Type": "Player Killed A Object", "Player Name": PLAYER, "World Object Type": kind}],
            "actions": [{"Type": "Add Victory Points for SinglePlayer", "Victory points to be added": 1}]}]})
    };
    let w = vec![unit("RLS Comet", PLAYER, Vec3::ZERO)];
    for (kind, rock) in [("Asteroid", true), ("Ship", false)] {
        let mut sc = Script::new(&data(kind), serde_json::Value::Null);
        sc.step(&w, 0.1, false);
        assert_eq!(sc.score, 0, "{kind}: nothing destroyed yet");
        sc.kills.insert((PLAYER.into(), rock), 1);
        sc.kills.insert((PLAYER.into(), !rock), 5); // the other kind does not count
        for _ in 0..3 {
            sc.step(&w, 0.1, false);
        }
        assert_eq!(sc.score, 1, "{kind}: one kill scores once");
        *sc.kills.get_mut(&(PLAYER.into(), rock)).unwrap() += 1;
        sc.step(&w, 0.1, false);
        sc.step(&w, 0.1, false);
        assert_eq!(sc.score, 2, "{kind}: the next kill scores again");
    }
}

#[test]
fn subtitle_colour_is_the_speech_events_own() {
    let mut sc = Script::new(&serde_json::json!({"rules": []}), serde_json::json!({"speech": {"Hello": {"color": [0.5, 0.25, 1.0, 1.0]}, "Plain": {}}}));
    assert_eq!(sc.speech_colour(), None, "nobody speaks");
    sc.speaking = Some(("Hello".into(), 1.0));
    assert_eq!(sc.speech_colour(), Some([0.5, 0.25, 1.0, 1.0]));
    sc.speaking = Some(("Plain".into(), 1.0));
    assert_eq!(sc.speech_colour(), None, "an event without a colour keeps the default gold");
}

/// Mousetrap: the Procyon supply convoy holds until a pirate ship enters the repair area ('Team Member Enters Volume').
#[test]
fn a_team_member_in_the_volume_fires_for_that_team_only() {
    let mut sc = bare_script(serde_json::json!({"area": [[-10.0, -10.0], [10.0, -10.0], [10.0, 10.0], [-10.0, 10.0]]}), Value::Null);
    sc.set_teams(vec![("PIRATES".into(), vec!["pirate".into()]), ("PROCYON".into(), vec!["procyon".into()])]);
    let cond = serde_json::json!({"Type": "Team Member Enters Volume", "Team Name": "PIRATES", "Volume Name": "area"});
    let outside = [unit("a", "pirate", Vec3::new(500.0, 0.0, 500.0)), unit("b", "procyon", Vec3::ZERO)];
    assert!(!sc.cond(&cond, &outside, false), "only a Procyon ship is inside");
    let inside = [unit("a", "pirate", Vec3::ZERO)];
    assert!(sc.cond(&cond, &inside, false));
    let mut dead = unit("a", "pirate", Vec3::ZERO);
    dead.alive = false;
    assert!(!sc.cond(&cond, &[dead], false), "a sunk ship does not count");
}

/// Skirmish star map: a team's objective is its point's position and its task's text; 'NO OBJECTIVE POINT' has no position.
#[test]
fn team_objectives_resolve_to_a_point_and_a_task_text() {
    let data = serde_json::json!({
        "rules": [], "ships": [], "volumes": {}, "environment": {},
        "points": [{"Name": "navy target", "Position": [1.0, 2.0, 0.0]}],
        "tasks": [{"Name": "navy obj", "text": "Destroy Enemy Base.", "Active": false}, {"Name": "pirate obj", "text": "Survive", "Active": false}]
    });
    let mut sc = Script::new(&data, Value::Null);
    sc.set_teams(vec![("NAVY".into(), vec!["navy".into()]), ("PIRATES".into(), vec!["pirate".into()])]);
    let mut out = vec![];
    let w: Vec<Unit> = vec![];
    for (team, point, task) in [("NAVY", "navy target", "navy obj"), ("PIRATES", "NO OBJECTIVE POINT", "pirate obj")] {
        sc.act(&serde_json::json!({"Type": "Setup Team Objective", "Team Name": team, "Objective Point": point, "Objective Task": task}), &w, &mut out, "setup");
    }
    assert_eq!(sc.team_of("navy"), Some("NAVY"));
    let (position, text) = sc.team_objective("NAVY").unwrap();
    assert_eq!((position.unwrap()[0].as_f64(), text.as_deref()), (Some(1.0), Some("Destroy Enemy Base.")));
    let (position, text) = sc.team_objective("PIRATES").unwrap();
    assert!(position.is_none(), "no objective point, no ring");
    assert_eq!(text.as_deref(), Some("Survive"));
    // A later setup keeps older tasks active, leaves the point on an unknown name and clears it for NO OBJECTIVE POINT.
    sc.act(&serde_json::json!({"Type": "Setup Team Objective", "Team Name": "NAVY", "Objective Point": "nowhere", "Objective Task": "pirate obj"}), &w, &mut out, "setup");
    let (position, text) = sc.team_objective("NAVY").unwrap();
    assert_eq!(position.unwrap()[0].as_f64(), Some(1.0));
    assert_eq!(text.as_deref(), Some("Destroy Enemy Base.\nSurvive"));
    sc.act(&serde_json::json!({"Type": "Setup Team Objective", "Team Name": "NAVY", "Objective Point": "NO OBJECTIVE POINT", "Objective Task": "navy obj"}), &w, &mut out, "setup");
    assert!(sc.team_objective("NAVY").unwrap().0.is_none());
}

/// Mission 10's "Spot Pirates" has the Plunder tow the SS Spirit of the West from ~700 units away: the rule asks for the tow (the
/// tower sails over first, rules::systems), it is no instant link; and a tow ends when the tower is destroyed.
#[test]
#[ignore = "needs imported assets"]
fn mission_ten_tow_is_requested_not_linked() {
    let mut s = crate::rules::BattleScript::load_id("mission10").script;
    s.rules.retain(|r| r.name == "Spot Pirates");
    let mut world = World::new();
    let mut ship = |id: i64, name: &str, owner: &str, pos: Vec3| Unit { e: world.spawn_empty().id(), id, ..unit(name, owner, pos) };
    let plunder = ship(46, "Plunder", "pirates", Vec3::new(938.0, 0.0, -256.0));
    let spirit = ship(55, "SS Spirit of the West", "merchants", Vec3::new(1226.0, 0.0, -969.0));
    let player = ship(71, "RLS Comet", s.player(), plunder.pos + Vec3::X * 100.0);
    let mut w = vec![plunder.clone(), spirit.clone(), player];
    s.tag(&mut w);
    let (fx, _) = s.step(&w, 0.1, false);
    assert!(fx.iter().any(|f| matches!(f, Fx::Tow(a, b) if *a == plunder.e && *b == spirit.e)), "the rule asks for the tow");
    assert!(s.tows().is_empty(), "no link before the tower reaches its towee");
}

/// Debug launch option `--fire-rule` (`campaign.rs`): the named rules' actions run after the world-initialise rules, in the order given,
/// the rule counts as having run, and its own conditions do not make it fire a second time. An unknown name does no harm.
#[test]
fn fire_rule_runs_named_rules_at_start_once_and_in_order() {
    let flag = |name: &str| serde_json::json!({"Type": "Set Flag Action", "Flag Name": name, "Boolean Value": "TRUE"});
    let never = serde_json::json!({"Type": "Timer Condition", "Timer Name": "never started", "Equivalence": "Greater Than", "Time in seconds": 1});
    let data = serde_json::json!({"rules": [
        {"name": "Init", "conditions": [{"Type": "World Initialize"}], "actions": [flag("init")]},
        {"name": "Later beat ", "conditions": [never], "actions": [flag("later"), {"Type": "Play speech event", "Speech Event Name": "LINE"}]},
        {"name": "Last beat", "conditions": [never], "actions": [flag("last")]},
        {"name": "Unrelated", "conditions": [never], "actions": [flag("unrelated")]},
    ], "ships": [], "volumes": null, "environment": {}});
    let mut sc = Script::new(&data, serde_json::json!({"speech": {"LINE": {"text": "x", "duration": 1.0}}}));
    sc.start_rules = vec!["Last beat".into(), "Later beat".into(), "No such rule".into()];
    let (fx, _) = sc.step(&[], 0.1, false);
    assert!(fx.is_empty());
    for f in ["init", "later", "last"] {
        assert!(sc.flags.get(f).copied().unwrap_or(false), "{f} should be set at start");
    }
    assert!(!sc.flags.contains_key("unrelated"), "only the named rules run");
    assert_eq!(sc.never_fired(), ["Unrelated"]);
    assert!(sc.start_rules.is_empty());
    // A run-once rule does not fire again: clear the flag and step; the rule's condition (a timer never started) would not hold anyway,
    // so also make it hold and check it stays quiet.
    sc.flags.clear();
    sc.timers.insert("never started".into(), 5.0);
    sc.step(&[], 0.1, false);
    assert!(!sc.flags.contains_key("later") && !sc.flags.contains_key("last"), "fired rules stay fired");
    assert!(sc.flags["unrelated"], "a rule that was not fired still runs when its conditions hold");
}

/// `--fire-rule` and `--start-at` reach a skirmish map's script too (`BattleScript::load` hands them over with `battle_script::apply_start`):
/// a script set up the way a skirmish's is runs the named rule on its first step and moves the primary ship, once.
#[test]
fn start_options_work_on_a_skirmish_style_script() {
    let never = serde_json::json!({"Type": "Timer Condition", "Timer Name": "never started", "Equivalence": "Greater Than", "Time in seconds": 1});
    let data = serde_json::json!({"rules": [
        {"name": "Reinforcements", "conditions": [never], "actions": [{"Type": "Set Flag Action", "Flag Name": "arrived", "Boolean Value": "TRUE"}]},
    ], "ships": [], "volumes": null, "environment": {}});
    let mut sc = Script::new(&data, serde_json::json!({}));
    sc.set_teams(vec![("TEAM_A".into(), vec!["Player0".into()])]);
    let options = (vec!["Reinforcements".to_string()], Some((120.0_f32, -40.0_f32)));
    crate::rules::battle_script::apply_start_options(&mut sc, Some(&options));
    assert_eq!((sc.start_rules.len(), sc.start_at), (1, Some((120.0, -40.0))), "handed over at load");
    let mut flagship = unit("Flagship", "Player0", Vec3::ZERO);
    flagship.primary = true;
    let other = unit("Other", "Player0", Vec3::new(5.0, 0.0, 0.0));
    let (fx, _) = sc.step(&[flagship.clone(), other], 0.1, false);
    assert!(sc.flags.get("arrived").copied().unwrap_or(false), "the named rule ran on the first step");
    let moved: Vec<_> = fx.iter().filter_map(|f| if let Fx::Teleport(ids, p) = f { Some((ids.clone(), *p)) } else { None }).collect();
    assert_eq!(moved, vec![(vec![flagship.e], crate::data::conv(120.0, -40.0, 0.0))], "only the primary ship moves, to the game coordinates");
    let (fx, _) = sc.step(&[flagship], 0.1, false);
    assert!(fx.iter().all(|f| !matches!(f, Fx::Teleport(..))), "the placement happens once");
    // Without options nothing is set.
    let mut plain = Script::new(&data, serde_json::json!({}));
    crate::rules::battle_script::apply_start_options(&mut plain, None);
    assert!(plain.start_rules.is_empty() && plain.start_at.is_none());
}

#[test]
fn a_started_speech_line_with_text_is_handed_to_the_chat_history_once() {
    let media = serde_json::json!({"speech": {
        "A": {"text": "First.", "duration": null, "color": [1.0, 0.0, 0.0, 1.0], "speaker_name": "Amelia"},
        "Mute": {"text": "", "duration": null},
        "B": {"text": "Second.", "duration": null}}});
    let mut sc = Script::new(&serde_json::json!({"rules": []}), media);
    for n in ["A", "Mute", "B"] {
        sc.queue_speech(n);
    }
    for _ in 0..8 {
        sc.speech_tick(5.0);
    }
    assert_eq!(
        sc.started,
        vec![("[ Amelia ] First.".to_string(), Some([1.0, 0.0, 0.0, 1.0])), ("Second.".to_string(), None)],
        "in order, textless lines skipped, the speaker's name in front when the event names one"
    );
}

/// Needs no assets: the kill kind of 'Player Killed A Object' and the owner-keyed alliance and hold-fire state.
#[test]
fn kill_kinds_alliances_and_hold_fire_are_typed_and_asset_free() {
    assert_eq!(KillKind::parse("Asteroid"), KillKind::Asteroid);
    assert_eq!(KillKind::parse("Ship"), KillKind::Ship);
    assert_eq!(KillKind::parse("anything else"), KillKind::Ship, "only Asteroid counts rocks, as before");
    let mut s = Script::new(&serde_json::json!({"rules": [], "players": ["Reds", "Blues"]}), serde_json::Value::Null);
    let mut out = vec![];
    let alliance = |on: &str| serde_json::json!({"Type": "Set alliance between PlayerA and PlayerB to TRUE/FALSE", "PLAYER A": "Reds", "PLAYER B": "Blues", "SET ALLIANCE TO": on});
    s.act(&alliance("FALSE"), &[], &mut out, "t");
    assert!(s.hostile("Reds", "Blues") && s.hostile("Blues", "Reds"), "enmity is symmetric");
    assert!(!s.hostile("Reds", "Reds"));
    s.act(&alliance("TRUE"), &[], &mut out, "t");
    assert!(!s.hostile("Reds", "Blues") && !s.hostile("Blues", "Reds"));
    let hold = |on: &str| serde_json::json!({"Type": "Set Fleet Hold Fire", "PLAYER FLEET": "Reds", "HOLD FIRE": on});
    s.act(&hold("TRUE"), &[], &mut out, "t");
    assert!(s.holds_fire("Reds") && !s.holds_fire("Blues"));
    s.act(&hold("FALSE"), &[], &mut out, "t");
    assert!(!s.holds_fire("Reds"));
    // A capture is credited to the captor's team members only.
    let mut world = World::new();
    let e = world.spawn_empty().id();
    s.set_teams(vec![("Navy".into(), vec!["Reds".into()]), ("Pirates".into(), vec!["Blues".into()])]);
    s.record_capture("Reds", e);
    s.record_destroyed("Blues", e);
    assert!(s.in_team("Navy", "Reds") && !s.in_team("Navy", "Blues"));
    // #939 step 7: a team the map does not list has no members (it used to count anyone), on every map.
    assert!(!s.in_team("Smugglers", "Reds") && !s.in_team("", "Reds"));
    assert_eq!(s.team_of("Blues"), Some("Pirates"));
    assert_eq!(s.captured.len(), 1);
    assert_eq!(s.destroyed[0].0, "Blues");
}

/// 'Set alliance' edits the battle's table (the one the ECS lends the script) in the step that fires it: a later rule of the same step
/// and the rest of the battle, once the table is handed back, both see the new alliance.
#[test]
fn set_alliance_edits_the_battle_table_in_the_same_step() {
    let set = serde_json::json!({"Type": "Set alliance between PlayerA and PlayerB to TRUE/FALSE", "PLAYER A": "Reds", "PLAYER B": "Blues", "SET ALLIANCE TO": "TRUE"});
    let data = serde_json::json!({"players": ["Reds", "Blues"], "rules": [{"name": "ally", "conditions": [], "actions": [set]}]});
    let mut sc = Script::new(&data, serde_json::Value::Null);
    let mut table = std::mem::take(&mut sc.alliances);
    let (reds, blues) = (table.side_of("Reds").unwrap(), table.side_of("Blues").unwrap());
    assert!(table.hostile(reds, blues));
    sc.lend(&mut table);
    sc.step(&[], 0.1, false);
    sc.lend(&mut table);
    assert!(table.allied(reds, blues) && table.allied(blues, reds), "the battle's table holds the new alliance after one step");
}

/// docs/re/campaign.md: a stopped timer tests false for every comparison; Equal To means "at least".
#[test]
fn a_stopped_timer_tests_false_and_equal_to_means_at_least() {
    let data = serde_json::json!({"rules": [], "ships": [], "volumes": null, "environment": {}});
    let mut s = Script::new(&data, Value::Null);
    let cond = |eq: &str, n: f32| serde_json::json!({"Type": "Timer Condition", "Timer Name": "T", "Equivalence": eq, "Time in seconds": n});
    let mut out = vec![];
    s.act(&serde_json::json!({"Type": "Start Timer", "Timer Name": "T"}), &[], &mut out, "t");
    s.step(&[], 3.0, false);
    assert!(s.cond(&cond("Greater Than", 2.0), &[], false));
    assert!(s.cond(&cond("Less Than", 4.0), &[], false));
    assert!(s.cond(&cond("Equal To", 2.0), &[], false), "3 s reached 2 s");
    assert!(!s.cond(&cond("Equal To", 4.0), &[], false));
    s.act(&serde_json::json!({"Type": "Stop Timer", "Timer Name": "T"}), &[], &mut out, "t");
    for eq in ["Greater Than", "Less Than", "Equal To"] {
        assert!(!s.cond(&cond(eq, 2.0), &[], false), "{eq} on a stopped timer");
    }
    s.act(&serde_json::json!({"Type": "Start Timer", "Timer Name": "T"}), &[], &mut out, "t");
    assert!(s.cond(&cond("Less Than", 1.0), &[], false), "restarted from 0");
}

/// docs/re/campaign.md: the vital section test reads the named kind's damage, compares strictly (Equal exactly) and follows the
/// group's first ship or base; members that are neither are not counted.
#[test]
fn vital_section_damage_follows_the_first_counted_member_of_the_kind() {
    let unit = |name: &str, mission: Option<f32>| {
        let mut u = Unit { name: name.into(), owner: "Pirates".into(), ..Unit::new(Entity::PLACEHOLDER, -1, Vec3::ZERO) };
        u.vital = Some([Some(0.2), None, None, mission]);
        u
    };
    let cond = |eq: &str, n: f32| serde_json::json!({"Type": "Group/Unit Vital Section has >,<,= X damage", "Group/Unit Name": "Pirates", "Vital Section": "vitalToMission", "Equivalence": eq, "Damage Percent": n});
    let rock = Unit { owner: "Pirates".into(), ..Unit::new(Entity::PLACEHOLDER, -1, Vec3::ZERO) };
    let mut s = Script::new(&serde_json::json!({"rules": [], "ships": [], "volumes": null, "environment": {}}), Value::Null);
    let mut holds = |c: Value, w: &[Unit]| s.cond(&c, w, false);
    let razed = [rock.clone(), unit("Base", Some(1.0))];
    assert!(holds(cond("Equal To", 1.0), &razed), "a rock in the group is not counted");
    assert!(!holds(cond("Equal To", 0.999), &razed), "Equal is exact");
    assert!(!holds(cond("Greater Than", 1.0), &razed), "Greater is strict");
    assert!(holds(cond("Equal To", 1.0), &[unit("A", Some(1.0)), unit("B", Some(0.0))]), "the first member decides");
    assert!(!holds(cond("Equal To", 1.0), &[unit("A", Some(0.0)), unit("B", Some(1.0))]));
    assert!(!holds(cond("Equal To", 1.0), &[unit("A", None)]), "a ship without mission sections never passes");
}

/// No stance set (no name, the `AI STANCE` placeholder) is Aggressive; a name the parser does not know is `Unknown` (PROVISIONAL).
#[test]
fn no_stance_is_aggressive_and_an_unknown_name_is_its_own_state() {
    assert_eq!(Stance::default(), Stance::Aggressive);
    let names = [
        ("Stance_Neutral", Stance::Neutral),
        ("Stance Persistant", Stance::Persistent),
        ("AI STANCE", Stance::Aggressive),
        ("", Stance::Aggressive),
        ("Stance_Wary", Stance::Unknown),
    ];
    for (name, st) in names {
        assert_eq!(Stance::parse(name), st, "{name:?}");
    }
}

/// The objective system's start state: missions 2, 3, 5 and 7 start with a current point (shown on the star map) before any rule runs;
/// -1, an index past the points or no key at all leave none (#290). Asset-free.
#[test]
fn the_mission_starts_on_its_initial_objective_point() {
    let points = serde_json::json!([{"Name": "A", "Position": [1, 2, 0]}, {"Name": "B", "Position": [3, 4, 0]}]);
    let start = |extra: serde_json::Value| {
        let mut data = serde_json::json!({"rules": [], "points": points});
        data.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        let sc = Script::new(&data, serde_json::json!({}));
        (sc.point, sc.point_on_map)
    };
    assert_eq!(start(serde_json::json!({"objective_point": 1, "objective_on_map": true})), (Some(1), true));
    assert_eq!(start(serde_json::json!({"objective_point": 0, "objective_on_map": false})), (Some(0), false));
    assert_eq!(start(serde_json::json!({"objective_point": -1})), (None, true));
    assert_eq!(start(serde_json::json!({"objective_point": 5})), (None, true), "no such point");
    assert_eq!(start(serde_json::json!({})), (None, true));
}

/// #939 step 7: the map's teams are read the same way on every map: each `teams` entry by index, its members the map players carrying
/// that index. Asset-free.
#[test]
fn map_teams_are_the_players_carrying_each_teams_index() {
    let map = serde_json::json!({
        "teams": [{"name_id": "NAVY"}, {"name_id": "PIRATES"}],
        "players": [{"name": "navy", "team": 0}, {"name": "pirate", "team": 1}, {"name": "navy2", "team": 0}, {"name": "base", "team": -1}, {"team": 1}],
    });
    let teams = crate::rules::map_teams(&map);
    assert_eq!(teams, vec![("NAVY".to_string(), vec!["navy".to_string(), "navy2".to_string()]), ("PIRATES".to_string(), vec!["pirate".to_string()])]);
    assert!(crate::rules::map_teams(&serde_json::json!({"players": [{"name": "a", "team": 0}]})).is_empty(), "no teams listed: none");
}

/// Mission 6 names its one team ('IDGS_TPTEAMNAMES_TEAM_1', the human's player) in its capture rule: a mission loads its map's teams
/// as a skirmish map does, so only the team's captures count.
#[test]
#[ignore = "needs imported assets"]
fn a_mission_loads_its_maps_teams() {
    let mission = crate::rules::BattleScript::load_id("mission06");
    let script = &mission.script;
    assert_eq!(script.team_of("PlayerStart"), Some("IDGS_TPTEAMNAMES_TEAM_1"));
    assert!(script.in_team("IDGS_TPTEAMNAMES_TEAM_1", "PlayerStart") && !script.in_team("IDGS_TPTEAMNAMES_TEAM_1", "Pirates"));
}
