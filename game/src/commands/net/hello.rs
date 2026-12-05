//! The handshake of a network match (#369 phase 4, section 1): what each machine says about itself once its battle has loaded, and
//! what the host refuses on. Data agreement is by digest (approved 2026-11-29): each machine hashes, locally, the data its
//! simulation loaded after the mod overlay, one digest per item (`digest.rs`), and only item names and digests are exchanged, never
//! the data. Which mods supplied it does not count. A digest is the 64-bit FNV-1a of the values (of JSON: object keys sorted, so two
//! imports that differ only in spacing or key order agree). It hashes the player's own imported data, not any executable.
use crate::commands::desync::Fnv;
use crate::commands::{PlayerId, local_player};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

/// Most differences a refusal lists; the rest are counted.
const LISTED: usize = 20;

/// One machine's handshake. Every field defaults, so a hello of another protocol version still reads and is refused for its version.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Hello {
    pub protocol: u32,
    /// The game's version (`Cargo.toml`).
    pub build: String,
    /// Operating system and CPU (`windows x86_64`). Only the CPU must match: the simulation's maths is portable across operating systems
    /// (Bevy's `libm`, #745; phase 0 found Windows and Linux bit for bit identical). PROVISIONAL: other CPU architectures are untested.
    pub os: String,
    /// The lobby slot this machine plays (`--as-player`).
    pub player: PlayerId,
    /// The player's name (a network lobby's `Join`; at most `lobby::MAX_NAME` characters, the host trims it). Empty: "Player N".
    pub name: String,
    pub seed: u64,
    /// Digest of the lobby setup the battle was launched with (`menu::SkirmishSetup`).
    pub setup: String,
    /// Digest of each item of simulation data (`digest::sim_digests`), by item. An item a mod supplied has `@<i>` after its digest:
    /// `sources[i]` says who (kept out of the item list so a hello of a large mod pack still fits in a line, `MAX_LINE`).
    pub data: BTreeMap<String, String>,
    /// Who supplied the items a mod changed, each distinct one once (`mod "<name>" <version>`, `digest::origins`). An item without
    /// `@<i>` is the base import's.
    pub sources: Vec<String>,
}

impl Hello {
    /// This machine's hello, from its loaded battle.
    pub fn of(world: &bevy::prelude::World) -> Self {
        let setup = setup_of(world).map_or_else(String::new, |v| digest_value(&v));
        let map = world.get_resource::<crate::Config>().and_then(|c| c.map.clone()).unwrap_or_default();
        Hello {
            protocol: super::PROTOCOL,
            build: crate::commands::net::hello::build(),
            os: platform(),
            player: local_player(world),
            name: String::new(),
            seed: crate::combat::SimRng::configured_seed(),
            setup,
            data: BTreeMap::new(),
            sources: vec![],
        }
        .with_data(world, &map)
    }

    /// This machine's hello for a network lobby on map `map` (`lobby.rs`): versions, `name`, the simulation data and the row it asks
    /// for (`--as-player`, else 0: the first free one); no seed or setup yet (the host gives them).
    pub fn lobby(world: &bevy::prelude::World, name: &str, map: &str) -> Self {
        let player = super::super::as_player().unwrap_or_default();
        Hello { protocol: super::PROTOCOL, build: crate::commands::net::hello::build(), os: platform(), name: name.into(), player, ..Hello::default() }.with_data(world, map)
    }

    fn with_data(mut self, world: &bevy::prelude::World, map: &str) -> Self {
        if let Some(lib) = world.get_resource::<crate::combat::Library>() {
            self.data = super::digest::sim_digests(crate::assets_dir(), lib, world.get_resource::<crate::collision::Shapes>(), map);
            let origins = super::digest::origins(self.data.keys(), crate::modding::active());
            self.set_origins(&origins);
        }
        self
    }

    /// Marks each item of `origins` (item -> who supplied it) in `data` and lists who in `sources`.
    pub fn set_origins(&mut self, origins: &BTreeMap<String, String>) {
        for (item, who) in origins {
            let Some(digest) = self.data.get_mut(item) else { continue };
            let i = self.sources.iter().position(|s| s == who).unwrap_or_else(|| {
                self.sources.push(who.clone());
                self.sources.len() - 1
            });
            *digest = format!("{}@{i}", digest.split('@').next().unwrap_or_default());
        }
    }

    /// Item `key`'s digest, without its source mark.
    fn digest(&self, key: &str) -> Option<&str> {
        self.data.get(key).and_then(|d| d.split('@').next())
    }

    /// Who supplied item `key`, if a mod did (a mark this hello's `sources` lacks reads as an unknown mod).
    fn origin(&self, key: &str) -> Option<&str> {
        let (_, i) = self.data.get(key)?.split_once('@')?;
        Some(i.parse::<usize>().ok().and_then(|i| self.sources.get(i)).map_or("an unknown mod", String::as_str))
    }
}

/// The lobby setup this machine's battle was launched with (`menu::SkirmishSetup`), as JSON: what the hello's `setup` digest is of.
pub fn setup_of(world: &bevy::prelude::World) -> Option<Value> {
    let (sk, lib) = (world.get_resource::<crate::menu::Skirmish>()?, world.get_resource::<crate::combat::Library>()?);
    crate::menu::SkirmishSetup::capture(sk, lib).and_then(|s| serde_json::to_value(s).ok())
}

/// The game's version and the commit it was built from (`build.rs`), which every machine of a match must share: two development builds
/// of one version can simulate differently (#750 N). A release build (`PROCYON_RELEASE`) carries its version alone, so every player
/// of one release matches (#833 phase D).
pub fn build() -> String {
    build_of(env!("CARGO_PKG_VERSION"), env!("PROCYON_COMMIT"))
}

