//! The handshake of a network match (#369 phase 4, section 1): what each machine says about itself once its battle has loaded, and
//! what the host refuses on. Data agreement is by digest (approved 2026-11-29): each machine hashes, locally, the gameplay data it
//! loaded after the mod overlay (every `ships/<id>/ship.json`, `data/weapons/*.json`, and the chosen map's `maps/<id>/**/*.json`) and
//! only file names and digests are exchanged, never the data. A digest is the 64-bit FNV-1a of the parsed JSON with object keys sorted,
//! so two imports that differ only in spacing or key order agree. It hashes the player's own imported files, not any executable.
use crate::commands::desync::Fnv;
use crate::commands::{PlayerId, local_player};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::Path;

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
    pub seed: u64,
    /// The mod folders' names, in load order.
    pub mods: Vec<String>,
    /// Digest of the lobby setup the battle was launched with (`menu::SkirmishSetup`).
    pub setup: String,
    /// Digest of each gameplay data file, by its path in the asset folder.
    pub data: BTreeMap<String, String>,
}

impl Hello {
    /// This machine's hello, from its loaded battle.
    pub fn of(world: &bevy::prelude::World) -> Self {
        let setup = setup_of(world).map_or_else(String::new, |v| digest_value(&v));
        let map = world.get_resource::<crate::Config>().and_then(|c| c.map.clone()).unwrap_or_default();
        Hello {
            protocol: super::PROTOCOL,
            build: env!("CARGO_PKG_VERSION").into(),
            os: platform(),
            player: local_player(world),
            seed: crate::combat::SimRng::configured_seed(),
            mods: crate::commands::mod_names(),
            setup,
            data: data_digests(crate::assets_dir(), &map),
        }
    }
}

/// The lobby setup this machine's battle was launched with (`menu::SkirmishSetup`, the computers' fleets drawn), as JSON: what the
/// host sends a joining machine that asks (`Msg::Setup`), and what the hello's `setup` digest is of.
pub fn setup_of(world: &bevy::prelude::World) -> Option<Value> {
    let (sk, lib) = (world.get_resource::<crate::menu::Skirmish>()?, world.get_resource::<crate::combat::Library>()?);
    crate::menu::SkirmishSetup::capture(sk, lib).and_then(|s| serde_json::to_value(s).ok())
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

/// The digest of a file: of its JSON when it parses, else of its bytes.
fn digest_file(path: &Path) -> Option<String> {
    let bytes = std::fs::read(path).ok()?;
    Some(match serde_json::from_slice::<Value>(&bytes) {
        Ok(v) => digest_value(&v),
        Err(_) => {
            let mut h = Fnv::new();
            h.bytes(&bytes);
            format!("raw {:016x}", h.0)
        }
    })
}

/// The JSON files under `dir`, recursively, sorted.
fn json_files(dir: &Path, out: &mut Vec<std::path::PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    let mut entries: Vec<_> = entries.flatten().map(|e| e.path()).collect();
    entries.sort();
    for p in entries {
        if p.is_dir() {
            json_files(&p, out);
        } else if p.extension().is_some_and(|e| e == "json") {
            out.push(p);
        }
    }
}

/// The digests of the gameplay data under the asset folder `root` for map `map`, by path relative to `root` (`/`-separated).
pub fn data_digests(root: &Path, map: &str) -> BTreeMap<String, String> {
    let mut files: Vec<std::path::PathBuf> = crate::data::ship_ids(root).iter().map(|id| root.join("ships").join(id).join("ship.json")).collect();
    json_files(&root.join("data/weapons"), &mut files);
    if !map.is_empty() {
        json_files(&root.join("maps").join(map), &mut files);
    }
    files
        .into_iter()
        .filter_map(|p| {
            let rel = p.strip_prefix(root).ok()?.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect::<Vec<_>>().join("/");
            Some((rel, digest_file(&p)?))
        })
        .collect()
}

/// What differs between the host's hello and a joining machine's, as readable lines; empty when they may play together.
pub fn differences(host: &Hello, joiner: &Hello) -> Vec<String> {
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
    if host.seed != joiner.seed {
        out.push(format!("seed: the host has {}, the joining machine {} (start both with the same --seed, or neither)", host.seed, joiner.seed));
    }
    if host.mods != joiner.mods {
        out.push(format!("mods: the host has {:?}, the joining machine {:?} (the same --mod folders, in the same order)", host.mods, joiner.mods));
    }
    if host.setup != joiner.setup {
        out.push("lobby setup: it differs (start both with the same --lobby)".into());
    }
    let mut data = vec![];
    for key in host.data.keys().chain(joiner.data.keys().filter(|k| !host.data.contains_key(*k))) {
        match (host.data.get(key), joiner.data.get(key)) {
            (Some(a), Some(b)) if a != b => data.push(format!("{key} differs")),
            (Some(_), None) => data.push(format!("only the host has {key}")),
            (None, Some(_)) => data.push(format!("only the joining machine has {key}")),
            _ => {}
        }
    }
    let more = data.len().saturating_sub(LISTED);
    out.extend(data.into_iter().take(LISTED));
    if more > 0 {
        out.push(format!("and {more} more data files differ (the same import and mods on both machines; python3 -m tools.compare_assets compares two imports)"));
    }
    out
}
