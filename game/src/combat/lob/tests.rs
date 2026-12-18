#[test]
fn a_gravity_well_pulls_hardest_at_half_its_radius_and_not_at_the_centre_or_rim() {
    let w = GravWell { radius: 40.0, magnitude: 40000.0, left: 17.0 };
    assert_eq!((w.force(0.0), w.force(40.0), w.force(55.0)), (0.0, 0.0, 0.0));
    assert!((w.force(20.0) - 40000.0).abs() < 1.0);
    assert!((w.force(10.0) - 10000.0).abs() < 1.0 && (w.force(30.0) - 10000.0).abs() < 1.0, "a quarter at 10 and 30 units");
}

use super::*;

#[test]
fn a_nova_splits_into_one_straight_and_four_turned_secondaries() {
    let v = Vec3::new(30.0, 0.0, -40.0);
    let out = spread(v, &Separation::nova());
    assert_eq!(out[0], v);
    for w in &out[1..] {
        assert!((w.length() - 50.0).abs() < 1e-3);
        // Turned 0.1 rad about two perpendicular axes: about 0.141 rad off the straight one.
        assert!((w.angle_between(v) - 0.1414).abs() < 2e-3, "{}", w.angle_between(v));
    }
    assert!(out[1].y < 0.0 && out[4].y > 0.0, "two dip and two rise");
}

/// A separation of `count` children in `shape`, `angle` apart, aimed `aim`.
fn sep(count: u32, shape: Spread, angle: f32, aim: ClusterAim) -> Separation {
    Separation { count, shape, angle, aim, ..Separation::nova() }
}

/// Not retail: the spread patterns beyond the Nova mortar's five.
#[test]
fn spreads_square_fan_and_ring() {
    let v = Vec3::new(0.0, 0.0, -50.0);
    let off = |w: &Vec3| w.angle_between(v);
    // Square: past the first ring of four, the next four at twice the angle.
    let sq = spread(v, &sep(9, Spread::Square, 0.1, ClusterAim::Path));
    assert_eq!(sq[..5], spread(v, &Separation::nova())[..], "the first five are the Nova mortar's");
    assert!(sq[5..].iter().all(|w| (off(w) - 2.0 * off(&sq[1])).abs() < 2e-3), "{sq:?}");
    // Fan: level, evenly from one side to the other, the middle one straight on.
    let fan = spread(v, &sep(5, Spread::Fan, 0.2, ClusterAim::Path));
    assert!(fan.iter().all(|w| w.y.abs() < 1e-4 && (w.length() - 50.0).abs() < 1e-3));
    assert!((off(&fan[0]) - 0.2).abs() < 1e-4 && (off(&fan[1]) - 0.1).abs() < 1e-4 && off(&fan[2]) < 1e-4 && fan[0].x * fan[4].x < 0.0);
    assert_eq!(spread(v, &sep(1, Spread::Fan, 0.2, ClusterAim::Path)), [v], "one child flies on");
    // Ring: one straight on, the rest the same angle off, all round.
    let ring = spread(v, &sep(7, Spread::Ring, 0.15, ClusterAim::Path));
    assert_eq!(ring[0], v);
    assert!(ring[1..].iter().all(|w| (off(w) - 0.15).abs() < 2e-3), "{ring:?}");
    assert!(ring[1].x * ring[4].x < 0.0, "opposite sides of the ring");
}

