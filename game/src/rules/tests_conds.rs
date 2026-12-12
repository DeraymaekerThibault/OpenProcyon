//! Tests of the retail conditions' state and timing (docs/re/campaign.md "Rule conditions"): rule order, edge latches, hits, damage
//! and group membership. Synthetic missions; no imported assets.

use super::fixtures::{e, script_with};
use super::*;
use bevy::prelude::*;
use serde_json::{Value, json};

const SQUARE: [[f32; 2]; 4] = [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]];

/// Ship `n` of `owner` at game (x, y).
fn ship(n: u32, owner: &str, x: f32, y: f32) -> Unit {
    Unit { owner: owner.into(), speed: Some(0.0), ..Unit::new(e(n), -1, Vec3::new(x, 0.0, -y)) }
}
fn script(rules: Value) -> Script {
    script_with(json!({"players": ["Player0 Group", "Raiders"], "volumes": {"v": SQUARE}, "rules": rules}))
}
fn rule(name: &str, once: bool, conds: Value) -> Value {
    json!({"name": name, "Run Once": once, "conditions": conds, "actions": [{"Type": "OP Add To Counter", "Counter Name": name, "Value": 1}]})
}
fn runs(s: &Script, name: &str) -> f32 {
    s.ext.counter(name)
}
fn vol(ty: &str) -> Value {
    json!({"Type": ty, "Group Name": "g", "Volume Name": "v"})
}

/// A group inside the volume at the first evaluation: Enter holds only once it has left and come back; Exit holds when it leaves.
#[test]
fn a_volume_edge_latches_its_first_evaluation() {
    let mut s = script(json!([rule("enter", false, json!([vol("Enter Volume")])), rule("exit", false, json!([vol("Exit Volume")]))]));
    let (inside, outside) = ([ship(1, "g", 5.0, 5.0)], [ship(1, "g", 50.0, 50.0)]);
    s.step(&inside, 0.1, false);
    s.step(&inside, 0.1, false);
    assert_eq!((runs(&s, "enter"), runs(&s, "exit")), (0.0, 0.0), "already inside: no entry, no exit");
    s.step(&outside, 0.1, false);
    assert_eq!((runs(&s, "enter"), runs(&s, "exit")), (0.0, 1.0), "leaving is an exit");
    s.step(&outside, 0.1, false);
    s.step(&inside, 0.1, false);
    s.step(&inside, 0.1, false);
    assert_eq!((runs(&s, "enter"), runs(&s, "exit")), (1.0, 1.0), "coming back is one entry");
    // The group emptied (its ship removed) reads as outside.
    s.step(&[Unit { removed: true, alive: false, ..ship(1, "g", 5.0, 5.0) }], 0.1, false);
    assert_eq!(runs(&s, "exit"), 2.0, "the last ship inside removed is an exit");
}

/// A condition after a false one is not evaluated: the volume latches on the first pass the rule reaches it.
#[test]
fn a_condition_after_a_false_one_latches_when_it_is_first_reached() {
    let gate = json!({"Type": "Flag Condition", "Flag Name": "go", "Boolean Value": "TRUE"});
    let mut s = script(json!([rule("r", true, json!([gate, vol("Enter Volume")]))]));
    let (inside, outside) = ([ship(1, "g", 5.0, 5.0)], [ship(1, "g", 50.0, 50.0)]);
    for _ in 0..10 {
        s.step(&outside, 0.1, false);
    }
    // The ship sails in while the flag is still false: the volume condition has not been evaluated yet.
    s.step(&inside, 0.1, false);
    s.flags.insert("go".into(), true);
    s.step(&inside, 0.1, false);
    assert_eq!(runs(&s, "r"), 0.0, "pass 11 is the volume's first evaluation: it only latches inside");
    s.step(&outside, 0.1, false);
    s.step(&inside, 0.1, false);
    assert_eq!(runs(&s, "r"), 1.0);
}

/// Two rules with the same condition keep separate latches.
#[test]
fn each_condition_keeps_its_own_latch() {
    let mut s = script(json!([rule("a", true, json!([vol("Enter Volume")]))]));
    let (inside, outside) = ([ship(1, "g", 5.0, 5.0)], [ship(1, "g", 50.0, 50.0)]);
    s.step(&outside, 0.1, false);
    let late = json!({"Type": "Enter Volume", "Group Name": "g", "Volume Name": "v"});
    assert!(!s.cond(&late, &inside, false), "a second instance has its own first evaluation");
    s.step(&inside, 0.1, false);
    assert_eq!(runs(&s, "a"), 1.0);
}

