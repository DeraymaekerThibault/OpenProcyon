use super::*;
use crate::collision::{Bounds, BoxBody, Triangle};
use bevy::math::ops;
use bevy::math::ops::FloatPow;

// A Frigate-sized hull: 6 wide, 30 long, sphere radius 15 (hand-authored, not imported data).
const BOUNDS: [Vec3; 2] = [Vec3::new(-3.0, -2.0, -15.0), Vec3::new(3.0, 2.0, 15.0)];
/// A ship at `speed`, its last position change one tick of that speed.
fn me(speed: f32) -> Me {
    Me { pos: Vec3::ZERO, heading: 0.0, speed, bounds: BOUNDS, radius: 15.0, priority: speed, lifeboat: false, moved: (speed * crate::TICK_SECS).squared() }
}
/// A wall across the course `z` units ahead (heading 0 sails toward -z), `half` units either side of the line, offset by `x`.
fn wall(z: f32, x: f32, half: f32) -> Obstacle {
    let t = [Vec3::new(x - half, -2.0, -z), Vec3::new(x + half, -2.0, -z), Vec3::new(x, 2.0, -z)];
    Obstacle { body: BoxBody { points: t.to_vec(), bounds: Bounds::points(&t) }, triangles: vec![Triangle { points: t, bounds: Bounds::points(&t) }], tree: vec![] }
}
fn island(o: &Obstacle) -> Other<'_> {
    let (centre, radius) = o.sphere();
    Other { key: key(0), centre, radius, priority: 0.0, lifeboat: false, shape: Shape::Fixed { obstacle: o, island: true } }
}
fn ship(at: Vec3, heading: f32, speed: f32, priority: f32) -> Other<'static> {
    let velocity = Vec3::new(-ops::sin(heading), 0.0, -ops::cos(heading)) * speed;
    Other { key: key(1), centre: at, radius: 15.0, priority, lifeboat: false, shape: Shape::Ship { bounds: BOUNDS, heading, velocity } }
}
/// Keys for the test obstacles and the ship itself.
fn key(n: u32) -> Key {
    Key::Entity(Entity::from_raw_u32(n).unwrap())
}
const SELF: u32 = 99;
const FAR: Vec3 = Vec3::new(0.0, 0.0, -2000.0);

#[test]
fn land_on_the_line_caps_speed_by_the_distance_to_contact_and_sets_a_detour() {
    let cap = |coast: f32| {
        let w = wall(coast, 0.0, 40.0);
        let mut a = Avoid::new(0.0);
        a.think(&me(6.6), FAR, &[island(&w)], key(SELF));
        (a.cap, a.detour)
    };
    let (far, detour) = cap(70.0);
    assert!(detour.is_some(), "turns away from land on the line");
    // Contact is found once per hull length of travel (30 units here), so the gap moves in those steps.
    assert!(far > cap(30.0).0 && cap(30.0).0 > cap(10.0).0, "slower the closer the contact");
    assert_eq!(cap(200.0), (1.0, None), "land beyond 10 s of travel does not count");
    assert!((cap(1.0).0 - 0.1).abs() < 1e-3, "never below 0.1 for land");
}

#[test]
fn land_beside_the_line_is_passed_at_full_speed() {
    // Retail Frigate passed an island 27 units off its line at full speed.
    let w = wall(60.0, 27.0 + 3.0 + 40.0, 40.0);
    let mut a = Avoid::new(0.0);
    a.think(&me(6.6), FAR, &[island(&w)], key(SELF));
    assert_eq!((a.cap, a.detour), (1.0, None));
}

#[test]
fn the_detour_is_the_smallest_clear_turn_and_goes_round_the_short_side() {
    // A wall reaching far to the left of the line and only a little to the right: the turn goes right (negative x).
    let w = wall(60.0, -30.0, 40.0);
    let mut a = Avoid::new(0.0);
    a.think(&me(6.6), FAR, &[island(&w)], key(SELF));
    let d = a.detour.expect("detour");
    assert!(d.x > 0.0, "round the short end of the wall, got {d}");
    assert!(d.length() >= 60.0 - 1e-3, "at least 4 radii ahead");
}

