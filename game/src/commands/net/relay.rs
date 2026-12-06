//! The game's side of the relay (#833 phase A): internet matches without opening a port. Every machine connects *out* to the relay
//! server (`relay/`, protocol in relay/README.md); the relay splices a joining machine's socket to one the host dialled for it, and
//! the match then runs on those streams exactly as on a LAN (`net.rs`).
//!
//! - Hosting (`host`, `Control`): a control connection sends `host` with the lobby's `GameInfo` and gets the game code and a secret
//!   key. A thread keeps it: an `info` line when the lobby changes, a ping every `PING_EVERY`, and for each `waiting` a new
//!   connection that sends `accept` (with the key), reads the relay's ok line and becomes an `Event::Connected`, as an accepted
//!   socket does on a LAN. Dropping the `Control` (the Launch, leaving the lobby) sends `close`; spliced streams keep running.
//! - Joining (`join`): `join <code>`, the relay's ok line or refusal, then the usual `ask` (`net::ask`).
//!
//! The relay is not trusted (#833 Security): every line it sends is capped at `MAX_ANSWER`, parsed as JSON and checked; a line that is
//! not one of its answers ends that connection, never the program, and nothing it sends is used as a path or run. The key is kept in
//! memory only and never shown or logged.
use super::discovery::GameInfo;
use super::reach;
use super::transport::{Event, spawn};
use bevy::log::{info, warn};
use serde_json::{Value, json};
use std::io::{ErrorKind, Read, Write};
use std::net::{Shutdown, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// The relay protocol's version (`"relay":1` in every line both ways).
pub const VERSION: u64 = 1;
/// Longest line read from the relay: its answers are a few dozen bytes; the relay's own cap on what it reads is 4096 bytes.
const MAX_ANSWER: usize = 4096;
/// Longest line sent to it (a host's first line and `info`): the relay's default `max_line`, so a lobby with many mods still lists.
const MAX_SENT: usize = 4000;
/// A host pings its control connection this often; the relay drops one silent for 60 s (`control_idle_secs`). PROVISIONAL.
const PING_EVERY: Duration = Duration::from_secs(10);
/// How long a dial of the relay may take, and how long the host waits for its answer to `host` or `accept`. PROVISIONAL.
const DIAL_FOR: Duration = Duration::from_secs(5);
/// How long a joining machine waits for the relay's ok: the relay holds it up to 10 s (`join_wait_secs`) for the host. PROVISIONAL.
const JOIN_ANSWER_FOR: Duration = Duration::from_secs(20);
/// Most `accept` connections a host dials at once: a lying relay that floods `waiting` cannot make it open sockets without end (the
/// host keeps at most `transport::MAX_LINKS` links anyway). PROVISIONAL.
const MAX_ACCEPTING: usize = 8;
/// How often the control thread looks at its socket and at what the game asked of it (an `info`, the close).
const POLL: Duration = Duration::from_millis(100);

/// A game code as a player types it: 4 to 6 letters and digits, any case (the relay's alphabet has no 0/O or 1/I, but a code is
/// only checked for shape here; the relay says whether it exists). None for anything else, which never goes on the wire.
pub fn clean_code(code: &str) -> Option<String> {
    let code = code.trim().to_ascii_uppercase();
    ((4..=6).contains(&code.len()) && code.bytes().all(|b| b.is_ascii_alphanumeric())).then_some(code)
}

/// The code of an invite link `openprocyon://join/<code>` (#833 phase B; the scheme in any case, one `/` after the code allowed), its
/// letters from the relay's alphabet. None for any other text: a link only ever joins a game.
pub fn link_code(link: &str) -> Option<String> {
    let prefix = "openprocyon://join/";
    let head = link.get(..prefix.len()).filter(|h| h.eq_ignore_ascii_case(prefix))?;
    let rest = &link[head.len()..];
    let code = rest.strip_suffix('/').unwrap_or(rest);
    let code = clean_code(code).filter(|c| c.len() == code.len())?;
    code.bytes().all(|b| !b"01OI".contains(&b)).then_some(code)
}

/// What a relay's refusal (`{"error":<reason>}`) means to the player. The reason is matched against the known ones; anything else is
/// shown cut and stripped to letters, digits and underscores (a hostile relay's text never reaches the screen as it is).
pub fn refusal_text(reason: &str, code: Option<&str>) -> String {
    let code = code.map_or(String::new(), |c| format!(" {c}"));
    match reason {
        "version" => "the relay speaks another version of the relay protocol: update the game".into(),
        "unknown_code" => format!("No game has the code{code}. It may have started or closed, or the code is mistyped."),
        "host_left" => "the host left before letting this machine in".into(),
        "no_answer" => "the host did not answer: it may have lost its connection to the relay".into(),
        "busy" => "the relay is busy (too many connections): try again later".into(),
        "too_many_joins" => "too many join attempts from this address: wait a minute and try again".into(),
        "too_many_games" => "the relay lists too many games: try again later".into(),
        "bad_request" => "the relay did not understand this game's request: update the game".into(),
        "wrong_key" | "not_waiting" => format!("the relay refused the host's accept ({reason})"),
        "unused" => "the relay dropped the game: it went unused too long".into(),
        other => {
            let shown: String = other.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '_').take(32).collect();
            format!("the relay refused ({shown})")
        }
    }
}

