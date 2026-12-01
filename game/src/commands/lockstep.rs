//! Lock-step timing (#369 phase 3 G). In a match (`Players::is_match`) a player's order runs `INPUT_DELAY` ticks after the tick it
//! was given for, and a tick runs only once every other player's turn for it has arrived: the orders that player gave for that tick,
//! possibly none. A machine sends one turn per tick it runs, so an empty turn ("no orders for tick T") keeps the others moving.
//!
//! The turns come from a `Peer`: the network one (`net::NetPeer`, `--host` / `--join`, #369 phase 4), or `FilePeer`
//! (`--replay <log> --lockstep N`), which hands out a recording's orders as turns, released late in bursts, so the tick has to wait. A
//! battle that waits must come out as the recording did (`tools/battle_check.py`, `two_humans`). A network peer also starts the match
//! (tick 0 waits for every machine's handshake, `Peer::begin`), ends it when a machine leaves (`Peer::gone`), and carries each machine's
//! state hashes (`Turn::sync`) for the desync check (`desync.rs`).
use super::{Clock, PlayerCommand, PlayerId, Players, Saved};
use bevy::prelude::*;
use std::collections::{BTreeMap, BTreeSet};

/// Ticks between the tick an order is given for and the tick it runs in a match. PROVISIONAL: 4 ticks (132 ms), the time a turn has
/// to reach the other machines before they need it; the original's delay is not read.
pub const INPUT_DELAY: u32 = 4;
/// Most orders in one turn (#369 section 7). A machine keeps its own to it (`exchange`); a turn from another machine with more ends
/// the match. PROVISIONAL: 32, where a person gives a few a second.
pub const MAX_ORDERS: usize = 32;
/// How far past this machine's next tick another machine's turn may be. A machine runs tick T only once it has this machine's turn
/// for T, sent when this machine ran T - `INPUT_DELAY`, and its own turn then is for T + `INPUT_DELAY`: an honest turn is at most
/// 2 x `INPUT_DELAY` ticks ahead. Two ticks of slack; a turn past it is a flood and ends the match.
pub const MAX_AHEAD: u32 = 2 * INPUT_DELAY + 2;

/// One player's orders for one tick.
#[derive(Clone, Debug, PartialEq)]
pub struct Turn {
    pub player: PlayerId,
    pub tick: u32,
    pub orders: Vec<Saved>,
    /// The sender's newest state hash not sent yet (`desync`): (tick, hash). Only a network peer sends them.
    pub sync: Option<(u32, u64)>,
}

/// Whether the match may start (`Peer::begin`).
#[derive(Clone, Debug, PartialEq)]
pub enum Begin {
    /// Not yet: a machine has not loaded, or its handshake is not done.
    Wait,
    /// Every machine is in: tick 0 may run.
    Go,
    /// This machine may not play this match; the reasons, readable.
    Refused(String),
}

/// Where the other players' turns come from, and where this machine's go.
pub trait Peer: Send + Sync + 'static {
    /// The turns that arrived since the last call; `tick` is the next tick this machine runs. Each player's turns arrive in tick order,
    /// one per tick, from tick `INPUT_DELAY` (the ticks before it have no turns: no order can be due then).
    fn receive(&mut self, tick: u32) -> Vec<Turn>;
    /// This machine's turn for a tick, to hand to the others.
    fn send(&mut self, turn: Turn);
    /// Called before tick 0, once this machine's battle has loaded, until it says `Go`: the handshake. The default starts at once.
    fn begin(&mut self, _world: &World) -> Begin {
        Begin::Go
    }
    /// Why the match cannot go on (another machine left), once that is known. The tick still runs the turns that arrived before.
    fn gone(&self) -> Option<String> {
        None
    }
    /// This machine leaves the match (`why`; `desync`: the tick whose state hashes differed): the others are told.
    fn leave(&mut self, _why: &str, _desync: Option<u32>) {}
    /// The tick of a desync another machine found, if that is why it left.
    fn desync(&self) -> Option<u32> {
        None
    }
    /// Whether the turns carry the machines' state hashes (a network match), so this machine compares them (`desync`).
    fn exchanges_hashes(&self) -> bool {
        false
    }
    /// Before the start: each seated player's name and whether that machine's battle has loaded (Waiting For Players); none when
    /// the peer does not know.
    fn waiting(&self) -> Option<Vec<(String, bool)>> {
        None
    }
}

