use super::weather::*;
use super::*;

fn square(half: f32) -> Value {
    serde_json::json!([[-half, -half], [half, -half], [half, half], [-half, half]])
}

/// The clocks fire when more than the authored period has passed, with no floor: a 0.05 s recharge (mission 3's lightning) fires
/// every second tick at 30 Hz. A pulse makes a bolt on bit 2 of its draw.
#[test]
fn weather_clocks_have_no_floor_and_a_bolt_needs_bit_two() {
    let mut since = 0.0;
    let pulses: Vec<bool> = (0..6).map(|_| due(&mut since, 0.05, TICK)).collect();
    assert_eq!(pulses, [false, true, false, true, false, true]);
    assert!(bolt_drawn(4) && bolt_drawn(0xffff_ffff) && !bolt_drawn(3) && !bolt_drawn(8));
}

/// A meteor pulse hits a ship when its draw is under 2 x radius / 80: one in two for radius 20. The section is the draw as a signed
/// integer modulo the section count, made positive.
#[test]
fn meteor_chance_for_radius_20_is_a_half_and_the_section_is_the_draw_modulo_the_count() {
    assert_eq!(meteor_hit_chance(20.0), 0.5);
    assert_eq!(meteor_hit_chance(8.75), 17.5 / 80.0);
    assert!((meteor_hit_chance(18.038) - 0.451).abs() < 1e-4, "a Navy Frigate's render radius (#977)");
    assert_eq!(meteor_section(7, 5), 2);
    assert_eq!(meteor_section(u32::MAX, 5), 1, "-1 modulo 5 is -1, made positive");
    assert_eq!(meteor_section((-7i32) as u32, 5), 2);
}

/// The lightning sampler retries a point near a listed object at most 50 times and uses the 50th anyway (two draws a try for a
/// one-vertex polygon: its weight and the height); the height stays within 200 of the nebula's.
#[test]
fn a_lightning_point_takes_fifty_tries_at_most_and_uses_the_last() {
    let avoid: Vec<Vec3> = (-4..=4).map(|k| Vec3::Y * (50.0 * k as f32)).collect();
    let (mut rng, mut count) = (crate::combat::Rng::new(77), crate::combat::Rng::new(77));
    let at = lightning_point(&[Vec2::ZERO], Vec3::ZERO, 0.0, &avoid, &mut rng).unwrap();
    for _ in 0..100 {
        count.f();
    }
    assert_eq!(rng.f(), count.f(), "50 tries of two draws");
    assert!(at.x == 0.0 && at.z == 0.0 && at.y.abs() <= 200.0);
    assert!(lightning_point(&[], Vec3::ZERO, 0.0, &[], &mut rng).is_none());
    // The point is the weighted mean of the vertices (moved with the nebula), so it lies in their hull.
    let quad: Vec<Vec2> = [[-100.0, -100.0], [100.0, -100.0], [100.0, 100.0], [-100.0, 100.0]].iter().map(|p| Vec2::from_array(*p)).collect();
    for _ in 0..20 {
        let (a, b) = lightning_segment(&quad, Vec3::new(500.0, 10.0, 0.0), 10.0, &[], &mut rng).unwrap();
        for p in [a, b] {
            assert!((p.x - 500.0).abs() <= 100.0 && p.z.abs() <= 100.0 && (p.y - 10.0).abs() <= 200.0, "{p}");
        }
    }
}