/// One line from the relay as JSON: its version checked, or why not. `Err` carries a sentence for the log or the player.
fn answer(line: &[u8], code: Option<&str>) -> Result<serde_json::Map<String, Value>, String> {
    answer_with(line, |reason| refusal_text(reason, code))
}

/// `answer`, with a refusal's reason (its `error`) put in words by `words`.
fn answer_with(line: &[u8], words: impl Fn(&str) -> String) -> Result<serde_json::Map<String, Value>, String> {
    let Ok(Value::Object(map)) = serde_json::from_slice::<Value>(line) else { return Err("the relay sent a line that is not its answer".into()) };
    if map.get("relay").and_then(Value::as_u64) != Some(VERSION) {
        return Err("the relay speaks another version of the relay protocol: update the game".into());
    }
    if let Some(reason) = map.get("error") {
        return Err(words(reason.as_str().unwrap_or("?")));
    }
    Ok(map)
}

/// Reads one line of at most `MAX_ANSWER` bytes from `stream` by `deadline`, one byte at a time: the stream goes on to the match,
/// so nothing after the line may be read here.
fn read_line(stream: &TcpStream, deadline: Instant) -> Result<Vec<u8>, String> {
    let mut line = Vec::new();
    let mut byte = [0u8];
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err("the relay did not answer in time".into());
        }
        stream.set_read_timeout(Some(left)).map_err(|e| e.to_string())?;
        match (&*stream).read(&mut byte) {
            Ok(0) => return Err("the relay closed the connection without an answer".into()),
            Ok(_) if byte[0] == b'\n' => return Ok(line),
            Ok(_) if line.len() >= MAX_ANSWER => return Err("the relay's answer is too long".into()),
            Ok(_) => line.push(byte[0]),
            Err(e) if e.kind() == ErrorKind::Interrupted => {}
            Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => return Err("the relay did not answer in time".into()),
            Err(e) => return Err(format!("the connection to the relay broke ({e})")),
        }
    }
}

/// Sends `line` (a JSON value) and its end.
fn send(stream: &TcpStream, line: &Value) -> Result<(), String> {
    let mut bytes = serde_json::to_vec(line).map_err(|e| e.to_string())?;
    bytes.push(b'\n');
    let _ = stream.set_write_timeout(Some(DIAL_FOR));
    (&*stream).write_all(&bytes).map_err(|e| format!("the connection to the relay broke ({e})"))
}

/// Dials the relay once (a host does not wait for a relay that is down: it hosts on the LAN instead).
fn dial(relay: &str) -> Result<TcpStream, String> {
    let stream = reach(relay, Duration::ZERO).map_err(|e| e.replace("the host", "the relay"))?;
    let _ = stream.set_nodelay(true);
    Ok(stream)
}

