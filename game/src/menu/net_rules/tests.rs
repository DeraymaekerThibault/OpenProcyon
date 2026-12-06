use super::*;
use crate::menu::tests::bare_skirmish;

/// An open free-for-all lobby: the host (row 0), a joined human (row 1), a computer (row 2) and an Open row (3).
fn lobby() -> Skirmish {
    let mut sk = bare_skirmish(true, 1);
    let mut joined = sk.slots[0].clone();
    (joined.player, joined.team, joined.race, joined.fleet) = (1, 1, Race::Pirate, vec![]);
    let mut computer = sk.slots[1].clone();
    (computer.player, computer.team) = (2, 2);
    let mut open = computer.clone();
    (open.player, open.kind, open.team, open.race) = (3, Kind::Open, -1, Race::Unchosen);
    sk.slots = vec![sk.slots[0].clone(), joined, computer, open];
    sk
}

fn seats(host: bool, me: usize, ready: [bool; 4]) -> NetSeats {
    let rows = (0..4).map(|i| RowState { remote: i == 1, ready: ready[i] }).collect();
    NetSeats { rows, host, me }
}

#[test]
fn who_may_change_which_cell_follows_the_originals_table() {
    let sk = lobby();
    let host = seats(true, 0, [false; 4]);
    let joined = seats(false, 1, [false; 4]);
    let may = |s: &NetSeats, cell| s.may(&sk, cell);
    // The slot menu: the host's, on any other row.
    assert!(may(&host, Cell::Player(1)) && may(&host, Cell::Player(3)) && !may(&host, Cell::Player(0)));
    assert!((0..4).all(|i| !may(&joined, Cell::Player(i))), "never a joined machine's");
    // Fleet type: one's own row, and the host's computers; never a remote human's.
    assert!(may(&host, Cell::Fleet(0)) && may(&host, Cell::Fleet(2)) && !may(&host, Cell::Fleet(1)));
    assert!(may(&joined, Cell::Fleet(1)) && !may(&joined, Cell::Fleet(0)) && !may(&joined, Cell::Fleet(2)));
    // Team: the host, any live row, remote humans included; never a joined machine.
    assert!(may(&host, Cell::Team(0)) && may(&host, Cell::Team(1)) && may(&host, Cell::Team(2)) && !may(&host, Cell::Team(3)));
    assert!((0..4).all(|i| !may(&joined, Cell::Team(i))));
    // Ready rows are fixed.
    let ready = seats(true, 0, [true, true, false, false]);
    assert!(!ready.may(&sk, Cell::Fleet(0)) && !ready.may(&sk, Cell::Team(1)) && ready.may(&sk, Cell::Team(2)));
    assert!(!seats(false, 1, [false, true, false, false]).may(&sk, Cell::Fleet(1)));
    // A map that fixes fleet types and teams leaves only the slot menu.
    let mut teams = lobby();
    teams.map_doc = crate::data::MapDoc::from_value(&serde_json::json!({"assemble": true, "alliance_change": false}));
    assert!(!host.may(&teams, Cell::Fleet(0)) && !host.may(&teams, Cell::Team(2)) && host.may(&teams, Cell::Player(2)));
}

#[test]
fn the_hosts_slot_menu_kicks_players_and_opens_closes_or_fills_the_other_rows() {
    let sk = lobby();
    let host = seats(true, 0, [false; 4]);
    assert_eq!(host.slot_menu(&sk, 1), [SlotAction::Kick]);
    assert_eq!(host.slot_menu(&sk, 2), [SlotAction::Open, SlotAction::Close, SlotAction::Computer]);
    assert_eq!(host.slot_menu(&sk, 3), [SlotAction::Open, SlotAction::Close, SlotAction::Computer]);
    assert!(host.slot_menu(&sk, 0).is_empty() && seats(false, 1, [false; 4]).slot_menu(&sk, 3).is_empty());

    let mut sk = lobby();
    assert!(sk.slot_action(3, SlotAction::Computer) && sk.slots[3].kind == Kind::Computer);
    assert!(sk.slot_action(2, SlotAction::Close) && sk.slots[2].kind == Kind::Closed);
    assert!(!sk.slot_action(1, SlotAction::Open), "a human's row is the network's (Kick)");
    assert!(!sk.slot_action(3, SlotAction::Kick));
    // A historical map: the host may open a computer's side for a player (a skirmish may not).
    let mut historical = bare_skirmish(false, 0);
    assert!(historical.choices(Cell::Player(1)).is_empty(), "a skirmish's historical computers are fixed");
    assert!(historical.slot_action(1, SlotAction::Open) && historical.slots[1].kind == Kind::Open);
}

