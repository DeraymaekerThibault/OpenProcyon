use super::*;

/// A point at compass bearing `deg` (clockwise from forward) and horizontal distance `r` from the origin (Bevy: -z forward, x starboard).
fn at_bearing(deg: f32, r: f32) -> Vec3 {
    let a = deg.to_radians();
    Vec3::new(bevy::math::ops::sin(a) * r, 0.0, -bevy::math::ops::cos(a) * r)
}

#[test]
fn bearings_run_clockwise_from_forward_from_0_to_360_degrees() {
    for deg in [0.0, 10.0, 90.0, 180.0, 270.0, 350.0] {
        assert!((bearing(at_bearing(deg, 5.0)).to_degrees() - deg).abs() < 1e-3, "{deg}");
    }
    assert_eq!(bearing(Vec3::ZERO), 0.0);
    assert_eq!(bearing(Vec3::Y * 3.0), 0.0, "height alone has no bearing");
}

#[test]
fn interior_point_with_edges_10_and_100_turning_90_degrees_offsets_along_the_45_degree_bisector() {
    // East 10, then south 100 (Bevy +z): the corner's bisector is 45 degrees between the two edges whatever their lengths.
    let path = [Vec3::ZERO, Vec3::X * 10.0, Vec3::new(10.0, 0.0, 100.0)];
    let n = normal(&path, 1);
    let bisector = Vec3::new(1.0, 0.0, -1.0).normalize();
    assert!((n - bisector).length() < 1e-5, "{n}");
    // Not the perpendicular of the chord from point 0 to point 2.
    let chord = port((path[2] - path[0]).normalize());
    assert!(n.angle_between(chord) > 0.5);
    // It faces the same side as the end normals (port of travel: north at the start, east at the end).
    assert!(n.dot(normal(&path, 0)) > 0.0 && n.dot(normal(&path, 2)) > 0.0);
    // A rock 3 to port of the first edge: every point moves 3 along its own normal, so the corner moves 3 along the bisector.
    let own = offset_path(&path, Vec3::new(4.0, 0.0, -3.0));
    assert!((own[0] - Vec3::new(0.0, 0.0, -3.0)).length() < 1e-4, "{own:?}");
    assert!((own[1] - (path[1] + bisector * 3.0)).length() < 1e-4, "{own:?}");
    assert!((own[2] - Vec3::new(13.0, 0.0, 100.0)).length() < 1e-4, "{own:?}");
}

#[test]
fn the_offset_side_follows_the_bearing_test() {
    // A belt heading east. Rocks past their nearest point keep their side, 6 off, and add their height.
    let path = [Vec3::ZERO, Vec3::X * 50.0, Vec3::X * 100.0];
    let starboard = offset_path(&path, Vec3::new(60.0, 3.0, 6.0));
    for (p, q) in path.iter().zip(&starboard) {
        assert!((*q - *p - Vec3::new(0.0, 3.0, 6.0)).length() < 1e-4, "{q} vs {p}");
    }
    assert!((offset_path(&path, Vec3::new(60.0, 0.0, -6.0))[1] - Vec3::new(50.0, 0.0, -6.0)).length() < 1e-4);
    // A rock short of its nearest point (the foot C lies behind P) takes the other sign: B < A on starboard there.
    assert!((side_offset(&path, Vec3::new(40.0, 0.0, 6.0)) - 6.0).abs() < 1e-4);
    assert!((side_offset(&path, Vec3::new(60.0, 0.0, 6.0)) + 6.0).abs() < 1e-4);
    // The last point's line runs back to its previous point.
    assert!((side_offset(&path, Vec3::new(98.0, 0.0, -4.0)) + 4.0).abs() < 1e-4);
    // Fewer than two points: left as is.
    assert_eq!(offset_path(&path[..1], Vec3::splat(9.0)), path[..1].to_vec());
}

#[test]
fn start_point_with_bearings_350_and_10_degrees_rejects_the_first() {
    // From the rock, point 0 lies at bearing 350 (close by) and the last point at 10: 350 - 10 = -340, outside -90..90.
    let path = [at_bearing(350.0, 10.0), at_bearing(10.0, 100.0)];
    assert_eq!(closest_point(&path, Vec3::ZERO), Some(1));
    // At 355 against 300 the difference is 55: eligible, and nearest.
    let path = [at_bearing(355.0, 10.0), at_bearing(300.0, 100.0)];
    assert_eq!(closest_point(&path, Vec3::ZERO), Some(0));
}