/// Not retail: when a separation goes off.
#[test]
fn a_separation_goes_off_at_the_apex_a_time_or_near_the_aim_point() {
    let at = |at: SplitAt| Separation { at, ..Separation::nova() };
    let aim = Some(Vec3::new(0.0, 0.0, 100.0));
    assert!(separates(&at(SplitAt::Apex), true, -0.1, 0.0, Vec3::ZERO, None), "the step it starts to fall");
    assert!(!separates(&at(SplitAt::Apex), false, -0.1, 0.0, Vec3::ZERO, None) && !separates(&at(SplitAt::Apex), true, 0.1, 0.0, Vec3::ZERO, None));
    assert!(separates(&at(SplitAt::Time(1.0)), true, 1.0, 1.0, Vec3::ZERO, None) && !separates(&at(SplitAt::Time(1.0)), true, 1.0, 0.99, Vec3::ZERO, None));
    assert!(separates(&at(SplitAt::Distance(30.0)), false, 0.0, 0.0, Vec3::new(0.0, 0.0, 75.0), aim));
    assert!(!separates(&at(SplitAt::Distance(30.0)), false, 0.0, 0.0, Vec3::new(0.0, 0.0, 65.0), aim));
    assert!(!separates(&at(SplitAt::Distance(1e9)), false, 0.0, 0.0, Vec3::ZERO, None), "no aim point: never");
}

/// Not retail: where the children fly. Without a target the target aims fly on along the path.
#[test]
fn cluster_children_fly_on_down_or_at_the_target() {
    let (p0, v, g, aim) = (Vec3::new(0.0, 50.0, 0.0), Vec3::new(30.0, 0.0, -40.0), 10.0, Some(Vec3::new(10.0, 0.0, -10.0)));
    let one = |a: ClusterAim, target: Option<Vec3>| children(&sep(1, Spread::Square, 0.0, a), p0, v, g, aim, target)[0];
    assert_eq!(one(ClusterAim::Path, None), (p0, v, g, aim));
    assert_eq!(one(ClusterAim::Down, None), (p0, Vec3::NEG_Y * 50.0, g, aim));
    for a in [ClusterAim::Target, ClusterAim::Lob] {
        assert_eq!(one(a, None), (p0, v, g, aim), "{a:?} without a target");
    }
    let t = Vec3::new(100.0, 0.0, -100.0);
    let (_, w, gw, aw) = one(ClusterAim::Target, Some(t));
    assert!((w.normalize() - (t - p0).normalize()).length() < 1e-5 && (w.length() - 50.0).abs() < 1e-3 && gw == 0.0 && aw.is_none(), "straight at it");
    let (_, w, gw, aw) = one(ClusterAim::Lob, Some(t));
    assert_eq!((Some(w), gw, aw), (gunnery::lob_velocity(t - p0, std::f32::consts::FRAC_PI_4, g), g, Some(t)), "an arc to it, bursting at its height");
    assert_eq!(one(ClusterAim::Lob, Some(p0 + Vec3::Y)), (p0, v, g, aim), "no arc reaches a point overhead: on along the path");
    let flat = children(&sep(1, Spread::Square, 0.0, ClusterAim::Lob), p0, v, 0.0, None, Some(t))[0];
    assert_eq!(flat, (p0, v, 0.0, None), "no gravity, no lob: on along the path");
}

#[test]
#[ignore = "needs imported assets"]
fn a_star_blast_strikes_every_section_once_as_its_ring_passes_and_spares_nobody() {
    let lib = crate::testutil::lib();
    let class = lib.index("Ship_Navy_Cutter");
    let ship = Ship { heading: 0.0, ..Ship::new(class, Side::Enemy) };
    let data = crate::testutil::lib();
    let c = &data.classes[class];
    let bullet = "Bullet_StarMortar";
    let Some(BlastDef { radius, .. }) = lib.bullets[bullet].payload.blast else { panic!("star mortar is a blast") };
    let damage = lib.bullets[bullet].damage.clone();
    let mut app = App::new();
    app.insert_resource(lib)
        .insert_resource(SimRng::new(5))
        .init_resource::<crate::scenario::Difficulty>()
        .init_resource::<Time>()
        .init_resource::<FxLib>()
        .add_message::<Hit>()
        .add_message::<super::Splashed>()
        .add_message::<Destroyed>()
        .add_message::<Sfx>()
        .add_systems(Update, blasts);
    let e = app.world_mut().spawn((Transform::default(), ship, Health::new(c))).id();
    // Fired by the ship's own side: it is struck all the same (same side: no difficulty factor).
    let at = Vec3::new(20.0, 0.0, 0.0);
    let blast = Blast { bullet: bullet.into(), shooter: None, owner: Some(Side::Enemy), radius, duration: 3.0, age: 0.0 };
    app.world_mut().spawn((blast, Transform::from_translation(at)));
    for _ in 0..100 {
        app.world_mut().resource_mut::<Time>().advance_by(std::time::Duration::from_secs_f32(1.0 / 30.0));
        app.update();
    }
    let hp = &app.world().get::<Health>(e).unwrap().sections;
    for (k, sec) in c.sections.iter().enumerate() {
        let r = ((sec.min + sec.max) / 2.0).distance(at);
        let [lo, hi, ..] = damage[material_key(&sec.material)];
        let d = (1.0 - r / radius).max(0.1);
        let lost = sec.hp - hp[k];
        if r < radius {
            // The roll is rounded to whole hit points after scaling (shells.rs damage_roll), so allow half a point either way.
            assert!(lost >= (lo * d).round() - 1e-3 && lost <= (hi * d).round() + 1e-3, "{}: lost {lost} at {r}, want {lo}-{hi} x {d}", sec.label);
        } else {
            assert_eq!(lost, 0.0, "{} is out of reach", sec.label);
        }
    }
}

