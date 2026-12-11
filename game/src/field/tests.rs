use super::*;
use crate::TICK_SECS as TICK;
use crate::combat::Library;
use crate::{Side, collision::Drift};

/// A Cutter-sized hull at the hole cap (bow 6.5, Mass 4000: hull term 0.0005), its box 4 wide and 12 long, hull rate 1.862.
fn hull() -> crate::data::Class {
    crate::data::Class {
        bow: 6.5,
        collision_bounds: [Vec3::new(-2.0, -1.0, -6.0), Vec3::new(2.0, 1.0, 6.0)],
        phys: crate::data::Physics { mass: 4000.0, thrust: 1862.0 * 4.0, max_speed: 1.0, rot_friction: 1.0, max_ang_acc: 0.2 },
        ..crate::fixed_tests::synthetic_class()
    }
}

/// A torpedo (Mass 50, thrust 500, top speed 20: rate 0.5) and a mine.
fn bullets() -> std::collections::HashMap<String, crate::data::BulletDef> {
    let base = |extra: serde_json::Value| {
        let mut v = serde_json::json!({"lifetime": 100.0, "hitpoints": 20.0, "impact_vol": 1.0, "impact_max": 100.0, "impact_snd": {}, "damage": {}});
        v.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        crate::data::bullet_def(&v)
    };
    let physics = serde_json::json!({"physics": {"Mass": 50.0, "MaxThrust": 500.0, "MaxSpeed": 20.0, "RotationalFriction": 1.0, "MaxAngularAcceleration": 1.0}});
    [
        ("Bullet_Torpedo".to_string(), crate::data::BulletDef { torpedo: true, ..base(physics) }),
        ("Bullet_StarMine_Med".to_string(), base(serde_json::json!({"kind": "Mine", "mine": {"sight": 50.0, "speed": 20.0}}))),
    ]
    .into()
}

fn app_with(class: crate::data::Class) -> App {
    let mut app = App::new();
    app.init_resource::<Time>()
        .add_message::<Destroyed>()
        .insert_resource(Library { classes: vec![class], guns: default(), bullets: bullets(), names: default(), clips: default() })
        .add_systems(Update, (forces, integrate).chain());
    app
}

fn tick(app: &mut App) {
    app.world_mut().resource_mut::<Time>().advance_by(std::time::Duration::from_secs_f32(TICK));
    app.update();
}

fn ship(app: &mut App, at: Vec3) -> Entity {
    let health = Health::new(&app.world().resource::<Library>().classes[0]);
    app.world_mut().spawn((Ship { heading: 0.0, ..Ship::new(0, Side::Player) }, health, Transform::from_translation(at), Drift::default())).id()
}

fn rock(app: &mut App, at: Vec3, mass: f32) -> Entity {
    let rock = Asteroid {
        kind: "x".into(),
        group: String::new(),
        id: -1,
        radius: 5.0,
        mass,
        hp: 500.0,
        velocity: Vec3::ZERO,
        speed: 0.0,
        acceleration: 0.0,
        thrust: Vec3::ZERO,
        axis: Vec3::X,
        tumble: 0.0,
        path: vec![],
        next: 0,
        mode: default(),
        forward: true,
    };
    app.world_mut().spawn((rock, Transform::from_translation(at))).id()
}

fn shell(app: &mut App, bullet: &str, at: Vec3) -> Entity {
    let s = crate::combat::tests::test_shell(app.world().resource::<Library>(), bullet, Entity::PLACEHOLDER);
    app.world_mut().spawn((s, Transform::from_translation(at))).id()
}

fn field(app: &App, e: Entity) -> FieldVelocity {
    *app.world().get::<FieldVelocity>(e).unwrap()
}
fn pos(app: &App, e: Entity) -> Vec3 {
    app.world().get::<Transform>(e).unwrap().translation
}

