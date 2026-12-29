use super::*;

/// `owner`: the ship's owner, whose fleet it is in (a test's own numbering).
fn sensor_object(position: Vec3, radius: f32, owner: u8, sight: f32) -> SensorObject {
    SensorObject {
        at: position,
        sphere: (position, radius),
        sight: Some(sight),
        fleet: Some(crate::Side(owner)),
        shown: true,
        cloak: None,
        side: crate::Side(owner),
        scenery: false,
    }
}

/// #954: the interface needs a surface distance strictly below the range; a computer scan takes at most the range.
#[test]
fn the_interface_sight_is_strict_a_scan_takes_the_range_itself_both_by_surface_distance_in_three_dimensions() {
    let (a, b) = (Entity::from_bits(1), Entity::from_bits(2));
    let mut sensors = Sensors { primary: Some(a), ..default() };
    sensors.objects.insert(a, sensor_object(Vec3::ZERO, 10.0, 0, 100.0));
    sensors.objects.insert(b, sensor_object(Vec3::X * 130.0, 20.0, 1, 100.0));
    assert!(!sensors.sees_now(b), "the interface: equal to the range is outside");
    assert!(sensors.in_scan(a, b), "a scan: equal to the range is inside");
    sensors.objects.get_mut(&b).unwrap().sphere.0.x += 1.0;
    assert!(!sensors.in_scan(a, b), "one unit more is out of the scan");
    sensors.objects.get_mut(&b).unwrap().sphere.0.x -= 2.0;
    assert!(sensors.sees_now(b), "one unit less is seen");
    sensors.objects.get_mut(&b).unwrap().sphere = (Vec3::X * 150.0, 40.0);
    assert!(sensors.in_scan(a, b), "a larger body is reached from farther (surface, not centre distance)");
    sensors.objects.get_mut(&b).unwrap().sphere.0 = Vec3::Y * 160.0;
    assert!(!sensors.sees_now(b) && !sensors.in_scan(a, b), "altitude counts");
}

/// #954: a fleet mate's sight extends the human's interface, never a computer scan; another owner's ship shares nothing.
#[test]
fn the_humans_fleet_shares_the_interface_sight_a_scan_uses_its_own_range_only() {
    let (a, b, c) = (Entity::from_bits(1), Entity::from_bits(2), Entity::from_bits(3));
    let mut sensors = Sensors { primary: Some(a), ..default() };
    sensors.objects.insert(a, sensor_object(Vec3::ZERO, 0.0, 0, 100.0));
    sensors.objects.insert(b, sensor_object(Vec3::X * 150.0, 0.0, 1, 100.0));
    sensors.objects.insert(c, sensor_object(Vec3::X * 100.0, 0.0, 2, 100.0));
    assert!(!sensors.sees_now(b), "another owner's ship shares no sight");
    sensors.objects.get_mut(&c).unwrap().fleet = Some(crate::Side(0));
    assert!(sensors.sees_now(b), "a fleet mate 50 units nearer shows it");
    assert!(!sensors.in_scan(a, b), "but the captain's own range does not reach it");
    sensors.objects.get_mut(&c).unwrap().shown = false;
    assert!(!sensors.sees_now(b), "a hidden or dead mate shares nothing");
    sensors.objects.get_mut(&c).unwrap().shown = true;
    sensors.objects.get_mut(&b).unwrap().shown = false;
    assert!(!sensors.sees_now(b) && !sensors.in_scan(c, b), "a hidden or dead target is neither seen nor scanned");
}