/// #369 section 3: a blast that strikes two ships rolls their damage in creation order, whatever order the query yields them in. Two
/// Cutters on either side of a star blast, spawned once in creation order and once the other way round (so the query meets them in the
/// other order): each ship loses the same hit points both times. Before, the rolls went in query order, which any component added or
/// removed by a frame system could change, and a replay could come out a point different from its recording.
#[test]
#[ignore = "needs imported assets"]
fn a_blast_rolls_its_damage_in_creation_order_not_query_order() {
    let run = |reversed: bool| {
        let lib = crate::testutil::lib();
        let class = lib.index("Ship_Navy_Cutter");
        let bullet = "Bullet_StarMortar";
        let Some(BlastDef { radius, .. }) = lib.bullets[bullet].payload.blast else { panic!("star mortar is a blast") };
        let mut app = App::new();
        app.insert_resource(lib)
            .insert_resource(SimRng::new(5))
            .init_resource::<crate::scenario::Difficulty>()
            .init_resource::<Time>()
            .init_resource::<FxLib>()
            .add_message::<Hit>()
            .add_message::<super::Splashed>()
            .add_message::<Destroyed>()
            .add_message::<Sfx>()
            .add_systems(Update, blasts);
        let ship = |n: u32, x: f32| (Transform::from_xyz(x, 0.0, 0.0), Ship { heading: 0.0, ..Ship::new(class, Side::Enemy) }, crate::scenario::SpawnIndex(n));
        let order = if reversed { [(1, 15.0), (0, -15.0)] } else { [(0, -15.0), (1, 15.0)] };
        let mut ids = [Entity::PLACEHOLDER; 2];
        for (n, x) in order {
            let hp = Health::new(&app.world().resource::<Library>().classes[class]);
            ids[n as usize] = app.world_mut().spawn((ship(n, x), hp)).id();
        }
        let blast = Blast { bullet: bullet.into(), shooter: None, owner: Some(Side::Enemy), radius, duration: 3.0, age: 0.0 };
        app.world_mut().spawn((blast, Transform::default()));
        for _ in 0..100 {
            app.world_mut().resource_mut::<Time>().advance_by(std::time::Duration::from_secs_f32(1.0 / 30.0));
            app.update();
        }
        let fresh = Health::new(&app.world().resource::<Library>().classes[class]).sections;
        (fresh, ids.map(|e| app.world().get::<Health>(e).unwrap().sections.clone()))
    };
    let ((fresh, forward), (_, backward)) = (run(false), run(true));
    assert!(forward.iter().all(|s| *s != fresh), "both ships were struck");
    assert_eq!(forward, backward, "each ship's damage does not depend on the query order");
}