#[test]
fn a_hole_of_radius_100_pulls_0_4_m_at_90_full_at_60_and_30_and_kills_at_20_that_tick() {
    let m = 9000.0;
    let pull = Pull { magnitude: m, radius: 100.0 };
    assert!((pull.force(90.0) - 0.4 * m).abs() < 1e-2);
    assert_eq!((pull.force(60.0), pull.force(30.0)), (m, m), "full inside 0.75 R, still outside R/4 = 25 at 30");
    assert_eq!((pull.force(100.0), pull.force(140.0)), (0.0, 0.0), "nothing at or beyond R");
    assert!(pull.at(Vec3::ZERO, Vec3::new(30.0, 0.0, 0.0)).is_some() && pull.at(Vec3::ZERO, Vec3::new(20.0, 0.0, 0.0)).is_none());
    let mut app = app_with(hull());
    app.world_mut().spawn((Transform::default(), pull));
    let doomed = ship(&mut app, Vec3::new(20.0, 0.0, 0.0));
    let outside = ship(&mut app, Vec3::new(30.0, 0.0, 0.0));
    tick(&mut app);
    assert_eq!(app.world().get::<Health>(doomed).unwrap().core, 0.0, "no delay: the first tick inside R/4 kills");
    assert!(app.world().get::<Swallowed>(doomed).is_some(), "the hole's kill credits nobody");
    assert!(app.world().get::<Health>(outside).unwrap().core > 0.0 && pos(&app, outside).x < 30.0, "pulled, alive");
}

#[test]
fn a_sinking_hull_stays_pulled_and_a_hidden_ship_is_skipped() {
    // A sinking hull stays in the field until it is removed; a hidden ship is skipped.
    let mut app = app_with(hull());
    app.world_mut().spawn((Transform::default(), Pull { magnitude: 9000.0, radius: 100.0 }));
    let sinking = ship(&mut app, Vec3::new(60.0, 0.0, 0.0));
    app.world_mut().get_mut::<Health>(sinking).unwrap().destroyed = true;
    let hidden = ship(&mut app, Vec3::new(0.0, 0.0, 60.0));
    app.world_mut().get_mut::<crate::campaign::MissionShip>(hidden).unwrap().visible = false;
    tick(&mut app);
    assert!(pos(&app, sinking).x < 60.0, "a sinking hull is still pulled");
    assert!(app.world().get::<Swallowed>(sinking).is_none());
    assert_eq!(pos(&app, hidden), Vec3::new(0.0, 0.0, 60.0), "a hidden ship is not");
    // A hull gunfire sank that drifts into the core is not swallowed after the fact (its destruction began once).
    app.world_mut().get_mut::<Transform>(sinking).unwrap().translation = Vec3::new(10.0, 0.0, 0.0);
    tick(&mut app);
    assert!(app.world().get::<Swallowed>(sinking).is_none());
}

#[test]
fn a_not_movable_ship_in_the_core_still_dies() {
    let mut app = app_with(hull());
    app.world_mut().spawn((Transform::default(), Pull { magnitude: 9000.0, radius: 100.0 }));
    let pinned = ship(&mut app, Vec3::new(0.0, 0.0, 20.0));
    app.world_mut().entity_mut(pinned).insert(Pinned);
    tick(&mut app);
    assert_eq!(app.world().get::<Health>(pinned).unwrap().core, 0.0);
}

#[test]
fn a_not_movable_ship_outside_the_core_does_not_move_but_is_still_pulled_afterwards_when_released() {
    let mut app = app_with(hull());
    // 0.0005 x 25000 = 12.5 units/s²: over the 3.0 snap line, so the pinned hull stores a velocity.
    app.world_mut().spawn((Transform::default(), Pull { magnitude: 25000.0, radius: 100.0 }));
    let at = Vec3::new(60.0, 0.0, 0.0);
    let pinned = ship(&mut app, at);
    app.world_mut().entity_mut(pinned).insert(Pinned);
    for _ in 0..150 {
        tick(&mut app);
    }
    assert_eq!(pos(&app, pinned), at, "its position writes are dropped");
    let stored = field(&app, pinned).velocity.length();
    assert!((stored - 12.5 / 1.862).abs() < 0.1, "it gathers the pull's field velocity all the same: {stored}");
    app.world_mut().entity_mut(pinned).remove::<Pinned>();
    tick(&mut app);
    assert!(at.x - pos(&app, pinned).x > stored * TICK * 0.9, "freed, the stored velocity carries it off at once");
}

