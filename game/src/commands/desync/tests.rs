use super::*;
use crate::Side;

fn ship_at(x: f32) -> (Ship, Transform, Health) {
    let class = crate::fixed_tests::synthetic_class();
    (Ship::new(0, Side::Player), Transform::from_xyz(x, 0.0, 0.0), Health::new(&class))
}

fn hash(ships: &[(u32, &(Ship, Transform, Health))], shells: Vec<(SpawnIndex, Vec3)>, rng: [u64; 4]) -> u64 {
    let state = ships.iter().map(|(i, (ship, transform, health))| ShipState { index: SpawnIndex(*i), ship, transform, health }).collect();
    state_hash(state, shells, rng)
}

/// The hash keys on creation order, not on the order the query hands the ships out, and changes with any state it covers.
#[test]
fn the_state_hash_follows_creation_order_and_every_covered_value() {
    let (a, b) = (ship_at(1.0), ship_at(2.0));
    let rng = [1, 2, 3, 4];
    let base = hash(&[(0, &a), (1, &b)], vec![(SpawnIndex(5), Vec3::ONE)], rng);
    assert_eq!(base, hash(&[(1, &b), (0, &a)], vec![(SpawnIndex(5), Vec3::ONE)], rng), "query order does not matter");
    assert_ne!(base, hash(&[(1, &a), (0, &b)], vec![(SpawnIndex(5), Vec3::ONE)], rng), "which ship is which does");
    let moved = ship_at(1.0001);
    assert_ne!(base, hash(&[(0, &moved), (1, &b)], vec![(SpawnIndex(5), Vec3::ONE)], rng), "a position");
    let mut hit = ship_at(1.0);
    hit.2.core -= 1.0;
    assert_ne!(base, hash(&[(0, &hit), (1, &b)], vec![(SpawnIndex(5), Vec3::ONE)], rng), "hit points");
    assert_ne!(base, hash(&[(0, &a), (1, &b)], vec![(SpawnIndex(5), Vec3::ZERO)], rng), "a shell");
    assert_ne!(base, hash(&[(0, &a), (1, &b)], vec![(SpawnIndex(5), Vec3::ONE)], [1, 2, 3, 5]), "a random stream");
}

#[test]
fn a_replay_compares_only_the_ticks_the_recording_hashed() {
    assert_eq!(compare(None, 7), Ok(()), "no hash for this tick");
    assert_eq!(compare(Some(7), 7), Ok(()));
    assert_eq!(compare(Some(8), 7), Err(8), "a desync names the recording's hash");
}

/// The command log carries the hashes: a `sync` line reads back into the replay's table.
#[test]
fn a_recordings_sync_lines_read_back() {
    let text = format!(
        "{}\n{{\"sync\":{{\"tick\":30,\"hash\":18446744073709551615}}}}\n",
        serde_json::json!({"format": crate::commands::FORMAT, "version": "x", "seed": 1, "args": [], "mods": []})
    );
    let (_, replay, _) = Replay::read(std::io::Cursor::new(text)).unwrap();
    assert_eq!(replay.syncs.get(&30), Some(&u64::MAX), "a full 64-bit hash survives the JSON");
}