/// Why a lock-step match stopped on this machine.
#[derive(Clone, Debug, PartialEq)]
pub enum Stop {
    /// The handshake refused this machine (exit code 2).
    Refused(String),
    /// Another machine left (exit code 4); with the tick and this machine's state then when it left on a desync (exit code 3).
    Left(String, Option<(u32, String)>),
}

/// How many of this machine's state hashes (and their snapshots) are kept for comparing with the others' (#369 phase 4).
const KEPT_SYNCS: usize = 8;

/// One machine's state hash that differs from this machine's for the same tick.
#[derive(Clone, Debug, PartialEq)]
pub struct Mismatch {
    pub tick: u32,
    pub player: PlayerId,
    pub theirs: u64,
    pub mine: u64,
    /// This machine's state at that tick (`desync::snapshot`).
    pub snapshot: String,
}

/// Orders given on this machine, waiting for their tick (in a match).
#[derive(Resource, Default)]
pub struct Scheduled(BTreeMap<u32, Vec<PlayerCommand>>);

/// The other players' turns in a lock-step match: which players' turns come from the peer, the first tick of each that has not
/// arrived yet, and the orders that have.
#[derive(Resource)]
pub struct Turns {
    peer: Box<dyn Peer>,
    /// The players whose turns come from the peer, and the first tick each has not sent yet.
    next: BTreeMap<PlayerId, u32>,
    orders: BTreeMap<u32, Vec<(PlayerId, Saved)>>,
    /// The peer said `Go`: tick 0 may run.
    started: bool,
    /// The remote players are the battle's other humans, learnt at the start (a network peer), not given up front.
    learn: bool,
    /// This machine's newest hash, for its next turn; its kept hashes with their snapshots; the others' hashes by tick.
    pending_sync: Option<(u32, u64)>,
    mine: BTreeMap<u32, (u64, String)>,
    theirs: BTreeMap<u32, Vec<(PlayerId, u64)>>,
}

