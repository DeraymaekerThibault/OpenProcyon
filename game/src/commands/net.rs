//! The network peer of a lock-step match (#369 phase 4). Every match starts in a network lobby (`lobby.rs`, #750 phase 2), opened
//! from the menus (the game list and Create Network Game, `menu::net_menu`) or the command line: `--host <port>` opens one (on the
//! map `--map` or Create Network Game picks, or filled in from `--lobby <setup>`, which then launches by itself,
//! `battle_check net_match`), `--join <addr:port>` joins one. A joining machine reaches the host from a thread (`start_join`), asks
//! what the match is, is told the lobby's map (`lobby_open`), opens the lobby screen and joins on the same connection. The host's
//! Launch sends every seated machine the final setup and the seed (`setup`, `launch`); each machine loads that battle.
//! A host's lobby also answers the game list's queries on the local network (`discovery.rs`, `--find-games`).
//!
//! Transport: `std::net` TCP, one stream per joining machine, star topology: the host relays every turn to the other machines, a
//! joining machine talks only to the host, so only the host needs a reachable port. Each message is one line of JSON (`Msg`), at most
//! `MAX_LINE` bytes: a longer or broken line ends that machine's link. A reader thread per stream turns lines into events; the game
//! takes them in before each tick (`lockstep::gate`), and writes from its own thread.
//!
//! The match (Waiting For Players): once a machine's battle has loaded it builds its `Hello` (protocol and game version, OS, seed, and digests of the
//! lobby setup and of each item of simulation data it loaded: `hello.rs`, `digest.rs`). A joining machine sends it to the host; the host compares each with its
//! own and refuses a machine whose hello differs, with the list of what differs, or whose slot is not the row it holds (which ends
//! the match: the others cannot play without it). Each row is marked loaded in the lobby (`Seat::loaded`). When every other human
//! row has loaded the host sends `start` to all and tick 0 runs everywhere. Then each machine sends one `turn` per tick
//! it runs (`lockstep::exchange`), with its newest state hash (`desync`). A machine that leaves (`bye`, a closed or broken stream, a bad
//! message) ends the match for everyone (first version): the others run the ticks they already have the turns for, then stop.
//!
//! Only identifiers, orders, digests and hashes cross the wire, never game data (AGENTS.md hard rules 1 and 3). PROVISIONAL: the
//! message layout, the line cap, the 60 s a joining machine keeps trying to reach the host, the 120 s it waits for its answer.
use super::lockstep::{Begin, Peer, Turn};
use super::{PlayerId, Saved};
use bevy::prelude::*;
use serde::{Deserialize, Serialize};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream, ToSocketAddrs};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, SyncSender, TrySendError, channel, sync_channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub mod digest;
pub mod discovery;
pub mod hello;
pub mod lobby;
pub use hello::Hello;
use lobby::{Lobby, Refusal, Request};

/// Version of the messages below. Bump on any change a machine of the old version would misread; the handshake refuses a mismatch.
/// 2: machines on different operating systems play together (portable maths, #745), so a build from before it, whose maths is the
/// platform's, must not join. 3: `ask` and `setup`. 4: the hello's `data` digests simulation items, not files, and `mods` is gone.
/// 5: the network lobby (`lobby.rs`: `lobby_open`, `join`, `welcome`, `lobby`, `change`, `ready`, `chat`, a refusal's `kind`).
/// 6: every match starts in a lobby: `setup` is the host's Launch, not an answer to `ask`; a seat's `loaded`.
/// 7: no `chat` (#750: the lobby has no player chat unless players ask for it). 8: a lobby's `game` (its name). 9: `handover`
/// (a machine that leaves the battle hands its player to the computer). 10: `ping` (a link idle for `PING_EVERY`; one silent for
/// `SILENT_FOR` ends). 11: a turn's `sync` carries the order hash beside the state hash (`lockstep::OrderHash`).
pub const PROTOCOL: u32 = 11;
/// Longest message line, newline included. PROVISIONAL: a turn is a few hundred bytes; a long course stays well under.
pub const MAX_LINE: usize = 64 * 1024;
/// How long a joining machine keeps trying to reach the host (it may be started first).
const JOIN_FOR: Duration = Duration::from_secs(60);
/// The TCP port a game hosted from the menus listens on (`--host <port>` picks another). PROVISIONAL: ours, not the original's.
pub const DEFAULT_PORT: u16 = 7777;
/// How long a joining machine waits for the host's answer to `ask`: the host answers once its lobby is open.
const SETUP_FOR: Duration = Duration::from_secs(120);
/// A join from the game list reaches and asks a host that just answered the list, so it gives up much sooner than `--join` (whose
/// host may be started after it). PROVISIONAL: ours.
const MENU_JOIN_FOR: Duration = Duration::from_secs(10);
/// Most messages of one link that the game has not taken in yet (#369 section 7): the reader thread drops a link over it, so a flood
/// cannot use up memory, also before the battle has loaded (the host takes messages in only then). PROVISIONAL: an honest link has
/// a few turns per player waiting (`lockstep::MAX_AHEAD`).
const MAX_PENDING: usize = 1024;
/// A link with nothing else to send sends `ping` this often, from its writer thread, whatever the game is doing (loading, a frozen
/// frame), so the other side can tell a quiet machine from a gone one (#750 N).
const PING_EVERY: Duration = if cfg!(test) { Duration::from_millis(200) } else { Duration::from_secs(5) };
/// A link that has sent nothing for this long, not even a ping, is gone (a machine that lost its network or power without closing the
/// connection): it ends like a closed one. PROVISIONAL.
const SILENT_FOR: Duration = if cfg!(test) { Duration::from_secs(2) } else { Duration::from_secs(30) };
/// Most messages waiting for one link's writer thread. The game never waits for a write (#750 N: a machine that stopped reading would
/// freeze the host, and through it everyone); a link over it, or whose write is stuck for `SILENT_FOR`, ends. PROVISIONAL.
const MAX_QUEUED: usize = 1024;
/// Most connections a host keeps at once: eight seats and as many machines on their way in (#750 O: each connection costs two
/// threads, so a flood of connections could use them up). PROVISIONAL.
const MAX_LINKS: usize = 16;
/// How long the host waits for a player's turn before the computer takes that player (#750 O, owner 2026-12-01): a machine whose game
/// hangs while its connection still pings would otherwise stall the match for ever (the original has no such limit). Only the players
/// whose turn the host's own next tick waits for are handed over, not a machine that is itself waiting on them. PROVISIONAL: 30 s.
const TURN_FOR: Duration = if cfg!(test) { Duration::from_secs(2) } else { Duration::from_secs(30) };
/// How long a connection may stay without a row (it has not joined the lobby, or its hello was not accepted) before the host closes
/// it (#750 O: a connection that only pings would otherwise hold a place for ever). PROVISIONAL.
const UNSEATED_FOR: Duration = if cfg!(test) { Duration::from_secs(5) } else { Duration::from_secs(30) };

