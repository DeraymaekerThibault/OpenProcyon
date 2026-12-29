use super::*;

#[test]
#[ignore = "needs imported assets"]
fn asteroid_tumble_obeys_group_ranges_without_drift() {
    let mut app = App::new();
    app.init_resource::<Time>()
        .init_resource::<AsteroidDefs>()
        .insert_resource(SimRng::new(123))
        .init_resource::<crate::scenario::Difficulty>()
        .add_message::<AsteroidSetup>()
        .add_systems(Update, asteroid_motion);
    let defs = app.world().resource::<AsteroidDefs>();
    let a = Asteroid::new("Asteroid_Large", "Asteroid Belt", defs).unwrap();
    let b = Asteroid::new("Asteroid_Med", "Montressor Asteroids", defs).unwrap();
    let a = app.world_mut().spawn((a, Transform::from_xyz(20.0, 0.0, 0.0))).id();
    let b = app.world_mut().spawn((b, Transform::default())).id();
    for (entity, upper) in [(a, 0.9), (b, 0.75)] {
        app.world_mut().write_message(AsteroidSetup {
            units: vec![entity],
            draw: Some(BeltDraw { speed: [0.0, 0.0], tumble: [0.5, upper] }),
            path: vec![],
            closest: false,
            mode: PathMode::ToEnd,
        });
    }
    app.world_mut().resource_mut::<Time>().advance_by(std::time::Duration::from_secs_f32(0.1));
    app.update();
    for (entity, upper) in [(a, 0.9), (b, 0.75)] {
        let rock = app.world().get::<Asteroid>(entity).unwrap();
        assert!((0.5..=upper).contains(&rock.tumble));
        assert!((rock.axis.length() - 1.0).abs() < 1e-5);
        let tf = app.world().get::<Transform>(entity).unwrap();
        assert!((tf.rotation.angle_between(Quat::IDENTITY) - rock.tumble * 0.1).abs() < 1e-4);
        assert_eq!(tf.translation, if entity == a { Vec3::new(20.0, 0.0, 0.0) } else { Vec3::ZERO });
    }
}

const DT: f32 = 1.0 / 30.0;

fn rock(acceleration: f32) -> Asteroid {
    Asteroid { acceleration, ..Asteroid::new_for_test() }
}

/// One think of the rock's controller (`steer`), as `asteroid_motion` runs it when the clock is due.
fn think(r: &mut Asteroid, pos: &mut Vec3) {
    let t = r.follow.think(*pos);
    steer(pos, &mut r.thrust, t);
}

/// One tick with a think every tick (the steering tests): physics, then the controller.
fn tick(r: &mut Asteroid, pos: &mut Vec3) {
    physics(pos, &mut r.velocity, r.thrust, r.acceleration, r.speed, DT);
    think(r, pos);
}

/// A rock steering along `path`, with its thrust already aimed as its last think left it.
fn on_path(acceleration: f32, speed: f32, path: Vec<Vec3>, next: usize, mode: PathMode, pos: Vec3) -> Asteroid {
    let mut r = rock(acceleration);
    r.speed = speed;
    r.follow = PathFollower::new(path, next, mode);
    think(&mut r, &mut pos.clone());
    r
}

