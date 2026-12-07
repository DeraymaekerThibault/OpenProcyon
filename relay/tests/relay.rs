//! The relay on localhost with fake peers: a host's control connection, joiners and the host's accept connections, each a plain
//! socket speaking the protocol of relay/README.md.
use openprocyon_relay::json::{self, Json};
use openprocyon_relay::{Config, Relay};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Shutdown, SocketAddr, TcpStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

/// A relay with test-sized timeouts, changed by `tune`; its log goes to a fresh folder.
fn relay(tune: impl FnOnce(&mut Config)) -> (SocketAddr, PathBuf) {
    static N: AtomicU32 = AtomicU32::new(0);
    let dir = std::env::temp_dir().join(format!("openprocyon-relay-test-{}-{}", std::process::id(), N.fetch_add(1, Ordering::SeqCst)));
    let _ = std::fs::remove_dir_all(&dir);
    let mut c = Config {
        listen: "127.0.0.1:0".into(),
        log_dir: Some(dir.clone()),
        first_line: Duration::from_secs(2),
        join_wait: Duration::from_secs(3),
        splice_idle: Duration::from_secs(5),
        control_idle: Duration::from_secs(5),
        lobby_unused: Duration::from_secs(60),
        ..Config::default()
    };
    tune(&mut c);
    let relay = Relay::start(c).unwrap();
    (relay.local_addr(), dir.join("relay.log"))
}

struct Peer {
    stream: TcpStream,
    reader: BufReader<TcpStream>,
}

impl Peer {
    fn open(addr: SocketAddr) -> Peer {
        let stream = TcpStream::connect(addr).unwrap();
        stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        Peer { reader: BufReader::new(stream.try_clone().unwrap()), stream }
    }
    /// A connection whose first line is `first`.
    fn connect(addr: SocketAddr, first: &str) -> Peer {
        let mut p = Peer::open(addr);
        p.send(first);
        p
    }
    fn send(&mut self, line: &str) {
        self.stream.write_all(format!("{line}\n").as_bytes()).unwrap();
    }
    /// The next line, or None once the relay closed (a reset counts as closed).
    fn line(&mut self) -> Option<String> {
        let mut s = String::new();
        match self.reader.read_line(&mut s) {
            Ok(0) | Err(_) => None,
            Ok(_) => Some(s.trim_end().to_string()),
        }
    }
    fn json(&mut self) -> Json {
        let line = self.line().expect("a line from the relay");
        json::parse(&line).unwrap_or_else(|| panic!("not JSON: {line}"))
    }
    fn error(&mut self) -> String {
        let j = self.json();
        assert_eq!(j.get("relay").and_then(Json::as_uint), Some(1));
        j.get("error").and_then(Json::as_str).unwrap_or_else(|| panic!("no error in {j:?}")).to_string()
    }
    fn closed(&mut self) -> bool {
        self.line().is_none()
    }
}

struct Host {
    control: Peer,
    code: String,
    key: String,
}

