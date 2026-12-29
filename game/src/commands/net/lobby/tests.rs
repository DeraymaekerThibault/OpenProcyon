use super::super::{Msg, NetPeer, PROTOCOL};
use super::*;
use crate::commands::PlayerId;
use crate::menu::ShipSetup;
use crate::scenario::Race;
use std::net::TcpListener;
use std::time::{Duration, Instant};

fn hello(name: &str) -> Hello {
    Hello {
        protocol: PROTOCOL,
        build: "0.2.0".into(),
        os: "windows x86_64".into(),
        player: PlayerId(0),
        name: name.into(),
        data: [("ship Ship_A".to_string(), "1".to_string()), ("map m".into(), "2".into())].into(),
        ..Hello::default()
    }
}

fn row(kind: SlotKind) -> SlotSetup {
    SlotSetup { kind, race: Race::Unchosen, team: -1, flag: 0, fleet: vec![] }
}

/// An open map's lobby: the host's row and `open` Open rows, then a Computer.
fn setup(open: usize) -> SkirmishSetup {
    let mut slots = vec![row(SlotKind::Human)];
    slots.extend((0..open).map(|_| row(SlotKind::Open)));
    slots.push(row(SlotKind::Computer));
    SkirmishSetup { map: "m".into(), points: 1000, limit: 10, draw: 0, slots }
}

fn mine(race: Race, flag: u8, ships: &[&str]) -> SlotSetup {
    let fleet = ships.iter().map(|c| ShipSetup { class: (*c).into(), guns: Default::default(), name: None, crew: vec![] }).collect();
    SlotSetup { kind: SlotKind::Human, race, team: 5, flag, fleet }
}

#[test]
fn a_finished_match_leaves_its_connection_and_opens_the_tick_gate_for_the_next_battle() {
    use crate::commands::lockstep::{FilePeer, Gate, Turns};
    let mut world = bevy::prelude::World::new();
    world.insert_resource(Turns::network(FilePeer::new([], vec![PlayerId(1)], 0)));
    let mut gate = Gate::default();
    gate.open = false;
    world.insert_resource(gate);
    forget_match(&mut world);
    assert!(!world.contains_resource::<Turns>(), "a later skirmish must not wait on the old match's turns");
    assert!(world.resource::<Gate>().open);
}

#[test]
fn the_lobby_notes_who_joined_or_left_but_not_this_machine() {
    let seat = |name: &str, machine| Seat { name: name.into(), machine, ..Seat::default() };
    let was = [seat("Host", Some(HOST)), seat("Ann", Some(1)), seat("", None), seat("Me", Some(3))];
    let now = [seat("Host", Some(HOST)), seat("Bob", Some(2)), seat("Cy", Some(4)), seat("Me", Some(3))];
    assert_eq!(seat_notices(&was, &now, Some(3)), ["Ann has left the game.", "Bob has joined the game.", "Cy has joined the game."], "a row that changed machine gives both");
    assert!(seat_notices(&now, &now, Some(3)).is_empty());
    let gone = [seat("Host", Some(HOST)), seat("", None), seat("Cy", Some(4)), seat("", None)];
    assert_eq!(seat_notices(&now, &gone, Some(3)), ["Bob has left the game."], "this machine's own row is not noted");
}

#[test]
fn names_are_trimmed_cut_to_ten_and_default_to_player_n() {
    assert_eq!(name_for("  Ann", 1), "Ann");
    assert_eq!(name_for("Bartholomew Roberts", 0), "Bartholome");
    assert_eq!(name_for("   ", 2), "Player 3");
    assert_eq!(name_for("", 0), "Player 1");
}

#[test]
fn the_join_checks_go_in_the_originals_order_and_the_first_failure_decides() {
    let host = hello("Host");
    let lobby = Lobby::new(setup(1), "Host");
    assert_eq!(check_join(&host, &hello("Bob"), false, &lobby), Ok(1), "the first Open row");
    let mut everything_wrong = hello("Bob");
    everything_wrong.build = "0.1.0".into();
    everything_wrong.data.insert("ship Ship_A".into(), "9".into());
    let full = Lobby::new(setup(0), "Host");
    let cases = [
        (everything_wrong.clone(), true, &full, Refusal::Version, "runs version"),
        (Hello { build: host.build.clone(), ..everything_wrong.clone() }, true, &full, Refusal::Started, "already started"),
        (Hello { build: host.build.clone(), ..everything_wrong.clone() }, false, &full, Refusal::Full, "full"),
        (Hello { build: host.build.clone(), ..everything_wrong.clone() }, false, &lobby, Refusal::Data, "ship Ship_A differs"),
    ];
    for (joiner, started, lobby, kind, says) in cases {
        let Err((got, reasons)) = check_join(&host, &joiner, started, lobby) else { panic!("{kind:?}: let in") };
        assert_eq!(got, kind);
        assert!(reasons.iter().any(|r| r.contains(says)), "{kind:?}: {reasons:?}");
    }
    let mut other_map = hello("Bob");
    other_map.data.remove("map m");
    let Err((kind, reasons)) = check_join(&host, &other_map, false, &lobby) else { panic!("let in without the map") };
    assert_eq!((kind, reasons[0].as_str()), (Refusal::Data, "only the host has map m (from the original game)"));
}