#[test]
fn after_three_seconds_on_the_same_ship_the_lower_priority_ship_stops_for_four() {
    // A ship 50 ahead on the line (held in place so the right-of-way rule is tested, not the prediction): the faster of the two keeps
    // detouring, the slower one waits.
    let mut fast = Avoid::new(0.0);
    let mut slow = Avoid::new(0.0);
    let other_slow = ship(Vec3::new(0.0, 0.0, -50.0), PI, 0.0, 2.0);
    let other_fast = ship(Vec3::new(0.0, 0.0, -50.0), PI, 0.0, 6.6);
    for _ in 0..6 {
        fast.think(&me(6.6), FAR, std::slice::from_ref(&other_slow), key(SELF));
        slow.think(&Me { priority: 3.0, ..me(3.0) }, FAR, std::slice::from_ref(&other_fast), key(SELF));
    }
    assert!(fast.cap > 0.0 && slow.cap > 0.0, "five repeats are not yet a reason to stop");
    fast.think(&me(6.6), FAR, std::slice::from_ref(&other_slow), key(SELF));
    slow.think(&Me { priority: 3.0, ..me(3.0) }, FAR, std::slice::from_ref(&other_fast), key(SELF));
    assert!(fast.cap > 0.0, "the faster ship has right of way");
    assert_eq!(slow.cap, 0.0, "the slower ship stops");
    let thinks = (0..20).filter(|_| slow.due(THINK)).count();
    assert!((12..=13).contains(&thinks) && slow.cap == 1.0, "waits 4 s (8 thinks skipped), then thinks again ({thinks} thinks in 10 s)");
}

#[test]
fn a_computer_ship_gives_way_to_the_humans_moving_ship_but_never_stops_for_land() {
    let human = ship(Vec3::new(0.0, 0.0, -50.0), PI, 0.0, 1.0 + HUMAN_PRIORITY);
    let mut a = Avoid::new(0.0);
    for _ in 0..7 {
        a.think(&me(6.6), FAR, std::slice::from_ref(&human), key(SELF));
    }
    assert_eq!(a.cap, 0.0, "stops for the human's ship");
    let w = wall(40.0, 0.0, 400.0);
    let mut b = Avoid::new(0.0);
    for _ in 0..12 {
        b.think(&me(6.6), FAR, &[island(&w)], key(SELF));
    }
    assert!(b.cap > 0.0, "a moving ship outranks land");
}

#[test]
fn a_ship_wedged_against_land_turns_in_place_once_the_same_land_was_met_on_more_than_ten_thinks() {
    // The bow 1 unit into a wide wall dead ahead, creeping at 0.5 units/s.
    let w = wall(14.0, 0.0, 400.0);
    let mut a = Avoid::new(0.0);
    for _ in 0..12 {
        a.think(&me(0.5), FAR, &[island(&w)], key(SELF));
    }
    assert_eq!(a.stuck, None, "the count reaches 11 on the twelfth think; the wedged test reads it on the next");
    a.think(&me(0.5), FAR, &[island(&w)], key(SELF));
    assert_eq!(a.stuck, Some(-1.0), "both sides clear at the same turn: the minus side, as the original");
    let free = Me { heading: -PI / 2.0, ..me(0.5) };
    a.think(&free, FAR, &[island(&w)], key(SELF));
    assert_eq!(a.stuck, None, "released once the bow is clear");
    let mut fast = Avoid::new(0.0);
    for _ in 0..20 {
        fast.think(&me(6.6), FAR, &[island(&w)], key(SELF));
    }
    assert_eq!(fast.stuck, None, "a ship still under way is never stuck");
}

