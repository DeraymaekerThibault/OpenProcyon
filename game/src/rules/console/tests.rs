use super::*;
use serde_json::json;

use crate::rules::fixtures::{e, hero_world, script_with, unit};
fn script() -> Script {
    let never = json!({"Type": "Timer Condition", "Timer Name": "t", "Equivalence": "Greater Than", "Time in seconds": 5});
    let data = json!({
        "player_start": {"name": "Hero"},
        "rules": [
            {"name": "Open the gate", "conditions": [{"Type": "Flag Condition", "Flag Name": "key", "Boolean Value": "TRUE"}, never],
             "actions": [{"Type": "Set Flag Action", "Flag Name": "gate", "Boolean Value": "TRUE"}]},
            {"name": "Open the vault", "conditions": [], "actions": [{"Type": "Set Flag Action", "Flag Name": "vault", "Boolean Value": "TRUE"}]},
        ],
        "environment": {"point_sets": {"Harbour": [{"pos": [10.0, 20.0, 0.0]}]}},
        "tasks": [{"Name": "Escape", "text": "Get away", "Active": true}],
        "volumes": null, "ships": []
    });
    script_with(data)
}
fn world() -> Vec<Unit> {
    let mut w = hero_world();
    w[2] = Unit { visible: false, ..unit(3, "Raider", "Pirates") };
    w
}
fn run(sc: &mut Script, line: &str, w: &mut [Unit], target: Option<Entity>) -> (Vec<Fx>, Outcome) {
    let cmd = parse(line, sc.player(), false).unwrap_or_else(|e| panic!("{line}: {e}"));
    let mut out = vec![];
    let o = sc.console_run(&cmd, w, target, &mut out);
    (out, o)
}

#[test]
fn short_commands_build_the_rule_actions() {
    assert_eq!(parse("god", "Hero", false), Ok(Command::Acts { acts: vec![vulnerability("Hero", 1.0)], god: Some(true) }));
    assert_eq!(parse("GOD", "Hero", true), Ok(Command::Acts { acts: vec![vulnerability("Hero", 0.0)], god: Some(false) }), "god toggles");
    assert_eq!(parse("god on", "Hero", true), Ok(Command::Acts { acts: vec![vulnerability("Hero", 1.0)], god: Some(true) }));
    assert_eq!(parse("set key off", "Hero", false), Ok(Command::Acts { acts: vec![set_flag("key", false)], god: None }));
    assert_eq!(
        parse("task Escape complete", "Hero", false),
        Ok(Command::Acts { acts: vec![json!({"Type": "Set Objective Task Complete State", "Objective Task": "Escape", "Complete State": "TRUE"})], god: None })
    );
    assert_eq!(parse("timer t start", "Hero", false), Ok(Command::Acts { acts: vec![json!({"Type": "Start Timer", "Timer Name": "t"})], god: None }));
    assert_eq!(parse("repair", "Hero", false), Ok(Command::Repair("Hero".into())));
    assert_eq!(parse("repair Pirates", "Hero", false), Ok(Command::Repair("Pirates".into())));
    assert_eq!(parse("tp 10 -20", "Hero", false), Ok(Command::Teleport(Dest::Xy(10.0, -20.0, 0.0))));
    assert_eq!(parse("tp Harbour", "Hero", false), Ok(Command::Teleport(Dest::Set("Harbour".into()))));
    assert_eq!(parse("fire \"Open the gate\"", "Hero", false), Ok(Command::Fire("Open the gate".into())));
    assert_eq!(parse("   ", "Hero", false), Ok(Command::Nothing));
}

#[test]
fn bad_lines_say_what_is_wrong() {
    for line in ["frobnicate", "god maybe", "tp", "fire", "set", "task Escape sideways", "act {not json}", "act {\"x\": 1}", "timer t pause"] {
        assert!(parse(line, "Hero", false).is_err(), "{line}");
    }
    assert!(parse("spawn", "Hero", false).unwrap_err().contains("usage: spawn"));
    assert!(parse("spawn Ship_Pirate_Sloop 10 x", "Hero", false).is_err(), "a number then a word is half a position");
    assert!(parse("spawn Ship_Pirate_Sloop 10", "Hero", false).unwrap_err().contains("x and y"), "a lone number is not an owner");
    assert!(parse("spawn Ship_Pirate_Sloop 10 20", "Hero", false).is_ok());
}

#[test]
fn spawn_despawn_hide_and_show_parse() {
    let spawn = |class: &str, at, owner: Option<&str>| Command::Spawn { class: class.into(), at, owner: owner.map(Into::into) };
    assert_eq!(parse("spawn Ship_Pirate_Sloop", "Hero", false), Ok(spawn("Ship_Pirate_Sloop", None, None)));
    assert_eq!(parse("spawn Ship_Pirate_Sloop 10 -20", "Hero", false), Ok(spawn("Ship_Pirate_Sloop", Some((10.0, -20.0)), None)));
    assert_eq!(parse("spawn Ship_Pirate_Sloop 10 -20 Pirate Fleet", "Hero", false), Ok(spawn("Ship_Pirate_Sloop", Some((10.0, -20.0)), Some("Pirate Fleet"))));
    assert_eq!(parse("spawn Ship_Pirate_Sloop Raiders", "Hero", false), Ok(spawn("Ship_Pirate_Sloop", None, Some("Raiders"))));
    assert_eq!(parse("despawn", "Hero", false), Ok(Command::Despawn(None)));
    assert_eq!(parse("despawn \"Raiders\"", "Hero", false), Ok(Command::Despawn(Some("Raiders".into()))));
    assert!(parse("spawn Ship_Pirate_Sloop", "Hero", false).unwrap().cheats() && parse("despawn", "Hero", false).unwrap().cheats());
    assert_eq!(parse("hide Raiders", "Hero", false), Ok(Command::Acts { acts: vec![visibility("Raiders", false)], god: None }));
    assert_eq!(parse("show Raiders", "Hero", false), Ok(Command::Acts { acts: vec![visibility("Raiders", true)], god: None }));
    assert_eq!(parse("hide paths", "Hero", false), Ok(Command::Hide(Some(ShapeKind::Paths), None)));
    assert_eq!(parse("hide all", "Hero", false), Ok(Command::Hide(None, None)));
    assert!(parse("hide", "Hero", false).is_err() && parse("show", "Hero", false).is_err());
}