impl Turns {
    /// Turns from `peer` for `remote`'s players.
    pub fn new(peer: impl Peer, remote: impl IntoIterator<Item = PlayerId>) -> Self {
        Turns {
            peer: Box::new(peer),
            next: remote.into_iter().map(|p| (p, INPUT_DELAY)).collect(),
            orders: BTreeMap::new(),
            started: false,
            learn: false,
            pending_sync: None,
            mine: BTreeMap::new(),
            theirs: BTreeMap::new(),
        }
    }
    /// Turns from a network peer: the remote players are every other human of the battle (`Players`), known once it has loaded.
    pub fn network(peer: impl Peer) -> Self {
        Turns { learn: true, ..Self::new(peer, []) }
    }
    /// Until tick 0 may run: who plays and whether each machine has loaded (`Peer::waiting`).
    pub fn waiting(&self) -> Option<Vec<(String, bool)>> {
        if self.started { None } else { self.peer.waiting() }
    }
    /// Whether the turns carry state hashes to compare (`Peer::exchanges_hashes`).
    pub fn exchanges_hashes(&self) -> bool {
        self.peer.exchanges_hashes()
    }
    /// This machine leaves the match (`Peer::leave`).
    pub fn leave(&mut self, why: &str, desync: Option<u32>) {
        self.peer.leave(why, desync);
    }
    /// This machine's state hash at the end of `tick` and its state then: sent with the next turn, kept to compare.
    pub fn record_sync(&mut self, tick: u32, hash: u64, snapshot: String) {
        self.pending_sync = Some((tick, hash));
        self.mine.insert(tick, (hash, snapshot));
        while self.mine.len() > KEPT_SYNCS {
            self.mine.pop_first();
        }
    }
    /// The first other machine's hash that differs from this machine's for the same tick. Hashes compared are forgotten; one for a
    /// tick older than every kept hash of this machine's cannot be compared and is dropped.
    pub fn mismatch(&mut self) -> Option<Mismatch> {
        let oldest = *self.mine.keys().next()?;
        self.theirs.retain(|&t, _| t >= oldest);
        let ticks: Vec<u32> = self.theirs.keys().copied().filter(|t| self.mine.contains_key(t)).collect();
        for tick in ticks {
            let (mine, snapshot) = &self.mine[&tick];
            for (player, theirs) in self.theirs.remove(&tick).unwrap_or_default() {
                if theirs != *mine {
                    return Some(Mismatch { tick, player, theirs, mine: *mine, snapshot: snapshot.clone() });
                }
            }
        }
        None
    }
    /// Before a tick: takes in the turns that arrived and says whether the tick may run, or why the match stopped. Tick 0 first waits for
    /// the peer's start (`Peer::begin`).
    pub fn poll(&mut self, world: &World, tick: u32) -> Result<bool, Stop> {
        if !self.started {
            match self.peer.begin(world) {
                Begin::Wait => return Ok(false),
                Begin::Refused(why) => return Err(Stop::Refused(why)),
                Begin::Go => {
                    self.started = true;
                    if self.learn {
                        let local = super::local_player(world);
                        let remote = super::humans(world).into_iter().map(|(p, _)| p).filter(|&p| p != local);
                        self.next = remote.map(|p| (p, INPUT_DELAY)).collect();
                        info!("lock-step: the match starts; players {:?} play on other machines", self.next.keys().map(|p| p.0).collect::<Vec<_>>());
                    }
                }
            }
        }
        self.take_in(tick);
        match self.peer.gone() {
            Some(why) if !self.ready(tick) => {
                let desync = self.peer.desync().and_then(|t| self.mine.get(&t).map(|(_, snapshot)| (t, snapshot.clone())));
                Err(Stop::Left(why, desync))
            }
            _ => Ok(self.ready(tick)),
        }
    }
    /// Whether the peer supplies `player`'s orders.
    pub fn remote(&self, player: PlayerId) -> bool {
        self.next.contains_key(&player)
    }
    /// Whether every remote player's turn for `tick` has arrived.
    pub fn ready(&self, tick: u32) -> bool {
        self.next.values().all(|&n| tick < n)
    }
    fn take_in(&mut self, tick: u32) {
        for turn in self.peer.receive(tick) {
            let Some(next) = self.next.get_mut(&turn.player) else { continue };
            // A turn out of order (a peer bug) is dropped on this machine; phase 4's desync check would then stop the match.
            if turn.tick != *next {
                warn!("lock-step: player {}'s turn for tick {} arrived when {} was due; dropped", turn.player.0, turn.tick, next);
                continue;
            }
            *next += 1;
            if let Some((t, hash)) = turn.sync {
                self.theirs.entry(t).or_default().push((turn.player, hash));
            }
            self.orders.entry(turn.tick).or_default().extend(turn.orders.into_iter().map(|o| (turn.player, o)));
        }
    }
}

/// Whether this pass of the fixed loop runs a tick (`gate`), and how many passes have waited since the game started.
#[derive(Resource)]
pub struct Gate {
    pub open: bool,
    waited: u32,
    /// The match stopped (`Stop`): the tick stays shut.
    stopped: bool,
}

impl Default for Gate {
    fn default() -> Self {
        Gate { open: true, waited: 0, stopped: false }
    }
}

/// Run condition of the battle's tick: false while a remote player's turn for it is missing.
pub fn open(gate: Option<Res<Gate>>) -> bool {
    gate.is_none_or(|g| g.open)
}

