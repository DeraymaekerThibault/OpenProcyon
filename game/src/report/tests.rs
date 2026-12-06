use super::*;

fn hide(home: &str, user: &str, names: &[&str]) -> Hide {
    Hide { home: Some(home.into()), user: Some(user.into()), names: names.iter().map(|n| n.to_string()).collect() }
}

#[test]
fn the_home_folder_and_user_name_are_hidden_in_every_form() {
    let text = r#"loading C:\Users\Ann\AppData\openprocyon\assets
c:\users\ann\x and C:/Users/Ann/y and "C:\\Users\\Ann\\z"
Ann hosted; Annabel joined; ann_2 too; name=Ann."#;
    let out = redact(text, &hide(r"C:\Users\Ann", "Ann", &[]));
    assert_eq!(
        out,
        r#"loading <home>\AppData\openprocyon\assets
<home>\x and <home>/y and "<home>\\z"
<user> hosted; Annabel joined; ann_2 too; name=<user>."#
    );
    assert_eq!(redact("/home/bo/.local and bo", &hide("/home/bo/", "bo", &[])), "<home>/.local and <user>");
    // A one-letter name or an empty home changes nothing.
    assert_eq!(redact("a b c", &hide("/", "a", &["c"])), "a b c");
}

#[test]
fn player_names_and_addresses_are_hidden() {
    let text = "lobby: Captain Flint joined (Flint's game); Bob ready
network: the host is at 192.168.1.20:47624, relay 203.0.113.7, peer [2001:db8::7]:5 and fe80::1%3
2026-12-05T17:11:22.123Z INFO openprocyon::net: hash 00ab12cd34ef5678 v0.2.0 tick 1:2";
    let names = vec!["Flint".into(), "Captain Flint".into(), "Bob".into(), " ".into()];
    let out = redact(text, &Hide { names, ..default() });
    assert_eq!(
        out,
        "lobby: <name> joined (<name>'s game); <name> ready
network: the host is at <ip>:47624, relay <ip>, peer [<ip>]:5 and <ip>%3
2026-12-05T17:11:22.123Z INFO openprocyon::net: hash 00ab12cd34ef5678 v0.2.0 tick 1:2"
    );
}

#[test]
fn a_long_log_keeps_its_start_and_its_end() {
    let log: String = (0..100_000).map(|i| format!("line {i}\n")).collect();
    let out = cut(&log, 100_000);
    assert!(out.len() <= 100_000 + 64, "{}", out.len());
    assert!(out.starts_with("line 0\nline 1\n"));
    assert!(out.ends_with("line 99999\n"));
    assert!(out.contains(" bytes left out ...]"));
    assert_eq!(cut("short", 10), "short");
    // Never cut inside a character.
    let wide = "é".repeat(50_000);
    assert!(cut(&wide, 1000).len() < 1100);
}

#[test]
fn a_report_holds_the_header_the_log_and_the_snapshots_and_nothing_else() {
    let csvs = [("desync-120-p1.csv".to_string(), "tick,ship\n120,3\n".to_string())];
    let r = build(Some("K7QXM"), Some(1), "openprocyon.log", "INFO start /home/cy/x\nBob joined\n", &csvs, &hide("/home/cy", "cy", &["Bob"]));
    assert_eq!(r.code.as_deref(), Some("K7QXM"));
    assert_eq!(r.player, Some(1));
    let names: Vec<&str> = r.parts.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(names, ["openprocyon.log", "desync-120-p1.csv"]);
    let sections: Vec<&str> = r.text.lines().filter_map(|l| l.strip_prefix("===== ")?.strip_suffix(" =====")).collect();
    assert_eq!(sections, names, "one section per part, no other file");
    let header = r.text.split("\n=====").next().unwrap();
    let keys: Vec<&str> = header.lines().skip(1).filter_map(|l| l.split_once(": ").map(|(k, _)| k)).collect();
    assert_eq!(keys, ["version", "system", "game code", "player"], "{header}");
    assert!(r.text.contains("INFO start <home>/x\n<name> joined\n"), "{}", r.text);
    assert!(!r.text.contains("/home/cy") && !r.text.contains("Bob"));
    assert_eq!(r.parts[0].1, "INFO start <home>/x\n<name> joined\n".len());
}

#[test]
fn a_report_fits_the_relays_cap_whatever_the_log() {
    let log = "x".repeat(30 << 20);
    let csvs = [("desync-1-p0.csv".to_string(), "y".repeat(1 << 20))];
    let r = build(None, None, "openprocyon.log", &log, &csvs, &Hide::default());
    assert!(r.text.len() <= BUDGET, "{}", r.text.len());
    assert!(r.parts[1].1 <= CSV_MAX + 64);
}

#[test]
fn a_crash_is_a_panic_logged_at_error_level() {
    assert!(crashed("2026-12-05T16:05:13Z ERROR openprocyon::logging: panic: panicked at src/ship.rs:3:1:\nboom\n"));
    assert!(!crashed("2026-12-05T16:05:13Z INFO openprocyon: no panic: here\n"));
    assert!(!crashed("WARN a panic: in a warning\n"));
}

/// #865: a player's game always asks before a report leaves it; only a scripted run (the battle check) sends unasked, and only when
/// told to.
#[test]
fn only_a_scripted_run_sends_a_report_unasked() {
    assert!(!sends_unasked(false, Some("1")), "PROCYON_SEND_REPORT alone does nothing in a player's game");
    assert!(!sends_unasked(true, None) && !sends_unasked(true, Some("0")));
    assert!(sends_unasked(true, Some("1")));
}

/// #861 review, bug 1: every name the run saw is in the one list both reports hide.
#[test]
fn every_name_the_run_saw_is_hidden() {
    seen("Quillon");
    seen(" Quillon ");
    seen("Q");
    let names = seen_names();
    assert_eq!(names.iter().filter(|n| *n == "Quillon").count(), 1, "once, trimmed");
    assert!(!names.iter().any(|n| n == "Q"), "a one-letter name is not hidden (it would hide letters everywhere)");
    let out = redact("Quillon joined", &Hide { names, ..Default::default() });
    assert_eq!(out, format!("{NAME} joined"));
}