#[test]
fn a_network_lobby_refuses_what_this_machine_may_not_change() {
    let sk = lobby();
    let host = seats(true, 0, [false; 4]);
    let joined = seats(false, 1, [false; 4]);
    for (n, fixed) in [Action::PickMap(0), Action::Historical(true), Action::VictoryLimit(1), Action::FleetSize(1), Action::Claim(2)].iter().enumerate() {
        assert!(!host.allows(&sk, fixed) && !joined.allows(&sk, fixed), "action {n}: set on Create Network Game");
    }
    assert!(host.allows(&sk, &Action::Choose(Cell::Team(1), Choice::Team(3))));
    assert!(!joined.allows(&sk, &Action::Choose(Cell::Team(1), Choice::Team(3))));
    assert!(joined.allows(&sk, &Action::AddShip) && joined.allows(&sk, &Action::PickFlag(4)));
    assert!(!seats(false, 1, [false, true, false, false]).allows(&sk, &Action::AddShip), "ready: the fleet is fixed");
    let mut unchosen = lobby();
    unchosen.slots[1].race = Race::Unchosen;
    assert!(!joined.allows(&unchosen, &Action::AutoAssign), "a joined machine assembles once it has a fleet type");
    assert!(joined.allows(&sk, &Action::Goto(Screen::Fleet)) && joined.allows(&sk, &Action::MapInfo(true)), "screens are not the lobby's");
}

#[test]
fn ready_needs_a_fleet_on_an_open_map_and_is_one_way() {
    let sk = lobby();
    assert_eq!(seats(false, 1, [false; 4]).ready_error(&sk), Some(READY_NO_FLEET), "row 1 has no ships");
    assert_eq!(seats(true, 0, [false; 4]).ready_error(&sk), None);
    assert!(seats(true, 0, [true, false, false, false]).ready_error(&sk).is_some(), "ready already");
    assert_eq!(seats(false, 1, [false; 4]).ready_error(&bare_skirmish(false, 0)), None, "a historical map's fleets are the map's");
}

#[test]
fn launch_waits_for_every_human_and_needs_two_players_and_an_opponent() {
    let mut sk = lobby();
    sk.slots[1].fleet = vec!["Ship_Pirate_Sloop".into()];
    let host = |ready: [bool; 4]| seats(true, 0, ready);
    assert_eq!(host([true, false, false, false]).launch_error(&sk), Some("Every player must be ready."));
    assert_eq!(host([true, true, false, false]).launch_error(&sk), None, "computers count as ready");
    let mut alone = sk.clone_rows();
    for s in alone.slots.iter_mut().skip(1) {
        s.kind = Kind::Closed;
    }
    assert_eq!(host([true; 4]).launch_error(&alone), Some("A network game needs at least two players."));
    let mut friends = sk.clone_rows();
    for s in &mut friends.slots {
        s.team = 0;
    }
    assert_eq!(host([true, true, false, false]).launch_error(&friends), Some("No opponent: put a player on another team."));
}

impl Skirmish {
    /// A copy of the rows for a variant (`Skirmish` is not `Clone`).
    fn clone_rows(&self) -> Skirmish {
        let mut sk = bare_skirmish(self.open(), 0);
        sk.slots = self.slots.clone();
        sk
    }
}