#[test]
#[ignore = "needs imported assets"]
fn storm_wind_uses_weather_damage_and_respects_mission_protection() {
    let lib = crate::testutil::lib();
    let class = lib.index("Ship_Navy_Sloop");
    let k = lib.classes[class].sections.iter().position(|s| s.material.contains("Cloth")).unwrap();
    let hp = Health::new(&lib.classes[class]);
    let before = hp.sections[k];
    let core = hp.core;
    let ship = Ship { heading: 0.0, ..Ship::new(class, crate::Side::Enemy) };
    let tables: std::collections::HashMap<String, std::collections::HashMap<String, [f32; 5]>> =
        serde_json::from_value(crate::data::read_json(&crate::assets_dir().join("data/nebula.json"))).unwrap();
    assert_eq!(&tables["wind"]["Cloth"][..2], &[5.0, 7.0]);
    let mut app = App::new();
    app.insert_resource(lib).insert_resource(SimRng::new(123)).init_resource::<crate::scenario::Difficulty>().add_message::<Strike>().add_systems(Update, strikes);
    let e = app.world_mut().spawn((Transform::default(), ship, hp, crate::campaign::MissionShip::default())).id();
    for _ in 0..3 {
        app.world_mut().write_message(Strike { victim: e, damage: tables["wind"].clone(), section: k });
    }
    app.world_mut().write_message(Strike { victim: e, damage: tables["meteor"].clone(), section: usize::MAX });
    app.update();
    let hp = app.world().get::<Health>(e).unwrap();
    assert!((15.0..=21.0).contains(&(before - hp.sections[k])));
    assert_eq!(hp.core, core);
    let after = hp.sections[k];
    app.world_mut().get_mut::<crate::campaign::MissionShip>(e).unwrap().invuln = 1.0;
    app.world_mut().write_message(Strike { victim: e, damage: tables["meteor"].clone(), section: k });
    app.update();
    assert_eq!(app.world().get::<Health>(e).unwrap().sections[k], after);
    // The hit carries no attacker: the human's own ship takes the difficulty factor, a computer ship does not.
    let mine = app.world().get::<Ship>(e).unwrap().clone();
    let mine = Ship { side: crate::Side::Player, ..mine };
    let h2 = Health::new(&app.world().resource::<Library>().classes[mine.class]);
    let before2 = h2.sections[k];
    let p = app.world_mut().spawn((Transform::default(), mine, h2)).id();
    for _ in 0..3 {
        app.world_mut().write_message(Strike { victim: p, damage: tables["wind"].clone(), section: k });
    }
    app.update();
    let f = crate::combat::difficulty::factor(app.world().resource::<crate::scenario::Difficulty>().0, false, false, true);
    let lost = before2 - app.world().get::<Health>(p).unwrap().sections[k];
    assert!(f < 1.0 && lost <= 21.0 * f + 3.0, "the human's ship takes the difficulty factor ({lost} lost, factor {f})");
}

