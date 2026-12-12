use super::*;
use crate::commands::net::PROTOCOL;
use crate::menu::tests::bare_skirmish;
use crate::menu::{Action, ButtonContext, RetailButton, retail_button};

fn info(id: u64, map: &str, data: &str) -> GameInfo {
    GameInfo {
        id,
        name: format!("game {id}"),
        map: map.into(),
        players: 2,
        max: 4,
        protocol: PROTOCOL,
        build: crate::commands::net::hello::build(),
        os: crate::commands::net::hello::platform(),
        data: data.into(),
        port: 7777,
        ..GameInfo::default()
    }
}

fn maps() -> Vec<(String, String, bool, usize)> {
    vec![("red_rover".into(), "Red Rover".into(), true, 4)]
}

#[test]
fn each_row_shows_the_maps_name_its_status_and_the_pick() {
    let local = HashMap::from([("red_rover".to_string(), Some(Local { data: "aa".into(), mods: vec![] })), ("elsewhere".to_string(), None)]);
    let games = [(info(1, "red_rover", "aa"), None), (info(2, "red_rover", "bb"), Some("K7QXM".to_string())), (info(3, "elsewhere", "aa"), None)];
    let shown = rows(&games, Some(2), &maps(), &local);
    assert_eq!(shown.iter().map(|r| r.map.as_str()).collect::<Vec<_>>(), ["Red Rover", "Red Rover", "elsewhere"], "a map not installed here shows its id");
    assert_eq!(shown.iter().map(|r| r.status.clone()).collect::<Vec<_>>(), [Status::Ready, Status::DataDiffers, Status::MapMissing]);
    assert_eq!(shown.iter().map(|r| r.selected).collect::<Vec<_>>(), [false, true, false]);
    assert_eq!(shown.iter().map(GameRow::greyed).collect::<Vec<_>>(), [false, false, true], "a missing map is greyed, other data is not");
    assert_eq!(shown.iter().map(|r| r.code.as_deref()).collect::<Vec<_>>(), [None, Some("K7QXM"), None], "an internet game is marked by its code");
    let full = rows(&[(GameInfo { players: 4, ..info(4, "red_rover", "aa") }, None)], None, &maps(), &local);
    assert!(full[0].greyed(), "a full game is greyed");
}

/// #833 phase D: a game of another release or protocol is hidden until "Show all", then greyed (picked to read why, never joined);
/// a CPU difference alone is not another version.
#[test]
fn games_of_other_versions_are_hidden_unless_all_are_shown() {
    let local = HashMap::from([("red_rover".to_string(), Some(Local { data: "aa".into(), mods: vec![] }))]);
    let newer = GameInfo { build: "9.9.9".into(), ..info(2, "red_rover", "aa") };
    let older_protocol = GameInfo { protocol: PROTOCOL - 1, ..info(3, "red_rover", "aa") };
    let other_cpu = GameInfo { os: "linux some-other-cpu".into(), ..info(4, "red_rover", "aa") };
    let games = [(info(1, "red_rover", "aa"), None), (newer, None), (older_protocol, Some("K7QXM".to_string())), (other_cpu, None)];
    let all = rows(&games, Some(2), &maps(), &local);
    assert_eq!(all.iter().map(|r| r.other_version).collect::<Vec<_>>(), [false, true, true, false]);
    let (shown, hidden) = filter(all.clone(), false);
    assert_eq!((shown.iter().map(|r| r.id).collect::<Vec<_>>(), hidden), (vec![1, 4], 2), "this version's games and the other CPU's");
    let (shown, hidden) = filter(all, true);
    assert_eq!((shown.len(), hidden), (4, 0));
    assert_eq!(shown.iter().map(GameRow::greyed).collect::<Vec<_>>(), [false, true, true, false], "shown, other versions are greyed");
    assert!(matches!(&shown[1].status, Status::Version(why) if why[0].contains("9.9.9")), "the reason names the host's version");
    let menu = NetMenu { rows: shown, ..NetMenu::default() };
    assert_eq!(menu.joinable(), None, "a picked game of another version cannot be joined");
}