/// One message between two machines.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Msg {
    /// From a joining machine, before it loads anything: what is the match? (The host answers `lobby_open`.)
    Ask { protocol: u32 },
    /// From the host to every seated machine, its Launch: the final lobby setup and the battle's seed. Identifiers and numbers only,
    /// as in a command log's header; the computers' fleets are drawn from it alike on every machine (`Skirmish::plan`).
    Setup { setup: crate::menu::SkirmishSetup, seed: u64 },
    /// A machine's battle handshake, once that battle has loaded (Waiting For Players).
    Hello(Hello),
    /// From the host: every machine is in; tick 0 runs.
    Start,
    /// From the host: this machine may not play; what differs, and (a network lobby) which of the original's refusals it is.
    Refuse {
        reasons: Vec<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        kind: Option<Refusal>,
    },
    /// From the host, the answer to `ask` while it is in a network lobby: the lobby's map. The machine then sends `join`.
    LobbyOpen { map: String },
    /// A machine joining a network lobby: its hello (`Hello::lobby`).
    Join(Hello),
    /// From the host: the machine is in, holding row `row` as machine `machine`.
    Welcome { row: usize, machine: u32 },
    /// From the host: the whole lobby, after every change.
    Lobby(Lobby),
    /// From a joined machine: its own row as it wants it (`Lobby::change`).
    Change(crate::menu::SlotSetup),
    /// From a joined machine: it is ready (one-way).
    Ready,
    /// From a link's writer thread when it has had nothing to send for `PING_EVERY`: the connection is alive. Never passed to the
    /// game.
    Ping,
    /// One player's orders for one tick (`lockstep::Turn`), with the sender's newest state hash.
    Turn {
        player: PlayerId,
        tick: u32,
        orders: Vec<Saved>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        sync: Option<(u32, u64, u64)>,
    },
    /// From the host (#750 phase 5 L): the machine playing `player` (named `name`) left the battle. Its last turn is the one for tick
    /// `from - 1`; from tick `from` on every machine the computer captains its fleet, and the match goes on.
    Handover { player: PlayerId, from: u32, name: String },
    /// A machine leaves the match: who and why, as a sentence ("player 1 left (it left the match)"), and the tick of the desync if
    /// that is why, so every machine writes its own state at that tick.
    Bye {
        why: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        desync: Option<u32>,
    },
}

impl Msg {
    fn turn(t: Turn) -> Self {
        Msg::Turn { player: t.player, tick: t.tick, orders: t.orders, sync: t.sync }
    }
}

/// A message as it goes on the wire: one JSON line.
pub fn encode(msg: &Msg) -> Vec<u8> {
    let mut line = serde_json::to_vec(msg).expect("a message serialises");
    line.push(b'\n');
    line
}

/// The next message of a stream: `Ok(None)` at its end; an error for a line over `MAX_LINE`, a cut-off line or one that is not a
/// message. Reading never holds more than `MAX_LINE` bytes of one line.
pub fn read_message(r: &mut impl BufRead) -> Result<Option<Msg>, String> {
    let mut line = Vec::new();
    let n = r.take(MAX_LINE as u64).read_until(b'\n', &mut line).map_err(|e| match e.kind() {
        std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut => format!("nothing heard from it for {} s", SILENT_FOR.as_secs()),
        _ => e.to_string(),
    })?;
    if n == 0 {
        return Ok(None);
    }
    if line.last() != Some(&b'\n') {
        return Err(if n >= MAX_LINE { format!("a message over {} KiB", MAX_LINE / 1024) } else { "a cut-off message".into() });
    }
    serde_json::from_slice(&line).map(Some).map_err(|e| format!("a message this game cannot read ({e})"))
}

/// What the reader threads and the host's listener tell the game.
enum Event {
    /// A stream: a machine that connected to the host, or the host this machine reached.
    Connected(TcpStream),
    Message(usize, Msg),
    Closed(usize, String),
    /// A joining machine could not reach the host (`NetPeer::join`, the tests of the match).
    #[cfg(test)]
    Unreachable(String),
}

/// One stream to another machine.
struct Link {
    id: usize,
    /// To its writer thread (`writer`): dropping it lets the thread send what is queued, then close the stream.
    out: SyncSender<Vec<u8>>,
    /// The writer thread has sent everything and closed the stream (`NetPeer::leave` waits for it a moment).
    flushed: Arc<AtomicBool>,
    /// The player it plays, once its hello has been accepted (the host's links); the host's link on a joining machine has none.
    player: Option<PlayerId>,
    /// Its messages the reader thread has passed on and the game has not taken in (`MAX_PENDING`).
    pending: std::sync::Arc<AtomicUsize>,
    /// The host: it asked what the match is (once only).
    asked: bool,
    /// The host: its battle has loaded and its hello was accepted (Waiting For Players).
    loaded: bool,
    /// When it connected (`UNSEATED_FOR`).
    since: Instant,
}

/// The network `Peer` (module doc).
pub struct NetPeer {
    host: bool,
    events: Mutex<Receiver<Event>>,
    tx: Sender<Event>,
    links: Vec<Link>,
    next_id: usize,
    /// This machine's hello, once its battle has loaded, and (the host) the other human slots of the battle.
    mine: Option<Hello>,
    /// The host: the links that asked before its lobby was open.
    asks: Vec<usize>,
    expected: Vec<PlayerId>,
    /// The host: hellos that came before its own battle had loaded.
    waiting: Vec<(usize, Hello)>,
    /// A joining machine sent its hello.
    greeted: bool,
    started: bool,
    refused: Option<String>,
    gone: Option<String>,
    /// The tick of the desync another machine left on.
    desync: Option<u32>,
    left: bool,
    inbox: Vec<Turn>,
    /// The tick this machine runs next (`Peer::receive`): turns too far past it break a limit (`over_limit`).
    tick: u32,
    /// A network lobby (`lobby.rs`): the host's, once it opened it; a joined machine's, as the host last sent it.
    lobby: Option<Lobby>,
    /// A joined machine: it joins a lobby (sends `join`, not the battle's hello); and the row and machine id the host gave it.
    joins_lobby: bool,
    seat: Option<(usize, u32)>,
    /// Which refusal the host gave (a network lobby's).
    refusal: Option<Refusal>,
    /// The host: what joined machines asked of its lobby, for its lobby screen to decide (`take_requests`).
    requests: Vec<(u32, Request)>,
    /// The lobby has launched (the host pressed Launch; a joined machine got `setup`): what each machine plays now is the battle.
    launched: bool,
    /// A joined machine: the host's Launch, for its lobby screen to load (`launch_order`).
    launch_order: Option<(crate::menu::SkirmishSetup, u64)>,
    /// The host: tells its listening thread to stop (and free the port) once the peer is gone.
    stop: Arc<AtomicBool>,
    /// The host: each joined player's next tick to relay a turn for (the tick a handover starts from).
    next_turn: std::collections::BTreeMap<PlayerId, u32>,
    /// Players handed to the computer and the tick it starts, with their names, not yet taken by the lock-step (`Peer::handovers`).
    handovers: Vec<(PlayerId, u32, String)>,
    /// The writer threads of the links this machine left on (`Peer::leave`): `Peer::flush` waits for them when the program exits.
    leaving: Vec<Arc<AtomicBool>>,
    /// The host in a battle: the tick its lock-step last asked for and since when (`TURN_FOR`).
    stall: Option<(u32, Instant)>,
}

impl NetPeer {
    fn new(host: bool) -> (Self, Sender<Event>) {
        let (tx, rx) = channel();
        let peer = NetPeer {
            host,
            events: Mutex::new(rx),
            tx: tx.clone(),
            links: vec![],
            next_id: 0,
            mine: None,
            asks: vec![],
            expected: vec![],
            waiting: vec![],
            greeted: false,
            started: false,
            refused: None,
            gone: None,
            next_turn: Default::default(),
            handovers: vec![],
            leaving: vec![],
            stall: None,
            desync: None,
            left: false,
            inbox: vec![],
            tick: 0,
            lobby: None,
            joins_lobby: false,
            seat: None,
            refusal: None,
            requests: vec![],
            launched: false,
            launch_order: None,
            stop: Arc::new(AtomicBool::new(false)),
        };
        (peer, tx)
    }