#[test]
fn a_pinned_ship_under_the_snap_line_stores_nothing() {
    // 9000 x 0.0005 = 4.5 x hull term below 1: a Mass 40000 hull gets about 1 units/s², snapped to 0 every tick.
    let mut app = app_with(crate::data::Class { bow: 14.0, phys: crate::data::Physics { mass: 40000.0, ..hull().phys }, ..hull() });
    app.world_mut().spawn((Transform::default(), Pull { magnitude: 9000.0, radius: 100.0 }));
    let pinned = ship(&mut app, Vec3::new(60.0, 0.0, 0.0));
    app.world_mut().entity_mut(pinned).insert(Pinned);
    tick(&mut app);
    assert_eq!(field(&app, pinned), FieldVelocity::default());
}

#[test]
fn a_rock_in_the_core_is_destroyed_on_the_first_tick_a_torpedo_in_the_core_survives_a_mine_is_untouched() {
    let mut app = app_with(hull());
    let hole = app.world_mut().spawn((Transform::default(), Pull { magnitude: 25000.0, radius: 100.0 })).id();
    let r = rock(&mut app, Vec3::new(10.0, 0.0, 0.0), 20000.0);
    let torpedo = shell(&mut app, "Bullet_Torpedo", Vec3::new(0.0, 0.0, 10.0));
    let mine = shell(&mut app, "Bullet_StarMine_Med", Vec3::new(-60.0, 0.0, 0.0));
    let pulled_rock = rock(&mut app, Vec3::new(0.0, 0.0, -60.0), 10000.0);
    tick(&mut app);
    assert_eq!(app.world().get::<Asteroid>(r).unwrap().hp, 0.0, "the core takes all its hit points");
    let destroyed: Vec<_> = app.world_mut().resource_mut::<Messages<Destroyed>>().drain().map(|d| (d.by, d.victim)).collect();
    assert_eq!(destroyed, vec![(hole, r)], "destroyed by the hole, which has no owner to credit");
    assert!(app.world().get_entity(torpedo).is_ok() && field(&app, torpedo) == FieldVelocity::default(), "no pull, no harm in the core");
    assert_eq!((pos(&app, mine), field(&app, mine)), (Vec3::new(-60.0, 0.0, 0.0), FieldVelocity::default()), "mines are in no field");
    assert!(pos(&app, pulled_rock).z > -60.0, "a rock outside the core is pulled");
}

#[test]
fn a_rock_and_a_torpedo_take_their_own_response() {
    // Only the forces: the gathered accelerations, before the step uses them up.
    let mut app = App::new();
    app.init_resource::<Time>()
        .add_message::<Destroyed>()
        .insert_resource(Library { classes: vec![hull()], guns: default(), bullets: bullets(), names: default(), clips: default() })
        .add_systems(Update, forces);
    app.world_mut().spawn((Transform::default(), Pull { magnitude: 25000.0, radius: 100.0 }));
    let r = rock(&mut app, Vec3::new(60.0, 0.0, 0.0), 20000.0);
    let torpedo = shell(&mut app, "Bullet_Torpedo", Vec3::new(0.0, 0.0, 60.0));
    app.update();
    assert!((field(&app, r).accel.length() - 25000.0 * 0.1 / 20000.0).abs() < 1e-4, "rock: |F| x 0.1 / mass");
    assert!((field(&app, torpedo).accel.length() - 25000.0 * 0.6 / 50.0).abs() < 1e-2, "torpedo: |F| x 0.6 / mass");
}

