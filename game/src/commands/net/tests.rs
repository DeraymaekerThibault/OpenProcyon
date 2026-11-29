use super::hello::{data_digests, differences, digest_value};
use super::*;
use crate::commands::{NetId, NetKind};
use serde_json::{Value, json};

fn hello(player: u8) -> Hello {
    Hello {
        protocol: PROTOCOL,
        build: "0.2.0".into(),
        os: "windows x86_64".into(),
        player: PlayerId(player),
        seed: 1,
        mods: vec![],
        setup: "s".into(),
        data: [("ships/Ship_A/ship.json".to_string(), "1".to_string()), ("data/weapons/guns.json".into(), "2".into())].into(),
    }
}

fn read_all(bytes: &[u8]) -> Vec<Result<Option<Msg>, String>> {
    let mut r = std::io::BufReader::new(bytes);
    let mut out = vec![];
    loop {
        let m = read_message(&mut r);
        let end = !matches!(m, Ok(Some(_)));
        out.push(m);
        if end {
            return out;
        }
    }
}

#[test]
fn every_message_survives_the_wire_and_the_stream_ends_cleanly() {
    let ship = NetId { kind: NetKind::Ship, index: 3 };
    let msgs = [
        Msg::Ask { protocol: PROTOCOL },
        Msg::Setup { lobby: json!({"map": "border_dispute", "slots": [{"kind": "human"}]}), seed: 7 },
        Msg::Hello(hello(1)),
        Msg::Start,
        Msg::Refuse { reasons: vec!["mods differ".into()] },
        Msg::Turn { player: PlayerId(1), tick: 9, orders: vec![Saved::Stop { ship }, Saved::FleetAttack], sync: Some((30, u64::MAX)) },
        Msg::Turn { player: PlayerId(0), tick: 4, orders: vec![], sync: None },
        Msg::Bye { why: "player 1 left (it left the match)".into(), desync: None },
        Msg::Bye { why: "player 0 left (desync at tick 120)".into(), desync: Some(120) },
    ];
    let wire: Vec<u8> = msgs.iter().flat_map(encode).collect();
    assert_eq!(wire.iter().filter(|&&b| b == b'\n').count(), msgs.len(), "one line each");
    let read = read_all(&wire);
    assert_eq!(read.len(), msgs.len() + 1);
    for (m, r) in msgs.iter().zip(&read) {
        assert_eq!(r.as_ref().unwrap().as_ref(), Some(m));
    }
    assert_eq!(read.last().unwrap(), &Ok(None), "the end of the stream");
}

