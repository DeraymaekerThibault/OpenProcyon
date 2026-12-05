//! Reports of failed matches (#833 phase C): a player who chooses to send one gives the relay a file of bytes, which the relay
//! stores in `report_dir` and never opens. The file's name is built by the relay from checked values only (time, game code,
//! player number, random digits), never from text the client sent. Old reports are deleted after `report_days`.
//!
//! ```text
//! client -> relay   {"relay":1,"op":"report","code":"K7QXM","player":1,"bytes":52311}
//! relay  -> client  {"relay":1,"ready":true}            (or an error line, then the close)
//! client -> relay   the 52311 bytes
//! relay  -> client  {"relay":1,"ok":true,"report":"20261205T201402Z-K7QXM-p1-3f9a01c2"}
//! ```
use crate::json::Json;
use crate::{Lines, Shared, Slot, VERSION, code_of, error_line, refuse, send};
use std::fs;
use std::io::{self, Read, Write};
use std::net::Shutdown;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

/// File endings: a stored report, and one still arriving.
const DONE: &str = "report";
const PART: &str = "part";
/// A `.part` file older than this is left over from a crash and deleted.
const PART_AGE: Duration = Duration::from_secs(60 * 60);
/// How often old reports are looked for.
pub const EXPIRE_EVERY: Duration = Duration::from_secs(60 * 60);
/// Highest player number a report may carry (a match has at most 8 rows; room to spare).
const MAX_PLAYER: u64 = 15;
/// Reports the relay takes at once, from all addresses together; one more is refused (`busy`). A report is a player's choice after
/// a failed match, so a few at once is plenty, and it bounds the disk and time arriving reports hold.
pub const UPLOADS_AT_ONCE: usize = 4;

/// A report being received: counted in `State::uploads`, and its announced bytes in `State::upload_bytes` (so reports arriving
/// together cannot overshoot `report_space`), until dropped.
struct Upload {
    shared: Arc<Shared>,
    bytes: u64,
}

impl Drop for Upload {
    fn drop(&mut self) {
        let mut st = self.shared.state();
        st.uploads -= 1;
        st.upload_bytes -= self.bytes;
    }
}