/// Every nebula object is a unit sphere for the captains at the object's position, wherever the nebula has travelled; a nebula
/// without `pos` uses its polygon's centre; a nebula without a polygon is none.
#[test]
fn every_nebula_is_an_avoidance_sphere_of_radius_one() {
    let storms = Storms::from_json(&serde_json::json!([
        {"name": "s", "pos": [150.0, 120.0, 0.0], "polygon": [[100.0, 100.0], [300.0, 100.0], [300.0, 300.0], [100.0, 300.0]], "storm": {"effect": "SolarStorm"}},
        {"name": "c", "polygon": [[100.0, 100.0], [300.0, 100.0], [300.0, 300.0], [100.0, 300.0]], "storm": {"effect": "EFFECT"}},
        {"name": "none"},
        {"name": "raised", "pos": [150.0, 120.0, 30.0], "polygon": [[100.0, 100.0], [300.0, 100.0], [300.0, 300.0]]},
        {"name": "short", "pos": [], "polygon": [[100.0, 100.0], [300.0, 100.0], [300.0, 300.0]]},
    ]));
    let mut shift = StormShift::default();
    shift.0.insert("s".into(), (Vec3::new(10.0, 0.0, 0.0), Vec3::ZERO));
    let spheres = avoid_spheres(&storms, &shift);
    assert_eq!(spheres[..2], [(Vec3::new(160.0, 0.0, -120.0), 1.0), (Vec3::new(200.0, 0.0, -200.0), 1.0)], "plain clouds too, moved with the nebula");
    assert_eq!(storms.0[3].centre, Vec3::new(200.0, 30.0, -200.0), "the polygon's centre at the object's height");
    assert_eq!(spheres[2], (Vec3::new(150.0, 30.0, -120.0), 1.0), "a raised object");
    assert_eq!(spheres[3], (Vec3::new(200.0, 0.0, -200.0), 1.0), "a pos without x and y is none");
}

/// Red Rover's and Storm Front's storms: the avoidance sphere sits at the storm object's map position, hundreds of units from
/// the polygon's centre, which membership and the wind keep using (#976).
#[test]
#[ignore = "needs imported assets"]
fn retail_storms_avoid_at_the_object_position() {
    for map in ["red_rover", "storm_front"] {
        let m: Value = crate::data::read_json(&assets_dir().join(format!("maps/{map}/map.json")));
        let storms = Storms::from_json(&m["nebulae"]);
        assert!(!storms.0.is_empty(), "{map} has a storm");
        let spheres = avoid_spheres(&storms, &StormShift::default());
        for (n, (at, r)) in storms.0.iter().filter(|n| !n.region.0.is_empty()).zip(&spheres) {
            assert_eq!((*at, *r), (game_to_bevy(&n_json(&m, &n.name)["pos"]), 1.0), "{map} {}: the object's position", n.name);
            assert_eq!(at.y, 0.0, "{map} {}: the object sits in the sailing plane", n.name);
            assert!(at.distance(n.centre) > 300.0, "{map} {}: far from the polygon centre", n.name);
        }
    }
}

fn n_json<'a>(map: &'a Value, name: &str) -> &'a Value {
    map["nebulae"].as_array().unwrap().iter().find(|n| n["name"] == name).unwrap()
}

/// Centre = the polygon's bounding-box centre, radius = the largest vertex distance from it; inside = within the sphere and the
/// polygon. A point 11 x the longest edge from a vertex is out without a ray test (9 x is not rejected that way).
#[test]
fn a_point_eleven_longest_edges_away_is_outside_without_a_ray_test() {
    let n = &Storms::from_json(&serde_json::json!([{ "polygon": [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 30.0]] }])).0[0];
    assert_eq!(n.centre, Vec3::new(5.0, 0.0, -15.0));
    assert_eq!(n.longest_edge, 30.0);
    assert!((n.radius - 250.0_f32.sqrt()).abs() < 1e-4);
    let far = |k: f32| Vec3::new(10.0 + k * n.longest_edge, 0.0, 0.0);
    assert!(n.beyond_reach(far(11.0), Vec3::ZERO) && !n.polygon_holds(far(11.0), Vec3::ZERO));
    assert!(!n.beyond_reach(Vec3::new(9.0 * n.longest_edge, 0.0, 0.0), Vec3::ZERO));
    assert!(n.contains(Vec3::new(5.0, 0.0, -5.0), Vec3::ZERO));
    assert!(!n.contains(Vec3::new(5.0, 30.0, -5.0), Vec3::ZERO), "in the polygon but above the sphere");
    assert!(n.contains(Vec3::new(105.0, 0.0, -5.0), Vec3::X * 100.0), "the nebula carries its volume along");
}