#[test]
fn a_cloaked_ship_is_seen_and_scanned_only_by_a_side_that_knows_it() {
    let (a, b) = (Entity::from_bits(1), Entity::from_bits(2));
    let mut sensors = Sensors { primary: Some(a), ..default() };
    sensors.objects.insert(a, sensor_object(Vec3::ZERO, 0.0, 0, 100.0));
    sensors.objects.insert(b, sensor_object(Vec3::X * 10.0, 0.0, 1, 100.0));
    sensors.objects.get_mut(&b).unwrap().cloak = Some(vec![]);
    assert!(!sensors.sees_now(b) && !sensors.in_scan(a, b), "no distance reveals an unknown cloaked ship");
    sensors.objects.get_mut(&b).unwrap().cloak = Some(vec![crate::Side(0)]);
    assert!(sensors.sees_now(b) && sensors.in_scan(a, b), "a side that knows it sees it and its captains can pick it");
    sensors.objects.get_mut(&a).unwrap().cloak = Some(vec![]);
    sensors.objects.get_mut(&b).unwrap().fleet = Some(crate::Side(0));
    sensors.objects.get_mut(&b).unwrap().cloak = Some(vec![]);
    assert!(sensors.sees_now(a) && sensors.sees_now(b), "the human's own cloaked ships stay in its view");
    sensors.objects.get_mut(&a).unwrap().cloak = None;
    sensors.objects.get_mut(&b).unwrap().fleet = Some(crate::Side(1));
    sensors.objects.get_mut(&b).unwrap().cloak = None;
    sensors.objects.get_mut(&b).unwrap().shown = false;
    sensors.primary = None;
    assert!(!sensors.sees_now(b), "no primary never reveals a script-hidden object");
    sensors.objects.get_mut(&b).unwrap().shown = true;
    sensors.objects.get_mut(&b).unwrap().sphere.0.x = 5000.0;
    assert!(sensors.sees_now(b), "with no primary ship every object passes");
}

/// #954: islands, bases and asteroids are listed by their surface distance from the camera's focus object, below 500 + 500 x the
/// draw-distance option; with no focus object always.
#[test]
fn an_island_is_listed_by_its_distance_from_the_cameras_focus_and_the_draw_distance() {
    let (a, island) = (Entity::from_bits(1), Entity::from_bits(2));
    let mut sensors = Sensors { primary: Some(a), focus: Some(a), ..default() };
    sensors.objects.insert(a, sensor_object(Vec3::ZERO, 10.0, 0, 100.0));
    sensors.objects.insert(island, SensorObject { sight: None, fleet: None, scenery: true, ..sensor_object(Vec3::X * 960.0, 50.0, 9, 0.0) });
    assert!(sensors.sees_now(island), "900 from the focus ship at the default option 1 (range 1000)");
    sensors.draw_distance = 0.0;
    assert!(!sensors.sees_now(island), "not at option 0 (range 500)");
    sensors.focus = None;
    assert!(sensors.sees_now(island), "with no focus object it is listed");
    sensors.objects.get_mut(&island).unwrap().shown = false;
    assert!(!sensors.sees_now(island), "a rule's hide still removes it");
    assert_eq!((scenery_range(0.0), scenery_range(1.0)), (500.0, 1000.0));
}

#[test]
#[ignore = "needs imported assets"]
fn sensor_snapshot_tracks_ship_spheres_script_changes_and_cleanup() {
    use crate::combat::Health;
    let mut app = App::new();
    let lib = crate::testutil::lib();
    let class = lib.index("Ship_Navy_Cutter");
    let (health, other_health) = (Health::new(&lib.classes[class]), Health::new(&lib.classes[class]));
    let sphere = lib.classes[class].sphere;
    app.insert_resource(lib).init_resource::<Sensors>().add_systems(Update, refresh_sensors);
    let tf = Transform::from_xyz(10.0, 20.0, 30.0).with_rotation(Quat::from_rotation_y(0.8));
    let ship = Ship { heading: 0.8, ..Ship::new(class, crate::Side::Player) };
    let e = app.world_mut().spawn((ship, tf, health, crate::PlayerShip, crate::ship::FleetMember(0), crate::campaign::MissionShip { visible: true, ..default() })).id();
    // Another human's command ship (a match, #744): the view stays the local player's, whichever ship the query meets last.
    let other = app
        .world_mut()
        .spawn((Ship::new(class, crate::Side(1)), Transform::from_xyz(5000.0, 0.0, 0.0), other_health, crate::commands::Commander(crate::commands::PlayerId(1))))
        .id();
    app.update();
    let sensors = app.world().resource::<Sensors>();
    assert_eq!(sensors.primary, Some(e));
    assert_eq!(sensors.objects[&e].sphere, (tf.transform_point(sphere.0), sphere.1));
    let dock = app
        .world_mut()
        .spawn((Transform::from_xyz(100.0, 0.0, 0.0), crate::docking::Dockable::new(vec![crate::docking::DockPoint { pos: Vec3::Z * 3.0, fwd: Vec3::NEG_Z }], true)))
        .id();
    app.update();
    assert_eq!(app.world().resource::<Sensors>().objects[&dock].sphere, (Vec3::X * 100.0, 33.0));
    assert!(app.world().resource::<Sensors>().sees_now(dock), "collider-free mod docks remain reachable");
    app.world_mut().get_mut::<crate::campaign::MissionShip>(e).unwrap().visible = false;
    app.update();
    assert!(!app.world().resource::<Sensors>().player_sees(e, None));
    app.world_mut().despawn(e);
    app.world_mut().despawn(other);
    app.world_mut().despawn(dock);
    app.update();
    assert!(app.world().resource::<Sensors>().objects.is_empty());
    assert!(app.world().resource::<Sensors>().primary.is_none());
}