#[test]
fn a_rock_accelerates_to_its_speed_cap_and_does_not_slow_on_approach() {
    // Medium rock: acceleration 100 per second per second is 100/30 per tick; cap 10 is reached on the third tick.
    let path = vec![Vec3::X * 1000.0, Vec3::X * 2000.0];
    let mut r = on_path(100.0, 10.0, path.clone(), 0, PathMode::ToEnd, Vec3::ZERO);
    let mut pos = Vec3::ZERO;
    let mut speeds = vec![];
    for _ in 0..4 {
        tick(&mut r, &mut pos);
        speeds.push(r.velocity.length());
    }
    for (got, want) in speeds.iter().zip([100.0 / 30.0, 200.0 / 30.0, 10.0, 10.0]) {
        assert!((got - want).abs() < 1e-4, "{speeds:?}");
    }
    // The position moves by the velocity the rock had at the start of the tick: 0, then 1/9 of a unit.
    let mut r = on_path(100.0, 10.0, path, 0, PathMode::ToEnd, Vec3::ZERO);
    let mut pos = Vec3::ZERO;
    tick(&mut r, &mut pos);
    assert_eq!(pos, Vec3::ZERO);
    tick(&mut r, &mut pos);
    assert!((pos.x - 100.0 / 30.0 / 30.0).abs() < 1e-5);
    // Close to the point it is still at full speed (no braking).
    let mut r = on_path(500.0, 10.0, vec![Vec3::X * 100.0, Vec3::X * 200.0], 0, PathMode::ToEnd, Vec3::X * 99.0);
    r.velocity = Vec3::X * 10.0;
    let mut pos = Vec3::X * 99.0;
    tick(&mut r, &mut pos);
    assert!((r.velocity.length() - 10.0).abs() < 1e-5);
}

#[test]
fn a_small_rock_turns_in_a_few_ticks_not_at_once() {
    // A rock flying +x told to go +z keeps part of its old velocity after one tick.
    let mut r = on_path(100.0, 10.0, vec![Vec3::Z * 1000.0, Vec3::Z * 2000.0], 0, PathMode::ToEnd, Vec3::ZERO);
    r.velocity = Vec3::X * 10.0;
    let mut pos = Vec3::ZERO;
    tick(&mut r, &mut pos);
    assert!(r.velocity.x > 5.0 && r.velocity.z > 3.0 && r.velocity.length() <= 10.0 + 1e-4, "{:?}", r.velocity);
}

#[test]
fn a_rock_on_a_straight_path_turns_only_at_thinks_and_overshoots_by_at_most_speed_times_0_53() {
    // The waypoint about 10 units ahead (10.6: the rock reaches it just after a think), then a turn to forward; speed 20.
    const T: f32 = crate::gametime::TICK_SECS;
    let path = vec![Vec3::X * -100.0, Vec3::X * 10.0, Vec3::new(10.0, 0.0, -1000.0)];
    let start = Vec3::X * -0.6;
    let mut r = on_path(500.0, 20.0, path, 1, PathMode::ToEnd, start);
    r.velocity = Vec3::X * 20.0;
    let mut pos = start;
    assert!(!r.follow.due(0.0, 0), "the clock starts at creation");
    let (mut thinks, mut turned_at) = (vec![], None);
    for k in 1..=60 {
        let before = r.thrust;
        physics(&mut pos, &mut r.velocity, r.thrust, r.acceleration, r.speed, T);
        if r.follow.due(k as f32 * T, 0) {
            thinks.push(k);
            think(&mut r, &mut pos);
            if r.follow.next == 2 && turned_at.is_none() {
                turned_at = Some(pos.x - 10.0);
            }
        }
        assert!(thinks.last() == Some(&k) || r.thrust == before, "thrust changes only at a think (tick {k})");
    }
    assert_eq!(thinks, [16, 32, 48], "0.5 s of game time between thinks: every 16th tick of 0.033 s");
    // At tick 16 the rock is 0.04 short of the point; it only turns at tick 32, 16 ticks of travel past it.
    let overshoot = turned_at.unwrap();
    assert!(overshoot > 10.0 && overshoot <= 20.0 * 0.528 + 1e-3, "{overshoot}");
}

#[test]
fn crossing_a_point_moves_on_and_a_rock_does_not_need_to_get_within_a_step() {
    let mut r = rock(100.0);
    (r.speed, r.follow) = (10.0, PathFollower::new(vec![Vec3::ZERO, Vec3::X * 100.0, Vec3::X * 200.0], 1, PathMode::ToEnd));
    let mut pos = Vec3::new(130.0, 0.0, 40.0); // 40 off the line, past point 1's line
    think(&mut r, &mut pos);
    assert_eq!(r.follow.next, 2);
    assert!(r.thrust.x > 0.0 && r.thrust.z < 0.0, "now aimed at the next point");
}