#[test]
fn join_needs_a_picked_game_whose_map_is_here_and_no_join_on_its_way() {
    let row = |selected, status| GameRow { id: 7, name: "g".into(), map: "m".into(), historical: false, players: 1, max: 2, status, selected, code: None, other_version: false };
    let mut menu = NetMenu { rows: vec![row(false, Status::Ready), row(false, Status::MapMissing)], ..NetMenu::default() };
    assert_eq!(menu.joinable(), None, "nothing picked");
    menu.rows[1].selected = true;
    assert_eq!(menu.joinable(), None, "a greyed game");
    menu.rows[1].selected = false;
    menu.rows[0].selected = true;
    assert_eq!(menu.joinable(), Some(7));
    // A game whose data differs may still be joined: the refusal then says what differs.
    menu.rows[0].status = Status::DataDiffers;
    assert_eq!(menu.joinable(), Some(7));
    menu.joining = Some("10.0.0.5:7777".into());
    assert_eq!(menu.joinable(), None, "already joining");
}

#[test]
fn the_network_screens_buttons() {
    let mut sk = bare_skirmish(true, 1);
    sk.maps = maps();
    let mut menu = NetMenu::default();
    let press = |screen, name: &str, menu: &NetMenu, sk: &Skirmish, net_lobby| {
        retail_button(
            screen,
            name,
            &ButtonContext { page: None, skirmish: sk, outcome: crate::scenario::Outcome::Playing, net: Some(menu), net_lobby, seats: None, next_mission: false },
        )
    };
    assert!(matches!(press(Screen::Main, "Open Multiplayer Screen", &menu, &sk, false), Some(RetailButton::Run(Action::Goto(Screen::GameList)))));
    assert!(matches!(press(Screen::GameList, "Open Create Network Game Screen", &menu, &sk, false), Some(RetailButton::Run(Action::Goto(Screen::CreateNetwork)))));
    assert!(matches!(press(Screen::GameList, "Refresh List Of Available Games", &menu, &sk, false), Some(RetailButton::Run(Action::RefreshGames))));
    assert!(matches!(press(Screen::GameList, "Open Prev Arrow Button", &menu, &sk, false), Some(RetailButton::Run(Action::Goto(Screen::Main)))));
    assert!(matches!(press(Screen::GameList, "Open Next Screen Button", &menu, &sk, false), Some(RetailButton::Disabled)), "Join without a pick");
    menu.rows =
        vec![GameRow { id: 7, name: "g".into(), map: "m".into(), historical: false, players: 1, max: 2, status: Status::Ready, selected: true, code: None, other_version: false }];
    assert!(matches!(press(Screen::GameList, "Open Next Screen Button", &menu, &sk, false), Some(RetailButton::Run(Action::JoinGame))));
    // Create Network Game: Next once the game has a name (and a map is chosen).
    assert!(press(Screen::CreateNetwork, "Open Next Arrow Button", &menu, &sk, false).is_none());
    menu.game_name = "   ".into();
    assert!(press(Screen::CreateNetwork, "Open Next Arrow Button", &menu, &sk, false).is_none(), "spaces are no name");
    menu.game_name = "Ann's game".into();
    assert!(matches!(press(Screen::CreateNetwork, "Open Next Arrow Button", &menu, &sk, false), Some(RetailButton::Run(Action::HostGame))));
    assert!(matches!(press(Screen::CreateNetwork, "Open Prev Arrow Button", &menu, &sk, false), Some(RetailButton::Run(Action::Goto(Screen::GameList)))));
    // A network lobby's Abort / Quit leaves for the game list; the skirmish lobby's back arrow is unchanged.
    assert!(matches!(press(Screen::Lobby, "Open Previous Screen Button", &menu, &sk, true), Some(RetailButton::Run(Action::LeaveNetwork))));
    assert!(matches!(press(Screen::Lobby, "Open Previous Screen Button", &menu, &sk, false), Some(RetailButton::Run(Action::Goto(Screen::CreateSkirmish)))));
}

#[test]
fn typed_names_lose_leading_spaces_and_are_cut() {
    assert_eq!(clean_name("  Bartholomew", 10), "Bartholome");
    assert_eq!(clean_name("Ann ", 10), "Ann ");
    assert_eq!(clean_name("   ", 10), "");
}

#[test]
fn a_code_is_taken_from_the_clipboard_only_when_it_looks_like_one() {
    assert_eq!(
        code_in(
            " k7qxm
"
        ),
        Some("K7QXM".into())
    );
    assert_eq!(code_in("openprocyon://join/K7QXM/"), Some("K7QXM".into()));
    assert_eq!(code_in("OpenProcyon://JOIN/k7qxm"), Some("K7QXM".into()));
    // Not a code: sentences, a word with an O or an I (outside the relay's alphabet), paths, other links.
    for text in ["", "hello there", "HELLO", "MISSION", "ABC", "ABCDEFG", "../x", "https://join/K7QXM", "openprocyon://join/../K7QX"] {
        assert_eq!(code_in(text), None, "{text:?}");
    }
}