#[test]
fn raw_actions_take_json_booleans() {
    let line = r#"act {"Type": "Set Flag Action", "Flag Name": "x", "Boolean Value": true}"#;
    assert_eq!(parse(line, "Hero", false), Ok(Command::Acts { acts: vec![set_flag("x", true)], god: None }));
    let mut sc = script();
    run(&mut sc, line, &mut world(), None);
    assert!(sc.flag("x"));
}

#[test]
fn only_commands_that_change_the_game_count_as_cheats() {
    let cheats = |l: &str| parse(l, "Hero", false).unwrap().cheats();
    for l in ["god", "repair", "kill", "reveal", "tp 1 2", "fire x", "set a", "act {\"Type\": \"Start Timer\", \"Timer Name\": \"t\"}"] {
        assert!(cheats(l), "{l}");
    }
    for l in ["help", "why x", "flags", "timers", "tasks", "schema flag", ""] {
        assert!(!cheats(l), "{l}");
    }
}

#[test]
fn god_runs_vulnerability_on_the_players_fleet() {
    let mut sc = script();
    let (fx, _) = run(&mut sc, "god", &mut world(), None);
    assert!(matches!(&fx[..], [Fx::Invuln(u, p)] if u == &[e(1), e(2)] && *p == 1.0), "the player's two ships, not the raider");
}

#[test]
fn kill_destroys_the_target_only() {
    let mut sc = script();
    let (fx, _) = run(&mut sc, "kill", &mut world(), Some(e(3)));
    assert!(matches!(&fx[..], [Fx::Destroy(u)] if u == &[e(3)]));
    let (fx, o) = run(&mut sc, "kill", &mut world(), None);
    assert!(fx.is_empty() && o.lines[0].contains("no target"));
}

#[test]
fn despawn_removes_the_target_or_a_group_without_destroying_and_spares_the_human() {
    let mut sc = script();
    let env = |target| Env { target, ships: [1, 2, 3].map(|i| ShipInfo { e: Some(e(i)), human: i == 1, ..ShipInfo::default() }).into(), ..Env::default() };
    let go = |sc: &mut Script, line: &str, target| {
        let cmd = parse(line, "Hero", false).unwrap();
        let mut out = vec![];
        let o = sc.console_run_with(&cmd, &mut world(), &env(target), &mut out);
        assert!(out.is_empty(), "no rule effect: the ships are not destroyed");
        o
    };
    assert_eq!(go(&mut sc, "despawn", Some(e(3))).despawn, vec![e(3)]);
    assert!(go(&mut sc, "despawn", None).lines[0].contains("no target"));
    assert_eq!(go(&mut sc, "despawn Pirates", None).despawn, vec![e(3)]);
    let o = go(&mut sc, "despawn Hero", None);
    assert_eq!(o.despawn, vec![e(2)], "the human's ship stays");
    assert!(o.lines[0].contains("human"));
    // A tow it is part of ends with it.
    sc.tows.set(e(2), e(3), true);
    sc.tows.set(e(1), e(2), true);
    go(&mut sc, "despawn", Some(e(3)));
    assert_eq!(sc.tows.0, vec![(e(1), e(2))]);
}

#[test]
fn spawn_checks_the_class_and_the_owner_and_takes_the_battles_name_for_the_human() {
    let mut sc = script();
    let env = |player: &str| Env { player: player.into(), ship_classes: vec!["Ship_Pirate_Sloop".into()], ..Env::default() };
    let go = |sc: &mut Script, line: &str, env: &Env| {
        let mut out = vec![];
        let o = sc.console_run_with(&parse(line, "Hero", false).unwrap(), &mut world(), env, &mut out);
        (out, o)
    };
    let (fx, o) = go(&mut sc, "spawn Ship_Pirate_Slop", &env(""));
    assert!(fx.is_empty() && o.rejected && o.lines[0].contains("did you mean 'Ship_Pirate_Sloop'"), "{:?}", o.lines);
    let (fx, o) = go(&mut sc, "spawn Ship_Pirate_Sloop Pirtes", &env(""));
    assert!(fx.is_empty() && o.rejected && o.lines[0].contains("did you mean 'Pirates'"), "{:?}", o.lines);
    let (fx, _) = go(&mut sc, "spawn ship_pirate_sloop Pirates", &env(""));
    assert!(matches!(&fx[..], [Fx::Spawn { class, .. }] if class == "Ship_Pirate_Sloop"), "the class is matched without case");
    // The battle's name for the human decides who is hostile: with "Pirates" as the human, the default owner is another fleet.
    let (fx, _) = go(&mut sc, "spawn Ship_Pirate_Sloop", &env("Pirates"));
    assert!(matches!(&fx[..], [Fx::Spawn { owner, .. }] if owner != "Pirates"), "never the human's own fleet");
}

#[test]
fn spawn_runs_the_rule_action_with_the_console_defaults() {
    let mut sc = script();
    let spawned = |fx: &[Fx]| match fx {
        [Fx::Spawn { class, owner, pos, heading, .. }] => (class.clone(), owner.clone(), *pos, *heading),
        other => panic!("expected one Spawn, got {} effect(s)", other.len()),
    };
    // Given a position and an owner.
    let (fx, o) = run(&mut sc, "spawn Ship_Pirate_Sloop 10 20 Pirates", &mut world(), None);
    assert!(!o.rejected, "{:?}", o.lines);
    let (class, owner, pos, _) = spawned(&fx);
    assert_eq!((class.as_str(), owner.as_str(), pos), ("Ship_Pirate_Sloop", "Pirates", Vec3::new(10.0, 0.0, -20.0)));
    // Left out: 150 units ahead of the flagship (heading 0 looks along -Z in Bevy axes), the first other fleet as its owner.
    let (fx, o) = run(&mut sc, "spawn Ship_Pirate_Sloop", &mut world(), None);
    assert!(!o.rejected, "{:?}", o.lines);
    let (_, owner, pos, heading) = spawned(&fx);
    assert_ne!(owner, "Hero");
    assert!((pos - Vec3::new(0.0, 0.0, -150.0)).length() < 1.0, "{pos:?}");
    assert!(heading.is_some());
}