#[test]
fn the_follow_modes_at_the_last_point() {
    let path = vec![Vec3::ZERO, Vec3::X * 100.0, Vec3::X * 200.0];
    let past_end = Vec3::new(201.0, 0.0, 0.0);
    // Loop: back to the first point, flying straight there, no jump.
    let mut r = rock(100.0);
    r.follow = PathFollower::new(path.clone(), 2, PathMode::Loop);
    let mut pos = past_end;
    think(&mut r, &mut pos);
    assert_eq!((r.follow.next, pos), (0, past_end));
    assert!(r.thrust.x < -0.99);
    // To end: the last point is never reached; the rock keeps pushing at it, so it ends up hovering around it.
    let mut r = on_path(100.0, 10.0, path, 2, PathMode::ToEnd, Vec3::new(150.0, 0.0, 0.0));
    let mut pos = Vec3::new(150.0, 0.0, 0.0);
    let mut far = 0.0f32;
    for i in 0..600 {
        tick(&mut r, &mut pos);
        assert_eq!(r.follow.next, 2);
        if i > 300 {
            far = far.max((pos - Vec3::X * 200.0).length());
        }
    }
    assert!(far < 1.0, "hovers within a few ticks of travel of the last point: {far}");
}

#[test]
fn mode_3_on_arrival_the_position_is_point_0_and_velocity_is_unchanged() {
    let path = vec![Vec3::new(0.0, 0.0, 5.0), Vec3::X * 100.0, Vec3::X * 200.0];
    let mut r = rock(100.0);
    (r.speed, r.velocity, r.thrust) = (10.0, Vec3::X * 7.0, Vec3::X);
    r.follow = PathFollower::new(path.clone(), 2, PathMode::Teleport);
    let mut pos = Vec3::new(201.0, 0.0, 0.0);
    think(&mut r, &mut pos);
    assert_eq!((pos, r.follow.next, r.velocity, r.thrust), (path[0], 0, Vec3::X * 7.0, Vec3::X), "thrust too is kept until the next think");
}

#[test]
fn a_rock_a_ship_touched_leaves_its_belt_and_keeps_a_quarter_of_the_centre_distance_per_second() {
    let mut r = rock(100.0);
    (r.speed, r.velocity, r.follow) = (12.0, Vec3::X * 12.0, PathFollower::new(vec![Vec3::ZERO, Vec3::X * 500.0], 1, PathMode::ToEnd));
    let mut pos = Vec3::new(20.0, 0.0, 0.0);
    knock_off(&mut r, pos, Vec3::ZERO);
    assert!(r.follow.path.is_empty());
    assert!((r.velocity - Vec3::X * 5.0).length() < 1e-5 && (r.speed - 5.0).abs() < 1e-5);
    for _ in 0..90 {
        tick(&mut r, &mut pos);
        assert!((r.velocity - Vec3::X * 5.0).length() < 1e-4, "not slowed: {:?}", r.velocity);
    }
    assert!((pos.x - (20.0 + 5.0 * 3.0)).abs() < 0.2, "{pos}");
    // Centre distance 8 on a diagonal: a quarter of the offset vector.
    knock_off(&mut r, Vec3::new(0.0, 6.0, 8.0), Vec3::ZERO);
    assert!((r.velocity - Vec3::new(0.0, 1.5, 2.0)).length() < 1e-5);
}

fn belt_app() -> App {
    let mut app = App::new();
    app.init_resource::<Time>().insert_resource(SimRng::new(1)).init_resource::<crate::scenario::Difficulty>().add_message::<AsteroidSetup>().add_systems(Update, asteroid_motion);
    app
}

fn step(app: &mut App) {
    app.world_mut().resource_mut::<Time>().advance_by(std::time::Duration::from_secs_f32(crate::gametime::TICK_SECS));
    app.update();
}