/// The line `{"relay":1,...,<field>:info}` with `info`'s mod list cut until it fits `MAX_SENT` (as `discovery::answer` fits a
/// datagram); none when even no mods do not fit.
fn with_info(mut line: Value, field: &str, mut info: GameInfo) -> Option<Value> {
    loop {
        line[field] = serde_json::to_value(&info).ok()?;
        if serde_json::to_vec(&line).ok()?.len() < MAX_SENT {
            return Some(line);
        }
        info.mods.pop()?;
        info.more_mods += 1;
    }
}

// ---- Joining -------------------------------------------------------------------------------------------------------------------

/// Joins the game `code` through the relay at `relay` (`host:port`), trying to reach the relay for up to `patience`: the stream once
/// the relay spliced it to the host (the caller then sends `ask`), or why not, in words for the player.
pub fn join(relay: &str, code: &str, patience: Duration) -> Result<TcpStream, String> {
    let code = clean_code(code).ok_or_else(|| format!("{code:?} is not a game code (4 to 6 letters and digits)"))?;
    let stream = reach(relay, patience).map_err(|e| e.replace("the host", "the relay"))?;
    let _ = stream.set_nodelay(true);
    send(&stream, &json!({"relay": VERSION, "op": "join", "code": code}))?;
    let line = read_line(&stream, Instant::now() + JOIN_ANSWER_FOR)?;
    let map = answer(&line, Some(&code))?;
    if map.get("ok") != Some(&Value::Bool(true)) {
        return Err("the relay sent a line that is not its answer".into());
    }
    stream.set_read_timeout(None).map_err(|e| e.to_string())?;
    info!("network: the relay joined this machine to game {code}");
    Ok(stream)
}

// ---- Hosting -------------------------------------------------------------------------------------------------------------------

/// A game listed on the relay: its control connection, code and key, before its thread starts (`Control::start`).
pub struct Hosted {
    stream: TcpStream,
    relay: String,
    pub code: String,
    key: String,
    /// Asked to be private (phase B) and the relay said it keeps the game out of its list. A relay older than private games
    /// ignores the ask and lists the game: then this is false (relay/README.md).
    pub private: bool,
}

/// Lists a game on the relay at `relay` with the lobby's `info` so far, `private`ly (out of the relay's list, joined by code only)
/// or not: its code and key, or why not (the relay is down, refused, or answered something else). One try, `DIAL_FOR` each for
/// the dial and the answer.
pub fn host(relay: &str, info: GameInfo, private: bool) -> Result<Hosted, String> {
    let stream = dial(relay)?;
    let mut first = json!({"relay": VERSION, "op": "host"});
    if private {
        first["private"] = Value::Bool(true);
    }
    let line = with_info(first, "info", info).ok_or("the game's info does not fit a relay line")?;
    send(&stream, &line)?;
    let map = answer(&read_line(&stream, Instant::now() + DIAL_FOR)?, None)?;
    let code = map.get("code").and_then(Value::as_str).and_then(clean_code);
    // The key is echoed in every accept: hex only, and short, so a lying relay cannot make the host send something else.
    let key = map.get("key").and_then(Value::as_str).filter(|k| !k.is_empty() && k.len() <= 64 && k.bytes().all(|b| b.is_ascii_hexdigit()));
    let (Some(code), Some(key)) = (code, key) else { return Err("the relay sent a line that is not its answer".into()) };
    let private = private && map.get("private") == Some(&Value::Bool(true));
    Ok(Hosted { stream, relay: relay.to_string(), code, key: key.to_string(), private })
}

// ---- Reports -------------------------------------------------------------------------------------------------------------------

/// How long the relay may take to store a report once its bytes are sent (its own `report_secs` is 120 s). PROVISIONAL.
const REPORT_FOR: Duration = Duration::from_secs(150);