#[test]
fn hide_and_show_a_group_set_its_visibility() {
    let mut sc = script();
    let mut w = world();
    let (fx, _) = run(&mut sc, "show Pirates", &mut w, None);
    assert!(matches!(&fx[..], [Fx::Visible(u, true)] if u == &[e(3)]));
    assert!(w[2].visible);
    let (fx, _) = run(&mut sc, "hide Pirates", &mut w, None);
    assert!(matches!(&fx[..], [Fx::Visible(u, false)] if u == &[e(3)]));
    assert!(!w[2].visible);
}

#[test]
fn reveal_shows_hidden_units_of_every_owner() {
    let mut sc = script();
    let mut w = world();
    let (fx, o) = run(&mut sc, "reveal", &mut w, None);
    assert!(fx.iter().all(|f| matches!(f, Fx::Visible(_, true))) && fx.len() == 2, "one action per owner");
    assert!(w.iter().all(|u| u.visible), "the unit list sees it at once");
    assert!(o.lines[0].starts_with("1 hidden"));
}

#[test]
fn tp_moves_the_flagship_to_coordinates_or_a_point_set() {
    let mut sc = script();
    let (fx, _) = run(&mut sc, "tp 30 40", &mut world(), None);
    assert!(matches!(&fx[..], [Fx::Teleport(u, p)] if u == &[e(1)] && *p == crate::data::conv(30.0, 40.0, 0.0)));
    let (fx, _) = run(&mut sc, "tp Harbour", &mut world(), None);
    assert!(matches!(&fx[..], [Fx::Teleport(_, p)] if *p == crate::data::conv(10.0, 20.0, 0.0)));
    let (fx, o) = run(&mut sc, "tp Nowhere", &mut world(), None);
    assert!(fx.is_empty() && o.lines[0].contains("Harbour") && !o.lines[0].contains(TP_SET), "an unknown set lists the mission's own");
}

#[test]
fn repair_names_the_units_for_the_ecs_side() {
    let mut sc = script();
    let (fx, o) = run(&mut sc, "repair", &mut world(), None);
    assert!(fx.is_empty());
    assert_eq!(o.repair, [e(1), e(2)]);
}

#[test]
fn fire_runs_the_actions_once_and_a_part_of_the_name_is_enough() {
    let mut sc = script();
    run(&mut sc, "fire vault", &mut world(), None);
    assert!(sc.flag("vault"));
    assert_eq!(sc.never_fired(), ["Open the gate"], "the rule counts as having run");
    let (_, o) = run(&mut sc, "fire Open", &mut world(), None);
    assert!(o.lines[0].contains("matches 2 rules"), "{:?}", o.lines);
    let (_, o) = run(&mut sc, "fire nothing like it", &mut world(), None);
    assert!(o.lines[0].contains("no rule named"));
}

#[test]
fn why_lists_each_condition_and_leaves_the_rules_state_alone() {
    let mut sc = script();
    let (_, o) = run(&mut sc, "why gate", &mut world(), None);
    assert!(o.lines[0].contains("has not run"));
    assert!(o.lines[1].contains("NO") && o.lines[1].contains("Flag Condition"), "{:?}", o.lines);
    assert!(o.lines[2].contains("NO") && o.lines[2].contains("Timer Condition"));
    sc.flags.insert("key".into(), true);
    sc.timers.insert("t".into(), 6.0);
    let (_, o) = run(&mut sc, "why gate", &mut world(), None);
    assert!(o.lines.last().unwrap().contains("runs on the next step"), "{:?}", o.lines);
    assert!(!sc.flag("gate") && sc.never_fired().contains(&"Open the gate"), "asking does not run the rule");
}

#[test]
fn cond_answers_true_or_false() {
    let mut sc = script();
    let line = r#"cond {"Type": "Flag Condition", "Flag Name": "key", "Boolean Value": "TRUE"}"#;
    assert_eq!(run(&mut sc, line, &mut world(), None).1.lines, ["false"]);
    sc.flags.insert("key".into(), true);
    assert_eq!(run(&mut sc, line, &mut world(), None).1.lines, ["true"]);
}

#[test]
fn state_queries_print_flags_timers_and_tasks() {
    let mut sc = script();
    run(&mut sc, "set key", &mut world(), None);
    run(&mut sc, "timer t start", &mut world(), None);
    assert_eq!(run(&mut sc, "flags", &mut world(), None).1.lines, ["key = true"]);
    assert_eq!(run(&mut sc, "timers", &mut world(), None).1.lines, ["t = 0.0 s"]);
    assert!(run(&mut sc, "tasks", &mut world(), None).1.lines[0].starts_with("active    Escape"));
}

#[test]
fn the_line_editor_types_recalls_and_submits() {
    let mut c = Console::new(true);
    for ch in ["g", "o", "d"] {
        assert_eq!(c.key(&Key::Character(ch.into())), Edit::None);
    }
    assert_eq!(c.line, "god");
    c.key(&Key::Backspace);
    assert_eq!(c.line, "go");
    c.key(&Key::Character("d".into()));
    assert_eq!(c.key(&Key::Enter), Edit::Submit("god".into()));
    assert!(c.line.is_empty());
    assert_eq!(c.key(&Key::Enter), Edit::None, "an empty line is not submitted");
    c.key(&Key::ArrowUp);
    assert_eq!(c.line, "god", "Up brings the last line back");
    c.key(&Key::ArrowDown);
    assert!(c.line.is_empty());
    assert_eq!(c.key(&Key::Escape), Edit::Close);
}

#[test]
fn the_output_log_keeps_its_last_lines() {
    let mut c = Console::new(true);
    for i in 0..LOG_LINES + 20 {
        c.say(format!("line {i}"));
    }
    assert_eq!(c.log.len(), LOG_LINES);
    assert_eq!(c.log.last().unwrap(), &format!("line {}", LOG_LINES + 19));
}