/// Ship at the centre of a draining nebula: factor 1, no speed; at half the radius: factor 0.5; a Dark Matter hull is not slowed;
/// a ship on the left list gets 0.
#[test]
fn at_the_centre_factor_one_and_no_speed_at_half_the_radius_one_half_dark_matter_unchanged() {
    assert_eq!(depth_factor(0.0, 500.0), 1.0);
    assert_eq!(depth_factor(250.0, 500.0), 0.5);
    assert_eq!(depth_factor(700.0, 500.0), 0.0);
    let mut dark = crate::fixed_tests::synthetic_class();
    dark.dark_matter = true;
    let lib = crate::data::Library { classes: vec![crate::fixed_tests::synthetic_class(), dark], guns: default(), bullets: default(), names: default(), clips: default() };
    let storms = Storms::from_json(&serde_json::json!([{ "name": "murk", "polygon": square(100.0), "cloud": { "drain": true } }]));
    let radius = storms.0[0].radius;
    let mut app = App::new();
    app.insert_resource(lib).init_resource::<StormShift>().insert_resource(storms).add_systems(Update, super::weather::slowdown);
    let ship = |app: &mut App, class: usize, x: f32| app.world_mut().spawn((crate::Ship::new(class, crate::Side::Player), Transform::from_xyz(x, 0.0, 0.0))).id();
    let (centre, half, dm, gone) = (ship(&mut app, 0, 0.0), ship(&mut app, 0, radius / 2.0), ship(&mut app, 1, 0.0), ship(&mut app, 0, 0.0));
    app.world_mut().entity_mut(gone).get_mut::<crate::Ship>().unwrap().sail_energy = 0.3;
    app.insert_resource(NebulaLists(vec![Lists { inside: vec![centre, half, dm], left: vec![gone], ..default() }]));
    app.update();
    let energy = |e: Entity| app.world().get::<crate::Ship>(e).unwrap().sail_energy;
    assert_eq!(energy(centre), 0.0);
    assert!((energy(half) - 0.5).abs() < 1e-5);
    assert_eq!(energy(dm), 1.0, "a Dark Matter hull is unchanged");
    assert_eq!(energy(gone), 1.0, "a ship on the left list gets 0");
    let lib = app.world().resource::<crate::data::Library>();
    let health = crate::combat::Health::new(&lib.classes[0]);
    assert_eq!(crate::ship::max_speed(app.world().get::<crate::Ship>(centre).unwrap(), &lib.classes[0], &health), 0.0, "speed 0 at the centre");
}

/// A trapping nebula folds its left list back at each refresh, so whatever it ever held stays listed.
#[test]
fn a_refresh_moves_leavers_to_the_left_list_unless_the_nebula_traps() {
    let mut world = World::new();
    let (a, b) = (world.spawn_empty().id(), world.spawn_empty().id());
    let mut l = Lists::default();
    l.refresh([a, b]);
    l.refresh([b]);
    assert_eq!((l.inside.as_slice(), l.left.as_slice()), (&[b][..], &[a][..]));
    l.refresh([]);
    assert_eq!((l.inside.as_slice(), l.left.as_slice()), (&[][..], &[b][..]), "a is on no list now");
    l.trapping = true;
    l.refresh([a]);
    l.refresh([]);
    assert_eq!((l.inside.as_slice(), l.left.as_slice()), (&[a][..], &[][..]), "a trapping nebula keeps a");
}

fn storm_app(nebula: Value) -> App {
    let mut app = App::new();
    app.insert_resource(crate::data::Library { classes: vec![crate::fixed_tests::synthetic_class()], guns: default(), bullets: default(), names: default(), clips: default() })
        .init_resource::<Time>()
        .init_resource::<StormShift>()
        .init_resource::<InNebula>()
        .init_resource::<NebulaLists>()
        .init_resource::<crate::combat::SimRng>()
        .insert_resource(Storms::from_json(&serde_json::json!([nebula])))
        .add_message::<crate::combat::Strike>()
        .add_message::<crate::audio::Sfx>()
        .add_message::<StormFlash>()
        .add_systems(Update, super::weather::storms);
    app
}

fn tick(app: &mut App, n: usize) {
    for _ in 0..n {
        app.world_mut().resource_mut::<Time>().advance_by(std::time::Duration::from_secs_f32(TICK));
        app.update();
    }
}

