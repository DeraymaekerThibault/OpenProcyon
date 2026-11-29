//! The network peer of a lock-step match (#369 phase 4): `--host <port>` / `--join <addr:port>`. No lobby screen yet: every machine is
//! started with the same `--lobby` setup and its own `--as-player` (the human slot it plays).
//!
//! Transport: `std::net` TCP, one stream per joining machine, star topology: the host relays every turn to the other machines, a
//! joining machine talks only to the host, so only the host needs a reachable port. Each message is one line of JSON (`Msg`), at most
//! `MAX_LINE` bytes: a longer or broken line ends that machine's link. A reader thread per stream turns lines into events; the game
//! takes them in before each tick (`lockstep::gate`), and writes from its own thread.
//!
//! The match: once a machine's battle has loaded it builds its `Hello` (protocol and game version, OS, mods, seed, and digests of the
//! lobby setup and the gameplay data it loaded: `hello.rs`). A joining machine sends it to the host; the host compares each with its
//! own and refuses a machine whose hello differs, with the list of what differs, or whose slot is not a free human slot. When every
//! other human slot has a machine the host sends `start` to all and tick 0 runs everywhere. Then each machine sends one `turn` per tick
//! it runs (`lockstep::exchange`), with its newest state hash (`desync`). A machine that leaves (`bye`, a closed or broken stream, a bad
//! message) ends the match for everyone (first version): the others run the ticks they already have the turns for, then stop.
//!
//! Only identifiers, orders, digests and hashes cross the wire, never game data (AGENTS.md hard rules 1 and 3). PROVISIONAL: the
//! message layout (protocol 1), the line cap, the 60 s a joining machine keeps trying to reach the host.
use super::lockstep::{Begin, Peer, Turn};
use super::{PlayerId, Saved};
use bevy::prelude::*;
use serde::{Deserialize, Serialize};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream, ToSocketAddrs};
use std::sync::Mutex;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

pub mod hello;
pub use hello::Hello;

/// Version of the messages below. Bump on any change a machine of the old version would misread; the handshake refuses a mismatch.
/// 2: machines on different operating systems play together (portable maths, #745), so a build from before it, whose maths is the
/// platform's, must not join.
pub const PROTOCOL: u32 = 2;
/// Longest message line, newline included. PROVISIONAL: a turn is a few hundred bytes; a long course stays well under.
pub const MAX_LINE: usize = 64 * 1024;
/// How long a joining machine keeps trying to reach the host (it may be started first).
const JOIN_FOR: Duration = Duration::from_secs(60);

/// One message between two machines.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Msg {
    /// A joining machine's handshake, once its battle has loaded.
    Hello(Hello),
    /// From the host: every machine is in; tick 0 runs.
    Start,
    /// From the host: this machine may not play; what differs.
    Refuse { reasons: Vec<String> },
    /// One player's orders for one tick (`lockstep::Turn`), with the sender's newest state hash.
    Turn {
        player: PlayerId,
        tick: u32,
        orders: Vec<Saved>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        sync: Option<(u32, u64)>,
    },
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
    let n = r.take(MAX_LINE as u64).read_until(b'\n', &mut line).map_err(|e| e.to_string())?;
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
    /// A joining machine could not reach the host.
    Unreachable(String),
}

