//! Update check (#894): whether a newer release of this program exists, so small releases reach players without an announcement.
//! Not retail: this module only decides: it reads GitHub's list of releases and says which one is newer; each program draws its own
//! line (the game's main menu, the editor's status bar) and the editor links this module rather than keeping a copy.
//!
//! What it may contact is not built in: the repository comes from `updates` in `release.json` beside the program
//! (`commands::net::RELEASE_FILE`, written by `tools/package_release.py`), so a build without that file (a checkout, tests, CI, a
//! fork that leaves the key out) never checks. The request carries no personal data: its User-Agent names the program, and GitHub
//! sees the address it comes from, as for any web request. Every failure (offline, rate-limited, a bad reply) means "nothing newer", never an error.
use bevy::prelude::*;
use serde_json::Value;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

/// The environment variable that turns the check off (`0`, `false`, `off` or `no`), for scripted runs and CI; shared with the editor.
pub const ENV: &str = "PROCYON_UPDATE_CHECK";
/// Development only: `PROCYON_UPDATE_FAKE=v9.9.9` shows that release as newer without asking anything, so a screenshot run
/// (`tools/shot.sh ... --menu main`) can picture the main menu's line.
pub const FAKE_ENV: &str = "PROCYON_UPDATE_FAKE";
/// All the request says about the program (GitHub refuses requests without a User-Agent).
pub const USER_AGENT: &str = "OpenProcyon";
/// The key of `release.json` that names the repository whose releases are checked (`owner/name`).
pub const RELEASE_KEY: &str = "updates";
/// How many releases one request lists. GitHub lists the newest first by date; the highest version among them wins, so the order
/// and the pre-release mark (every engine release has it so far) do not matter.
pub const PER_PAGE: u32 = 10;
/// The largest reply read: ten releases with their notes come to about 70 KB.
pub const REPLY_MAX: u64 = 1024 * 1024;
/// How long the whole request may take, connection included.
pub const TIMEOUT: Duration = Duration::from_secs(5);

/// A release newer than the running program: its version (`v1.2.3`) and its page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Newer {
    pub version: String,
    pub url: String,
}

/// The repository `release.json` names for the check (`{"updates": "owner/name"}`), when it is a plausible GitHub `owner/name`.
pub fn release_repo(doc: &Value) -> Option<String> {
    let repo = doc.get(RELEASE_KEY)?.as_str()?.trim();
    let (owner, name) = repo.split_once('/')?;
    let part = |p: &str| !p.is_empty() && p.len() <= 100 && p != "." && p != ".." && p.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c));
    (part(owner) && part(name)).then(|| repo.to_string())
}

/// The request for `repo`'s releases (GitHub's REST API, no authentication).
pub fn releases_url(repo: &str) -> String {
    format!("https://api.github.com/repos/{repo}/releases?per_page={PER_PAGE}")
}

/// A release tag as a version: `v1.2.3` or `1.2.3`, three numbers and nothing else (a `-rc1` or `+build` tag is not a release
/// players are pointed to).
pub fn tag_version(tag: &str) -> Option<[u64; 3]> {
    let core = tag.strip_prefix('v').unwrap_or(tag);
    if core.split('.').count() != 3 || !core.chars().all(|c| c.is_ascii_digit() || c == '.') {
        return None;
    }
    crate::modding::parse_version(core)
}

/// The newest release in `reply` (GitHub's JSON list of `repo`'s releases) when it is newer than `current`; None for anything else,
/// a reply that is not such a list included. Drafts are skipped. The page is built from `repo` and the tag, never taken from the reply.
pub fn newest(repo: &str, reply: &str, current: &str) -> Option<Newer> {
    let current = crate::modding::parse_version(current)?;
    let list: Value = serde_json::from_str(reply).ok()?;
    let (version, tag) = list
        .as_array()?
        .iter()
        .filter(|r| r.get("draft").and_then(Value::as_bool) != Some(true))
        .filter_map(|r| r.get("tag_name")?.as_str().and_then(|t| Some((tag_version(t)?, t))))
        .max_by_key(|(v, _)| *v)?;
    if version <= current {
        return None;
    }
    let url = format!("https://github.com/{repo}/releases/tag/{tag}");
    Some(Newer { version: format!("v{}.{}.{}", version[0], version[1], version[2]), url })
}