/// Sends a report (`crate::report`) to the relay at `relay`, labelled with the match's `code` and this machine's `player`: the id
/// the relay stored it under, or why not, in words for the player. Blocks: run it on a thread (`send_report`).
pub fn report(relay: &str, code: Option<&str>, player: Option<u8>, body: &[u8]) -> Result<String, String> {
    let stream = dial(relay)?;
    let mut first = json!({"relay": VERSION, "op": "report", "bytes": body.len()});
    if let Some(code) = code.and_then(clean_code) {
        first["code"] = Value::String(code);
    }
    if let Some(player) = player {
        first["player"] = Value::from(player);
    }
    send(&stream, &first)?;
    let ready = answer_with(&read_line(&stream, Instant::now() + DIAL_FOR)?, report_refusal)?;
    if ready.get("ready") != Some(&Value::Bool(true)) {
        return Err("the relay sent a line that is not its answer".into());
    }
    let _ = stream.set_write_timeout(Some(REPORT_FOR));
    (&stream).write_all(body).map_err(|e| format!("the connection to the relay broke ({e})"))?;
    let done = answer_with(&read_line(&stream, Instant::now() + REPORT_FOR)?, report_refusal)?;
    // The id is shown to the player: the relay's file name, letters, digits and dashes only.
    let id = done.get("report").and_then(Value::as_str).filter(|id| !id.is_empty() && id.len() <= 64 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'));
    match (done.get("ok"), id) {
        (Some(Value::Bool(true)), Some(id)) => Ok(id.to_string()),
        _ => Err("the relay sent a line that is not its answer".into()),
    }
}

/// A refusal of a report (the relay's `error` reason) in the player's words (`refusal_text` words the match ones).
fn report_refusal(reason: &str) -> String {
    match reason {
        "reports_off" => "this relay does not take reports".into(),
        "too_large" => "the report is larger than the relay takes".into(),
        "too_many_reports" => "too many reports from this address: try again in an hour".into(),
        "full" => "the relay has no room for reports now: try again later".into(),
        "too_slow" | "cut_off" => "the report did not reach the relay whole: try again".into(),
        "store_failed" => "the relay could not store the report: try again later".into(),
        "bad_request" => "this relay does not take reports (it is older than reports)".into(),
        _ => refusal_text(reason, None),
    }
}

/// Sends `body` on a thread: the answer comes on the receiver.
pub fn send_report(relay: String, code: Option<String>, player: Option<u8>, body: Vec<u8>) -> std::sync::mpsc::Receiver<Result<String, String>> {
    let (tx, rx) = std::sync::mpsc::channel();
    let failed = tx.clone();
    if !spawn("report", move || {
        let _ = tx.send(report(&relay, code.as_deref(), player, &body));
    }) {
        let _ = failed.send(Err("the game could not start sending the report".into()));
    }
    rx
}

// ---- Finding -------------------------------------------------------------------------------------------------------------------

/// Longest answer to `list` read: a full relay (`games_total` 200 by default) of games with long mod lists fits. Past it the
/// answer is refused whole (a lying relay cannot make the game read without end). PROVISIONAL.
const MAX_LIST: u64 = 1 << 20;

/// The games the relay at `relay` lists (`list`): each one's code and `GameInfo`, at most `discovery::MAX_ROWS`; rows that are
/// not a code and a `GameInfo` are left out. Or why the relay cannot be asked, in words for the player.
pub fn list(relay: &str) -> Result<Vec<(String, GameInfo)>, String> {
    let stream = dial(relay)?;
    send(&stream, &json!({"relay": VERSION, "op": "list"}))?;
    let deadline = Instant::now() + DIAL_FOR;
    let mut bytes = Vec::new();
    let mut chunk = [0u8; 8192];
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err("the relay did not answer in time".into());
        }
        stream.set_read_timeout(Some(left)).map_err(|e| e.to_string())?;
        match (&stream).read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => bytes.extend_from_slice(&chunk[..n]),
            Err(e) if e.kind() == ErrorKind::Interrupted => {}
            Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => return Err("the relay did not answer in time".into()),
            Err(e) => return Err(format!("the connection to the relay broke ({e})")),
        }
        if bytes.len() as u64 > MAX_LIST {
            return Err("the relay's list is too long".into());
        }
    }
    games_of(bytes.strip_suffix(b"\n").unwrap_or(&bytes))
}