/// 'Is Group In Volume' is level; with 'Entire Group' every member must be inside, and an emptied group counts as all inside.
#[test]
fn is_group_in_volume_is_level_and_entire_group_counts_an_empty_group_inside() {
    let mut s = script(json!([]));
    let any = vol("Is Group In Volume");
    let all = json!({"Type": "Is Group In Volume", "Group Name": "g", "Volume Name": "v", "Entire Group": "TRUE"});
    let split = [ship(1, "g", 5.0, 5.0), ship(2, "g", 50.0, 50.0)];
    assert!(s.cond(&any, &split, false) && s.cond(&any, &split, false), "level: true on every pass");
    assert!(!s.cond(&all, &split, false));
    let hidden = Unit { visible: false, ..ship(2, "g", 5.0, 5.0) };
    assert!(s.cond(&all, &[ship(1, "g", 5.0, 5.0), hidden], false), "a hidden member counts");
    assert!(s.cond(&all, &[], false) && !s.cond(&any, &[], false));
}

/// Hits are compared per ship: one ship must have taken X hits from the player by itself.
#[test]
fn the_player_hit_test_compares_one_ship_not_the_sum() {
    let w = [ship(1, "Raiders", 0.0, 0.0), ship(2, "Raiders", 0.0, 0.0), ship(3, "Raiders", 0.0, 0.0)];
    let c = json!({"Type": "Player has hit Group/Unit at least x Times", "Player Name": "Player0 Group", "Group/Unit Name": "Raiders", "Number Of Times Hit": 3});
    let held = |counts: [u32; 3]| {
        let mut s = script(json!([]));
        for (u, n) in w.iter().zip(counts) {
            for _ in 0..n {
                s.record_hit(Some("Player0 Group"), u.e, true);
            }
        }
        s.cond(&c, &w, false)
    };
    assert!(held([1, 2, 4]), "the third ship alone has 4");
    assert!(!held([1, 2, 2]), "5 in all, but no ship has 3");
    let mut s = script(json!([]));
    let unknown = json!({"Type": "Player has hit Group/Unit at least x Times", "Player Name": "Nobody", "Group/Unit Name": "Raiders", "Number Of Times Hit": 0});
    assert!(!s.cond(&unknown, &w, false), "an unknown player is false");
    let zero = json!({"Type": "Player has hit Group/Unit at least x Times", "Player Name": "Player0 Group", "Group/Unit Name": "Raiders", "Number Of Times Hit": 0});
    assert!(s.cond(&zero, &w, false) && !s.cond(&zero, &[], false), "X of 0 holds for any ship member, never for an empty group");
}

/// 'Group Destroyed' latches its first evaluation: a group empty then never fires; a group of two fires once, when the last ship is removed.
#[test]
fn group_destroyed_fires_once_when_the_group_empties() {
    let mut s = script(json!([rule("gone", false, json!([{"Type": "Group Destroyed", "Group Name": "Raiders"}]))]));
    s.step(&[], 0.1, false);
    s.step(&[ship(1, "Raiders", 0.0, 0.0)], 0.1, false);
    s.step(&[], 0.1, false);
    assert_eq!(runs(&s, "gone"), 0.0, "empty at its first evaluation: never");

    let mut s = script(json!([rule("gone", false, json!([{"Type": "Group Destroyed", "Group Name": "Raiders"}]))]));
    let mut w = vec![ship(1, "Raiders", 0.0, 0.0), ship(2, "Raiders", 0.0, 0.0)];
    s.step(&w, 0.1, false);
    w[0].alive = false;
    w[1].alive = false;
    s.step(&w, 0.1, false);
    assert_eq!(runs(&s, "gone"), 0.0, "sinking ships are still in the group");
    s.step(&[], 0.1, false);
    s.step(&[], 0.1, false);
    s.step(&[ship(3, "Raiders", 0.0, 0.0)], 0.1, false);
    s.step(&[], 0.1, false);
    assert_eq!(runs(&s, "gone"), 1.0, "once, ever");
}

/// 'Group Under Attack': hit at all, and the last gun hit (or the ship's creation) under 2.5 s ago.
#[test]
fn group_under_attack_lasts_two_and_a_half_seconds_after_a_gun_hit() {
    let c = json!({"Type": "Group Under Attack", "Group Name": "Raiders"});
    let w = [ship(1, "Raiders", 0.0, 0.0)];
    let after = |gun: bool, secs: f32| {
        let mut s = script(json!([]));
        s.step(&w, 0.1, false); // the ship is created
        s.step(&w, 10.0, false);
        s.record_hit(Some("Player0 Group"), e(1), gun);
        s.step(&w, 0.0, false); // the step after the hit stamps it
        s.step(&w, secs, false);
        s.cond(&c, &w, false)
    };
    assert!(after(true, 2.0), "2.0 s after the hit");
    assert!(!after(true, 3.0), "3.0 s after the hit");
    assert!(!after(false, 0.1), "a blast does not stamp the clock, and the ship is older than 2.5 s");
    let mut s = script(json!([]));
    s.step(&w, 1.0, false);
    s.record_hit(None, e(1), false);
    assert!(s.cond(&c, &w, false), "a ship hit only by a blast counts in its first 2.5 s");
    let mut s = script(json!([]));
    s.step(&w, 0.1, false);
    assert!(!s.cond(&c, &w, false), "never hit");
}