/// A ship that leaves the polygon stays listed (and within the nebula for the rules) until the next refresh, 1.5 s after the last.
#[test]
fn a_ship_that_leaves_stays_listed_until_the_next_refresh() {
    let mut app = storm_app(serde_json::json!({ "name": "murk", "polygon": square(100.0) }));
    let class = crate::fixed_tests::synthetic_class();
    let ship = app.world_mut().spawn((crate::Ship::new(0, crate::Side::Player), crate::combat::Health::new(&class), Transform::from_xyz(10.0, 0.0, 0.0))).id();
    let listed = |app: &App| app.world().resource::<InNebula>().0.contains(&ship);
    tick(&mut app, 45);
    assert!(!listed(&app), "no refresh before more than 1.5 s");
    tick(&mut app, 1);
    assert!(listed(&app), "the first refresh lists it");
    app.world_mut().get_mut::<Transform>(ship).unwrap().translation.x = 500.0;
    tick(&mut app, 40);
    assert!(listed(&app), "outside, but still listed until the next refresh");
    tick(&mut app, 10);
    assert!(!listed(&app), "the next refresh puts it on the left list");
    assert_eq!(app.world().resource::<NebulaLists>().0[0].left, [ship]);
}

/// The wind turns the direction to the centre by 60 degrees, 36 while the nebula traps; strength = authored x 1000, plus the
/// nebula's velocity / tick; none within 5 % of the radius.
#[test]
fn wind_swirls_36_degrees_when_trapping_and_60_otherwise() {
    assert_eq!((swirl_degrees(true), swirl_degrees(false)), (36.0, 60.0));
    let at = Vec3::new(100.0, 0.0, 0.0);
    for trap in [false, true] {
        let (f, toward) = wind_force(at, Vec3::ZERO, 200.0, 12.0 * WIND_SCALE, trap, Vec3::ZERO).unwrap();
        assert!((f.length() - 12000.0).abs() < 0.1 && toward == -Vec3::X);
        assert!((f.angle_between(toward).to_degrees() - swirl_degrees(trap)).abs() < 1e-3, "{f}");
    }
    let (f, _) = wind_force(at, Vec3::ZERO, 200.0, 0.0, false, Vec3::new(0.0, 0.0, 1.0)).unwrap();
    assert!((f - Vec3::Z / TICK).length() < 1e-3, "the nebula's velocity over the tick");
    assert!(wind_force(Vec3::new(9.0, 0.0, 0.0), Vec3::ZERO, 200.0, 1.0, false, Vec3::ZERO).is_none(), "calm within 5 %");
}
#[test]
#[ignore = "needs imported assets"]
fn a_bolt_that_finds_no_ship_is_announced_with_its_segment_and_changes_nothing_else() {
    let lib = crate::testutil::lib();
    let mut app = App::new();
    app.insert_resource(lib)
        .init_resource::<Time>()
        .init_resource::<StormShift>()
        .init_resource::<InNebula>()
        .init_resource::<NebulaLists>()
        .init_resource::<crate::combat::SimRng>()
        .insert_resource(WeatherDamage(serde_json::from_value(crate::data::read_json(&assets_dir().join("data/nebula.json"))).unwrap()))
        .insert_resource(Storms::from_json(&serde_json::json!([{
            "name":"test storm", "polygon":[[-1000.0,-1000.0],[1000.0,-1000.0],[1000.0,1000.0],[-1000.0,1000.0]],
            "storm":{"lightning":true,"lightning_recharge":3.0,"winds":false,"points":[{"pos":[0.0,0.0,0.0],"magnitude":1000.0}]},
            "meteors":{"on":false}
        }])))
        .add_message::<crate::combat::Strike>()
        .add_message::<crate::audio::Sfx>()
        .add_message::<StormFlash>()
        .add_systems(Update, super::weather::storms);
    let mut bolts = vec![];
    for _ in 0..300 {
        app.world_mut().resource_mut::<Time>().advance_by(std::time::Duration::from_secs_f32(0.1));
        app.update();
        bolts.extend(app.world_mut().resource_mut::<Messages<StormFlash>>().drain());
    }
    let bolts: Vec<_> = bolts.into_iter().filter(|f| f.from != f.to).collect();
    assert!(!bolts.is_empty(), "thirty seconds of storm with no ship: bolts still come");
    for f in &bolts {
        assert!(!f.hit && f.at == f.from.lerp(f.to, 0.5), "{f:?}");
    }
}