/// The rows of a `list` answer (`list`).
fn games_of(line: &[u8]) -> Result<Vec<(String, GameInfo)>, String> {
    let map = answer(line, None)?;
    let Some(Value::Array(games)) = map.get("games") else { return Err("the relay sent a line that is not its answer".into()) };
    Ok(games
        .iter()
        .filter_map(|g| {
            let code = g.get("code").and_then(Value::as_str).and_then(clean_code)?;
            let info = serde_json::from_value::<GameInfo>(g.get("info")?.clone()).ok()?;
            Some((code, info))
        })
        .take(super::discovery::MAX_ROWS)
        .collect())
}

/// The game list's internet half: asks the relay for its games every `discovery::QUERY_EVERY` (and at once on Refresh), one
/// `list` at a time on a thread, and keeps the last answer.
pub struct Finder {
    relay: String,
    answers: Option<Mutex<std::sync::mpsc::Receiver<Result<Vec<(String, GameInfo)>, String>>>>,
    next: Option<Instant>,
    games: Vec<(String, GameInfo)>,
    down: Option<String>,
}

impl Finder {
    pub fn new(relay: String) -> Self {
        Finder { relay, answers: None, next: None, games: vec![], down: None }
    }

    /// Refresh: the next `update` asks at once (unless a question is on its way).
    pub fn refresh(&mut self) {
        self.next = None;
    }

    /// Asks when it is time and takes in the answer that came. Call it every frame.
    pub fn update(&mut self, now: Instant) {
        if let Some(rx) = &self.answers {
            let Ok(rx) = rx.lock() else { return };
            match rx.try_recv() {
                Ok(Ok(games)) => (self.games, self.down) = (games, None),
                Ok(Err(why)) => (self.games, self.down) = (vec![], Some(why)),
                Err(std::sync::mpsc::TryRecvError::Empty) => return,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => (self.games, self.down) = (vec![], Some("the relay could not be asked".into())),
            }
            drop(rx);
            self.answers = None;
        }
        if self.next.is_some_and(|t| now < t) {
            return;
        }
        let (tx, rx) = std::sync::mpsc::channel();
        let relay = self.relay.clone();
        if spawn("net-relay-list", move || {
            let _ = tx.send(list(&relay));
        }) {
            self.answers = Some(Mutex::new(rx));
        }
        self.next = Some(now + super::discovery::QUERY_EVERY);
    }

    /// The games the relay listed last time it answered (none while it is unreachable).
    pub fn games(&self) -> &[(String, GameInfo)] {
        &self.games
    }

    /// Why the relay could not be asked the last time (none while it answers).
    pub fn down(&self) -> Option<&str> {
        self.down.as_deref()
    }
}

/// What the game asks of the control thread.
#[derive(Default)]
struct Asks {
    /// The lobby changed: the `GameInfo` to send.
    info: Mutex<Option<GameInfo>>,
    /// Send `close` and end (the Launch, or the host left the lobby).
    close: AtomicBool,
    /// The control connection ended (the relay closed it or sent something wrong): no more joiners come this way.
    ended: AtomicBool,
}

/// A host's control connection to the relay, kept by a thread (module doc). Dropping it unlists the game.
pub struct Control {
    asks: Arc<Asks>,
    code: String,
    /// The last info sent or queued (`set_info` sends only changes).
    last: Option<GameInfo>,
}

impl Control {
    /// Starts the control thread of `hosted`: each joiner the relay announces becomes an `Event::Connected` on `tx`.
    pub(super) fn start(hosted: Hosted, tx: Sender<Event>) -> Option<Control> {
        let asks = Arc::new(Asks::default());
        let code = hosted.code.clone();
        let theirs = asks.clone();
        spawn("net-relay", move || control(hosted, theirs, tx)).then_some(Control { asks, code, last: None })
    }

    /// The game code players join with.
    pub fn code(&self) -> &str {
        &self.code
    }

