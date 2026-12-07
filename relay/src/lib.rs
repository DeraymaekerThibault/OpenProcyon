//! The OpenProcyon relay (#833 phase A): every machine connects out to it, so no player opens a port. A host keeps a control
//! connection and gets a game code; a joiner names the code; the host dials a new connection to accept it, and the relay splices
//! the two sockets and copies bytes both ways without reading them. The protocol is in relay/README.md.
//!
//! One thread per connection (two per splice), all state behind one lock that is never held across a socket write, and a janitor
//! thread that expires waiting joiners and unused games. Every limit is in `Config`.
pub mod config;
pub mod json;
mod log;
mod report;

pub use config::Config;

use json::{Json, quote};
use log::Log;
use std::collections::hash_map::RandomState;
use std::collections::{HashMap, VecDeque};
use std::hash::{BuildHasher, Hasher};
use std::io::{self, Read, Write};
use std::net::{IpAddr, Shutdown, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

/// The relay protocol's version (`"relay":1` in every first line and every answer).
pub const VERSION: u64 = 1;
/// Game-code characters: no look-alikes (no 0/O, 1/I).
pub const ALPHABET: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
/// How often the janitor looks for expired joiners and unused games.
const SWEEP: Duration = Duration::from_millis(100);
/// Writes to a peer that stopped reading give up after this (a control line, an answer).
const WRITE_TIMEOUT: Duration = Duration::from_secs(5);
/// Largest read of a splice.
const CHUNK: usize = 16 * 1024;
const STACK: usize = 128 * 1024;

/// A running relay.
pub struct Relay {
    addr: SocketAddr,
}

impl Relay {
    /// Binds `cfg.listen` and serves in background threads.
    pub fn start(cfg: Config) -> io::Result<Relay> {
        cfg.check().map_err(io::Error::other)?;
        let listener = TcpListener::bind(&cfg.listen)?;
        let addr = listener.local_addr()?;
        let log = Log::new(cfg.log_dir.clone())?;
        let shared = Arc::new(Shared { cfg, log, state: Mutex::new(State::default()), started: Instant::now(), random: Random::new() });
        shared.log.event("-", format_args!("started listen={addr} version={VERSION}"));
        let s = shared.clone();
        spawn(move || janitor(s));
        let s = shared.clone();
        spawn(move || report::janitor(s));
        spawn(move || {
            for conn in listener.incoming() {
                match conn {
                    Ok(stream) => admit(&shared, stream),
                    // Out of file descriptors and the like: wait instead of spinning.
                    Err(_) => thread::sleep(SWEEP),
                }
            }
        });
        Ok(Relay { addr })
    }

    pub fn local_addr(&self) -> SocketAddr {
        self.addr
    }
}

fn spawn(f: impl FnOnce() + Send + 'static) {
    // Out of threads is like any refused connection: the stream (moved into `f`) is dropped and closed.
    let _ = thread::Builder::new().stack_size(STACK).spawn(f);
}

struct Shared {
    cfg: Config,
    log: Log,
    state: Mutex<State>,
    started: Instant,
    random: Random,
}

impl Shared {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }
}

#[derive(Default)]
struct State {
    games: HashMap<String, Game>,
    conns: usize,
    conns_by_ip: HashMap<IpAddr, usize>,
    joins_by_ip: HashMap<IpAddr, VecDeque<Instant>>,
    /// When each IP address sent its reports in the last hour.
    reports_by_ip: HashMap<IpAddr, VecDeque<Instant>>,
    /// Reports arriving now, and the bytes they announced (`report::Upload`).
    uploads: usize,
    upload_bytes: u64,
    splices: usize,
    next_id: u64,
}

struct Game {
    /// Tells this game from a later one that got the same code.
    id: u64,
    /// Proves an `accept` comes from the host (anyone may know the code).
    key: String,
    ip: IpAddr,
    info: String,
    /// Left out of `list`: joined by its code only (the host's `"private":true`).
    private: bool,
    control: Arc<Mutex<TcpStream>>,
    next_joiner: u64,
    waiting: HashMap<u64, Waiting>,
    listed: Instant,
    used: Instant,
}