#[test]
fn a_computer_captain_shoots_the_nearest_rock_within_ten_seconds_of_course() {
    let (near, far, side, behind) = (wall(40.0, 0.0, 10.0), wall(100.0, 0.0, 10.0), wall(30.0, 200.0, 10.0), wall(-40.0, 0.0, 10.0));
    let pick = |speed: f32, rocks: &[&Obstacle], scan: f32| {
        let m = me(speed);
        rock_in_the_way(&m, (m.pos, m.radius), scan, rocks.iter().enumerate().map(|(i, o)| (i, *o)))
    };
    // 5 units/s: reach 50 (surface distance), so the wall 25 off the hull's surface qualifies and the one 85 off does not.
    assert_eq!(pick(5.0, &[&far, &near], 1e3), Some(1));
    assert_eq!(pick(5.0, &[&far], 1e3), None, "beyond ten times the speed");
    assert_eq!(pick(5.0, &[&side, &behind], 1e3), None, "off the course");
    assert_eq!(pick(5.0, &[&near], 10.0), None, "beyond the captain's scan range");
    assert_eq!(pick(0.0, &[&near], 1e3), None, "at rest only a rock already overlapped counts");
    assert_eq!(pick(0.0, &[&wall(0.0, 0.0, 10.0)], 1e3), Some(0));
}

/// The same-obstacle count follows the obstacle, not its place in the list: a rock that moves in the list between thinks (another
/// rock destroyed before it, say) is still the same rock (#369; rocks were keyed by their query index).
#[test]
fn the_same_rock_counts_as_the_same_wherever_it_is_listed() {
    let (near, beside) = (wall(40.0, 0.0, 40.0), wall(60.0, 400.0, 10.0));
    fn rock(o: &Obstacle, n: u32) -> Other<'_> {
        Other { key: key(n), ..island(o) }
    }
    let mut a = Avoid::new(0.0);
    a.think(&me(6.6), FAR, &[rock(&near, 5), rock(&beside, 6)], key(SELF));
    a.think(&me(6.6), FAR, &[rock(&beside, 6), rock(&near, 5)], key(SELF));
    assert_eq!((a.last, a.same), (Some(key(5)), 1), "met twice in a row");
}

/// The original's release (docs/re/movement.md "Wedged"): only a failing condition ends it. A push-out over 0.1 units is a position
/// change that does, and since the wedged test leaves the same-obstacle count alone, the ship is wedged again on its next think
/// against the same land while it barely moves.
#[test]
fn a_push_out_releases_a_wedged_ship_and_the_kept_count_wedges_it_again_at_once() {
    let w = wall(14.0, 0.0, 400.0);
    let mut a = Avoid::new(0.0);
    for _ in 0..13 {
        a.think(&me(0.5), FAR, &[island(&w)], key(SELF));
    }
    assert!(a.stuck.is_some());
    let count = a.same;
    for _ in 0..5 {
        a.think(&me(0.5), FAR, &[island(&w)], key(SELF));
    }
    assert_eq!(a.same, count, "the wedged test leaves the count alone");
    a.think(&Me { moved: 0.15 * 0.15, ..me(0.5) }, FAR, &[island(&w)], key(SELF));
    assert_eq!(a.stuck, None, "pushed 0.15 units: released");
    a.think(&me(0.5), FAR, &[island(&w)], key(SELF));
    assert!(a.stuck.is_some(), "the count is still above ten: wedged again on the next think");
}

/// A ship at the speed it keeps while turning in place is not "barely moving" by its speed: only its last position change counts.
#[test]
fn barely_moving_is_the_last_position_change_not_the_speed() {
    let w = wall(14.0, 0.0, 400.0);
    let mut a = Avoid::new(0.0);
    for _ in 0..20 {
        a.think(&Me { moved: 0.0, ..me(1.2) }, FAR, &[island(&w)], key(SELF));
    }
    assert!(a.stuck.is_some(), "1.2 units/s kept but not moving: wedged");
}
