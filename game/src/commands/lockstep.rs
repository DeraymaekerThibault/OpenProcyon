//! Lock-step timing (#369 phase 3 G). In a match (`Players::is_match`) a player's order runs `INPUT_DELAY` ticks after the tick it
//! was given for, and a tick runs only once every other player's turn for it has arrived: the orders that player gave for that tick,
//! possibly none. A machine sends one turn per tick it runs, so an empty turn ("no orders for tick T") keeps the others moving.
//!
//! The turns come from a `Peer`. Phase 4 adds the network one; here `FilePeer` (`--replay <log> --lockstep N`) hands out a recording's
//! orders as turns, released late in bursts, so the tick has to wait. A battle that waits must come out as the recording did
//! (`tools/battle_check.py`, `two_humans`).
use super::{Clock, PlayerCommand, PlayerId, Players, Saved};
use bevy::prelude::*;
use std::collections::{BTreeMap, BTreeSet};

/// Ticks between the tick an order is given for and the tick it runs in a match. PROVISIONAL: 4 ticks (132 ms), the time a turn has
/// to reach the other machines before they need it; the original's delay is not read.
pub const INPUT_DELAY: u32 = 4;

/// One player's orders for one tick.
#[derive(Clone, Debug, PartialEq)]
pub struct Turn {
    pub player: PlayerId,
    pub tick: u32,
    pub orders: Vec<Saved>,
}

/// Where the other players' turns come from, and where this machine's go.
pub trait Peer: Send + Sync + 'static {
    /// The turns that arrived since the last call; `tick` is the next tick this machine runs. Each player's turns arrive in tick order,
    /// one per tick, from tick `INPUT_DELAY` (the ticks before it have no turns: no order can be due then).
    fn receive(&mut self, tick: u32) -> Vec<Turn>;
    /// This machine's turn for a tick, to hand to the others.
    fn send(&mut self, turn: Turn);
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
}

impl Turns {
    /// Turns from `peer` for `remote`'s players.
    pub fn new(peer: impl Peer, remote: impl IntoIterator<Item = PlayerId>) -> Self {
        Turns { peer: Box::new(peer), next: remote.into_iter().map(|p| (p, INPUT_DELAY)).collect(), orders: BTreeMap::new() }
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
            self.orders.entry(turn.tick).or_default().extend(turn.orders.into_iter().map(|o| (turn.player, o)));
        }
    }
}

/// Whether this pass of the fixed loop runs a tick (`gate`), and how many passes have waited since the game started.
#[derive(Resource)]
pub struct Gate {
    pub open: bool,
    waited: u32,
}

impl Default for Gate {
    fn default() -> Self {
        Gate { open: true, waited: 0 }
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
    let open = match world.get_resource_mut::<Turns>() {
        Some(mut turns) if active => {
            turns.take_in(tick);
            turns.ready(tick)
        }
        _ => true,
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
/// join them. Outside a match an order runs in the next tick, as before. Orders of a player whose turns come from the peer are not
/// this machine's to give and are dropped.
pub(super) fn exchange(world: &mut World, tick: u32, sent: Vec<PlayerCommand>) -> Vec<PlayerCommand> {
    let in_match = world.get_resource::<Players>().is_some_and(Players::is_match);
    if !in_match {
        return sent;
    }
    let remote: BTreeSet<PlayerId> = world.get_resource::<Turns>().map(|t| t.next.keys().copied().collect()).unwrap_or_default();
    let mine: Vec<_> = sent.into_iter().filter(|c| !remote.contains(&c.player)).collect();
    let due = tick + INPUT_DELAY;
    if world.contains_resource::<Turns>() {
        let local = world.resource::<Players>().local;
        let orders = mine.iter().filter_map(|c| Saved::save(world, &c.kind).ok()).collect();
        world.resource_mut::<Turns>().peer.send(Turn { player: local, tick: due, orders });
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
                turns.push(Turn { player: p, tick: t, orders });
            }
            self.sent += 1;
        }
        turns
    }
    fn send(&mut self, _turn: Turn) {}
}

#[cfg(test)]
mod tests;