/// A joined machine's requests on a real free-for-all map: its fleet type, flag and fleet are let through; what it may not have
/// leaves the lobby as it was.
#[test]
#[ignore = "needs imported assets"]
fn a_joined_machines_request_changes_its_row_by_the_rules() {
    let lib = crate::testutil::lib();
    let mut sk = crate::menu::tests::skirmish("diablo_straight");
    sk.victory_limit = 1000;
    sk.choose(Cell::Player(1), Choice::Open);
    sk.slots[1].kind = Kind::Human;
    let joined = NetSeats { rows: vec![RowState::default(), RowState { remote: true, ready: false }], host: false, me: 1 };
    let mut want = SkirmishSetup::capture(&sk, &lib).unwrap().slots[1].clone();
    want.race = Race::Pirate;
    assert_eq!(sk.request_row(&joined, &want, &lib), Ok(true));
    assert_eq!(sk.slots[1].race, Race::Pirate);
    let hull = lib.classes[offered(&lib, Race::Pirate)[0]].name.clone();
    want.fleet = vec![crate::menu::ShipSetup { class: hull, guns: Default::default(), name: None, crew: vec![] }];
    want.flag = 3;
    assert_eq!(sk.request_row(&joined, &want, &lib), Ok(true));
    assert_eq!((sk.slots[1].fleet.len(), sk.slots[1].flag), (1, 3));
    let before = SkirmishSetup::capture(&sk, &lib);

    let navy = lib.classes[offered(&lib, Race::Navy)[0]].name.clone();
    let mut wrong_hull = want.clone();
    wrong_hull.fleet[0].class = navy;
    assert!(sk.request_row(&joined, &wrong_hull, &lib).is_err(), "a Navy hull in a Pirate fleet");
    let mut too_dear = want.clone();
    too_dear.fleet = vec![want.fleet[0].clone(); 5];
    sk.victory_limit = 50;
    assert!(sk.request_row(&joined, &too_dear, &lib).is_err(), "over the victory points");
    sk.victory_limit = 1000;
    let ready = NetSeats { rows: vec![RowState::default(), RowState { remote: true, ready: true }], host: false, me: 1 };
    let mut navy_now = want.clone();
    navy_now.race = Race::Navy;
    navy_now.fleet.clear();
    assert!(sk.request_row(&ready, &navy_now, &lib).is_err(), "a ready row is fixed");
    assert_eq!(SkirmishSetup::capture(&sk, &lib), before, "every refusal left the lobby as it was");
}

#[test]
fn each_machines_pull_downs_offer_only_what_it_may_pick() {
    let sk = lobby();
    let host = seats(true, 0, [false; 4]);
    let joined = seats(false, 1, [false; 4]);
    // The host's slot menu: a joined machine's row shows the name, then Kick; other rows their kind first.
    assert_eq!(host.choices(&sk, Cell::Player(1)), [Choice::Seated, Choice::Kick]);
    assert_eq!(host.choices(&sk, Cell::Player(2)), [Choice::Computer, Choice::Open, Choice::Close]);
    assert_eq!(host.choices(&sk, Cell::Player(3)), [Choice::Open, Choice::Close, Choice::Computer]);
    assert!(host.choices(&sk, Cell::Player(0)).is_empty(), "not its own row");
    // Fleet type and team: as the skirmish lobby offers them, where the rules let this machine change the cell.
    assert_eq!(host.choices(&sk, Cell::Team(1)), sk.choices(Cell::Team(1)));
    assert!(host.choices(&sk, Cell::Fleet(1)).is_empty(), "never a remote human's fleet type");
    assert_eq!(joined.choices(&sk, Cell::Fleet(1)), sk.choices(Cell::Fleet(1)));
    assert!((0..4).all(|i| joined.choices(&sk, Cell::Player(i)).is_empty() && joined.choices(&sk, Cell::Team(i)).is_empty()));
    // Ready: nothing of one's own row any more.
    assert!(seats(false, 1, [false, true, false, false]).choices(&sk, Cell::Fleet(1)).is_empty());
    // Kick and the name pick nothing in the lobby itself (the network sends the machine away).
    let mut picked = lobby();
    picked.choose(Cell::Player(1), Choice::Kick);
    picked.choose(Cell::Player(1), Choice::Seated);
    assert_eq!(picked.slots, lobby().slots);
}

#[test]
fn the_lobby_keeps_its_newest_notices() {
    let mut view = LobbyView::default();
    for i in 0..MAX_NOTICES + 5 {
        view.note(format!("line {i}"));
    }
    assert_eq!(view.notices.len(), MAX_NOTICES);
    assert_eq!(view.notices[0], "line 5");
    assert_eq!(view.notices.last().map(String::as_str), Some(&*format!("line {}", MAX_NOTICES + 4)));
}

