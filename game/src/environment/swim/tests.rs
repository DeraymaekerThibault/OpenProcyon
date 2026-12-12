//! #962: whale movement, think, follow modes, bob and trim, flock setup and contact.
use super::*;
use crate::waypoints::PathMode;
use bevy::ecs::system::RunSystemOnce;

const DT: f32 = crate::TICK_SECS;
/// The whale's box in Bevy axes (the WOT's MinExtents/MaxExtents (-2.5, -1, -3)..(2.5, 6, 3)).
const BOUNDS: [Vec3; 2] = [Vec3::new(-2.5, -3.0, -6.0), Vec3::new(2.5, 3.0, 1.0)];

fn whale(heading: f32) -> Swim {
    Swim::new(Hull::FALLBACK, BOUNDS, heading)
}

/// Runs the whale for `secs` as the tick does: the physics step, then the think when its clock is due. Returns every position.
fn run(s: &mut Swim, pos: &mut Vec3, from: f32, secs: f32) -> Vec<Vec3> {
    let steps = (secs / DT).round() as usize;
    (0..steps)
        .map(|i| {
            s.step(pos, DT);
            if s.follow.due(from + i as f32 * DT, 0) {
                s.think(pos);
            }
            *pos
        })
        .collect()
}

/// The rules' Velocity over the hull's top speed (the fallback's 11.1), held to 0..1: 12 is full throttle, 8 about 0.72; at 0 the whale
/// never moves.
#[test]
fn the_rules_velocity_is_a_throttle_fraction_of_the_top_speed() {
    let mut s = whale(0.0);
    s.set_speed(12.0);
    assert_eq!(s.throttle, 1.0);
    s.set_speed(8.0);
    assert!((s.throttle - 8.0 / 11.1).abs() < 1e-6, "{}", s.throttle);
    s.set_speed(0.0);
    s.follow = PathFollower::new(vec![Vec3::ZERO, Vec3::NEG_Z * 10_000.0], 1, PathMode::ToEnd);
    let mut pos = Vec3::ZERO;
    assert!(run(&mut s, &mut pos, 0.0, 5.0).iter().all(|p| *p == Vec3::ZERO), "throttle 0: no movement");
    assert_eq!((s.bob, s.velocity()), (0.0, Vec3::ZERO), "no bob either");
    s.set_speed(8.0);
    run(&mut s, &mut pos, 5.0, 20.0);
    let speed = s.velocity().length();
    assert!((speed - 8.0).abs() < 0.3, "it settles near its Velocity: {speed}");
}

/// The imported hull (missions 1, 2 and Shadow Dance): Velocity 12 is full throttle and 8 is 0.72 of its top speed, as the missions use them.
#[test]
#[ignore = "needs imported assets"]
fn the_imported_hull_takes_the_missions_velocities() {
    let data: Value = serde_json::from_slice(&std::fs::read(crate::assets_dir().join("maps/mission01/mission.json")).unwrap()).unwrap();
    let mut s = Swim::new(Hull::from_json(&data["environment"]["whale"]["physics"]), BOUNDS, 0.0);
    s.set_speed(12.0);
    assert_eq!(s.throttle, 1.0);
    s.set_speed(8.0);
    assert!((s.throttle - 0.72).abs() < 1e-5, "{}", s.throttle);
}

/// A corner: the rudder is set only on thinks (0.5 s apart), as heading error / 20 degrees held to 1, and the heading turns at the
/// ship turn law's rate (well under 0.6 rad/s at full speed), not by a slerp.
#[test]
fn a_corner_turns_at_the_rudder_rate_and_the_decision_changes_only_on_thinks() {
    let mut s = whale(0.0);
    s.set_speed(12.0);
    // Ahead (-Z) to 200, then a right-angle turn to starboard (+X).
    s.follow = PathFollower::new(vec![Vec3::ZERO, Vec3::NEG_Z * 200.0, Vec3::new(400.0, 0.0, -200.0)], 1, PathMode::ToEnd);
    let mut pos = Vec3::ZERO;
    let mut rudders = vec![];
    let mut thinks = vec![];
    let mut headings = vec![s.heading];
    for i in 0..(60.0 / DT) as usize {
        s.step(&mut pos, DT);
        if s.follow.due(i as f32 * DT, 0) {
            s.think(&mut pos);
            thinks.push(i);
            if let Some(aim) = s.aim {
                let error = crate::geom::angdiff(crate::geom::heading_of(aim - pos), s.heading);
                assert_eq!(s.rudder, (error / crate::ship::HELM_FULL).clamp(-1.0, 1.0));
            }
        }
        rudders.push(s.rudder);
        headings.push(s.heading);
    }
    assert!(thinks.windows(2).all(|w| w[1] - w[0] == 16), "every 16 ticks (0.528 s): {thinks:?}");
    for i in 1..rudders.len() {
        if rudders[i] != rudders[i - 1] {
            assert!(thinks.contains(&i), "the rudder changed between thinks, at tick {i}");
        }
    }
    let rate = headings.windows(2).map(|w| (w[1] - w[0]).abs() / DT).fold(0.0, f32::max);
    assert!(rate > 0.2 && rate < 0.6, "turn rate {rate}");
    assert!(rudders.contains(&-1.0), "hard to starboard on the corner");
    assert_eq!(s.follow.next, 2, "past the corner");
    assert!(pos.x > 100.0, "on the second leg: {pos}");
}