/// One stream to another machine.
struct Link {
    id: usize,
    out: TcpStream,
    /// The player it plays, once its hello has been accepted (the host's links); the host's link on a joining machine has none.
    player: Option<PlayerId>,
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
            expected: vec![],
            waiting: vec![],
            greeted: false,
            started: false,
            refused: None,
            gone: None,
            desync: None,
            left: false,
            inbox: vec![],
        };
        (peer, tx)
    }

    /// The host of a match, taking the machines that connect to `listener` (`--host <port>` listens on every interface).
    pub fn host(listener: TcpListener) -> Self {
        let (peer, tx) = Self::new(true);
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                if tx.send(Event::Connected(stream)).is_err() {
                    return;
                }
            }
        });
        peer
    }

    /// A machine joining the match hosted at `addr` (`host:port`), trying for up to a minute.
    pub fn join(addr: String) -> Self {
        let (peer, tx) = Self::new(false);
        std::thread::spawn(move || {
            let start = Instant::now();
            let event = loop {
                let tried = addr.to_socket_addrs().map_err(|e| e.to_string()).and_then(|mut a| {
                    let a = a.next().ok_or("no address")?;
                    TcpStream::connect_timeout(&a, Duration::from_secs(5)).map_err(|e| e.to_string())
                });
                match tried {
                    Ok(stream) => break Event::Connected(stream),
                    Err(e) if start.elapsed() >= JOIN_FOR => break Event::Unreachable(format!("cannot reach the host at {addr}: {e}")),
                    Err(_) => std::thread::sleep(Duration::from_millis(500)),
                }
            };
            let _ = tx.send(event);
        });
        peer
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
                Event::Message(id, msg) => self.message(id, msg),
                Event::Closed(id, why) => self.closed(id, &why),
                Event::Unreachable(why) => self.refused = Some(why),
            }
        }
        if self.host {
            self.admit();
        }
    }

    fn connected(&mut self, stream: TcpStream) {
        let id = self.next_id;
        self.next_id += 1;
        let _ = stream.set_nodelay(true);
        let Ok(read) = stream.try_clone() else { return };
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let mut r = BufReader::new(read);
            loop {
                let event = match read_message(&mut r) {
                    Ok(Some(msg)) => Event::Message(id, msg),
                    Ok(None) => Event::Closed(id, "it closed the connection".into()),
                    Err(e) => Event::Closed(id, e),
                };
                let last = matches!(event, Event::Closed(..));
                if tx.send(event).is_err() || last {
                    return;
                }
            }
        });
        self.links.push(Link { id, out: stream, player: None });
        if self.host {
            info!("network: a machine connected");
        } else {
            info!("network: reached the host");
            self.greet();
        }
    }

    /// A joining machine's hello goes out once it has reached the host and its battle has loaded.
    fn greet(&mut self) {
        if self.greeted || self.links.is_empty() {
            return;
        }
        if let Some(hello) = self.mine.clone() {
            self.greeted = true;
            let id = self.links[0].id;
            self.write(id, &Msg::Hello(hello));
            info!("network: handshake sent; waiting for the host to start the match");
        }
    }

    fn message(&mut self, id: usize, msg: Msg) {
        let Some(from) = self.links.iter().find(|l| l.id == id).map(|l| l.player) else { return };
        match (self.host, msg) {
            (true, Msg::Hello(hello)) if self.started => self.refuse(id, &hello, vec!["the match has already started".into()]),
            (true, Msg::Hello(hello)) => self.waiting.push((id, hello)),
            (true, Msg::Turn { player, tick, orders, sync }) if from == Some(player) => {
                let msg = Msg::Turn { player, tick, orders: orders.clone(), sync };
                self.relay(id, &msg);
                self.inbox.push(Turn { player, tick, orders, sync });
            }
            (true, Msg::Bye { why, desync }) if from.is_some() => {
                self.drop_link(id);
                self.desync = self.desync.or(desync);
                self.announce(why);
            }
            (false, Msg::Start) => {
                info!("network: the host starts the match");
                self.started = true;
            }
            (false, Msg::Refuse { reasons }) => self.refused = Some(format!("the host refused this machine:\n  {}", reasons.join("\n  "))),
            (false, Msg::Turn { player, tick, orders, sync }) => self.inbox.push(Turn { player, tick, orders, sync }),
            (false, Msg::Bye { why, desync }) => {
                self.desync = self.desync.or(desync);
                self.gone.get_or_insert(why);
            }
            (_, msg) => {
                let what = format!("it sent a message out of turn ({msg:?})");
                self.drop_link(id);
                self.closed_as(from, &what);
            }
        }
    }

    /// The host: accepts or refuses the hellos waiting, and starts the match once every other human slot has a machine.
    fn admit(&mut self) {
        let Some(mine) = self.mine.clone() else { return };
        for (id, hello) in std::mem::take(&mut self.waiting) {
            let mut reasons = hello::differences(&mine, &hello);
            if reasons.is_empty() {
                if !self.expected.contains(&hello.player) {
                    reasons.push(format!("slot {} is not a human slot of this lobby, or the host plays it (start with --as-player <a free human slot>)", hello.player.0));
                } else if self.links.iter().any(|l| l.player == Some(hello.player)) {
                    reasons.push(format!("slot {} is taken by another machine", hello.player.0));
                }
            }
            if reasons.is_empty() {
                info!("network: player {} joined", hello.player.0);
                if let Some(l) = self.links.iter_mut().find(|l| l.id == id) {
                    l.player = Some(hello.player);
                }
            } else {
                self.refuse(id, &hello, reasons);
            }
        }
        let all_in = self.expected.iter().all(|p| self.links.iter().any(|l| l.player == Some(*p)));
        if !self.started && all_in {
            self.started = true;
            info!("network: every player is in; the match starts");
            for id in self.links.iter().filter(|l| l.player.is_some()).map(|l| l.id).collect::<Vec<_>>() {
                self.write(id, &Msg::Start);
            }
        }
    }

    fn refuse(&mut self, id: usize, hello: &Hello, reasons: Vec<String>) {
        warn!("network: refused the machine for slot {}:\n  {}", hello.player.0, reasons.join("\n  "));
        self.write(id, &Msg::Refuse { reasons });
        self.drop_link(id);
    }

    /// The host: a turn from link `from` goes to every other machine in the match.
    fn relay(&mut self, from: usize, msg: &Msg) {
        for id in self.links.iter().filter(|l| l.id != from && l.player.is_some()).map(|l| l.id).collect::<Vec<_>>() {
            self.write(id, msg);
        }
    }

    /// Writes one message; a failed write ends that link (reported like a closed stream).
    fn write(&mut self, id: usize, msg: &Msg) {
        let Some(link) = self.links.iter_mut().find(|l| l.id == id) else { return };
        if let Err(e) = link.out.write_all(&encode(msg)) {
            let _ = self.tx.send(Event::Closed(id, format!("the connection broke ({e})")));
        }
    }

    fn drop_link(&mut self, id: usize) {
        if let Some(i) = self.links.iter().position(|l| l.id == id) {
            let _ = self.links.remove(i).out.shutdown(Shutdown::Both);
        }
    }

    /// Link `id` closed (`why`): the end of the match if a player was on it.
    fn closed(&mut self, id: usize, why: &str) {
        let Some(player) = self.links.iter().find(|l| l.id == id).map(|l| l.player) else { return };
        self.drop_link(id);
        self.waiting.retain(|(w, _)| *w != id);
        self.closed_as(player, why);
    }

    fn closed_as(&mut self, player: Option<PlayerId>, why: &str) {
        let what = match (self.host, player) {
            (true, Some(p)) => format!("player {} left ({why})", p.0),
            (true, None) => return,
            (false, _) => format!("the host left ({why})"),
        };
        self.announce(what);
    }

    /// The match is over (`what`: who left and why); the host tells every machine still in it.
    fn announce(&mut self, what: String) {
        if self.gone.is_none() {
            warn!("network: {what}");
            self.gone = Some(what.clone());
        }
        if self.host {
            for id in self.links.iter().filter(|l| l.player.is_some()).map(|l| l.id).collect::<Vec<_>>() {
                self.write(id, &Msg::Bye { why: what.clone(), desync: self.desync });
            }
        }
    }
}