    /// The lobby as the relay's game list should show it (sent when it changed).
    pub fn set_info(&mut self, info: GameInfo) {
        if self.last.as_ref() == Some(&info) {
            return;
        }
        self.last = Some(info.clone());
        if let Ok(mut i) = self.asks.info.lock() {
            *i = Some(info);
        }
    }

    /// The control connection ended: joiners cannot reach this game through the relay any more.
    pub fn ended(&self) -> bool {
        self.asks.ended.load(Ordering::Relaxed)
    }
}

impl Drop for Control {
    fn drop(&mut self) {
        self.asks.close.store(true, Ordering::Relaxed);
    }
}

/// The control thread (module doc). Ends when the game asks (`close`), the relay closes, or the relay sends a line that is not one
/// of its control answers.
fn control(hosted: Hosted, asks: Arc<Asks>, tx: Sender<Event>) {
    let Hosted { stream, relay, code, key, .. } = hosted;
    let accepting = Arc::new(AtomicUsize::new(0));
    let mut buf: Vec<u8> = Vec::new();
    let mut last_sent = Instant::now();
    let _ = stream.set_read_timeout(Some(POLL));
    let why = 'run: loop {
        if asks.close.load(Ordering::Relaxed) {
            let _ = send(&stream, &json!({"op": "close"}));
            break "the game launched or its host left";
        }
        let info = asks.info.lock().ok().and_then(|mut i| i.take());
        if let Some(info) = info {
            let Some(line) = with_info(json!({"op": "info"}), "info", info) else { break "the game's info does not fit a relay line" };
            if send(&stream, &line).is_err() {
                break "the connection to the relay broke";
            }
            last_sent = Instant::now();
        }
        if last_sent.elapsed() >= PING_EVERY {
            if send(&stream, &json!({"op": "ping"})).is_err() {
                break "the connection to the relay broke";
            }
            last_sent = Instant::now();
        }
        let mut chunk = [0u8; 512];
        match (&stream).read(&mut chunk) {
            Ok(0) => break "the relay closed the connection",
            Ok(n) => buf.extend_from_slice(&chunk[..n]),
            Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut | ErrorKind::Interrupted) => {}
            Err(_) => break "the connection to the relay broke",
        }
        while let Some(end) = buf.iter().position(|&b| b == b'\n') {
            let line: Vec<u8> = buf.drain(..=end).collect();
            let map = match answer(&line[..line.len() - 1], None) {
                Ok(map) => map,
                Err(why) => {
                    warn!("network: relay game {code}: {why}");
                    break 'run "the relay ended the listing";
                }
            };
            if map.get("pong") == Some(&Value::Bool(true)) {
                continue;
            }
            let Some(n) = map.get("waiting").and_then(Value::as_u64) else { break 'run "the relay sent a line that is not its answer" };
            if accepting.load(Ordering::Relaxed) >= MAX_ACCEPTING {
                warn!("network: relay game {code}: joiner {n} not accepted, {MAX_ACCEPTING} accepts are under way");
                continue;
            }
            accepting.fetch_add(1, Ordering::Relaxed);
            let (relay, code, key, tx, count) = (relay.clone(), code.clone(), key.clone(), tx.clone(), accepting.clone());
            let started = spawn("net-relay-accept", move || {
                match accept(&relay, &code, &key, n) {
                    Ok(stream) => {
                        let _ = tx.send(Event::Connected(stream));
                    }
                    Err(why) => warn!("network: relay game {code}: joiner {n} not accepted: {why}"),
                }
                count.fetch_sub(1, Ordering::Relaxed);
            });
            if !started {
                accepting.fetch_sub(1, Ordering::Relaxed);
            }
        }
        if buf.len() > MAX_ANSWER {
            break "the relay sent a line that is too long";
        }
    };
    asks.ended.store(true, Ordering::Relaxed);
    let _ = stream.shutdown(Shutdown::Both);
    info!("network: relay game {code} unlisted: {why}");
}