#[test]
fn current_ribbon_follows_the_path_and_matches_the_push_width() {
    use bevy::mesh::VertexAttributeValues;
    let path = [Vec3::ZERO, Vec3::new(0.0, 8.0, -240.0), Vec3::new(240.0, 8.0, -480.0)];
    let current = Current::new(path.to_vec());
    let mesh = current_mesh(&current.path);
    let Some(VertexAttributeValues::Float32x3(positions)) = mesh.attribute(Mesh::ATTRIBUTE_POSITION) else {
        panic!("ribbon vertices");
    };
    assert_eq!(positions.len(), path.len() * 2);
    assert_eq!(mesh.indices().unwrap().len(), (path.len() - 1) * 6);
    for (p, vertices) in current.path.iter().zip(positions.as_chunks::<2>().0) {
        let (a, b) = (Vec3::from_array(vertices[0]), Vec3::from_array(vertices[1]));
        assert!(((a + b) / 2.0).distance(*p) < 0.001);
        assert!((a.distance(b) - 2.0 * CURRENT_RADIUS).abs() < 0.001);
    }
    assert_eq!(current.force(Vec3::new(0.0, 0.0, -100.0)), Vec3::NEG_Z * CURRENT_FORCE);
    assert_eq!(current.force(Vec3::new(CURRENT_RADIUS + 1.0, 0.0, -100.0)), Vec3::ZERO);
    assert_eq!(Current::new(vec![]).force(Vec3::ZERO), Vec3::ZERO);
    assert_eq!(current_mesh(&[]).count_vertices(), 0);
}
#[test]
#[ignore = "needs imported assets"]
fn mission4_current_pushes_the_way_nelsons_fleet_sails_out() {
    use bevy::mesh::VertexAttributeValues;
    let mission = crate::rules::BattleScript::load_id("mission04");
    let path = |name: &str| -> Vec<Vec3> { mission.data["paths"][name].as_array().unwrap().iter().map(game_to_bevy).collect() };
    let current = Current::new(path("Mucullough path"));
    let route = path("Nelson exit route");
    let inside: Vec<_> = route.windows(2).filter(|w| current.force(w[0]) != Vec3::ZERO).collect();
    assert!(inside.len() >= 3, "the exit route runs inside the current");
    for w in inside {
        assert!(current.force(w[0]).dot(w[1] - w[0]) > 0.0, "the current carries the fleet toward the frontier");
    }
    let mesh = current_mesh(&current.path);
    let Some(VertexAttributeValues::Float32x2(uv)) = mesh.attribute(Mesh::ATTRIBUTE_UV_0) else { panic!("ribbon UVs") };
    assert!(uv.last().unwrap()[1] > uv[0][1], "negative UV scrolling moves the texture downstream, toward the last point");
}

