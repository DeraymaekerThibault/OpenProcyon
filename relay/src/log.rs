//! The relay log: one line per event, `<UTC time> <game code or -> <event> key=value ...`. It never holds what the machines send
//! each other, only that it happened (bytes, durations, reasons), and the addresses involved only shortened (`mask`), so no line
//! points to one person (#833 phase C, docs/relay-data.md). The limits use the full addresses, in memory only.
//! The file is opened for each line, so logrotate can move it away without a signal.
use std::fmt;
use std::fs::OpenOptions;
use std::io::Write;
use std::net::IpAddr;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

pub struct Log {
    file: Option<PathBuf>,
    lock: Mutex<()>,
}

impl Log {
    pub fn new(dir: Option<PathBuf>) -> std::io::Result<Log> {
        let file = match dir {
            Some(dir) => {
                std::fs::create_dir_all(&dir)?;
                let file = dir.join("relay.log");
                OpenOptions::new().create(true).append(true).open(&file)?;
                Some(file)
            }
            None => None,
        };
        Ok(Log { file, lock: Mutex::new(()) })
    }

    /// One event of game `code` ("-" when the event has none).
    pub fn event(&self, code: &str, what: fmt::Arguments) {
        let line = format!("{} {code} {what}\n", utc_now());
        let _held = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        let written = self.file.as_ref().and_then(|f| OpenOptions::new().create(true).append(true).open(f).ok()).map(|mut f| f.write_all(line.as_bytes()).is_ok());
        if written != Some(true) {
            let _ = std::io::stderr().write_all(line.as_bytes());
        }
    }
}

/// An address as the log writes it: an IPv4 address's network (its last number 0), an IPv6 address's first 48 bits (a site),
/// enough to see one network's trouble, not one machine's.
pub fn mask(ip: IpAddr) -> IpAddr {
    match ip {
        IpAddr::V4(v4) => {
            let [a, b, c, _] = v4.octets();
            IpAddr::from([a, b, c, 0])
        }
        IpAddr::V6(v6) => match v6.to_ipv4_mapped() {
            Some(v4) => mask(IpAddr::V4(v4)),
            None => {
                let s = v6.segments();
                IpAddr::from([s[0], s[1], s[2], 0, 0, 0, 0, 0])
            }
        },
    }
}

fn utc_now() -> String {
    let secs = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    utc(secs)
}

/// `secs` since 1970 as `YYYY-MM-DDTHH:MM:SSZ` (the civil-from-days conversion of the proleptic Gregorian calendar).
pub(crate) fn utc(secs: u64) -> String {
    let (days, rem) = ((secs / 86_400) as i64, secs % 86_400);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z", rem / 3600, rem / 60 % 60, rem % 60)
}

#[cfg(test)]
mod tests {
    #[test]
    fn addresses_are_shortened() {
        let m = |s: &str| super::mask(s.parse().unwrap()).to_string();
        assert_eq!(m("203.0.113.7"), "203.0.113.0");
        assert_eq!(m("2001:db8:abcd:12:1:2:3:4"), "2001:db8:abcd::");
        assert_eq!(m("::ffff:198.51.100.4"), "198.51.100.0");
    }

    #[test]
    fn utc_dates() {
        assert_eq!(super::utc(0), "1970-01-01T00:00:00Z");
        assert_eq!(super::utc(951_782_400), "2000-02-29T00:00:00Z");
        assert_eq!(super::utc(1_798_761_599), "2026-12-31T23:59:59Z");
    }
}