#[test]
fn a_current_with_a_bend_gives_the_weighted_sum_not_the_nearest_segments_direction() {
    // A right-angle bend at the origin: in along -z (game north), out along +x. An object at (20, 0, 10) is 10 from the first
    // segment and 20 from the second.
    let current = Current::new(vec![Vec3::new(0.0, 0.0, 100.0), Vec3::ZERO, Vec3::new(100.0, 0.0, 0.0)]);
    let p = Vec3::new(20.0, 0.0, 10.0);
    let first = Vec3::new(0.0, 0.0, -100.0) * (1.0 - 20.0 / 60.0);
    let second = Vec3::new(100.0, 0.0, 0.0) * (1.0 - 10.0 / 60.0);
    assert!((current.flow(p) - (first + second)).length() < 1e-3, "{}", current.flow(p));
    let (unit, magnitude) = current.push(p).unwrap();
    assert!((unit - (first + second).normalize()).length() < 1e-5 && magnitude == 25000.0, "normalised, full magnitude");
    assert!(unit.x > 0.0 && unit.z < 0.0, "between the two legs, not along the nearer one");
}

#[test]
fn an_object_59_from_a_segment_gets_weight_1_60_of_full() {
    let current = Current::new(vec![Vec3::ZERO, Vec3::new(0.0, 0.0, -120.0)]);
    let flow = current.flow(Vec3::new(59.0, 0.0, -60.0));
    assert!((flow - Vec3::new(0.0, 0.0, -120.0) / 60.0).length() < 1e-3, "{flow}");
    assert_eq!(current.force(Vec3::new(59.0, 0.0, -60.0)), Vec3::NEG_Z * 25000.0, "the sum is normalised: still the full force");
    assert_eq!(current.push(Vec3::new(60.0, 0.0, -60.0)), None, "nothing at the radius");
}

#[test]
fn ship_acceleration_from_a_current_of_force_25000_is_25000_times_the_hull_term() {
    for (bow, mass) in [(6.5, 4000.0), (8.5, 20000.0), (14.0, 40000.0)] {
        let class = crate::data::Class { bow, phys: crate::data::Physics { mass, ..hull().phys }, ..hull() };
        let mut app = App::new();
        app.init_resource::<Time>()
            .add_message::<Destroyed>()
            .insert_resource(Library { classes: vec![class], guns: default(), bullets: default(), names: default(), clips: default() })
            .add_systems(Update, forces);
        app.world_mut().spawn(Current::new(vec![Vec3::new(-500.0, 0.0, 0.0), Vec3::new(500.0, 0.0, 0.0)]));
        let s = ship(&mut app, Vec3::new(0.0, 0.0, 30.0));
        app.update();
        let want = 25000.0 * (0.31546 * bow / mass).min(0.0005);
        let got = field(&app, s).accel;
        assert!((got - Vec3::X * want).length() < 1e-4, "bow {bow} mass {mass}: {got} vs {want}");
    }
}

#[test]
fn the_currents_yaw_push_turns_the_bow_toward_the_push() {
    // Heading north (Bevy -z); the push 45° to starboard: 0.1 x 25000 x cos 45° along it, 10 ahead, sin 45° of it a torque.
    let class = hull();
    let forward = Vec3::NEG_Z;
    let unit = Vec3::new(1.0, 0.0, -1.0).normalize();
    let inertia = class.phys.mass * (4.0 * 4.0 + 12.0 * 12.0) / 12.0;
    let want = -(10.0 * 2500.0 * 0.5) / inertia; // negative: the heading turns to starboard
    assert!((current_yaw(&class, forward, unit, 25000.0) - want).abs() < 1e-4, "{}", current_yaw(&class, forward, unit, 25000.0));
    assert!(current_yaw(&class, forward, Vec3::X, 25000.0).abs() < 1e-6, "a push square to the hull: |cos| = 0");
    assert_eq!(current_yaw(&class, forward, Vec3::NEG_Z, 25000.0), 0.0, "a push along the hull: no lever");
    // The same limit as ship contacts: a light hull turns at most 60 rad/s² a tick.
    let feather = crate::data::Class { phys: crate::data::Physics { mass: 1.0, ..class.phys }, ..class };
    assert_eq!(current_yaw(&feather, forward, unit, 25000.0), -60.0);
    // In the battle: the ship turns, and a ship heading with the stream does not.
    let mut app = app_with(hull());
    app.world_mut().spawn(Current::new(vec![Vec3::new(0.0, 0.0, 500.0), Vec3::new(0.0, 0.0, -500.0)]));
    let along = ship(&mut app, Vec3::ZERO);
    let across = ship(&mut app, Vec3::new(10.0, 0.0, 0.0));
    app.world_mut().get_mut::<Ship>(across).unwrap().heading = -std::f32::consts::FRAC_PI_4;
    tick(&mut app);
    assert_eq!(app.world().get::<Ship>(along).unwrap().ang_vel, 0.0);
    assert!(app.world().get::<Ship>(across).unwrap().ang_vel > 0.0, "heading north-east, the bow turns back toward north");
}