    /// The host of a match, taking the machines that connect to `listener` (`--host <port>` listens on every interface).
    pub fn host(listener: TcpListener) -> Self {
        let (peer, tx) = Self::new(true);
        let stop = peer.stop.clone();
        // Polled, so the thread (and the port) ends with the peer: a game hosted again from the menus binds the port anew.
        let _ = listener.set_nonblocking(true);
        spawn("net-listen", move || {
            while !stop.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((stream, _)) => {
                        let _ = stream.set_nonblocking(false);
                        if tx.send(Event::Connected(stream)).is_err() {
                            return;
                        }
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => std::thread::sleep(Duration::from_millis(50)),
                    Err(_) => std::thread::sleep(Duration::from_millis(50)),
                }
            }
        });
        peer
    }

    /// A machine joining the match hosted at `addr` (`host:port`), trying for up to a minute, its battle loaded (the tests of the
    /// match itself; a real one joins through a lobby, `joined`).
    #[cfg(test)]
    pub fn join(addr: String) -> Self {
        let (peer, tx) = Self::new(false);
        std::thread::spawn(move || {
            let event = reach(&addr, JOIN_FOR).map_or_else(Event::Unreachable, Event::Connected);
            let _ = tx.send(event);
        });
        peer
    }

    /// A machine joining the match on `stream`, the connection it asked the host what the match is on (`start_join`).
    pub fn joined(stream: TcpStream) -> Self {
        let (peer, tx) = Self::new(false);
        let _ = tx.send(Event::Connected(stream));
        peer
    }

    /// The host opens its network lobby (`lobby.rs`) with its own lobby hello `mine` (`Hello::lobby`); the machines that asked
    /// meanwhile are told the map.
    pub fn open_lobby(&mut self, mine: Hello, lobby: Lobby) {
        info!("network: lobby open on {}", lobby.setup.map);
        self.mine = Some(mine);
        self.lobby = Some(lobby);
        self.admit();
    }

    /// The host's lobby hello for its lobby's new map (`lobby::NetLobby`): what joining machines are compared with.
    pub fn set_hello(&mut self, hello: Hello) {
        if self.host {
            self.mine = Some(hello);
        }
    }

    /// A machine joins the host's lobby with its lobby hello (`Hello::lobby`), on the connection it asked on.
    pub fn join_lobby(&mut self, hello: Hello) {
        self.joins_lobby = true;
        self.mine = Some(hello);
        self.greet();
    }

    /// The host's own lobby rows changed to `setup` (its controls): every joined machine gets them. A machine whose row is no
    /// longer a human one is sent away; every machine is when the map changed (a lobby's map is fixed, module doc of `lobby.rs`).
    pub fn set_lobby_setup(&mut self, setup: crate::menu::SkirmishSetup) {
        let Some(lobby) = self.lobby.as_mut().filter(|l| l.setup != setup) else { return };
        let (gone, why) = if lobby.setup.map == setup.map {
            (lobby.set_setup(setup), "the host gave this machine's row to someone else")
        } else {
            let all = lobby.seats.iter().filter_map(|s| s.machine).filter(|&m| m != lobby::HOST).collect();
            let name = lobby.row_of(lobby::HOST).map(|r| lobby.seats[r].name.clone()).unwrap_or_default();
            let game = std::mem::take(&mut lobby.game);
            *lobby = Lobby::new(setup, &name);
            lobby.game = game;
            (all, "the host chose another map")
        };
        for m in gone {
            let id = (m - 1) as usize;
            self.write(id, &Msg::Refuse { reasons: vec![why.into()], kind: None });
            self.drop_link(id);
        }
        self.send_lobby();
    }

    /// This machine's own row as it wants it: a joined machine sends it to the host (`Lobby::change`).
    pub fn change(&mut self, want: crate::menu::SlotSetup) {
        if let Some(id) = self.links.first().filter(|_| self.joins_lobby).map(|l| l.id) {
            self.write(id, &Msg::Change(want));
        }
    }

    /// A joined machine asks to be ready (one-way); the host decides (`set_ready`).
    pub fn ready(&mut self) {
        if let Some(id) = self.links.first().filter(|_| self.joins_lobby).map(|l| l.id) {
            self.write(id, &Msg::Ready);
        }
    }

    /// The host: what joined machines asked of its lobby since the last call, oldest first.
    pub fn take_requests(&mut self) -> Vec<(u32, Request)> {
        std::mem::take(&mut self.requests)
    }

    /// The host: machine `machine` (`lobby::HOST` for its own player) is ready.
    pub fn set_ready(&mut self, machine: u32) {
        if self.lobby.as_mut().is_some_and(|l| l.ready(machine)) {
            let who = self.lobby.as_ref().and_then(|l| l.row_of(machine).map(|r| l.seats[r].name.clone())).unwrap_or_default();
            info!("network: {who} is ready");
            self.send_lobby();
        }
    }

    /// The host sends machine `machine` away from its lobby (the slot menu's Kick); its row is Open again.
    pub fn kick(&mut self, machine: u32) {
        let Some(lobby) = self.lobby.as_mut().filter(|_| self.host && machine != lobby::HOST) else { return };
        if !lobby.leave(machine) {
            return;
        }
        let id = (machine - 1) as usize;
        info!("network: kicked machine {machine} from the lobby");
        self.write(id, &Msg::Refuse { reasons: vec!["the host sent this machine away".into()], kind: Some(Refusal::Kicked) });
        self.drop_link(id);
        self.send_lobby();
    }

    /// The host's Launch: every seated machine gets the final `setup` and `seed` and loads that battle; a machine that asks to join
    /// from now on is told the game has started. The host's own battle loads next.
    pub fn launch(&mut self, setup: crate::menu::SkirmishSetup, seed: u64) {
        if !self.host || self.launched {
            return;
        }
        info!("network: the host launches the match (seed {seed})");
        self.launched = true;
        self.mine = None;
        self.write_to(self.seated(None), &Msg::Setup { setup, seed });
    }

    /// A joined machine: the host's Launch (the final setup and the seed), once it came.
    pub fn launch_order(&self) -> Option<&(crate::menu::SkirmishSetup, u64)> {
        self.launch_order.as_ref()
    }

    /// Takes in what the other machines sent (a lobby's systems call it every frame; a battle's `Peer::receive` does).
    pub fn update(&mut self) {
        self.pump();
    }

    /// The lobby: the host's, or a joined machine's as the host last sent it.
    pub fn lobby(&self) -> Option<&Lobby> {
        self.lobby.as_ref()
    }

    /// The row and machine id this machine holds in the lobby.
    pub fn seat(&self) -> Option<(usize, u32)> {
        if self.host { self.lobby.as_ref()?.row_of(lobby::HOST).map(|r| (r, lobby::HOST)) } else { self.seat }
    }

    /// Why the host turned this machine away (and which refusal, in a lobby), or why it could not be reached.
    pub fn refused(&self) -> Option<(&str, Option<Refusal>)> {
        self.refused.as_deref().map(|r| (r, self.refusal))
    }

    /// Why the other side left (the host, for a joined machine).
    pub fn left_why(&self) -> Option<&str> {
        self.gone.as_deref()
    }

    pub fn is_host(&self) -> bool {
        self.host
    }

    /// Takes in what the threads reported.
    fn pump(&mut self) {
        loop {
            let event = match self.events.get_mut().map(|rx| rx.try_recv()) {
                Ok(Ok(event)) => event,
                _ => break,
            };
            match event {
                Event::Connected(stream) => self.connected(stream),
                Event::Message(id, msg) => {
                    if let Some(l) = self.links.iter().find(|l| l.id == id) {
                        l.pending.fetch_sub(1, Ordering::Relaxed);
                    }
                    self.message(id, msg)
                }
                Event::Closed(id, why) => self.closed(id, &why),
                #[cfg(test)]
                Event::Unreachable(why) => self.refused = Some(why),
            }
        }
        if self.host {
            let late: Vec<usize> = self.links.iter().filter(|l| l.player.is_none() && l.since.elapsed() > UNSEATED_FOR).map(|l| l.id).collect();
            for id in late {
                info!("network: closed a connection that joined nothing within {} s", UNSEATED_FOR.as_secs());
                self.drop_link(id);
            }
            self.admit();
        }
    }

    fn connected(&mut self, stream: TcpStream) {
        if self.host && self.links.len() >= MAX_LINKS {
            warn!("network: refused a connection: {MAX_LINKS} are open");
            let _ = stream.shutdown(Shutdown::Both);
            return;
        }
        let id = self.next_id;
        self.next_id += 1;
        let _ = stream.set_nodelay(true);
        let Ok(read) = stream.try_clone() else { return };
        let _ = read.set_read_timeout(Some(SILENT_FOR));
        let (out, queue) = sync_channel(MAX_QUEUED);
        let flushed = Arc::new(AtomicBool::new(false));
        let (done, tx) = (flushed.clone(), self.tx.clone());
        if !spawn("net-write", move || writer(id, stream, queue, tx, done)) {
            return;
        }
        let tx = self.tx.clone();
        let pending = std::sync::Arc::new(AtomicUsize::new(0));
        let count = pending.clone();
        // Without its reader the link cannot work: dropping `out` ends its writer, which closes the stream.
        if !spawn("net-read", move || {
            let mut r = BufReader::new(read);
            loop {
                let event = match read_message(&mut r) {
                    Ok(Some(Msg::Ping)) => continue,
                    Ok(Some(_)) if count.fetch_add(1, Ordering::Relaxed) >= MAX_PENDING => {
                        Event::Closed(id, format!("it sent over {MAX_PENDING} messages before this machine could take them in"))
                    }
                    Ok(Some(msg)) => Event::Message(id, msg),
                    Ok(None) => Event::Closed(id, "it closed the connection".into()),
                    Err(e) => Event::Closed(id, e),
                };
                let last = matches!(event, Event::Closed(..));
                if tx.send(event).is_err() || last {
                    return;
                }
            }
        }) {
            return;
        }
        self.links.push(Link { id, out, flushed, player: None, pending, asked: false, loaded: false, since: Instant::now() });
        if self.host {
            info!("network: a machine connected");
        } else {
            info!("network: reached the host");
            self.greet();
        }
    }

    /// A joining machine's hello goes out once it has reached the host and its battle has loaded.
    fn greet(&mut self) {
        // The host greets nobody: its own hello is what it checks the others' against.
        if self.host || self.greeted || self.links.is_empty() {
            return;
        }
        if let Some(hello) = self.mine.clone() {
            self.greeted = true;
            let id = self.links[0].id;
            if self.joins_lobby && !self.launched {
                self.write(id, &Msg::Join(hello));
                info!("network: asked to join the host's lobby");
            } else {
                self.write(id, &Msg::Hello(hello));
                info!("network: handshake sent; waiting for the host to start the match");
            }
        }
    }

    fn message(&mut self, id: usize, msg: Msg) {
        let Some((from, asked)) = self.links.iter().find(|l| l.id == id).map(|l| (l.player, l.asked)) else { return };
        if let Msg::Turn { tick, orders, .. } = &msg
            && let Some(why) = self.over_limit(*tick, orders.len())
        {
            self.closed(id, &why);
            return;
        }
        let hello_waiting = self.waiting.iter().any(|(w, _)| *w == id);
        match (self.host, msg) {
            (true, Msg::Ask { protocol }) if from.is_none() && protocol != PROTOCOL => {
                let reasons = vec![format!("network protocol: the host speaks version {PROTOCOL}, the joining machine {protocol} (run the same game version)")];
                warn!("network: refused a machine that asked for the setup:\n  {}", reasons[0]);
                self.write(id, &Msg::Refuse { reasons, kind: Some(Refusal::Version) });
                self.drop_link(id);
            }
            (true, Msg::Ask { .. }) if from.is_none() && !asked => {
                if let Some(l) = self.links.iter_mut().find(|l| l.id == id) {
                    l.asked = true;
                }
                self.asks.push(id);
            }
            (true, Msg::Join(_)) if from.is_none() && self.launched => {
                warn!("network: refused a machine joining the lobby: the match has already started");
                self.write(id, &Msg::Refuse { reasons: vec!["the match has already started".into()], kind: Some(Refusal::Started) });
                self.drop_link(id);
            }
            (true, Msg::Join(hello)) if from.is_none() && self.lobby.is_some() => self.admit_to_lobby(id, &hello),
            // A lobby request waits for the lobby screen; only each machine's newest of each kind (#750 O: a flood cannot grow the queue).
            // After the Launch nothing takes them: one sent as the host launched is dropped, the rest likewise.
            (true, Msg::Change(want)) if from.is_some() && !self.launched => self.request(machine_of(id), Request::Change(want)),
            (true, Msg::Ready) if from.is_some() && !self.launched => self.request(machine_of(id), Request::Ready),
            (true, Msg::Change(_) | Msg::Ready) if from.is_some() => {}
            (true, Msg::Hello(hello)) if self.started && !hello_waiting => self.refuse(id, &hello, vec!["the match has already started".into()]),
            (true, Msg::Hello(hello)) if !hello_waiting => self.waiting.push((id, hello)),
            (true, Msg::Turn { player, tick, orders, sync }) if from == Some(player) => {
                // Each player's turns come one per tick, in order, from `INPUT_DELAY` (#750 O): a turn for any other tick would stop every
                // machine's lock-step at the gap, so that machine is dropped (and, in a battle, handed to the computer) instead.
                let due = self.next_turn.get(&player).copied().unwrap_or(super::lockstep::INPUT_DELAY);
                if tick != due {
                    self.closed(id, &format!("it sent a turn for tick {tick} when tick {due} was due"));
                    return;
                }
                self.next_turn.insert(player, tick + 1);
                let msg = Msg::Turn { player, tick, orders: orders.clone(), sync };
                self.relay(id, &msg);
                self.inbox.push(Turn { player, tick, orders, sync });
            }
            // A seated machine leaving the lobby frees its row (`closed`), whatever it says.
            (true, Msg::Bye { why, .. }) if from.is_some() && self.lobby.is_some() && !self.launched => self.closed(id, &why),
            (true, Msg::Bye { why, desync }) if from.is_some() => {
                self.drop_link(id);
                match from {
                    Some(player) if self.started && desync.is_none() => self.hand_over(player, &why),
                    _ => {
                        self.desync = self.desync.or(desync);
                        self.announce(why);
                    }
                }
            }
            (false, Msg::Setup { setup, seed }) if self.joins_lobby && !self.launched => {
                info!("network: the host launched the match (seed {seed})");
                self.launched = true;
                self.mine = None;
                self.greeted = false;
                self.launch_order = Some((setup, seed));
            }
            (false, Msg::Start) => {
                info!("network: the host starts the match");
                self.started = true;
            }
            (false, Msg::Refuse { reasons, kind }) => {
                self.refusal = kind;
                self.refused = Some(format!("the host refused this machine:\n  {}", reasons.join("\n  ")));
            }
            (false, Msg::Welcome { row, machine }) if self.joins_lobby => {
                info!("network: joined the host's lobby on row {row}");
                self.seat = Some((row, machine));
            }
            (false, Msg::Lobby(lobby)) if self.joins_lobby => self.lobby = Some(lobby),
            (false, Msg::Turn { player, tick, orders, sync }) => self.inbox.push(Turn { player, tick, orders, sync }),
            (false, Msg::Handover { player, from, name }) => {
                info!("network: {name} left; the computer captains player {} from tick {from}", player.0);
                self.handovers.push((player, from, name));
            }
            (false, Msg::Bye { why, desync }) => {
                self.desync = self.desync.or(desync);
                self.gone.get_or_insert(why);
            }
            // In a lobby that frees the machine's row; in a battle it hands its player over; from the host it ends the match (`closed`).
            (_, msg) => self.closed(id, &format!("it sent a message out of turn ({msg:?})")),
        }
    }

    /// The host: machine `machine` asks `request` of its lobby; it replaces that machine's earlier request of the same kind.
    fn request(&mut self, machine: u32, request: Request) {
        let kind = std::mem::discriminant(&request);
        self.requests.retain(|(m, r)| *m != machine || std::mem::discriminant(r) != kind);
        self.requests.push((machine, request));
    }

    /// Why a turn for `tick` with `orders` orders breaks a limit (#369 section 7), as the other machines will read it; None if it does not.
    fn over_limit(&self, tick: u32, orders: usize) -> Option<String> {
        use super::lockstep::{MAX_AHEAD, MAX_ORDERS};
        if orders > MAX_ORDERS {
            return Some(format!("it sent {orders} orders in one turn; at most {MAX_ORDERS}"));
        }
        (tick > self.tick + MAX_AHEAD).then(|| format!("it sent a turn for tick {tick}, more than {MAX_AHEAD} ticks past tick {}", self.tick))
    }

    /// The host: answers the machines that asked, accepts or refuses the battle hellos waiting (Waiting For Players), and starts
    /// the match once every other human row has loaded.
    fn admit(&mut self) {
        match (self.lobby.as_ref().map(|l| l.setup.map.clone()), self.mine.is_some()) {
            (Some(map), _) => {
                for id in std::mem::take(&mut self.asks) {
                    if self.launched {
                        // #750 O: the machine sees Game Started at once, not a lobby screen first.
                        self.write(id, &Msg::Refuse { reasons: vec!["the match has already started".into()], kind: Some(Refusal::Started) });
                        self.drop_link(id);
                    } else {
                        self.write(id, &Msg::LobbyOpen { map: map.clone() });
                    }
                }
            }
            (None, true) => {
                for id in std::mem::take(&mut self.asks) {
                    self.write(id, &Msg::Refuse { reasons: vec!["the host has no network lobby open".into()], kind: None });
                    self.drop_link(id);
                }
            }
            // The host's lobby opens on its first frame: the machines that asked wait for it.
            (None, false) => return,
        }
        if self.lobby.is_some() && !self.launched {
            return;
        }
        let Some(mine) = self.mine.clone() else { return };
        for (id, hello) in std::mem::take(&mut self.waiting) {
            let mut reasons = hello::differences(&mine, &hello);
            let seat = self.links.iter().find(|l| l.id == id).and_then(|l| l.player);
            if reasons.is_empty() {
                if self.lobby.is_some() && seat != Some(hello.player) {
                    reasons.push(format!("slot {} is not the row this machine holds in the lobby", hello.player.0));
                } else if !self.expected.contains(&hello.player) {
                    reasons.push(format!("slot {} is not a human slot of this lobby, or the host plays it (start with --as-player <a free human slot>)", hello.player.0));
                } else if self.links.iter().any(|l| l.id != id && l.player == Some(hello.player)) {
                    reasons.push(format!("slot {} is taken by another machine", hello.player.0));
                }
            }
            if !reasons.is_empty() {
                self.refuse(id, &hello, reasons);
                if self.lobby.is_some() && seat.is_some() {
                    // A seated machine that cannot play this battle: the others cannot play it without that row. A connection that holds
                    // no row (#750 N: a stray or out-of-date machine) is only refused.
                    self.announce(format!("player {} could not load the same battle", hello.player.0));
                }
                continue;
            }
            if let Some(l) = self.links.iter_mut().find(|l| l.id == id) {
                (l.player, l.loaded) = (Some(hello.player), true);
            }
            self.mark_loaded(machine_of(id), hello.player);
        }
        let all_in = self.expected.iter().all(|p| self.links.iter().any(|l| l.loaded && l.player == Some(*p)));
        if !self.started && all_in && self.gone.is_none() {
            self.started = true;
            info!("network: every player has loaded; the match starts");
            for id in self.links.iter().filter(|l| l.loaded).map(|l| l.id).collect::<Vec<_>>() {
                self.write(id, &Msg::Start);
            }
        }
    }

    /// The host: machine `machine` (`lobby::HOST` for itself) has loaded the battle as `player`: its row is marked in the lobby, which
    /// every machine gets again (Waiting For Players).
    fn mark_loaded(&mut self, machine: u32, player: PlayerId) {
        let Some(lobby) = self.lobby.as_mut() else {
            info!("network: player {} has loaded", player.0);
            return;
        };
        let Some(row) = lobby.row_of(machine) else { return };
        lobby.seats[row].loaded = true;
        let waiting: Vec<&str> = lobby.seats.iter().filter(|s| s.machine.is_some() && !s.loaded).map(|s| s.name.as_str()).collect();
        info!("network: {} has loaded{}", lobby.seats[row].name, if waiting.is_empty() { String::new() } else { format!("; waiting for {}", waiting.join(", ")) });
        self.send_lobby();
    }

    fn refuse(&mut self, id: usize, hello: &Hello, reasons: Vec<String>) {
        warn!("network: refused the machine for slot {}:\n  {}", hello.player.0, reasons.join("\n  "));
        self.write(id, &Msg::Refuse { reasons: hello::capped(reasons), kind: None });
        self.drop_link(id);
    }

    /// The host: the machine on link `id` asks to join the lobby with `hello` (`lobby::check_join`).
    fn admit_to_lobby(&mut self, id: usize, hello: &Hello) {
        let (Some(mine), Some(lobby)) = (self.mine.as_ref(), self.lobby.as_mut()) else { return };
        match lobby::check_join(mine, hello, self.started, lobby) {
            Ok(row) => {
                lobby.seat(row, machine_of(id), &hello.name);
                info!("network: {} joined the lobby on row {row}", lobby.seats[row].name);
                if let Some(l) = self.links.iter_mut().find(|l| l.id == id) {
                    l.player = Some(PlayerId(row as u8));
                }
                self.write(id, &Msg::Welcome { row, machine: machine_of(id) });
                self.send_lobby();
            }
            Err((kind, reasons)) => {
                warn!("network: refused a machine joining the lobby ({kind:?}):\n  {}", reasons.join("\n  "));
                self.write(id, &Msg::Refuse { reasons: hello::capped(reasons), kind: Some(kind) });
                self.drop_link(id);
            }
        }
    }

    /// The host: every joined machine gets the whole lobby.
    fn send_lobby(&mut self) {
        let Some(lobby) = self.lobby.clone() else { return };
        self.write_to(self.seated(None), &Msg::Lobby(lobby));
    }

    /// The host: a turn from link `from` goes to every other machine in the match.
    fn relay(&mut self, from: usize, msg: &Msg) {
        self.write_to(self.seated(Some(from)), msg);
    }

    /// The links that play a seat (the host's), but `except`.
    fn seated(&self, except: Option<usize>) -> Vec<usize> {
        self.links.iter().filter(|l| l.player.is_some() && Some(l.id) != except).map(|l| l.id).collect()
    }

    /// Queues one message for the link's writer thread, never waiting; a link whose queue is full ends (reported like a closed stream).
    fn write(&mut self, id: usize, msg: &Msg) {
        self.write_to(vec![id], msg);
    }

    /// `write` to each of `ids`, the message encoded once.
    fn write_to(&mut self, ids: Vec<usize>, msg: &Msg) {
        let line = encode(msg);
        for id in ids {
            let Some(link) = self.links.iter_mut().find(|l| l.id == id) else { continue };
            if let Err(TrySendError::Full(_)) = link.out.try_send(line.clone()) {
                let _ = self.tx.send(Event::Closed(id, format!("it stopped taking messages ({MAX_QUEUED} waiting)")));
            }
        }
    }

    /// Ends link `id`, and forgets its ask and its hello if they wait.
    fn drop_link(&mut self, id: usize) {
        if let Some(i) = self.links.iter().position(|l| l.id == id) {
            // Its writer thread sends what is queued (a refusal), then closes the stream, which ends its reader thread.
            drop(self.links.remove(i));
        }
        self.asks.retain(|a| *a != id);
        self.waiting.retain(|(w, _)| *w != id);
    }

    /// Link `id` closed (`why`): the end of the match if a player was on it.
    fn closed(&mut self, id: usize, why: &str) {
        let Some(player) = self.links.iter().find(|l| l.id == id).map(|l| l.player) else { return };
        self.drop_link(id);
        if self.host && !self.launched && self.lobby.as_mut().is_some_and(|l| l.leave(machine_of(id))) {
            info!("network: a machine left the lobby ({why})");
            self.send_lobby();
            return;
        }
        self.closed_as(player, why);
    }

    fn closed_as(&mut self, player: Option<PlayerId>, why: &str) {
        if let (true, Some(p), true) = (self.host, player, self.started) {
            self.hand_over(p, why);
            return;
        }
        let what = match (self.host, player) {
            (true, Some(p)) => format!("player {} left ({why})", p.0),
            (true, None) => return,
            (false, _) => format!("the host left ({why})"),
        };
        self.announce(what);
    }

    /// The host: the machine playing `player` left the battle (`why`), which goes on (#750 phase 5 L): its last turn was the one
    /// before `next_turn` (relayed to every machine before this), so from that tick on the computer captains its fleet. Every machine
    /// still in the match is told, then this machine's own lock-step takes it (`Peer::handovers`). The host leaving still ends the
    /// match (#750 decision 5).
    fn hand_over(&mut self, player: PlayerId, why: &str) {
        if self.handovers.iter().any(|h| h.0 == player) || self.next_turn.get(&player) == Some(&u32::MAX) {
            return;
        }
        let from = self.next_turn.get(&player).copied().unwrap_or(super::lockstep::INPUT_DELAY);
        self.next_turn.insert(player, u32::MAX);
        let name = self.lobby.as_ref().and_then(|l| l.seats.get(player.0 as usize)).map(|s| s.name.clone()).filter(|n| !n.is_empty());
        let name = name.unwrap_or_else(|| format!("player {}", player.0));
        warn!("network: {name} left ({why}); the computer captains player {} from tick {from}", player.0);
        self.write_to(self.seated(None), &Msg::Handover { player, from, name: name.clone() });
        self.handovers.push((player, from, name));
    }

    /// The host in a battle, before tick `tick`: once it has waited `TURN_FOR` for that tick, every player whose turn for it has not come
    /// (its machine hangs, or its turns stopped) is dropped and handed to the computer. A player whose turns are ahead is waiting itself
    /// and is left alone.
    fn hand_over_stalled(&mut self, tick: u32) {
        if !self.host || !self.started || self.gone.is_some() {
            return;
        }
        match self.stall {
            Some((t, since)) if t == tick && since.elapsed() >= TURN_FOR => {}
            Some((t, _)) if t == tick => return,
            _ => {
                self.stall = Some((tick, Instant::now()));
                return;
            }
        }
        let late: Vec<(usize, PlayerId)> =
            self.links.iter().filter_map(|l| Some((l.id, l.player?))).filter(|(_, p)| self.next_turn.get(p).copied().unwrap_or(super::lockstep::INPUT_DELAY) <= tick).collect();
        for (id, player) in late {
            self.drop_link(id);
            self.hand_over(player, &format!("no turn from it for {} s", TURN_FOR.as_secs()));
        }
        self.stall = Some((tick, Instant::now()));
    }

    /// The match is over (`what`: who left and why); the host tells every machine still in it.
    fn announce(&mut self, what: String) {
        if self.gone.is_none() {
            warn!("network: {what}");
            self.gone = Some(what.clone());
        }
        if self.host {
            let bye = Msg::Bye { why: what.clone(), desync: self.desync };
            self.write_to(self.seated(None), &bye);
        }
    }
}

