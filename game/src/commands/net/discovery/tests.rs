use super::*;
use crate::commands::net::Lobby;
use crate::menu::{SkirmishSetup, SlotKind, SlotSetup};
use crate::scenario::Race;

fn info(id: u64) -> GameInfo {
    GameInfo {
        id,
        name: "Ann's game".into(),
        map: "red_rover".into(),
        players: 1,
        max: 4,
        points: 1000,
        limit: 10,
        protocol: PROTOCOL,
        build: crate::commands::net::hello::build(),
        os: crate::commands::net::hello::platform(),
        data: "00000000000000aa".into(),
        port: 4000,
        ..GameInfo::default()
    }
}

fn local(data: &str, mods: &[&str]) -> Local {
    Local { data: data.into(), mods: mods.iter().map(|m| m.to_string()).collect() }
}

/// Updates `list` until it holds `n` rows or two seconds pass.
fn wait_rows(list: &mut GameList, n: usize) {
    let end = Instant::now() + Duration::from_secs(2);
    while list.rows().len() != n && Instant::now() < end {
        list.update(Instant::now());
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn localhost(port: u16) -> SocketAddr {
    SocketAddr::from((Ipv4Addr::LOCALHOST, port))
}

#[test]
fn a_host_on_this_machine_answers_the_game_list_with_its_lobby() {
    let advert = Advert::start(0).expect("a free UDP port");
    advert.set(Some(info(7)));
    let mut list = GameList::with_targets(vec![localhost(advert.port())]).unwrap();
    wait_rows(&mut list, 1);
    let [row] = list.rows() else { panic!("one game, got {:?}", list.rows()) };
    assert_eq!(row.info, info(7));
    // Joined on the address it answered from, at its TCP port.
    assert_eq!(row.addr, localhost(4000));
}

#[test]
fn a_game_that_stops_answering_drops_off_the_list() {
    let advert = Advert::start(0).unwrap();
    advert.set(Some(info(7)));
    let mut list = GameList::with_targets(vec![localhost(advert.port())]).unwrap();
    wait_rows(&mut list, 1);
    let seen = list.rows()[0].seen;
    // The host launched (or quit): its advert goes, and its thread stops within a read timeout.
    drop(advert);
    std::thread::sleep(Duration::from_millis(400));
    list.update(seen + STALE_AFTER - Duration::from_secs(1));
    assert_eq!(list.rows().len(), 1, "still within the time a game may stay silent");
    list.update(seen + STALE_AFTER);
    assert!(list.rows().is_empty(), "a silent game drops off");
}

#[test]
fn a_host_with_no_lobby_open_and_a_short_query_get_no_answer() {
    let advert = Advert::start(0).unwrap();
    let mut list = GameList::with_targets(vec![localhost(advert.port())]).unwrap();
    for _ in 0..20 {
        list.update(Instant::now());
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(list.rows().is_empty(), "no lobby: no answer");
    // A query under `MIN_QUERY` bytes is not answered: an answer is never larger than its query.
    advert.set(Some(info(7)));
    let socket = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    socket.set_read_timeout(Some(Duration::from_millis(500))).unwrap();
    socket.send_to(&encode(&Datagram::Query { game: GAME.into(), pad: String::new() }), localhost(advert.port())).unwrap();
    assert!(socket.recv_from(&mut [0u8; 4096]).is_err(), "a short query was answered");
    socket.send_to(&query(), localhost(advert.port())).unwrap();
    // The answer may take longer than the silence above when the whole test suite runs at once (it failed the gate at 500 ms).
    socket.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    let (n, _) = socket.recv_from(&mut [0u8; 4096]).expect("a full query is answered");
    assert!(n <= query().len());
}

#[test]
fn an_answer_fits_one_datagram_and_counts_the_mods_it_left_out() {
    assert!(query().len() >= MIN_QUERY);
    let mut big = info(1);
    big.name = "a very long game name indeed".into();
    big.mods = (0..100).map(|i| format!("mod \"gameplay pack {i}\" 1.0.{i}")).collect();
    let bytes = answer(big).expect("fits once the mods are cut");
    assert!(bytes.len() <= MAX_ANSWER);
    let Some(Datagram::Answer { info, .. }) = decode(&bytes) else { panic!("an answer") };
    assert_eq!(info.name.chars().count(), MAX_GAME_NAME);
    assert_eq!(info.mods.len() + info.more_mods, 100);
    assert!(info.more_mods > 0);
    // Another program's datagram on the port is ignored.
    assert_eq!(decode(br#"{"type":"query","game":"other","pad":""}"#), None);
}

#[test]
fn a_host_heard_on_two_addresses_is_one_game() {
    let mut list = GameList::with_targets(vec![]).unwrap();
    let now = Instant::now();
    list.take("192.168.1.5:47624".parse().unwrap(), info(7), now);
    list.take(localhost(47624), info(7), now);
    list.take(localhost(47624), info(8), now);
    let addrs: Vec<String> = list.rows().iter().map(|r| r.addr.to_string()).collect();
    assert_eq!(addrs, ["192.168.1.5:4000", "127.0.0.1:4000"]);
}

#[test]
fn a_typed_address_is_asked_on_the_discovery_port_unless_it_names_one() {
    let mut list = GameList::with_targets(vec![]).unwrap();
    assert_eq!(list.add_address(" 127.0.0.1 ").unwrap(), localhost(PORT));
    assert_eq!(list.add_address("127.0.0.1:5000").unwrap(), localhost(5000));
    assert!(list.add_address("no such host.invalid").is_err());
    assert_eq!(list.targets, [localhost(PORT), localhost(5000)]);
}

#[test]
fn each_row_says_whether_this_machine_can_join_it() {
    let host = info(1);
    assert_eq!(status(&host, Some(&local("00000000000000aa", &[]))), Status::Ready);
    assert_eq!(status(&host, None), Status::MapMissing);
    let full = GameInfo { players: 4, ..info(1) };
    assert_eq!(status(&full, Some(&local("00000000000000aa", &[]))), Status::Full);
    assert_eq!(status(&host, Some(&local("00000000000000bb", &[]))), Status::DataDiffers);
    // The host's gameplay mods this machine lacks, or has in another version.
    let mut modded = info(1);
    modded.mods = vec!["mod \"Big Guns\" 1.2".into(), "mod \"Slow Sails\" 1.0".into()];
    let st = status(&modded, Some(&local("00000000000000bb", &["mod \"Big Guns\" 1.1", "mod \"Slow Sails\" 1.0"])));
    assert_eq!(st, Status::Needs(vec!["mod \"Big Guns\" 1.2".into()]));
    assert_eq!(st.text(), "Needs Big Guns 1.2");
    assert_eq!(st.details(), ["Switch on Big Guns 1.2"]);
    assert_eq!(Status::Needs(vec!["mod \"a\" 1".into(), "mod \"b\" 2".into()]).short(), "Needs 2 mods");
    // Versions come first: another protocol says nothing else.
    let mut old = info(1);
    old.protocol = PROTOCOL - 1;
    let Status::Version(why) = status(&old, None) else { panic!("a version difference") };
    assert!(why[0].contains("network protocol"), "{why:?}");
}

#[test]
fn a_hosts_game_counts_held_rows_of_the_rows_that_are_not_closed() {
    let row = |kind| SlotSetup { kind, race: Race::Unchosen, team: -1, flag: 0, fleet: vec![] };
    let setup = SkirmishSetup {
        map: "red_rover".into(),
        points: 1500,
        limit: 6,
        draw: 0,
        // The host, a human row nobody holds yet (a `--lobby` setup), a computer, an open row, a closed one.
        slots: vec![row(SlotKind::Human), row(SlotKind::Human), row(SlotKind::Computer), row(SlotKind::Open), row(SlotKind::Closed)],
    };
    let lobby = Lobby::new(setup, "Ann");
    let g = game_info(9, &default_name("Ann"), &lobby, true, &local("ab", &["mod \"x\" 1"]), 4000);
    assert_eq!((g.players, g.max), (2, 4));
    assert_eq!((g.name.as_str(), g.map.as_str(), g.historical, g.points, g.limit, g.port), ("Ann's game", "red_rover", true, 1500, 6, 4000));
    assert_eq!((g.data.as_str(), g.mods.as_slice()), ("ab", ["mod \"x\" 1".to_string()].as_slice()));
    assert_eq!(default_name("Bartholomew R.").chars().count(), MAX_GAME_NAME);
}

#[test]
fn the_lists_data_digest_is_of_every_item_not_of_who_supplied_it() {
    let items = |pairs: &[(&str, &str)]| pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect::<std::collections::BTreeMap<_, _>>();
    let base = crate::commands::net::digest::summary(&items(&[("ship A", "01"), ("gun B", "02")]));
    assert_eq!(base, crate::commands::net::digest::summary(&items(&[("ship A", "01@0"), ("gun B", "02")])));
    assert_ne!(base, crate::commands::net::digest::summary(&items(&[("ship A", "01"), ("gun B", "03")])));
    assert_ne!(base, crate::commands::net::digest::summary(&items(&[("ship A", "01")])));
    // A hello's stacked sources count each mod once.
    let hello = Hello { sources: vec!["mod \"a\" 1, then mod \"b\" 2".into(), "mod \"a\" 1".into()], ..Hello::default() };
    assert_eq!(Local::of(&hello).mods, ["mod \"a\" 1", "mod \"b\" 2"]);
}

#[test]
fn one_update_reads_at_most_max_reads_answers_and_the_rest_come_next_frame() {
    let mut list = GameList::with_targets(vec![]).unwrap();
    let to = localhost(list.socket.local_addr().unwrap().port());
    let host = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let extra = 6;
    for id in 0..(MAX_READS + extra) as u64 {
        host.send_to(&answer(info(id)).unwrap(), to).unwrap();
    }
    // Localhost delivers them all well within this.
    std::thread::sleep(Duration::from_millis(200));
    list.update(Instant::now());
    assert_eq!(list.rows().len(), MAX_READS, "one frame stops at MAX_READS");
    wait_rows(&mut list, MAX_READS + extra);
    assert_eq!(list.rows().len(), MAX_READS + extra, "the rest are read on the next frames");
}