#[test]
fn create_network_game_hosts_on_the_internet_by_default_only_with_a_relay() {
    let mut menu = NetMenu::default();
    assert_eq!(menu.mode(), HostMode::Local, "no relay: the local network, as before relays");
    menu.relay = true;
    assert_eq!(menu.mode(), HostMode::Internet, "a relay: the internet is the default");
    menu.host_mode = menu.host_mode.next();
    assert_eq!(menu.mode(), HostMode::Private);
    menu.host_mode = menu.host_mode.next();
    assert_eq!(menu.mode(), HostMode::Local, "a relay set does not force the relay");
    assert_eq!(menu.host_mode.next(), HostMode::Internet);
    // The code box joins once it holds a code, and not while a join is on its way.
    assert_eq!(menu.code_to_join(), None);
    menu.code = "K7QXM".into();
    assert_eq!(menu.code_to_join(), Some("K7QXM".into()));
    menu.joining = Some("game K7QXM".into());
    assert_eq!(menu.code_to_join(), None);
}

/// Leaving the game list resets it, also when its socket could not open (the relay's list ran without it): the next visit reads
/// the Relay option again and opens with "Show all" off.
#[test]
fn leaving_the_list_resets_it_without_a_socket_too() {
    let mut world = World::new();
    world.insert_resource(State::new(Screen::Main));
    world.insert_resource(Games { opened: true, internet: Some((Finder::new("relay.example.org:1".into()), "relay.example.org:1".into())), ..Games::default() });
    world.insert_resource(NetMenu { show_all: true, ..NetMenu::default() });
    update_games(&mut world);
    let games = world.resource::<Games>();
    assert!(!games.opened && games.internet.is_none() && games.list.is_none());
    assert!(!world.resource::<NetMenu>().show_all);
}

/// Hidden games of other versions do not take the places of the relay's games; shown, they count.
#[test]
fn hidden_games_leave_their_places_to_the_relays() {
    let max = crate::commands::net::discovery::MAX_ROWS;
    let lan: Vec<(GameInfo, Where)> =
        (0..max as u64).map(|id| (GameInfo { build: "9.9.9".into(), ..info(id, "red_rover", "aa") }, Where::Lan(SocketAddr::from(([10, 0, 0, 1], 7777))))).collect();
    let relay = [("K7QXM".to_string(), info(1000, "red_rover", "aa"))];
    let hidden = merge(lan.clone(), relay.iter(), false);
    assert_eq!(hidden.last().map(|(i, w)| (i.id, w.clone())), Some((1000, Where::Relay("K7QXM".into()))));
    assert_eq!(merge(lan, relay.iter(), true).len(), max, "every game shown: the list is full");
}

/// Menu coherence pass: the game list's down line names the server and drops transport detail.
#[test]
fn the_down_line_names_the_server() {
    assert_eq!(down_text("cannot reach 1.2.3.4:5 (refused)", "relay.example:47600"), "the server at relay.example:47600 did not answer.");
    assert_eq!(down_text("the relay did not answer in 5 s", "r:1"), "the server at r:1 did not answer.");
    assert_eq!(down_text("the relay sent no list", "r:1"), "the server sent no list");
}

/// #853: leaving Create Network Game while the relay is asked drops the ask (its answer closes unread) and its "Creating" line.
#[test]
fn leaving_create_network_game_drops_a_hosting_on_its_way() {
    let silent = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let mut world = World::new();
    world.insert_resource(State::new(Screen::CreateNetwork));
    world.insert_resource(crate::commands::net::Notice(Some(CREATING.into())));
    world.insert_resource(crate::commands::net::start_hosting(silent.local_addr().unwrap().to_string(), false, 0, "Host".into(), None));
    poll_hosting(&mut world);
    assert!(world.contains_resource::<crate::commands::net::Hosting>(), "still asking on Create Network Game");
    world.insert_resource(State::new(Screen::GameList));
    poll_hosting(&mut world);
    assert!(!world.contains_resource::<crate::commands::net::Hosting>());
    assert_eq!(world.resource::<crate::commands::net::Notice>().0, None);
}