/// A joiner held until the host accepts it. It owns its socket and its connection slot.
struct Waiting {
    lines: Lines,
    _slot: Slot,
    ip: IpAddr,
    since: Instant,
}

/// One open connection counted against the limits until dropped.
struct Slot {
    shared: Arc<Shared>,
    ip: IpAddr,
}

/// Counts a join attempt from `ip` (a join, or an accept without a known code and its key): false, and not counted, when `ip`
/// already made `limit` in the last minute.
fn try_join(joins_by_ip: &mut HashMap<IpAddr, VecDeque<Instant>>, ip: IpAddr, now: Instant, limit: usize) -> bool {
    let tries = joins_by_ip.entry(ip).or_default();
    while tries.front().is_some_and(|t| now.duration_since(*t) >= Duration::from_secs(60)) {
        tries.pop_front();
    }
    let room = tries.len() < limit;
    if room {
        tries.push_back(now);
    }
    room
}

impl Drop for Slot {
    fn drop(&mut self) {
        let mut st = self.shared.state();
        st.conns -= 1;
        if let Some(n) = st.conns_by_ip.get_mut(&self.ip) {
            *n -= 1;
            if *n == 0 {
                st.conns_by_ip.remove(&self.ip);
            }
        }
    }
}

/// Unpredictable numbers without a dependency: SipHash keyed by the process's random `RandomState`, over a counter and the clock.
struct Random {
    keyed: RandomState,
    counter: AtomicU64,
}

impl Random {
    fn new() -> Random {
        Random { keyed: RandomState::new(), counter: AtomicU64::new(0) }
    }
    fn next(&self) -> u64 {
        let mut h = self.keyed.build_hasher();
        h.write_u64(self.counter.fetch_add(1, Ordering::Relaxed));
        h.write_u128(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0));
        h.finish()
    }
    fn code(&self, len: usize) -> String {
        let mut bits = self.next();
        (0..len)
            .map(|_| {
                let c = ALPHABET[(bits % ALPHABET.len() as u64) as usize] as char;
                bits /= ALPHABET.len() as u64;
                c
            })
            .collect()
    }
    fn key(&self) -> String {
        format!("{:016x}{:016x}", self.next(), self.next())
    }
}

/// Reads lines from a socket, keeping the bytes after the line (a splice sends them on).
struct Lines {
    stream: TcpStream,
    buf: Vec<u8>,
}

enum LineError {
    /// Closed, broken or timed out.
    Gone(io::Error),
    TooLong,
    NotText,
}

impl Lines {
    fn new(stream: TcpStream) -> Lines {
        Lines { stream, buf: Vec::new() }
    }

    /// The next line (without its end), read by `deadline`; Ok(None) when the peer closed first.
    fn next(&mut self, cap: usize, deadline: Instant) -> Result<Option<String>, LineError> {
        loop {
            if let Some(end) = self.buf.iter().position(|&b| b == b'\n') {
                if end > cap {
                    return Err(LineError::TooLong);
                }
                let mut line: Vec<u8> = self.buf.drain(..=end).collect();
                line.pop();
                if line.last() == Some(&b'\r') {
                    line.pop();
                }
                return String::from_utf8(line).map(Some).map_err(|_| LineError::NotText);
            }
            if self.buf.len() > cap {
                return Err(LineError::TooLong);
            }
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(LineError::Gone(io::ErrorKind::TimedOut.into()));
            }
            self.stream.set_read_timeout(Some(left)).map_err(LineError::Gone)?;
            let mut chunk = [0; 1024];
            match self.stream.read(&mut chunk) {
                Ok(0) => return Ok(None),
                Ok(n) => self.buf.extend_from_slice(&chunk[..n]),
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(e) => return Err(LineError::Gone(e)),
            }
        }
    }
}

fn send(stream: &TcpStream, line: &str) -> io::Result<()> {
    stream.set_write_timeout(Some(WRITE_TIMEOUT))?;
    let mut s = stream;
    s.write_all(format!("{line}\n").as_bytes())
}

