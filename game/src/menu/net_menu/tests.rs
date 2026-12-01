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

fn at(port: u16) -> SocketAddr {
    SocketAddr::from(([10, 0, 0, 5], port))
}

fn maps() -> Vec<(String, String, bool, usize)> {
    vec![("red_rover".into(), "Red Rover".into(), true, 4)]
}

#[test]
fn each_row_shows_the_maps_name_its_status_and_the_pick() {
    let local = HashMap::from([("red_rover".to_string(), Some(Local { data: "aa".into(), mods: vec![] })), ("elsewhere".to_string(), None)]);
    let games = [(info(1, "red_rover", "aa"), at(7777)), (info(2, "red_rover", "bb"), at(7778)), (info(3, "elsewhere", "aa"), at(7779))];
    let shown = rows(&games, Some(2), &maps(), &local);
    assert_eq!(shown.iter().map(|r| r.map.as_str()).collect::<Vec<_>>(), ["Red Rover", "Red Rover", "elsewhere"], "a map not installed here shows its id");
    assert_eq!(shown.iter().map(|r| r.status.clone()).collect::<Vec<_>>(), [Status::Ready, Status::DataDiffers, Status::MapMissing]);
    assert_eq!(shown.iter().map(|r| r.selected).collect::<Vec<_>>(), [false, true, false]);
    assert_eq!(shown.iter().map(GameRow::greyed).collect::<Vec<_>>(), [false, false, true], "a missing map is greyed, other data is not");
    let full = rows(&[(GameInfo { players: 4, ..info(4, "red_rover", "aa") }, at(7780))], None, &maps(), &local);
    assert!(full[0].greyed(), "a full game is greyed");
}

#[test]
fn join_needs_a_picked_game_whose_map_is_here_and_no_join_on_its_way() {
    let row = |selected, status| GameRow { id: 7, name: "g".into(), map: "m".into(), historical: false, players: 1, max: 2, status, selected };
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
        retail_button(screen, name, &ButtonContext { page: None, skirmish: sk, outcome: crate::scenario::Outcome::Playing, net: Some(menu), net_lobby, seats: None })
    };
    assert!(matches!(press(Screen::Main, "Open Multiplayer Screen", &menu, &sk, false), Some(RetailButton::Run(Action::Goto(Screen::GameList)))));
    assert!(matches!(press(Screen::GameList, "Open Create Network Game Screen", &menu, &sk, false), Some(RetailButton::Run(Action::Goto(Screen::CreateNetwork)))));
    assert!(matches!(press(Screen::GameList, "Refresh List Of Available Games", &menu, &sk, false), Some(RetailButton::Run(Action::RefreshGames))));
    assert!(matches!(press(Screen::GameList, "Open Prev Arrow Button", &menu, &sk, false), Some(RetailButton::Run(Action::Goto(Screen::Main)))));
    assert!(matches!(press(Screen::GameList, "Open Next Screen Button", &menu, &sk, false), Some(RetailButton::Disabled)), "Join without a pick");
    menu.rows = vec![GameRow { id: 7, name: "g".into(), map: "m".into(), historical: false, players: 1, max: 2, status: Status::Ready, selected: true }];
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