/// The streams close with the peer (their reader threads hold clones, which would keep them open).
impl Drop for NetPeer {
    fn drop(&mut self) {
        for l in &self.links {
            let _ = l.out.shutdown(Shutdown::Both);
        }
    }
}

impl Peer for NetPeer {
    fn receive(&mut self, _tick: u32) -> Vec<Turn> {
        self.pump();
        std::mem::take(&mut self.inbox)
    }

    fn send(&mut self, turn: Turn) {
        let msg = Msg::turn(turn);
        for id in self.links.iter().filter(|l| !self.host || l.player.is_some()).map(|l| l.id).collect::<Vec<_>>() {
            self.write(id, &msg);
        }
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
            self.mine = Some(hello);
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
        let msg = Msg::Bye { why: format!("{who} left ({why})"), desync };
        for id in self.links.iter().map(|l| l.id).collect::<Vec<_>>() {
            self.write(id, &msg);
        }
        for l in &self.links {
            let _ = l.out.shutdown(Shutdown::Write);
        }
    }

    fn exchanges_hashes(&self) -> bool {
        true
    }
}

/// `--host <port>` / `--join <addr:port>`: the match's network peer. Refuses, before any window opens, a launch that cannot be a match.
pub fn plugin(app: &mut App) {
    let (host, join) = (crate::cli::value("--host"), crate::cli::value("--join"));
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
    if crate::cli::value("--lobby").is_none() {
        fail("--host and --join need --lobby: every machine starts with the same lobby setup, and its own --as-player");
    }
    if crate::cli::has("--replay") {
        fail("--host and --join play a match; --replay plays a recording (a recorded match replays without the network)");
    }
    let peer = match (host, join) {
        (Some(port), _) => {
            let port: u16 = port.trim().parse().unwrap_or_else(|_| fail(&format!("--host {port}: not a port number")));
            let listener = TcpListener::bind(("0.0.0.0", port)).unwrap_or_else(|e| fail(&format!("--host {port}: cannot listen on that port ({e})")));
            info!("--host: listening on port {port}");
            NetPeer::host(listener)
        }
        (None, Some(addr)) => {
            info!("--join: reaching the host at {addr}");
            NetPeer::join(addr)
        }
        (None, None) => return,
    };
    app.insert_resource(super::lockstep::Turns::network(peer));
}

#[cfg(test)]
mod tests;