#[test]
fn cloud_blocks_crossing_and_interior_not_exterior_segments() {
    let polygon = crate::rules::Region::from_json(&serde_json::json!([[0, 0], [10, 0], [10, 10], [0, 10]]));
    assert!(crosses(&polygon, Vec2::new(-5.0, 5.0), Vec2::new(15.0, 5.0)));
    assert!(crosses(&polygon, Vec2::new(5.0, 5.0), Vec2::new(15.0, 5.0)));
    assert!(!crosses(&polygon, Vec2::new(3.0, 5.0), Vec2::new(7.0, 5.0)), "same cloud does not obscure its interior");
    assert!(!crosses(&polygon, Vec2::new(-5.0, 15.0), Vec2::new(15.0, 15.0)));
    let concave = crate::rules::Region::from_json(&serde_json::json!([[0, 0], [10, 0], [10, 10], [6, 10], [6, 4], [4, 4], [4, 10], [0, 10]]));
    assert!(crosses(&concave, Vec2::new(2.0, 8.0), Vec2::new(8.0, 8.0)), "same cloud endpoints can cross its boundary");
}
/// The nebulae come from the battle's script, a campaign mission's or a skirmish map's alike (skirmish maps used to have none).
#[test]
fn enabled_nebula_gates_short_sight_and_fleet_members_can_see_around_it() {
    let volumes = serde_json::json!({ "Sensor test": [[0, 0], [10, 0], [10, 10], [0, 10]] });
    let mut env = serde_json::json!({ "nebulae": [{ "Polygon Name": "Sensor test", "Nebula Occlusion On/Off": "TRUE", "Nebula Cloud Effect Name": "Nebula" }] });
    let (a, b, c) = (Entity::from_bits(1), Entity::from_bits(2), Entity::from_bits(3));
    let mut sensors = Sensors { primary: Some(a), ..default() };
    sensors.set_nebulae(&env, &volumes);
    assert!(!sensors.can_see(Vec3::new(-1.0, 0.0, -5.0), Vec3::new(1.0, 0.0, -5.0)), "no invented 40-unit bypass");
    assert!(sensors.can_see(Vec3::new(2.0, 0.0, -5.0), Vec3::new(8.0, 0.0, -5.0)));
    assert_eq!(sensors.hazards_at(Vec3::new(5.0, 0.0, -5.0)).collect::<Vec<_>>(), ["nebula"]);
    assert_eq!(sensors.hazards_at(Vec3::new(15.0, 0.0, -5.0)).count(), 0);
    sensors.objects.insert(a, sensor_object(Vec3::new(-5.0, 0.0, -5.0), 0.0, 0, 100.0));
    sensors.objects.insert(b, sensor_object(Vec3::new(15.0, 0.0, -5.0), 0.0, 1, 100.0));
    assert!(!sensors.sees_now(b));
    assert!(sensors.in_scan(a, b), "a computer scan has no line test");
    sensors.objects.insert(c, sensor_object(Vec3::new(15.0, 0.0, -15.0), 0.0, 0, 100.0));
    assert!(sensors.sees_now(b));
    sensors.objects.remove(&c);
    env["nebulae"][0]["Nebula Occlusion On/Off"] = Value::from("FALSE");
    sensors.set_nebulae(&env, &volumes);
    assert!(sensors.sees_now(b));
}