/// Whether this run checks: not a scripted run (`--script`, `--shot`, a battle started from the command line), not turned off by
/// [`ENV`] (its value is given here), and the player's option is on.
pub fn enabled(env: Option<&str>, scripted: bool, setting: bool) -> bool {
    let off = env.is_some_and(|v| ["0", "false", "off", "no"].contains(&v.trim().to_ascii_lowercase().as_str()));
    setting && !scripted && !off
}

/// Whether [`ENV`] leaves the check on (read from this process's environment).
pub fn env_allows() -> bool {
    enabled(std::env::var(ENV).ok().as_deref(), false, true)
}

/// The repository named by `release.json` beside this program; None without that file or key (a build that is not a release).
pub fn release_file_repo() -> Option<String> {
    let path = std::env::current_exe().ok()?.parent()?.join(crate::commands::net::RELEASE_FILE);
    release_repo(&crate::data::try_json(&path)?)
}

/// GET `url` and the body as text; None on any failure (no connection, timeout, a status other than 2xx, a body over [`REPLY_MAX`]
/// or not UTF-8). The certificate is checked against the system's trust store (rustls with ring and the platform verifier), so a
/// network that re-signs HTTPS with a certificate the system trusts still works; a proxy in `HTTPS_PROXY` / `ALL_PROXY` is used.
/// Sends only `user_agent` and GitHub's `Accept` header.
pub fn fetch(url: &str, user_agent: &str, timeout: Duration) -> Option<String> {
    use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
    // rustls deprecates its ring provider since 0.23.48 for want of post-quantum key exchange, which guards recorded traffic against
    // later decryption: this request reads a public release list, so nothing in it needs that. aws-lc-rs, which has it, is a large
    // C build (#894). PROVISIONAL: decide again when rustls drops ring.
    #[allow(deprecated)]
    let provider = rustls::crypto::ring::default_provider();
    let tls = TlsConfig::builder().provider(TlsProvider::Rustls).root_certs(RootCerts::PlatformVerifier).unversioned_rustls_crypto_provider(Arc::new(provider)).build();
    let agent: ureq::Agent = ureq::Agent::config_builder().tls_config(tls).timeout_global(Some(timeout)).user_agent(user_agent).build().into();
    let mut reply = agent.get(url).header("Accept", "application/vnd.github+json").call().ok()?;
    reply.body_mut().with_config().limit(REPLY_MAX).read_to_string().ok()
}

/// A check running on its own thread: one request to `repo`'s release list, answered once. Dropped unread, the thread finishes alone.
pub struct Check {
    rx: Mutex<Receiver<Option<Newer>>>,
    answer: OnceLock<Option<Newer>>,
}

impl Check {
    /// Starts the check of `repo` against `current` (the running program's version); `user_agent` is all the request says about it.
    pub fn spawn(repo: String, current: &'static str, user_agent: &'static str) -> Check {
        Check::spawn_with(move || fetch(&releases_url(&repo), user_agent, TIMEOUT).and_then(|reply| newest(&repo, &reply, current)))
    }

    /// A check that has already answered (`FAKE_ENV`, tests).
    pub fn answered(answer: Option<Newer>) -> Check {
        let (_, rx) = std::sync::mpsc::channel();
        Check { rx: Mutex::new(rx), answer: OnceLock::from(answer) }
    }

    fn spawn_with(work: impl FnOnce() -> Option<Newer> + Send + 'static) -> Check {
        let (tx, rx) = std::sync::mpsc::channel();
        // A thread that cannot start drops `tx` with its closure: the answer is then "nothing newer".
        let _ = std::thread::Builder::new().name("update-check".into()).spawn(move || {
            let _ = tx.send(work());
        });
        Check { rx: Mutex::new(rx), answer: OnceLock::new() }
    }

    /// The newer release, once the answer has come and if there is one; None while waiting, when nothing is newer and on any
    /// failure. Cheap: call it every frame.
    pub fn newer(&self) -> Option<&Newer> {
        if self.answer.get().is_none() {
            let answer = match self.rx.lock().map(|rx| rx.try_recv()) {
                Ok(Ok(answer)) => answer,
                Ok(Err(TryRecvError::Empty)) => return None,
                Ok(Err(TryRecvError::Disconnected)) | Err(_) => None,
            };
            let _ = self.answer.set(answer);
        }
        self.answer.get()?.as_ref()
    }

    /// Whether the answer has come (found or not).
    pub fn done(&self) -> bool {
        let _ = self.newer();
        self.answer.get().is_some()
    }
}