#[test]
fn a_well_at_s_0_25_pulls_with_10000_and_at_s_0_75_the_same() {
    // s = (R - d) / R: 0.25 at d = 30, 0.75 at d = 10; f(s) = 4 s² below 0.5, 4 (1 - s)² from 0.5: 0.25 either way.
    let w = GravWell::new(40.0, 40000.0, 17.0);
    assert!((w.force(30.0) - 10000.0).abs() < 1e-2 && (w.force(10.0) - 10000.0).abs() < 1e-2);
}

#[test]
fn a_rock_30_units_from_the_centre_of_a_well_is_pulled_with_response_0_1_a_mine_is_not() {
    let mut app = App::new();
    app.init_resource::<Time>()
        .add_message::<Destroyed>()
        .insert_resource(Library { classes: vec![hull()], guns: default(), bullets: bullets(), names: default(), clips: default() })
        .add_systems(Update, forces);
    app.world_mut().spawn((Transform::default(), GravWell::new(40.0, 40000.0, 17.0)));
    let r = rock(&mut app, Vec3::new(30.0, 5.0, 0.0), 10000.0);
    let mine = shell(&mut app, "Bullet_StarMine_Med", Vec3::new(-30.0, 0.0, 0.0));
    let torpedo = shell(&mut app, "Bullet_Torpedo", Vec3::new(0.0, 0.0, 30.0));
    let s = ship(&mut app, Vec3::new(0.0, 0.0, -30.0));
    app.update();
    assert!((field(&app, r).accel - Vec3::NEG_X * 10000.0 * 0.1 / 10000.0).length() < 1e-5, "flat, toward the centre: {}", field(&app, r).accel);
    assert_eq!(field(&app, mine), FieldVelocity::default());
    assert!((field(&app, torpedo).accel - Vec3::NEG_Z * 10000.0 * 0.6 / 50.0).length() < 1e-3);
    assert!((field(&app, s).accel - Vec3::Z * 10000.0 * 0.0005).length() < 1e-4, "the ship's hull term");
}

#[test]
fn the_field_velocity_creeps_under_the_snap_and_falls_at_the_drag_rate_above_it() {
    // Under 0.1 units/s after one tick: snapped, the object creeps one tick's worth of acceleration.
    let mut f = FieldVelocity::default();
    f.push(Vec3::X * 2.0, 1.0);
    assert!((f.step(1.0, TICK).x - 2.0 * TICK * TICK).abs() < 1e-7);
    assert_eq!(f.velocity, Vec3::ZERO);
    // The vertical part of a force is lost.
    f.push(Vec3::new(0.0, 100.0, 0.0), 1.0);
    assert_eq!(f.accel, Vec3::ZERO);
    // Over it: a -= k v; v += dt a, settling at a / k.
    for _ in 0..3000 {
        f.push(Vec3::X * 10.0, 1.0);
        f.step(2.0, TICK);
    }
    assert!((f.velocity.x - 5.0).abs() < 1e-3, "{}", f.velocity);
}