/// Before each pass of the fixed loop: takes in the turns that arrived and opens the tick only if every turn for it is here. A tick
/// that has to wait does not run at all (every battle stage is skipped, the tick count stands still); its game time is dropped and
/// counted (`Clock::skipped`), so a recording of the run keeps one frame's advance for the ticks it ran. The tick's clock (`Res<Time>`
/// in the tick, the fixed clock, which advanced on the waited passes too) is set back by the waited time, so the simulation's game time
/// counts only the ticks that ran: think timers and every other timer on it see the battle a run that never waited sees.
pub(super) fn gate(world: &mut World) {
    let (tick, active) = (world.resource::<Clock>().tick, world.resource::<Clock>().active);
    let open = if world.resource::<Gate>().stopped {
        false
    } else if active && world.contains_resource::<Turns>() {
        match world.resource_scope(|world, mut turns: Mut<Turns>| turns.poll(world, tick)) {
            Ok(open) => open,
            Err(stop) => {
                let code = match &stop {
                    Stop::Refused(why) => {
                        error!("the match cannot start: {why}");
                        2
                    }
                    Stop::Left(why, None) => {
                        error!("the match ends at tick {tick}: {why}");
                        4
                    }
                    Stop::Left(why, Some((at, snapshot))) => {
                        error!("desync at tick {at}, found by another machine; the match ends: {why}");
                        super::desync::write_snapshot(*at, snapshot, super::local_player(world));
                        3
                    }
                };
                world.resource_mut::<Gate>().stopped = true;
                if world.contains_resource::<super::net::MenuMatch>() {
                    // From the menus: Connection Lost, whose OK leaves the battle for the game list; ignored once the battle has ended
                    // (the original).
                    if world.get_resource::<crate::scenario::Outcome>().is_none_or(|o| *o == crate::scenario::Outcome::Playing) {
                        let why = match &stop {
                            Stop::Refused(why) | Stop::Left(why, _) => why.clone(),
                        };
                        world.get_resource_or_insert_with(super::net::NetDialog::default).show(super::net::DialogKind::ConnectionLost, &why);
                    }
                } else {
                    crate::exit::request(world, code);
                }
                false
            }
        }
    } else {
        true
    };
    let mut gate = world.resource_mut::<Gate>();
    gate.open = open;
    gate.waited += u32::from(!open);
    let waited = gate.waited;
    if !open && (waited == 1 || waited.is_multiple_of(1000)) {
        info!("lock-step: tick {tick} waits for a turn ({waited} waits so far)");
    }
    let mut clock = world.resource_mut::<Clock>();
    if !open && clock.active {
        clock.skipped += 1;
    }
    if open && waited > 0 {
        let fixed = world.resource::<Time<Fixed>>();
        let (delta, elapsed) = (fixed.delta(), fixed.elapsed().saturating_sub(crate::BATTLE_TICK * waited));
        let mut time = Time::<()>::default();
        time.advance_to(elapsed.saturating_sub(delta));
        time.advance_by(delta);
        *world.resource_mut::<Time>() = time;
    }
}

/// After the fixed loop: a frame whose passes all waited ran no tick, so messages written by one tick for a later one stay readable.
/// Bevy ages messages after every frame whose fixed loop ran, waited passes included: two waiting frames in a row would drop a hit
/// or a dock order before the tick that reads it, and the battle would differ from one that did not wait.
pub(super) fn hold_messages(clock: Res<Clock>, registry: Option<ResMut<bevy::ecs::message::MessageRegistry>>) {
    if clock.skipped > 0
        && clock.frame_ticks == 0
        && let Some(mut registry) = registry
    {
        registry.should_update = bevy::ecs::message::ShouldUpdateMessages::Waiting;
    }
}