/// 'Group/Unit has X damage' answers for the group's first ship.
#[test]
fn the_damage_test_is_the_first_ships_result() {
    let mut s = script(json!([]));
    let c = json!({"Type": "Group/Unit has >,<,= X damage", "Group/Unit Name": "Raiders", "Equivalence": "Greater Than", "Damage Percent": 0.5});
    let hurt = |n: u32, d: f32| Unit { damage: d, ..ship(n, "Raiders", 0.0, 0.0) };
    assert!(s.cond(&c, &[hurt(1, 0.6), hurt(2, 0.1)], false));
    assert!(!s.cond(&c, &[hurt(1, 0.1), hurt(2, 0.6)], false));
    let rock = Unit { damage: 0.9, owner: "Raiders".into(), ..Unit::new(e(3), -1, Vec3::ZERO) };
    assert!(s.cond(&c, &[rock.clone(), hurt(1, 0.6)], false), "non-ships are skipped");
    assert!(!s.cond(&c, &[rock], false), "no ship: false");
    let odd = json!({"Type": "Group/Unit has >,<,= X damage", "Group/Unit Name": "Raiders", "Equivalence": "About", "Damage Percent": 0.5});
    assert!(!s.cond(&odd, &[hurt(1, 0.6)], false), "an unknown comparison fails");
}

/// 'Player World Object Kill Count' reads the battle statistics' kills by kind.
#[test]
fn the_kill_count_reads_the_statistics_by_kind() {
    let mut s = script(json!([]));
    s.kill_counts.insert(("Player0 Group".into(), crate::stats::Kind::Ship), 2);
    let c = |kind: &str, eq: &str, n: u32, player: &str| json!({"Type": "Player World Object Kill Count", "Player Name": player, "World Object Type": kind, "Equivalence": eq, "Number Of Kills": n});
    assert!(s.cond(&c("Ship", "Greater Than", 1, "Player0 Group"), &[], false));
    assert!(s.cond(&c("Ship", "Equal To", 2, "Player0 Group"), &[], false));
    assert!(!s.cond(&c("Ship", "Less Than", 2, "Player0 Group"), &[], false));
    assert!(s.cond(&c("Asteroid", "Equal To", 0, "Player0 Group"), &[], false), "no rock kills yet");
    assert!(!s.cond(&c("Dragon", "Equal To", 0, "Player0 Group"), &[], false), "an unknown kind is false");
    assert!(!s.cond(&c("Ship", "Equal To", 0, "Nobody"), &[], false), "an unknown player is false");
    assert!(!s.cond(&c("Ship", "Roughly", 2, "Player0 Group"), &[], false), "an unknown comparison is false");
}

/// The damage test's first ship is the first of the group as the map lists it, whatever order the world reports the ships in.
#[test]
fn the_damage_test_takes_the_groups_listed_order() {
    let mut s = script_with(json!({"groups": {"Pair": [7, 3]}, "rules": []}));
    let c = json!({"Type": "Group/Unit has >,<,= X damage", "Group/Unit Name": "Pair", "Equivalence": "Greater Than", "Damage Percent": 0.5});
    let hurt = |n: u32, id: i64, d: f32| Unit { id, damage: d, speed: Some(0.0), ..Unit::new(e(n), id, Vec3::ZERO) };
    let mut w = vec![hurt(1, 3, 0.1), hurt(2, 7, 0.6)];
    s.tag(&mut w);
    assert!(s.cond(&c, &w, false), "id 7 is listed first");
    w.reverse();
    assert!(s.cond(&c, &w, false));
}

/// A dragon (an animal here, not a ship) takes gunfire: hits on it count (mission 7 scores them).
#[test]
fn hits_on_a_dragon_count() {
    let mut s = script(json!([]));
    let dragon = Unit { owner: "Dragons".into(), ..Unit::new(e(9), -1, Vec3::ZERO) };
    for _ in 0..2 {
        s.record_hit(Some("Player0 Group"), dragon.e, true);
    }
    let c = json!({"Type": "Player has hit Group/Unit at least x Times", "Player Name": "Player0 Group", "Group/Unit Name": "Dragons", "Number Of Times Hit": 2});
    assert!(s.cond(&c, &[dragon], false));
}
