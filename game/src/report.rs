//! Reports of failed matches and crashes (#833 phase C). When a network match ends badly (a desync, a lost connection, a turn
//! timeout), or the run before this one ended in a panic, the game offers to send a report to the relay. It is never sent on its
//! own: the player is asked each time, and can look at it first (`docs/relay-data.md` says what the relay keeps).
//! Not retail: the original has no reports (docs/modding.md, engine extensions).
//!
//! A report is one text: a short header (version, game code, player), then the run's `openprocyon.log` and, for a desync, the
//! match's `desync-*.csv` snapshots, each under a `===== <name> =====` line. Nothing else goes in (a test checks this). Before it
//! leaves the machine the user's home folder, user name, every player name and game name the run saw (`seen`), and every IP address
//! are replaced (`redact`), so nothing in it points to a person (`docs/relay-data.md`), and it is cut to fit the relay's `report_max` (`BUDGET`):
//! a long log keeps its start and its end.
//!
//! The game code and player number label the report, so the relay operator can read the reports of every machine of one match
//! together with the relay log. They come from this machine's own match, never from the network, and the relay checks them again.
use bevy::prelude::*;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::mpsc::Receiver;

/// Largest report sent: the relay's default `report_max` (2 MiB) less room for the header. PROVISIONAL.
pub const BUDGET: usize = 2 * 1024 * 1024 - 16 * 1024;
/// Largest desync snapshot kept whole (a few hundred ships and shells are well under it).
const CSV_MAX: usize = 256 * 1024;
/// Bytes of a long log's start kept (the header, the loading, the lobby).
const LOG_HEAD: usize = 64 * 1024;
/// What stands for the user's home folder and user name in a report.
pub const HOME: &str = "<home>";
pub const USER: &str = "<user>";
pub const NAME: &str = "<name>";
pub const IP: &str = "<ip>";

/// What `redact` hides.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Hide {
    /// The user's home folder and user name.
    pub home: Option<String>,
    pub user: Option<String>,
    /// Names players typed: the match's player names and game name, this machine's player name.
    pub names: Vec<String>,
}

impl Hide {
    /// The user's home folder and user name as the system gives them, and `names`.
    pub fn of_this_user(names: Vec<String>) -> Self {
        let var = |keys: &[&str]| keys.iter().find_map(|k| std::env::var(k).ok().filter(|v| !v.is_empty()));
        Hide { home: var(&["USERPROFILE", "HOME"]), user: var(&["USERNAME", "USER"]), names }
    }
}

/// Every name players typed that this run has seen (`seen`): its own player name, each lobby seat's, game names, players handed to
/// the computer. Both reports hide them all, so a player who joined and left before the Launch, or the names of a match before a
/// crash, stay hidden.
static SEEN: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// The file beside the log that keeps `SEEN` for the next run's crash report; `logging` moves it to `PREVIOUS_NAMES` at start, as it
/// moves the log.
pub const NAMES: &str = "openprocyon.names";
pub const PREVIOUS_NAMES: &str = "openprocyon.previous.names";

/// This run has seen `name` (a name a player typed, this machine's or another's): reports hide it from now on. Shorter than two
/// characters it is not hidden (`redact`).
pub fn seen(name: &str) {
    let name = name.trim();
    if name.chars().count() < 2 {
        return;
    }
    let Ok(mut seen) = SEEN.lock() else { return };
    if seen.iter().any(|n| n == name) {
        return;
    }
    seen.push(name.to_string());
    #[cfg(not(test))]
    if let Some(path) = crate::logging::log_path().map(|p| p.with_file_name(NAMES)) {
        use std::io::Write;
        // One name per line: a line break inside a name would make two.
        let line = format!("{}\n", name.replace(|c: char| c.is_control(), " "));
        let _ = std::fs::OpenOptions::new().create(true).append(true).open(path).and_then(|mut f| f.write_all(line.as_bytes()));
    }
}

/// The names this run has seen (`seen`).
pub fn seen_names() -> Vec<String> {
    SEEN.lock().map(|s| s.clone()).unwrap_or_default()
}