/// The update check of this run, while it runs and once it has answered; absent when this run does not check. The main menu shows
/// [`Check::newer`] while the Check for Updates option is on.
#[derive(Resource)]
pub struct Notice(pub Check);

impl Notice {
    /// The release to show, if any.
    pub fn newer(&self) -> Option<&Newer> {
        self.0.newer()
    }
}

/// Starts the check at start-up and opens the release page when the main menu's line is clicked.
pub fn plugin(app: &mut App) {
    app.add_systems(Startup, start).add_systems(Update, open_page);
}

/// What a run does about updates.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Plan {
    /// [`FAKE_ENV`]: show this release, ask nothing.
    Fake(Newer),
    /// Ask about this repository's releases.
    Ask(String),
    Nothing,
}

/// The plan from [`FAKE_ENV`] and [`ENV`] (their values), whether the run is scripted, the player's option and the repository
/// `release.json` names.
fn plan(fake: Option<&str>, env: Option<&str>, scripted: bool, setting: bool, repo: Option<String>) -> Plan {
    if let Some(v) = fake.and_then(tag_version) {
        let version = format!("v{}.{}.{}", v[0], v[1], v[2]);
        let url = repo.map(|r| format!("https://github.com/{r}/releases/tag/{version}")).unwrap_or_default();
        return Plan::Fake(Newer { version, url });
    }
    match repo {
        Some(repo) if enabled(env, scripted, setting) => Plan::Ask(repo),
        _ => Plan::Nothing,
    }
}

fn start(mut commands: Commands, settings: Option<Res<crate::menu::Settings>>) {
    let setting = settings.is_none_or(|s| s.update_check);
    let fake = std::env::var(FAKE_ENV).ok();
    let env = std::env::var(ENV).ok();
    let check = match plan(fake.as_deref(), env.as_deref(), crate::is_scripted(crate::cli::args()), setting, release_file_repo()) {
        Plan::Fake(newer) => Check::answered(Some(newer)),
        Plan::Ask(repo) => {
            info!("update: asking GitHub for {repo}'s newest release");
            Check::spawn(repo, env!("CARGO_PKG_VERSION"), USER_AGENT)
        }
        Plan::Nothing => return,
    };
    commands.insert_resource(Notice(check));
}