/// `to end`: past the last point the whale keeps its throttle and circles the point; it never stops.
#[test]
fn to_end_circles_the_last_point_at_speed() {
    let mut s = whale(0.0);
    s.set_speed(12.0);
    let end = Vec3::NEG_Z * 100.0;
    s.follow = PathFollower::new(vec![Vec3::ZERO, end], 1, PathMode::ToEnd);
    let mut pos = Vec3::ZERO;
    let track = run(&mut s, &mut pos, 0.0, 90.0);
    let late = &track[track.len() / 2..];
    assert!(late.iter().all(|p| p.with_y(0.0).distance(end) < 80.0), "it stays round the point");
    assert!(late.iter().any(|p| p.x > 5.0) && late.iter().any(|p| p.x < -5.0), "on both sides of it: circling");
    assert!(s.velocity().length() > 8.0 && s.throttle == 1.0, "still at speed");
}

/// `teleport loop` finishes the path at the last point and puts the whale on point 0 at the next think; `loop` aims straight back at
/// point 0 with no jump.
#[test]
fn teleport_loop_jumps_on_the_next_think_and_loop_turns_straight_back() {
    let path = vec![Vec3::ZERO, Vec3::NEG_Z * 100.0, Vec3::NEG_Z * 200.0];
    let mut s = whale(0.0);
    s.follow = PathFollower::new(path.clone(), 2, PathMode::Teleport);
    let mut pos = Vec3::NEG_Z * 201.0;
    s.think(&mut pos);
    assert_eq!(pos, Vec3::NEG_Z * 201.0, "the think that finishes the path does not move it");
    s.think(&mut pos);
    assert_eq!(pos, Vec3::ZERO, "the next think puts it on point 0");
    assert_eq!(s.follow.next, 0);

    // A new path from a rule before that next think drops the pending jump.
    let mut s = whale(0.0);
    s.follow = PathFollower::new(path.clone(), 2, PathMode::Teleport);
    let mut pos = Vec3::NEG_Z * 201.0;
    s.think(&mut pos);
    s.set_path(vec![Vec3::X * 500.0, Vec3::X * 600.0], 0, PathMode::ToEnd);
    s.think(&mut pos);
    assert_eq!(pos, Vec3::NEG_Z * 201.0, "no jump to the old path's start");

    let mut s = whale(0.0);
    s.follow = PathFollower::new(path, 2, PathMode::Loop);
    let mut pos = Vec3::NEG_Z * 201.0;
    s.think(&mut pos);
    assert_eq!((pos, s.follow.next, s.aim), (Vec3::NEG_Z * 201.0, 0, Some(Vec3::ZERO)), "no jump: it steers back to point 0");
    assert_eq!(s.rudder.abs(), 1.0, "turning about");
}

/// The bob: from k = 0 with the sign negative, N = 75 steps tilt the body nose down by the sum of sin(k / N) x 0.5 x 0.033, then the
/// sign flips; the trim climbs toward a higher aim by 0.005 a step and never past Max Climb Pitch.
#[test]
fn the_bob_dives_for_a_half_cycle_and_the_trim_climbs_to_its_limit() {
    let mut s = whale(0.0);
    s.set_speed(12.0);
    assert_eq!(Hull::FALLBACK.bob_steps(), 75);
    let mut pos = Vec3::ZERO;
    for _ in 0..75 {
        s.step(&mut pos, DT);
    }
    let expected: f32 = (0..75).map(|k| -bevy::math::ops::sin(k as f32 / 75.0) * 0.5 * DT).sum();
    assert!((s.bob - expected).abs() < 1e-4 && s.bob < -0.5, "{} against {expected}", s.bob);
    assert_eq!((s.k, s.sign), (0, 1.0), "the sign flips after a half cycle");
    assert!(pos.y < 0.0, "the tilted thrust dives: {pos}");

    let mut s = whale(0.0);
    s.set_speed(12.0);
    // Far above ahead (rise over run about 1.2, so the error stays past 0.05 at the limit; tan is taken of the plain ratios).
    s.aim = Some(Vec3::new(0.0, 1200.0, -1000.0));
    let mut pos = Vec3::ZERO;
    let mut most: f32 = 0.0;
    for _ in 0..400 {
        s.step(&mut pos, DT);
        most = most.max(s.trim);
    }
    assert!(most <= 0.7 + 1e-6 && most > 0.69, "up to Max Climb Pitch: {most}");
}