fn sim() -> Sim {
    let (base, ..) = crate::data::mesh_geometry(assets_dir(), "OvalNebula").expect("mesh");
    let j: Value = crate::data::read_json(&assets_dir().join("fx/Nebula.json"));
    Sim::new(&base, shift_params(&j["Primitive"][0]["CommonPropertiesChunk"]["MeshChunk"]), 5)
}

#[test]
#[ignore = "needs imported assets"]
fn shifting_stays_within_the_exe_limits() {
    let mut s = sim();
    assert!(s.v.iter().any(|v| v.near.len() == MAX_NEIGHBOURS) && s.v.iter().all(|v| v.near.len() <= MAX_NEIGHBOURS));
    for _ in 0..3000 {
        s.tick();
    }
    assert!(s.v.iter().all(|v| (1.0..=1.15).contains(&v.scale) && v.scale_vel.abs() <= s.p.constrain + 1e-6));
    assert!(s.v.iter().any(|v| v.scale > 1.001), "scales breathe");
    assert!(s.v.iter().all(|v| v.off.length() < 0.2));
}

fn emitter(group: &str) -> MeteorEmitter {
    MeteorEmitter { group: group.into(), next: 0, forward: true, started: false }
}

#[test]
fn a_rule_moves_the_storm_whose_object_is_in_its_group() {
    let mut app = App::new();
    app.add_message::<MeteorRoute>().init_resource::<MeteorPlans>().add_systems(Update, route_meteors);
    app.insert_resource(Storms::from_json(&serde_json::json!([{ "name": "storm", "groups": ["stormgroup"] }, { "name": "other", "groups": [] }])));
    app.world_mut().write_message(MeteorRoute::Speed { group: "stormgroup".into(), speed: 10.0 });
    app.update();
    let plans = &app.world().resource::<MeteorPlans>().0;
    assert_eq!(plans["storm"].speed, 10.0);
    assert!(!plans.contains_key("other"));
}

#[test]
fn meteor_emitter_teleport_loops_along_its_path_at_its_speed() {
    let plan = MeteorPlan { path: vec![Vec3::ZERO, Vec3::X * 100.0, Vec3::X * 200.0], closest: false, mode: PathMode::Teleport, speed: 100.0 };
    let (mut m, mut pos) = (emitter("Meteor Storm 1"), Vec3::ZERO);
    let seen: Vec<f32> = (0..5)
        .map(|_| {
            step_meteor(&mut m, &mut pos, &plan, 1.0);
            pos.x
        })
        .collect();
    // starts at 0, reaches 100, then 200: arriving at the last point teleports back to 0 in the same tick, and it never stops
    assert_eq!(seen, vec![0.0, 100.0, 0.0, 100.0, 0.0]);
}

#[test]
fn meteor_emitter_starts_at_the_closest_point_and_idles_without_speed() {
    let mut plan = MeteorPlan { path: vec![Vec3::ZERO, Vec3::X * 100.0, Vec3::X * 200.0], closest: true, mode: PathMode::Teleport, speed: 0.0 };
    let (mut m, mut pos) = (emitter("Meteor Storm 2"), Vec3::X * 190.0);
    step_meteor(&mut m, &mut pos, &plan, 1.0);
    assert_eq!(pos, Vec3::X * 190.0, "zero speed does not move");
    plan.speed = 5.0;
    step_meteor(&mut m, &mut pos, &plan, 1.0);
    assert_eq!(m.next, 2, "closest start is the last point");
    assert!((pos.x - 195.0).abs() < 1e-4, "moves 5 units toward it, got {pos}");
}

#[test]
fn colour_curve_loops_with_the_last_key() {
    let c = [(0.0, 0.8), (1.0, 0.9), (2.5, 1.0), (3.7, 0.8)];
    assert!((looped(&c, 0.0) - 0.8).abs() < 1e-6 && (looped(&c, 3.7 + 2.5) - 1.0).abs() < 1e-5);
}

