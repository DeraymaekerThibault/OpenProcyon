use super::*;
use crate::combat::Health;
use crate::{EngineOrder, Ship, Side};

/// A square scripted zone, game axes (0, 0) to (100, 100): Bevy x 0..100, z -100..0.
fn square_zone() -> Region {
    Region(vec![Vec2::new(0.0, 0.0), Vec2::new(100.0, 0.0), Vec2::new(100.0, 100.0), Vec2::new(0.0, 100.0)])
}

/// A move order to a point beyond the world box stores a waypoint on the box's edge, on the line from the ship toward the point.
#[test]
fn a_waypoint_beyond_the_world_box_is_moved_to_its_edge_on_the_line_from_the_ship() {
    let mut ship = Ship::new(0, Side::Player);
    ship.zone.world = WorldBox::square(1500.0);
    let pos = Vec3::new(100.0, 0.0, -200.0);
    ship.set_course(pos, [Vec3::new(4100.0, 0.0, -1200.0), Vec3::new(10.0, 0.0, 20.0)]);
    let edge = ship.waypoints[0];
    assert!((edge.x - 1500.0).abs() < 1e-3, "on the square's starboard edge: {edge}");
    let (along, to) = ((edge - pos).normalize(), (Vec3::new(4100.0, 0.0, -1200.0) - pos).normalize());
    assert!(along.dot(to) > 0.99999, "on the line from the ship toward the point: {edge}");
    assert_eq!(ship.waypoints[1], Vec3::new(10.0, 0.0, 20.0), "a point inside is kept");
    // A corner beyond both edges: the nearer crossing.
    ship.set_course(Vec3::ZERO, [Vec3::new(3000.0, 0.0, 6000.0)]);
    assert!((ship.waypoints[0] - Vec3::new(750.0, 0.0, 1500.0)).length() < 1e-3, "{}", ship.waypoints[0]);
    // A box that is not square (Red Rover: x 2100, y 1750): each axis its own edge.
    ship.zone.world = WorldBox { min: Vec2::new(-2100.0, -1750.0), max: Vec2::new(2100.0, 1750.0) };
    ship.set_course(Vec3::ZERO, [Vec3::new(0.0, 0.0, -5000.0), Vec3::new(5000.0, 0.0, 0.0)]);
    assert_eq!(ship.waypoints, [Vec3::new(0.0, 0.0, -1750.0), Vec3::new(2100.0, 0.0, 0.0)]);
}

/// A waypoint outside a scripted polygon, given from inside, ends where the line leaves the polygon.
#[test]
fn a_waypoint_outside_a_scripted_zone_given_from_inside_is_clamped_to_its_edge() {
    let mut zone = Zone { polygon: Some(square_zone()), ..default() };
    // On a vertex of the polygon: no crossing is found, and the ship's own place stands in for the outside point.
    assert_eq!(zone.clone().clamp(Vec3::ZERO, Vec3::new(-50.0, 0.0, 50.0)).with_y(0.0), Vec3::ZERO);
    let p = zone.clamp(Vec3::new(50.0, 3.0, -50.0), Vec3::new(250.0, 0.0, -50.0));
    assert!((p - Vec3::new(100.0, 0.0, -50.0)).length() < 1e-3, "{p}");
    assert_eq!(zone.last_inside, Some(Vec3::new(50.0, 3.0, -50.0)), "the ship's place inside is remembered");
}

/// A ship outside a scripted zone that is given a waypoint gets the return point instead; without one its last inside position.
#[test]
fn a_waypoint_given_outside_the_zone_becomes_the_return_point_else_the_last_inside_point() {
    let mut ship = Ship::new(0, Side::Enemy);
    ship.zone.polygon = Some(square_zone());
    ship.zone.note(Vec3::new(20.0, 0.0, -30.0));
    let outside = Vec3::new(400.0, 0.0, -50.0);
    ship.set_course(outside, [Vec3::new(500.0, 0.0, -50.0)]);
    assert_eq!(ship.waypoints, [Vec3::new(20.0, 0.0, -30.0)], "the last inside point");
    ship.zone.return_point = Some(Vec3::new(60.0, 0.0, -60.0));
    ship.set_course(outside, [Vec3::new(500.0, 0.0, -50.0), Vec3::new(50.0, 0.0, -50.0)]);
    assert_eq!(ship.waypoints, [Vec3::new(60.0, 0.0, -60.0); 2], "every point given while outside is the fixed return point");
    // With a fixed return point the last inside point is no longer kept.
    ship.zone.note(Vec3::new(70.0, 0.0, -70.0));
    assert_eq!(ship.zone.last_inside, Some(Vec3::new(20.0, 0.0, -30.0)));
    // A new zone forgets the old one's last inside point; setting the same one again keeps it.
    ship.zone.set_polygon(Some(square_zone()));
    assert!(ship.zone.last_inside.is_some());
    ship.zone.set_polygon(None);
    assert_eq!(ship.zone.last_inside, None);
}

