use super::hello::{build_of, capped, differences, digest_value};
use super::*;
use crate::commands::{NetId, NetKind};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use transport::{MAX_LINKS, MAX_PENDING, MAX_QUEUED};

fn hello(player: u8) -> Hello {
    Hello {
        protocol: PROTOCOL,
        build: "0.2.0".into(),
        os: "windows x86_64".into(),
        player: PlayerId(player),
        name: String::new(),
        seed: 1,
        setup: "s".into(),
        data: [("ship Ship_A".to_string(), "1".to_string()), ("gun Cannon".into(), "2".into())].into(),
        sources: vec![],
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
        Msg::Setup { setup: crate::menu::SkirmishSetup { map: "border_dispute".into(), points: 1000, limit: 10, draw: 3, slots: vec![] }, seed: 7 },
        Msg::Hello(hello(1)),
        Msg::Start,
        Msg::Refuse { reasons: vec!["mods differ".into()], kind: None },
        Msg::Refuse { reasons: vec!["the lobby is full".into()], kind: Some(super::lobby::Refusal::Full) },
        Msg::LobbyOpen { map: "border_dispute".into() },
        Msg::Join(hello(1)),
        Msg::Welcome { row: 1, machine: 2 },
        // A fleet with gun swaps: banks are map keys, which JSON writes as strings.
        Msg::Change(crate::menu::SlotSetup {
            kind: crate::menu::SlotKind::Human,
            race: crate::scenario::Race::Pirate,
            team: 1,
            flag: 2,
            fleet: vec![crate::menu::ShipSetup { class: "Ship_A".into(), guns: [(29, "Gun_B".to_string())].into(), name: Some(1), crew: vec![] }],
        }),
        Msg::Ready,
        Msg::Turn { player: PlayerId(1), tick: 9, orders: vec![Saved::Stop { ship }, Saved::FleetAttack], sync: Some((30, u64::MAX, 7)) },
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
    let wire = b"{\"type\":\"hello\",\"protocol\":99,\"something_new\":[1,2]}\n";
    let Ok(Some(Msg::Hello(theirs))) = read_all(wire).remove(0) else { panic!("reads") };
    let reasons = differences(&hello(0), &theirs);
    assert_eq!(reasons.len(), 1);
    assert!(reasons[0].contains(&format!("network version is {PROTOCOL}")) && reasons[0].contains("99"), "{reasons:?}");
}

#[test]
fn the_refusal_lists_each_difference_readably() {
    let host = hello(0);
    assert!(differences(&host, &hello(1)).is_empty(), "the slot is not a difference");
    let linux = Hello { os: "linux x86_64".into(), ..hello(1) };
    assert!(differences(&host, &linux).is_empty(), "another operating system on the same CPU is not a difference (portable maths, #745)");
    let mut other = hello(1);
    other.os = "linux aarch64".into();
    other.seed = 2;
    other.setup = "t".into();
    other.data.insert("ship Ship_A".into(), "9".into());
    other.data.remove("gun Cannon");
    other.data.insert("ship Ship_B".into(), "3".into());
    let reasons = differences(&host, &other);
    let expect = [
        "The host's computer is windows x86_64, yours linux aarch64",
        "seed: the host has 1, you 2",
        "lobby setup",
        "only the host has gun Cannon (from the original game)",
        "ship Ship_A differs, though the host and you both have it from the original game",
        "only you have ship Ship_B (from the original game)",
        "3 of these come from the original game files themselves, so the two imports differ: re-import on both computers from the same game version",
    ];
    assert_eq!(reasons.len(), expect.len(), "{reasons:#?}");
    for (r, e) in reasons.iter().zip(expect) {
        assert!(r.contains(e), "{r:?} should say {e:?}");
    }
}

#[test]
fn a_refusal_names_the_mod_behind_each_sides_value() {
    let origins = |pairs: &[(&str, &str)]| pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect::<BTreeMap<_, _>>();
    let mut host = hello(0);
    host.set_origins(&origins(&[("gun Cannon", "mod \"Big Guns\" 1.2")]));
    let mut joiner = hello(1);
    joiner.data.insert("gun Cannon".into(), "9".into());
    joiner.data.insert("ship Ship_A".into(), "8".into());
    joiner.data.insert("ship Ship_Silver".into(), "7".into());
    joiner.set_origins(&origins(&[("ship Ship_A", "mod \"Hulls\" 1.0, then mod \"More Hulls\" 2.0"), ("ship Ship_Silver", "mod \"Silver\" 1.0")]));
    assert_eq!(
        differences(&host, &joiner),
        [
            "gun Cannon differs: the host has it from mod \"Big Guns\" 1.2, you from the original game",
            "ship Ship_A differs: the host has it from the original game, you from mod \"Hulls\" 1.0, then mod \"More Hulls\" 2.0",
            "only you have ship Ship_Silver (from mod \"Silver\" 1.0)",
        ],
        "a mod difference gives no re-import advice"
    );
    let mut same = hello(1);
    same.set_origins(&origins(&[("ship Ship_A", "mod \"Hulls\" 1.0")]));
    assert!(differences(&hello(0), &same).is_empty(), "a mod that supplies the same values is no difference");
    let mut older = joiner.clone();
    older.set_origins(&origins(&[("gun Cannon", "mod \"Big Guns\" 1.1")]));
    assert!(differences(&host, &older)[0].ends_with("you from mod \"Big Guns\" 1.1"), "another version of the same mod reads as such");
}

#[test]
fn the_sent_refusal_is_capped_with_a_count_and_keeps_the_re_import_advice() {
    let host = hello(0);
    let mut many = hello(1);
    many.data = (0..30).map(|i| (format!("ship S{i}"), "x".to_string())).collect();
    many.data.insert("ship Ship_A".into(), "9".into());
    let all = differences(&host, &many);
    assert_eq!(all.len(), 33, "the host logs every one: gun Cannon, ship Ship_A, 30 new ships and the advice");
    let sent = capped(all.clone());
    assert_eq!(sent.len(), 22, "{sent:#?}");
    assert_eq!(sent[..20], all[..20]);
    assert_eq!(sent[20], "and 12 more differences (the host's log lists them all)");
    assert!(sent[21].contains("re-import"), "{sent:?}");
    let short: Vec<String> = all[..21].to_vec();
    assert_eq!(capped(short.clone()), short, "21 lines fit");
}

#[test]
fn a_digest_is_of_the_meaning_not_the_spelling() {
    let a: Value = serde_json::from_str(r#"{"Speed": 1, "Guns": ["a", "b"], "Hull": {"x": 2.5}}"#).unwrap();
    let b: Value = serde_json::from_str(r#"{ "Hull":{"x":2.50}, "Guns":["a","b"], "Speed":1.0 }"#).unwrap();
    assert_eq!(digest_value(&a), digest_value(&b), "key order, spacing and number spelling do not count");
    assert_ne!(digest_value(&a), digest_value(&json!({"Speed": 1, "Guns": ["b", "a"], "Hull": {"x": 2.5}})), "array order does");
    assert_ne!(digest_value(&json!({"a": "1"})), digest_value(&json!({"a": 1})), "a string is not a number");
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
    joiner_by(&Route::Direct(addr.into()), hello)
}

/// A machine joining by `route` as `hello`'s player, its battle loaded.
fn joiner_by(route: &Route, hello: Hello) -> NetPeer {
    let mut peer = NetPeer::join(route.clone());
    peer.mine = Some(hello);
    peer
}

/// Where the match tests below run: on the local network, or through a relay on localhost (#833 phase A).
enum Net {
    Lan,
    Relay(LocalRelay),
}

impl Net {
    fn relay() -> Net {
        Net::Relay(LocalRelay::start())
    }

    /// A host for the players `expected`, and the way to join it.
    fn host(&self, expected: &[u8]) -> (NetPeer, Route) {
        match self {
            Net::Lan => {
                let (peer, addr) = host(expected);
                (peer, Route::Direct(addr))
            }
            Net::Relay(relay) => {
                let hosted = relay::host(&relay.addr, discovery::GameInfo::default(), false).expect("the relay lists the game");
                let code = hosted.code.clone();
                let mut peer = NetPeer::host_relay(hosted).expect("the control thread starts");
                peer.mine = Some(hello(0));
                peer.expected = expected.iter().map(|&p| PlayerId(p)).collect();
                (peer, Route::Relay { relay: relay.addr.clone(), code })
            }
        }
    }
}

/// The relay server (`relay/`, its own crate) on a free localhost port, for as long as this lives. Started from its binary, built once
/// per test run with the cargo that runs the tests (seconds: it has no dependencies), so the game crate does not depend on it.
struct LocalRelay {
    child: std::process::Child,
    addr: String,
}

impl LocalRelay {
    fn start() -> LocalRelay {
        LocalRelay::start_with("")
    }
    /// A relay whose config also has `more` (`key = value` lines).
    fn start_with(more: &str) -> LocalRelay {
        use std::io::BufRead as _;
        static BUILT: std::sync::OnceLock<Result<std::path::PathBuf, String>> = std::sync::OnceLock::new();
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../relay");
        let server = BUILT.get_or_init(|| {
            let target = root.join("target");
            // Flags of cargo and the relay are kept out of quoted `--words`: the help check (`cli::tests`) would take them for the game's.
            let out = std::process::Command::new(env!("CARGO"))
                .args("build --quiet --manifest-path".split(' '))
                .arg(root.join("Cargo.toml"))
                .env("CARGO_TARGET_DIR", &target)
                .output()
                .map_err(|e| e.to_string())?;
            if !out.status.success() {
                return Err(String::from_utf8_lossy(&out.stderr).into_owned());
            }
            Ok(target.join("debug").join(format!("openprocyon-relay{}", std::env::consts::EXE_SUFFIX)))
        });
        let server = server.as_ref().unwrap_or_else(|e| panic!("cannot build the relay: {e}"));
        static N: AtomicUsize = AtomicUsize::new(0);
        let conf = std::env::temp_dir().join(format!("openprocyon-relay-{}-{}.conf", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
        std::fs::write(&conf, format!("listen = 127.0.0.1:0\n{more}")).unwrap();
        let mut child = std::process::Command::new(server)
            .arg(concat!("--", "config"))
            .arg(&conf)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .expect("the relay starts");
        // Its log goes to stderr: read until it says where it listens, then keep draining it on a thread so it never blocks.
        let mut lines = std::io::BufReader::new(child.stderr.take().unwrap()).lines();
        let addr = lines.by_ref().map_while(Result::ok).find_map(|l| l.split("listening on ").nth(1).map(str::to_string)).expect("the relay says where it listens");
        std::thread::spawn(move || lines.for_each(drop));
        let _ = std::fs::remove_file(conf);
        LocalRelay { child, addr }
    }
}

impl Drop for LocalRelay {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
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

fn turn(player: u8, tick: u32, sync: Option<(u32, u64, u64)>) -> Turn {
    Turn { player: PlayerId(player), tick, orders: vec![Saved::CeaseFire], sync }
}

#[test]
fn two_joining_machines_start_together_and_the_host_relays_every_turn_with_its_hash() {
    two_joining_machines_start_together_and_the_host_relays_every_turn_with_its_hash_on(Net::Lan);
}

#[test]
fn two_joining_machines_start_together_and_the_host_relays_every_turn_with_its_hash_through_a_relay() {
    two_joining_machines_start_together_and_the_host_relays_every_turn_with_its_hash_on(Net::relay());
}

fn two_joining_machines_start_together_and_the_host_relays_every_turn_with_its_hash_on(net: Net) {
    let (mut h, to) = net.host(&[1, 2]);
    let (mut a, mut b) = (joiner_by(&to, hello(1)), joiner_by(&to, hello(2)));
    until(&mut [&mut h, &mut a], "player 1's hello", |p| p[0].net.links.iter().any(|l| l.player == Some(PlayerId(1))));
    assert!(!h.started() && !a.started(), "player 2 is not in yet: no start");
    until(&mut [&mut h, &mut a, &mut b], "the start", |p| p.iter().all(|p| p.started()));
    a.send(turn(1, 4, Some((0, 7, 3))));
    h.send(turn(0, 4, None));
    let (mut at_host, mut at_b, mut at_a) = (vec![], vec![], vec![]);
    let start = Instant::now();
    while at_host.is_empty() || at_b.len() < 2 || at_a.is_empty() {
        assert!(start.elapsed() < Duration::from_secs(10), "turns: host {at_host:?}, b {at_b:?}, a {at_a:?}");
        at_host.extend(h.receive(0));
        at_b.extend(b.receive(0));
        at_a.extend(a.receive(0));
    }
    assert_eq!(at_host, [turn(1, 4, Some((0, 7, 3)))]);
    assert!(at_b.contains(&turn(1, 4, Some((0, 7, 3)))) && at_b.contains(&turn(0, 4, None)), "the host relays player 1's turn: {at_b:?}");
    assert_eq!(at_a, [turn(0, 4, None)], "a machine does not get its own turns back");
}

#[test]
fn the_host_refuses_a_machine_on_other_data_or_a_taken_slot_and_keeps_waiting() {
    the_host_refuses_a_machine_on_other_data_or_a_taken_slot_and_keeps_waiting_on(Net::Lan);
}

#[test]
fn the_host_refuses_a_machine_on_other_data_or_a_taken_slot_and_keeps_waiting_through_a_relay() {
    the_host_refuses_a_machine_on_other_data_or_a_taken_slot_and_keeps_waiting_on(Net::relay());
}

fn the_host_refuses_a_machine_on_other_data_or_a_taken_slot_and_keeps_waiting_on(net: Net) {
    let (mut h, to) = net.host(&[1]);
    let mut wrong = hello(1);
    wrong.data.insert("ship Ship_A".into(), "9".into());
    let mut w = joiner_by(&to, wrong);
    until(&mut [&mut h, &mut w], "the refusal", |p| p[1].refused.is_some());
    let why = w.refused.clone().unwrap();
    assert!(why.contains("refused") && why.contains("ship Ship_A differs"), "{why}");
    assert_eq!(h.gone, None, "a refused machine does not end the match");
    let mut host_slot = joiner_by(&to, hello(0));
    until(&mut [&mut h, &mut host_slot], "the slot refusal", |p| p[1].refused.is_some());
    assert!(host_slot.refused.as_ref().unwrap().contains("slot 0"), "{:?}", host_slot.refused);
    let mut ok = joiner_by(&to, hello(1));
    until(&mut [&mut h, &mut ok], "the start", |p| p[0].started() && p[1].started());
}

#[test]
fn a_machine_that_leaves_ends_the_match_for_everyone_with_its_reason() {
    a_machine_that_leaves_ends_the_match_for_everyone_with_its_reason_on(Net::Lan);
}

#[test]
fn a_machine_that_leaves_ends_the_match_for_everyone_with_its_reason_through_a_relay() {
    a_machine_that_leaves_ends_the_match_for_everyone_with_its_reason_on(Net::relay());
}

fn a_machine_that_leaves_ends_the_match_for_everyone_with_its_reason_on(net: Net) {
    let (mut h, to) = net.host(&[1, 2]);
    let (mut a, mut b) = (joiner_by(&to, hello(1)), joiner_by(&to, hello(2)));
    until(&mut [&mut h, &mut a, &mut b], "the start", |p| p.iter().all(|p| p.started()));
    a.leave("desync at tick 30", Some(30));
    drop(a);
    until(&mut [&mut h, &mut b], "the news", |p| p[0].gone.is_some() && p[1].gone.is_some());
    assert_eq!(h.gone(), Some("player 1 left (desync at tick 30)".into()));
    assert_eq!(b.gone(), h.gone(), "the host tells the others");
    assert_eq!((h.desync(), b.desync()), (Some(30), Some(30)), "and the desync's tick, so each writes its own state then");
}

#[test]
fn a_joining_machine_whose_host_vanishes_hears_that_the_host_left() {
    a_joining_machine_whose_host_vanishes_hears_that_the_host_left_on(Net::Lan);
}

#[test]
fn a_joining_machine_whose_host_vanishes_hears_that_the_host_left_through_a_relay() {
    a_joining_machine_whose_host_vanishes_hears_that_the_host_left_on(Net::relay());
}

fn a_joining_machine_whose_host_vanishes_hears_that_the_host_left_on(net: Net) {
    let (mut h, to) = net.host(&[1]);
    let mut a = joiner_by(&to, hello(1));
    until(&mut [&mut h, &mut a], "the start", |p| p.iter().all(|p| p.started()));
    drop(h);
    until(&mut [&mut a], "the news", |p| p[0].gone.is_some());
    assert!(a.gone().unwrap().starts_with("the host left"), "{:?}", a.gone());
}

#[test]
fn a_turn_for_another_player_ends_that_machines_link_and_the_computer_takes_its_player() {
    a_turn_for_another_player_ends_that_machines_link_and_the_computer_takes_its_player_on(Net::Lan);
}

#[test]
fn a_turn_for_another_player_ends_that_machines_link_and_the_computer_takes_its_player_through_a_relay() {
    a_turn_for_another_player_ends_that_machines_link_and_the_computer_takes_its_player_on(Net::relay());
}

fn a_turn_for_another_player_ends_that_machines_link_and_the_computer_takes_its_player_on(net: Net) {
    let (mut h, to) = net.host(&[1]);
    let mut a = joiner_by(&to, hello(1));
    until(&mut [&mut h, &mut a], "the start", |p| p.iter().all(|p| p.started()));
    a.send(turn(0, 4, None));
    until(&mut [&mut h], "the drop", |p| !p[0].handovers.is_empty());
    assert!(h.net.links.is_empty(), "that machine's link ends");
    let from = crate::commands::lockstep::INPUT_DELAY;
    assert_eq!(h.handovers().iter().map(|(p, t, _)| (*p, *t)).collect::<Vec<_>>(), [(PlayerId(1), from)], "no turn of it came: from the first tick with turns");
    assert_eq!(h.gone(), None, "the match goes on (#750 phase 5 L)");
    assert!(h.receive(0).is_empty(), "the forged turn is not taken in");
}

#[test]
fn a_host_whose_relay_is_down_hosts_on_the_local_network_instead() {
    let dead = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().to_string();
    let start = Instant::now();
    let Err(why) = relay::host(&dead, discovery::GameInfo::default(), false) else { panic!("no relay there") };
    assert!(why.contains("cannot reach the relay"), "{why}");
    assert!(start.elapsed() < Duration::from_secs(10), "one try, no long wait");
    let lobby = host_lobby(0, "Host".into(), None, Listing::Relay { relay: dead, private: false }).expect("hosted on the local network");
    assert!(!lobby.peer().relayed(), "a LAN game");
}

#[test]
fn a_local_network_game_stays_off_the_relay_even_with_one_set() {
    let relay = LocalRelay::start();
    let lobby = host_lobby(0, "Host".into(), None, Listing::Local).expect("hosted on the local network");
    assert!(!lobby.peer().relayed(), "Create Network Game's Local network: no relay (#833 phase B)");
    assert!(relay::list(&relay.addr).unwrap().is_empty());
}

#[test]
fn the_relay_lists_a_public_game_and_not_a_private_one() {
    let relay = LocalRelay::start();
    let info = |id| discovery::GameInfo { id, name: format!("game {id}"), ..Default::default() };
    let public = relay::host(&relay.addr, info(1), false).unwrap();
    let private = relay::host(&relay.addr, info(2), true).unwrap();
    assert!(!public.private && private.private, "the relay honoured the ask");
    let listed = relay::list(&relay.addr).unwrap();
    assert_eq!(listed.iter().map(|(code, i)| (code.as_str(), i.id)).collect::<Vec<_>>(), [(public.code.as_str(), 1)]);
    // The game list's internet half: the same rows, asked on a thread.
    let mut finder = relay::Finder::new(relay.addr.clone());
    let start = Instant::now();
    while finder.games().is_empty() && start.elapsed() < Duration::from_secs(10) {
        finder.update(Instant::now());
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(finder.games().len(), 1);
    assert_eq!(finder.down(), None);
    // The private game is joined by its code all the same.
    let code = private.code.clone();
    let addr = relay.addr.clone();
    let joining = std::thread::spawn(move || relay::join(&addr, &code, Duration::ZERO));
    let mut peer = NetPeer::host_relay(private).unwrap();
    until(&mut [&mut peer], "the private game's joiner", |p| !p[0].net.links.is_empty());
    assert!(joining.join().unwrap().is_ok(), "joined by code");
}

#[test]
fn an_unreachable_relay_leaves_the_internet_list_empty_with_why() {
    let dead = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().to_string();
    let mut finder = relay::Finder::new(dead);
    let start = Instant::now();
    while finder.down().is_none() && start.elapsed() < Duration::from_secs(10) {
        finder.update(Instant::now());
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(finder.down().is_some_and(|w| w.contains("cannot reach the relay")), "{:?}", finder.down());
    assert!(finder.games().is_empty());
}

#[test]
fn a_join_through_the_relay_tells_why_it_is_refused() {
    let relay = LocalRelay::start();
    let why = relay::join(&relay.addr, "ZZZZZ", Duration::ZERO).expect_err("no such game");
    assert!(why.starts_with("No game has the code ZZZZZ."), "{why}");
    // The host leaves while the joiner waits for it to accept: the relay turns the joiner away.
    let hosted = relay::host(&relay.addr, discovery::GameInfo::default(), false).unwrap();
    let code = hosted.code.clone();
    let addr = relay.addr.clone();
    let waiting = std::thread::spawn(move || relay::join(&addr, &code, Duration::ZERO));
    std::thread::sleep(Duration::from_millis(300));
    drop(hosted);
    let why = waiting.join().unwrap().expect_err("the host left");
    assert!(why.contains("host left") || why.starts_with("No game has the code"), "{why}");
}

#[test]
fn a_map_id_from_the_network_is_never_a_path() {
    // Every folder name a mod's skirmish map can have (the game list offers them all, #861 review).
    for good in ["border_dispute", "diablo-straight2", "harbour.v2", "île_noire", "x y"] {
        assert!(discovery::is_map_id(good), "{good:?}");
    }
    for bad in ["", ".", "..", "../x", "a/b", "a\\b", "C:", "maps/x", " x", "x ", "a\nb", "a|b", &"a".repeat(200)] {
        assert!(!discovery::is_map_id(bad), "{bad:?}");
    }
    // A host (or a relay in the middle) that answers `ask` with a path is refused before anything reads it.
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap().to_string();
    let fake = std::thread::spawn(move || {
        let (mut s, _) = listener.accept().unwrap();
        let _ = read_message(&mut std::io::BufReader::new(s.try_clone().unwrap()));
        s.write_all(&encode(&Msg::LobbyOpen { map: "../../secrets".into() })).unwrap();
        std::thread::sleep(Duration::from_millis(200));
    });
    let stream = reach(&addr, JOIN_FOR).unwrap();
    assert_eq!(ask(&stream, SETUP_FOR), Err(("the host sent a map id this game cannot use".into(), None)));
    fake.join().unwrap();
}

#[test]
fn a_machine_that_asks_before_the_hosts_lobby_is_open_is_told_its_map_once_it_opens() {
    let (mut h, addr) = host(&[1]);
    let mine = h.mine.take();
    let asker = std::thread::spawn(move || {
        let stream = reach(&addr, JOIN_FOR).unwrap();
        let answer = ask(&stream, SETUP_FOR);
        (stream, answer)
    });
    let start = Instant::now();
    while start.elapsed() < Duration::from_millis(300) {
        h.pump();
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(!asker.is_finished(), "no answer before the host's lobby is open");
    let setup = crate::menu::SkirmishSetup { map: "border_dispute".into(), points: 1000, limit: 10, draw: 0, slots: vec![] };
    h.open_lobby(mine.unwrap(), lobby::Lobby::new(setup, "Host"));
    while !asker.is_finished() {
        assert!(start.elapsed() < Duration::from_secs(10), "timed out waiting for the answer");
        h.pump();
        std::thread::sleep(Duration::from_millis(5));
    }
    let (_, answer) = asker.join().unwrap();
    assert_eq!(answer, Ok("border_dispute".to_string()), "the lobby's map");
}

#[test]
fn a_machine_of_another_protocol_is_refused_when_it_asks() {
    let (mut h, addr) = host(&[1]);
    let asker = std::thread::spawn(move || {
        let stream = reach(&addr, JOIN_FOR).unwrap();
        (&stream).write_all(&encode(&Msg::Ask { protocol: PROTOCOL + 1 })).unwrap();
        read_message(&mut std::io::BufReader::new(&stream))
    });
    let start = Instant::now();
    while !asker.is_finished() {
        assert!(start.elapsed() < Duration::from_secs(10), "timed out waiting for the refusal");
        h.pump();
        std::thread::sleep(Duration::from_millis(5));
    }
    let Ok(Some(Msg::Refuse { reasons, .. })) = asker.join().unwrap() else { panic!("a refusal") };
    assert!(reasons[0].contains("protocol"), "{reasons:?}");
    assert_eq!(h.gone, None, "a refused machine does not end the match");
}

#[test]
fn a_machine_that_sends_too_many_orders_in_one_turn_is_dropped_and_the_others_hand_its_player_to_the_computer() {
    use crate::commands::lockstep::{INPUT_DELAY, MAX_ORDERS};
    let (mut h, addr) = host(&[1, 2]);
    let (mut a, mut b) = (joiner(&addr, hello(1)), joiner(&addr, hello(2)));
    until(&mut [&mut h, &mut a, &mut b], "the start", |p| p.iter().all(|p| p.started()));
    a.send(Turn { player: PlayerId(1), tick: 4, orders: vec![Saved::CeaseFire; MAX_ORDERS + 1], sync: None });
    until(&mut [&mut h, &mut b], "the news", |p| !p[0].handovers.is_empty() && !p[1].handovers.is_empty());
    let (hh, bh) = (h.handovers(), b.handovers());
    assert_eq!(hh, bh, "the host tells the others the same player, tick and name");
    assert_eq!((hh[0].0, hh[0].1), (PlayerId(1), INPUT_DELAY));
    assert_eq!((h.gone(), b.gone()), (None, None), "the match goes on");
    assert!(h.receive(0).is_empty() && b.receive(0).is_empty(), "the turn is neither taken in nor relayed");
}

#[test]
fn a_turn_too_far_ahead_is_a_flood_and_hands_that_player_over_after_its_last_honest_turn() {
    use crate::commands::lockstep::{INPUT_DELAY, MAX_AHEAD};
    let (mut h, addr) = host(&[1]);
    let mut a = joiner(&addr, hello(1));
    until(&mut [&mut h, &mut a], "the start", |p| p.iter().all(|p| p.started()));
    // Turns come one per tick, in order (#750 O): every one up to `MAX_AHEAD` ticks ahead is honest.
    for t in INPUT_DELAY..=MAX_AHEAD {
        a.send(turn(1, t, None));
    }
    let start = Instant::now();
    let mut got = vec![];
    while got.len() < (MAX_AHEAD - INPUT_DELAY + 1) as usize {
        assert!(start.elapsed() < Duration::from_secs(10), "the honest turns up to {MAX_AHEAD} ticks ahead arrive");
        got.extend(h.receive(0));
    }
    a.send(turn(1, MAX_AHEAD + 1, None));
    until(&mut [&mut h], "the drop", |p| !p[0].handovers.is_empty());
    assert_eq!(h.handovers().iter().map(|(p, t, _)| (*p, *t)).collect::<Vec<_>>(), [(PlayerId(1), MAX_AHEAD + 1)], "from the tick after the last turn relayed");
    assert_eq!(h.gone(), None);
}

#[test]
fn a_flood_of_messages_before_the_host_has_loaded_drops_that_link() {
    let (mut h, addr) = host(&[1]);
    h.mine = None;
    let stream = reach(&addr, JOIN_FOR).unwrap();
    let wire: Vec<u8> = (0..MAX_PENDING + 10).flat_map(|_| encode(&Msg::Start)).collect();
    (&stream).write_all(&wire).unwrap();
    until(&mut [&mut h], "the drop", |p| p[0].net.links.is_empty() && p[0].net.next_id > 0);
    assert_eq!(h.gone, None, "a machine that never joined does not end the match");
}

#[test]
fn a_second_ask_from_one_machine_is_out_of_turn() {
    let (mut h, addr) = host(&[1]);
    h.mine = None;
    let stream = reach(&addr, JOIN_FOR).unwrap();
    (&stream).write_all(&[encode(&Msg::Ask { protocol: PROTOCOL }), encode(&Msg::Ask { protocol: PROTOCOL })].concat()).unwrap();
    until(&mut [&mut h], "the drop", |p| p[0].net.next_id > 0 && p[0].net.links.is_empty());
    assert!(h.asks.is_empty(), "the first ask went with the link");
}

/// A hello with every item of the real import, each one from a mod, fits in one message line with room to spare.
#[test]
#[ignore = "needs imported assets"]
fn a_hello_of_the_whole_import_fits_in_a_message_line() {
    let root = crate::assets_dir();
    if crate::data::ship_ids(root).is_empty() {
        eprintln!("skipped: no imported ships");
        return;
    }
    let lib = crate::combat::Library::load(root);
    let data = super::digest::sim_digests(root, &lib, None, "border_dispute");
    let vanilla = encode(&Msg::Hello(Hello { data: data.clone(), ..hello(1) })).len();
    let n = data.len();
    let mut modded = Hello { data, ..hello(1) };
    // The worst case: every item from a mod, two stacked mods for half of them.
    let origins = modded.data.keys().enumerate().map(|(i, k)| (k.clone(), format!("mod \"A Long Gameplay Mod Name {}\" 10.20.30", i % 2))).collect();
    modded.set_origins(&origins);
    let line = encode(&Msg::Hello(modded));
    eprintln!("hello: {n} items, {vanilla} bytes vanilla, {} bytes all modded", line.len());
    assert!(line.len() < MAX_LINE / 2, "{} bytes of {MAX_LINE}", line.len());
}

#[test]
fn a_host_that_is_dropped_frees_its_port_so_the_game_can_be_hosted_again() {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    let peer = NetPeer::host(listener);
    drop(peer);
    // The listening thread notices within one poll and closes the port.
    let start = Instant::now();
    while TcpListener::bind(("127.0.0.1", port)).is_err() {
        assert!(start.elapsed() < Duration::from_secs(2), "port {port} still taken after the host was dropped");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn each_refusal_has_its_dialog_and_the_reason_comes_line_by_line() {
    use lobby::Refusal as R;
    let kinds = [R::Version, R::Started, R::Full, R::Data, R::Kicked].map(|r| DialogKind::of(Some(r)));
    assert_eq!(kinds, [DialogKind::DifferentVersions, DialogKind::GameStarted, DialogKind::GameFull, DialogKind::BadGameData, DialogKind::Kicked]);
    assert_eq!(DialogKind::of(None), DialogKind::ConnectionLost);
    let mut dialog = NetDialog::default();
    dialog.show(DialogKind::BadGameData, "The host refused to let you in:\n  ship A differs\n\n  ship B differs\n");
    assert_eq!(dialog.0, Some((DialogKind::BadGameData, vec!["The host refused to let you in:".into(), "ship A differs".into(), "ship B differs".into()])));
}

/// #750 N: a machine that connected and then fell silent (no message, not even a ping: its network or power gone without closing the
/// connection) is dropped after `SILENT_FOR`; a machine with nothing to say stays, its writer thread pinging.
#[test]
fn a_silent_machine_is_dropped_and_a_quiet_one_stays() {
    let (mut h, addr) = host(&[1]);
    let silent = reach(&addr, JOIN_FOR).unwrap();
    let mut quiet = joiner(&addr, hello(1));
    until(&mut [&mut h, &mut quiet], "both connected, the quiet one playing", |p| p[0].net.next_id == 2 && p[1].started());
    let start = Instant::now();
    until(&mut [&mut h, &mut quiet], "the silent one dropped", |p| p[0].net.links.len() == 1);
    assert!(start.elapsed() >= SILENT_FOR / 2, "dropped for its silence, not at once");
    let deadline = Instant::now() + SILENT_FOR + Duration::from_secs(1);
    while Instant::now() < deadline {
        h.pump();
        quiet.pump();
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(h.net.links.len(), 1, "the quiet machine is still connected");
    assert!(quiet.left_why().is_none(), "and still hears the host");
    drop(silent);
}

/// #750 N: the game never waits on a machine that stopped reading: a write only queues, and a link whose queue fills ends.
#[test]
fn writing_to_a_machine_that_stopped_reading_never_blocks_and_ends_its_link() {
    let (mut h, addr) = host(&[1]);
    let deaf = reach(&addr, JOIN_FOR).unwrap();
    until(&mut [&mut h], "connected", |p| p[0].net.next_id == 1);
    let id = h.net.links[0].id;
    let big = Msg::Refuse { reasons: vec!["x".repeat(16 * 1024)], kind: None };
    // The slowest single write, not the total: each write encodes 16 KB first, which an unoptimised build on a slow runner takes
    // seconds over in all (CI failed on that); a write that waited for the deaf machine would take `SILENT_FOR`.
    let mut slowest = Duration::ZERO;
    for i in 0..MAX_QUEUED * 4 {
        if i % 64 == 0 {
            h.pump();
            if h.net.links.is_empty() {
                break;
            }
        }
        let start = Instant::now();
        h.write(id, &big);
        slowest = slowest.max(start.elapsed());
    }
    assert!(slowest < SILENT_FOR / 4, "a write took {slowest:?}");
    until(&mut [&mut h], "the link dropped", |p| p[0].net.links.is_empty());
    drop(deaf);
}

/// #750 O: a turn that skips or repeats a tick would stop every machine's lock-step at the gap; the host drops that machine instead
/// and hands its player over from the tick after its last good turn.
#[test]
fn a_turn_that_skips_a_tick_drops_that_machine_and_hands_its_player_over() {
    use crate::commands::lockstep::INPUT_DELAY;
    let (mut h, addr) = host(&[1]);
    let mut a = joiner(&addr, hello(1));
    until(&mut [&mut h, &mut a], "the start", |p| p.iter().all(|p| p.started()));
    a.send(turn(1, INPUT_DELAY, None));
    a.send(turn(1, INPUT_DELAY + 2, None));
    until(&mut [&mut h], "the drop", |p| !p[0].handovers.is_empty());
    assert_eq!(h.handovers().iter().map(|(p, t, _)| (*p, *t)).collect::<Vec<_>>(), [(PlayerId(1), INPUT_DELAY + 1)]);
    assert_eq!(h.receive(0).iter().map(|t| t.tick).collect::<Vec<_>>(), [INPUT_DELAY], "only the good turn is taken in");
    assert_eq!(h.gone(), None);
}

/// #750 O: a connection that holds no row, pinging but joining nothing, is closed after `UNSEATED_FOR`.
#[test]
fn a_connection_that_joins_nothing_is_closed_in_time() {
    let (mut h, addr) = host(&[1]);
    let mut idle = joiner(&addr, hello(1));
    idle.mine = None;
    until(&mut [&mut h, &mut idle], "connected", |p| p[0].net.next_id == 1 && !p[1].net.links.is_empty());
    let start = Instant::now();
    while !h.net.links.is_empty() {
        assert!(start.elapsed() < UNSEATED_FOR + Duration::from_secs(5), "still connected");
        h.pump();
        idle.pump();
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(start.elapsed() >= UNSEATED_FOR / 2, "closed for joining nothing, not at once");
    assert_eq!(h.gone(), None);
}

/// #750 O: the host keeps at most `MAX_LINKS` connections.
#[test]
fn the_host_keeps_at_most_max_links_connections() {
    let (mut h, addr) = host(&[1]);
    let streams: Vec<_> = (0..MAX_LINKS + 3).map(|_| reach(&addr, JOIN_FOR).unwrap()).collect();
    until(&mut [&mut h], "every connection seen", |p| p[0].net.next_id >= MAX_LINKS);
    let start = Instant::now();
    while start.elapsed() < Duration::from_millis(300) {
        h.pump();
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(h.net.links.len(), MAX_LINKS);
    drop(streams);
}

/// #750 O: the join's wait for the host's answer is one deadline for the whole answer: a host that pings but never answers does not
/// keep the joining machine waiting.
#[test]
fn a_host_that_pings_but_never_answers_does_not_hold_the_join() {
    let (mut h, addr) = host(&[1]);
    h.mine = None; // no lobby and no battle: an ask waits for the lobby, unanswered
    let stream = reach(&addr, JOIN_FOR).unwrap();
    let asking = std::thread::spawn(move || ask(&stream, Duration::from_secs(1)));
    let start = Instant::now();
    while !asking.is_finished() {
        assert!(start.elapsed() < Duration::from_secs(5), "the join still waits");
        h.pump();
        std::thread::sleep(Duration::from_millis(20));
    }
    let answer = asking.join().unwrap();
    assert!(answer.as_ref().is_err_and(|e| e.0.contains("no answer")), "{answer:?}");
}

/// #750 O (owner 2026-12-01): a player whose turn the host's next tick waits for, for `TURN_FOR`, is handed to the computer (its
/// game hangs while its connection pings); a player whose turns are ahead, itself waiting, is left alone.
#[test]
fn a_player_whose_turn_never_comes_is_handed_over_and_one_ahead_is_not() {
    use crate::commands::lockstep::INPUT_DELAY;
    let (mut h, addr) = host(&[1, 2]);
    let (mut a, mut hung) = (joiner(&addr, hello(1)), joiner(&addr, hello(2)));
    until(&mut [&mut h, &mut a, &mut hung], "the start", |p| p.iter().all(|p| p.started()));
    for t in INPUT_DELAY..INPUT_DELAY + 4 {
        a.send(turn(1, t, None));
    }
    let start = Instant::now();
    while h.handovers.is_empty() {
        assert!(start.elapsed() < TURN_FOR + Duration::from_secs(5), "no handover");
        h.receive(INPUT_DELAY);
        a.pump();
        hung.pump();
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(start.elapsed() >= TURN_FOR, "not before {} s", TURN_FOR.as_secs());
    assert_eq!(h.handovers().iter().map(|(p, t, _)| (*p, *t)).collect::<Vec<_>>(), [(PlayerId(2), INPUT_DELAY)], "the hung player alone");
    assert!(h.net.links.iter().any(|l| l.player == Some(PlayerId(1))), "the machine ahead stays");
    assert_eq!(h.gone(), None);
}

/// The battle notice shows from the first frame after it is set, for `NOTICE_SECS` of real time; a newer line starts the time again,
/// and a line set outside the battle screen is dropped.
#[test]
fn a_battle_notice_shows_for_its_seconds_and_a_newer_line_starts_them_again() {
    let mut n = BattleNotice::default();
    n.show("Connection lost with Bob.");
    assert_eq!(n.shown(), None, "not before its clock starts");
    n.tick(10.0);
    assert_eq!(n.shown(), Some("Connection lost with Bob."));
    n.tick(10.0 + NOTICE_SECS - 0.1);
    assert!(n.shown().is_some(), "still within its seconds");
    n.show("Connection lost with Ann.");
    n.tick(15.0);
    n.tick(15.0 + NOTICE_SECS - 0.1);
    assert_eq!(n.shown(), Some("Connection lost with Ann."), "the newer line has its own seconds");
    n.tick(15.0 + NOTICE_SECS);
    assert_eq!((n.shown(), n.text.as_deref(), n.count), (None, None, 2), "gone, still counted");

    let mut app = App::new();
    app.add_plugins((bevy::state::app::StatesPlugin, bevy::time::TimePlugin)).init_state::<crate::menu::Screen>().init_resource::<BattleNotice>().add_systems(Update, notice_clock);
    app.world_mut().resource_mut::<BattleNotice>().show("Connection lost with Bob.");
    app.update();
    assert_eq!(app.world().resource::<BattleNotice>().text, None, "outside the battle screen the line is dropped");
}

/// #833 phase C: a report reaches the relay as built, labelled with the match; a relay without reports says so in words.
#[test]
fn a_report_is_stored_by_the_relay_and_refusals_are_worded() {
    let off = LocalRelay::start();
    let why = relay::report(&off.addr, Some("K7QXM"), Some(1), b"text").expect_err("reports are off");
    assert_eq!(why, "this relay does not take reports");
    let dir = std::env::temp_dir().join(format!("openprocyon-game-reports-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let on = LocalRelay::start_with(&format!("report_dir = {}\nreport_max = 1000\n", dir.display()));
    let body = crate::report::build(Some("K7QXM"), Some(1), "openprocyon.log", "INFO hello\n", &[], &crate::report::Hide::default()).text;
    let rx = relay::send_report(on.addr.clone(), Some("K7QXM".into()), Some(1), body.clone().into_bytes());
    let id = rx.recv_timeout(Duration::from_secs(20)).expect("an answer").expect("stored");
    assert!(id.contains("-K7QXM-p1-"), "{id}");
    assert_eq!(std::fs::read_to_string(dir.join(format!("{id}.report"))).unwrap(), body);
    let why = relay::report(&on.addr, None, None, &[b'x'; 1001]).expect_err("over report_max");
    assert_eq!(why, "the report is larger than the relay takes");
    let _ = std::fs::remove_dir_all(&dir);
}

/// #833 phase D: `--relay` wins, then the Relay option (empty: off), then the release's default; a release file's relay is one
/// address without spaces.
#[test]
fn the_relay_comes_from_the_command_line_the_option_or_the_release() {
    let default = || Some("relay.example.org:47625".to_string());
    assert_eq!(pick_relay(None, None, default()), default(), "unset option: the release's default");
    assert_eq!(pick_relay(None, None, None), None, "a development build without a release file: no relay");
    assert_eq!(pick_relay(None, Some(""), default()), None, "the option emptied: local network only");
    assert_eq!(pick_relay(None, Some("10.0.0.2:47625"), default()).as_deref(), Some("10.0.0.2:47625"));
    assert_eq!(pick_relay(Some(" 127.0.0.1:9 ".into()), Some(""), default()).as_deref(), Some("127.0.0.1:9"), "--relay wins");
    assert_eq!(release_relay(&serde_json::json!({"relay": "relay.example.org:47625"})), default());
    for bad in [serde_json::json!({}), serde_json::json!({"relay": ""}), serde_json::json!({"relay": "a b"}), serde_json::json!({"relay": 5})] {
        assert_eq!(release_relay(&bad), None, "{bad}");
    }
}

/// Only a release build carries its version alone: a build without git (a source archive) is marked, so it never joins a release
/// player of the same version with code that may simulate differently (#860 review).
#[test]
fn only_a_release_build_carries_its_version_alone() {
    assert_eq!(build_of("0.3.0", ""), "0.3.0");
    assert_eq!(build_of("0.3.0", "source"), "0.3.0-source");
    assert_eq!(build_of("0.3.0", "0a35ae3d1234"), "0.3.0 (0a35ae3d1234)");
    assert_ne!(build_of("0.3.0", "source"), build_of("0.3.0", ""));
}

/// #861 review, bug 3: `--host <port>` hosts on the local network unless the command line gives `--relay`; the Relay option and a
/// release's default relay are for the menus.
#[test]
fn host_on_the_command_line_stays_local_unless_relay_is_given() {
    assert_eq!(Listing::for_host(None), Listing::Local);
    assert_eq!(Listing::for_host(Some(" ".into())), Listing::Local);
    assert_eq!(Listing::for_host(Some("relay.example:7780".into())), Listing::Relay { relay: "relay.example:7780".into(), private: false });
}

/// Menu coherence pass: a dialog says what happened in the player's words; the log keeps the internal sentence.
#[test]
fn dialogs_say_what_happened_in_the_players_words() {
    assert_eq!(player_words("player 1 left (it closed the connection)"), "Player 2 left the game.", "rows count from 1 on screen");
    assert_eq!(player_words("the host left (it stopped answering)"), "The host left the game.");
    assert_eq!(player_words("the match stopped: desync at tick 40 (p0 1, p1 2)"), DESYNC_WORDS);
    assert_eq!(player_words("desync at tick 40"), "desync at tick 40", "a bare detail line stays as it is");
    assert_eq!(player_words("ship A differs"), "ship A differs");
    let mut dialog = NetDialog::default();
    dialog.show(DialogKind::ConnectionLost, "player 0 left (it closed the connection)");
    assert_eq!(dialog.0, Some((DialogKind::ConnectionLost, vec!["Player 1 left the game.".into()])));
}

/// #853: Create Network Game asks the relay on a thread. A relay that takes the call and never answers leaves every frame free (the
/// menu keeps drawing); once it is gone the game is hosted on the local network; a relay that answers hosts through it.
#[test]
fn hosting_from_the_menu_never_waits_on_the_relay() {
    let wait_for = |hosting: &Hosting| {
        let start = Instant::now();
        loop {
            if let Some(lobby) = hosting.poll() {
                return lobby;
            }
            assert!(start.elapsed() < Duration::from_secs(20), "the relay's answer never came");
            std::thread::sleep(Duration::from_millis(20));
        }
    };
    let silent = TcpListener::bind("127.0.0.1:0").unwrap();
    let start = Instant::now();
    let hosting = start_hosting(silent.local_addr().unwrap().to_string(), false, 0, "Host".into(), Some("game".into()));
    for _ in 0..20 {
        assert!(hosting.poll().is_none(), "no answer yet");
    }
    assert!(start.elapsed() < Duration::from_millis(500), "a frame never waits on the relay: {:?}", start.elapsed());
    drop(silent);
    let lobby = wait_for(&hosting).expect("hosted on the local network");
    assert!(!lobby.peer().relayed(), "the relay went away: a LAN game");

    let relay = LocalRelay::start();
    let lobby = wait_for(&start_hosting(relay.addr.clone(), false, 0, "Host".into(), Some("game".into()))).expect("hosted");
    assert!(lobby.peer().relayed(), "through the relay");
}