#[test]
fn a_cloud_whose_shell_the_profile_hides_keeps_running() {
    use std::time::Duration;
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, AssetPlugin::default()))
        .init_asset::<Mesh>()
        .init_asset::<fx::EffectMaterial>()
        .init_asset::<StandardMaterial>()
        .init_asset::<Image>()
        .insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(Duration::from_millis(100)))
        .add_systems(Update, update);
    app.world_mut().spawn((crate::MainCamera, Camera3d::default(), GlobalTransform::default()));
    let shown = app.world_mut().spawn((Cloud::for_tests("Nebula", 100.0), GlobalTransform::default(), Visibility::default())).id();
    let hidden = app.world_mut().spawn((Cloud::for_tests("Nebula", 100.0), GlobalTransform::default(), Visibility::Hidden)).id();
    for _ in 0..12 {
        app.update();
    }
    let age = |e: Entity| app.world().entity(e).get::<Cloud>().unwrap().age();
    assert!(age(shown) > 0.5, "the sim runs ({})", age(shown));
    assert_eq!(age(hidden), age(shown), "hidden or not, the same ticks");
}

/// A map's nebula setups are read once into typed layers; a missing or mistyped field reads as off or zero, as the per-tick reads did.
#[test]
fn nebula_setups_read_once_into_typed_layers() {
    let storms = Storms::from_json(&serde_json::json!([
        { "name": "N", "groups": ["G", 3], "polygon": [[0, 0], [10, 0], [10, 10]],
          "cloud": { "drain": true, "points": [{ "pos": [1, 2, 3], "magnitude": 40 }] },
          "storm": { "effect": "SolarStorm", "lightning": true, "lightning_recharge": 6.5, "winds": "yes", "wind_magnitude": 2 },
          "meteors": { "on": true, "recharge": 4 } },
        { "name": "bare" }
    ]));
    let n = &storms.0[0];
    assert_eq!((n.name.as_str(), n.groups.as_slice(), n.region.0.len()), ("N", &["G".to_string()][..], 3));
    assert!(n.cloud.drain && n.cloud.points == [(game_to_bevy(&serde_json::json!([1, 2, 3])), 40.0)]);
    assert!(n.storm.lightning && !n.storm.winds, "only a JSON true switches a layer on");
    assert_eq!((n.storm.effect.as_deref(), n.storm.lightning_recharge, n.storm.wind_magnitude), (Some("SolarStorm"), 6.5, 2.0));
    assert!(n.meteors.on && n.meteors.recharge == 4.0);
    assert_eq!((n.centre, n.radius), (Vec3::new(5.0, 0.0, -5.0), 50.0_f32.sqrt()), "the polygon's box centre and farthest vertex");
    assert!(n.polygon_holds(Vec3::new(5.0, 0.0, -2.0), Vec3::ZERO) && !n.polygon_holds(Vec3::new(5.0, 0.0, 2.0), Vec3::ZERO));
    let bare = &storms.0[1];
    assert!(bare.region.0.is_empty() && !bare.cloud.drain && !bare.storm.lightning && !bare.meteors.on && bare.storm.points.is_empty());
}

/// The wind pushes each listed ship inside the nebula through the field routine and kicks its turn with one battle draw per ship
/// per tick; an unlisted ship gets nothing and draws nothing.
#[test]
fn the_wind_pushes_listed_ships_and_draws_one_number_per_ship_per_tick() {
    let mut app = App::new();
    let class = crate::fixed_tests::synthetic_class();
    app.insert_resource(crate::data::Library { classes: vec![class.clone()], guns: default(), bullets: default(), names: default(), clips: default() })
        .init_resource::<Time>()
        .init_resource::<StormShift>()
        .init_resource::<crate::combat::SimRng>()
        .insert_resource(Storms::from_json(&serde_json::json!([{ "name": "gale", "polygon": square(100.0), "storm": { "winds": true, "wind_magnitude": 12.0 } }])))
        .add_systems(Update, super::weather::wind);
    let spawn =
        |app: &mut App, x: f32| app.world_mut().spawn((crate::Ship::new(0, crate::Side::Player), crate::combat::Health::new(&class), Transform::from_xyz(x, 0.0, 0.0))).id();
    let (listed, unlisted) = (spawn(&mut app, 50.0), spawn(&mut app, -50.0));
    app.insert_resource(NebulaLists(vec![Lists { inside: vec![listed], ..default() }]));
    app.world_mut().resource_mut::<Time>().advance_by(std::time::Duration::from_secs_f32(TICK));
    let mut expect = crate::combat::SimRng::default();
    app.update();
    expect.f();
    assert_eq!(app.world_mut().resource_mut::<crate::combat::SimRng>().f(), expect.f(), "one draw for the one listed ship");
    let field = |e: Entity| *app.world().get::<crate::field::FieldVelocity>(e).unwrap();
    assert!(field(listed).accel.length() > 0.0 && field(unlisted) == crate::field::FieldVelocity::default());
    let want = 12000.0 * crate::field::ship_response(&class);
    assert!((field(listed).accel.length() - want).abs() < 1e-3 * want, "authored 12 x 1000 through the hull's response");
    assert!(app.world().get::<crate::Ship>(listed).unwrap().ang_vel != 0.0, "the torque kick turns it");
}