#[test]
#[ignore = "needs imported assets"]
fn a_ram_hits_only_the_section_nearest_the_contact() {
    let lib = crate::testutil::lib();
    let mut app = App::new();
    let ship = |class, side| Ship { heading: 0.0, ..Ship::new(class, side) };
    let [cutter, mow] = ["Ship_Navy_Cutter", "Ship_Navy_ManOWar"].map(|n| lib.index(n));
    // Two computer sides: no difficulty factor.
    let a = app.world_mut().spawn((ship(cutter, crate::Side(1)), Transform::default(), Health::new(&lib.classes[cutter]))).id();
    let b = app.world_mut().spawn((ship(mow, crate::Side(2)), Transform::default(), Health::new(&lib.classes[mow]))).id();
    let full = Health::new(&lib.classes[cutter]).sections;
    let s = &lib.classes[cutter].sections[0];
    let at = (s.min + s.max) * 0.5;
    // A Cutter rammed by an enemy Man-O-War at 9 units/s: 0.0004 x 40000 x 9 = 144 hit points.
    let damage = 0.0004 * lib.classes[mow].phys.mass * 9.0;
    app.insert_resource(lib)
        .insert_resource(SimRng::new(7))
        .init_resource::<crate::scenario::Difficulty>()
        .init_resource::<crate::combat::LastDamager>()
        .add_message::<crate::collision::Ram>()
        .add_message::<crate::audio::Sfx>()
        .add_systems(Update, ram_damage);
    app.world_mut().write_message(crate::collision::Ram { a, b, damage, at });
    app.update();
    let sounds: Vec<String> = app.world_mut().resource_mut::<Messages<crate::audio::Sfx>>().drain().map(|s| s.name).collect();
    assert!(sounds.is_empty(), "a ship's ram plays no Damage_ sound (the collision sound is the contact's): {sounds:?}");
    let hp = &app.world().get::<Health>(a).unwrap().sections;
    assert_eq!(hp[0], (full[0] - damage).max(0.0), "the nearest section takes it all");
    // It kills the 120-point bow, which spills 0.4 of the hit, rounded to whole hit points, to its neighbours only.
    let lib = app.world().resource::<Library>();
    let adjacent = &lib.classes[cutter].sections[0].adjacent;
    for n in 1..hp.len() {
        let want = if adjacent.contains(&n) { (full[n] - (0.4 * damage).round()).max(0.0) } else { full[n] };
        assert!((hp[n] - want).abs() < 1e-3, "section {n}: {} vs {want}", hp[n]);
    }
}

#[test]
#[ignore = "needs imported assets"]
fn a_hit_on_a_dead_section_spills_four_tenths_to_its_neighbours() {
    let lib = crate::testutil::lib();
    let c = lib.index("Ship_Navy_Cutter");
    let class = &lib.classes[c];
    let k = class.sections.iter().position(|s| s.label == "bow_wood").unwrap();
    let mut hp = Health::new(class);
    hp.sections[k] = 0.0;
    let full = hp.sections.clone();
    apply_hit(class, &mut hp, k, &|_| [10.0, 10.0, 0.0, 0.0, 0.0], 0.0, Profile::UNCREWED, &mut Rng(7));
    for (n, (now, was)) in hp.sections.iter().zip(&full).enumerate() {
        let want = if class.sections[k].adjacent.contains(&n) { was - 4.0 } else { *was };
        assert!((now - want).abs() < 1e-4, "{}: {now} vs {want}", class.sections[n].label);
    }
    assert!(!class.sections[k].adjacent.is_empty(), "the bow has neighbours");
}

#[test]
fn lob_arc_lands_on_the_aim_point() {
    let d = Vec3::new(300.0, -2.0, -150.0);
    const G: f32 = 1.263; // retail star mortar
    let v = super::super::lob_velocity(d, std::f32::consts::FRAC_PI_4, G).unwrap();
    // Fly the ballistic arc and find where it comes back down to the target height.
    let (mut p, mut vel, dt) = (Vec3::ZERO, v, 0.001);
    while !(vel.y < 0.0 && p.y <= d.y) {
        vel.y -= G * dt;
        p += vel * dt;
    }
    assert!(p.distance(d) < 1.5, "landed {p} for {d}");
    assert!(super::super::lob_velocity(Vec3::new(10.0, 50.0, 0.0), 0.3, G).is_none(), "point above the arc");
}

/// #950: a blast walks ships, then islands, then dragons, each by its own creation number. Islands and dragons are numbered by
/// separate counters, so an island and a dragon of the same number never tie whatever order the query meets them in.
#[test]
fn a_blast_walks_ships_then_islands_then_dragons() {
    use crate::scenario::SpawnIndex;
    use bevy::ecs::system::RunSystemOnce;
    let mut world = World::new();
    let dragon = world.spawn((Transform::default(), Health::new(&crate::fixed_tests::synthetic_class()), crate::dragons::Dragon::test(), SpawnIndex(0))).id();
    let island = world.spawn((Transform::default(), Health::new(&crate::fixed_tests::synthetic_class()), ArmedBase { class: 0 }, SpawnIndex(0))).id();
    let ship = world.spawn((Transform::default(), Health::new(&crate::fixed_tests::synthetic_class()), Ship::new(0, Side::Player), SpawnIndex(5))).id();
    let order = world.run_system_once(|spawn_order: Query<&SpawnIndex>, bodies: Bodies| walk_order(&spawn_order, &bodies)).unwrap();
    assert_eq!(order, vec![ship, island, dragon]);
}

