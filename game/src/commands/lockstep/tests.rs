use super::*;
use crate::EngineOrder;
use crate::commands::tests::{a_match, battle, fleet, frame, loaded, order, send};
use crate::commands::{Engine, Kind, Outbox};
use std::sync::{Arc, Mutex};

/// A peer a test drives: the turns it is handed to deliver, and the turns this machine sent.
#[derive(Clone, Default)]
struct TestPeer {
    inbox: Arc<Mutex<Vec<Turn>>>,
    sent: Arc<Mutex<Vec<Turn>>>,
}

impl Peer for TestPeer {
    fn receive(&mut self, _tick: u32) -> Vec<Turn> {
        std::mem::take(&mut *self.inbox.lock().unwrap())
    }
    fn send(&mut self, turn: Turn) {
        self.sent.lock().unwrap().push(turn);
    }
}

#[derive(Resource, Default)]
struct Seen(Vec<std::time::Duration>);

fn tick(app: &App) -> u32 {
    app.world().resource::<Clock>().tick
}

/// One 33 ms frame: one pass of the fixed loop.
fn step(app: &mut App) {
    frame(app, 33);
}

#[test]
fn in_a_match_an_order_runs_input_delay_ticks_after_the_tick_it_was_given_for() {
    let mut app = battle();
    let (me, ..) = fleet(&mut app);
    app.insert_resource(a_match());
    loaded(&mut app);
    send(&mut app, Kind::Engine { ship: me, engine: Engine::To(EngineOrder::Full) });
    step(&mut app);
    assert_eq!(tick(&app), 1, "tick 0 ran; the order was given for it");
    for _ in 1..INPUT_DELAY {
        step(&mut app);
        assert_eq!(order(&app, me), EngineOrder::Stop, "waiting: tick {}", tick(&app) - 1);
    }
    step(&mut app);
    assert_eq!(order(&app, me), EngineOrder::Full, "runs in tick {INPUT_DELAY}");
}

#[test]
fn outside_a_match_an_order_still_runs_in_the_next_tick() {
    let mut app = battle();
    let (me, ..) = fleet(&mut app);
    loaded(&mut app);
    send(&mut app, Kind::Engine { ship: me, engine: Engine::To(EngineOrder::Full) });
    step(&mut app);
    assert_eq!(order(&app, me), EngineOrder::Full);
}

/// The tick waits for a missing turn: it does not run at all (the tick count stands still, the frame records no tick and drops the
/// waited time), and once the turn arrives the tick runs with the other player's orders in it. This machine sends one turn per tick
/// it runs, each `INPUT_DELAY` ahead, empty or not.
#[test]
fn a_tick_waits_for_every_other_players_turn_and_runs_its_orders() {
    let mut app = battle();
    let (me, ..) = fleet(&mut app);
    let mut players = a_match();
    players.local = PlayerId(1);
    app.insert_resource(players);
    let peer = TestPeer::default();
    app.insert_resource(Turns::new(peer.clone(), [PlayerId(0)]));
    // The game time each tick sees.
    app.init_resource::<Seen>().add_systems(FixedUpdate, (|time: Res<Time>, mut seen: ResMut<Seen>| seen.0.push(time.elapsed())).in_set(crate::BattleSet::Tick));
    loaded(&mut app);
    for _ in 0..INPUT_DELAY {
        step(&mut app);
    }
    assert_eq!(tick(&app), INPUT_DELAY, "no turn is due before tick {INPUT_DELAY}");
    step(&mut app);
    step(&mut app);
    assert_eq!(tick(&app), INPUT_DELAY, "player 0's turn for tick {INPUT_DELAY} is missing: the tick waits");
    assert_eq!(app.world().resource::<Clock>().skipped, 1, "this frame's pass waited");
    let full = Saved::save(app.world(), &Kind::Engine { ship: me, engine: Engine::To(EngineOrder::Full) }).unwrap();
    peer.inbox.lock().unwrap().push(Turn { player: PlayerId(0), tick: INPUT_DELAY, orders: vec![full], sync: None });
    step(&mut app);
    assert_eq!(tick(&app), INPUT_DELAY + 1, "the turn arrived: the tick ran");
    assert_eq!(order(&app, me), EngineOrder::Full, "with player 0's order in it");
    let tick_time = |n: u32| crate::BATTLE_TICK * n;
    assert_eq!(app.world().resource::<Seen>().0.last(), Some(&tick_time(INPUT_DELAY + 1)), "its game time leaves out the waited passes");
    let sent: Vec<u32> = peer.sent.lock().unwrap().iter().map(|t| t.tick).collect();
    assert_eq!(sent, (INPUT_DELAY..=2 * INPUT_DELAY).collect::<Vec<_>>(), "one turn per tick run, each INPUT_DELAY ahead");
    assert!(peer.sent.lock().unwrap().iter().all(|t| t.player == PlayerId(1) && t.orders.is_empty()));
}