#[test]
fn an_unseen_ships_running_effects_stop_drawing_and_its_hull_does_not() {
    use bevy::ecs::system::RunSystemOnce;
    let mut world = World::new();
    world.insert_resource(crate::fx::FxLib::with_names(&["Engine", "Hit"]));
    let health = || crate::combat::Health { sections: vec![], core: 1.0, destroyed: false, struck: false };
    let own = world.spawn((Ship::new(0, crate::Side::Player), health(), Visibility::default())).id();
    let other = world.spawn((Ship::new(0, crate::Side(1)), health(), Visibility::default())).id();
    let (engine, hit) = world
        .run_system_once(move |mut commands: Commands, lib: Res<crate::fx::FxLib>| {
            let at = Transform::IDENTITY;
            let engine = crate::fx::spawn(&mut commands, &lib, "Engine", Some(other), at, at, false).unwrap();
            let hit = crate::fx::spawn(&mut commands, &lib, "Hit", Some(other), at, at, true).unwrap();
            commands.entity(hit).insert(crate::combat::Transient);
            (engine, hit)
        })
        .unwrap();
    // The player's ship sees 500 (a Man-O-War): the other ship 520 away (surface) is out of sight, 480 away in it.
    let mut sensors = Sensors { primary: Some(own), ..default() };
    sensors.objects.insert(own, sensor_object(Vec3::ZERO, 0.0, 0, 500.0));
    sensors.objects.insert(other, sensor_object(Vec3::X * 520.0, 0.0, 1, 500.0));
    sensors.advance_sightings(0.0, 0.0);
    world.insert_resource(sensors);
    world.run_system_once(mark_unseen_ship_effects).unwrap();
    world.flush();
    assert!(world.get::<Unseen>(engine).is_some() && world.get::<Visibility>(engine) == Some(&Visibility::Hidden), "out of sight: the exhaust stops drawing");
    assert!(world.get::<Unseen>(hit).is_none(), "one-shot effects are not touched");
    assert_eq!(world.get::<Visibility>(other), Some(&Visibility::Inherited), "the hull is still drawn");
    world.resource_mut::<Sensors>().objects.get_mut(&other).unwrap().sphere.0.x = 480.0;
    world.resource_mut::<Sensors>().advance_sightings(0.5, 0.5);
    world.run_system_once(mark_unseen_ship_effects).unwrap();
    world.flush();
    assert!(world.get::<Unseen>(engine).is_some(), "in sight, but the re-test is once a second");
    world.insert_resource(crate::rules::console::DevView { free_cam: true, ..default() });
    world.run_system_once(mark_unseen_ship_effects).unwrap();
    world.flush();
    assert!(world.get::<Unseen>(engine).is_none() && world.get::<Visibility>(engine) == Some(&Visibility::Inherited), "the free camera draws every ship's effects");
    world.remove_resource::<crate::rules::console::DevView>();
    world.run_system_once(mark_unseen_ship_effects).unwrap();
    world.flush();
    assert!(world.get::<Unseen>(engine).is_some(), "back on the player's camera: hidden again");
    world.resource_mut::<Sensors>().advance_sightings(1.1, 0.6);
    world.run_system_once(mark_unseen_ship_effects).unwrap();
    world.flush();
    assert!(world.get::<Unseen>(engine).is_none() && world.get::<Visibility>(engine) == Some(&Visibility::Inherited), "in sight again: drawn");
    world.resource_mut::<Sensors>().objects.get_mut(&other).unwrap().sphere.0.x = 520.0;
    world.get_mut::<crate::combat::Health>(other).unwrap().destroyed = true;
    world.run_system_once(mark_unseen_ship_effects).unwrap();
    world.flush();
    assert!(world.get::<Unseen>(engine).is_none(), "a sunk ship keeps its effects");
}

/// Two ships 480 apart with sight 500 (in sight) or 520 apart (out of it); `b` is the other ship.
fn view(apart: f32) -> (Sensors, Entity, Entity) {
    let (a, b) = (Entity::from_bits(1), Entity::from_bits(2));
    let mut sensors = Sensors { primary: Some(a), ..default() };
    sensors.objects.insert(a, sensor_object(Vec3::ZERO, 0.0, 0, 500.0));
    sensors.objects.insert(b, sensor_object(Vec3::X * apart, 0.0, 1, 500.0));
    (sensors, a, b)
}
fn fade(sensors: &Sensors, e: Entity) -> f32 {
    sensors.sightings[&e].fade
}
/// Frames of `dt` real seconds from `from` to `to` (exclusive of `from`).
fn frames(sensors: &mut Sensors, from: f64, to: f64, dt: f64) -> f64 {
    let mut t = from;
    while t + dt <= to + 1e-9 {
        t += dt;
        sensors.advance_sightings(t, dt as f32);
    }
    t
}

#[test]
fn an_object_in_sight_when_it_appears_is_shown_at_once_at_full_fade() {
    let (mut sensors, a, b) = view(480.0);
    sensors.advance_sightings(0.0, 0.0);
    assert!(sensors.player_sees(b, None) && sensors.player_sees(a, None));
    assert_eq!(fade(&sensors, b), 1.0);
    let (mut far, _, b) = view(520.0);
    far.advance_sightings(0.0, 0.0);
    assert!(!far.player_sees(b, None));
    assert_eq!(fade(&far, b), 0.0);
}