#[test]
fn the_belt_system_runs_physics_then_the_controller_on_its_think_clock() {
    let mut app = belt_app();
    let mut r = rock(100.0);
    (r.speed, r.follow) = (10.0, PathFollower::new(vec![Vec3::X * 1000.0, Vec3::X * 2000.0], 0, PathMode::ToEnd));
    let first = app.world_mut().spawn((r, Transform::default())).id();
    let mut r = rock(100.0);
    (r.speed, r.follow) = (10.0, PathFollower::new(vec![Vec3::X * 1000.0, Vec3::X * 2000.0], 0, PathMode::ToEnd));
    let fifth = app.world_mut().spawn((r, Transform::default(), crate::scenario::SpawnIndex(4))).id();
    let thrust = |app: &App, e: Entity| app.world().get::<Asteroid>(e).unwrap().thrust;
    // The clocks start on the first tick; rock 0 thinks 16 ticks later, rock 4 another 0.2 s (6 ticks) after that.
    for _ in 0..16 {
        step(&mut app);
    }
    assert_eq!(thrust(&app, first), Vec3::ZERO);
    step(&mut app);
    assert_eq!(thrust(&app, first), Vec3::X);
    assert_eq!(app.world().get::<Asteroid>(first).unwrap().velocity, Vec3::ZERO, "the think comes after this tick's physics");
    assert_eq!(thrust(&app, fifth), Vec3::ZERO);
    step(&mut app);
    let v = app.world().get::<Asteroid>(first).unwrap().velocity;
    assert!((v - Vec3::X * 100.0 * crate::gametime::TICK_SECS).length() < 1e-4, "{v}");
    for _ in 0..4 {
        step(&mut app);
    }
    assert_eq!(thrust(&app, fifth), Vec3::ZERO);
    step(&mut app);
    assert_eq!(thrust(&app, fifth), Vec3::X);
}

#[test]
fn belt_setup_draws_speed_tumble_direction_axis_per_rock_in_group_order() {
    let mut app = belt_app();
    let a = app.world_mut().spawn((rock(100.0), Transform::default(), crate::scenario::SpawnIndex(1))).id();
    let b = app.world_mut().spawn((rock(100.0), Transform::from_xyz(5.0, 0.0, 0.0), crate::scenario::SpawnIndex(0))).id();
    let mut want = SimRng::new(1);
    app.world_mut().write_message(AsteroidSetup {
        units: vec![a, b],
        draw: Some(BeltDraw { speed: [2.0, 20.0], tumble: [0.5, 0.9] }),
        path: vec![],
        closest: false,
        mode: PathMode::ToEnd,
    });
    app.update();
    // Rock b was created first, so it draws first.
    for e in [b, a] {
        let speed = want.range(2.0, 20.0);
        let tumble = want.range(0.5, 0.9);
        let velocity = want.direction() * speed;
        let axis = want.direction();
        let r = app.world().get::<Asteroid>(e).unwrap();
        assert_eq!((r.speed, r.tumble), (speed, tumble));
        assert!(r.velocity.distance(velocity) < 1e-5 && r.axis.distance(axis) < 1e-6, "{r:?}", r = (r.velocity, r.axis));
    }
}

#[test]
fn belt_setup_gives_each_rock_its_own_path_and_the_start_point() {
    let mut app = belt_app();
    // A belt heading east (bearing 90); a 5 to starboard and 2 up, b 5 to port.
    let path = vec![Vec3::ZERO, Vec3::X * 100.0, Vec3::X * 200.0, Vec3::X * 300.0];
    let (at_a, at_b) = (Vec3::new(130.0, 2.0, 5.0), Vec3::new(10.0, 0.0, -5.0));
    let a = app.world_mut().spawn((rock(100.0), Transform::from_translation(at_a))).id();
    let b = app.world_mut().spawn((rock(100.0), Transform::from_translation(at_b))).id();
    app.world_mut().write_message(AsteroidSetup {
        units: vec![a, b],
        draw: Some(BeltDraw { speed: [0.0, 0.0], tumble: [0.0, 0.0] }),
        path: path.clone(),
        closest: true,
        mode: PathMode::Teleport,
    });
    app.update();
    for (e, at) in [(a, at_a), (b, at_b)] {
        let f = &app.world().get::<Asteroid>(e).unwrap().follow;
        assert_eq!(f.path, crate::waypoints::offset_path(&path, at));
        assert!((f.path[1] - Vec3::new(100.0, at.y, at.z)).length() < 1e-4, "each keeps its own side and height: {:?}", f.path);
        assert_eq!(f.mode, PathMode::Teleport);
    }
    // Each rock starts at the nearest point ahead of it toward the end: a (130 along) at point 2, b (10 along) at point 1.
    assert_eq!(app.world().get::<Asteroid>(a).unwrap().follow.next, 2);
    assert_eq!(app.world().get::<Asteroid>(b).unwrap().follow.next, 1);
}