/// An order of a player whose turns come from the peer is not this machine's to give: it is dropped, not run twice.
#[test]
fn a_remote_players_order_given_here_is_dropped() {
    let mut app = battle();
    let (me, ..) = fleet(&mut app);
    let mut players = a_match();
    players.local = PlayerId(1);
    app.insert_resource(players);
    app.insert_resource(Turns::new(FilePeer::new([], vec![PlayerId(0)], 0), [PlayerId(0)]));
    loaded(&mut app);
    app.world_mut().resource_mut::<Outbox>().0.push(PlayerCommand { player: PlayerId(0), kind: Kind::Engine { ship: me, engine: Engine::To(EngineOrder::Full) } });
    for _ in 0..=INPUT_DELAY {
        step(&mut app);
    }
    assert_eq!(order(&app, me), EngineOrder::Stop);
}

#[test]
fn a_file_peer_hands_out_one_turn_per_tick_per_player_in_bursts() {
    let o = |n: u32| Saved::Alliance { with: PlayerId(n as u8) };
    let mut peer = FilePeer::new([(5, PlayerId(0), o(1)), (5, PlayerId(1), o(0)), (6, PlayerId(0), o(2))], vec![PlayerId(0), PlayerId(1)], 4);
    assert!(peer.receive(4).is_empty() && peer.receive(4).is_empty() && peer.receive(4).is_empty(), "between bursts: nothing");
    let burst = peer.receive(4);
    let ticks: Vec<(u32, u8, usize)> = burst.iter().map(|t| (t.tick, t.player.0, t.orders.len())).collect();
    assert_eq!(ticks, [(4, 0, 0), (4, 1, 0), (5, 0, 1), (5, 1, 1)], "every 4 passes the turns up to 2 ticks ahead, each player's");
    let mut all = FilePeer::new([(6, PlayerId(0), o(2))], vec![PlayerId(0)], 0);
    let turns = all.receive(0);
    assert_eq!(turns[2], Turn { player: PlayerId(0), tick: 6, orders: vec![o(2)], sync: None }, "burst 0: everything at once");
}

/// A peer that starts when told, can be gone, and exchanges hashes: a network peer without the network.
#[derive(Clone, Default)]
struct NetLike {
    turns: TestPeer,
    go: Arc<Mutex<bool>>,
    gone: Arc<Mutex<Option<String>>>,
    handovers: Arc<Mutex<Vec<(PlayerId, u32, String)>>>,
}

impl Peer for NetLike {
    fn receive(&mut self, tick: u32) -> Vec<Turn> {
        self.turns.receive(tick)
    }
    fn send(&mut self, turn: Turn) {
        self.turns.send(turn);
    }
    fn begin(&mut self, _world: &World) -> Begin {
        if *self.go.lock().unwrap() { Begin::Go } else { Begin::Wait }
    }
    fn gone(&self) -> Option<String> {
        self.gone.lock().unwrap().clone()
    }
    fn exchanges_hashes(&self) -> bool {
        true
    }
    fn handovers(&mut self) -> Vec<(PlayerId, u32, String)> {
        std::mem::take(&mut *self.handovers.lock().unwrap())
    }
}

fn exits(app: &App) -> Vec<AppExit> {
    let msgs = app.world().resource::<Messages<AppExit>>();
    msgs.iter_current_update_messages().cloned().collect()
}