/// The host's new connection for joiner `n` of game `code`: dialled, `accept` sent, the relay's ok read.
fn accept(relay: &str, code: &str, key: &str, n: u64) -> Result<TcpStream, String> {
    let stream = dial(relay)?;
    send(&stream, &json!({"relay": VERSION, "op": "accept", "code": code, "n": n, "key": key}))?;
    let map = answer(&read_line(&stream, Instant::now() + DIAL_FOR)?, Some(code))?;
    if map.get("ok") != Some(&Value::Bool(true)) {
        return Err("the relay sent a line that is not its answer".into());
    }
    stream.set_read_timeout(None).map_err(|e| e.to_string())?;
    info!("network: relay game {code}: joiner {n} accepted");
    Ok(stream)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_code_is_letters_and_digits_and_anything_else_never_goes_on_the_wire() {
        assert_eq!(clean_code(" k7qxm "), Some("K7QXM".into()));
        assert_eq!(clean_code("ABCD"), Some("ABCD".into()));
        for bad in ["", "ABC", "ABCDEFG", "K7\"QX", "K7 QX", "../..", "ÄBCDE"] {
            assert_eq!(clean_code(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn an_invite_link_gives_its_code_and_nothing_else() {
        assert_eq!(link_code("openprocyon://join/K7QXM"), Some("K7QXM".into()));
        assert_eq!(link_code("OPENPROCYON://JOIN/k7qxm/"), Some("K7QXM".into()));
        for bad in [
            "openprocyon://join/",
            "openprocyon://join/K7QXM?x=1",
            "openprocyon://join/K7QXM//",
            "openprocyon://join/ K7QXM",
            "openprocyon://host/K7QXM",
            "openprocyon://join/K7Q0M",
            "openprocyon:join/K7QXM",
            "openprocyon://join/K7QXM\" --mod x",
        ] {
            assert_eq!(link_code(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn each_refusal_reads_as_a_sentence_and_an_unknown_one_is_stripped() {
        assert!(refusal_text("unknown_code", Some("K7QXM")).starts_with("No game has the code K7QXM."));
        assert!(refusal_text("host_left", None).contains("host left"));
        assert!(refusal_text("version", None).contains("update the game"));
        assert_eq!(refusal_text("<b>evil</b>\n\u{1b}[2J", None), "the relay refused (bevilb2J)");
    }

    #[test]
    fn a_relay_line_of_another_version_or_not_an_object_is_no_answer() {
        assert!(answer(br#"{"relay":1,"ok":true}"#, None).is_ok());
        assert!(answer(br#"{"relay":2,"ok":true}"#, None).unwrap_err().contains("update the game"));
        assert!(answer(br#"{"relay":1,"error":"no_answer"}"#, None).unwrap_err().contains("did not answer"));
        assert!(answer(b"[1,2]", None).is_err());
        assert!(answer(b"\xff\xfe", None).is_err());
    }

    #[test]
    fn a_list_answer_keeps_codes_with_game_infos_and_drops_the_rest() {
        let line = br#"{"relay":1,"games":[{"code":"K7QXM","info":{"id":7,"name":"A"}},{"code":"../x","info":{}},{"code":"ABCDE","info":3},{"code":"ABCDF"}]}"#;
        let games = games_of(line).unwrap();
        assert_eq!(games.len(), 1);
        assert_eq!((games[0].0.as_str(), games[0].1.id, games[0].1.name.as_str()), ("K7QXM", 7, "A"));
        assert!(games_of(br#"{"relay":1,"games":{}}"#).is_err());
        assert!(games_of(br#"{"relay":2,"games":[]}"#).unwrap_err().contains("update the game"));
    }

    #[test]
    fn a_lobby_with_too_many_mods_is_cut_to_fit_a_relay_line() {
        let info = GameInfo { mods: (0..500).map(|i| format!("mod \"Mod number {i}\" 1.0")).collect(), ..Default::default() };
        let line = with_info(json!({"op": "info"}), "info", info).unwrap();
        assert!(serde_json::to_vec(&line).unwrap().len() < MAX_SENT);
        let more = line["info"]["more_mods"].as_u64().unwrap();
        assert!(more > 0 && more + line["info"]["mods"].as_array().unwrap().len() as u64 == 500);
    }
}