#[test]
fn a_joining_machine_takes_the_row_it_asks_for_when_free_and_a_filled_in_lobby_keeps_its_human_rows_for_joiners() {
    let host = hello("Host");
    let lobby = Lobby::new(setup(2), "Host");
    let asks = |row: u8| check_join(&host, &Hello { player: PlayerId(row), ..hello("Bob") }, false, &lobby);
    assert_eq!((asks(2), asks(0), asks(9)), (Ok(2), Ok(1), Ok(1)), "row 2 is Open; the host's row and no row: the first free one");
    // `--lobby <setup>` with two human rows: the host holds the first, the second waits for a machine, its fleet kept.
    let mut filled = setup(0);
    filled.slots.insert(1, mine(Race::Pirate, 2, &["Ship_A"]));
    let mut lobby = Lobby::new(filled, "Host");
    assert_eq!(lobby.free_row(1), Some(1));
    lobby.seat(1, 7, "Bob");
    assert_eq!((lobby.setup.slots[1].fleet.len(), lobby.free_row(1)), (1, None), "taken, with the setup's fleet");
}

/// Border Dispute's rows: Navy, Procyon, Navy, Procyon. Open map, every flag 0, the host on row 0.
fn border_dispute() -> SkirmishSetup {
    let row = |kind, race, team| SlotSetup { kind, race, team, flag: 0, fleet: vec![] };
    SkirmishSetup {
        map: "border_dispute".into(),
        points: 300,
        limit: 5,
        draw: 0,
        slots: vec![row(SlotKind::Human, Race::Navy, 0), row(SlotKind::Open, Race::Procyon, 1), row(SlotKind::Open, Race::Navy, 0), row(SlotKind::Open, Race::Procyon, 1)],
    }
}

#[test]
fn a_computer_on_the_other_team_leaves_the_next_open_row() {
    // The host filled team 2 (row 1, Procyon). The joiner takes row 2, the second Navy, not the computer, and keeps its flag.
    let mut lobby = Lobby::new(border_dispute(), "Host");
    lobby.setup.slots[1].kind = SlotKind::Computer;
    assert_eq!(lobby.free_row(0), Some(2));
    lobby.seat(2, 1, "SYPIAC");
    assert_eq!((lobby.setup.slots[2].kind, lobby.setup.slots[2].flag, lobby.seats[2].machine), (SlotKind::Human, 0, Some(1)));
}

#[test]
fn ready_is_one_way_until_the_host_changes_that_rows_fleet_type_and_a_leaver_frees_its_row() {
    let mut lobby = Lobby::new(setup(2), "Host");
    assert_eq!(lobby.seats[0], Seat { name: "Host".into(), ready: false, machine: Some(HOST), loaded: false });
    lobby.seat(1, 7, "Bob");
    assert_eq!((lobby.setup.slots[1].kind, lobby.seats[1].machine), (SlotKind::Human, Some(7)));
    assert!(lobby.ready(7));
    assert!(!lobby.ready(7), "ready is one-way");
    assert!(!lobby.ready(9), "a machine without a row");
    let mut same_type = lobby.setup.clone();
    same_type.points = 500;
    lobby.set_setup(same_type);
    assert!(lobby.seats[1].ready, "other changes leave it ready");
    let mut new_type = lobby.setup.clone();
    new_type.slots[1] = mine(Race::Procyon, 0, &[]);
    lobby.set_setup(new_type);
    assert!(!lobby.seats[1].ready, "the host changed its fleet type: the original resets the fleet and the ready");
    let seats = lobby.seats_for(7);
    assert_eq!((seats.host, seats.me, seats.rows[1].remote, seats.rows[0].remote), (false, 1, true, false));
    assert!(lobby.seats_for(HOST).host);
    assert!(lobby.leave(7));
    assert_eq!((lobby.setup.slots[1].kind, &lobby.seats[1], lobby.setup.slots[1].fleet.len()), (SlotKind::Open, &Seat::default(), 0), "the row is free again");
    assert!(!lobby.leave(7));
}

#[test]
fn the_hosts_own_change_of_a_joined_row_sends_that_machine_away() {
    let mut lobby = Lobby::new(setup(2), "Host");
    lobby.seat(1, 7, "Bob");
    lobby.seat(2, 8, "Cy");
    let mut next = lobby.setup.clone();
    next.slots[2].kind = SlotKind::Computer;
    assert_eq!(lobby.set_setup(next), [8]);
    assert_eq!((lobby.seats[1].machine, lobby.seats[2].machine), (Some(7), None));
}

// ---- Real peers over localhost -----------------------------------------------------------------------------------------------

/// A host on a free localhost port with its lobby open.
fn host(setup: SkirmishSetup) -> (NetPeer, String) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap().to_string();
    let mut peer = NetPeer::host(listener);
    peer.open_lobby(hello("Host"), Lobby::new(setup, "Host"));
    (peer, addr)
}

fn joiner(addr: &str, hello: Hello) -> NetPeer {
    let mut peer = NetPeer::join(super::super::Route::Direct(addr.into()));
    peer.join_lobby(hello);
    peer
}