/// A link's writer thread: sends each queued message, a `ping` when nothing was queued for `PING_EVERY`, and once the link is dropped
/// (its sender gone) and the queue sent, closes the stream (which also ends its reader thread). A write that fails or is stuck for
/// `SILENT_FOR` ends the link.
fn writer(id: usize, mut stream: TcpStream, queue: Receiver<Vec<u8>>, tx: Sender<Event>, flushed: Arc<AtomicBool>) {
    let _ = stream.set_write_timeout(Some(SILENT_FOR));
    let ping = encode(&Msg::Ping);
    loop {
        let line = match queue.recv_timeout(PING_EVERY) {
            Ok(line) => line,
            Err(RecvTimeoutError::Timeout) => ping.clone(),
            Err(RecvTimeoutError::Disconnected) => break,
        };
        if let Err(e) = stream.write_all(&line) {
            let why = match e.kind() {
                std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut => format!("it took nothing in for {} s", SILENT_FOR.as_secs()),
                _ => format!("the connection broke ({e})"),
            };
            let _ = tx.send(Event::Closed(id, why));
            break;
        }
    }
    let _ = stream.shutdown(Shutdown::Both);
    flushed.store(true, Ordering::Relaxed);
}

/// Starts a named thread; false (logged) when the system refuses one, where `std::thread::spawn` would panic (#750 O).
fn spawn(name: &str, f: impl FnOnce() + Send + 'static) -> bool {
    match std::thread::Builder::new().name(name.into()).spawn(f) {
        Ok(_) => true,
        Err(e) => {
            error!("network: cannot start a thread for the connection ({e})");
            false
        }
    }
}

