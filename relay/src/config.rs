//! The relay's settings: a `key = value` file (`relay.conf.example` lists every key with its default). A missing key keeps its
//! default; an unknown key or a bad value stops the relay at start, so a typo never runs with a limit silently off.
//!
//! PROVISIONAL: every default below is a first guess, to be checked against real internet matches (#833). The reasoning is next
//! to each one.
use std::path::PathBuf;
use std::time::Duration;

#[derive(Debug, Clone)]
pub struct Config {
    /// Address and TCP port to listen on.
    pub listen: String,
    /// Folder of `relay.log`; None writes the log to stderr (journald under systemd).
    pub log_dir: Option<PathBuf>,
    /// Longest line the relay reads: the first line of a connection and a host's control lines (a `GameInfo` is a few hundred bytes).
    pub max_line: usize,
    /// A connection must send its whole first line within this.
    pub first_line: Duration,
    /// Bytes a second each direction of a splice may carry, and the burst it may send at once (0 = no cap). A turn is a few hundred
    /// bytes 30 times a second; the host sends every player's turns to each joiner, and a lobby hello can be a large line.
    pub bandwidth: u64,
    pub burst: u64,
    /// Open connections from one IP address, and in all. A host behind one address with its joiners behind the same one (a LAN party
    /// using the relay) holds a control, 7 accepts and 7 joins.
    pub conns_per_ip: usize,
    pub conns_total: usize,
    /// Join attempts one IP address may make a minute (also what makes guessing codes slow).
    pub joins_per_minute: usize,
    /// Games listed from one IP address, and in all.
    pub games_per_ip: usize,
    pub games_total: usize,
    /// How long a joiner is held for the host to accept it (#833: 10 s).
    pub join_wait: Duration,
    /// A splice that carried no byte either way for this long is closed. Longer than the game's own `SILENT_FOR` (30 s), which pings
    /// every 5 s, so the game always gives up first.
    pub splice_idle: Duration,
    /// A host's control connection that sent nothing (not even a ping) for this long is closed and its game unlisted.
    pub control_idle: Duration,
    /// A game with no join and no `info` update for this long is dropped.
    pub lobby_unused: Duration,
    /// Characters in a game code (#833: 4 to 6).
    pub code_len: usize,
    /// Folder the players' reports of failed matches are stored in (#833 phase C); None refuses reports (`reports_off`).
    pub report_dir: Option<PathBuf>,
    /// Largest report, in bytes (#833: 2 MB). A run's log is well under that; a desync's CSVs are a few hundred KB.
    pub report_max: u64,
    /// Reports one IP address may send an hour. A match that ends badly gives one report per machine; a LAN party behind one
    /// address sends up to 8 at once.
    pub reports_per_hour: usize,
    /// Bytes all stored reports may take; a report past it is refused (`full`), so a flood cannot fill the disk.
    pub report_space: u64,
    /// Days a report is kept before the relay deletes it (#833: 30, like the log).
    pub report_days: u64,
    /// A report must arrive whole within this.
    pub report_time: Duration,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            listen: "0.0.0.0:47625".into(),
            log_dir: None,
            max_line: 4096,
            first_line: Duration::from_secs(10),
            bandwidth: 64 * 1024,
            burst: 128 * 1024,
            conns_per_ip: 32,
            conns_total: 1024,
            joins_per_minute: 10,
            games_per_ip: 2,
            games_total: 200,
            join_wait: Duration::from_secs(10),
            splice_idle: Duration::from_secs(60),
            control_idle: Duration::from_secs(60),
            lobby_unused: Duration::from_secs(2 * 60 * 60),
            code_len: 5,
            report_dir: None,
            report_max: 2 * 1024 * 1024,
            reports_per_hour: 10,
            report_space: 1024 * 1024 * 1024,
            report_days: 30,
            report_time: Duration::from_secs(120),
        }
    }
}