/// The names the run before this one saw (`PREVIOUS_NAMES`).
fn previous_names() -> Vec<String> {
    let Some(path) = crate::logging::log_path().map(|p| p.with_file_name(PREVIOUS_NAMES)) else { return vec![] };
    std::fs::read_to_string(path).map(|t| t.lines().map(str::to_string).collect()).unwrap_or_default()
}

/// A report ready to be shown or sent.
#[derive(Clone, Debug, PartialEq)]
pub struct Report {
    /// The match's game code (an internet match), and this machine's player number in it (a match).
    pub code: Option<String>,
    pub player: Option<u8>,
    /// Each part's name and size in the report, for the dialog.
    pub parts: Vec<(String, usize)>,
    /// What is sent.
    pub text: String,
}

/// `text` with the user's home folder (as written, with the other slashes, and escaped as `Debug` prints a path), the user name and
/// the players' names (each as a whole word) and every IP address replaced by `HOME`, `USER`, `NAME` and `IP`.
pub fn redact(text: &str, hide: &Hide) -> String {
    let mut out = text.to_string();
    if let Some(home) = hide.home.as_deref().map(|h| h.trim_end_matches(['/', '\\'])).filter(|h| h.len() > 1) {
        let mut forms = vec![home.to_string(), home.replace('\\', "/"), home.replace('/', "\\"), home.replace('\\', "\\\\")];
        forms.sort_by_key(|f| std::cmp::Reverse(f.len()));
        forms.dedup();
        for f in forms {
            out = replace_ignoring_case(&out, &f, HOME);
        }
    }
    // Longest first, so a name that holds another is replaced whole.
    let mut names: Vec<&str> = hide.names.iter().map(|n| n.trim()).filter(|n| n.chars().count() >= 2).collect();
    names.sort_by_key(|n| std::cmp::Reverse(n.len()));
    for name in names {
        out = replace_word(&out, name, NAME);
    }
    if let Some(user) = hide.user.as_deref().filter(|u| u.chars().count() >= 2) {
        out = replace_word(&out, user, USER);
    }
    ips(&out)
}

/// `text` with every IPv4 and IPv6 address (with or without a port after it) replaced by `IP`; the port stays.
fn ips(text: &str) -> String {
    let in_run = |c: char| c.is_ascii_hexdigit() || c == '.' || c == ':';
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find(in_run) {
        out.push_str(&rest[..start]);
        let run_len = rest[start..].find(|c: char| !in_run(c)).unwrap_or(rest.len() - start);
        let run = &rest[start..start + run_len];
        // A run glued to a letter or digit-like neighbour is part of a word (a hex hash, an identifier), not an address.
        let glued = rest[..start].chars().next_back().is_some_and(|c| c.is_alphanumeric() || c == '_');
        out.push_str(&if glued { run.to_string() } else { ip_in(run) });
        rest = &rest[start + run_len..];
    }
    out.push_str(rest);
    out
}

/// A run of address characters with its address replaced: a whole address, or an IPv4 address and a `:port`.
fn ip_in(run: &str) -> String {
    use std::net::IpAddr;
    let trimmed = run.trim_end_matches(['.', ':']);
    let tail = &run[trimmed.len()..];
    if trimmed.parse::<IpAddr>().is_ok_and(|ip| ip.is_ipv4() || trimmed.contains("::") || trimmed.matches(':').count() == 7) {
        return format!("{IP}{tail}");
    }
    if let Some((host, port)) = trimmed.rsplit_once(':')
        && host.parse::<std::net::Ipv4Addr>().is_ok()
        && port.parse::<u16>().is_ok()
    {
        return format!("{IP}:{port}{tail}");
    }
    run.to_string()
}

/// Every `from` in `text` (ASCII case ignored: Windows folders) replaced by `to`.
fn replace_ignoring_case(text: &str, from: &str, to: &str) -> String {
    let (lower, needle) = (text.to_ascii_lowercase(), from.to_ascii_lowercase());
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    while let Some(i) = lower[at..].find(&needle) {
        out.push_str(&text[at..at + i]);
        out.push_str(to);
        at += i + needle.len();
    }
    out.push_str(&text[at..]);
    out
}