#[test]
fn find_closest_point_skips_points_behind_and_keeps_the_strict_nearest() {
    let path = [Vec3::ZERO, Vec3::X * 10.0, Vec3::X * 20.0, Vec3::X * 30.0];
    // Nearest is point 1 (behind), but only points ahead toward the end count.
    assert_eq!(closest_point(&path, Vec3::new(13.0, 0.0, 0.0)), Some(2));
    assert_eq!(closest_point(&path, Vec3::new(-5.0, 0.0, 0.0)), Some(0));
    assert_eq!(closest_point(&[], Vec3::ZERO), None);
    // The group's try comes first: with no group path point, every member stays at 0.
    assert_eq!(find_closest_point(&[], Vec3::ZERO, &path, Vec3::new(13.0, 0.0, 0.0)), 0);
    assert_eq!(find_closest_point(&path, Vec3::new(5.0, 0.0, 0.0), &path, Vec3::new(13.0, 0.0, 0.0)), 2);
}

#[test]
fn a_point_is_reached_when_the_rock_has_crossed_the_line_through_it() {
    // Path along +x, then a corner at (100,0,0) turning to +z.
    let path = [Vec3::ZERO, Vec3::X * 100.0, Vec3::new(100.0, 0.0, 100.0)];
    // Corner point: the line through it runs along the bisector, direction (1,0,-1) in this frame.
    assert!(!crossed(&path, 1, Vec3::new(99.0, 0.0, 0.0), true), "short of the line");
    assert!(crossed(&path, 1, Vec3::new(100.5, 0.0, 0.0), true), "past the line");
    assert!(crossed(&path, 1, Vec3::new(60.0, 0.0, 60.0), true), "far away on the far side counts");
    assert!(!crossed(&path, 1, Vec3::new(140.0, 0.0, -60.0), true), "far away on the near side does not");
    assert!(!crossed(&path, 1, path[1], true), "exactly on the point is not across it");
    // End points use the line perpendicular to the segment.
    assert!(!crossed(&path, 2, Vec3::new(100.0, 0.0, 99.0), true));
    assert!(crossed(&path, 2, Vec3::new(30.0, 0.0, 101.0), true));
    assert!(crossed(&path, 0, Vec3::new(0.5, 0.0, 40.0), true));
    // Height is ignored.
    assert!(crossed(&path, 2, Vec3::new(100.0, 50.0, 101.0), true));
    // A single point or a missing one is never reached.
    assert!(!crossed(&path[..1], 0, Vec3::splat(5.0), true) && !crossed(&path, 7, Vec3::splat(5.0), true));
}

#[test]
fn a_think_says_where_to_steer_and_applies_the_follow_mode() {
    let path = vec![Vec3::ZERO, Vec3::X * 100.0, Vec3::X * 200.0];
    let past_end = Vec3::new(201.0, 0.0, 0.0);
    assert_eq!(PathFollower::default().think(Vec3::ZERO), Think::Idle);
    // To end: the last point is never reached.
    let mut f = PathFollower::new(path.clone(), 2, PathMode::ToEnd);
    assert_eq!((f.think(past_end), f.next), (Think::Aim(path[2]), 2));
    // Loop: straight back to point 0.
    let mut f = PathFollower::new(path.clone(), 2, PathMode::Loop);
    assert_eq!((f.think(past_end), f.next), (Think::Aim(path[0]), 0));
    // Teleport loop: jump to point 0, index 0.
    let mut f = PathFollower::new(path.clone(), 2, PathMode::Teleport);
    assert_eq!((f.think(past_end), f.next), (Think::Teleport(path[0]), 0));
    // A crossed interior point moves on; a new path keeps the clock.
    let mut f = PathFollower::new(path.clone(), 0, PathMode::ToEnd);
    assert_eq!((f.think(Vec3::X), f.next), (Think::Aim(path[1]), 1));
    assert!(!f.due(0.0, 0));
    f.set(path.clone(), 0, PathMode::Loop);
    assert!((1..16).all(|k| !f.due(k as f32 * crate::gametime::TICK_SECS, 0)) && f.due(16.0 * crate::gametime::TICK_SECS, 0));
}

/// #979: a point where the path turns straight back (out and back) is reached once passed along the leg coming in, not at once.
#[test]
fn a_point_where_the_path_turns_straight_back_is_reached_once_passed() {
    let path = [Vec3::ZERO, Vec3::NEG_Z * 100.0, Vec3::ZERO];
    assert!(!crossed(&path, 1, Vec3::NEG_Z * 90.0, true), "short of the turn");
    assert!(crossed(&path, 1, Vec3::NEG_Z * 101.0, true), "past it");
}