fn until(peers: &mut [&mut NetPeer], what: &str, done: impl Fn(&[&mut NetPeer]) -> bool) {
    let start = Instant::now();
    while !done(peers) {
        assert!(start.elapsed() < Duration::from_secs(10), "timed out waiting for {what}");
        for p in peers.iter_mut() {
            p.update();
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn a_machine_joining_past_a_computer_is_seated_on_the_next_open_row() {
    let mut setup = border_dispute();
    setup.slots[1].kind = SlotKind::Computer;
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap().to_string();
    let mut h = NetPeer::host(listener);
    let lobby = Lobby::new(setup, "Host");
    h.open_lobby(hello("Host"), lobby);
    let mut bob = joiner(&addr, hello("Bob"));
    until(&mut [&mut h, &mut bob], "Bob on row 2", |p| {
        // Bob's own copy of the lobby can arrive after his seat (a slower machine): wait for it too.
        p[1].seat() == Some((2, 1)) && p[1].lobby().is_some() && p[0].lobby().is_some_and(|l| l.seats[2].name == "Bob")
    });
    assert_eq!(bob.lobby().unwrap().setup.slots[2].kind, SlotKind::Human, "the lobby Bob was sent has him on row 2");
}

#[test]
fn machines_join_the_lobby_and_every_change_reaches_every_machine() {
    let (mut h, addr) = host(setup(2));
    let mut bob = joiner(&addr, hello("Bob"));
    until(&mut [&mut h, &mut bob], "Bob's seat", |p| p[1].seat().is_some() && p[1].lobby() == p[0].lobby());
    let (row, machine) = bob.seat().unwrap();
    assert_eq!(row, 1);
    assert_eq!(h.lobby().unwrap().seats[1], Seat { name: "Bob".into(), ready: false, machine: Some(machine), loaded: false });
    assert_eq!(h.seat(), Some((0, HOST)));

    let mut cy = joiner(&addr, hello(""));
    until(&mut [&mut h, &mut bob, &mut cy], "Cy's seat", |p| p[2].seat().is_some() && p[1].lobby() == p[0].lobby() && p[2].lobby() == p[0].lobby());
    assert_eq!(h.lobby().unwrap().seats[2].name, "Player 3", "a machine without a name");

    // A joined machine's change is a request: the host's lobby screen decides by the rules (`menu::NetSeats`).
    bob.change(mine(Race::Pirate, 4, &["Ship_A", "Ship_A"]));
    bob.ready();
    let start = Instant::now();
    let mut asked = vec![];
    while asked.len() < 2 {
        assert!(start.elapsed() < Duration::from_secs(10), "timed out waiting for Bob's requests: {asked:?}");
        h.update();
        asked.extend(h.take_requests());
    }
    assert_eq!(asked, [(machine, Request::Change(mine(Race::Pirate, 4, &["Ship_A", "Ship_A"]))), (machine, Request::Ready)]);
    assert_eq!(h.lobby().unwrap().setup.slots[1].race, Race::Unchosen, "nothing changes by itself");

    let mut next = h.lobby().unwrap().setup.clone();
    next.points = 500;
    h.set_lobby_setup(next);
    until(&mut [&mut h, &mut bob, &mut cy], "the host's change everywhere", |p| p.iter().all(|m| m.lobby().is_some_and(|l| l.setup.points == 500)));

    h.set_ready(machine);
    until(&mut [&mut h, &mut bob, &mut cy], "Bob ready", |p| p.iter().all(|m| m.lobby().is_some_and(|l| l.seats[1].ready)));

    let (_, cy_machine) = cy.seat().unwrap();
    h.kick(cy_machine);
    until(&mut [&mut h, &mut bob, &mut cy], "Cy kicked", |p| p[2].refused().is_some() && p[1].lobby().is_some_and(|l| l.setup.slots[2].kind == SlotKind::Open));
    assert_eq!(cy.refused().unwrap().1, Some(Refusal::Kicked));
    h.kick(HOST);
    assert_eq!(h.lobby().unwrap().seats[0].name, "Host", "the host cannot kick itself");

    let mut dan = joiner(&addr, hello("Dan"));
    until(&mut [&mut h, &mut bob, &mut dan], "Dan's seat", |p| p[2].seat().is_some());
    drop(dan);
    until(&mut [&mut h, &mut bob], "Dan's row free again", |p| p[1].lobby().is_some_and(|l| l.setup.slots[2].kind == SlotKind::Open && l.seats[2] == Seat::default()));
    assert_eq!(h.left_why(), None, "a machine leaving the lobby ends nothing");
}

#[test]
fn a_full_lobby_a_started_match_other_versions_and_other_data_are_each_refused_with_their_kind() {
    let refused = |h: &mut NetPeer, addr: &str, joiner_hello: Hello| {
        let mut j = joiner(addr, joiner_hello);
        until(&mut [h, &mut j], "the refusal", |p| p[1].refused().is_some());
        let (why, kind) = j.refused().unwrap();
        (why.to_string(), kind)
    };
    let (mut h, addr) = host(setup(1));
    let mut newer = hello("Bob");
    newer.build = "9.9.9".into();
    let (why, kind) = refused(&mut h, &addr, newer);
    assert_eq!(kind, Some(Refusal::Version), "{why}");
    let mut other = hello("Bob");
    other.data.insert("ship Ship_A".into(), "9".into());
    let (why, kind) = refused(&mut h, &addr, other);
    assert!(kind == Some(Refusal::Data) && why.contains("ship Ship_A differs"), "{kind:?} {why}");
    let mut bob = joiner(&addr, hello("Bob"));
    until(&mut [&mut h, &mut bob], "Bob's seat", |p| p[1].seat().is_some());
    assert_eq!(refused(&mut h, &addr, hello("Cy")).1, Some(Refusal::Full));
    h.phase = super::super::Phase::Started;
    assert_eq!(refused(&mut h, &addr, hello("Cy")).1, Some(Refusal::Started));
    assert_eq!(h.lobby().unwrap().seats[1].name, "Bob", "the refusals left Bob's seat alone");
}

#[test]
fn a_host_that_picks_another_map_sends_every_joined_machine_away() {
    let (mut h, addr) = host(setup(2));
    let mut bob = joiner(&addr, hello("Bob"));
    until(&mut [&mut h, &mut bob], "Bob's seat", |p| p[1].seat().is_some());
    let mut other = setup(3);
    other.map = "n".into();
    h.set_lobby_setup(other);
    until(&mut [&mut h, &mut bob], "Bob sent away", |p| p[1].refused().is_some());
    assert!(bob.refused().unwrap().0.contains("another map"));
    let lobby = h.lobby().unwrap();
    assert_eq!((lobby.setup.map.as_str(), lobby.seats[0].name.as_str()), ("n", "Host"));
    assert!(lobby.seats.iter().skip(1).all(|s| s.machine.is_none()));
}

/// The battle hello of the machine playing row `row`, once its battle has loaded (`Hello::of`).
fn loaded(row: u8) -> Hello {
    Hello { player: PlayerId(row), seed: 42, setup: "s".into(), ..hello("") }
}

#[test]
fn the_hosts_launch_loads_every_seated_machine_and_the_match_starts_once_every_row_has_loaded() {
    let (mut h, addr) = host(setup(2));
    let mut bob = joiner(&addr, hello("Bob"));
    until(&mut [&mut h, &mut bob], "Bob's seat", |p| p[1].seat().is_some());
    let launched = h.lobby().unwrap().setup.clone();
    h.launch(launched.clone(), 42);
    until(&mut [&mut h, &mut bob], "the launch at Bob's", |p| p[1].launch_order().is_some());
    assert_eq!(bob.launch_order(), Some(&(launched, 42)), "the final rows and the seed");
    let mut late = joiner(&addr, hello("Cy"));
    until(&mut [&mut h, &mut late], "the late machine refused", |p| p[1].refused().is_some());
    assert_eq!(late.refused().unwrap().1, Some(Refusal::Started), "row 2 is Open, but the game has started");

    // Waiting For Players: each machine's battle loads (`Peer::begin`); the host marks the rows and starts once all have.
    (h.mine, h.expected) = (Some(loaded(0)), vec![PlayerId(1)]);
    h.mark_loaded(HOST, PlayerId(0));
    h.greet();
    until(&mut [&mut h, &mut bob], "the host's mark at Bob's", |p| p[1].lobby().is_some_and(|l| l.seats[0].loaded && !l.seats[1].loaded));
    assert!(!h.started() && bob.left_why().is_none(), "Bob has not loaded; the host greets nobody (its hello would be out of turn)");
    bob.mine = Some(loaded(1));
    bob.greet();
    until(&mut [&mut h, &mut bob], "the start", |p| p.iter().all(|m| m.started()));
    assert!(bob.lobby().unwrap().seats.iter().take(2).all(|s| s.loaded));
    assert_eq!(h.left_why(), None);
}

#[test]
fn a_seated_machine_that_loads_another_row_or_battle_ends_the_match() {
    let (mut h, addr) = host(setup(1));
    let mut bob = joiner(&addr, hello("Bob"));
    until(&mut [&mut h, &mut bob], "Bob's seat", |p| p[1].seat().is_some());
    h.launch(h.lobby().unwrap().setup.clone(), 42);
    until(&mut [&mut h, &mut bob], "the launch at Bob's", |p| p[1].launch_order().is_some());
    (h.mine, h.expected) = (Some(loaded(0)), vec![PlayerId(1), PlayerId(2)]);
    bob.mine = Some(Hello { seed: 7, ..loaded(1) });
    bob.greet();
    until(&mut [&mut h, &mut bob], "the refusal", |p| p[1].refused().is_some() && p[0].left_why().is_some());
    assert!(bob.refused().unwrap().0.contains("seed"), "{:?}", bob.refused());
    assert_eq!(h.left_why(), Some("player 1 could not load the same battle"));
    assert!(!h.started());
}

/// #750 N: while the battle loads, a battle hello from a connection that holds no row (a stray or out-of-date machine) is refused,
/// and the match of the seated machines goes on.
#[test]
fn a_battle_hello_from_a_machine_without_a_row_is_refused_without_ending_the_match() {
    let (mut h, addr) = host(setup(1));
    let mut bob = joiner(&addr, hello("Bob"));
    until(&mut [&mut h, &mut bob], "Bob's seat", |p| p[1].seat().is_some());
    h.launch(h.lobby().unwrap().setup.clone(), 42);
    until(&mut [&mut h, &mut bob], "the launch at Bob's", |p| p[1].launch_order().is_some());
    (h.mine, h.expected) = (Some(loaded(0)), vec![PlayerId(1)]);
    let mut stray = NetPeer::join(super::super::Route::Direct(addr.clone()));
    stray.mine = Some(Hello { seed: 7, ..loaded(1) });
    until(&mut [&mut h, &mut bob, &mut stray], "the stray refused", |p| p[2].refused().is_some());
    assert_eq!(h.left_why(), None, "the match goes on");
    bob.mine = Some(loaded(1));
    bob.greet();
    until(&mut [&mut h, &mut bob], "the start", |p| p.iter().all(|m| m.started()));
}

#[test]
fn a_joined_machine_hears_when_the_host_leaves() {
    let (mut h, addr) = host(setup(1));
    let mut bob = joiner(&addr, hello("Bob"));
    until(&mut [&mut h, &mut bob], "Bob's seat", |p| p[1].seat().is_some());
    drop(h);
    until(&mut [&mut bob], "the host gone", |p| p[0].left_why().is_some());
    assert!(bob.left_why().unwrap().contains("the host left"));
}

#[test]
fn a_lobby_is_named_after_its_host_until_the_host_names_it_and_the_name_goes_with_it() {
    let lobby = Lobby::new(setup(1), "Ann");
    assert_eq!(lobby.game, "Ann's game");
    let named = Lobby { game: "Friday night".into(), ..lobby.clone() };
    let wire = serde_json::to_string(&named).expect("json");
    assert_eq!(serde_json::from_str::<Lobby>(&wire).expect("lobby").game, "Friday night");
}

/// #750 O: in the lobby, a seated machine that sends a message out of turn (or a turn) frees its row; the lobby goes on for the
/// others, the host included.
#[test]
fn a_seated_machine_out_of_turn_in_the_lobby_frees_its_row_and_the_lobby_goes_on() {
    let (mut h, addr) = host(setup(2));
    let mut bob = joiner(&addr, hello("Bob"));
    until(&mut [&mut h, &mut bob], "Bob's seat", |p| p[1].seat().is_some());
    let id = bob.net.links[0].id;
    bob.write(id, &Msg::Start);
    until(&mut [&mut h, &mut bob], "Bob's row freed", |p| p[0].lobby().is_some_and(|l| l.seats.iter().all(|s| s.machine != Some(1))));
    assert_eq!(h.left_why(), None, "the host's lobby goes on");
    assert_eq!(h.lobby().unwrap().setup.slots[1].kind, SlotKind::Open);
}

/// #750 O: after the Launch nothing takes lobby requests: a joined machine's Change or Ready is dropped, not queued; before it, only
/// each machine's newest request of each kind waits.
#[test]
fn lobby_requests_queue_one_per_kind_and_none_after_the_launch() {
    let (mut h, addr) = host(setup(2));
    let mut bob = joiner(&addr, hello("Bob"));
    until(&mut [&mut h, &mut bob], "Bob's seat", |p| p[1].seat().is_some());
    for _ in 0..5 {
        bob.ready();
        bob.change(mine(Race::Navy, 1, &[]));
    }
    until(&mut [&mut h, &mut bob], "the requests", |p| p[0].requests.len() == 2);
    std::thread::sleep(Duration::from_millis(100));
    h.update();
    assert_eq!(h.take_requests().len(), 2, "one Ready and one Change");
    h.launch(h.lobby().unwrap().setup.clone(), 42);
    until(&mut [&mut h, &mut bob], "the launch at Bob's", |p| p[1].launch_order().is_some());
    bob.ready();
    bob.change(mine(Race::Navy, 1, &[]));
    std::thread::sleep(Duration::from_millis(200));
    h.update();
    assert!(h.take_requests().is_empty(), "nothing queued after the launch");
    assert_eq!(h.left_why(), None);
}

/// #750 O: a machine that asks after the Launch is told at once that the game has started.
#[test]
fn an_ask_after_the_launch_is_refused_as_game_started() {
    let (mut h, addr) = host(setup(2));
    h.launch(h.lobby().unwrap().setup.clone(), 42);
    let stream = super::super::reach(&addr, Duration::from_secs(5)).unwrap();
    let asking = std::thread::spawn(move || super::super::ask(&stream, Duration::from_secs(5)));
    let start = Instant::now();
    while !asking.is_finished() {
        assert!(start.elapsed() < Duration::from_secs(5), "no answer");
        h.update();
        std::thread::sleep(Duration::from_millis(10));
    }
    let answer = asking.join().unwrap();
    assert!(answer.as_ref().is_err_and(|(e, kind)| e.contains("already started") && *kind == Some(Refusal::Started)), "{answer:?}");
    // #861 review: the joining machine shows Game Started, not Connection Lost.
    assert_eq!(super::super::DialogKind::of(answer.unwrap_err().1), super::super::DialogKind::GameStarted);
}

/// #750 O: the session runs without sockets (`Transport::test_link`, `inject`): one connection through each phase, and what each
/// phase takes.
#[test]
fn the_session_runs_without_sockets_and_each_phase_takes_only_its_messages() {
    use super::super::read_message;
    let (mut h, _) = NetPeer::new(true);
    h.open_lobby(hello("Host"), Lobby::new(setup(2), "Host"));
    let (id, out) = h.net.test_link();
    let sent = |out: &std::sync::mpsc::Receiver<Vec<u8>>| -> Vec<Msg> { out.try_iter().filter_map(|line| read_message(&mut line.as_slice()).ok().flatten()).collect() };
    h.net.inject(id, Msg::Ask { protocol: PROTOCOL });
    h.update();
    assert!(matches!(sent(&out)[..], [Msg::LobbyOpen { .. }]), "a lobby answers the ask with its map");
    h.net.inject(id, Msg::Join(hello("Bob")));
    h.update();
    assert!(matches!(sent(&out)[..], [Msg::Welcome { row: 1, .. }, Msg::Lobby(_)]), "the join takes the first open row");
    h.net.inject(id, Msg::Ready);
    h.update();
    assert_eq!(h.take_requests().len(), 1, "in the lobby a request waits for the lobby screen");
    h.launch(h.lobby().unwrap().setup.clone(), 42);
    assert!(matches!(sent(&out)[..], [Msg::Setup { seed: 42, .. }]));
    h.net.inject(id, Msg::Change(mine(Race::Navy, 1, &[])));
    h.update();
    assert!(h.take_requests().is_empty() && h.left_why().is_none(), "after the Launch a request is dropped, quietly");
    h.net.inject(id, Msg::Turn { player: PlayerId(1), tick: 4, orders: vec![], sync: None });
    h.update();
    assert!(h.net.link(id).is_none(), "a turn before the start drops the machine");
    assert!(h.inbox.is_empty() && h.next_turn.is_empty(), "nothing of it is kept");
    assert!(h.left_why().is_some_and(|w| w.starts_with("player 1 left (it sent a message out of turn")), "before the start the others cannot play without it: {:?}", h.left_why());
}

// ---- #861 review and #865 ------------------------------------------------------------------------------------------------------

/// A host's lobby without sockets with one machine seated on row 1 (`Transport::test_link`): the peer, that machine's link id and
/// what it was sent.
fn seated_host() -> (NetPeer, usize, std::sync::mpsc::Receiver<Vec<u8>>) {
    let (mut h, _) = NetPeer::new(true);
    h.open_lobby(hello("Host"), Lobby::new(setup(2), "Host"));
    let (id, out) = h.net.test_link();
    h.net.inject(id, Msg::Ask { protocol: PROTOCOL });
    h.net.inject(id, Msg::Join(hello("Zebedee")));
    h.update();
    assert_eq!(h.lobby().unwrap().seats[1].name, "Zebedee");
    (h, id, out)
}

/// The host past the Launch with its own battle loaded as row 0 and machine `id` expected on row 1.
fn launched(h: &mut NetPeer) {
    h.launch(h.lobby().unwrap().setup.clone(), 42);
    (h.mine, h.expected, h.loaded_at) = (Some(loaded(0)), vec![PlayerId(1)], Some(Instant::now()));
}

/// #861 review, bug 1: a name the run saw stays hidden in its reports after that player left, and before any Launch.
#[test]
fn a_name_seen_in_the_lobby_is_hidden_in_reports_after_its_machine_left() {
    let (mut h, id, _) = seated_host();
    h.net.inject(id, Msg::Bye { why: "it left the match".into(), desync: None });
    h.update();
    assert_eq!(h.lobby().unwrap().seats[1], Seat::default(), "Zebedee left before the Launch");
    let hide = crate::report::Hide { names: crate::report::seen_names(), ..Default::default() };
    let out = crate::report::redact("network: Zebedee joined the lobby on row 1\nnetwork: Host's game", &hide);
    assert!(!out.contains("Zebedee") && !out.contains("Host"), "{out}");
}

/// #861 review, bug 2: rows the lobby changed itself (a join, a leave) win over the lobby screen's stale copy of them; the host's own
/// edits on other rows stay.
#[test]
fn rows_a_machine_joined_or_left_win_over_the_screens_stale_rows() {
    let last = setup(2);
    let mut now = last.clone();
    now.slots[1].kind = SlotKind::Human; // a machine joined row 1
    let mut mine = last.clone();
    mine.points = 500; // the host's edit
    mine.slots[2].kind = SlotKind::Closed; // the host's edit of another row
    let merged = lobby_rows_over(&mine, &last, &now).expect("the lobby changed a row");
    assert_eq!(merged.slots[1].kind, SlotKind::Human, "the joined row stays the joiner's");
    assert_eq!((merged.points, merged.slots[2].kind), (500, SlotKind::Closed), "the host's edits stay");
    assert_eq!(lobby_rows_over(&mine, &last, &last), None, "nothing to take when the lobby changed no row");
    let mut other = now.clone();
    other.map = "n".into();
    assert_eq!(lobby_rows_over(&other, &last, &now), None, "another map: the host's rows stand");
}

/// #861 review, bug 4: after the Launch a seated machine that never loads its battle does not hold every machine on Waiting For
/// Players for ever.
#[test]
fn a_seated_machine_that_never_loads_ends_the_match_after_the_load_deadline() {
    let (mut h, id, _) = seated_host();
    launched(&mut h);
    h.update();
    assert!(h.net.link(id).is_some() && h.left_why().is_none(), "within the deadline it is waited for");
    h.loaded_at = Instant::now().checked_sub(super::super::LOAD_FOR + Duration::from_secs(1));
    h.update();
    assert!(h.net.link(id).is_none(), "dropped");
    assert!(h.left_why().is_some_and(|w| w.contains("did not load the battle")), "{:?}", h.left_why());
    assert!(!h.started());
}

/// #861 review, bug 5: a seated machine that sends its hello again after the start hands its player to the computer, so the others'
/// lock-step does not wait for it.
#[test]
fn a_second_hello_after_the_start_hands_that_player_to_the_computer() {
    let (mut h, id, _) = seated_host();
    launched(&mut h);
    h.net.inject(id, Msg::Hello(loaded(1)));
    h.update();
    assert!(h.started(), "row 1 loaded");
    h.net.inject(id, Msg::Hello(loaded(1)));
    h.update();
    assert!(h.net.link(id).is_none());
    assert_eq!(h.handovers.iter().map(|h| h.0).collect::<Vec<_>>(), [PlayerId(1)], "the computer takes player 1");
}

/// #861 review, bug 6: a turn in the lobby is out of turn: it frees the row and nothing of it stays for the next machine on that row.
#[test]
fn a_turn_in_the_lobby_frees_the_row_and_leaves_nothing_for_the_next_machine() {
    let (mut h, id, _) = seated_host();
    h.net.inject(id, Msg::Turn { player: PlayerId(1), tick: 4, orders: vec![], sync: None });
    h.update();
    assert!(h.net.link(id).is_none());
    assert!(h.inbox.is_empty() && h.next_turn.is_empty(), "no turn queued, no tick due");
    assert_eq!(h.lobby().unwrap().setup.slots[1].kind, SlotKind::Open);
    assert_eq!(h.left_why(), None, "the lobby goes on");
}

/// #865: text from another machine reaches dialogs and the log on one line, cut, so it cannot forge log lines (a fake panic would
/// offer a crash report) or fill a dialog.
#[test]
fn text_from_other_machines_is_one_cut_line() {
    use super::super::{PEER_TEXT_MAX, peer_text};
    let forged = format!("bye\nt0 ERROR openprocyon: panic: forged\r\n{}", "x".repeat(10_000));
    let (mut j, _) = NetPeer::new(false);
    let (id, _out) = j.net.test_link();
    j.net.inject(id, Msg::Handover { player: PlayerId(2), from: 9, name: "Eve\nERROR panic: x".into() });
    j.net.inject(id, Msg::Bye { why: forged.clone(), desync: None });
    j.update();
    let why = j.left_why().unwrap();
    assert!(!why.contains(['\n', '\r']) && why.chars().count() <= PEER_TEXT_MAX + 3, "{why:?}");
    assert!(why.starts_with("bye t0 ERROR"), "the text stays readable: {why:?}");
    assert!(!j.handovers[0].2.contains('\n'), "{:?}", j.handovers[0].2);
    assert_eq!(peer_text(" plain "), "plain");

    let (mut k, _) = NetPeer::new(false);
    let (id, _out) = k.net.test_link();
    let reasons: Vec<String> = (0..100).map(|i| format!("reason {i}\nERROR panic: x")).collect();
    k.net.inject(id, Msg::Refuse { reasons, kind: Some(Refusal::Data) });
    k.update();
    let (why, kind) = k.refused().unwrap();
    assert_eq!(kind, Some(Refusal::Data));
    assert!(why.lines().count() <= 22 && why.lines().all(|l| !l.contains("ERROR panic") || l.starts_with("  reason")), "{why}");
    assert!(why.ends_with("and 80 more"), "{why}");
    assert_eq!(name_for("Bob\nERROR", 1), "BobERROR", "a lobby name has no line break");
}

/// A joined machine's own edit stays on its screen until the host's lobby has it, a request the host never grants gives way, and a
/// fleet type the host changed always stands.
#[test]
fn a_joined_machines_edit_stays_until_the_host_answers() {
    let t = Instant::now();
    let with = |r: SlotSetup| SkirmishSetup { slots: vec![mine(Race::Navy, 0, &["Host"]), r], ..setup(0) };
    let old = with(mine(Race::Procyon, 0, &[]));
    let want = mine(Race::Procyon, 3, &["A", "B"]);

    let (mut asked, mut shown) = (Some((want.clone(), t)), old.clone());
    hold_own_row(&mut asked, &mut shown, 1, t);
    assert_eq!(shown, with(want.clone()), "the older lobby does not undo the edit, and only its own row is held");
    let mut answer = with(want.clone());
    hold_own_row(&mut asked, &mut answer, 1, t);
    assert!(asked.is_none() && answer == with(want.clone()), "the host has it: nothing left to hold");

    let (mut asked, mut shown) = (Some((want.clone(), t)), old.clone());
    hold_own_row(&mut asked, &mut shown, 1, t + ASKED_FOR);
    assert!(asked.is_none() && shown == old, "never granted: the host's row stands");

    let (mut asked, changed) = (Some((want, t)), with(mine(Race::Navy, 0, &[])));
    let mut shown = changed.clone();
    hold_own_row(&mut asked, &mut shown, 1, t);
    assert!(asked.is_none() && shown == changed, "the host changed the fleet type");
}

/// Two machines in one lobby over a real connection: the host builds its fleet on the Fleet screen while the guest edits its own.
/// Neither loses an edit, its picked ship or its open Crew & Arms screen to the other's, and both end on the same rows. Then the
/// edits the host does not take: one after the guest's Ready, and one it launches over. Needs a free-to-assemble map.
#[test]
#[ignore = "needs imported assets"]
fn a_guest_and_the_host_build_their_fleets_at_once() {
    use crate::menu::Skirmish;
    use bevy::prelude::World;
    let machine = |peer: NetPeer, name: &str| {
        let hull = |name: &str, race: &str| {
            let mut c = crate::data::Class::bare(name);
            (c.race, c.skirmish, c.points) = (race.into(), true, 100);
            c
        };
        let classes = vec![hull("Ship_Navy_Frigate", "Navy"), hull("Ship_Procyon_Cruiser", "Procyon")];
        let mut w = World::new();
        w.insert_resource(crate::combat::Library { classes, guns: Default::default(), bullets: Default::default(), names: Default::default(), clips: Default::default() });
        let mut sk = crate::menu::tests::skirmish("border_dispute");
        (sk.victory_limit, sk.fleet_size) = (1000, 10);
        assert!(sk.select_map("border_dispute") && sk.open());
        w.insert_resource(sk);
        w.insert_resource(crate::Config::default());
        w.init_resource::<bevy::prelude::NextState<crate::menu::Screen>>();
        w.insert_resource(NetLobby::new(peer, name.into(), Some("border_dispute".into())));
        w
    };
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap().to_string();
    let mut host = machine(NetPeer::host(listener), "Host");
    // Opened here, not by `sync`: that draws the match's seed, which every test of this process would then play with.
    let setup = SkirmishSetup::capture(host.resource::<Skirmish>(), host.resource::<crate::combat::Library>()).unwrap();
    let hello = Hello::lobby(&host, "Host", &setup.map);
    host.resource_mut::<NetLobby>().peer.open_lobby(hello, Lobby::new(setup, "Host"));
    sync(&mut host);
    let mut guest = machine(NetPeer::join(super::super::Route::Direct(addr)), "Guest");
    // The host is on the Fleet screen all along, the guest back on the lobby screen after each edit.
    let step = |host: &mut World, guest: &mut World| {
        pump_away(host);
        sync(guest);
        std::thread::sleep(Duration::from_millis(2));
    };
    let start = Instant::now();
    while guest.resource::<Skirmish>().seat.is_none() {
        assert!(start.elapsed() < Duration::from_secs(10), "timed out waiting for the guest's seat");
        step(&mut host, &mut guest);
    }
    let seat = guest.resource::<Skirmish>().seat.unwrap();
    assert_eq!(seat, 1);
    let add = |w: &mut World, ship: &str| {
        let mut sk = w.resource_mut::<Skirmish>();
        let me = sk.human_mut().expect("a row");
        me.push_ship(ship);
        let n = me.fleet.len();
        (sk.fleet_pick, sk.view_slot) = (n - 1, true);
        n
    };
    for _ in 0..5 {
        add(&mut host, "Ship_Navy_Frigate");
    }
    host.resource_mut::<Skirmish>().arms_open = true;
    for n in 1..=4 {
        assert_eq!(add(&mut guest, "Ship_Procyon_Cruiser"), n, "the ship before it was not lost");
        sync(&mut guest); // a frame before the host answers
        step(&mut host, &mut guest);
        assert_eq!(guest.resource::<Skirmish>().fleet_pick, n - 1, "the added ship stays picked");
    }
    guest.resource_mut::<Skirmish>().arms_open = true;
    guest.resource_mut::<Skirmish>().human_mut().unwrap().crew_mut(3)[1] = vec!["captain".into()];
    for _ in 0..100 {
        step(&mut host, &mut guest);
        let (h, g) = (host.resource::<Skirmish>(), guest.resource::<Skirmish>());
        assert!(h.arms_open && h.fleet_pick == 4, "the guest's edits leave the host's screen alone");
        assert!(g.arms_open && g.fleet_pick == 3 && g.seat == Some(1), "the guest's own edit leaves its screen open");
        assert_eq!(g.slots[1].crew[3][1], ["captain"], "the crew edit never flickers away");
    }
    let (h, g) = (host.resource::<Skirmish>(), guest.resource::<Skirmish>());
    assert_eq!(h.slots, g.slots, "both machines hold the same rows");
    assert_eq!((h.slots[0].fleet.len(), h.slots[1].fleet.len()), (5, 4));

    // An edit made while the guest's Ready is on its way: refused, and the guest sees that at once, not after `ASKED_FOR`.
    guest.resource_mut::<NetLobby>().peer.ready();
    add(&mut guest, "Ship_Procyon_Cruiser");
    let start = Instant::now();
    while !guest.resource::<NetLobby>().peer.lobby().unwrap().seats[1].ready || guest.resource::<Skirmish>().slots[1].fleet.len() != 4 {
        assert!(start.elapsed() < Duration::from_secs(5), "timed out waiting for the host's row");
        step(&mut host, &mut guest);
    }

    // The host launches while an edit is still held: both load the host's rows.
    add(&mut guest, "Ship_Procyon_Cruiser");
    sync(&mut guest);
    assert!(guest.resource::<NetLobby>().asked.is_some(), "held");
    let rows = host.resource::<NetLobby>().peer.lobby().unwrap().setup.clone();
    host.resource_mut::<NetLobby>().peer.launch(rows, crate::combat::SimRng::DEFAULT_SEED);
    let start = Instant::now();
    while guest.resource::<Skirmish>().map.is_none() {
        assert!(start.elapsed() < Duration::from_secs(5), "timed out waiting for the launch");
        sync(&mut guest);
        std::thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(host.resource::<Skirmish>().slots, guest.resource::<Skirmish>().slots, "both play the same rows");
}