/// #369 phase 4: tick 0 waits for the peer's start (every machine loaded, the handshake done); a network peer learns the remote players
/// from the battle's humans then.
#[test]
fn tick_0_waits_for_the_match_to_start_and_the_other_humans_become_the_remote_players() {
    let mut app = battle();
    fleet(&mut app);
    app.insert_resource(a_match());
    let peer = NetLike::default();
    app.insert_resource(Turns::network(peer.clone()));
    loaded(&mut app);
    for _ in 0..5 {
        step(&mut app);
    }
    assert_eq!(tick(&app), 0, "no tick before the start");
    *peer.go.lock().unwrap() = true;
    step(&mut app);
    assert_eq!(tick(&app), 1, "started");
    assert!(app.world().resource::<Turns>().remote(PlayerId(1)) && !app.world().resource::<Turns>().remote(PlayerId(0)));
}

/// A machine that left ends the match only once the turns it sent have run out: the tick that waits for it stops the battle (exit 4).
#[test]
fn a_peer_that_left_stops_the_match_where_its_turns_run_out() {
    let mut app = battle();
    fleet(&mut app);
    app.insert_resource(a_match());
    let peer = NetLike { go: Arc::new(Mutex::new(true)), ..default() };
    app.insert_resource(Turns::network(peer.clone()));
    loaded(&mut app);
    let empty = |t: u32| Turn { player: PlayerId(1), tick: t, orders: vec![], sync: None };
    peer.turns.inbox.lock().unwrap().extend([empty(INPUT_DELAY), empty(INPUT_DELAY + 1)]);
    *peer.gone.lock().unwrap() = Some("player 1 left (it left the match)".into());
    for _ in 0..INPUT_DELAY + 2 {
        step(&mut app);
        assert!(exits(&app).is_empty(), "tick {} has its turns", tick(&app));
    }
    step(&mut app);
    assert_eq!(tick(&app), INPUT_DELAY + 2, "the tick without a turn does not run");
    assert_eq!(exits(&app), [crate::exit::app_exit(4)]);
}

/// The desync check of a network match: this machine's hash goes out with its next turn, and another machine's hash for a tick this
/// machine hashed differently is a mismatch, whichever arrives first.
#[test]
fn hashes_go_out_with_the_next_turn_and_a_different_one_is_a_mismatch() {
    let peer = NetLike::default();
    let mut turns = Turns::new(peer.clone(), [PlayerId(1)]);
    turns.take_in(0);
    turns.record_sync(0, 11, 5, "snapshot 0".into());
    assert_eq!(turns.pending_sync, Some((0, 11, 5)));
    let theirs = |tick: u32, sync| Turn { player: PlayerId(1), tick, orders: vec![], sync: Some(sync) };
    peer.turns.inbox.lock().unwrap().push(theirs(INPUT_DELAY, (0, 11, 5)));
    turns.take_in(0);
    assert_eq!(turns.mismatch(), None, "the same hashes");
    peer.turns.inbox.lock().unwrap().push(theirs(INPUT_DELAY + 1, (30, 99, 6)));
    turns.take_in(0);
    assert_eq!(turns.mismatch(), None, "this machine has not hashed tick 30 yet");
    turns.record_sync(30, 12, 6, "snapshot 30".into());
    let m = turns.mismatch().expect("tick 30 differs");
    assert_eq!((m.tick, m.player, m.theirs, m.mine, m.orders_differ, m.snapshot.as_str()), (30, PlayerId(1), 99, 12, false, "snapshot 30"), "same orders: the simulation");
    assert_eq!(turns.mismatch(), None, "reported once");
    // #750 O: different orders are a mismatch too, and say so (how turns reached the machines), even with equal state hashes.
    peer.turns.inbox.lock().unwrap().push(theirs(INPUT_DELAY + 2, (60, 13, 8)));
    turns.take_in(0);
    turns.record_sync(60, 13, 7, "snapshot 60".into());
    assert!(turns.mismatch().is_some_and(|m| m.orders_differ && m.theirs == m.mine));
}

/// More orders in one tick than a turn may carry (`MAX_ORDERS`): this machine keeps the first ones, before it schedules or sends them,
/// so the others never drop it for that and every machine runs the same orders.
#[test]
fn this_machine_keeps_its_own_orders_for_one_tick_to_the_limit() {
    let mut app = battle();
    fleet(&mut app);
    app.insert_resource(a_match());
    let peer = TestPeer::default();
    app.insert_resource(Turns::new(peer.clone(), [PlayerId(1)]));
    loaded(&mut app);
    for _ in 0..MAX_ORDERS + 8 {
        app.world_mut().resource_mut::<Outbox>().0.push(PlayerCommand { player: PlayerId(0), kind: Kind::CeaseFire });
    }
    step(&mut app);
    let sent = peer.sent.lock().unwrap();
    assert_eq!(sent[0].orders.len(), MAX_ORDERS, "the turn carries the first {MAX_ORDERS}");
    let scheduled = app.world().resource::<Scheduled>().0.get(&INPUT_DELAY).map_or(0, Vec::len);
    assert_eq!(scheduled, MAX_ORDERS, "and this machine runs the same ones");
}