/// The machine id the host gives the machine on link `id` (`lobby::HOST` is 0).
fn machine_of(id: usize) -> u32 {
    id as u32 + 1
}

/// The streams close with the peer (their reader threads hold clones, which would keep them open).
impl Drop for NetPeer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        // Dropping the links lets each writer thread send what is queued and close its stream.
        self.links.clear();
    }
}

impl Peer for NetPeer {
    fn handovers(&mut self) -> Vec<(PlayerId, u32, String)> {
        std::mem::take(&mut self.handovers)
    }

    fn waiting(&self) -> Option<Vec<(String, bool)>> {
        self.lobby.as_ref().map(|l| l.seats.iter().filter(|s| s.machine.is_some()).map(|s| (s.name.clone(), s.loaded)).collect())
    }

    fn receive(&mut self, tick: u32) -> Vec<Turn> {
        self.tick = tick;
        self.pump();
        self.hand_over_stalled(tick);
        std::mem::take(&mut self.inbox)
    }

    fn send(&mut self, turn: Turn) {
        let ids = self.links.iter().filter(|l| !self.host || l.player.is_some()).map(|l| l.id).collect();
        self.write_to(ids, &Msg::turn(turn));
    }

    fn begin(&mut self, world: &World) -> Begin {
        if self.mine.is_none() {
            let hello = Hello::of(world);
            self.expected = super::humans(world).into_iter().map(|(p, _)| p).filter(|&p| p != hello.player).collect();
            if self.expected.is_empty() {
                return Begin::Refused("this lobby has one human slot: a network match needs one for every machine (--lobby '...;slots=human,human,...')".into());
            }
            info!(
                "network: battle loaded as player {}; {}",
                hello.player.0,
                if self.host { format!("waiting for players {:?}", self.expected.iter().map(|p| p.0).collect::<Vec<_>>()) } else { "waiting for the host".into() }
            );
            let player = hello.player;
            self.mine = Some(hello);
            if self.host {
                self.mark_loaded(lobby::HOST, player);
            }
            self.greet();
        }
        self.pump();
        match (&self.refused, &self.gone) {
            (Some(why), _) => Begin::Refused(why.clone()),
            _ if self.started => Begin::Go,
            (None, Some(why)) => Begin::Refused(why.clone()),
            _ => Begin::Wait,
        }
    }