/// The orders that run in tick `tick`, from this machine's `sent` ones (given since the last tick): in a match they wait
/// `INPUT_DELAY` ticks, and this machine's turn for that tick goes to the peer (empty or not); the other players' turns for `tick`
/// join them. Only orders the turn can carry run: at most `MAX_ORDERS`, each with a network form (`Saved::save`). Outside a match an order runs in the next tick, as before. Orders of a player whose turns come from the peer are not
/// this machine's to give and are dropped.
pub(super) fn exchange(world: &mut World, tick: u32, sent: Vec<PlayerCommand>) -> Vec<PlayerCommand> {
    let in_match = world.get_resource::<Players>().is_some_and(Players::is_match);
    if !in_match {
        return sent;
    }
    let remote: BTreeSet<PlayerId> = world.get_resource::<Turns>().map(|t| t.next.keys().copied().collect()).unwrap_or_default();
    let mut mine: Vec<_> = sent.into_iter().filter(|c| !remote.contains(&c.player)).collect();
    if mine.len() > MAX_ORDERS {
        // Before they are scheduled or sent: every machine runs the same ones.
        warn!("lock-step: {} orders for one tick; the {} after the first {MAX_ORDERS} are dropped", mine.len(), mine.len() - MAX_ORDERS);
        mine.truncate(MAX_ORDERS);
    }
    // An order with no network form (it names an object without a `NetId`) would run here and nowhere else: a desync. It is
    // dropped here too (#369 phase 4 G).
    mine.retain(|c| match Saved::save(world, &c.kind) {
        Ok(_) => true,
        Err(why) => {
            warn!("lock-step: an order of player {} has no network form ({why}); dropped: {:?}", c.player.0, c.kind);
            false
        }
    });
    let due = tick + INPUT_DELAY;
    if world.contains_resource::<Turns>() {
        let local = world.resource::<Players>().local;
        let orders = mine.iter().filter_map(|c| Saved::save(world, &c.kind).ok()).collect();
        let mut turns = world.resource_mut::<Turns>();
        let sync = turns.pending_sync.take();
        turns.peer.send(Turn { player: local, tick: due, orders, sync });
    }
    let mut scheduled = world.get_resource_or_init::<Scheduled>();
    scheduled.0.entry(due).or_default().extend(mine);
    let mut todo = scheduled.0.remove(&tick).unwrap_or_default();
    let theirs = world.get_resource_mut::<Turns>().and_then(|mut t| t.orders.remove(&tick)).unwrap_or_default();
    for (player, saved) in theirs {
        match saved.load(world) {
            Some(kind) => todo.push(PlayerCommand { player, kind }),
            None => warn!("lock-step: player {}'s order for tick {tick} names an object this battle does not have: {saved:?}", player.0),
        }
    }
    todo
}

/// When the app stops (the battle report's exit, a closed window, a desync): the other machines of a match are told.
pub(super) fn leave_on_exit(mut exits: MessageReader<AppExit>, turns: Option<ResMut<Turns>>, mut left: Local<bool>) {
    if let Some(exit) = exits.read().last()
        && let Some(mut turns) = turns
        && !std::mem::replace(&mut *left, true)
    {
        let why = match exit {
            AppExit::Success => "it left the match",
            AppExit::Error(_) => "it stopped",
        };
        turns.leave(why, None);
    }
}

/// A new battle: no order of this machine is waiting. (A lock-step match is one battle: it has no restart, so the turns stay.)
pub(super) fn reset(world: &mut World) {
    world.remove_resource::<Scheduled>();
}

/// `--lockstep N` with `--replay <log>`: the recording's orders, each player's as one turn per tick, released in bursts: every `burst`
/// passes of the fixed loop (0: all at once) the turns up to `burst / 2` ticks ahead of the next tick to run arrive, so a burst runs
/// out before the next and the tick waits about half the time. Players the recording has no orders for still send their empty turns.
pub struct FilePeer {
    orders: BTreeMap<u32, Vec<(PlayerId, Saved)>>,
    players: Vec<PlayerId>,
    burst: u32,
    calls: u32,
    /// The first tick whose turns have not been handed out.
    sent: u32,
}

impl FilePeer {
    /// The orders of `players` from a recording's `(tick, player, order)` list.
    pub fn new(recorded: impl IntoIterator<Item = (u32, PlayerId, Saved)>, players: Vec<PlayerId>, burst: u32) -> Self {
        let mut orders: BTreeMap<u32, Vec<(PlayerId, Saved)>> = BTreeMap::new();
        for (tick, player, order) in recorded {
            if players.contains(&player) {
                orders.entry(tick).or_default().push((player, order));
            }
        }
        FilePeer { orders, players, burst, calls: 0, sent: INPUT_DELAY }
    }
}

impl Peer for FilePeer {
    fn receive(&mut self, tick: u32) -> Vec<Turn> {
        self.calls += 1;
        let upto = match self.burst {
            0 => tick + 1000,
            b if self.calls.is_multiple_of(b) => tick + (b / 2).max(1),
            _ => return vec![],
        };
        let mut turns = vec![];
        while self.sent < upto {
            let t = self.sent;
            let mut theirs = self.orders.remove(&t).unwrap_or_default();
            for &p in &self.players {
                let orders = theirs.extract_if(.., |(q, _)| *q == p).map(|(_, o)| o).collect();
                turns.push(Turn { player: p, tick: t, orders, sync: None });
            }
            self.sent += 1;
        }
        turns
    }
    fn send(&mut self, _turn: Turn) {}
}

#[cfg(test)]
mod tests;