#[test]
fn the_network_lobbys_buttons_follow_the_rules() {
    use crate::menu::{ButtonContext, RetailButton, retail_button};
    let mut sk = lobby();
    let press = |name: &str, sk: &Skirmish, seats: Option<&NetSeats>| {
        retail_button(Screen::Lobby, name, &ButtonContext { page: None, skirmish: sk, outcome: crate::scenario::Outcome::Playing, net: None, net_lobby: true, seats })
    };
    let enabled = |b: Option<RetailButton>| matches!(b, Some(RetailButton::Run(_)));
    // Before the host's lobby came, everything waits.
    for name in ["Open Next Screen Button", "Player Ready Button", "Open Ship Selection Screen", "Open Map Description Dialog Button"] {
        assert!(!enabled(press(name, &sk, None)), "{name}");
    }
    // The host: Launch only once every player is ready; I'm Ready until pressed.
    let host = seats(true, 0, [false; 4]);
    assert!(!enabled(press("Open Next Screen Button", &sk, Some(&host))));
    assert!(matches!(press("Player Ready Button", &sk, Some(&host)), Some(RetailButton::Run(Action::Ready))));
    assert!(enabled(press("Open Ship Selection Screen", &sk, Some(&host))));
    sk.slots[1].fleet = sk.slots[0].fleet.clone();
    sk.slots[1].race = sk.slots[0].race;
    let all_ready = seats(true, 0, [true, true, false, false]);
    assert_eq!(all_ready.launch_error(&sk), None);
    assert!(matches!(press("Open Next Screen Button", &sk, Some(&all_ready)), Some(RetailButton::Run(Action::Launch))));
    assert!(!enabled(press("Player Ready Button", &sk, Some(&all_ready))), "ready is one-way");
    assert!(!enabled(press("Open Ship Selection Screen", &sk, Some(&all_ready))), "a ready row's fleet is fixed");
    assert!(enabled(press("Open Map Description Dialog Button", &sk, Some(&all_ready))), "the host's Map Info stays");
    // A ready joined machine: Map Info greys too (the original).
    let joined_ready = seats(false, 1, [false, true, false, false]);
    assert!(!enabled(press("Open Map Description Dialog Button", &sk, Some(&joined_ready))));
    assert!(!enabled(press("Open Next Screen Button", &sk, Some(&joined_ready))), "Launch is the host's");
}

/// Playtest (v0.3): on a free-for-all map with a team list, the Open row a machine joins keeps the map file's team, here the host's.
/// Once both pressed I'm Ready nothing could move either of them (ready rows are fixed) and the launch waited for an opponent.
#[test]
fn a_machine_joining_a_free_for_all_map_gets_a_team_of_its_own() {
    let mut sk = lobby();
    sk.map_doc = crate::data::MapDoc::from_value(&serde_json::json!({"assemble": true, "alliance_change": true, "teams": [{"race": 0}, {"race": 1}]}));
    assert!(sk.free_teams());
    (sk.slots[1].kind, sk.slots[1].team) = (Kind::Open, 0);
    (sk.slots[2].kind, sk.slots[3].kind, sk.slots[3].team) = (Kind::Closed, Kind::Open, 0);
    // The machine takes row 1 (the lobby's rows come to the host's screen as a human row).
    sk.slots[1].kind = Kind::Human;
    sk.own_team(1);
    assert_ne!(sk.slots[1].team, sk.slots[0].team, "not on the host's team");
    sk.slots[1].fleet = vec!["Ship_Pirate_Sloop".into()];
    assert_eq!(seats(true, 0, [true, true, false, false]).launch_error(&sk), None);
    // A new computer on such a map takes a team of its own the same way; picking Computer again keeps it.
    sk.choose(Cell::Player(3), Choice::Computer);
    let team = sk.slots[3].team;
    assert!(![sk.slots[0].team, sk.slots[1].team].contains(&team), "computer on team {team}");
    sk.choose(Cell::Player(3), Choice::Computer);
    assert_eq!(sk.slots[3].team, team);
    // A row whose map team nobody else is on keeps it.
    sk.slots[1].team = 5;
    sk.own_team(1);
    assert_eq!(sk.slots[1].team, 5);
}