/// `build()` from the crate's version and `PROCYON_COMMIT`: empty for a release, `source` for a build from a source without git (a
/// source archive of some commit), which is `<version>-source` so it never matches a release of the same version. Two source builds
/// of one version still match each other: they cannot tell their commits apart.
pub(super) fn build_of(version: &str, commit: &str) -> String {
    match commit {
        "" => version.to_string(),
        "source" => format!("{version}-source"),
        commit => format!("{version} ({commit})"),
    }
}

/// This machine's operating system and CPU.
pub fn platform() -> String {
    format!("{} {}", std::env::consts::OS, std::env::consts::ARCH)
}

/// The CPU architecture of a `platform()` string: its last word.
fn cpu(platform: &str) -> &str {
    platform.rsplit(' ').next().unwrap_or(platform)
}

fn hash_value(h: &mut Fnv, v: &Value) {
    match v {
        Value::Null => h.bytes(b"n"),
        Value::Bool(b) => h.bytes(if *b { b"t" } else { b"f" }),
        Value::Number(n) => {
            h.bytes(b"#");
            h.word(n.as_f64().unwrap_or(f64::NAN).to_bits());
        }
        Value::String(s) => {
            h.bytes(b"s");
            h.word(s.len() as u64);
            h.bytes(s.as_bytes());
        }
        Value::Array(a) => {
            h.bytes(b"[");
            h.word(a.len() as u64);
            a.iter().for_each(|v| hash_value(h, v));
        }
        Value::Object(o) => {
            h.bytes(b"{");
            h.word(o.len() as u64);
            let mut keys: Vec<&String> = o.keys().collect();
            keys.sort();
            for k in keys {
                h.word(k.len() as u64);
                h.bytes(k.as_bytes());
                hash_value(h, &o[k]);
            }
        }
    }
}

/// The digest of a JSON value: its meaning, not its spelling (keys sorted, numbers by value).
pub fn digest_value(v: &Value) -> String {
    let mut h = Fnv::new();
    hash_value(&mut h, v);
    format!("{:016x}", h.0)
}

/// What differs between the host's hello and a joining machine's, as readable lines; empty when they may play together.
pub fn differences(host: &Hello, joiner: &Hello) -> Vec<String> {
    let mut out = version_differences(host, joiner);
    if host.protocol != joiner.protocol {
        return out;
    }
    if host.seed != joiner.seed {
        out.push(format!("seed: the host has {}, the joining machine {} (start both with the same --seed, or neither)", host.seed, joiner.seed));
    }
    if host.setup != joiner.setup {
        out.push("lobby setup: it differs (the machines loaded different lobby rows)".into());
    }
    out.extend(data_differences(host, joiner));
    out
}

/// The version part of `differences`: network protocol (alone when it differs: the rest may not read), game version and CPU.
/// The original's Different Versions refusal (`lobby::check_join`).
pub fn version_differences(host: &Hello, joiner: &Hello) -> Vec<String> {
    if host.protocol != joiner.protocol {
        return vec![format!("network protocol: the host speaks version {}, the joining machine {} (run the same game version)", host.protocol, joiner.protocol)];
    }
    let mut out = vec![];
    if host.build != joiner.build {
        out.push(format!("game version: the host runs {}, the joining machine {}", host.build, joiner.build));
    }
    if cpu(&host.os) != cpu(&joiner.os) {
        out.push(format!("CPU: the host is {}, the joining machine {} (matches between CPU architectures are untested)", host.os, joiner.os));
    }
    out
}

/// The data part of `differences`: each differing item with who supplied each side's value, then the re-import advice when the base
/// imports differ. The original's Bad Game Data refusal (`lobby::check_join`).
pub fn data_differences(host: &Hello, joiner: &Hello) -> Vec<String> {
    let mut out = vec![];
    let from = |h: &Hello, key: &str| h.origin(key).unwrap_or("the base import").to_string();
    let mut base = 0;
    for key in host.data.keys().chain(joiner.data.keys().filter(|k| !host.data.contains_key(*k))) {
        out.push(match (host.digest(key), joiner.digest(key)) {
            (Some(a), Some(b)) if a == b => continue,
            (Some(_), Some(_)) if host.origin(key).is_none() && joiner.origin(key).is_none() => {
                base += 1;
                format!("{key} differs, on both machines from the base import")
            }
            (Some(_), Some(_)) => format!("{key} differs: the host's from {}, the joining machine's from {}", from(host, key), from(joiner, key)),
            (Some(_), None) => {
                base += usize::from(host.origin(key).is_none());
                format!("only the host has {key} (from {})", from(host, key))
            }
            (None, Some(_)) => {
                base += usize::from(joiner.origin(key).is_none());
                format!("only the joining machine has {key} (from {})", from(joiner, key))
            }
            (None, None) => continue,
        });
    }
    if base > 0 {
        out.push(format!(
            "{base} of these come from the base import itself, so the imports differ: re-import on both machines from the same game version (python3 -m tools.compare_assets compares two imports)"
        ));
    }
    out
}

/// A refusal as the joining machine is sent it: at most `LISTED` lines, then a count (the host's log has them all). The re-import
/// advice, when there is one, is the last line and is always kept.
pub fn capped(mut reasons: Vec<String>) -> Vec<String> {
    if reasons.len() <= LISTED + 1 {
        return reasons;
    }
    let advice = reasons.last().filter(|l| l.contains("re-import")).cloned();
    if advice.is_some() {
        reasons.pop();
    }
    let more = reasons.len() - LISTED;
    reasons.truncate(LISTED);
    reasons.push(format!("and {more} more differences (the host's log lists them all)"));
    reasons.extend(advice);
    reasons
}