#[test]
fn sight_is_re_tested_only_after_more_than_one_real_second() {
    let (mut sensors, _, b) = view(520.0);
    sensors.advance_sightings(0.0, 0.0);
    sensors.objects.get_mut(&b).unwrap().sphere.0.x = 480.0;
    frames(&mut sensors, 0.0, 1.0, 0.0625);
    assert!(!sensors.player_sees(b, None), "exactly 1 s later is not yet a re-test");
    sensors.advance_sightings(1.0625, 0.0625);
    assert!(sensors.player_sees(b, None), "seen from the re-test on");
    assert_eq!(fade(&sensors, b), 0.0, "the fade starts from 0 and takes no step on the re-test frame");
    sensors.retest_now = true;
    sensors.objects.get_mut(&b).unwrap().sphere.0.x = 520.0;
    sensors.advance_sightings(1.125, 0.0625);
    assert!(!sensors.sightings[&b].seen, "a forced re-test does not wait");
}

#[test]
fn the_fade_rises_at_0_8_per_second_after_a_sighting_and_falls_as_fast_after_a_loss() {
    // Frames of 1/16 s; re-tests on the first frame more than 1 s after the last one.
    let (mut sensors, _, b) = view(520.0);
    sensors.advance_sightings(0.0, 0.0);
    sensors.objects.get_mut(&b).unwrap().sphere.0.x = 480.0;
    frames(&mut sensors, 0.0, 1.0625, 0.0625); // re-test at 1.0625: seen, fade 0
    assert!(sensors.sightings[&b].seen && fade(&sensors, b) == 0.0);
    frames(&mut sensors, 1.0625, 1.5625, 0.0625);
    assert!((fade(&sensors, b) - 0.4).abs() < 1e-4, "0.5 s seen: 0.8 x 0.5 = 0.4, not {}", fade(&sensors, b));
    frames(&mut sensors, 1.5625, 2.0625, 0.0625);
    assert!((fade(&sensors, b) - 0.8).abs() < 1e-4, "1.0 s seen: 0.8, not {}", fade(&sensors, b));
    frames(&mut sensors, 2.0625, 2.5, 0.0625); // re-test at 2.125 (no step), then capped
    assert_eq!(fade(&sensors, b), 1.0, "capped at 1");
    // Lost at 2.5; the re-test at 3.1875 drops it, then the fade falls 1 -> 0 in 1.25 s (one more skipped frame at the 4.25 re-test).
    sensors.objects.get_mut(&b).unwrap().sphere.0.x = 520.0;
    frames(&mut sensors, 2.5, 3.1875, 0.0625);
    assert!(!sensors.sightings[&b].seen && sensors.player_sees(b, None), "lost but fading: still shown");
    assert_eq!(fade(&sensors, b), 1.0);
    frames(&mut sensors, 3.1875, 4.4375, 0.0625);
    assert!(sensors.player_sees(b, None), "19 steps after the loss the fade is {} > 0", fade(&sensors, b));
    frames(&mut sensors, 4.4375, 4.5, 0.0625);
    assert!(!sensors.player_sees(b, None), "20 steps (1.25 s) after the loss it is gone");
    assert_eq!(fade(&sensors, b), 0.0);
}

#[test]
fn a_line_between_two_objects_is_shown_only_while_both_ends_are() {
    let (mut sensors, a, b) = view(480.0);
    sensors.advance_sightings(0.0, 0.0);
    assert!(sensors.player_sees_both(a, b, None));
    sensors.objects.get_mut(&b).unwrap().sphere.0.x = 520.0;
    sensors.retest_now = true;
    sensors.advance_sightings(0.1, 0.1);
    assert!(sensors.player_sees_both(a, b, None), "the far end is fading out");
    frames(&mut sensors, 0.1, 1.5, 0.05);
    assert!(!sensors.player_sees_both(a, b, None) && sensors.player_sees(a, None), "one end unseen: no line");
}

/// #954: a rule's hide drops the object from the view at once; shown again, it is seen at the next re-test and fades in from 0.
#[test]
fn a_rule_hide_drops_the_object_at_once_and_showing_it_again_fades_it_in_from_zero() {
    let (mut sensors, _, b) = view(480.0);
    sensors.advance_sightings(0.0, 0.0);
    assert_eq!(fade(&sensors, b), 1.0);
    sensors.objects.get_mut(&b).unwrap().shown = false;
    sensors.advance_sightings(0.1, 0.1);
    assert!(!sensors.player_sees(b, None));
    assert_eq!(fade(&sensors, b), 0.0);
    sensors.objects.get_mut(&b).unwrap().shown = true;
    frames(&mut sensors, 0.1, 1.2, 0.1);
    assert!(sensors.sightings[&b].seen && (fade(&sensors, b) - 0.08).abs() < 1e-4, "re-tested at 1.1 s, one step since: {}", fade(&sensors, b));
}