/// In a match, an order naming an object without a `NetId` cannot go into the turn, so it does not run here either: otherwise this
/// machine alone would run it (#369 phase 4 G). Outside a match it still runs.
#[test]
fn an_order_without_a_network_form_runs_on_no_machine() {
    let mut app = battle();
    let (me, ..) = fleet(&mut app);
    let nameless = app.world_mut().spawn(Transform::default()).id();
    app.insert_resource(a_match());
    let peer = TestPeer::default();
    app.insert_resource(Turns::new(peer.clone(), [PlayerId(1)]));
    loaded(&mut app);
    let tow = Kind::Tow { ship: me, towee: Some(nameless) };
    assert!(Saved::save(app.world(), &tow).is_err(), "the towee has no NetId");
    send(&mut app, tow);
    send(&mut app, Kind::Engine { ship: me, engine: Engine::To(EngineOrder::Full) });
    step(&mut app);
    assert_eq!(peer.sent.lock().unwrap()[0].orders.len(), 1, "only the engine order goes out");
    let scheduled = app.world().resource::<Scheduled>().0.get(&INPUT_DELAY).map_or(0, Vec::len);
    assert_eq!(scheduled, 1, "and only it runs here");
}

/// A match started from the menus (#750 phase 4 K): when it stops, Connection Lost shows and the program goes on; once the battle
/// has ended the stop is ignored (the original); leaving the battle drops the match, so a later battle plays alone.
#[test]
fn a_menu_match_that_stops_shows_connection_lost_and_leaving_the_battle_ends_the_match() {
    use crate::commands::net::{DialogKind, MenuMatch, NetDialog};
    let lost = |outcome: crate::scenario::Outcome| {
        let mut app = battle();
        fleet(&mut app);
        app.insert_resource(a_match());
        app.insert_resource(MenuMatch);
        app.insert_resource(outcome);
        app.init_resource::<NetDialog>();
        let peer = NetLike { go: Arc::new(Mutex::new(true)), ..default() };
        app.insert_resource(Turns::network(peer.clone()));
        loaded(&mut app);
        *peer.gone.lock().unwrap() = Some("player 1 left (it closed the connection)".into());
        for _ in 0..INPUT_DELAY + 2 {
            step(&mut app);
        }
        assert!(exits(&app).is_empty(), "a menu match does not end the program");
        app
    };
    let mut app = lost(crate::scenario::Outcome::Playing);
    assert_eq!(app.world().resource::<NetDialog>().0, Some((DialogKind::ConnectionLost, vec!["player 1 left (it closed the connection)".to_string()])));
    let app2 = lost(crate::scenario::Outcome::Victory);
    assert_eq!(app2.world().resource::<NetDialog>().0, None, "ignored during the end of the battle");
    // Leaving the battle: no lock-step, no menu match, the gate open again.
    crate::commands::net::end_match(app.world_mut());
    assert!(!app.world().contains_resource::<Turns>() && !app.world().contains_resource::<MenuMatch>());
    assert!(!app.world().resource::<Gate>().stopped);
}

