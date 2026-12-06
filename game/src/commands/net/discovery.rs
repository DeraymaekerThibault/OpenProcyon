//! Finding a game on the local network (#750 phase 3 G, `docs/re/multiplayer-lobby.md`): the game list's query and the hosts'
//! answers. A machine looking for games sends a query by UDP broadcast every `QUERY_EVERY` (and at once on Refresh) to our own port
//! `PORT` (not the original's), and to each address typed in (a virtual LAN, where broadcast does not reach); a host in its network
//! lobby answers with what the game list shows (`GameInfo`). A game that has not answered for `STALE_AFTER` drops off the list; a
//! host stops answering once it launches.
//!
//! Each row of the list says whether this machine can join it (`Status`, #750 section 3): the answer carries the host's versions,
//! one digest of all the simulation data its lobby's map plays with (`digest::summary`, the same items as the join check) and the
//! mods that supplied some of it, so the list tells Open to join, Different Versions, Map not installed, Needs <mod> or Game data differs
//! before anyone joins. Only identifiers, numbers and digests cross the wire, never game data (AGENTS.md hard rules 1 and 3).
//!
//! A query is padded to `MIN_QUERY` bytes and an answer cut to fit `MAX_ANSWER`, so an answer is never larger than the query that
//! asked for it (a host cannot be used to flood a third machine). PROVISIONAL: the port, the sizes, the 30 s a silent game stays.
use super::{Hello, PROTOCOL};
use serde::{Deserialize, Serialize};
use std::net::{Ipv4Addr, SocketAddr, ToSocketAddrs, UdpSocket};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// The UDP port hosts answer queries on.
pub const PORT: u16 = 47_624;
/// How often the game list asks (the original's).
pub const QUERY_EVERY: Duration = Duration::from_secs(10);
/// A game that has not answered for this long drops off the list (three queries missed).
pub const STALE_AFTER: Duration = Duration::from_secs(30);
/// Most games the list holds (#750 O: answers with ever new ids could otherwise grow it without end). PROVISIONAL: far more than a LAN has.
pub const MAX_ROWS: usize = 256;
/// Longest game name (the original's Create Network Game).
pub const MAX_GAME_NAME: usize = 20;
/// The smallest query a host answers, and the largest answer: one datagram of an Ethernet frame.
const MIN_QUERY: usize = 1200;
const MAX_ANSWER: usize = MIN_QUERY;
/// Most datagrams the game list reads in one `update` (the rest wait for the next frame): a socket that keeps failing, or a flood of
/// answers, cannot hold a frame. PROVISIONAL: a LAN has a handful of games.
const MAX_READS: usize = 64;
/// Marks our datagrams, so a host ignores other programs' traffic on its port.
const GAME: &str = "openprocyon";

/// What a host's lobby tells the game list.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GameInfo {
    /// Tells two answers of one host apart from two hosts (it may answer on several addresses).
    pub id: u64,
    /// The game's name, at most `MAX_GAME_NAME` characters.
    pub name: String,
    pub map: String,
    /// A historical map (the original's Type column: Historical / Open).
    pub historical: bool,
    /// Rows a player or a computer holds, and rows that are not closed.
    pub players: usize,
    pub max: usize,
    /// Victory points and fleet size limit.
    pub points: u32,
    pub limit: usize,
    /// The host's network protocol, game version and platform (as the hello's).
    pub protocol: u32,
    pub build: String,
    pub os: String,
    /// The digest of the simulation data the lobby's map plays with (`digest::summary` of the host's lobby hello).
    pub data: String,
    /// The mods that supplied some of that data (`mod "<name>" <version>`), and how many more an answer had no room for.
    pub mods: Vec<String>,
    pub more_mods: usize,
    /// The TCP port to join on.
    pub port: u16,
}

/// A datagram of the game list.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum Datagram {
    /// What games are there? `pad` fills it to `MIN_QUERY` bytes.
    Query { game: String, pad: String },
    /// A host's game.
    Answer { game: String, info: GameInfo },
}

fn encode(d: &Datagram) -> Vec<u8> {
    serde_json::to_vec(d).expect("a datagram serialises")
}

fn decode(bytes: &[u8]) -> Option<Datagram> {
    serde_json::from_slice(bytes).ok().filter(|d| matches!(d, Datagram::Query { game, .. } | Datagram::Answer { game, .. } if game == GAME))
}

fn query() -> Vec<u8> {
    let bare = encode(&Datagram::Query { game: GAME.into(), pad: String::new() }).len();
    encode(&Datagram::Query { game: GAME.into(), pad: " ".repeat(MIN_QUERY.saturating_sub(bare)) })
}