/// The main menu's line (`Action::OpenUpdate`): the release page in the system's browser.
#[allow(deprecated)] // Interaction, see pointer.rs
fn open_page(q: Query<(&Interaction, &crate::menu::Action), Changed<Interaction>>, notice: Option<Res<Notice>>) {
    let Some(url) = notice.as_deref().and_then(Notice::newer).map(|n| n.url.clone()).filter(|u| !u.is_empty()) else { return };
    if q.iter().any(|(i, a)| matches!(a, crate::menu::Action::OpenUpdate) && crate::pointer::down(i))
        && let Err(e) = crate::report::open(std::path::Path::new(&url))
    {
        warn!("update: cannot open {url}: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const REPO: &str = "DeraymaekerThibault/OpenProcyon";
    /// A page GitHub could name in its reply; the link must never be it. (Its own line: `tests/test_layers.py` cuts lines at `//`.)
    const ELSEWHERE: &str = "https://example.invalid/";

    fn reply(releases: &[(&str, bool)]) -> String {
        let list: Vec<Value> = releases.iter().map(|(tag, draft)| json!({"tag_name": tag, "draft": draft, "prerelease": true, "html_url": ELSEWHERE})).collect();
        Value::Array(list).to_string()
    }

    #[test]
    fn a_newer_release_is_found_and_its_page_is_built_from_the_tag() {
        let found = newest(REPO, &reply(&[("v0.3.1", false), ("v0.3.0", false)]), "0.3.0").unwrap();
        assert_eq!(found.version, "v0.3.1");
        assert_eq!(found.url, "https://github.com/DeraymaekerThibault/OpenProcyon/releases/tag/v0.3.1", "not the reply's html_url");
    }

    #[test]
    fn the_same_or_an_older_release_is_nothing() {
        assert_eq!(newest(REPO, &reply(&[("v0.3.0", false)]), "0.3.0"), None);
        assert_eq!(newest(REPO, &reply(&[("v0.2.0", false)]), "0.3.0"), None);
        assert_eq!(newest(REPO, &reply(&[]), "0.3.0"), None);
    }

    #[test]
    fn the_highest_version_wins_whatever_the_order() {
        let found = newest(REPO, &reply(&[("v0.3.1", false), ("v0.10.0", false), ("v0.4.2", false)]), "0.3.0").unwrap();
        assert_eq!(found.version, "v0.10.0", "numbers, not text: 10 > 4");
        assert_eq!(newest(REPO, &reply(&[("1.0.0", false)]), "0.3.0").unwrap().version, "v1.0.0", "a tag without v");
    }

    #[test]
    fn drafts_and_suffixed_or_malformed_tags_are_skipped() {
        assert_eq!(newest(REPO, &reply(&[("v9.0.0", true)]), "0.3.0"), None, "draft");
        for tag in ["v9.0.0-rc1", "v9.0.0+build", "v9.0", "v9.0.0.1", "latest", "v9.0.x", "", "v 9.0.0"] {
            assert_eq!(newest(REPO, &reply(&[(tag, false)]), "0.3.0"), None, "{tag}");
        }
        let found = newest(REPO, &reply(&[("v9.0.0-rc1", false), ("v0.3.1", false)]), "0.3.0").unwrap();
        assert_eq!(found.version, "v0.3.1", "a bad tag does not hide a good one");
    }

    #[test]
    fn a_bad_reply_is_nothing() {
        for bad in ["", "not json", "{}", r#"{"message": "API rate limit exceeded"}"#, "[1, 2]", r#"[{"tag_name": 5}]"#] {
            assert_eq!(newest(REPO, bad, "0.3.0"), None, "{bad}");
        }
        assert_eq!(newest(REPO, &reply(&[("v9.0.0", false)]), "not a version"), None);
    }

    #[test]
    fn release_json_names_the_repository() {
        assert_eq!(release_repo(&json!({"relay": "x:1", "updates": REPO})).as_deref(), Some(REPO));
        assert_eq!(release_repo(&json!({"updates": " a-b/c_d.e "})).as_deref(), Some("a-b/c_d.e"));
        for bad in [
            json!({}),
            json!({"updates": 5}),
            json!({"updates": ""}),
            json!({"updates": "no-slash"}),
            json!({"updates": "a/b/c"}),
            json!({"updates": "/b"}),
            json!({"updates": "a/"}),
            json!({"updates": "../b"}),
            json!({"updates": "a/b?x=1"}),
            json!({"updates": "a b/c"}),
        ] {
            assert_eq!(release_repo(&bad), None, "{bad}");
        }
        assert_eq!(releases_url(REPO), "https://api.github.com/repos/DeraymaekerThibault/OpenProcyon/releases?per_page=10");
    }

    /// A one-request HTTP server on localhost: answers with `status` and `body` after `delay`; the join handle gives the request.
    fn serve(status: &'static str, body: Vec<u8>, delay: Duration) -> (String, std::thread::JoinHandle<String>) {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/releases", listener.local_addr().unwrap());
        let handle = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = Vec::new();
            let mut byte = [0u8; 1];
            while !request.ends_with(b"\r\n\r\n") && stream.read(&mut byte).unwrap_or(0) == 1 {
                request.push(byte[0]);
            }
            std::thread::sleep(delay);
            let head = format!("HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
            let _ = stream.write_all(head.as_bytes()).and_then(|_| stream.write_all(&body));
            String::from_utf8_lossy(&request).into_owned()
        });
        (url, handle)
    }

    const QUICK: Duration = Duration::from_secs(5);

    #[test]
    fn fetch_reads_the_reply_and_sends_only_the_user_agent_and_accept() {
        let (url, server) = serve("200 OK", b"[]".to_vec(), Duration::ZERO);
        assert_eq!(fetch(&url, "OpenProcyon", QUICK).as_deref(), Some("[]"));
        let request = server.join().unwrap().to_ascii_lowercase();
        let mut names: Vec<&str> = request.lines().skip(1).filter_map(|l| l.split_once(':')).map(|(name, _)| name.trim()).collect();
        names.sort();
        assert_eq!(names, ["accept", "host", "user-agent"], "{request}");
        assert!(request.contains("user-agent: openprocyon\r\n") && request.contains("accept: application/vnd.github+json"), "{request}");
    }

    #[test]
    fn fetch_failures_are_nothing() {
        let (url, server) = serve("404 Not Found", b"{}".to_vec(), Duration::ZERO);
        assert_eq!(fetch(&url, "OpenProcyon", QUICK), None, "a status other than 2xx");
        server.join().unwrap();
        let (url, server) = serve("403 Forbidden", br#"{"message": "API rate limit exceeded"}"#.to_vec(), Duration::ZERO);
        assert_eq!(fetch(&url, "OpenProcyon", QUICK), None, "rate-limited");
        server.join().unwrap();
        let (url, server) = serve("200 OK", vec![b' '; REPLY_MAX as usize + 1], Duration::ZERO);
        assert_eq!(fetch(&url, "OpenProcyon", QUICK), None, "a reply over REPLY_MAX");
        server.join().unwrap();
        let (url, server) = serve("200 OK", b"[]".to_vec(), Duration::from_millis(1500));
        assert_eq!(fetch(&url, "OpenProcyon", Duration::from_millis(300)), None, "too slow");
        server.join().unwrap();
        // nothing listens there any more
        let closed = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap();
        assert_eq!(fetch(&format!("http://{closed}/"), "OpenProcyon", QUICK), None, "no connection");
    }

    fn wait(check: &Check) {
        let start = std::time::Instant::now();
        while !check.done() {
            assert!(start.elapsed() < Duration::from_secs(10), "the check never answered");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn a_check_answers_once_and_keeps_its_answer() {
        let url = "https://github.com/a/b/releases/tag/v9.0.0".to_string();
        let newer = Newer { version: "v9.0.0".into(), url };
        let found = newer.clone();
        let check = Check::spawn_with(move || Some(found));
        wait(&check);
        assert_eq!(check.newer(), Some(&newer));
        assert_eq!(check.newer(), Some(&newer), "asked again: the same answer, though the channel is closed now");
        let nothing = Check::spawn_with(|| None);
        wait(&nothing);
        assert_eq!(nothing.newer(), None);
        let failed = Check::spawn_with(|| panic!("the request thread failed"));
        wait(&failed);
        assert_eq!(failed.newer(), None, "a thread that died is nothing newer");
    }

    /// The real request, through whatever network this machine has: `cargo test --lib update -- --ignored`.
    #[test]
    #[ignore = "asks GitHub over the internet"]
    fn github_answers_with_a_list_of_releases() {
        let reply = fetch(&releases_url(REPO), "OpenProcyon", TIMEOUT).expect("no reply from GitHub");
        let list: Value = serde_json::from_str(&reply).unwrap();
        assert!(list.as_array().is_some_and(|l| l.iter().any(|r| r["tag_name"].as_str().and_then(tag_version).is_some())), "{reply:.200}");
        assert_eq!(newest(REPO, &reply, "999.0.0"), None);
        assert!(newest(REPO, &reply, "0.0.1").is_some());
    }

    #[test]
    fn a_run_asks_only_as_a_release_with_the_check_on() {
        let repo = || Some(REPO.to_string());
        assert_eq!(plan(None, None, false, true, repo()), Plan::Ask(REPO.into()));
        assert_eq!(plan(None, None, false, true, None), Plan::Nothing, "no release.json: a checkout, tests, CI");
        assert_eq!(plan(None, Some("0"), false, true, repo()), Plan::Nothing);
        assert_eq!(plan(None, None, true, true, repo()), Plan::Nothing, "a scripted run");
        assert_eq!(plan(None, None, false, false, repo()), Plan::Nothing, "the option off");
        let fake = plan(Some("9.9.9"), Some("0"), true, false, None);
        assert_eq!(fake, Plan::Fake(Newer { version: "v9.9.9".into(), url: String::new() }), "the dev hook asks nothing, whatever else");
        let Plan::Fake(n) = plan(Some("v9.9.9"), None, false, true, repo()) else { panic!() };
        assert_eq!(n.url, format!("https://github.com/{REPO}/releases/tag/v9.9.9"));
        assert_eq!(plan(Some("soon"), None, false, true, repo()), Plan::Ask(REPO.into()), "a bad fake is ignored");
        assert_eq!(Check::answered(Some(n.clone())).newer(), Some(&n));
        assert!(Check::answered(None).done());
    }

    #[test]
    fn opt_outs() {
        assert!(enabled(None, false, true));
        assert!(enabled(Some("1"), false, true));
        assert!(!enabled(None, false, false), "the player's option");
        assert!(!enabled(None, true, true), "a scripted run");
        for off in ["0", "false", "OFF", " no "] {
            assert!(!enabled(Some(off), false, true), "{off}");
        }
    }
}