/// Find Closest Point: every member starts at the point nearest the group's centroid, and each path is moved by the member's offset
/// from the centroid in all three axes.
#[test]
fn a_flock_starts_at_the_point_nearest_its_centroid_with_each_members_offset() {
    let path = [Vec3::new(0.0, 0.0, 0.0), Vec3::new(100.0, 0.0, 0.0), Vec3::new(200.0, 0.0, 0.0)];
    // Centroid (110, 2, 0): point 1 is nearest; member 0 alone is nearest point 0.
    let at = [Vec3::new(10.0, 0.0, 0.0), Vec3::new(160.0, 6.0, 0.0), Vec3::new(160.0, 0.0, 0.0)];
    let (paths, start) = flock(&at, &path, true);
    assert_eq!(start, 1);
    assert_eq!(paths[0][0], Vec3::new(-100.0, -2.0, 0.0));
    assert_eq!(paths[1][2], Vec3::new(250.0, 4.0, 0.0));
    assert_eq!(flock(&at, &path, false).1, 0);
}

fn contact_world(ship_mass: f32) -> World {
    let mut world = World::new();
    let class = crate::data::Class {
        phys: crate::data::Physics { mass: ship_mass, ..crate::fixed_tests::synthetic_class().phys },
        collision_bounds: [Vec3::splat(-1.0), Vec3::splat(1.0)],
        ..crate::fixed_tests::synthetic_class()
    };
    world.insert_resource(crate::combat::Library { classes: vec![class], guns: default(), bullets: default(), names: default(), clips: default() });
    world
}
fn spawn_whale(world: &mut World, at: Vec3) -> Entity {
    world.spawn((crate::environment::SpaceAnimal::new("Whales", 5.0, 0, true), whale(0.0), Transform::from_translation(at))).id()
}

/// A ship of mass m overlapping a whale (2000) by d on a level contact: the ship moves d x 2000 / (m + 2000) and the whale d x m /
/// (m + 2000), apart along the normal; no speed change and no damage. Two whales share the push equally.
#[test]
fn a_ship_and_a_whale_are_pushed_apart_by_mass_only() {
    let mut world = contact_world(4000.0);
    let w = spawn_whale(&mut world, Vec3::ZERO);
    // The whale reaches 2.5 to starboard, the ship 1 to port of x = 3: overlap 0.5 along x.
    let health = crate::combat::Health { sections: vec![], core: 100.0, destroyed: false, struck: false };
    let ship = crate::Ship { speed: 5.0, ..crate::Ship::new(0, crate::Side::Player) };
    let s = world.spawn((ship, health, Transform::from_xyz(3.0, 0.0, 0.0))).id();
    world.run_system_once(contact).unwrap();
    let x = |e| world.get::<Transform>(e).unwrap().translation;
    assert!((x(s) - Vec3::new(3.0 + 0.5 * 2000.0 / 6000.0, 0.0, 0.0)).length() < 1e-4, "{}", x(s));
    assert!((x(w) - Vec3::new(-0.5 * 4000.0 / 6000.0, 0.0, 0.0)).length() < 1e-4, "{}", x(w));
    assert_eq!(world.get::<crate::Ship>(s).unwrap().speed, 5.0);
    assert_eq!(world.get::<crate::combat::Health>(s).unwrap().core, 100.0);

    let mut world = contact_world(4000.0);
    let (a, b) = (spawn_whale(&mut world, Vec3::ZERO), spawn_whale(&mut world, Vec3::X * 4.0));
    world.run_system_once(contact).unwrap();
    let x = |e| world.get::<Transform>(e).unwrap().translation.x;
    assert!((x(a) + 0.5).abs() < 1e-4 && (x(b) - 4.5).abs() < 1e-4, "overlap 1 shared: {} {}", x(a), x(b));
}

/// The tick system: a whale on a skirmish map (no mission script, #707) takes its path and swims, so its clip plays; a hidden one does
/// not move; each whale made its two draws at its first tick.
#[test]
fn whales_swim_without_a_mission_and_hidden_ones_hold_still() {
    let mut app = App::new();
    app.add_plugins(bevy::time::TimePlugin)
        .insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(crate::BATTLE_TICK))
        .init_resource::<crate::combat::SimRng>()
        .add_message::<crate::audio::Sfx>()
        .add_systems(Update, crate::environment::update);
    let mut spawn = |visible: bool| {
        let mut s = whale(-std::f32::consts::FRAC_PI_2);
        s.set_speed(8.0);
        s.follow = PathFollower::new(vec![Vec3::ZERO, Vec3::X * 500.0], 1, PathMode::Loop);
        app.world_mut().spawn((crate::environment::SpaceAnimal::new("whales", 3.0, 24, visible), s, Transform::default())).id()
    };
    let (shown, hidden) = (spawn(true), spawn(false));
    for _ in 0..60 {
        app.update();
    }
    assert!(app.world().get_resource::<crate::rules::BattleScript>().is_none());
    let at = |e| app.world().get::<Transform>(e).unwrap().translation;
    assert!(at(shown).x > 5.0, "it swims along its route: {}", at(shown));
    assert!(app.world().get::<crate::environment::SpaceAnimal>(shown).unwrap().velocity.length() > 1.0, "its velocity shows (guns lead it)");
    assert_eq!(at(hidden), Vec3::ZERO);
    assert!(app.world().get::<Swim>(hidden).unwrap().phase.is_some(), "drawn at its first tick, hidden or not");
}