/// A formation follower's slot point beyond the zone is not clamped (a captain's destination is clamped once, when the order is given:
/// `commands::tests`).
#[test]
fn a_formation_slot_beyond_the_zone_is_not_clamped() {
    let mut ship = Ship::new(0, Side::Player);
    ship.zone.world = WorldBox::square(100.0);
    let helm = crate::ship::FollowHelm { top: 10.0, max_share: 1.0, emergency_over_top: false };
    let slot = Vec3::new(300.0, 0.0, 0.0);
    crate::ship::follow_station(&mut ship, slot, 300.0, None, 5.0, helm);
    assert_eq!(ship.waypoints, [slot], "the slot is followed as it is");
}

fn zone_app() -> App {
    let mut app = App::new();
    // The border check is the helm's (`helm::steer`).
    app.add_plugins(MinimalPlugins).add_systems(Update, crate::helm::steer);
    app.insert_resource(crate::combat::Library { classes: vec![crate::fixed_tests::synthetic_class()], guns: default(), bullets: default(), names: default(), clips: default() });
    app.insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(std::time::Duration::from_millis(100)));
    app
}

fn hull() -> Health {
    Health { sections: vec![], core: 100.0, destroyed: false, struck: false }
}

/// The human's ship outside its zone has throttle 0 at its next think, and neither its heading nor its course changes; a computer
/// ship outside with no orders is not moved or given one; inside, the human keeps its throttle.
#[test]
fn a_human_ship_outside_its_zone_gets_throttle_0_and_nothing_steers_any_ship_back() {
    let mut app = zone_app();
    let zone = Zone { polygon: Some(square_zone()), ..default() };
    let ship = |heading: f32| Ship { heading, speed: 6.0, order: EngineOrder::Full, zone: zone.clone(), ..Ship::new(0, Side::Player) };
    let out = Transform::from_xyz(300.0, 0.0, -50.0);
    let human = app.world_mut().spawn((ship(1.0), hull(), out, crate::commands::Commander::default())).id();
    let inside = app.world_mut().spawn((ship(1.0), hull(), Transform::from_xyz(50.0, 0.0, -50.0), crate::commands::Commander::default())).id();
    let computer = app.world_mut().spawn((ship(2.0), hull(), out)).id();
    for _ in 0..8 {
        app.update();
    }
    fn get(app: &App, e: Entity) -> Ship {
        app.world().get::<Ship>(e).unwrap().clone()
    }
    let h = get(&app, human);
    assert_eq!((h.throttle, h.heading, h.waypoints.len(), h.order), (Some(0.0), 1.0, 0, EngineOrder::Full), "throttle 0, not steered");
    assert_eq!(get(&app, inside).throttle, None, "inside, the throttle is the player's");
    let c = get(&app, computer);
    assert_eq!((c.throttle, c.heading, c.waypoints.len(), c.goal), (None, 2.0, 0, None), "a computer ship outside is left alone");
    // A throttle the player gives lasts until the next think.
    app.world_mut().get_mut::<Ship>(human).unwrap().throttle = Some(0.5);
    app.update();
    let mut zeroed = get(&app, human).throttle == Some(0.0);
    for _ in 0..6 {
        app.update();
        zeroed |= get(&app, human).throttle == Some(0.0);
    }
    assert!(zeroed, "zeroed again at the next think");
}

/// A ship created in a battle takes the battle's world box into its zone: the map's `world_min`..`world_max`, else the square of
/// `world_half`.
#[test]
fn a_ship_takes_the_battles_world_box() {
    let mut world = World::new();
    assert_eq!(world.spawn(Ship::new(0, Side::Player)).get::<Ship>().unwrap().zone.world, WorldBox::square(DEFAULT_HALF));
    let map = crate::data::MapDoc::from_value(&serde_json::json!({"world_half": 1500, "world_min": [-1750, -1750, -750], "world_max": [1750, 1750, 750]}));
    world.insert_resource(Playable(WorldBox::of_map(&map)));
    assert_eq!(world.spawn(Ship::new(0, Side::Player)).get::<Ship>().unwrap().zone.world, WorldBox::square(1750.0));
    let older = crate::data::MapDoc::from_value(&serde_json::json!({"world_half": 1500}));
    assert_eq!(WorldBox::of_map(&older), WorldBox::square(1500.0), "an import without the box: the square of world_half");
}