/// #750 N: a network match started from the menus after another battle of the run still hashes its state, and another machine's
/// different hash stops it with Connection Lost, not by ending the program.
#[test]
fn a_menu_match_after_another_battle_still_finds_a_desync_and_says_so() {
    use crate::commands::net::{DialogKind, MenuMatch, NetDialog};
    let mut app = battle();
    fleet(&mut app);
    app.insert_resource(a_match());
    app.insert_resource(MenuMatch);
    app.insert_resource(crate::scenario::Outcome::Playing);
    app.init_resource::<NetDialog>();
    app.world_mut().resource_mut::<Clock>().battle = 1;
    let peer = NetLike { go: Arc::new(Mutex::new(true)), ..default() };
    app.insert_resource(Turns::network(peer.clone()));
    loaded(&mut app);
    let theirs = |t: u32, sync| Turn { player: PlayerId(1), tick: t, orders: vec![], sync };
    peer.turns.inbox.lock().unwrap().extend((INPUT_DELAY..INPUT_DELAY + 4).map(|t| theirs(t, (t == INPUT_DELAY).then_some((0, 1, 0)))));
    for _ in 0..INPUT_DELAY + 2 {
        step(&mut app);
    }
    let _ = std::fs::remove_file("desync-0-p0.csv");
    assert!(app.world().resource::<Turns>().desynced, "this machine hashed tick 0 and compared it");
    let shown = app.world().resource::<NetDialog>().0.clone();
    assert!(shown.as_ref().is_some_and(|(kind, why)| *kind == DialogKind::ConnectionLost && why.iter().any(|l| l.contains("desync at tick 0"))), "{shown:?}");
    assert!(exits(&app).is_empty(), "a menu match does not end the program");
    assert!(app.world().resource::<Gate>().stopped, "the battle stops");
}

/// #750 phase 5 L: a player whose machine left is handed to the computer from the tick the host names. The ticks before it still wait
/// for that player's turns; from it on nobody waits, the player is no longer human and its command ship loses its mark, and the
/// match goes on (no exit) even with one human left.
#[test]
fn a_player_whose_machine_left_is_the_computers_from_the_tick_the_host_names() {
    let mut app = battle();
    fleet(&mut app);
    let enemy_command = app.world_mut().spawn((crate::Ship::new(0, crate::Side::Enemy), crate::scenario::SpawnIndex(3), crate::commands::Commander(PlayerId(1)))).id();
    app.insert_resource(a_match());
    let peer = NetLike { go: Arc::new(Mutex::new(true)), ..default() };
    app.insert_resource(Turns::network(peer.clone()));
    loaded(&mut app);
    let empty = |t: u32| Turn { player: PlayerId(1), tick: t, orders: vec![], sync: None };
    let from = INPUT_DELAY + 2;
    // The handover comes first; the leaver's last turn (for `from - 1`) is still on its way.
    peer.handovers.lock().unwrap().push((PlayerId(1), from, "Bob".into()));
    peer.turns.inbox.lock().unwrap().push(empty(INPUT_DELAY));
    for _ in 0..INPUT_DELAY + 3 {
        step(&mut app);
    }
    assert_eq!(tick(&app), INPUT_DELAY + 1, "tick {} waits for the leaver's last turn", INPUT_DELAY + 1);
    assert!(app.world().resource::<Turns>().remote(PlayerId(1)));
    peer.turns.inbox.lock().unwrap().push(empty(INPUT_DELAY + 1));
    step(&mut app);
    assert!(!app.world().resource::<Turns>().remote(PlayerId(1)), "no more turns are waited for");
    assert!(app.world().resource::<Players>().list[&PlayerId(1)].human, "still human until its tick");
    // Until then the player is neither remote nor this machine's: an order given here for it is not this machine's to send (it would
    // run under this machine's player on the others: the desync this guards against).
    let ordered = Kind::Engine { ship: enemy_command, engine: Engine::To(crate::EngineOrder::Full) };
    app.world_mut().resource_mut::<Outbox>().0.push(PlayerCommand { player: PlayerId(1), kind: ordered });
    step(&mut app);
    assert!(peer.turns.sent.lock().unwrap().iter().all(|t| t.orders.is_empty()), "no order of player 1 goes out");
    for _ in 0..2 {
        step(&mut app);
    }
    assert!(tick(&app) > from, "the match goes on");
    assert!(!app.world().resource::<Players>().list[&PlayerId(1)].human, "the computer's from its tick");
    assert!(app.world().get::<crate::commands::Commander>(enemy_command).is_none(), "its command ship is a computer captain's");
    assert_eq!(app.world().resource::<crate::commands::net::BattleNotice>().text.as_deref(), Some("Connection lost with Bob."));
    assert!(exits(&app).is_empty());
    // #750 N: still a match with one human left, so this machine gets no pause, speed, restart or difficulty factor mid-battle.
    assert!(app.world().resource::<Players>().is_match(), "a match stays a match");
}