/// Every `word` in `text` that is not part of a longer word (letters, digits, `_`) replaced by `to`.
fn replace_word(text: &str, word: &str, to: &str) -> String {
    let part = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '_');
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    while let Some(i) = text[at..].find(word) {
        let (start, end) = (at + i, at + i + word.len());
        out.push_str(&text[at..start]);
        if part(text[..start].chars().next_back()) || part(text[end..].chars().next()) {
            out.push_str(word);
        } else {
            out.push_str(to);
        }
        at = end;
    }
    out.push_str(&text[at..]);
    out
}

/// `text` cut to at most about `max` bytes: its start (up to `LOG_HEAD`, a quarter of `max` at most) and its end, with a line
/// saying how much was left out between them.
pub fn cut(text: &str, max: usize) -> String {
    if text.len() <= max {
        return text.to_string();
    }
    let floor = |mut i: usize| {
        while !text.is_char_boundary(i) {
            i -= 1;
        }
        i
    };
    let head = floor(LOG_HEAD.min(max / 4));
    let tail = floor(text.len() - (max - head).saturating_sub(64)).max(head);
    format!("{}\n[... {} bytes left out ...]\n{}", &text[..head], tail - head, &text[tail..])
}

/// The report of a run's log (`log`, named `log_name` in it) and the desync snapshots (`csvs`: name, text), labelled with `code` /
/// `player`, redacted (`hide`) and cut to `BUDGET`.
pub fn build(code: Option<&str>, player: Option<u8>, log_name: &str, log: &str, csvs: &[(String, String)], hide: &Hide) -> Report {
    let mut parts: Vec<(String, String)> = csvs.iter().map(|(name, text)| (redact(name, hide), cut(&redact(text, hide), CSV_MAX))).collect();
    let used: usize = parts.iter().map(|(n, t)| n.len() + t.len() + 16).sum();
    parts.insert(0, (log_name.to_string(), cut(&redact(log, hide), BUDGET.saturating_sub(used + 1024))));
    let mut text = format!("OpenProcyon report\nversion: {}\nsystem: {} {}\n", env!("CARGO_PKG_VERSION"), std::env::consts::OS, std::env::consts::ARCH);
    if let Some(code) = code {
        text += &format!("game code: {code}\n");
    }
    if let Some(player) = player {
        text += &format!("player: {player}\n");
    }
    for (name, body) in &parts {
        text += &format!("\n===== {name} =====\n{body}");
        if !body.ends_with('\n') {
            text.push('\n');
        }
    }
    Report { code: code.map(str::to_string), player, parts: parts.into_iter().map(|(n, t)| (n, t.len())).collect(), text }
}

/// A log ended by a panic (`logging.rs` logs every panic as `panic: ...` at error level).
pub fn crashed(log: &str) -> bool {
    log.lines().any(|l| l.contains("ERROR") && l.contains(" panic: "))
}

/// The report of this run's match (`label`): its log so far and the desync snapshots this machine wrote.
pub fn for_match(label: &MatchLabel) -> Option<Report> {
    let log = std::fs::read(crate::logging::log_path()?).ok()?;
    let csvs: Vec<(String, String)> =
        label.desync.iter().filter_map(|p| Some((p.file_name()?.to_string_lossy().into_owned(), String::from_utf8_lossy(&std::fs::read(p).ok()?).into_owned()))).collect();
    let hide = Hide::of_this_user(seen_names());
    Some(build(label.code.as_deref(), label.player, "openprocyon.log", &String::from_utf8_lossy(&log), &csvs, &hide))
}

/// The report of the run before this one, if it ended in a panic: it hides every name that run saw and every name this one has.
pub fn for_crash() -> Option<Report> {
    let path = crate::logging::log_path()?.with_file_name("openprocyon.previous.log");
    let log = String::from_utf8_lossy(&std::fs::read(path).ok()?).into_owned();
    if !crashed(&log) {
        return None;
    }
    let names = previous_names().into_iter().chain(seen_names()).collect();
    Some(build(None, None, "openprocyon.previous.log", &log, &[], &Hide::of_this_user(names)))
}