/// A host's answer, its mod list cut until it fits `MAX_ANSWER` (none when even that does not).
fn answer(mut info: GameInfo) -> Option<Vec<u8>> {
    info.name = info.name.chars().take(MAX_GAME_NAME).collect();
    loop {
        let bytes = encode(&Datagram::Answer { game: GAME.into(), info: info.clone() });
        if bytes.len() <= MAX_ANSWER {
            return Some(bytes);
        }
        info.mods.pop()?;
        info.more_mods += 1;
    }
}

/// A host's side: answers every query with its lobby as `set` last gave it, from a thread, until dropped.
pub struct Advert {
    info: Arc<Mutex<Option<GameInfo>>>,
    port: u16,
}

impl Advert {
    /// Answers queries on UDP port `port` (`PORT`; 0 picks a free one, the tests).
    pub fn start(port: u16) -> std::io::Result<Self> {
        let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, port))?;
        socket.set_read_timeout(Some(Duration::from_millis(250)))?;
        let port = socket.local_addr()?.port();
        let info = Arc::new(Mutex::new(None::<GameInfo>));
        let weak = Arc::downgrade(&info);
        // A thread the system refuses is an error, as a port in use is: the game is still joined by its address (#750 O).
        let started = super::transport::spawn("net-advert", move || {
            let mut buf = vec![0u8; MIN_QUERY * 2];
            loop {
                let got = socket.recv_from(&mut buf);
                // The advert was dropped: stop. (A timeout comes every 250 ms, so this is checked even with no traffic.)
                let Some(info) = weak.upgrade() else { return };
                let Ok((n, from)) = got else { continue };
                if n < MIN_QUERY || !matches!(decode(&buf[..n]), Some(Datagram::Query { .. })) {
                    continue;
                }
                let bytes = info.lock().ok().and_then(|i| i.clone()).and_then(answer);
                if let Some(bytes) = bytes {
                    let _ = socket.send_to(&bytes, from);
                }
            }
        });
        if !started {
            return Err(std::io::Error::other("cannot start a thread to answer the game list"));
        }
        Ok(Advert { info, port })
    }

    /// The lobby as the game list should show it now (none: answer nobody).
    pub fn set(&self, info: Option<GameInfo>) {
        if let Ok(mut i) = self.info.lock() {
            *i = info;
        }
    }

    pub fn port(&self) -> u16 {
        self.port
    }
}

/// One game of the list.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    /// Where to join it: the address it answered from and its TCP port.
    pub addr: SocketAddr,
    pub info: GameInfo,
    seen: Instant,
}

/// The game list's side: queries, answers, rows.
pub struct GameList {
    socket: UdpSocket,
    targets: Vec<SocketAddr>,
    rows: Vec<Row>,
    next_query: Option<Instant>,
}

impl GameList {
    /// Asks the local network (broadcast) and this machine on `PORT`.
    pub fn new() -> std::io::Result<Self> {
        Self::with_targets(vec![SocketAddr::from((Ipv4Addr::BROADCAST, PORT)), SocketAddr::from((Ipv4Addr::LOCALHOST, PORT))])
    }

    /// Asks exactly `targets` (the tests).
    pub fn with_targets(targets: Vec<SocketAddr>) -> std::io::Result<Self> {
        let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))?;
        socket.set_broadcast(true)?;
        socket.set_nonblocking(true)?;
        Ok(GameList { socket, targets, rows: vec![], next_query: None })
    }

    /// Direct address entry, for a virtual LAN where broadcast does not reach: also asks `text` (a host name or address, with
    /// `:port` when its host answers on another port than `PORT`), at once. Returns the address asked.
    pub fn add_address(&mut self, text: &str) -> Result<SocketAddr, String> {
        let text = text.trim();
        let with_port = if text.parse::<SocketAddr>().is_ok() || text.rsplit_once(':').is_some_and(|(h, p)| !h.contains(':') && p.parse::<u16>().is_ok()) {
            text.to_string()
        } else {
            format!("{text}:{PORT}")
        };
        let addr = with_port.to_socket_addrs().map_err(|e| format!("{text}: {e}"))?.find(SocketAddr::is_ipv4).ok_or_else(|| format!("{text}: no IPv4 address"))?;
        if !self.targets.contains(&addr) {
            self.targets.push(addr);
        }
        self.refresh();
        Ok(addr)
    }

    /// Refresh: the next `update` asks at once.
    pub fn refresh(&mut self) {
        self.next_query = None;
    }

    /// Asks when it is time, takes in the answers that came and drops the games that went silent. Call it every frame.
    pub fn update(&mut self, now: Instant) {
        if self.next_query.is_none_or(|t| now >= t) {
            let q = query();
            for t in &self.targets {
                // A network that is down or refuses broadcast just finds nothing there.
                let _ = self.socket.send_to(&q, t);
            }
            self.next_query = Some(now + QUERY_EVERY);
        }
        let mut buf = vec![0u8; MAX_ANSWER * 2];
        for _ in 0..MAX_READS {
            match self.socket.recv_from(&mut buf) {
                Ok((n, from)) => {
                    if let Some(Datagram::Answer { info, .. }) = decode(&buf[..n]) {
                        self.take(from, info, now);
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => break,
                // Windows reports an earlier query's unreachable target here: read on.
                Err(e) if e.kind() == std::io::ErrorKind::ConnectionReset => {}
                // Anything else (the network went down): nothing more to read this frame.
                Err(_) => break,
            }
        }
        self.rows.retain(|r| now.duration_since(r.seen) < STALE_AFTER);
    }

    fn take(&mut self, from: SocketAddr, info: GameInfo, now: Instant) {
        let addr = SocketAddr::new(from.ip(), info.port);
        let full = self.rows.len() >= MAX_ROWS;
        match self.rows.iter_mut().find(|r| r.info.id == info.id) {
            // A host heard on several addresses keeps the first one.
            Some(r) => (r.info, r.seen) = (info, now),
            None if !full => self.rows.push(Row { addr, info, seen: now }),
            None => {}
        }
    }

    /// The games, in the order they first answered.
    pub fn rows(&self) -> &[Row] {
        &self.rows
    }
}

/// What this machine plays a map with, for the game list's status: the digest of its simulation data and the mods that supplied
/// some of it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Local {
    pub data: String,
    pub mods: Vec<String>,
}