fn host(addr: SocketAddr, info: &str) -> Host {
    let mut control = Peer::connect(addr, &format!(r#"{{"relay":1,"op":"host","info":{info}}}"#));
    let j = control.json();
    // A public host's answer does not carry the private flag (hosts of phase A read only the code and key).
    assert_eq!(j.get("private"), None);
    let s = |k: &str| j.get(k).and_then(Json::as_str).unwrap_or_else(|| panic!("no {k} in {j:?}")).to_string();
    Host { code: s("code"), key: s("key"), control }
}

impl Host {
    /// Reads `{"waiting":n}` from the control connection.
    fn waiting(&mut self) -> u64 {
        self.control.json().get("waiting").and_then(Json::as_uint).expect("waiting")
    }
    fn accept_line(&self, n: u64) -> String {
        format!(r#"{{"relay":1,"op":"accept","code":"{}","n":{n},"key":"{}"}}"#, self.code, self.key)
    }
}

fn join_line(code: &str) -> String {
    format!(r#"{{"relay":1,"op":"join","code":"{code}"}}"#)
}

fn ok(p: &mut Peer) {
    assert_eq!(p.json().get("ok"), Some(&Json::Bool(true)));
}

/// A host and a joiner spliced: (host's control, host's end, joiner's end).
fn spliced(addr: SocketAddr) -> (Host, Peer, Peer) {
    let mut h = host(addr, "{}");
    let mut j = Peer::connect(addr, &join_line(&h.code));
    let n = h.waiting();
    let mut a = Peer::connect(addr, &h.accept_line(n));
    ok(&mut a);
    ok(&mut j);
    (h, a, j)
}

fn list(addr: SocketAddr) -> Vec<Json> {
    match Peer::connect(addr, r#"{"relay":1,"op":"list"}"#).json().get("games") {
        Some(Json::Arr(games)) => games.clone(),
        other => panic!("no games: {other:?}"),
    }
}

/// Waits up to 3 s for `f` to hold.
fn eventually(what: &str, mut f: impl FnMut() -> bool) {
    let until = Instant::now() + Duration::from_secs(3);
    while !f() {
        assert!(Instant::now() < until, "never: {what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn log_has(log: &PathBuf, needle: &str) -> bool {
    std::fs::read_to_string(log).is_ok_and(|t| t.contains(needle))
}

#[test]
fn two_peers_are_spliced_both_ways_and_the_log_holds_no_contents() {
    let (addr, log) = relay(|_| {});
    let mut h = host(addr, r#"{"name":"Game","players":1}"#);
    assert_eq!(h.code.len(), 5);
    // The joiner's first game message rides in the same packet as its join line: it must reach the host after the splice.
    let mut j = Peer::open(addr);
    j.stream.write_all(format!("{}\nsecret ask\n", join_line(&h.code.to_lowercase())).as_bytes()).unwrap();
    assert_eq!(h.waiting(), 1);
    let mut a = Peer::open(addr);
    a.stream.write_all(format!("{}\nsecret welcome\n", h.accept_line(1)).as_bytes()).unwrap();
    ok(&mut a);
    ok(&mut j);
    assert_eq!(a.line().as_deref(), Some("secret ask"));
    assert_eq!(j.line().as_deref(), Some("secret welcome"));
    for i in 0..50 {
        a.send(&format!("turn {i}"));
        j.send(&format!("order {i}"));
        assert_eq!(j.line(), Some(format!("turn {i}")));
        assert_eq!(a.line(), Some(format!("order {i}")));
    }
    // A second joiner gets the next number.
    let _j2 = Peer::connect(addr, &join_line(&h.code));
    assert_eq!(h.waiting(), 2);
    // The host's end closes: the joiner sees it, closes too, and the splice ends.
    drop(a);
    assert!(j.closed());
    drop(j);
    eventually("the splice is logged", || log_has(&log, "splice_closed n=1"));
    let text = std::fs::read_to_string(&log).unwrap();
    assert!(text.contains(&format!(" {} listed ip=127.0.0.0", h.code)), "{text}");
    assert!(text.contains("reason=host_closed"), "{text}");
    assert!(!text.contains("secret") && !text.contains("turn") && !text.contains("order"), "message contents in the log: {text}");
    // Players' addresses are shortened (the relay's own listening address, on the `started` line, is not a player's).
    assert!(!text.lines().filter(|l| !l.contains(" started ")).any(|l| l.contains("127.0.0.1")), "a whole address in the log: {text}");
}

#[test]
fn a_half_closed_splice_keeps_the_other_direction() {
    let (addr, log) = relay(|_| {});
    let (_h, mut a, mut j) = spliced(addr);
    j.send("bye");
    j.stream.shutdown(Shutdown::Write).unwrap();
    assert_eq!(a.line().as_deref(), Some("bye"));
    assert!(a.closed(), "the host sees the joiner's end");
    a.send("still here");
    assert_eq!(j.line().as_deref(), Some("still here"));
    a.stream.shutdown(Shutdown::Write).unwrap();
    assert!(j.closed());
    eventually("the splice is logged", || log_has(&log, "splice_closed n=1 reason=joiner_closed up=4 down=11"));
}

#[test]
fn first_lines_that_are_not_ours_are_refused() {
    let (addr, log) = relay(|c| c.first_line = Duration::from_millis(300));
    // Not ours: closed without an answer.
    for first in ["GET / HTTP/1.1", r#"{"op":"list"}"#, "[1,2]", "{\"relay\":1"] {
        assert!(Peer::connect(addr, first).closed(), "{first}");
    }
    let mut long = Peer::open(addr);
    let _ = long.stream.write_all(&[b'x'; 5000]);
    assert!(long.closed(), "too long");
    let start = Instant::now();
    assert!(Peer::open(addr).closed(), "no first line");
    assert!(start.elapsed() >= Duration::from_millis(250));
    // Ours but wrong: a reason.
    assert_eq!(Peer::connect(addr, r#"{"relay":2,"op":"list"}"#).error(), "version");
    assert_eq!(Peer::connect(addr, r#"{"relay":1,"op":"dance"}"#).error(), "bad_request");
    assert_eq!(Peer::connect(addr, r#"{"relay":1,"op":"host"}"#).error(), "bad_request");
    assert_eq!(Peer::connect(addr, r#"{"relay":1,"op":"host","info":[1]}"#).error(), "bad_request");
    eventually("refusals are logged", || log_has(&log, "reason=not_relay") && log_has(&log, "reason=too_long") && log_has(&log, "reason=version"));
}

#[test]
fn unknown_codes_are_refused() {
    let (addr, _) = relay(|_| {});
    let h = host(addr, "{}");
    let other = if h.code == "ZZZZ" { "YYYY" } else { "ZZZZ" };
    assert_eq!(Peer::connect(addr, &join_line(other)).error(), "unknown_code");
    assert_eq!(Peer::connect(addr, &join_line("K0OI")).error(), "unknown_code");
    assert_eq!(Peer::connect(addr, r#"{"relay":1,"op":"join"}"#).error(), "unknown_code");
}

#[test]
fn a_join_after_the_host_left_is_refused() {
    let (addr, log) = relay(|_| {});
    let mut h = host(addr, "{}");
    // A joiner waiting when the host leaves is turned away.
    let mut waiting = Peer::connect(addr, &join_line(&h.code));
    assert_eq!(h.waiting(), 1);
    let code = h.code.clone();
    drop(h);
    assert_eq!(waiting.error(), "host_left");
    eventually("the game is unlisted", || list(addr).is_empty());
    assert_eq!(Peer::connect(addr, &join_line(&code)).error(), "unknown_code");
    assert!(log_has(&log, &format!("{code} closed reason=host_left")));
}

#[test]
fn only_the_host_accepts_and_only_a_waiting_joiner() {
    let (addr, _) = relay(|_| {});
    let mut h = host(addr, "{}");
    let _j = Peer::connect(addr, &join_line(&h.code));
    assert_eq!(h.waiting(), 1);
    let wrong = format!(r#"{{"relay":1,"op":"accept","code":"{}","n":1,"key":"guess"}}"#, h.code);
    assert_eq!(Peer::connect(addr, &wrong).error(), "wrong_key");
    assert_eq!(Peer::connect(addr, &h.accept_line(2)).error(), "not_waiting");
    let mut a = Peer::connect(addr, &h.accept_line(1));
    ok(&mut a);
    assert_eq!(Peer::connect(addr, &h.accept_line(1)).error(), "not_waiting", "a joiner is spliced once");
}

/// `accept` gives one answer for an unknown code and a wrong key, and counts both as join attempts, so it cannot be used to find
/// which codes (private ones included) are in use, nor faster than `join`.
#[test]
fn a_failed_accept_does_not_tell_which_codes_exist() {
    let (addr, _) = relay(|c| c.joins_per_minute = 2);
    let h = host(addr, "{}");
    let other = if h.code == "ZZZZ" { "YYYY" } else { "ZZZZ" };
    let accept = |code: &str| format!(r#"{{"relay":1,"op":"accept","code":"{code}","n":1,"key":"guess"}}"#);
    assert_eq!(Peer::connect(addr, &accept(other)).error(), "wrong_key");
    assert_eq!(Peer::connect(addr, &accept(&h.code)).error(), "wrong_key");
    assert_eq!(Peer::connect(addr, &accept(&h.code)).error(), "too_many_joins");
    assert_eq!(Peer::connect(addr, &join_line(&h.code)).error(), "too_many_joins", "accepts and joins share the limit");
    // The host's own accepts are not counted or refused: its key proves it.
    let (addr, _) = relay(|c| c.joins_per_minute = 1);
    let mut h2 = host(addr, "{}");
    let _j = Peer::connect(addr, &join_line(&h2.code));
    assert_eq!(h2.waiting(), 1);
    for _ in 0..3 {
        assert_eq!(Peer::connect(addr, &h2.accept_line(9)).error(), "not_waiting");
    }
    ok(&mut Peer::connect(addr, &h2.accept_line(1)));
}

#[test]
fn a_joiner_the_host_does_not_accept_is_dropped() {
    let (addr, log) = relay(|c| c.join_wait = Duration::from_millis(300));
    let mut h = host(addr, "{}");
    let start = Instant::now();
    let mut j = Peer::connect(addr, &join_line(&h.code));
    assert_eq!(h.waiting(), 1);
    assert_eq!(j.error(), "no_answer");
    assert!(start.elapsed() >= Duration::from_millis(250));
    assert_eq!(Peer::connect(addr, &h.accept_line(1)).error(), "not_waiting");
    assert!(log_has(&log, "join_refused n=1 ip=127.0.0.0 reason=no_answer"));
}

#[test]
fn connections_per_ip_and_in_all_are_capped() {
    let (addr, _) = relay(|c| c.conns_per_ip = 2);
    let held: Vec<Peer> = (0..2).map(|_| Peer::open(addr)).collect();
    eventually("both are counted", || {
        let mut p = Peer::connect(addr, r#"{"relay":1,"op":"status"}"#);
        p.line().is_some_and(|l| l.contains("\"error\":\"busy\""))
    });
    drop(held);
    eventually("slots are given back", || Peer::connect(addr, r#"{"relay":1,"op":"status"}"#).line().is_some_and(|l| l.contains("\"connections\"")));

    let (addr, _) = relay(|c| c.conns_total = 1);
    let _held = Peer::open(addr);
    eventually("the one slot is taken", || Peer::connect(addr, r#"{"relay":1,"op":"list"}"#).line().is_some_and(|l| l.contains("busy")));
}

#[test]
fn joins_per_ip_are_rate_limited() {
    let (addr, _) = relay(|c| c.joins_per_minute = 2);
    let h = host(addr, "{}");
    assert_eq!(Peer::connect(addr, &join_line("ZZZZ")).error(), "unknown_code");
    assert_eq!(Peer::connect(addr, &join_line("ZZZZ")).error(), "unknown_code");
    // Even the right code: guessing must stay slow.
    assert_eq!(Peer::connect(addr, &join_line(&h.code)).error(), "too_many_joins");
}

#[test]
fn games_per_ip_and_in_all_are_capped() {
    let (addr, _) = relay(|c| c.games_per_ip = 1);
    let _h = host(addr, "{}");
    let first = r#"{"relay":1,"op":"host","info":{}}"#;
    assert_eq!(Peer::connect(addr, first).error(), "too_many_games");
    let (addr, _) = relay(|c| c.games_total = 1);
    let h = host(addr, "{}");
    assert_eq!(Peer::connect(addr, first).error(), "too_many_games");
    drop(h);
    eventually("the closed game frees its place", || Peer::connect(addr, first).line().is_some_and(|l| l.contains("\"code\"")));
}

#[test]
fn an_idle_splice_is_closed() {
    let (addr, log) = relay(|c| c.splice_idle = Duration::from_millis(300));
    let (_h, mut a, mut j) = spliced(addr);
    a.send("one");
    assert_eq!(j.line().as_deref(), Some("one"));
    assert!(j.closed() && a.closed());
    eventually("logged", || log_has(&log, "reason=idle"));
}

#[test]
fn a_silent_host_is_unlisted_and_pings_keep_it() {
    let (addr, log) = relay(|c| c.control_idle = Duration::from_millis(400));
    let mut h = host(addr, "{}");
    for _ in 0..4 {
        std::thread::sleep(Duration::from_millis(200));
        h.control.send(r#"{"op":"ping"}"#);
        assert_eq!(h.control.json().get("pong"), Some(&Json::Bool(true)));
    }
    assert_eq!(list(addr).len(), 1, "pings keep the game");
    assert!(h.control.closed(), "silence closes it");
    assert!(list(addr).is_empty());
    assert!(log_has(&log, "closed reason=host_silent"));
}

#[test]
fn an_unused_lobby_is_dropped() {
    let (addr, log) = relay(|c| c.lobby_unused = Duration::from_millis(500));
    let mut h = host(addr, "{}");
    h.control.send(r#"{"op":"ping"}"#);
    assert!(h.control.json().get("pong").is_some());
    assert_eq!(h.control.error(), "unused", "pings alone do not use a lobby");
    assert!(h.control.closed());
    assert!(list(addr).is_empty());
    assert!(log_has(&log, "closed reason=unused"));
}

#[test]
fn bandwidth_is_capped_per_direction() {
    let (addr, _) = relay(|c| {
        c.bandwidth = 20_000;
        c.burst = 2_000;
    });
    let (_h, mut a, mut j) = spliced(addr);
    let start = Instant::now();
    let sent = vec![b'x'; 12_000];
    let writer = std::thread::spawn(move || {
        a.stream.write_all(&sent).unwrap();
        a
    });
    let mut got = vec![0; 12_000];
    j.reader.read_exact(&mut got).unwrap();
    // 2000 bytes at once, then 10000 at 20000 a second.
    assert!(start.elapsed() >= Duration::from_millis(400), "{:?}", start.elapsed());
    assert!(got.iter().all(|&b| b == b'x'));
    drop(writer.join());
}

#[test]
fn a_private_game_is_joined_by_code_but_not_listed() {
    let (addr, log) = relay(|_| {});
    let mut control = Peer::connect(addr, r#"{"relay":1,"op":"host","private":true,"info":{"name":"Secret"}}"#);
    let j = control.json();
    assert_eq!(j.get("private"), Some(&Json::Bool(true)));
    let mut h = Host { code: j.get("code").and_then(Json::as_str).unwrap().into(), key: j.get("key").and_then(Json::as_str).unwrap().into(), control };
    let public = host(addr, r#"{"name":"Open"}"#);
    let games = list(addr);
    assert_eq!(games.len(), 1);
    assert_eq!(games[0].get("code").and_then(Json::as_str), Some(public.code.as_str()));
    let mut j = Peer::connect(addr, &join_line(&h.code));
    let n = h.waiting();
    let mut a = Peer::connect(addr, &h.accept_line(n));
    ok(&mut a);
    ok(&mut j);
    let s = Peer::connect(addr, r#"{"relay":1,"op":"status"}"#).json();
    assert_eq!(s.get("games").and_then(Json::as_uint), Some(2));
    assert!(log_has(&log, "listed ip=127.0.0.0 private"));
}

#[test]
fn list_status_info_and_close() {
    let (addr, log) = relay(|_| {});
    let mut h = host(addr, r#"{"name":"First","mods":["mod \"x\" 1"]}"#);
    let games = list(addr);
    assert_eq!(games.len(), 1);
    assert_eq!(games[0].get("code").and_then(Json::as_str), Some(h.code.as_str()));
    let info = games[0].get("info").unwrap();
    assert_eq!(info.get("name").and_then(Json::as_str), Some("First"));
    h.control.send(r#"{"op":"info","info":{"name":"Second"}}"#);
    eventually("the info is updated", || list(addr)[0].get("info").and_then(|i| i.get("name")).and_then(Json::as_str) == Some("Second"));
    let s = Peer::connect(addr, r#"{"relay":1,"op":"status"}"#).json();
    assert_eq!(s.get("games").and_then(Json::as_uint), Some(1));
    assert!(s.get("uptime").and_then(Json::as_uint).is_some());
    h.control.send(r#"{"op":"close"}"#);
    assert!(h.control.closed());
    assert!(list(addr).is_empty());
    assert!(log_has(&log, "closed reason=host_closed"));
    // A bad control line ends the game too.
    let mut h = host(addr, "{}");
    h.control.send("nonsense");
    assert!(h.control.closed());
    assert!(list(addr).is_empty());
}

/// Sends a report the way the game does: the first line, `ready`, the bytes; returns the relay's last answer.
fn send_report(addr: SocketAddr, first: &str, body: &[u8]) -> Json {
    let mut p = Peer::connect(addr, first);
    let j = p.json();
    if j.get("ready").is_none() {
        return j;
    }
    p.stream.write_all(body).unwrap();
    p.json()
}

fn report_line(code: &str, player: u64, bytes: usize) -> String {
    format!(r#"{{"relay":1,"op":"report","code":"{code}","player":{player},"bytes":{bytes}}}"#)
}

/// The stored reports of `dir`: (file name, contents). A file renamed or deleted while it is listed is left out.
fn stored(dir: &PathBuf) -> Vec<(String, Vec<u8>)> {
    let mut files: Vec<_> = std::fs::read_dir(dir)
        .map(|d| d.flatten().filter_map(|e| Some((e.file_name().to_string_lossy().into_owned(), std::fs::read(e.path()).ok()?))).collect())
        .unwrap_or_default();
    files.sort();
    files
}

#[test]
fn a_report_is_stored_as_sent_under_a_name_of_checked_values() {
    let reports = std::env::temp_dir().join(format!("openprocyon-relay-reports-{}-a", std::process::id()));
    let _ = std::fs::remove_dir_all(&reports);
    let (addr, log) = relay(|c| c.report_dir = Some(reports.clone()));
    let body = b"openprocyon.log\nline one\n\0binary is fine too";
    let j = send_report(addr, &report_line("k7qxm", 1, body.len()), body);
    assert_eq!(j.get("ok"), Some(&Json::Bool(true)), "{j:?}");
    let id = j.get("report").and_then(Json::as_str).unwrap().to_string();
    assert!(id.contains("-K7QXM-p1-"), "{id}");
    assert_eq!(stored(&reports), [(format!("{id}.report"), body.to_vec())]);
    // Without a code or a player (a crash outside a match): stored as none / x.
    let j = send_report(addr, r#"{"relay":1,"op":"report","bytes":3}"#, b"abc");
    assert!(j.get("report").and_then(Json::as_str).unwrap().contains("-none-px-"), "{j:?}");
    eventually("the log has the report, not its contents", || log_has(&log, &format!("K7QXM report_stored player=1 bytes={}", body.len())));
    assert!(!std::fs::read_to_string(&log).unwrap().contains("line one"));
    let _ = std::fs::remove_dir_all(&reports);
}

#[test]
fn reports_are_refused_off_too_large_bad_too_many_or_full() {
    let (addr, _) = relay(|_| {});
    let error = |j: Json| j.get("error").and_then(Json::as_str).unwrap_or_else(|| panic!("no error in {j:?}")).to_string();
    assert_eq!(error(send_report(addr, &report_line("K7QXM", 0, 3), b"abc")), "reports_off");
    let reports = std::env::temp_dir().join(format!("openprocyon-relay-reports-{}-b", std::process::id()));
    let _ = std::fs::remove_dir_all(&reports);
    let (addr, log) = relay(|c| {
        c.report_dir = Some(reports.clone());
        c.report_max = 10;
        c.reports_per_hour = 3;
        c.report_space = 12;
        c.report_time = Duration::from_secs(1);
    });
    assert_eq!(error(send_report(addr, &report_line("K7QXM", 0, 11), b"")), "too_large");
    for bad in [
        r#"{"relay":1,"op":"report","bytes":0}"#,
        r#"{"relay":1,"op":"report"}"#,
        r#"{"relay":1,"op":"report","code":"../x","bytes":3}"#,
        r#"{"relay":1,"op":"report","player":99,"bytes":3}"#,
    ] {
        assert_eq!(error(send_report(addr, bad, b"")), "bad_request", "{bad}");
    }
    // Sent less than announced: dropped after report_secs, nothing stored.
    assert_eq!(error(send_report(addr, &report_line("K7QXM", 0, 5), b"ab")), "too_slow");
    assert!(stored(&reports).iter().all(|(n, _)| !n.ends_with(".report")));
    assert!(log_has(&log, "report_refused ip=127.0.0.0 reason=too_large"));
    // The hour's three: the one too slow and two stored. Refusals before the rate check (too large, bad requests) do not count.
    assert!(send_report(addr, &report_line("K7QXM", 0, 8), b"12345678").get("ok").is_some());
    assert!(send_report(addr, &report_line("K7QXM", 0, 1), b"1").get("ok").is_some());
    assert_eq!(error(send_report(addr, &report_line("K7QXM", 0, 1), b"1")), "too_many_reports");
    let (addr, _) = relay(|c| {
        c.report_dir = Some(reports.clone());
        c.report_space = 12;
    });
    assert_eq!(error(send_report(addr, &report_line("K7QXM", 0, 5), b"12345")), "full", "9 stored + 5 > 12");
    assert!(send_report(addr, &report_line("K7QXM", 0, 3), b"123").get("ok").is_some(), "9 + 3 fits");
    let _ = std::fs::remove_dir_all(&reports);
}

/// Reports arriving at once are capped across the whole relay, each is written to disk as it arrives, and the bytes they announced
/// count against `report_space` before they are stored.
#[test]
fn report_uploads_in_progress_are_capped_and_go_straight_to_disk() {
    let reports = std::env::temp_dir().join(format!("openprocyon-relay-reports-{}-c", std::process::id()));
    let _ = std::fs::remove_dir_all(&reports);
    let (addr, _) = relay(|c| {
        c.report_dir = Some(reports.clone());
        c.report_space = 40;
        c.reports_per_hour = 20;
        c.report_time = Duration::from_secs(10);
    });
    let error = |j: Json| j.get("error").and_then(Json::as_str).unwrap_or_else(|| panic!("no error in {j:?}")).to_string();
    let start = |bytes: usize| {
        let mut p = Peer::connect(addr, &report_line("K7QXM", 0, bytes));
        assert_eq!(p.json().get("ready"), Some(&Json::Bool(true)));
        p
    };
    // Four uploads under way, each with part of its bytes sent: those bytes are already on disk, not held by the relay.
    let mut arriving: Vec<Peer> = (0..4).map(|_| start(8)).collect();
    for p in &mut arriving {
        p.stream.write_all(b"1234").unwrap();
    }
    eventually("each upload writes as it arrives", || {
        let parts = stored(&reports).into_iter().filter(|(n, _)| n.ends_with(".part")).collect::<Vec<_>>();
        parts.len() == 4 && parts.iter().all(|(_, b)| b == b"1234")
    });
    // A fifth is refused, whatever its address; 4 * 8 announced + 9 would also pass report_space.
    assert_eq!(error(send_report(addr, &report_line("K7QXM", 0, 1), b"1")), "busy");
    // One finishes: room for one more, but the 24 bytes still announced count against the space.
    let mut done = arriving.pop().unwrap();
    done.stream.write_all(b"5678").unwrap();
    assert!(done.json().get("ok").is_some());
    assert_eq!(error(send_report(addr, &report_line("K7QXM", 0, 9), b"123456789")), "full", "8 stored + 24 arriving + 9 > 40");
    assert!(send_report(addr, &report_line("K7QXM", 0, 8), b"abcdefgh").get("ok").is_some(), "8 + 24 + 8 fits");
    // A cut-off upload leaves nothing behind and gives its place back.
    drop(arriving);
    eventually("cut-off uploads are deleted", || stored(&reports).iter().all(|(n, _)| n.ends_with(".report")));
    assert!(send_report(addr, &report_line("K7QXM", 0, 3), b"xyz").get("ok").is_some());
    assert_eq!(stored(&reports).len(), 3);
    let _ = std::fs::remove_dir_all(&reports);
}