/// Writes `report` where the player can open it (`<user dir>/logs/report.txt`, replaced each time): its path.
pub fn save(report: &Report) -> Option<PathBuf> {
    let path = crate::logging::log_path()?.with_file_name("report.txt");
    std::fs::write(&path, &report.text).ok()?;
    Some(path)
}

/// Opens `path` with the program the system uses for text files.
pub fn open(path: &Path) -> Result<(), String> {
    #[cfg(windows)]
    let mut cmd = std::process::Command::new("explorer");
    #[cfg(target_os = "macos")]
    let mut cmd = std::process::Command::new("open");
    #[cfg(not(any(windows, target_os = "macos")))]
    let mut cmd = std::process::Command::new("xdg-open");
    cmd.arg(path).spawn().map(drop).map_err(|e| e.to_string())
}

/// Where the report is, as the dialog says it.
#[derive(Default)]
pub enum Sending {
    /// Not sent yet.
    #[default]
    Ready,
    /// On its way (the relay's answer comes on the receiver).
    Busy(Mutex<Receiver<Result<String, String>>>),
    /// The relay stored it, with this id.
    Sent(String),
    /// Why it could not be sent.
    Failed(String),
}

/// Why a report is offered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    /// A network match ended badly (the Connection Lost dialog shows).
    Match,
    /// The run before this one ended in a panic.
    Crash,
}

/// A report the player may send (present while it is offered): the dialog draws it, `Action::SendReport` / `ViewReport` /
/// `DropReport` act on it.
#[derive(Resource)]
pub struct Offer {
    pub why: Why,
    pub report: Report,
    pub sending: Sending,
}

impl Offer {
    pub fn new(why: Why, report: Report) -> Self {
        Offer { why, report, sending: Sending::Ready }
    }
    /// The report's size in whole KB (at least 1), for the dialog.
    pub fn kb(&self) -> usize {
        self.report.text.len().div_ceil(1024).max(1)
    }
}

/// What this machine knows of the network match it plays, kept from the Launch until the match is over (`net::end_match`), so a
/// bad end can offer a report labelled with it.
#[derive(Resource, Default, Clone, Debug, PartialEq)]
pub struct MatchLabel {
    pub code: Option<String>,
    pub player: Option<u8>,
    /// Desync snapshots this machine wrote in the match.
    pub desync: Vec<PathBuf>,
}

#[cfg(test)]
mod tests;

/// The page on what the relay keeps (`docs/relay-data.md`), opened by the offer's link.
pub const RELAY_DATA_URL: &str = "https://github.com/DeraymaekerThibault/OpenProcyon/blob/main/docs/relay-data.md";

pub fn plugin(app: &mut App) {
    app.add_systems(Startup, offer_crash).add_systems(Update, (offer_on_bad_end, drop_with_dialog, actions, poll, send_unasked).chain());
}

/// Whether an offered report is sent without asking: only in a scripted run (`--script`, the battle check) with
/// `PROCYON_SEND_REPORT=1` (#865: a player's game, which runs no script, always asks, whatever its environment).
pub fn sends_unasked(script: bool, env: Option<&str>) -> bool {
    script && env == Some("1")
}

/// Dev hook (tools/battle_check.py `net_report_desync`, scripted runs only, `sends_unasked`): an offered report is sent at once, and
/// once the relay answered the run ends, with code 0 when it stored the report and 1 when not.
fn send_unasked(offer: Option<ResMut<Offer>>, cfg: Res<crate::Config>, mut exit: MessageWriter<AppExit>, mut done: Local<bool>) {
    let unasked = || sends_unasked(cfg.script.is_some(), std::env::var("PROCYON_SEND_REPORT").ok().as_deref());
    let Some(mut offer) = offer.filter(|_| !*done && unasked()) else { return };
    match &offer.sending {
        Sending::Ready => send(&mut offer),
        Sending::Busy(_) => {}
        Sending::Sent(_) => {
            *done = true;
            exit.write(AppExit::Success);
        }
        Sending::Failed(_) => {
            *done = true;
            exit.write(crate::exit::app_exit(1));
        }
    }
}

