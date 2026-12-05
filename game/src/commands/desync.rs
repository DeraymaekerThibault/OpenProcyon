//! The desync check (#369 phase 3 H). Every `SYNC_EVERY` ticks, at the end of the tick, each machine hashes the battle state in
//! creation order (`scenario::SpawnIndex`): every ship's pose, speed, heading and hit points, every shell's position, and the battle's
//! random number streams. A recording writes the hashes into its command log (`sync` lines); a replay of it (plain, `--as-player`,
//! `--lockstep`) compares its own at the same ticks. On the first difference the battle stops (exit code 3) with the tick, both
//! hashes and a snapshot of this machine's state at that tick in the trace's layout (`<log>.desync-<tick>.csv`, for
//! `tools/tracediff.py` against the other side's).
//!
//! In a network match (#369 phase 4) every machine sends its newest hash with its next turn (`lockstep::Turn::sync`) and keeps its own
//! last few with a snapshot each; every machine compares every other's with its own for the same tick (`peers`). On a difference it
//! writes its own snapshot of that tick (`desync-<tick>-p<player>.csv`, or `<log>.desync-<tick>.csv` beside a recording), tells the
//! others and stops with exit code 3. The others find the same difference from this machine's hash and do the same.
use super::lockstep::Turns;
use super::{Clock, Line, Recorder, Replay};
use crate::Ship;
use crate::combat::{Health, Shell, SimRng};
use crate::scenario::SpawnIndex;
use bevy::prelude::*;

/// Ticks between two state hashes. PROVISIONAL: one a second; a desync shows within a second of where it started.
pub const SYNC_EVERY: u32 = 30;

/// 64-bit FNV-1a: the same on every machine and build, unlike the standard library's hasher.
pub(crate) struct Fnv(pub u64);

impl Fnv {
    pub fn new() -> Self {
        Fnv(0xcbf2_9ce4_8422_2325)
    }
    pub fn bytes(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.0 ^= u64::from(b);
            self.0 = self.0.wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
    pub fn word(&mut self, w: u64) {
        self.bytes(&w.to_le_bytes());
    }
    fn float(&mut self, f: f32) {
        self.word(u64::from(f.to_bits()));
    }
}

/// One ship as the hash and the snapshot see it.
pub struct ShipState<'a> {
    pub index: SpawnIndex,
    pub ship: &'a Ship,
    pub transform: &'a Transform,
    pub health: &'a Health,
}

/// One value the hash covers: a word (a count, an index, a random stream's state) or a float, by its bits.
#[derive(Clone, Copy)]
enum Value {
    Word(u64),
    Float(f32),
}

/// Every value of a battle state the hash covers, in the hash's order: the random streams, then the ships and the shells in creation
/// order (whatever order they are given in). `what` names each value for the dump (`PROCYON_SYNC_DUMP`).
fn visit(mut ships: Vec<ShipState>, mut shells: Vec<(SpawnIndex, Vec3)>, rng: [u64; 4], mut out: impl FnMut(&dyn Fn() -> String, Value)) {
    ships.sort_by_key(|s| s.index);
    shells.sort_by_key(|s| s.0);
    for (i, w) in rng.into_iter().enumerate() {
        out(&|| format!("rng,{},stream", ["battle", "nebula", "cloak", "explore"][i]), Value::Word(w));
    }
    out(&|| "ships,,count".into(), Value::Word(ships.len() as u64));
    for s in &ships {
        let n = s.index.0;
        out(&|| format!("ship,{n},index"), Value::Word(u64::from(n)));
        let pose = s.transform.translation.to_array().into_iter().chain(s.transform.rotation.to_array());
        for (f, name) in pose.zip(["x", "y", "z", "qx", "qy", "qz", "qw"]) {
            out(&|| format!("ship,{n},{name}"), Value::Float(f));
        }
        out(&|| format!("ship,{n},speed"), Value::Float(s.ship.speed));
        out(&|| format!("ship,{n},heading"), Value::Float(s.ship.heading));
        out(&|| format!("ship,{n},core"), Value::Float(s.health.core));
        out(&|| format!("ship,{n},destroyed"), Value::Word(u64::from(s.health.destroyed)));
        out(&|| format!("ship,{n},sections"), Value::Word(s.health.sections.len() as u64));
        for (k, f) in s.health.sections.iter().enumerate() {
            out(&|| format!("ship,{n},section{k}"), Value::Float(*f));
        }
    }
    out(&|| "shells,,count".into(), Value::Word(shells.len() as u64));
    for (i, p) in &shells {
        let n = i.0;
        out(&|| format!("shell,{n},index"), Value::Word(u64::from(n)));
        for (f, name) in p.to_array().into_iter().zip(["x", "y", "z"]) {
            out(&|| format!("shell,{n},{name}"), Value::Float(f));
        }
    }
}