impl Local {
    /// From a lobby hello (`Hello::lobby`) of the map.
    pub fn of(hello: &Hello) -> Self {
        let mods = hello.sources.iter().flat_map(|s| s.split(", then ")).map(str::to_string).collect::<Vec<_>>();
        let mut unique = vec![];
        mods.into_iter().for_each(|m| {
            if !unique.contains(&m) {
                unique.push(m);
            }
        });
        Local { data: super::digest::summary(&hello.data), mods: unique }
    }

    /// This machine's for map `map`; none when the map is not installed (or `map` is not a map id).
    pub fn for_map(world: &bevy::prelude::World, map: &str) -> Option<Self> {
        (is_map_id(map) && crate::assets_dir().join("maps").join(map).join("map.json").is_file()).then(|| Local::of(&Hello::lobby(world, "", map)))
    }
}

/// Whether `map` (a map id another machine sent) is one folder name, so it is never a path (#833 Security): at most 128 bytes, not
/// `.` or `..`, no slash, backslash, colon or other character a folder name cannot hold on Windows, no control character, no space
/// at either end. Any skirmish map folder a mod can add passes (#861 review: the game list offers every one).
pub fn is_map_id(map: &str) -> bool {
    let forbidden = |c: char| c.is_control() || matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|');
    !map.is_empty() && map.len() <= 128 && map != "." && map != ".." && map.trim() == map && !map.chars().any(forbidden)
}

/// Whether this machine can join a game of the list (#750 section 3), the first that applies.
#[derive(Clone, Debug, PartialEq)]
pub enum Status {
    Ready,
    /// Different Versions: what differs (`hello::version_differences`).
    Version(Vec<String>),
    /// Every row that is not closed is held (the original's Game Full refusal comes after the version check, before the data).
    Full,
    MapMissing,
    /// The host plays with these mods (or these versions of them) and this machine does not: switching them on may make it open to join.
    Needs(Vec<String>),
    DataDiffers,
}

impl Status {
    /// The status in full (`--find-games`): each mod needed.
    pub fn text(&self) -> String {
        match self {
            Status::Needs(mods) => format!("Needs {}", mods.iter().map(|m| mod_label(m)).collect::<Vec<_>>().join(", ")),
            _ => self.short(),
        }
    }

    /// The game list's status column: one mod by name, several counted.
    pub fn short(&self) -> String {
        match self {
            Status::Ready => "Open to join".into(),
            Status::Version(_) => "Different version".into(),
            Status::Full => "Game full".into(),
            Status::MapMissing => "Map not installed".into(),
            Status::Needs(mods) if mods.len() == 1 => format!("Needs {}", mod_label(&mods[0])),
            Status::Needs(mods) => format!("Needs {} mods", mods.len()),
            Status::DataDiffers => "Game data differs".into(),
        }
    }

    /// What lies behind the status, a line each: the mods to switch on, or what differs in the versions.
    pub fn details(&self) -> Vec<String> {
        match self {
            Status::Needs(mods) => mods.iter().map(|m| format!("Switch on {}", mod_label(m))).collect(),
            Status::Version(why) => why.clone(),
            Status::MapMissing => vec!["This machine has no such map: install the mod that adds it.".into()],
            Status::Full => vec!["Every place in this game is taken.".into()],
            Status::DataDiffers => vec!["The ship, weapon or map data differs: joining lists each difference.".into()],
            Status::Ready => vec![],
        }
    }
}