impl Config {
    /// Settings from the text of a config file, over the defaults.
    pub fn parse(text: &str) -> Result<Config, String> {
        let mut c = Config::default();
        for (n, line) in text.lines().enumerate() {
            let line = line.split('#').next().unwrap_or("").trim();
            if line.is_empty() {
                continue;
            }
            let at = |e: String| format!("line {}: {e}", n + 1);
            let (key, value) = line.split_once('=').ok_or_else(|| at("expected `key = value`".into()))?;
            let (key, value) = (key.trim(), value.trim());
            let num = || value.parse::<u64>().map_err(|_| at(format!("{key}: expected a whole number, got `{value}`")));
            let secs = || num().map(Duration::from_secs);
            match key {
                "listen" => c.listen = value.to_string(),
                "log_dir" => c.log_dir = (!value.is_empty()).then(|| PathBuf::from(value)),
                "max_line" => c.max_line = num()? as usize,
                "first_line_secs" => c.first_line = secs()?,
                "bandwidth" => c.bandwidth = num()?,
                "burst" => c.burst = num()?,
                "conns_per_ip" => c.conns_per_ip = num()? as usize,
                "conns_total" => c.conns_total = num()? as usize,
                "joins_per_minute" => c.joins_per_minute = num()? as usize,
                "games_per_ip" => c.games_per_ip = num()? as usize,
                "games_total" => c.games_total = num()? as usize,
                "join_wait_secs" => c.join_wait = secs()?,
                "splice_idle_secs" => c.splice_idle = secs()?,
                "control_idle_secs" => c.control_idle = secs()?,
                "lobby_unused_secs" => c.lobby_unused = secs()?,
                "code_len" => c.code_len = num()? as usize,
                "report_dir" => c.report_dir = (!value.is_empty()).then(|| PathBuf::from(value)),
                "report_max" => c.report_max = num()?,
                "reports_per_hour" => c.reports_per_hour = num()? as usize,
                "report_space" => c.report_space = num()?,
                "report_days" => c.report_days = num()?,
                "report_secs" => c.report_time = secs()?,
                _ => return Err(at(format!("unknown key `{key}`"))),
            }
        }
        c.check()?;
        Ok(c)
    }

    pub fn load(path: &std::path::Path) -> Result<Config, String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        Config::parse(&text).map_err(|e| format!("{}: {e}", path.display()))
    }

    /// Values the relay cannot run with.
    pub fn check(&self) -> Result<(), String> {
        if !(4..=6).contains(&self.code_len) {
            return Err("code_len must be 4 to 6".into());
        }
        if self.max_line < 64 {
            return Err("max_line must be at least 64".into());
        }
        if self.bandwidth > 0 && self.burst == 0 {
            return Err("burst must be above 0 when bandwidth is capped".into());
        }
        for (name, d) in [
            ("first_line_secs", self.first_line),
            ("join_wait_secs", self.join_wait),
            ("splice_idle_secs", self.splice_idle),
            ("control_idle_secs", self.control_idle),
            ("lobby_unused_secs", self.lobby_unused),
            ("report_secs", self.report_time),
        ] {
            if d.is_zero() {
                return Err(format!("{name} must be above 0"));
            }
        }
        if self.report_days == 0 {
            return Err("report_days must be above 0".into());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_example_file_is_the_defaults() {
        let example = include_str!("../relay.conf.example");
        let c = Config::parse(example).unwrap();
        let d = Config::default();
        assert_eq!(format!("{c:?}"), format!("{d:?}"));
    }

    #[test]
    fn keys_override_and_mistakes_stop() {
        let c = Config::parse("listen = 127.0.0.1:1\n# note\njoin_wait_secs = 3 # trailing\nlog_dir = /var/log/x\n").unwrap();
        assert_eq!(c.listen, "127.0.0.1:1");
        assert_eq!(c.join_wait, Duration::from_secs(3));
        assert_eq!(c.log_dir, Some(PathBuf::from("/var/log/x")));
        assert!(Config::parse("join_wait = 3").unwrap_err().contains("unknown key"));
        assert!(Config::parse("max_line = lots").unwrap_err().contains("whole number"));
        assert!(Config::parse("code_len = 9").is_err());
        assert!(Config::parse("splice_idle_secs = 0").is_err());
        assert!(Config::parse("just words").is_err());
    }
}
