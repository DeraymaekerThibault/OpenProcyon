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
    peer.inbox.lock().unwrap().push(Turn { player: PlayerId(0), tick: INPUT_DELAY, orders: vec![full] });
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
    assert_eq!(turns[2], Turn { player: PlayerId(0), tick: 6, orders: vec![o(2)] }, "burst 0: everything at once");
}