/// The `advance_sightings` system's view of `b` after each of 120 updates, with `sleep` of wall time between updates and the
/// `--fixed-step` time strategy; `b` leaves sight at update 40.
fn fixed_step_sightings(sleep: std::time::Duration) -> Vec<(bool, f32)> {
    let (sensors, _, b) = view(480.0);
    let mut app = App::new();
    app.add_plugins(bevy::time::TimePlugin)
        .insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(crate::BATTLE_TICK))
        .insert_resource(sensors)
        .add_systems(Update, advance_sightings);
    (0..120)
        .map(|i| {
            if i == 40 {
                app.world_mut().resource_mut::<Sensors>().objects.insert(b, sensor_object(Vec3::X * 520.0, 0.0, 1, 500.0));
            }
            std::thread::sleep(sleep);
            app.update();
            let s = &app.world().resource::<Sensors>().sightings[&b];
            (s.seen, s.fade)
        })
        .collect()
}

#[test]
fn under_fixed_step_the_view_advances_one_tick_per_frame_whatever_the_frame_rate() {
    let fast = fixed_step_sightings(std::time::Duration::ZERO);
    let slow = fixed_step_sightings(std::time::Duration::from_millis(5));
    assert_eq!(fast, slow);
    // It did play out: lost at the first re-test after the move, then faded out.
    assert!(fast[39].0 && !fast[119].0 && fast[119].1 < fast[60].1);
}

/// Not retail: `OP Etherium Current` sets a current's strength and lane and switches it off; a current nobody changed pushes exactly as before.
#[test]
fn a_current_can_be_made_stronger_wider_and_switched_off() {
    let path = vec![Vec3::ZERO, Vec3::NEG_Z * 500.0];
    let mut current = Current::new(path.clone()).named("lane");
    assert_eq!(current.name(), "lane");
    let (inside, edge) = (Vec3::new(0.0, 0.0, -100.0), Vec3::new(CURRENT_RADIUS + 20.0, 0.0, -100.0));
    assert_eq!((current.force(inside), current.force(edge)), (Vec3::NEG_Z * CURRENT_FORCE, Vec3::ZERO), "the retail strength and lane");
    current.set(Some(2.0), None, None);
    assert_eq!(current.force(inside), Vec3::NEG_Z * CURRENT_FORCE * 2.0);
    current.set(None, Some(4.0 * CURRENT_RADIUS), None);
    assert_eq!(current.force(edge), Vec3::NEG_Z * CURRENT_FORCE * 2.0, "a lane twice as wide reaches the ship at the edge");
    let mesh = current_mesh_of(&path, 2.0 * CURRENT_RADIUS);
    let Some(bevy::mesh::VertexAttributeValues::Float32x3(positions)) = mesh.attribute(Mesh::ATTRIBUTE_POSITION) else { panic!("ribbon vertices") };
    assert!((Vec3::from_array(positions[0]).distance(Vec3::from_array(positions[1])) - 4.0 * CURRENT_RADIUS).abs() < 0.001, "the ribbon is as wide as the lane");
    current.set(None, None, Some(false));
    assert!(!current.is_on() && current.force(inside) == Vec3::ZERO, "off: no push");
    current.set(None, None, Some(true));
    assert_eq!(current.force(inside), Vec3::NEG_Z * CURRENT_FORCE * 2.0, "back on with the settings it had");
    let retail = Current::new(path);
    assert_eq!((retail.name(), retail.is_on()), ("", true));
}

/// #913: 'Report spotting' false silences the lookout for that animal; an older import (no key) keeps the sighting line.
#[test]
fn report_spotting_defaults_to_true_and_false_silences_the_lookout() {
    assert!(report_spotting(&serde_json::json!({})));
    assert!(report_spotting(&serde_json::json!({"report_spotting": true})));
    assert!(!report_spotting(&serde_json::json!({"report_spotting": false})));
}