/// A ship destroyed while listed leaves both lists at the next refresh, so a trapping nebula cannot fold it back in.
#[test]
fn a_destroyed_ship_leaves_both_lists_at_the_next_refresh() {
    let mut app = storm_app(serde_json::json!({ "name": "murk", "polygon": square(100.0) }));
    let class = crate::fixed_tests::synthetic_class();
    let ship = app.world_mut().spawn((crate::Ship::new(0, crate::Side::Player), crate::combat::Health::new(&class), Transform::from_xyz(10.0, 0.0, 0.0))).id();
    tick(&mut app, 46);
    app.world_mut().get_mut::<crate::combat::Health>(ship).unwrap().destroyed = true;
    tick(&mut app, 46);
    let l = &app.world().resource::<NebulaLists>().0[0];
    assert!(l.inside.is_empty() && l.left.is_empty(), "{l:?}");
}

/// Wind damage (#977): each pulse strikes every cloth section of a listed ship beyond 5 % of the radius and no other section; a
/// period of 0 pulses every tick, 1.0 once every 31 ticks (1.023 s) at the 30 Hz tick. A ship within 5 % takes none.
#[test]
fn wind_damage_strikes_every_cloth_section_every_tick_at_period_zero() {
    let strikes = |period: f32, x: f32, ticks: usize| {
        let mut app = storm_app(serde_json::json!({
            "name": "gale", "polygon": square(100.0), "meteors": { "on": false },
            "storm": { "winds": true, "wind_damage_frequency": period, "wind_magnitude": 0.0 }
        }));
        let mut class = crate::fixed_tests::synthetic_class();
        let section = |label: &str, material: &str| crate::data::Section { label: label.into(), material: material.into(), hp: 200.0, ..default() };
        class.sections = vec![section("hull", "Wood"), section("main", "Cloth"), section("fore", "Cloth"), section("deck", "Reinforced Wood")];
        app.world_mut().resource_mut::<crate::data::Library>().classes = vec![class.clone()];
        let table: HashMap<String, HashMap<String, [f32; 5]>> =
            ["lightning", "meteor", "wind"].map(|k| (k.into(), HashMap::from([("Cloth".into(), [5.0, 7.0, 0.0, 0.0, 0.0])]))).into();
        app.insert_resource(WeatherDamage(table));
        let ship = app.world_mut().spawn((crate::Ship::new(0, crate::Side::Player), crate::combat::Health::new(&class), Transform::from_xyz(x, 0.0, 0.0))).id();
        tick(&mut app, 1); // the first tick sets up the lists; then the ship is listed with fresh clocks
        app.insert_resource(NebulaLists(vec![Lists { inside: vec![ship], ..default() }]));
        app.world_mut().resource_mut::<Messages<crate::combat::Strike>>().clear();
        let mut per_tick = vec![];
        for _ in 0..ticks {
            tick(&mut app, 1);
            let hits: Vec<usize> = app.world_mut().resource_mut::<Messages<crate::combat::Strike>>().drain().map(|s| s.section).collect();
            per_tick.push(hits);
        }
        per_tick
    };
    let every = strikes(0.0, 50.0, 5);
    assert!(every.iter().all(|h| h == &[1, 2]), "both sails and nothing else, every tick: {every:?}");
    let slow: Vec<usize> = strikes(1.0, 50.0, 62).iter().enumerate().filter(|(_, h)| !h.is_empty()).map(|(i, _)| i + 1).collect();
    assert_eq!(slow, [31, 62], "period 1.0 pulses once every 31 ticks");
    assert!(strikes(0.0, 3.0, 5).iter().all(Vec::is_empty), "calm within 5 % of the radius");
}