    fn gone(&self) -> Option<String> {
        self.gone.clone()
    }

    fn desync(&self) -> Option<u32> {
        self.desync
    }

    fn leave(&mut self, why: &str, desync: Option<u32>) {
        if std::mem::replace(&mut self.left, true) {
            return;
        }
        let who = self.mine.as_ref().map_or(String::from("a player"), |h| format!("player {}", h.player.0));
        let ids = self.links.iter().map(|l| l.id).collect();
        self.write_to(ids, &Msg::Bye { why: format!("{who} left ({why})"), desync });
        // The writer threads send the bye and close their streams on their own; `flush` waits for them when the program exits.
        self.leaving.extend(std::mem::take(&mut self.links).into_iter().map(|l| l.flushed));
    }

    fn flush(&mut self) {
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(1) && !self.leaving.iter().all(|f| f.load(Ordering::Relaxed)) {
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn exchanges_hashes(&self) -> bool {
        true
    }
}

/// Why the last network game ended or could not start, for the game list to show (a refusal, a host that left, a port in use).
/// Until the dialogs (#750 phase 4 K) it is a line on the game list.
#[derive(Resource, Default, Clone, Debug, PartialEq)]
pub struct Notice(pub Option<String>);

/// The network dialogs (#750 phase 4 K, `docs/re/multiplayer-lobby.md`): why joining, hosting or the match failed, each with the
/// original's message. Every one has one button, OK, back to the game list (leaving the battle when one is loaded).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DialogKind {
    /// Connection Failed Different Versions: the protocol, game version or CPU differs.
    DifferentVersions,
    /// Connection Failed Game Started.
    GameStarted,
    /// Connection Failed Game Full.
    GameFull,
    /// Connection Failed Bad Game Data: the simulation data differs (the details list each item).
    BadGameData,
    /// Connection Lost Kicked: the host sent this machine away.
    Kicked,
    /// Connection Lost: the host could not be reached, left, or the match stopped.
    ConnectionLost,
    /// No LAN Connection: this machine cannot host or list games.
    NoLan,
}

impl DialogKind {
    /// The dialog for a host's refusal (none: the connection was lost).
    pub fn of(refusal: Option<lobby::Refusal>) -> Self {
        match refusal {
            Some(lobby::Refusal::Version) => DialogKind::DifferentVersions,
            Some(lobby::Refusal::Started) => DialogKind::GameStarted,
            Some(lobby::Refusal::Full) => DialogKind::GameFull,
            Some(lobby::Refusal::Data) => DialogKind::BadGameData,
            Some(lobby::Refusal::Kicked) => DialogKind::Kicked,
            None => DialogKind::ConnectionLost,
        }
    }
}

/// The network dialog showing, if any: its kind and why, line by line. The original says only the kind; #750 decision 2: refusals
/// say exactly what differs.
#[derive(Resource, Default, Clone, Debug, PartialEq)]
pub struct NetDialog(pub Option<(DialogKind, Vec<String>)>);

impl NetDialog {
    /// Shows `kind` for `why` (a message whose lines after the first are the details, as refusals come).
    pub fn show(&mut self, kind: DialogKind, why: &str) {
        info!("network: dialog {kind:?}");
        self.0 = Some((kind, why.lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect()));
    }
}

/// A line about the network match for the battle screen (#750 phase 5 L): "Connection lost with <name>." when a player's machine
/// leaves and the computer takes its fleet (the original's message). The view shows the newest for a few seconds.
#[derive(Resource, Default, Clone, Debug, PartialEq)]
pub struct BattleNotice {
    pub text: Option<String>,
    /// Counts the lines shown, so the same line twice shows twice.
    pub count: u32,
}

impl BattleNotice {
    pub fn show(&mut self, text: &str) {
        self.text = Some(text.to_string());
        self.count += 1;
    }
}

/// A network match started from the menus (not `--host` / `--join`): when it stops, Connection Lost shows instead of the program
/// ending with an exit code.
#[derive(Resource, Default)]
pub struct MenuMatch;

/// Leaving a battle (`OnExit(Screen::Battle)`; a match never restarts in place): a network match's lock-step, row, seed and
/// connections go (`lobby::forget_match`), with its menu-match mark and Waiting For Players, so a later battle plays alone again.
pub(crate) fn end_match(world: &mut World) {
    world.remove_resource::<MenuMatch>();
    world.remove_resource::<WaitingForPlayers>();
    lobby::forget_match(world);
}

/// Waiting For Players (#750 phase 4 J): from the Launch until tick 0 runs, each seated player's name and whether that machine's
/// battle has loaded, for the view to draw over the loaded battle. Present only while a network match waits to start.
#[derive(Resource, Default, Clone, Debug, PartialEq)]
pub struct WaitingForPlayers(pub Vec<(String, bool)>);

/// Keeps `WaitingForPlayers` in step with the match's start (`super::lockstep::Turns::waiting`). It removes only what it put there
/// (`ours`), so a `WaitingForPlayers` inserted elsewhere (the `waiting-screen` smoke) stays.
fn follow_waiting(mut commands: Commands, turns: Option<Res<super::lockstep::Turns>>, shown: Option<Res<WaitingForPlayers>>, mut ours: Local<bool>) {
    match (turns.and_then(|t| t.waiting()), shown) {
        (Some(rows), Some(shown)) if shown.0 == rows => {}
        (Some(rows), _) => {
            commands.insert_resource(WaitingForPlayers(rows));
            *ours = true;
        }
        (None, Some(_)) if *ours => {
            commands.remove_resource::<WaitingForPlayers>();
            *ours = false;
        }
        _ => {}
    }
}

/// The command line's network flags and the network systems: `--find-games` lists games; `--host <port>` hosts (at once with `--map`
/// or `--lobby`, else from Create Network Game on that port); `--join <addr:port>` joins. Refuses, before any window opens, a launch
/// that cannot be a match.
pub fn plugin(app: &mut App) {
    app.init_resource::<Notice>()
        .add_systems(Update, lobby::sync.run_if(resource_exists::<lobby::NetLobby>).run_if(in_state(crate::menu::Screen::Lobby)))
        // The Fleet screen, reached from the lobby: the connection is still taken in (#750 O).
        .add_systems(
            Update,
            lobby::pump_away.run_if(resource_exists::<lobby::NetLobby>).run_if(not(in_state(crate::menu::Screen::Lobby))).run_if(not(in_state(crate::menu::Screen::Battle))),
        )
        .add_systems(Update, poll_join.run_if(resource_exists::<Joining>))
        .add_systems(Update, follow_waiting)
        .init_resource::<NetDialog>()
        .init_resource::<BattleNotice>()
        .add_systems(OnExit(crate::menu::Screen::Battle), end_match)
        // The Launch: the peer goes on to the battle's lock-step (`lobby::launch`).
        .add_systems(OnEnter(crate::menu::Screen::Battle), lobby::launch.run_if(resource_exists::<lobby::NetLobby>));
    let (host, join) = (crate::cli::value("--host"), crate::cli::value("--join"));
    if crate::cli::has("--find-games") {
        match discovery::FindGames::new() {
            Ok(find) => app.insert_resource(find).add_systems(Update, discovery::find_games),
            Err(e) => {
                eprintln!("error: --find-games: cannot open a network socket ({e})");
                crate::exit::quit(2)
            }
        };
    }
    if host.is_none() && join.is_none() {
        return;
    }
    let fail = |why: &str| -> ! {
        eprintln!("error: {why}");
        crate::exit::quit(2)
    };
    if host.is_some() && join.is_some() {
        fail("--host and --join: a machine either hosts the match or joins one");
    }
    if crate::cli::has("--replay") {
        fail("--host and --join play a match; --replay plays a recording (a recorded match replays without the network)");
    }
    let name = crate::cli::value("--name").unwrap_or_default();
    if let Some(port) = host {
        let port: u16 = port.trim().parse().unwrap_or_else(|_| fail(&format!("--host {port}: not a port number")));
        if crate::cli::value("--map").is_none() && !crate::cli::has("--lobby") {
            // Create Network Game picks the map; its Next hosts on this port (`menu::net_menu`).
            return;
        }
        // The lobby's map: `--map`, or `--lobby`'s setup (which also launches by itself, `lobby::NetLobby`).
        let lobby = host_lobby(port, name, None).unwrap_or_else(|e| fail(&e)).from_command_line().on_map(crate::cli::value("--map"));
        app.insert_resource(lobby);
    } else if let Some(addr) = join {
        if crate::cli::has("--lobby") {
            fail(&format!("--join {addr} --lobby: a joining machine takes the setup from the host's lobby; leave it out"));
        }
        app.insert_resource(start_join(addr, name, true));
    }
}

/// Hosts a network lobby on TCP port `port` for the player `name`, the game named `game` (none: the player's name's game,
/// `discovery::default_name`). Its map is the one Create Network Game picked (`menu::Skirmish`) when the lobby opens.
pub fn host_lobby(port: u16, name: String, game: Option<String>) -> Result<lobby::NetLobby, String> {
    let listener = TcpListener::bind(("0.0.0.0", port)).map_err(|e| format!("cannot host on TCP port {port}: {e}"))?;
    info!("network: hosting on port {port}");
    let lobby = lobby::NetLobby::new(NetPeer::host(listener), name, None).named(game);
    // The game list's answers (`discovery`); without them the game is still joined by its address.
    Ok(match discovery::Advert::start(discovery::PORT) {
        Ok(advert) => lobby.advertised(advert, port),
        Err(e) => {
            warn!("network: the game will not show in game lists: UDP port {} is taken ({e}); join it by its address", discovery::PORT);
            lobby
        }
    })
}

/// A machine on its way into a host's lobby: reaching the host and asking what the match is, on a thread (`start_join`).
#[derive(Resource)]
pub struct Joining {
    addr: String,
    answer: Mutex<Receiver<Result<(TcpStream, String), String>>>,
    name: String,
    /// Started by `--join`: a failure ends the program (exit code 2) instead of going back to the game list.
    command_line: bool,
}

/// Starts joining the lobby hosted at `addr` (`host:port`) as the player `name`: reaches the host and asks (from the command line
/// for up to `JOIN_FOR` and `SETUP_FOR`, from the game list `MENU_JOIN_FOR` each).
pub fn start_join(addr: String, name: String, command_line: bool) -> Joining {
    let (tx, rx) = channel();
    let addr_shown = addr.clone();
    let (reach_for, answer_for) = if command_line { (JOIN_FOR, SETUP_FOR) } else { (MENU_JOIN_FOR, MENU_JOIN_FOR) };
    // A thread that cannot start drops `tx`: `poll_join` then ends the join.
    spawn("net-join", move || {
        info!("network: reaching the host at {addr}");
        let _ = tx.send(reach(&addr, reach_for).and_then(|stream| ask(&stream, answer_for).map(|map| (stream, map))));
    });
    Joining { addr: addr_shown, answer: Mutex::new(rx), name, command_line }
}

impl Joining {
    /// The address being joined.
    pub fn address(&self) -> &str {
        &self.addr
    }
}

/// Each frame while joining: once the host answered, the lobby screen opens on its map and the machine joins (`lobby::NetLobby`);
/// a host that cannot be reached or refuses sends the player back to the game list with why (the command line: exit code 2). A
/// join from the game list is dropped when the player leaves the game list (its answer, if any, closes unread).
fn poll_join(world: &mut World) {
    let on_list = world.get_resource::<State<crate::menu::Screen>>().is_none_or(|s| *s.get() == crate::menu::Screen::GameList);
    if !world.resource::<Joining>().command_line && !on_list {
        world.remove_resource::<Joining>();
        return;
    }
    let answer = world.resource::<Joining>().answer.lock().ok().map(|rx| rx.try_recv());
    let answer = match answer {
        Some(Ok(answer)) => answer,
        Some(Err(std::sync::mpsc::TryRecvError::Empty)) => return,
        _ => Err("the join stopped".to_string()),
    };
    let joining = world.remove_resource::<Joining>().expect("checked");
    match answer {
        Ok((stream, map)) => {
            info!("network: the host's lobby is open on {map}");
            let lobby = lobby::NetLobby::new(NetPeer::joined(stream), joining.name, Some(map));
            world.insert_resource(if joining.command_line { lobby.from_command_line() } else { lobby });
            world.resource_mut::<NextState<crate::menu::Screen>>().set(crate::menu::Screen::Lobby);
        }
        Err(why) if joining.command_line => {
            error!("--join: {why}");
            world.write_message(crate::exit::app_exit(2));
        }
        Err(why) => {
            warn!("network: {why}");
            world.resource_mut::<NetDialog>().show(DialogKind::ConnectionLost, &why);
            world.resource_mut::<Notice>().0 = Some(why);
        }
    }
}

/// Reaches `addr` (`host:port`), trying for up to `patience` (the host may be started after this machine).
fn reach(addr: &str, patience: Duration) -> Result<TcpStream, String> {
    let start = Instant::now();
    loop {
        let tried = addr.to_socket_addrs().map_err(|e| e.to_string()).and_then(|mut a| {
            let a = a.next().ok_or("no address")?;
            TcpStream::connect_timeout(&a, Duration::from_secs(5)).map_err(|e| e.to_string())
        });
        match tried {
            Ok(stream) => return Ok(stream),
            Err(e) if start.elapsed() >= patience => return Err(format!("cannot reach the host at {addr}: {e}")),
            Err(_) => std::thread::sleep(Duration::from_millis(500)),
        }
    }
}

/// Sends `ask` on `stream` and reads the host's answer: the map of its lobby, or why not.
fn ask(stream: &TcpStream, patience: Duration) -> Result<String, String> {
    let _ = stream.set_nodelay(true);
    (&*stream).write_all(&encode(&Msg::Ask { protocol: PROTOCOL })).map_err(|e| format!("the connection broke ({e})"))?;
    // One byte at a time: the stream goes on to the match, so nothing after the answer may be read here. The host's pings are skipped,
    // and they do not extend the wait: `patience` is for the whole answer, not for each read (#750 O).
    let deadline = Instant::now() + patience;
    let answer = loop {
        let mut line = Vec::new();
        let mut byte = [0u8];
        while line.last() != Some(&b'\n') {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(format!("no answer from the host within {} s", patience.as_secs()));
            }
            stream.set_read_timeout(Some(left)).map_err(|e| e.to_string())?;
            match (&*stream).read(&mut byte) {
                Ok(0) => return Err("the host closed the connection before it answered".into()),
                Ok(_) if line.len() >= MAX_LINE => return Err(format!("the host's answer is over {} KiB", MAX_LINE / 1024)),
                Ok(_) => line.push(byte[0]),
                Err(e) => return Err(format!("no answer from the host within {} s ({e})", patience.as_secs())),
            }
        }
        match read_message(&mut line.as_slice()) {
            Ok(Some(Msg::Ping)) => continue,
            other => break other,
        }
    };
    stream.set_read_timeout(None).map_err(|e| e.to_string())?;
    match answer {
        Ok(Some(Msg::LobbyOpen { map })) => Ok(map),
        Ok(Some(Msg::Refuse { reasons, .. })) => Err(format!("the host refused this machine:\n  {}", reasons.join("\n  "))),
        Ok(other) => Err(format!("the host answered with something else ({other:?})")),
        Err(e) => Err(format!("the host sent {e}")),
    }
}

#[cfg(test)]
mod tests;