/// At start: the run before ended in a panic and a relay is set: offer its report (on the main menu).
fn offer_crash(mut commands: Commands, settings: Res<crate::menu::Settings>, cfg: Res<crate::Config>) {
    seen(&settings.player_name);
    if cfg.script.is_some() || crate::commands::net::relay_address().is_none() {
        return;
    }
    if let Some(report) = for_crash() {
        info!(
            "report: the run before ended in a panic; its report is offered ({} bytes: {})",
            report.text.len(),
            report.parts.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>().join(", ")
        );
        commands.insert_resource(Offer::new(Why::Crash, report));
    }
}

/// A network match that ends badly (Connection Lost shows while a match is labelled) with a relay set: offer its report.
fn offer_on_bad_end(mut commands: Commands, dialog: Res<crate::commands::net::NetDialog>, label: Option<Res<MatchLabel>>, offer: Option<Res<Offer>>) {
    if !dialog.is_changed() || offer.is_some_and(|o| o.why == Why::Match) {
        return;
    }
    let (Some((crate::commands::net::DialogKind::ConnectionLost, _)), Some(label)) = (&dialog.0, label) else { return };
    if crate::commands::net::relay_address().is_none() {
        return;
    }
    if let Some(report) = for_match(&label) {
        info!(
            "report: the match ended badly; its report is offered ({} bytes: {})",
            report.text.len(),
            report.parts.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>().join(", ")
        );
        commands.insert_resource(Offer::new(Why::Match, report));
    }
}

/// A match's offer goes with its dialog (OK closes both).
fn drop_with_dialog(mut commands: Commands, dialog: Res<crate::commands::net::NetDialog>, offer: Option<Res<Offer>>) {
    if dialog.0.is_none() && offer.is_some_and(|o| o.why == Why::Match) {
        commands.remove_resource::<Offer>();
    }
}

/// The offer's buttons.
#[allow(deprecated)] // Interaction, see pointer.rs
fn actions(mut commands: Commands, q: Query<(&Interaction, &crate::menu::Action), Changed<Interaction>>, offer: Option<ResMut<Offer>>) {
    use crate::menu::Action;
    let Some(mut offer) = offer else { return };
    for (_, action) in q.iter().filter(|(i, _)| crate::pointer::down(i)) {
        match action {
            Action::SendReport => send(&mut offer),
            Action::ViewReport => match save(&offer.report) {
                Some(path) => {
                    if let Err(e) = open(&path) {
                        warn!("report: cannot open {}: {e}", path.display());
                    }
                }
                None => warn!("report: cannot write the report to look at"),
            },
            Action::DropReport => commands.remove_resource::<Offer>(),
            Action::ReportInfo => {
                if let Err(e) = open(Path::new(RELAY_DATA_URL)) {
                    warn!("report: cannot open {RELAY_DATA_URL}: {e}");
                }
            }
            _ => {}
        }
    }
}

/// Starts sending the offer's report (again, after a failure), to the relay set now.
pub fn send(offer: &mut Offer) {
    if matches!(offer.sending, Sending::Busy(_) | Sending::Sent(_)) {
        return;
    }
    let Some(relay) = crate::commands::net::relay_address() else {
        offer.sending = Sending::Failed("no relay is set (`relay` in settings.json)".into());
        return;
    };
    let r = &offer.report;
    info!("report: sending {} bytes to the relay", r.text.len());
    offer.sending = Sending::Busy(Mutex::new(crate::commands::net::relay::send_report(relay, r.code.clone(), r.player, r.text.clone().into_bytes())));
}

/// The relay's answer, once it comes.
fn poll(offer: Option<ResMut<Offer>>) {
    let Some(mut offer) = offer else { return };
    let Sending::Busy(rx) = &offer.sending else { return };
    let answer = match rx.lock().map(|rx| rx.try_recv()) {
        Ok(Ok(answer)) => answer,
        Ok(Err(std::sync::mpsc::TryRecvError::Empty)) => return,
        _ => Err("the sending stopped".into()),
    };
    offer.sending = match answer {
        Ok(id) => {
            info!("report: the relay stored it as {id}");
            Sending::Sent(id)
        }
        Err(why) => {
            warn!("report: not sent: {why}");
            Sending::Failed(why)
        }
    };
}