#[test]
fn a_line_over_the_cap_a_cut_off_line_and_garbage_are_errors_not_allocations() {
    let mut long = vec![b'x'; MAX_LINE + 100];
    long.push(b'\n');
    assert!(read_all(&long)[0].as_ref().unwrap_err().contains("over 64 KiB"));
    assert_eq!(read_all(br#"{"type":"start"}"#)[0], Err("a cut-off message".into()));
    assert!(read_all(b"{\"type\":\"launch_missiles\"}\n")[0].as_ref().unwrap_err().contains("cannot read"));
}

#[test]
fn a_hello_of_another_protocol_still_reads_and_is_refused_for_its_version_alone() {
    let wire = b"{\"type\":\"hello\",\"protocol\":7,\"something_new\":[1,2]}\n";
    let Ok(Some(Msg::Hello(theirs))) = read_all(wire).remove(0) else { panic!("reads") };
    let reasons = differences(&hello(0), &theirs);
    assert_eq!(reasons.len(), 1);
    assert!(reasons[0].contains("protocol") && reasons[0].contains(&format!("version {PROTOCOL}")) && reasons[0].contains('7'), "{reasons:?}");
}

#[test]
fn the_refusal_lists_each_difference_readably() {
    let host = hello(0);
    assert!(differences(&host, &hello(1)).is_empty(), "the slot is not a difference");
    let linux = Hello { os: "linux x86_64".into(), ..hello(1) };
    assert!(differences(&host, &linux).is_empty(), "another operating system on the same CPU is not a difference (portable maths, #745)");
    let mut other = hello(1);
    other.os = "linux aarch64".into();
    other.mods = vec!["remaster".into()];
    other.seed = 2;
    other.setup = "t".into();
    other.data.insert("ships/Ship_A/ship.json".into(), "9".into());
    other.data.remove("data/weapons/guns.json");
    other.data.insert("ships/Ship_B/ship.json".into(), "3".into());
    let reasons = differences(&host, &other);
    let expect = [
        "CPU: the host is windows x86_64, the joining machine linux aarch64",
        "seed: the host has 1, the joining machine 2",
        "mods: the host has [], the joining machine [\"remaster\"]",
        "lobby setup",
        "only the host has data/weapons/guns.json",
        "ships/Ship_A/ship.json differs",
        "only the joining machine has ships/Ship_B/ship.json",
    ];
    assert_eq!(reasons.len(), expect.len(), "{reasons:#?}");
    for (r, e) in reasons.iter().zip(expect) {
        assert!(r.contains(e), "{r:?} should say {e:?}");
    }
    let mut many = hello(1);
    many.data = (0..30).map(|i| (format!("ships/S{i}/ship.json"), "x".to_string())).collect();
    let reasons = differences(&host, &many);
    assert!(reasons.last().unwrap().starts_with("and 12 more"), "{reasons:?}");
}

#[test]
fn a_digest_is_of_the_meaning_not_the_spelling() {
    let a: Value = serde_json::from_str(r#"{"Speed": 1, "Guns": ["a", "b"], "Hull": {"x": 2.5}}"#).unwrap();
    let b: Value = serde_json::from_str(r#"{ "Hull":{"x":2.50}, "Guns":["a","b"], "Speed":1.0 }"#).unwrap();
    assert_eq!(digest_value(&a), digest_value(&b), "key order, spacing and number spelling do not count");
    assert_ne!(digest_value(&a), digest_value(&json!({"Speed": 1, "Guns": ["b", "a"], "Hull": {"x": 2.5}})), "array order does");
    assert_ne!(digest_value(&json!({"a": "1"})), digest_value(&json!({"a": 1})), "a string is not a number");
}

#[test]
fn the_data_digests_cover_the_ships_the_weapons_and_the_chosen_map_only() {
    let root = std::env::temp_dir().join(format!("procyon-net-digest-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let file = |rel: &str, text: &str| {
        let p = root.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    };
    file("ships/Ship_A/ship.json", r#"{"a": 1}"#);
    file("ships/Ship_A/geometry.json", r#"{"big": true}"#);
    file("data/weapons/guns.json", "{}");
    file("data/weapons/bullets.json", "{}");
    file("maps/red_rover/map.json", "{}");
    file("maps/red_rover/script.json", "{}");
    file("maps/red_rover/sky.png", "not json");
    file("maps/ambush/map.json", "{}");
    file("data/asteroids.json", "{}");
    let keys: Vec<String> = data_digests(&root, "red_rover").into_keys().collect();
    assert_eq!(keys, ["data/weapons/bullets.json", "data/weapons/guns.json", "maps/red_rover/map.json", "maps/red_rover/script.json", "ships/Ship_A/ship.json"]);
    let before = data_digests(&root, "red_rover");
    file("ships/Ship_A/ship.json", r#"{"a": 2}"#);
    let after = data_digests(&root, "red_rover");
    assert_ne!(before["ships/Ship_A/ship.json"], after["ships/Ship_A/ship.json"]);
    assert_eq!(before["data/weapons/guns.json"], after["data/weapons/guns.json"]);
    let _ = std::fs::remove_dir_all(&root);
}

// ---- Real peers over localhost ---------------------------------------------------------------------------------------------

/// A host on a free localhost port, for the players `expected`.
fn host(expected: &[u8]) -> (NetPeer, String) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap().to_string();
    let mut peer = NetPeer::host(listener);
    peer.mine = Some(hello(0));
    peer.expected = expected.iter().map(|&p| PlayerId(p)).collect();
    (peer, addr)
}

/// A machine joining `addr` as `hello`'s player, its battle loaded.
fn joiner(addr: &str, hello: Hello) -> NetPeer {
    let mut peer = NetPeer::join(addr.into());
    peer.mine = Some(hello);
    peer
}

/// Pumps every peer until `done` holds (or fails after 10 s).
fn until(peers: &mut [&mut NetPeer], what: &str, done: impl Fn(&[&mut NetPeer]) -> bool) {
    let start = Instant::now();
    while !done(peers) {
        assert!(start.elapsed() < Duration::from_secs(10), "timed out waiting for {what}");
        for p in peers.iter_mut() {
            p.pump();
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn turn(player: u8, tick: u32, sync: Option<(u32, u64)>) -> Turn {
    Turn { player: PlayerId(player), tick, orders: vec![Saved::CeaseFire], sync }
}

#[test]
fn two_joining_machines_start_together_and_the_host_relays_every_turn_with_its_hash() {
    let (mut h, addr) = host(&[1, 2]);
    let (mut a, mut b) = (joiner(&addr, hello(1)), joiner(&addr, hello(2)));
    until(&mut [&mut h, &mut a], "player 1's hello", |p| p[0].links.iter().any(|l| l.player == Some(PlayerId(1))));
    assert!(!h.started && !a.started, "player 2 is not in yet: no start");
    until(&mut [&mut h, &mut a, &mut b], "the start", |p| p.iter().all(|p| p.started));
    a.send(turn(1, 4, Some((0, 7))));
    h.send(turn(0, 4, None));
    let (mut at_host, mut at_b, mut at_a) = (vec![], vec![], vec![]);
    let start = Instant::now();
    while at_host.is_empty() || at_b.len() < 2 || at_a.is_empty() {
        assert!(start.elapsed() < Duration::from_secs(10), "turns: host {at_host:?}, b {at_b:?}, a {at_a:?}");
        at_host.extend(h.receive(0));
        at_b.extend(b.receive(0));
        at_a.extend(a.receive(0));
    }
    assert_eq!(at_host, [turn(1, 4, Some((0, 7)))]);
    assert!(at_b.contains(&turn(1, 4, Some((0, 7)))) && at_b.contains(&turn(0, 4, None)), "the host relays player 1's turn: {at_b:?}");
    assert_eq!(at_a, [turn(0, 4, None)], "a machine does not get its own turns back");
}

#[test]
fn the_host_refuses_a_machine_on_other_data_or_a_taken_slot_and_keeps_waiting() {
    let (mut h, addr) = host(&[1]);
    let mut wrong = hello(1);
    wrong.mods = vec!["remaster".into()];
    let mut w = joiner(&addr, wrong);
    until(&mut [&mut h, &mut w], "the refusal", |p| p[1].refused.is_some());
    let why = w.refused.clone().unwrap();
    assert!(why.contains("refused") && why.contains("mods"), "{why}");
    assert_eq!(h.gone, None, "a refused machine does not end the match");
    let mut host_slot = joiner(&addr, hello(0));
    until(&mut [&mut h, &mut host_slot], "the slot refusal", |p| p[1].refused.is_some());
    assert!(host_slot.refused.as_ref().unwrap().contains("slot 0"), "{:?}", host_slot.refused);
    let mut ok = joiner(&addr, hello(1));
    until(&mut [&mut h, &mut ok], "the start", |p| p[0].started && p[1].started);
}

#[test]
fn a_machine_that_leaves_ends_the_match_for_everyone_with_its_reason() {
    let (mut h, addr) = host(&[1, 2]);
    let (mut a, mut b) = (joiner(&addr, hello(1)), joiner(&addr, hello(2)));
    until(&mut [&mut h, &mut a, &mut b], "the start", |p| p.iter().all(|p| p.started));
    a.leave("desync at tick 30", Some(30));
    drop(a);
    until(&mut [&mut h, &mut b], "the news", |p| p[0].gone.is_some() && p[1].gone.is_some());
    assert_eq!(h.gone(), Some("player 1 left (desync at tick 30)".into()));
    assert_eq!(b.gone(), h.gone(), "the host tells the others");
    assert_eq!((h.desync(), b.desync()), (Some(30), Some(30)), "and the desync's tick, so each writes its own state then");
}

#[test]
fn a_joining_machine_whose_host_vanishes_hears_that_the_host_left() {
    let (mut h, addr) = host(&[1]);
    let mut a = joiner(&addr, hello(1));
    until(&mut [&mut h, &mut a], "the start", |p| p.iter().all(|p| p.started));
    drop(h);
    until(&mut [&mut a], "the news", |p| p[0].gone.is_some());
    assert!(a.gone().unwrap().starts_with("the host left"), "{:?}", a.gone());
}

#[test]
fn a_turn_for_another_player_ends_that_machines_link() {
    let (mut h, addr) = host(&[1]);
    let mut a = joiner(&addr, hello(1));
    until(&mut [&mut h, &mut a], "the start", |p| p.iter().all(|p| p.started));
    a.send(turn(0, 4, None));
    until(&mut [&mut h], "the drop", |p| p[0].gone.is_some());
    assert!(h.gone().unwrap().contains("out of turn"), "{:?}", h.gone());
    assert!(h.receive(0).is_empty(), "the forged turn is not taken in");
}

#[test]
fn a_machine_that_asks_gets_the_hosts_setup_and_seed_once_its_battle_has_loaded_then_plays_on_the_same_connection() {
    let (mut h, addr) = host(&[1]);
    let mine = h.mine.take();
    let setup = json!({"map": "border_dispute", "points": 1000});
    let asker = std::thread::spawn(move || {
        let stream = reach(&addr).unwrap();
        let answer = ask(&stream);
        (stream, answer)
    });
    let start = Instant::now();
    while start.elapsed() < Duration::from_millis(300) {
        h.pump();
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(!asker.is_finished(), "no answer before the host's battle has loaded");
    h.mine = mine;
    h.setup = Some(setup.clone());
    while !asker.is_finished() {
        assert!(start.elapsed() < Duration::from_secs(10), "timed out waiting for the setup");
        h.pump();
        std::thread::sleep(Duration::from_millis(5));
    }
    let (stream, answer) = asker.join().unwrap();
    assert_eq!(answer, Ok((setup, 1)), "the host's setup and seed");
    let mut a = NetPeer::joined(stream);
    a.mine = Some(hello(1));
    until(&mut [&mut h, &mut a], "the start", |p| p.iter().all(|p| p.started));
}

#[test]
fn a_machine_of_another_protocol_is_refused_when_it_asks() {
    let (mut h, addr) = host(&[1]);
    h.setup = Some(json!({}));
    let asker = std::thread::spawn(move || {
        let stream = reach(&addr).unwrap();
        (&stream).write_all(&encode(&Msg::Ask { protocol: PROTOCOL + 1 })).unwrap();
        read_message(&mut std::io::BufReader::new(&stream))
    });
    let start = Instant::now();
    while !asker.is_finished() {
        assert!(start.elapsed() < Duration::from_secs(10), "timed out waiting for the refusal");
        h.pump();
        std::thread::sleep(Duration::from_millis(5));
    }
    let Ok(Some(Msg::Refuse { reasons })) = asker.join().unwrap() else { panic!("a refusal") };
    assert!(reasons[0].contains("protocol"), "{reasons:?}");
    assert_eq!(h.gone, None, "a refused machine does not end the match");
}

#[test]
fn a_machine_that_sends_too_many_orders_in_one_turn_is_dropped_and_the_others_hear_why() {
    use crate::commands::lockstep::MAX_ORDERS;
    let (mut h, addr) = host(&[1, 2]);
    let (mut a, mut b) = (joiner(&addr, hello(1)), joiner(&addr, hello(2)));
    until(&mut [&mut h, &mut a, &mut b], "the start", |p| p.iter().all(|p| p.started));
    a.send(Turn { player: PlayerId(1), tick: 4, orders: vec![Saved::CeaseFire; MAX_ORDERS + 1], sync: None });
    until(&mut [&mut h, &mut b], "the news", |p| p[0].gone.is_some() && p[1].gone.is_some());
    assert_eq!(h.gone(), Some(format!("player 1 left (it sent {} orders in one turn; at most {MAX_ORDERS})", MAX_ORDERS + 1)));
    assert_eq!(b.gone(), h.gone(), "the host tells the others");
    assert!(h.receive(0).is_empty() && b.receive(0).is_empty(), "the turn is neither taken in nor relayed");
}

#[test]
fn a_turn_too_far_ahead_is_a_flood_and_ends_the_match() {
    use crate::commands::lockstep::MAX_AHEAD;
    let (mut h, addr) = host(&[1]);
    let mut a = joiner(&addr, hello(1));
    until(&mut [&mut h, &mut a], "the start", |p| p.iter().all(|p| p.started));
    a.send(turn(1, MAX_AHEAD, None));
    let start = Instant::now();
    let mut got = vec![];
    while got.is_empty() {
        assert!(start.elapsed() < Duration::from_secs(10), "an honest turn {MAX_AHEAD} ticks ahead arrives");
        got.extend(h.receive(0));
    }
    a.send(turn(1, MAX_AHEAD + 1, None));
    until(&mut [&mut h], "the drop", |p| p[0].gone.is_some());
    assert_eq!(h.gone(), Some(format!("player 1 left (it sent a turn for tick {}, more than {MAX_AHEAD} ticks past tick 0)", MAX_AHEAD + 1)));
}

#[test]
fn a_flood_of_messages_before_the_host_has_loaded_drops_that_link() {
    let (mut h, addr) = host(&[1]);
    h.mine = None;
    let stream = reach(&addr).unwrap();
    let wire: Vec<u8> = (0..MAX_PENDING + 10).flat_map(|_| encode(&Msg::Start)).collect();
    (&stream).write_all(&wire).unwrap();
    until(&mut [&mut h], "the drop", |p| p[0].links.is_empty() && p[0].next_id > 0);
    assert_eq!(h.gone, None, "a machine that never joined does not end the match");
}

#[test]
fn a_second_ask_from_one_machine_is_out_of_turn() {
    let (mut h, addr) = host(&[1]);
    h.mine = None;
    let stream = reach(&addr).unwrap();
    (&stream).write_all(&[encode(&Msg::Ask { protocol: PROTOCOL }), encode(&Msg::Ask { protocol: PROTOCOL })].concat()).unwrap();
    until(&mut [&mut h], "the drop", |p| p[0].next_id > 0 && p[0].links.is_empty());
    assert!(h.asks.is_empty(), "the first ask went with the link");
}