pub fn report(shared: &Arc<Shared>, mut lines: Lines, slot: Slot, msg: &Json) {
    let (cfg, ip) = (&shared.cfg, slot.ip);
    let code = match msg.get("code") {
        None => Some(None),
        Some(_) => code_of(msg).map(Some),
    };
    let player = match msg.get("player") {
        None => Some(None),
        Some(p) => p.as_uint().filter(|p| *p <= MAX_PLAYER).map(Some),
    };
    let bytes = msg.get("bytes").and_then(Json::as_uint).filter(|b| *b > 0);
    let label = code.clone().flatten().unwrap_or_else(|| "-".into());
    let checked = (|| {
        let dir = cfg.report_dir.as_ref().ok_or("reports_off")?;
        let (Some(code), Some(player), Some(bytes)) = (code, player, bytes) else { return Err("bad_request") };
        if bytes > cfg.report_max {
            return Err("too_large");
        }
        let stored = stored_bytes(dir);
        let mut st = shared.state();
        if st.uploads >= UPLOADS_AT_ONCE {
            return Err("busy");
        }
        let now = Instant::now();
        let sent = st.reports_by_ip.entry(ip).or_default();
        sent.retain(|t| now.duration_since(*t) < Duration::from_secs(60 * 60));
        if sent.len() >= cfg.reports_per_hour {
            return Err("too_many_reports");
        }
        sent.push_back(now);
        if stored.saturating_add(st.upload_bytes).saturating_add(bytes) > cfg.report_space {
            return Err("full");
        }
        st.uploads += 1;
        st.upload_bytes += bytes;
        Ok((dir.clone(), code, player, Upload { shared: shared.clone(), bytes }))
    })();
    let (dir, code, player, upload) = match checked {
        Ok(c) => c,
        Err(why) => {
            shared.log.event(&label, format_args!("report_refused ip={ip} reason={why}", ip = crate::log::mask(ip)));
            refuse(&lines.stream, why);
            return;
        }
    };
    let bytes = upload.bytes;
    if send(&lines.stream, &format!(r#"{{"relay":{VERSION},"ready":true}}"#)).is_err() {
        return;
    }
    let stem = name(SystemTime::now(), code.as_deref(), player, shared.random.next() as u32);
    let part = dir.join(format!("{stem}.{PART}"));
    let stored = receive(&mut lines, &dir, &part, bytes as usize, Instant::now() + cfg.report_time);
    if stored.is_err() {
        let _ = fs::remove_file(&part);
    }
    match stored.and_then(|()| fs::rename(&part, dir.join(format!("{stem}.{DONE}"))).map_err(Failed::Store)) {
        Err(Failed::Read(e)) => {
            let why = if matches!(e.kind(), io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock) { "too_slow" } else { "cut_off" };
            shared.log.event(&label, format_args!("report_refused ip={ip} reason={why}", ip = crate::log::mask(ip)));
            let _ = send(&lines.stream, &error_line(why));
        }
        Ok(()) => {
            shared.log.event(&label, format_args!("report_stored player={} bytes={bytes} report={stem}", player.map_or("-".into(), |p| p.to_string())));
            let _ = send(&lines.stream, &format!(r#"{{"relay":{VERSION},"ok":true,"report":"{stem}"}}"#));
        }
        Err(Failed::Store(e)) => {
            shared.log.event(&label, format_args!("report_refused ip={ip} reason=store_failed error={:?}", e.kind(), ip = crate::log::mask(ip)));
            let _ = send(&lines.stream, &error_line("store_failed"));
        }
    }
    let _ = lines.stream.shutdown(Shutdown::Both);
    drop(upload);
}

/// Why a report was not stored: its bytes did not all arrive, or they could not be written.
enum Failed {
    Read(io::Error),
    Store(io::Error),
}

/// Writes exactly `n` bytes, what came with the first line and then the rest by `deadline`, to the new file `part`, as they arrive
/// (never the whole report in memory), and syncs it. The caller renames it once whole, so a half-written report never looks stored.
fn receive(lines: &mut Lines, dir: &Path, part: &Path, n: usize, deadline: Instant) -> Result<(), Failed> {
    fs::create_dir_all(dir).map_err(Failed::Store)?;
    let mut f = fs::OpenOptions::new().write(true).create_new(true).open(part).map_err(Failed::Store)?;
    let mut first = std::mem::take(&mut lines.buf);
    first.truncate(n);
    f.write_all(&first).map_err(Failed::Store)?;
    let mut got = first.len();
    let mut chunk = [0; 16 * 1024];
    while got < n {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(Failed::Read(io::ErrorKind::TimedOut.into()));
        }
        lines.stream.set_read_timeout(Some(left)).map_err(Failed::Read)?;
        let want = (n - got).min(chunk.len());
        match lines.stream.read(&mut chunk[..want]) {
            Ok(0) => return Err(Failed::Read(io::ErrorKind::UnexpectedEof.into())),
            Ok(k) => {
                f.write_all(&chunk[..k]).map_err(Failed::Store)?;
                got += k;
            }
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(Failed::Read(e)),
        }
    }
    f.sync_all().map_err(Failed::Store)
}

/// A report's file name without its ending: `<UTC time>-<code or none>-p<player or x>-<8 hex digits>`.
pub fn name(at: SystemTime, code: Option<&str>, player: Option<u64>, random: u32) -> String {
    let secs = at.duration_since(SystemTime::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let time: String = crate::log::utc(secs).chars().filter(|c| c.is_ascii_alphanumeric()).collect();
    let player = player.map_or("x".into(), |p| p.to_string());
    format!("{time}-{}-p{player}-{random:08x}", code.unwrap_or("none"))
}

/// The files of `dir` the relay wrote, with their ending.
fn ours(dir: &Path) -> Vec<(PathBuf, fs::Metadata, bool)> {
    let Ok(entries) = fs::read_dir(dir) else { return vec![] };
    entries
        .flatten()
        .filter_map(|e| {
            let path = e.path();
            let done = match path.extension().and_then(|x| x.to_str()) {
                Some(DONE) => true,
                Some(PART) => false,
                _ => return None,
            };
            let meta = e.metadata().ok().filter(fs::Metadata::is_file)?;
            Some((path, meta, done))
        })
        .collect()
}

/// Bytes the stored reports take. Reports still arriving count by what they announced (`State::upload_bytes`), not by their
/// `.part` file; a `.part` left by a crash is not counted until `expire` deletes it.
fn stored_bytes(dir: &Path) -> u64 {
    ours(dir).iter().filter(|(_, _, done)| *done).map(|(_, m, _)| m.len()).sum()
}

/// Deletes reports older than `max_age` and `.part` files left over from a crash; returns how many went. Other files in the
/// folder are never touched.
pub fn expire(dir: &Path, max_age: Duration, now: SystemTime) -> usize {
    let mut gone = 0;
    for (path, meta, done) in ours(dir) {
        let age = meta.modified().ok().and_then(|m| now.duration_since(m).ok()).unwrap_or_default();
        if age >= if done { max_age } else { PART_AGE } && fs::remove_file(&path).is_ok() {
            gone += 1;
        }
    }
    gone
}

/// Deletes old reports now and every `EXPIRE_EVERY`, logging how many went.
pub fn janitor(shared: Arc<Shared>) {
    let Some(dir) = shared.cfg.report_dir.clone() else { return };
    let max_age = Duration::from_secs(shared.cfg.report_days * 24 * 60 * 60);
    loop {
        let gone = expire(&dir, max_age, SystemTime::now());
        if gone > 0 {
            shared.log.event("-", format_args!("reports_deleted count={gone} older_than_days={}", shared.cfg.report_days));
        }
        std::thread::sleep(EXPIRE_EVERY);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_holds_only_checked_values() {
        let at = SystemTime::UNIX_EPOCH + Duration::from_secs(1_798_761_599);
        assert_eq!(name(at, Some("K7QXM"), Some(1), 0x3f9a01c2), "20261231T235959Z-K7QXM-p1-3f9a01c2");
        assert_eq!(name(at, None, None, 7), "20261231T235959Z-none-px-00000007");
    }

    #[test]
    fn old_reports_and_leftover_parts_go_and_nothing_else() {
        let dir = std::env::temp_dir().join(format!("relay-expire-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let now = SystemTime::now();
        let file = |name: &str, age_secs: u64| {
            let path = dir.join(name);
            let f = fs::File::create(&path).unwrap();
            f.set_modified(now - Duration::from_secs(age_secs)).unwrap();
        };
        let day = 24 * 60 * 60;
        file("old.report", 31 * day);
        file("new.report", 29 * day);
        file("crashed.part", 2 * 60 * 60);
        file("arriving.part", 60);
        file("notes.txt", 400 * day);
        assert_eq!(expire(&dir, Duration::from_secs(30 * day), now), 2);
        let mut left: Vec<String> = fs::read_dir(&dir).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        left.sort();
        assert_eq!(left, ["arriving.part", "new.report", "notes.txt"]);
        assert_eq!(stored_bytes(&dir), 0);
        let _ = fs::remove_dir_all(&dir);
    }
}