/// A mod as players read it: `mod "<name>" <version>` (`digest::origins`) without the `mod` and the quotes.
pub fn mod_label(source: &str) -> String {
    let rest = source.strip_prefix("mod ").unwrap_or(source);
    match rest.strip_prefix('"').and_then(|r| r.split_once('"')) {
        Some((name, version)) => format!("{name}{version}"),
        None => rest.to_string(),
    }
}

/// The game `info` runs another release or network protocol than this machine (#833 phase D): the game list hides it unless the
/// player asks to see every game. A difference of CPU alone is not another version.
pub fn other_version(info: &GameInfo) -> bool {
    info.protocol != PROTOCOL || info.build != crate::commands::net::hello::build()
}

/// The status of a game `info` for this machine, whose data for that game's map is `local` (none: the map is not installed).
pub fn status(info: &GameInfo, local: Option<&Local>) -> Status {
    let host = Hello { protocol: info.protocol, build: info.build.clone(), os: info.os.clone(), ..Hello::default() };
    let me = Hello { protocol: PROTOCOL, build: crate::commands::net::hello::build(), os: super::hello::platform(), ..Hello::default() };
    let versions = super::hello::version_differences(&host, &me);
    if !versions.is_empty() {
        return Status::Version(versions);
    }
    if info.players >= info.max {
        return Status::Full;
    }
    let Some(local) = local else { return Status::MapMissing };
    if local.data == info.data {
        return Status::Ready;
    }
    let needs: Vec<String> = info.mods.iter().filter(|m| !local.mods.contains(m)).cloned().collect();
    if needs.is_empty() { Status::DataDiffers } else { Status::Needs(needs) }
}

/// A host's game as the list shows it: the lobby `lobby`, the game's `name`, the host's `local` data for the lobby's map, its TCP
/// `port` and whether the map is `historical`.
pub fn game_info(id: u64, name: &str, lobby: &super::Lobby, historical: bool, local: &Local, port: u16) -> GameInfo {
    use crate::menu::SlotKind;
    let slots = &lobby.setup.slots;
    let held = slots.iter().zip(&lobby.seats).filter(|(s, seat)| s.kind == SlotKind::Computer || (s.kind == SlotKind::Human && seat.machine.is_some())).count();
    GameInfo {
        id,
        name: name.chars().take(MAX_GAME_NAME).collect(),
        map: lobby.setup.map.clone(),
        historical,
        players: held,
        max: slots.iter().filter(|s| s.kind != SlotKind::Closed).count(),
        points: lobby.setup.points,
        limit: lobby.setup.limit,
        protocol: PROTOCOL,
        build: crate::commands::net::hello::build(),
        os: super::hello::platform(),
        data: local.data.clone(),
        mods: local.mods.clone(),
        more_mods: 0,
        port,
    }
}

/// The game's name before Create Network Game has a name box (phase 4 I): the host's name's game. PROVISIONAL.
pub fn default_name(host: &str) -> String {
    format!("{host}'s game").chars().take(MAX_GAME_NAME).collect()
}

/// An id for this run's game: different for each host process.
pub fn new_id() -> u64 {
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos() as u64);
    let mut h = crate::commands::desync::Fnv::new();
    h.word(nanos);
    h.word(u64::from(std::process::id()));
    h.0
}

/// How long `--find-games` listens before it prints the list.
const FIND_FOR: Duration = Duration::from_secs(3);

/// `--find-games`: the game list without its screen (phase 4 I), for players and the tests.
#[derive(bevy::prelude::Resource)]
pub struct FindGames {
    list: GameList,
    until: Instant,
}

impl FindGames {
    pub fn new() -> std::io::Result<Self> {
        Ok(FindGames { list: GameList::new()?, until: Instant::now() + FIND_FOR })
    }
}

/// Each frame of `--find-games`: listens for `FIND_FOR`, then prints each game with its status and quits.
pub fn find_games(world: &mut bevy::prelude::World) {
    let now = Instant::now();
    let Some(mut find) = world.get_resource_mut::<FindGames>() else { return };
    find.list.update(now);
    if now < find.until {
        return;
    }
    let rows = find.list.rows().to_vec();
    world.remove_resource::<FindGames>();
    println!("--find-games: {} game(s) found", rows.len());
    for r in &rows {
        let i = &r.info;
        let st = status(i, Local::for_map(world, &i.map).as_ref());
        let kind = if i.historical { "Historical" } else { "Open" };
        println!("  {} | {} | {kind} | {}/{} players | {} points, {} ships | {} | join {}", i.name, i.map, i.players, i.max, i.points, i.limit, st.text(), r.addr);
        if let Status::Version(why) = &st {
            why.iter().for_each(|w| println!("      {w}"));
        }
    }
    world.write_message(crate::exit::app_exit(0));
}

#[cfg(test)]
mod tests;