/// A shell spawned without a gun mount (a Nova mortar's secondaries) draws its bullet's model, like a gun's shell does.
#[test]
fn a_shot_without_a_gun_mount_draws_its_bullets_model() {
    let mut app = crate::testutil::asset_app();
    let bullet =
        |glb: Option<&str>| crate::data::bullet_def(&serde_json::json!({"glb": glb, "lifetime": 5.0, "impact_vol": 1.0, "impact_max": 600.0, "impact_snd": {}, "damage": {}}));
    let bullets = [("Modelled".to_string(), bullet(Some("Shell.glb"))), ("Bare".to_string(), bullet(None))].into();
    app.add_message::<Shoot>()
        .init_resource::<FxLib>()
        .insert_resource(Library { classes: default(), guns: default(), bullets, names: default(), clips: default() })
        .add_systems(Update, shoot);
    let shooter = app.world_mut().spawn_empty().id();
    for bullet in ["Modelled", "Bare"] {
        let (from, vel, side) = (Vec3::ZERO, Vec3::Y, Side::Player);
        app.world_mut().write_message(Shoot { bullet: bullet.into(), from, vel, side, shooter, target: None, gravity: 0.0, aim: None, ricochet: 0.0, tether: None });
    }
    app.update();
    let w = app.world_mut();
    let drawn: Vec<_> = w.query::<(&Shell, Has<WorldAssetRoot>)>().iter(w).map(|(s, m)| (s.bullet.clone(), m)).collect();
    assert_eq!(drawn.len(), 2);
    for (bullet, model) in drawn {
        assert_eq!(model, bullet == "Modelled", "{bullet}");
    }
}

/// Not retail (#257 step 5): a bullet with a blast and a gravity well leaves both where it bursts; one with neither (a Nova) leaves
/// nothing.
#[test]
fn a_combined_payload_leaves_a_blast_and_a_gravity_well() {
    let bullet = |extra: serde_json::Value| {
        let mut b = serde_json::json!({"lifetime": 5.0, "impact_vol": 1.0, "impact_max": 600.0, "impact_snd": {}, "damage": {}});
        b.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        crate::data::bullet_def(&b)
    };
    let left = |b: BulletDef| {
        let mut app = App::new();
        app.insert_resource(Library { classes: vec![], guns: default(), bullets: [("Bullet_X".to_string(), b)].into(), names: default(), clips: default() })
            .init_resource::<FxLib>()
            .insert_resource(SimRng::new(7))
            .add_message::<Detonate>()
            .add_message::<Sfx>()
            .add_systems(Update, detonate);
        app.world_mut().write_message(Detonate { bullet: "Bullet_X".into(), at: Vec3::ZERO, shooter: None, owner: None });
        app.update();
        let blasts = app.world_mut().query::<&Blast>().iter(app.world()).map(|b| b.radius).collect::<Vec<_>>();
        let wells = app.world_mut().query::<&GravWell>().iter(app.world()).map(|w| w.radius).collect::<Vec<_>>();
        (blasts, wells)
    };
    assert_eq!(left(bullet(serde_json::json!({"blast": {"radius": 9, "duration": 1}, "gravity": {"radius": 40, "duration": 5}}))), (vec![9.0], vec![40.0]));
    assert_eq!(left(bullet(serde_json::json!({"kind": "GravCharge", "blast": {"radius": 40, "duration": 5}}))), (vec![], vec![40.0]), "a gravity charge");
    assert_eq!(left(bullet(serde_json::json!({"kind": "NovaMortar"}))), (vec![], vec![]), "a Nova");
}
