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

/// The hash of a battle state: the ships and the shells in creation order (whatever order they are given in), and the random streams.
pub fn state_hash(mut ships: Vec<ShipState>, mut shells: Vec<(SpawnIndex, Vec3)>, rng: [u64; 4]) -> u64 {
    ships.sort_by_key(|s| s.index);
    shells.sort_by_key(|s| s.0);
    let mut h = Fnv::new();
    rng.into_iter().for_each(|w| h.word(w));
    h.word(ships.len() as u64);
    for s in &ships {
        h.word(u64::from(s.index.0));
        s.transform.translation.to_array().into_iter().chain(s.transform.rotation.to_array()).for_each(|f| h.float(f));
        h.float(s.ship.speed);
        h.float(s.ship.heading);
        h.float(s.health.core);
        h.word(u64::from(s.health.destroyed));
        h.word(s.health.sections.len() as u64);
        s.health.sections.iter().for_each(|f| h.float(*f));
    }
    h.word(shells.len() as u64);
    for (i, p) in &shells {
        h.word(u64::from(i.0));
        p.to_array().into_iter().for_each(|f| h.float(f));
    }
    h.0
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
#[allow(clippy::type_complexity)]
pub(super) fn check(
    clock: Res<Clock>,
    rng: Option<Res<SimRng>>,
    ships: Query<(&SpawnIndex, &Ship, &Transform, &Health)>,
    shells: Query<(&SpawnIndex, &Transform), With<Shell>>,
    (rec, replay, turns): (Option<ResMut<Recorder>>, Option<Res<Replay>>, Option<ResMut<Turns>>),
    mut exit: MessageWriter<AppExit>,
    mut stopped: Local<bool>,
) {
    // The tick that just ran (the clock counted it at its start).
    let Some(tick) = clock.tick.checked_sub(1) else { return };
    if !clock.active || clock.battle != 0 || !tick.is_multiple_of(SYNC_EVERY) || *stopped {
        return;
    }
    let state = || ships.iter().map(|(i, ship, transform, health)| ShipState { index: *i, ship, transform, health }).collect::<Vec<_>>();
    let hash = state_hash(state(), shells.iter().map(|(i, tf)| (*i, tf.translation)).collect(), rng.map_or([0; 4], |r| r.states()));
    if let Some(mut rec) = rec {
        rec.flush();
        rec.line(&Line::Sync { tick, hash });
    }
    if let Some(mut turns) = turns.filter(|t| t.exchanges_hashes()) {
        turns.record_sync(tick, hash, snapshot(&mut state(), tick));
    }
    let Some(replay) = replay.filter(|r| !r.finished) else { return };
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

/// Where a desync snapshot of a network match goes: beside the command recording when there is one, else the working folder.
fn snapshot_path(tick: u32, player: super::PlayerId) -> String {
    match std::env::var("PROCYON_COMMANDS") {
        Ok(log) => format!("{log}.desync-{tick}.csv"),
        Err(_) => format!("desync-{tick}-p{}.csv", player.0),
    }
}

/// Writes this machine's state at a desync's tick (`snapshot_path`).
pub(super) fn write_snapshot(tick: u32, snapshot: &str, me: super::PlayerId) {
    let path = snapshot_path(tick, me);
    match std::fs::write(&path, snapshot) {
        Ok(()) => error!("desync: this machine's state at tick {tick} is in {path} (tools/tracediff.py against the other machine's)"),
        Err(e) => error!("desync: cannot write {path}: {e}"),
    }
}

/// Every tick of a network match: another machine's state hash that differs from this machine's for the same tick stops the match.
pub(super) fn peers(turns: Option<ResMut<Turns>>, players: Option<Res<super::Players>>, mut exit: MessageWriter<AppExit>, mut stopped: Local<bool>) {
    let Some(mut turns) = turns.filter(|t| t.exchanges_hashes()) else { return };
    if *stopped {
        return;
    }
    let Some(m) = turns.mismatch() else { return };
    *stopped = true;
    let me = players.map_or_else(Default::default, |p| p.local);
    error!("desync at tick {}: player {}'s state hash is {:016x}, this machine's {:016x}; the match stops", m.tick, m.player.0, m.theirs, m.mine);
    write_snapshot(m.tick, &m.snapshot, me);
    turns.leave(&format!("desync at tick {}", m.tick), Some(m.tick));
    exit.write(crate::exit::app_exit(3));
}

#[cfg(test)]
mod tests;