fn error_line(why: &str) -> String {
    format!(r#"{{"relay":{VERSION},"error":{}}}"#, quote(why))
}

fn refuse(stream: &TcpStream, why: &str) {
    let _ = send(stream, &error_line(why));
    let _ = stream.shutdown(Shutdown::Both);
}

fn ok_line() -> String {
    format!(r#"{{"relay":{VERSION},"ok":true}}"#)
}

/// A new connection: counted against the connection limits, then served on its own thread.
fn admit(shared: &Arc<Shared>, stream: TcpStream) {
    let Ok(peer) = stream.peer_addr() else { return };
    let ip = peer.ip();
    {
        let mut st = shared.state();
        let mine = st.conns_by_ip.get(&ip).copied().unwrap_or(0);
        if st.conns >= shared.cfg.conns_total || mine >= shared.cfg.conns_per_ip {
            drop(st);
            shared.log.event("-", format_args!("refused ip={ip} reason=too_many_connections", ip = log::mask(ip)));
            refuse(&stream, "busy");
            return;
        }
        st.conns += 1;
        *st.conns_by_ip.entry(ip).or_default() += 1;
    }
    let slot = Slot { shared: shared.clone(), ip };
    let shared = shared.clone();
    spawn(move || serve(shared, stream, slot));
}

fn serve(shared: Arc<Shared>, stream: TcpStream, slot: Slot) {
    let ip = slot.ip;
    let _ = stream.set_nodelay(true);
    let mut lines = Lines::new(stream);
    let cfg = &shared.cfg;
    let first = lines.next(cfg.max_line, Instant::now() + cfg.first_line);
    // A first line that is not ours (a port scanner, a web browser) is closed without an answer.
    let line = match first {
        Ok(Some(line)) => line,
        Ok(None) => String::new(),
        Err(e) => {
            let why = match e {
                LineError::TooLong => "too_long",
                LineError::NotText => "not_text",
                LineError::Gone(_) => "no_first_line",
            };
            shared.log.event("-", format_args!("dropped ip={ip} reason={why}", ip = log::mask(ip)));
            return;
        }
    };
    let Some(msg) = json::parse(&line).filter(|m| m.get("relay").is_some()) else {
        shared.log.event("-", format_args!("dropped ip={ip} reason=not_relay", ip = log::mask(ip)));
        return;
    };
    let op = msg.get("op").and_then(Json::as_str).unwrap_or("").to_string();
    if msg.get("relay").and_then(Json::as_uint) != Some(VERSION) {
        shared.log.event("-", format_args!("refused ip={ip} op={} reason=version", short(&op), ip = log::mask(ip)));
        refuse(&lines.stream, "version");
        return;
    }
    match op.as_str() {
        "host" => host(&shared, lines, slot, &line, &msg),
        "join" => join(&shared, lines, slot, &msg),
        "accept" => accept(&shared, lines, slot, &msg),
        "list" => list(&shared, &lines.stream, ip),
        "status" => status(&shared, &lines.stream, ip),
        "report" => report::report(&shared, lines, slot, &msg),
        _ => {
            shared.log.event("-", format_args!("refused ip={ip} op={} reason=bad_request", short(&op), ip = log::mask(ip)));
            refuse(&lines.stream, "bad_request");
        }
    }
}

/// An op name from the network as it may appear in the log: short, and only letters.
fn short(op: &str) -> String {
    let s: String = op.chars().filter(char::is_ascii_alphabetic).take(16).collect();
    if s.is_empty() { "?".into() } else { s }
}

/// A game code from the network, if it can be one (case does not matter).
fn code_of(msg: &Json) -> Option<String> {
    let code = msg.get("code")?.as_str()?.to_ascii_uppercase();
    ((4..=6).contains(&code.len()) && code.bytes().all(|b| ALPHABET.contains(&b))).then_some(code)
}

/// The text of `msg`'s `info`, if it is an object.
fn info_of(line: &str, msg: &Json) -> Option<String> {
    let m = msg.member("info")?;
    m.value.is_obj().then(|| line[m.raw.clone()].to_string())
}

fn host(shared: &Arc<Shared>, mut lines: Lines, slot: Slot, line: &str, msg: &Json) {
    let (cfg, ip) = (&shared.cfg, slot.ip);
    let Some(info) = info_of(line, msg) else {
        shared.log.event("-", format_args!("refused ip={ip} op=host reason=bad_request", ip = log::mask(ip)));
        refuse(&lines.stream, "bad_request");
        return;
    };
    let private = msg.get("private") == Some(&Json::Bool(true));
    let Ok(control) = lines.stream.try_clone() else { return };
    let control = Arc::new(Mutex::new(control));
    // Held until the code is sent, so a joiner who found the game in `list` cannot reach the host before its code does. Lock
    // order: a control connection, then the state; nobody holding the state waits for a control connection.
    let first = control.lock().unwrap_or_else(|e| e.into_inner());
    let now = Instant::now();
    let listed = {
        let mut st = shared.state();
        let mine = st.games.values().filter(|g| g.ip == ip).count();
        if st.games.len() >= cfg.games_total || mine >= cfg.games_per_ip {
            Err("too_many_games")
        } else {
            let mut code = shared.random.code(cfg.code_len);
            while st.games.contains_key(&code) {
                code = shared.random.code(cfg.code_len);
            }
            st.next_id += 1;
            let (id, key) = (st.next_id, shared.random.key());
            let game = Game { id, key: key.clone(), ip, info, private, control: control.clone(), next_joiner: 1, waiting: HashMap::new(), listed: now, used: now };
            st.games.insert(code.clone(), game);
            Ok((code, id, key))
        }
    };
    let (code, id, key) = match listed {
        Ok(v) => v,
        Err(why) => {
            drop(first);
            shared.log.event("-", format_args!("refused ip={ip} op=host reason={why}", ip = log::mask(ip)));
            refuse(&lines.stream, why);
            return;
        }
    };
    shared.log.event(&code, format_args!("listed ip={ip}{}", if private { " private" } else { "" }, ip = log::mask(ip)));
    // `"private":true` is echoed only when asked: a host that asked for it learns that this relay keeps its game out of `list`.
    let private = if private { r#","private":true"# } else { "" };
    let answer = format!(r#"{{"relay":{VERSION},"code":{},"key":{}{private}}}"#, quote(&code), quote(&key));
    let sent = send(&first, &answer);
    drop(first);
    let reason = if sent.is_err() { "host_left" } else { control_loop(shared, &mut lines, &control, &code, id) };
    close_game(shared, &code, id, reason, None);
    drop(slot);
}

fn write_control(control: &Mutex<TcpStream>, line: &str) -> io::Result<()> {
    let c = control.lock().unwrap_or_else(|e| e.into_inner());
    send(&c, line)
}

/// Serves a host's control lines until the game ends; returns why.
fn control_loop(shared: &Arc<Shared>, lines: &mut Lines, control: &Mutex<TcpStream>, code: &str, id: u64) -> &'static str {
    let cfg = &shared.cfg;
    loop {
        let line = match lines.next(cfg.max_line, Instant::now() + cfg.control_idle) {
            Ok(Some(line)) => line,
            Ok(None) => return "host_left",
            Err(LineError::Gone(e)) if matches!(e.kind(), io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock) => {
                return "host_silent";
            }
            Err(LineError::Gone(_)) => return "host_left",
            Err(_) => return "bad_request",
        };
        let Some(msg) = json::parse(&line) else { return "bad_request" };
        match msg.get("op").and_then(Json::as_str) {
            Some("ping") => {
                let pong = format!(r#"{{"relay":{VERSION},"pong":true}}"#);
                if write_control(control, &pong).is_err() {
                    return "host_left";
                }
            }
            Some("info") => {
                let Some(info) = info_of(&line, &msg) else { return "bad_request" };
                let mut st = shared.state();
                match st.games.get_mut(code) {
                    Some(g) if g.id == id => {
                        g.info = info;
                        g.used = Instant::now();
                    }
                    // Dropped meanwhile (unused): the janitor closed it already.
                    _ => return "gone",
                }
            }
            Some("close") => return "host_closed",
            _ => return "bad_request",
        }
    }
}

/// Unlists game `code` (if it is still game `id`), turns its waiting joiners away and closes its control connection.
fn close_game(shared: &Arc<Shared>, code: &str, id: u64, reason: &str, tell_host: Option<&str>) {
    let game = {
        let mut st = shared.state();
        match st.games.get(code) {
            Some(g) if g.id == id => st.games.remove(code),
            _ => None,
        }
    };
    let Some(game) = game else { return };
    for (n, w) in game.waiting {
        shared.log.event(code, format_args!("join_refused n={n} ip={} reason=host_left", log::mask(w.ip)));
        refuse(&w.lines.stream, "host_left");
    }
    let c = game.control.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(why) = tell_host {
        let _ = send(&c, &error_line(why));
    }
    let _ = c.shutdown(Shutdown::Both);
    shared.log.event(code, format_args!("closed reason={reason} secs={}", game.listed.elapsed().as_secs()));
}

fn join(shared: &Arc<Shared>, lines: Lines, slot: Slot, msg: &Json) {
    let (cfg, ip) = (&shared.cfg, slot.ip);
    let now = Instant::now();
    let (mut lines, mut slot) = (Some(lines), Some(slot));
    let held = {
        let mut st = shared.state();
        if !try_join(&mut st.joins_by_ip, ip, now, cfg.joins_per_minute) {
            Err("too_many_joins")
        } else {
            match code_of(msg).and_then(|c| st.games.get_mut(&c).map(|g| (c, g))) {
                None => Err("unknown_code"),
                Some((code, g)) => {
                    let n = g.next_joiner;
                    g.next_joiner += 1;
                    g.used = now;
                    let (lines, _slot) = (lines.take().expect("held once"), slot.take().expect("held once"));
                    g.waiting.insert(n, Waiting { lines, _slot, ip, since: now });
                    Ok((code, n, g.control.clone()))
                }
            }
        }
    };
    match held {
        Ok((code, n, control)) => notify_host(shared, &code, n, ip, &control),
        Err(why) => {
            shared.log.event("-", format_args!("refused ip={ip} op=join reason={why}", ip = log::mask(ip)));
            if let Some(lines) = lines {
                refuse(&lines.stream, why);
            }
            drop(slot);
        }
    }
}

fn notify_host(shared: &Arc<Shared>, code: &str, n: u64, ip: IpAddr, control: &Mutex<TcpStream>) {
    shared.log.event(code, format_args!("join n={n} ip={ip}", ip = log::mask(ip)));
    // A host that cannot be told is gone; its control thread notices and closes the game, which turns this joiner away.
    let _ = write_control(control, &format!(r#"{{"relay":{VERSION},"waiting":{n}}}"#));
}

fn accept(shared: &Arc<Shared>, lines: Lines, slot: Slot, msg: &Json) {
    let ip = slot.ip;
    let n = msg.get("n").and_then(Json::as_uint);
    let key = msg.get("key").and_then(Json::as_str).unwrap_or("");
    let code = code_of(msg);
    let taken = {
        let mut guard = shared.state();
        let st = &mut *guard;
        match code.as_ref().and_then(|c| st.games.get_mut(c)).filter(|g| same(g.key.as_bytes(), key.as_bytes())) {
            // An unknown code and a wrong key get the same answer, and count as join attempts: otherwise `accept` would tell
            // anyone, as fast as they can ask, which codes are in use, private ones included.
            None if !try_join(&mut st.joins_by_ip, ip, Instant::now(), shared.cfg.joins_per_minute) => Err("too_many_joins"),
            None => Err("wrong_key"),
            Some(g) => match n.and_then(|n| g.waiting.remove(&n)) {
                None => Err("not_waiting"),
                Some(w) => {
                    g.used = Instant::now();
                    st.splices += 1;
                    Ok(w)
                }
            },
        }
    };
    let code = code.unwrap_or_else(|| "-".into());
    match taken {
        Err(why) => {
            shared.log.event(&code, format_args!("refused ip={ip} op=accept reason={why}", ip = log::mask(ip)));
            refuse(&lines.stream, why);
        }
        Ok(joiner) => {
            splice(shared, &code, n.unwrap_or(0), lines, joiner);
            shared.state().splices -= 1;
            drop(slot);
        }
    }
}

/// Compares two keys in a time that does not depend on where they differ.
fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0, |acc, (x, y)| acc | (x ^ y)) == 0
}

fn list(shared: &Arc<Shared>, stream: &TcpStream, ip: IpAddr) {
    let (games, n) = {
        let st = shared.state();
        let mut rows: Vec<_> = st.games.iter().filter(|(_, g)| !g.private).collect();
        rows.sort_by(|a, b| a.0.cmp(b.0));
        let games: Vec<String> = rows.iter().map(|(code, g)| format!(r#"{{"code":{},"info":{}}}"#, quote(code), g.info)).collect();
        (games.join(","), rows.len())
    };
    shared.log.event("-", format_args!("list ip={ip} games={n}", ip = log::mask(ip)));
    let _ = send(stream, &format!(r#"{{"relay":{VERSION},"games":[{games}]}}"#));
    let _ = stream.shutdown(Shutdown::Both);
}

fn status(shared: &Arc<Shared>, stream: &TcpStream, ip: IpAddr) {
    let line = {
        let st = shared.state();
        let waiting: usize = st.games.values().map(|g| g.waiting.len()).sum();
        format!(
            r#"{{"relay":{VERSION},"games":{},"waiting":{waiting},"splices":{},"connections":{},"uptime":{}}}"#,
            st.games.len(),
            st.splices,
            st.conns,
            shared.started.elapsed().as_secs()
        )
    };
    shared.log.event("-", format_args!("status ip={ip}", ip = log::mask(ip)));
    let _ = send(stream, &line);
    let _ = stream.shutdown(Shutdown::Both);
}

/// Expires joiners the host did not accept in time and games nobody used for too long.
fn janitor(shared: Arc<Shared>) {
    let cfg = &shared.cfg;
    loop {
        thread::sleep(SWEEP);
        let now = Instant::now();
        let (mut expired, mut unused) = (Vec::new(), Vec::new());
        {
            let mut st = shared.state();
            for (code, g) in st.games.iter_mut() {
                if now.duration_since(g.used) >= cfg.lobby_unused {
                    unused.push((code.clone(), g.id));
                    continue;
                }
                let late: Vec<u64> = g.waiting.iter().filter(|(_, w)| now.duration_since(w.since) >= cfg.join_wait).map(|(n, _)| *n).collect();
                for n in late {
                    if let Some(w) = g.waiting.remove(&n) {
                        expired.push((code.clone(), n, w));
                    }
                }
            }
            st.joins_by_ip.retain(|_, tries| tries.back().is_some_and(|t| now.duration_since(*t) < Duration::from_secs(60)));
            st.reports_by_ip.retain(|_, sent| sent.back().is_some_and(|t| now.duration_since(*t) < Duration::from_secs(60 * 60)));
        }
        for (code, n, w) in expired {
            shared.log.event(&code, format_args!("join_refused n={n} ip={} reason=no_answer", log::mask(w.ip)));
            refuse(&w.lines.stream, "no_answer");
        }
        for (code, id) in unused {
            close_game(&shared, &code, id, "unused", Some("unused"));
        }
    }
}

/// Copies bytes between the host's accept connection and the joiner until both directions ended, or the splice goes idle, then logs it.
fn splice(shared: &Arc<Shared>, code: &str, n: u64, host: Lines, joiner: Waiting) {
    let started = Instant::now();
    let (h, j) = (host.stream, joiner.lines.stream);
    shared.log.event(code, format_args!("splice_opened n={n} host={} joiner={}", h.peer_addr().map(|a| log::mask(a.ip()).to_string()).unwrap_or_default(), log::mask(joiner.ip)));
    let _ = j.set_nodelay(true);
    if send(&h, &ok_line()).is_err() || send(&j, &ok_line()).is_err() {
        let _ = h.shutdown(Shutdown::Both);
        let _ = j.shutdown(Shutdown::Both);
        shared.log.event(code, format_args!("splice_closed n={n} reason=error up=0 down=0 secs=0"));
        return;
    }
    let link = Arc::new(Link { started, last: AtomicU64::new(0), stop: AtomicBool::new(false), reason: OnceLock::new() });
    let (cfg, h2, j2) = (shared.cfg.clone(), h.try_clone(), j.try_clone());
    let (Ok(h2), Ok(j2)) = (h2, j2) else {
        let _ = h.shutdown(Shutdown::Both);
        let _ = j.shutdown(Shutdown::Both);
        return;
    };
    // Joiner to host on a second thread, host to joiner on this one. Bytes read past each first line go first.
    let (link2, cfg2, up_first) = (link.clone(), cfg.clone(), joiner.lines.buf);
    let up = spawn_up(move || pump(&j2, &h2, up_first, &link2, &cfg2, "joiner_closed"));
    // Without the joiner-to-host thread the splice cannot work: end it now, not after the host's direction ran dry.
    let (up, down) = match up {
        Ok(t) => {
            let down = pump(&h, &j, host.buf, &link, &cfg, "host_closed");
            (t.join().unwrap_or(0), down)
        }
        Err(_) => {
            link.end("error", &h, &j);
            (0, 0)
        }
    };
    let reason = link.reason.get().copied().unwrap_or("closed");
    shared.log.event(code, format_args!("splice_closed n={n} reason={reason} up={up} down={down} secs={}", started.elapsed().as_secs()));
    drop(joiner._slot);
}

/// Starts a splice's joiner-to-host thread. Tests make it fail, as it does when the machine is out of threads.
fn spawn_up(f: impl FnOnce() -> u64 + Send + 'static) -> io::Result<thread::JoinHandle<u64>> {
    #[cfg(test)]
    if tests::FAIL_UP.load(Ordering::SeqCst) {
        return Err(io::Error::other("no thread (test)"));
    }
    thread::Builder::new().stack_size(STACK).spawn(f)
}

/// What the two directions of a splice share.
struct Link {
    started: Instant,
    /// Milliseconds from `started` to the last byte either way.
    last: AtomicU64,
    stop: AtomicBool,
    /// Why the splice ended: the first direction to end says.
    reason: OnceLock<&'static str>,
}

impl Link {
    fn now_ms(&self) -> u64 {
        self.started.elapsed().as_millis() as u64
    }
    fn end(&self, why: &'static str, a: &TcpStream, b: &TcpStream) {
        let _ = self.reason.set(why);
        self.stop.store(true, Ordering::SeqCst);
        let _ = a.shutdown(Shutdown::Both);
        let _ = b.shutdown(Shutdown::Both);
    }
}

/// One direction of a splice, capped to `cfg.bandwidth`; returns the bytes it carried. At the end of `src` the other end only
/// stops receiving (a half close), so the other direction carries on.
fn pump(src: &TcpStream, dst: &TcpStream, first: Vec<u8>, link: &Link, cfg: &Config, eof: &'static str) -> u64 {
    let mut bucket = Bucket::new(cfg.bandwidth, cfg.burst);
    let mut carried = 0u64;
    let mut out = dst;
    if !first.is_empty() {
        bucket.take(first.len());
        if out.write_all(&first).is_err() {
            link.end("error", src, dst);
            return 0;
        }
        carried += first.len() as u64;
    }
    let tick = (cfg.splice_idle / 4).clamp(Duration::from_millis(10), Duration::from_secs(1));
    let _ = src.set_read_timeout(Some(tick));
    let _ = dst.set_write_timeout(Some(cfg.splice_idle));
    let size = if cfg.bandwidth > 0 { CHUNK.min(cfg.burst as usize).max(1) } else { CHUNK };
    let mut buf = vec![0; size];
    let mut input = src;
    loop {
        if link.stop.load(Ordering::SeqCst) {
            return carried;
        }
        match input.read(&mut buf) {
            Ok(0) => {
                let _ = link.reason.set(eof);
                let _ = dst.shutdown(Shutdown::Write);
                return carried;
            }
            Ok(k) => {
                bucket.take(k);
                if out.write_all(&buf[..k]).is_err() {
                    link.end("error", src, dst);
                    return carried;
                }
                carried += k as u64;
                link.last.store(link.now_ms(), Ordering::SeqCst);
            }
            Err(e) if matches!(e.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut) => {
                let idle = link.now_ms().saturating_sub(link.last.load(Ordering::SeqCst));
                if idle >= cfg.splice_idle.as_millis() as u64 {
                    link.end("idle", src, dst);
                    return carried;
                }
            }
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(_) => {
                if !link.stop.load(Ordering::SeqCst) {
                    link.end("error", src, dst);
                }
                return carried;
            }
        }
    }
}

/// A token bucket: `rate` bytes a second, up to `burst` saved; 0 = no cap. Taking more than there is sleeps until it is paid.
struct Bucket {
    rate: f64,
    burst: f64,
    tokens: f64,
    last: Instant,
}

impl Bucket {
    fn new(rate: u64, burst: u64) -> Bucket {
        Bucket { rate: rate as f64, burst: burst as f64, tokens: burst as f64, last: Instant::now() }
    }
    fn take(&mut self, n: usize) {
        if self.rate == 0.0 {
            return;
        }
        let now = Instant::now();
        self.tokens = (self.tokens + now.duration_since(self.last).as_secs_f64() * self.rate).min(self.burst);
        self.last = now;
        self.tokens -= n as f64;
        if self.tokens < 0.0 {
            thread::sleep(Duration::from_secs_f64(-self.tokens / self.rate));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader};

    /// Makes `spawn_up` fail. Only `a_splice_without_its_second_thread_ends_at_once` splices in this binary.
    pub(super) static FAIL_UP: AtomicBool = AtomicBool::new(false);

    #[test]
    fn a_splice_without_its_second_thread_ends_at_once() {
        FAIL_UP.store(true, Ordering::SeqCst);
        let relay = Relay::start(Config { listen: "127.0.0.1:0".into(), splice_idle: Duration::from_secs(30), ..Config::default() }).unwrap();
        let open = |first: &str| {
            let mut s = TcpStream::connect(relay.local_addr()).unwrap();
            s.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
            s.write_all(
                format!(
                    "{first}
"
                )
                .as_bytes(),
            )
            .unwrap();
            BufReader::new(s)
        };
        let line = |r: &mut BufReader<TcpStream>| {
            let mut l = String::new();
            r.read_line(&mut l).unwrap_or(0);
            json::parse(&l)
        };
        let mut control = open(r#"{"relay":1,"op":"host","info":{}}"#);
        let answer = line(&mut control).unwrap();
        let (code, key) = (answer.get("code").and_then(Json::as_str).unwrap().to_string(), answer.get("key").and_then(Json::as_str).unwrap().to_string());
        let mut joiner = open(&format!(r#"{{"relay":1,"op":"join","code":"{code}"}}"#));
        assert!(line(&mut control).unwrap().get("waiting").is_some());
        let mut host = open(&format!(r#"{{"relay":1,"op":"accept","code":"{code}","n":1,"key":"{key}"}}"#));
        assert_eq!(line(&mut host).unwrap().get("ok"), Some(&Json::Bool(true)));
        assert_eq!(line(&mut joiner).unwrap().get("ok"), Some(&Json::Bool(true)));
        // Neither side sends: before the fix the host's direction waited for the 30 s idle limit while no joiner byte could pass.
        let start = Instant::now();
        assert_eq!(line(&mut joiner), None, "the joiner's end is closed");
        assert_eq!(line(&mut host), None, "the host's end is closed");
        assert!(start.elapsed() < Duration::from_secs(5), "{:?}", start.elapsed());
    }

    #[test]
    fn codes_use_the_alphabet() {
        let r = Random::new();
        for len in 4..=6 {
            let c = r.code(len);
            assert_eq!(c.len(), len);
            assert!(c.bytes().all(|b| ALPHABET.contains(&b)), "{c}");
        }
        assert!(!ALPHABET.iter().any(|b| b"01OI".contains(b)));
        assert_ne!(r.key(), r.key());
    }

    #[test]
    fn code_of_normalises_and_refuses() {
        let code = |s: &str| code_of(&json::parse(&format!(r#"{{"code":{}}}"#, quote(s))).unwrap());
        assert_eq!(code("k7qx"), Some("K7QX".into()));
        assert_eq!(code("K0QX"), None);
        assert_eq!(code("K7Q"), None);
        assert_eq!(code("K7QXK7Q"), None);
        assert_eq!(code("../x"), None);
    }

    #[test]
    fn keys_compare() {
        assert!(same(b"abc", b"abc"));
        assert!(!same(b"abc", b"abd"));
        assert!(!same(b"abc", b"ab"));
    }

    #[test]
    fn short_ops() {
        assert_eq!(short("host"), "host");
        assert_eq!(short("a b\nc=d"), "abcd");
        assert_eq!(short(""), "?");
    }
}