#[test]
fn raw_actions_and_conditions_are_checked_against_the_schema() {
    let err = |l: &str| parse(l, "Hero", false).unwrap_err();
    assert!(err(r#"act {"Type": "Set Flag"}"#).contains("did you mean: Set Flag Action"), "{}", err(r#"act {"Type": "Set Flag"}"#));
    assert!(err(r#"act {"Type": "Frobnicate"}"#).contains("schema <text>"));
    assert!(err(r#"act {"Type": "Set Flag Action", "Flag Name": "x"}"#).contains("needs Boolean Value"));
    assert!(err(r#"act {"Type": "Set Flag Action", "Flag Name": "x", "Boolean Value": true, "Colour": 1}"#).contains("no field Colour"));
    assert!(err(r#"cond {"Type": "Set Flag Action"}"#).contains("no condition Type"), "an action is not a condition");
    assert!(parse(r#"cond {"Type": "Flag Condition", "Flag Name": "k", "Boolean Value": true}"#, "Hero", false).is_ok());
}

#[test]
fn schema_lists_the_fields_of_a_type() {
    let lines = schema_lines("Set Flag Action");
    assert!(lines[0].contains("action") && lines[0].contains("Set Flag Action"));
    assert!(lines.iter().any(|l| l.contains("Flag Name") && l.contains("required")), "{lines:?}");
    assert!(schema_lines("flag").len() > 3, "a short text lists the matching Types");
    assert!(schema_lines("zzz")[0].contains("no Type"));
}

#[test]
fn tab_completes_the_command_word() {
    let mut c = Console::new(true);
    c.line = "re".into();
    c.key(&Key::Tab);
    assert_eq!(c.line, "re", "repair and reveal share only 're'");
    c.line = "rep".into();
    c.key(&Key::Tab);
    assert_eq!(c.line, "repair ");
    c.line = "fire Open".into();
    c.key(&Key::Tab);
    assert_eq!(c.line, "fire Open", "only the command word is completed");
}

fn ext_script() -> Script {
    let data = json!({
        "player_start": {"name": "Hero"},
        "rules": [
            {"name": "Dormant", "Is Active": false, "conditions": [], "actions": [set_flag("late", true)]},
            {"name": "Slow", "Run Once": false, "conditions": [], "actions": [set_flag("first", true), {"Type": "OP Wait", "Seconds": 5}, set_flag("second", true)]},
        ],
        "environment": {}, "volumes": null, "ships": []
    });
    Script::new(&data, Value::Null)
}

#[test]
fn counter_sets_an_op_counter_and_counters_lists_it() {
    let mut sc = ext_script();
    assert_eq!(parse("counter kills 3", "Hero", false), Ok(Command::Acts { acts: vec![json!({"Type": "OP Set Counter", "Counter Name": "kills", "Value": 3.0})], god: None }));
    assert!(parse("counter kills many", "Hero", false).is_err());
    assert!(parse("counter kills 3", "Hero", false).unwrap().cheats() && !parse("counters", "Hero", false).unwrap().cheats());
    assert_eq!(run(&mut sc, "counters", &mut world(), None).1.lines, ["no counter has been set"]);
    run(&mut sc, "counter kills 3", &mut world(), None);
    assert_eq!(sc.ext.counter("kills"), 3.0);
    assert_eq!(run(&mut sc, "counters", &mut world(), None).1.lines, ["kills = 3"]);
}

#[test]
fn why_says_when_a_rule_is_inactive_or_partway_through_its_actions() {
    let mut sc = ext_script();
    let (_, o) = run(&mut sc, "why Dormant", &mut world(), None);
    assert!(o.lines.iter().any(|l| l.contains("inactive")), "{:?}", o.lines);
    assert!(!o.lines.iter().any(|l| l.contains("runs on the next step")));
    run(&mut sc, "fire Slow", &mut world(), None);
    assert!(sc.flag("first") && !sc.flag("second"), "fire stops at the wait like a firing does");
    let (_, o) = run(&mut sc, "why Slow", &mut world(), None);
    assert!(o.lines.iter().any(|l| l.contains("busy") && l.contains("OP Wait")), "{:?}", o.lines);
}

#[test]
fn the_command_table_and_the_parser_agree() {
    let mut names = std::collections::HashSet::new();
    for e in TABLE {
        assert!(names.insert(e.name), "{} is listed twice", e.name);
        let parsed = parse(e.example, "Hero", false).unwrap_or_else(|err| panic!("the example of {}: {err}", e.name));
        assert_eq!(parsed.cheats(), e.cheats, "{}: the table and Command::cheats disagree", e.name);
        assert!(e.example.split_whitespace().next().is_some_and(|w| w == e.name), "{}: the example starts with the command", e.name);
        for a in e.alias {
            assert!(parse(&format!("{a} {}", e.example.split_once(' ').map_or("", |x| x.1)), "Hero", false).is_ok() || *a == "?", "alias {a}");
        }
    }
}

/// The other direction of the check above: a word the parser answers to needs a row in `TABLE`, or `help` would not show it.
#[test]
fn every_word_the_parser_accepts_is_in_the_table() {
    let src = include_str!("../console.rs");
    let body = &src[src.find("match word.to_lowercase().as_str() {").expect("the parser's match")..];
    let body = &body[..body.find("\nfn flag_word").expect("end of parse")];
    let mut seen = 0;
    for line in body.lines().filter(|l| l.starts_with("        \"")) {
        let Some((pat, _)) = line.split_once("=>") else { continue };
        for word in pat.split('|').filter_map(|w| w.trim().strip_prefix('"')?.split('"').next()).filter(|w| !w.is_empty()) {
            seen += 1;
            assert!(entry_named(word).is_some() || PLANNED.contains(&word), "`{word}` is parsed but has no row in console::TABLE, so `help` hides it");
        }
    }
    assert!(seen > 40, "the scan found only {seen} command words: did the parser's layout change?");
}

/// The table's `about` text cites rule Types by name. Each must still exist in `RULE_TYPES` (a rename there fails here), and each
/// must still be cited by the table (a rename here fails too), so the free text cannot drift from the vocabulary.
#[test]
fn the_rule_types_the_table_cites_exist_in_the_vocabulary() {
    const CITED: &[&str] = &[
        "Break Tow",
        "Damage Group/Unit by X percent",
        "Destroy Group/Unit",
        "End Game",
        "Goto Next Level",
        "GroupA to attack GroupB",
        "NIS End",
        "OP Set Counter",
        "OP Wait",
        "Play Music Track",
        "Play speech event",
        "Set Flag Action",
        "Set Fleet Primary Ship",
        "Set Group/Unit AI Stance",
        "Set Group/Unit Visibility",
        "Set Group/Unit Vulnerability",
        "Speech Event Played Once",
        "Start Timer",
        "Stop Timer",
        "Tow Ship",
    ];
    let text: String = TABLE.iter().map(|e| format!("{} {}\n", e.usage, e.about)).collect();
    for name in CITED {
        assert!(schema::RULE_TYPES.iter().any(|t| t.name == *name), "'{name}' is not in RULE_TYPES");
        assert!(text.contains(name), "'{name}' is no longer cited by the console table; update CITED");
    }
    // Anything in the vocabulary the table also cites must be listed, so a new citation gets pinned.
    for t in schema::RULE_TYPES {
        if text.contains(t.name) {
            assert!(CITED.contains(&t.name), "the console table cites '{}': add it to CITED", t.name);
        }
    }
}

#[test]
fn help_lists_commands_by_group_and_marks_the_cheats() {
    let all = help_lines(None).join("\n");
    for g in ["Cheats:", "Mission state:", "Raw rule access:"] {
        assert!(all.contains(g), "{g}");
    }
    for e in TABLE {
        assert!(all.contains(e.usage), "{} is missing from help", e.name);
    }
    assert!(all.contains("Keys:") && all.contains("PageUp") && all.contains("(also: do)"), "keys and aliases are listed");
    assert!(all.contains("*god") && all.contains(" flags"), "cheats carry a star, queries do not");
    let one = help_lines(Some("GOD"));
    assert!(one.iter().any(|l| l.contains("usage:") && l.contains("god [on|off]")) && one.iter().any(|l| l.contains("example: god on")));
    assert!(one.last().unwrap().contains("marks the session"));
    assert!(help_lines(Some("flags")).last().unwrap().contains("does not mark"));
    assert_eq!(parse("help why", "Hero", false), Ok(Command::Help(Some("why".into()))));
}

#[test]
fn help_rows_split_into_a_command_column_and_a_description() {
    let lines = help_lines(None);
    for e in TABLE {
        let row = lines.iter().find(|l| l.split(HELP_COLUMN).next().is_some_and(|c| c.trim_start_matches([' ', '*']) == e.usage)).unwrap();
        assert!(row.split(HELP_COLUMN).nth(1).unwrap().starts_with(e.about), "{} has its description in the second column", e.name);
    }
    for (key, what) in KEYS {
        assert!(lines.contains(&format!("   {key}{HELP_COLUMN}{what}")), "key '{key}' has its description in the second column");
    }
    assert!(lines.iter().all(|l| l.matches(HELP_COLUMN).count() <= 1), "at most one column break per row");
}

#[test]
fn an_unknown_command_names_the_nearest_one() {
    let err = |l: &str| parse(l, "Hero", false).unwrap_err();
    assert!(err("goh").contains("did you mean god") && err("goh").contains("`help`"), "{}", err("goh"));
    assert!(err("revael").contains("did you mean reveal"));
    assert!(err("flag").contains("did you mean flags"));
    assert!(!err("xyzzyplugh").contains("did you mean"), "nothing is near");
    assert!(help_lines(Some("rapair"))[0].contains("did you mean repair"));
}

#[test]
fn kill_spares_another_unit_with_the_same_name() {
    let mut sc = script();
    let mut w = world();
    w.push(unit(4, "Raider", "Pirates"));
    let cmd = parse("kill", "Hero", false).unwrap();
    let mut out = vec![];
    sc.console_run(&cmd, &mut w, Some(e(3)), &mut out);
    assert!(matches!(&out[..], [Fx::Destroy(u)] if u == &[e(3)]), "only the target, though the spec names both");
}

/// `docs/examples/gate-ambush.mission.json` is the worked example of `docs/missions.md` ("Rules, step by step"): it must stay
/// valid for the schema and the checker, and its rules must run.
#[test]
fn the_documented_example_mission_passes_the_checker_and_plays() {
    let mission: Value = serde_json::from_str(include_str!("../../../../docs/examples/gate-ambush.mission.json")).expect("the example is JSON");
    let problems = crate::rules::check::check(&mission, &Value::Null, &Value::Null);
    let errors: Vec<String> = problems.iter().filter(|p| p.level == crate::rules::check::Level::Error).map(ToString::to_string).collect();
    assert!(errors.is_empty(), "{errors:#?}");
    let warnings: Vec<String> = problems.iter().map(ToString::to_string).collect();
    assert!(warnings.is_empty(), "the example is meant to be clean: {warnings:#?}");
    let mut sc = Script::new(&mission, Value::Null);
    let hero = |pos: Vec3| Unit { name: "Dauntless".into(), owner: "Hero".into(), primary: true, speed: Some(0.0), ..Unit::new(e(10), 10, pos) };
    let (fx, _) = sc.step(&[hero(Vec3::ZERO)], 0.1, false);
    assert!(fx.is_empty());
    assert!(sc.task_active("Reach the gate"), "the Start rule activates the first task");
    assert_eq!(sc.ext.counter("raiders sunk"), 0.0);
    // Sailing into the gate runs the cutscene up to its wait, and the rest four seconds later.
    sc.step(&[hero(crate::data::conv(400.0, 600.0, 0.0))], 0.1, false);
    assert!(sc.nis && !sc.task_active("Clear the gate"), "the cutscene is waiting");
    for _ in 0..45 {
        sc.step(&[hero(crate::data::conv(400.0, 600.0, 0.0))], 0.1, false);
    }
    assert!(!sc.nis && sc.task_active("Clear the gate"), "the wait ended and the actions after it ran");
}

// ------------------------------------------------------------------------------------------------------------ scrollback

fn console_with(lines: usize) -> Console {
    let mut c = Console::new(true);
    c.say((0..lines).map(|i| format!("line {i}")).collect::<Vec<_>>().join("\n"));
    c
}

#[test]
fn page_keys_and_ctrl_home_end_move_the_view_through_the_output() {
    let mut c = console_with(100);
    assert_eq!(c.scroll, 0, "output starts at the end");
    c.key(&Key::PageUp);
    assert_eq!(c.scroll, SHOWN - 1, "a page keeps one line of overlap");
    c.key(&Key::PageDown);
    assert_eq!(c.scroll, 0);
    c.key(&Key::PageDown);
    assert_eq!(c.scroll, 0, "cannot go below the end");
    assert_eq!(c.key_with(&Key::Home, true), Edit::None);
    assert_eq!(c.scroll, 100 - SHOWN, "Ctrl+Home puts the first line at the top of the panel");
    c.key(&Key::PageUp);
    assert_eq!(c.scroll, 100 - SHOWN, "cannot go above the start");
    c.key_with(&Key::End, true);
    assert_eq!(c.scroll, 0);
    c.key(&Key::Home);
    assert_eq!(c.scroll, 0, "Home alone is not a scroll key");
}

#[test]
fn scroll_by_clamps_and_a_short_log_does_not_scroll() {
    let mut c = console_with(5);
    c.scroll_by(10);
    assert_eq!(c.scroll, 0, "everything fits");
    let mut c = console_with(40);
    c.scroll_by(WHEEL_LINES as isize);
    assert_eq!(c.scroll, WHEEL_LINES);
    c.scroll_by(-100);
    assert_eq!(c.scroll, 0);
    c.scroll_by(1000);
    assert_eq!(c.scroll, 40 - SHOWN);
}

#[test]
fn new_output_follows_only_a_view_that_was_at_the_end() {
    let mut c = console_with(50);
    c.say("new at the end");
    assert_eq!(c.scroll, 0, "at the bottom: stays at the bottom");
    c.scroll_by(10);
    c.say("one\ntwo\nthree");
    assert_eq!(c.scroll, 13, "scrolled back: the same lines stay in view, the marker counts the new ones");
    let end = c.log.len() - c.scroll;
    assert_eq!(c.log[end - 1], "line 40", "the last line in view is the same one after the new output arrived");
}

#[test]
fn submitting_a_line_returns_to_the_end() {
    let mut c = console_with(50);
    c.scroll_by(20);
    c.key(&Key::Character("x".into()));
    assert_eq!(c.key(&Key::Enter), Edit::Submit("x".into()));
    assert_eq!(c.scroll, 0);
}

#[test]
fn the_scrollback_is_capped_and_the_view_stays_inside_it() {
    let mut c = console_with(LOG_LINES + 500);
    assert_eq!(c.log.len(), LOG_LINES);
    assert_eq!(c.log[0], "line 500", "the oldest lines are the ones dropped");
    c.scroll_top();
    assert_eq!(c.scroll, LOG_LINES - SHOWN);
    c.say("more");
    assert!(c.scroll <= c.max_scroll());
}

// ------------------------------------------------------------------------------------------------------------------- `fps`

#[test]
fn fps_toggles_or_sets_the_counter_without_marking_cheats() {
    assert_eq!(parse("fps", "Hero", false), Ok(Command::Fps(None)));
    assert_eq!(parse("fps on", "Hero", false), Ok(Command::Fps(Some(true))));
    assert_eq!(parse("fps off", "Hero", false), Ok(Command::Fps(Some(false))));
    assert!(parse("fps maybe", "Hero", false).is_err());
    assert!(parse("fps on off", "Hero", false).unwrap_err().starts_with("usage: fps"));
    assert!(!parse("fps", "Hero", false).unwrap().cheats(), "a view command");
    let mut sc = script();
    let (out, o) = run(&mut sc, "fps on", &mut world(), None);
    assert!(out.is_empty());
    assert_eq!(o.view, vec![ViewChange::Fps(Some(true))], "the ECS side owns the saved setting");
}

#[test]
fn fps_is_in_the_help_table_and_tab_offers_on_and_off() {
    let e = entry_named("fps").expect("in the table");
    assert!(!e.cheats && help_lines(None).iter().any(|l| l.contains("fps [on|off]")));
    let c = completions("fps o", &Names::default());
    let shown: Vec<&str> = c.items.iter().map(|i| i.0.as_str()).collect();
    assert_eq!(shown, vec!["on", "off"]);
}

/// Every row of `KEYS` (the `help` text) names keys `Console::key_with` really acts on, and a new row must be added here.
#[test]
fn the_keys_help_lists_match_what_key_with_does() {
    // Each effect is measured on a console that has lines, history and a completable word, so a dead key shows no change.
    fn state(c: &Console) -> (String, usize, Option<Edit>) {
        (c.line.clone(), c.scroll, None)
    }
    let fresh = || {
        let mut c = console_with(100);
        c.history = vec!["first".into(), "second".into()];
        c.line = "rep".into();
        c
    };
    // (the word `KEYS` uses, the key, Ctrl held, a console set up so that the key must change the line or the scroll)
    let setup_scrolled = || {
        let mut c = fresh();
        c.scroll_by(10);
        c
    };
    let cases: Vec<(&str, Key, bool, Console)> = vec![
        ("Tab", Key::Tab, false, fresh()),
        ("Up", Key::ArrowUp, false, fresh()),
        ("Down", Key::ArrowDown, false, fresh()),
        ("PageUp", Key::PageUp, false, fresh()),
        ("PageDown", Key::PageDown, false, setup_scrolled()),
        ("Ctrl+Home", Key::Home, true, fresh()),
        ("Ctrl+End", Key::End, true, setup_scrolled()),
    ];
    let mut covered = std::collections::HashSet::new();
    for (name, key, ctrl, mut c) in cases {
        let before = state(&c);
        c.key_with(&key, ctrl);
        assert_ne!(state(&c), before, "{name} is listed in KEYS but key_with does nothing with it");
        covered.insert(name);
    }
    let mut c = fresh();
    assert_eq!(c.key_with(&Key::Escape, false), Edit::Close, "Escape closes");
    covered.insert("Escape");
    // Every key word in KEYS must be one of the cases above (the mouse wheel and the console key are handled in the system, not here).
    for (keys, _) in KEYS {
        for word in keys.split(['/', ',', ' ']).filter(|w| !w.is_empty()) {
            let known = covered.contains(word) || ["or", "the", "console", "key", "mouse", "wheel"].contains(&word);
            assert!(known, "KEYS lists '{word}' but this test does not exercise it: add a case");
        }
    }
    for want in covered {
        assert!(KEYS.iter().any(|(k, _)| k.contains(want)), "key_with handles {want} but KEYS does not list it");
    }
}

/// A battle that runs no rules at all (a map without a script, a lobby battle): the script is empty, the world is the ships.
fn bare() -> Script {
    Script::new(&json!({"rules": []}), Value::Null)
}
/// `line` run with what the battle offers, as the ECS side does: the effects, the outcome.
fn run_in(caps: Caps, sc: &mut Script, line: &str, w: &mut [Unit], target: Option<Entity>) -> (Vec<Fx>, Outcome) {
    let cmd = parse(line, "Hero", false).unwrap_or_else(|e| panic!("{line}: {e}"));
    let env = Env { target, caps, word: line.split_whitespace().next().unwrap_or_default().to_lowercase(), ..Env::default() };
    let mut out = vec![];
    let o = sc.console_run_with(&cmd, w, &env, &mut out);
    (out, o)
}

#[test]
fn what_each_command_needs_follows_what_it_touches() {
    let needs = |line: &str| parse(line, "Hero", false).unwrap_or_else(|e| panic!("{line}: {e}")).needs();
    for line in ["help", "fps on", "hud off", "cam free", "schema Teleport", ""] {
        assert_eq!(needs(line), Needs::Nothing, "{line}: the view and the help run on any screen");
    }
    for line in [
        "god",
        "repair",
        "kill",
        "reveal",
        "tp 1 2",
        "tp 1 2 3",
        "ships",
        "inspect",
        "where",
        "mark spot",
        "damage 0.5",
        "restart",
        "cam player",
        "win",
        "lose",
        r#"act {"Type": "Destroy Group/Unit", "Group Name": "Hero"}"#,
        r#"cond {"Type": "Group has X members", "Group Name": "Hero", "Equivalence": "Equal To", "number": 1}"#,
    ] {
        assert_eq!(needs(line), Needs::World, "{line}: only the battle's ships");
    }
    for line in [
        "tp Harbour",
        "fire gate",
        "why gate",
        "flags",
        "timers",
        "tasks",
        "counters",
        "rules",
        "skip",
        "list groups",
        "find x",
        "show volumes",
        "hide all",
        "set key",
        "timer t start",
        "task Escape complete",
        "counter k 3",
        "attack A B",
        "stance A aggressive",
        "ally A B",
        "hostile A B",
        "tow A B",
        "untow A B",
        "say Opening",
        r#"act {"Type": "Set Flag Action", "Flag Name": "x", "Boolean Value": true}"#,
        // Cutscenes, the ship handoff, the camera and music are rule actions like any other: every map with a script runs them.
        "nis end",
        "primary Hero,Escort",
        "cam follow Raiders",
        "music Battle",
    ] {
        assert_eq!(needs(line), Needs::Rules, "{line}: reads or writes the rules' state");
    }
}

#[test]
fn every_table_row_has_a_need_and_help_says_where_it_runs() {
    for e in TABLE {
        let n = needs_of(e);
        let text = help_lines(Some(e.name)).join("\n");
        assert!(text.contains(&format!("runs in: {}", n.describe())), "{}: {text}", e.name);
    }
    assert_eq!(needs_of(entry_named("god").unwrap()), Needs::World);
    assert_eq!(needs_of(entry_named("win").unwrap()), Needs::World);
    assert_eq!(needs_of(entry_named("flags").unwrap()), Needs::Rules);
}

#[test]
fn the_view_and_ship_commands_run_in_a_battle_without_any_rules() {
    let mut sc = bare();
    let mut w = vec![Unit { primary: true, ..unit(1, "Flagship", "Hero") }, unit(3, "Raider", "Pirates")];
    // View commands.
    for (line, view) in [("fps", ViewChange::Fps(None)), ("hud off", ViewChange::Hud(false)), ("cam free", ViewChange::FreeCam(true)), ("cam player", ViewChange::FreeCam(false))] {
        let (fx, o) = run_in(Caps::BARE, &mut sc, line, &mut w, None);
        assert_eq!((o.view.clone(), o.rejected), (vec![view], false), "{line}");
        assert!(fx.is_empty(), "{line}: the orbit camera of a skirmish is not a rule's to steer");
    }
    assert!(run_in(Caps::BARE, &mut sc, "help", &mut w, None).1.lines.iter().any(|l| l.contains("god")));
    // Moving, protecting and damaging the player's ship need only the ships.
    let (fx, o) = run_in(Caps::BARE, &mut sc, "tp 12 -30", &mut w, None);
    assert!(!o.rejected, "{:?}", o.lines);
    assert!(matches!(fx.as_slice(), [Fx::Teleport(ids, p)] if ids == &[e(1)] && (p.x, p.z) == (12.0, 30.0)), "{} effect(s)", fx.len());
    let (fx, o) = run_in(Caps::BARE, &mut sc, "god on", &mut w, None);
    assert!(!o.rejected, "{:?}", o.lines);
    assert!(matches!(fx.as_slice(), [Fx::Invuln(ids, v)] if ids == &[e(1)] && *v == 1.0), "{} effect(s)", fx.len());
    let (fx, _) = run_in(Caps::BARE, &mut sc, "kill", &mut w, Some(e(3)));
    assert!(matches!(fx.as_slice(), [Fx::Destroy(ids)] if ids == &[e(3)]), "{} effect(s)", fx.len());
    let (fx, _) = run_in(Caps::BARE, &mut sc, "damage 0.5", &mut w, None);
    assert!(matches!(fx.as_slice(), [Fx::Damage(ids, _)] if ids == &[e(1)]), "{} effect(s)", fx.len());
    assert_eq!(run_in(Caps::BARE, &mut sc, "repair", &mut w, None).1.repair, vec![e(1)]);
    assert!(run_in(Caps::BARE, &mut sc, "restart", &mut w, None).1.restart);
    // Inspection.
    let o = run_in(Caps::BARE, &mut sc, "ships", &mut w, None).1;
    assert!(o.lines.last().is_some_and(|l| l == "2 unit(s)"), "{:?}", o.lines);
    assert!(run_in(Caps::BARE, &mut sc, "where", &mut w, None).1.lines[0].contains("Flagship"));
    assert!(run_in(Caps::BARE, &mut sc, "inspect", &mut w, Some(e(3))).1.lines[0].contains("Raider"));
    let (fx, o) = run_in(Caps::BARE, &mut sc, "reveal", &mut w, None);
    assert!(!o.rejected, "{:?}", o.lines);
    let _ = fx;
}

#[test]
fn rule_commands_say_what_they_need_in_a_battle_without_rules() {
    let mut sc = bare();
    let mut w = vec![Unit { primary: true, ..unit(1, "Flagship", "Hero") }];
    for line in ["flags", "rules", "fire gate", "tp Harbour", "set key", "counter n 1", "show volumes", "list groups", "skip", "stance Hero aggressive"] {
        let (fx, o) = run_in(Caps::BARE, &mut sc, line, &mut w, None);
        let word = line.split(' ').next().unwrap();
        assert_eq!(o.lines, vec![format!("{word}: needs rules (this battle runs no rules script: its map has no script.json)")], "{line}");
        assert!(o.rejected && fx.is_empty() && o.view.is_empty(), "{line} must not run");
    }
}

#[test]
fn a_skirmish_script_runs_every_rule_command() {
    let mut sc = script();
    let mut w = world();
    let skirmish = Caps::SCRIPT;
    assert_eq!(run_in(skirmish, &mut sc, "flags", &mut w, None).1.lines, vec!["no flag has been set"]);
    assert!(run_in(skirmish, &mut sc, "rules", &mut w, None).1.lines.iter().any(|l| l.contains("Open the gate")));
    let (_, o) = run_in(skirmish, &mut sc, "fire vault", &mut w, None);
    assert!(!o.rejected && o.lines[0].starts_with("fired 'Open the vault'"), "{:?}", o.lines);
    assert!(sc.flag("vault"));
    let (fx, o) = run_in(skirmish, &mut sc, "tp Harbour", &mut w, None);
    assert!(!o.rejected && matches!(fx.as_slice(), [Fx::Teleport(..)]), "{:?}", o.lines);
    // #939 step 8: `win` / `lose` end every battle with a script through its rules' actions (one end path); without a script the
    // battle is decided at once.
    for (line, won) in [("win", true), ("lose", false)] {
        let mut sc = script();
        let (_, o) = run_in(skirmish, &mut sc, line, &mut w, None);
        assert!(!o.rejected && o.end_battle.is_none() && o.lines[0].starts_with("battle "), "{line}: {:?}", o.lines);
        let kind = if won { crate::rules::EndKind::Human } else { crate::rules::EndKind::Nobody };
        assert_eq!(sc.end.as_ref().map(|e| &e.kind), Some(&kind), "{line}: the rules' end");
        assert_eq!(run_in(Caps::BARE, &mut sc, line, &mut w, None).1.end_battle, Some(won), "{line} with no script");
    }
    // #939 step 7: a skirmish script runs the cutscene, handoff, camera and music actions as a mission does.
    for line in ["nis end", "primary Hero,Escort", "cam follow Hero", "music Battle"] {
        let (_, o) = run_in(skirmish, &mut sc, line, &mut w, None);
        assert!(!o.rejected, "{line} runs: {:?}", o.lines);
        assert!(run_in(Caps::BARE, &mut sc, line, &mut w, None).1.rejected, "{line} needs a script");
    }
}

#[test]
fn the_panel_text_shows_the_window_hints_and_the_typed_line() {
    let mut c = Console::new(true);
    c.line = "go".into();
    assert_eq!(c.display(), "\n> go_", "empty output: just the prompt");
    for i in 0..SHOWN + 4 {
        c.say(format!("l{i}"));
    }
    let text = c.display();
    assert!(text.starts_with("^ 4 more above"), "{text}");
    assert!(text.ends_with(&format!("l{}\n> go_", SHOWN + 3)) && !text.contains("more below"), "following the output shows the newest line");
    c.scroll_by(2);
    let text = c.display();
    assert!(text.starts_with("^ 2 more above") && text.contains("v 2 more below") && !text.contains(&format!("l{}", SHOWN + 3)), "{text}");
    c.scroll_top();
    let text = c.display();
    assert!(!text.contains("more above") && text.starts_with("l0\n") && text.contains("v 4 more below"), "{text}");
}

#[test]
fn pasted_text_joins_the_line_on_one_line_and_within_its_limit() {
    let mut c = Console::default();
    c.key(&Key::Character("give ".into()));
    c.paste("gold\t100\r\n");
    assert_eq!(c.line, "give gold 100", "breaks and tabs become spaces, the trailing break is dropped");
    c.paste(&"x".repeat(MAX_LINE));
    assert_eq!(c.line.chars().count(), MAX_LINE);
}

/// `why` reads a rule's own edge latch: a ship that has just come into the volume is reported as entering.
#[test]
fn why_reads_the_rules_own_volume_latch() {
    let data = json!({
        "volumes": {"v": [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]]},
        "rules": [{"name": "Arrive", "conditions": [
            {"Type": "Enter Volume", "Group Name": "g", "Volume Name": "v"},
            {"Type": "Flag Condition", "Flag Name": "never", "Boolean Value": "TRUE"}], "actions": []}],
    });
    let mut sc = script_with(data);
    let at = |x: f32| vec![Unit { owner: "g".into(), speed: Some(0.0), ..Unit::new(e(1), -1, Vec3::new(x, 0.0, -5.0)) }];
    sc.step(&at(50.0), 0.1, false);
    let lines = sc.why(0, &at(5.0));
    assert!(lines[1].starts_with("  yes"), "{lines:?}");
    assert!(sc.why(0, &at(5.0))[1].starts_with("  yes"), "asking changes no latch");
    assert_eq!(sc.rules[0].conds.len(), 2, "the conditions are put back");
}