#[test]
fn the_centre_destroys_a_ship_and_the_summary_credits_nobody() {
    use crate::combat::Hit;
    let mut app = App::new();
    app.add_message::<Hit>()
        .add_message::<Destroyed>()
        .add_message::<crate::lifeboats::PickedUp>()
        .add_message::<crate::boarding::Captured>()
        .init_resource::<Time>()
        .insert_resource(Library { classes: vec![hull()], guns: default(), bullets: default(), names: default(), clips: default() })
        .init_resource::<crate::stats::GameStats>()
        .add_systems(Update, ((forces, integrate).chain(), crate::stats::collect).chain());
    app.world_mut().spawn((Transform::default(), Pull { magnitude: 9000.0, radius: 145.0 }));
    let gunner = ship(&mut app, Vec3::new(300.0, 0.0, 0.0));
    app.world_mut().get_mut::<Ship>(gunner).unwrap().side = Side::Enemy;
    let victim = ship(&mut app, Vec3::new(100.0, 0.0, 0.0));
    tick(&mut app); // stats registers both hulls
    app.world_mut().write_message(Hit { shooter: gunner, victim });
    app.world_mut().get_mut::<Transform>(victim).unwrap().translation = Vec3::new(30.0, 0.0, 0.0);
    tick(&mut app);
    assert_eq!(app.world().get::<Health>(victim).unwrap().core, 0.0);
    assert!(app.world().get::<Swallowed>(victim).is_some());
    assert_eq!(pos(&app, gunner), Vec3::new(300.0, 0.0, 0.0), "outside the radius nothing moves");
    // combat::deaths would set `destroyed`; the summary then shows the loss but no kill
    app.world_mut().get_mut::<Health>(victim).unwrap().destroyed = true;
    tick(&mut app);
    let stats = app.world().resource::<crate::stats::GameStats>();
    assert_eq!((stats.players["Your fleet"].end, stats.players["Enemy fleet"].sunk), (0, 0));
}

#[test]
fn a_pinned_ship_in_a_current_builds_up_no_turn_and_a_hidden_rock_is_left_alone() {
    let mut app = app_with(hull());
    app.world_mut().spawn(Current::new(vec![Vec3::new(0.0, 0.0, 500.0), Vec3::new(0.0, 0.0, -500.0)]));
    app.world_mut().spawn((Transform::from_xyz(200.0, 0.0, 0.0), Pull { magnitude: 25000.0, radius: 100.0 }));
    let pinned = ship(&mut app, Vec3::ZERO);
    app.world_mut().get_mut::<Ship>(pinned).unwrap().heading = -std::f32::consts::FRAC_PI_4;
    app.world_mut().entity_mut(pinned).insert(Pinned);
    let hidden = rock(&mut app, Vec3::new(210.0, 0.0, 0.0), 10000.0);
    app.world_mut().entity_mut(hidden).insert(Visibility::Hidden);
    for _ in 0..30 {
        tick(&mut app);
    }
    assert_eq!(app.world().get::<Ship>(pinned).unwrap().ang_vel, 0.0, "the helm does not steer it, so no turn rate builds up");
    assert_eq!(app.world().get::<Asteroid>(hidden).unwrap().hp, 500.0, "a hidden rock in the core is not broken");
    assert_eq!(pos(&app, hidden), Vec3::new(210.0, 0.0, 0.0));
}

#[test]
fn a_rock_that_passes_the_snap_slows_down_again() {
    // A light (modded) rock in a well: 40000 x 0.1 / 1000 = 4 units/s², over the snap; once the well is gone it comes to rest.
    let mut f = FieldVelocity::default();
    for _ in 0..30 {
        f.push(Vec3::X * 40000.0, ROCK_RESPONSE / 1000.0);
        f.step(ROCK_RATE, TICK);
    }
    assert!(f.velocity.x > SNAP);
    for _ in 0..300 {
        f.step(ROCK_RATE, TICK);
    }
    assert_eq!(f.velocity, Vec3::ZERO);
}