/// The hash of a battle state: every value `visit` gives, in its order.
pub fn state_hash(ships: Vec<ShipState>, shells: Vec<(SpawnIndex, Vec3)>, rng: [u64; 4]) -> u64 {
    let mut h = Fnv::new();
    visit(ships, shells, rng, |_, v| match v {
        Value::Word(w) => h.word(w),
        Value::Float(f) => h.float(f),
    });
    h.0
}

/// `PROCYON_SYNC_DUMP=<file>`: every value the hash covers at each hash tick, one line each (`tick,kind,index,field,bits,value`, the
/// bits in hex, Bevy axes), so `diff` of two machines' dumps names the first value that differs, to the last bit. A developer tool
/// for desyncs between platforms (#369 phase 0); it costs a file write a second.
fn dump(ships: Vec<ShipState>, shells: Vec<(SpawnIndex, Vec3)>, rng: [u64; 4], tick: u32) -> String {
    let mut text = String::new();
    visit(ships, shells, rng, |what, v| {
        let (bits, value) = match v {
            Value::Word(w) => (format!("{w:016x}"), w.to_string()),
            Value::Float(f) => (format!("{:08x}", f.to_bits()), format!("{f:?}")),
        };
        text += &format!("{tick},{},{bits},{value}\n", what());
    });
    text
}

/// The snapshot written on a desync: one row per ship in the trace's layout (`smoke/trace.rs`), game axes.
fn snapshot(ships: &mut [ShipState], tick: u32) -> String {
    ships.sort_by_key(|s| s.index);
    let gt = tick as f32 * crate::TICK_SECS;
    let mut out = String::from("gt,ship,x,y,vx,vy,fx,fy,hp\n");
    for s in ships.iter() {
        let (p, f) = (s.transform.translation, s.transform.forward());
        let hp: Vec<String> = s.health.sections.iter().map(|h| format!("{:.0}", h.max(0.0))).collect();
        let (fx, fy) = (f.x, -f.z);
        out += &format!("{gt:.3},{},{:.4},{:.4},{:.4},{:.4},{fx:.4},{fy:.4},{}\n", s.index.0, p.x, -p.z, fx * s.ship.speed, fy * s.ship.speed, hp.join("/"));
    }
    out
}

/// What a replay's hash for `tick` says about this machine's: none to compare, the same, or a desync (the recording's hash).
pub fn compare(recorded: Option<u64>, mine: u64) -> Result<(), u64> {
    match recorded {
        Some(theirs) if theirs != mine => Err(theirs),
        _ => Ok(()),
    }
}

/// End of every `SYNC_EVERY`th tick of the first battle: hash the state, record it, check it against the recording, or keep it for the
/// other machines of a network match.
#[expect(clippy::type_complexity, reason = "Bevy query filters spelled out where they are used")]
pub(super) fn check(
    clock: Res<Clock>,
    rng: Option<Res<SimRng>>,
    ships: Query<(&SpawnIndex, &Ship, &Transform, &Health)>,
    shells: Query<(&SpawnIndex, &Transform), With<Shell>>,
    (rec, replay, turns, world_orders): (Option<ResMut<Recorder>>, Option<Res<Replay>>, Option<ResMut<Turns>>, Option<Res<super::lockstep::OrderHash>>),
    mut exit: MessageWriter<AppExit>,
    mut stopped: Local<bool>,
) {
    // The tick that just ran (the clock counted it at its start).
    let Some(tick) = clock.tick.checked_sub(1) else { return };
    // Only a run's first battle is recorded or replayed; a network match hashes whichever battle of the run it is (#750 N: one started
    // from the menus after another battle).
    let (first, network) = (clock.battle == 0, turns.as_ref().is_some_and(|t| t.exchanges_hashes()));
    if !clock.active || !(first || network) || !tick.is_multiple_of(SYNC_EVERY) || *stopped {
        return;
    }
    let state = || ships.iter().map(|(i, ship, transform, health)| ShipState { index: *i, ship, transform, health }).collect::<Vec<_>>();
    let shell_list = || shells.iter().map(|(i, tf)| (*i, tf.translation)).collect::<Vec<_>>();
    let rng = rng.map_or([0; 4], |r| r.states());
    let mut hash = state_hash(state(), shell_list(), rng);
    // Dev hook (tools/battle_check.py `net_report_desync`): `PROCYON_DESYNC_AT=<tick>` makes this machine's hash differ from that tick
    // on in a network match, so the other machine finds a desync without one in the simulation.
    if network && forced_desync().is_some_and(|at| tick >= at) {
        hash ^= 1;
    }
    crate::combat::rng_trace::line(format_args!("tick {tick} battle {:016x}", rng[0]));
    if let Ok(path) = std::env::var("PROCYON_SYNC_DUMP") {
        use std::io::Write;
        let file = std::fs::OpenOptions::new().create(true).append(true).open(&path);
        if let Err(e) = file.and_then(|mut f| f.write_all(dump(state(), shell_list(), rng, tick).as_bytes())) {
            warn!("PROCYON_SYNC_DUMP: cannot write {path}: {e}");
        }
    }
    if let Some(mut rec) = rec.filter(|_| first) {
        rec.flush();
        rec.line(&Line::Sync { tick, hash });
    }
    if let Some(mut turns) = turns.filter(|t| t.exchanges_hashes()) {
        let orders = world_orders.map_or(0, |o| o.0);
        turns.record_sync(tick, hash, orders, snapshot(&mut state(), tick));
    }
    let Some(replay) = replay.filter(|r| first && !r.finished) else { return };
    if let Err(theirs) = compare(replay.syncs.get(&tick).copied(), hash) {
        *stopped = true;
        error!("desync at tick {tick}: this machine's state hash is {hash:016x}, the recording's {theirs:016x}; the battle stops");
        if let Some(source) = &replay.source {
            let path = format!("{source}.desync-{tick}.csv");
            match std::fs::write(&path, snapshot(&mut state(), tick)) {
                Ok(()) => error!("desync: this machine's state at tick {tick} is in {path} (tools/tracediff.py against the other side's)"),
                Err(e) => error!("desync: cannot write {path}: {e}"),
            }
        }
        exit.write(crate::exit::app_exit(3));
    }
}