/// #951: `Group to follow path` reaches rocks on their own path controller, with its follow mode, and draws nothing: the rocks keep
/// their speed, tumble and velocity.
#[test]
fn follow_path_gives_rocks_the_path_alone() {
    let mut app = belt_app();
    let mut r = rock(100.0);
    (r.speed, r.tumble, r.velocity) = (7.0, 0.3, Vec3::X * 7.0);
    let e = app.world_mut().spawn((r, Transform::default())).id();
    let path = vec![Vec3::ZERO, Vec3::X * 100.0];
    app.world_mut().write_message(AsteroidSetup { units: vec![e], draw: None, path: path.clone(), closest: false, mode: PathMode::Loop });
    app.update();
    let r = app.world().get::<Asteroid>(e).unwrap();
    assert_eq!((r.follow.path.as_slice(), r.follow.mode), (path.as_slice(), PathMode::Loop));
    assert_eq!((r.speed, r.tumble, r.velocity), (7.0, 0.3, Vec3::X * 7.0));
}

#[test]
fn rock_with_10_hit_points_rolls_4_and_6_destroyed_on_the_second_hit_only() {
    let mut r = rock(100.0);
    r.hp = 10.0;
    assert!(!r.damage(4.0));
    assert_eq!(r.hp, 6.0);
    assert!(r.damage(6.0), "the positive to non-positive change");
    assert!(!r.damage(6.0), "a dead rock is not destroyed again");
}

#[test]
fn a_shell_ricochets_off_a_rock_only_when_gun_factor_minus_100_plus_angle_beats_the_roll() {
    use super::super::shells::{ROCK, ricochet_chance};
    // Retail guns: factor + angle never above 100, so never.
    assert_eq!(ricochet_chance(40.0, ROCK, 60.0), 0.0);
    assert_eq!(ricochet_chance(100.0, ROCK, 0.0), 0.0);
    assert!((ricochet_chance(120.0, ROCK, 30.0) - 0.5).abs() < 1e-6);
}

#[test]
#[ignore = "needs imported assets"]
fn asteroid_setup_replaces_contact_drift_without_erasing_it_each_tick() {
    let mut app = App::new();
    app.init_resource::<Time>()
        .init_resource::<AsteroidDefs>()
        .insert_resource(SimRng::new(123))
        .init_resource::<crate::scenario::Difficulty>()
        .add_message::<AsteroidSetup>()
        .add_systems(Update, asteroid_motion);
    let rock = Asteroid::new("Asteroid_Small", "rocks", app.world().resource::<AsteroidDefs>()).unwrap();
    let e = app.world_mut().spawn((rock, Transform::default())).id();
    app.world_mut().get_mut::<crate::collision::Drift>(e).unwrap().0 = Vec3::X * 6.0;
    app.update();
    assert_eq!(app.world().get::<crate::collision::Drift>(e).unwrap().0, Vec3::X * 6.0);
    app.world_mut().write_message(AsteroidSetup {
        units: vec![e],
        draw: Some(BeltDraw { speed: [0.0, 0.0], tumble: [0.0, 0.0] }),
        path: vec![],
        closest: false,
        mode: PathMode::ToEnd,
    });
    app.update();
    assert_eq!(app.world().get::<crate::collision::Drift>(e).unwrap().0, Vec3::ZERO);
}