/// #750 phase 5 L: in a network match a tick's game time is its tick count, whatever this machine spent before the first tick (its
/// own loading, waiting for the others to load, frames of another length): every machine reads the same clock in the same tick.
#[test]
fn a_network_ticks_clock_is_its_tick_count_on_every_machine() {
    let clock_after = |early_frames: u32| {
        let mut app = battle();
        fleet(&mut app);
        app.insert_resource(a_match());
        let peer = NetLike::default();
        app.insert_resource(Turns::network(peer.clone()));
        app.init_resource::<Seen>().add_systems(FixedUpdate, (|time: Res<Time>, mut seen: ResMut<Seen>| seen.0.push(time.elapsed())).in_set(crate::BattleSet::Tick));
        // Frames before the battle has loaded, then waiting for the others.
        for _ in 0..early_frames {
            frame(&mut app, 50);
        }
        loaded(&mut app);
        for _ in 0..early_frames {
            frame(&mut app, 50);
        }
        *peer.go.lock().unwrap() = true;
        let empty = |t: u32| Turn { player: PlayerId(1), tick: t, orders: vec![], sync: None };
        peer.turns.inbox.lock().unwrap().extend((INPUT_DELAY..INPUT_DELAY + 4).map(empty));
        for _ in 0..INPUT_DELAY + 4 {
            step(&mut app);
        }
        (tick(&app), app.world().resource::<Seen>().0.clone())
    };
    let (quick, slow) = (clock_after(1), clock_after(37));
    assert_eq!(quick.0, slow.0);
    assert_eq!(quick.1, slow.1, "the same clock in every tick");
    assert_eq!(quick.1.last(), Some(&(crate::BATTLE_TICK * quick.0)), "tick n ends at n ticks");
}

/// #750 O: in a match, an order with a point every machine would drop (not finite, or beyond `MAX_COORD`) is dropped before it is
/// scheduled or sent: a non-finite number has no JSON form, and the other machines would read the turn as broken.
#[test]
fn an_order_with_a_point_no_machine_takes_is_neither_sent_nor_scheduled() {
    let mut app = battle();
    let (me, ..) = fleet(&mut app);
    app.insert_resource(a_match());
    let peer = TestPeer::default();
    app.insert_resource(Turns::new(peer.clone(), [PlayerId(1)]));
    loaded(&mut app);
    send(&mut app, Kind::Move { ship: me, to: Vec3::new(f32::NAN, 0.0, 0.0), append: false });
    send(&mut app, Kind::Move { ship: me, to: Vec3::splat(2.0 * crate::commands::MAX_COORD), append: false });
    send(&mut app, Kind::Engine { ship: me, engine: Engine::To(EngineOrder::Full) });
    step(&mut app);
    assert_eq!(peer.sent.lock().unwrap()[0].orders.len(), 1, "only the engine order goes out");
    let scheduled = app.world().resource::<Scheduled>().0.get(&INPUT_DELAY).map_or(0, Vec::len);
    assert_eq!(scheduled, 1, "and only it runs here");
    assert!(serde_json::to_string(&peer.sent.lock().unwrap()[0].orders).is_ok());
}

/// #833: a machine that leaves once the battle is decided is handed to the computer without a "Connection lost" line: the others are on
/// the end line or the Game Summary (the first internet match showed it there, and it then seemed to stay on the menus).
#[test]
fn a_player_who_leaves_a_decided_battle_brings_no_notice() {
    let mut world = World::new();
    let human = |owner| crate::commands::Player { owner, side: crate::Side::Player, human: true };
    let list = [(PlayerId(0), human(crate::names::Owner::default())), (PlayerId(1), human(crate::names::Owner::default()))].into();
    world.insert_resource(Players { list, local: PlayerId(0), ..Default::default() });
    world.insert_resource(crate::scenario::Outcome::Defeat);
    hand_to_computer(&mut world, 10, PlayerId(1), "Bob");
    assert!(!world.resource::<Players>().list[&PlayerId(1)].human, "the computer plays it all the same");
    assert_eq!(world.get_resource::<crate::commands::net::BattleNotice>().and_then(|n| n.text.clone()), None);
    world.insert_resource(crate::scenario::Outcome::Playing);
    world.resource_mut::<Players>().list.get_mut(&PlayerId(1)).unwrap().human = true;
    hand_to_computer(&mut world, 11, PlayerId(1), "Bob");
    assert_eq!(world.resource::<crate::commands::net::BattleNotice>().text.as_deref(), Some("Connection lost with Bob."), "while it is played");
}