/// `PROCYON_DESYNC_AT`, read once.
fn forced_desync() -> Option<u32> {
    static AT: std::sync::OnceLock<Option<u32>> = std::sync::OnceLock::new();
    *AT.get_or_init(|| std::env::var("PROCYON_DESYNC_AT").ok().and_then(|v| v.trim().parse().ok()))
}

/// Where a desync snapshot of a network match goes: beside the command recording when there is one, else the working folder.
fn snapshot_path(tick: u32, player: super::PlayerId) -> String {
    match std::env::var("PROCYON_COMMANDS") {
        Ok(log) => format!("{log}.desync-{tick}.csv"),
        Err(_) => format!("desync-{tick}-p{}.csv", player.0),
    }
}

/// Writes this machine's state at a desync's tick (`snapshot_path`): the file, once written.
pub(super) fn write_snapshot(tick: u32, snapshot: &str, me: super::PlayerId) -> Option<std::path::PathBuf> {
    let path = snapshot_path(tick, me);
    match std::fs::write(&path, snapshot) {
        Ok(()) => {
            error!("desync: this machine's state at tick {tick} is in {path} (tools/tracediff.py against the other machine's)");
            Some(path.into())
        }
        Err(e) => {
            error!("desync: cannot write {path}: {e}");
            None
        }
    }
}

/// Every tick of a network match: another machine's state hash that differs from this machine's for the same tick stops the match:
/// from the command line with exit code 3, from the menus (#750 N) with Connection Lost, as every other stop of a menu match.
pub(super) fn peers(
    turns: Option<ResMut<Turns>>,
    players: Option<Res<super::Players>>,
    menu: Option<Res<super::net::MenuMatch>>,
    outcome: Option<Res<crate::scenario::Outcome>>,
    gate: Option<ResMut<super::lockstep::Gate>>,
    dialog: Option<ResMut<super::net::NetDialog>>,
    mut exit: MessageWriter<AppExit>,
    label: Option<ResMut<crate::report::MatchLabel>>,
) {
    let Some(mut turns) = turns.filter(|t| t.exchanges_hashes() && !t.desynced) else { return };
    let Some(m) = turns.mismatch() else { return };
    turns.desynced = true;
    let me = players.map_or_else(Default::default, |p| p.local);
    // #750 O: whether the machines ran the same orders says where to look.
    let cause = if m.orders_differ { "the orders run differ (how turns reached the machines)" } else { "the same orders came out differently (the simulation)" };
    let why = format!("desync at tick {}: player {}'s state hash is {:016x}, this machine's {:016x}; {cause}", m.tick, m.player.0, m.theirs, m.mine);
    error!("{why}; the match stops");
    // The snapshot goes in the match's report, if the player sends one (#833 phase C).
    if let (Some(path), Some(mut label)) = (write_snapshot(m.tick, &m.snapshot, me), label) {
        label.desync.push(path);
    }
    turns.leave(&format!("desync at tick {}", m.tick), Some(m.tick));
    if menu.is_some() {
        if let Some(mut gate) = gate {
            gate.stop();
        }
        if let Some(mut dialog) = dialog.filter(|_| outcome.is_none_or(|o| *o == crate::scenario::Outcome::Playing)) {
            dialog.show(
                super::net::DialogKind::ConnectionLost,
                &format!(
                    "the match stopped
{why}"
                ),
            );
        }
    } else {
        exit.write(crate::exit::app_exit(3));
    }
}

#[cfg(test)]
mod tests;