#[test]
#[ignore = "needs imported assets"]
fn asteroid_breakup_is_once_only_recursive_and_cleans_target() {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, AssetPlugin::default()))
        .init_asset::<WorldAsset>()
        .init_resource::<AsteroidDefs>()
        .init_resource::<crate::collision::Shapes>()
        .init_resource::<FxLib>()
        .init_resource::<crate::combat::ArmedBank>()
        .insert_resource(SimRng::new(123))
        .init_resource::<crate::scenario::Difficulty>()
        .add_message::<Destroyed>()
        .add_message::<Detonate>()
        .add_message::<Shoot>()
        .add_message::<crate::combat::Tethered>()
        .add_message::<Strike>()
        .add_message::<Sfx>()
        .add_systems(Update, (crate::tick_start, asteroid_deaths).chain());
    let shooter = app.world_mut().spawn(crate::commands::Commander::default()).id();
    let rock = Asteroid::new("Asteroid_Large", "Asteroid Belt", app.world().resource::<AsteroidDefs>()).unwrap();
    let parent = app.world_mut().spawn((rock, Transform::default())).id();
    app.world_mut().get_mut::<crate::collision::Drift>(parent).unwrap().0 = Vec3::X * 6.0;
    crate::testutil::set_command_target(app.world_mut(), Some(parent));
    let mut rock = app.world_mut().get_mut::<Asteroid>(parent).unwrap();
    assert!(!rock.damage(49.0));
    assert!(rock.damage(1.0));
    assert!(!rock.damage(1000.0), "multiple shells must not repeat death");
    app.world_mut().write_message(Destroyed { by: shooter, victim: parent, side: None });
    app.update();
    app.update(); // removal is applied at the start of the next tick
    assert!(app.world().get_entity(parent).is_err());
    assert_eq!(crate::testutil::command_target(app.world_mut()), None);
    let children: Vec<_> = app
        .world_mut()
        .query::<(Entity, &Asteroid, &Transform)>()
        .iter(app.world())
        .map(|(e, a, t)| {
            assert_eq!((a.kind.as_str(), a.group.as_str(), a.hp), ("Asteroid_Med", "Asteroid Belt", 30.0));
            assert!((0.8..=0.8 + 2.2 / 3.0).contains(&(a.velocity - Vec3::X * 6.0).length()), "fragments inherit the parent's contact velocity");
            assert!((0.0..=std::f32::consts::FRAC_PI_2).contains(&a.tumble));
            assert!((t.translation.length() - 6.6).abs() < 1e-4);
            assert!(app.world().get::<crate::collision::Obstacle>(e).is_some());
            e
        })
        .collect();
    assert_eq!(children.len(), 2);
    assert_eq!(app.world_mut().query::<&fx::Fx>().iter(app.world()).count(), 1);
    app.update();
    assert_eq!(app.world_mut().query::<&Asteroid>().iter(app.world()).count(), 2);
    for child in children {
        assert!(app.world_mut().get_mut::<Asteroid>(child).unwrap().damage(30.0));
        app.world_mut().write_message(Destroyed { by: shooter, victim: child, side: None });
    }
    app.update();
    app.update(); // the dead mediums are destroyed at the start of this tick
    let small: Vec<_> = app
        .world_mut()
        .query::<(Entity, &Asteroid)>()
        .iter(app.world())
        .map(|(e, a)| {
            assert_eq!(a.hp, 10.0);
            e
        })
        .collect();
    assert_eq!(small.len(), 6);
    for child in small {
        assert!(app.world_mut().get_mut::<Asteroid>(child).unwrap().damage(10.0));
        app.world_mut().write_message(Destroyed { by: shooter, victim: child, side: None });
    }
    app.update();
    app.update();
    assert_eq!(app.world_mut().query::<&Asteroid>().iter(app.world()).count(), 0);
    assert_eq!(app.world_mut().query::<&crate::collision::Obstacle>().iter(app.world()).count(), 0);
}
