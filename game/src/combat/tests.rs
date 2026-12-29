use super::*;
use crate::EngineOrder;
use crate::PlayerShip;
use bevy::math::ops;

use crate::testutil::asset_app;

/// `asset_app` plus what `base_fire` reads and writes: sfx and fired messages, time, effects, library, rng, shell look, sensors.
fn base_fire_app() -> App {
    let mut app = asset_app();
    app.add_message::<Sfx>()
        .add_message::<Fired>()
        .init_resource::<Time>()
        .init_resource::<FxLib>()
        .insert_resource(crate::testutil::lib())
        .insert_resource(SimRng::new(7))
        .init_resource::<crate::scenario::Difficulty>()
        .insert_resource(Look { mesh: default(), shell: default(), enemy_shell: default() })
        .init_resource::<crate::environment::Sensors>()
        .add_systems(PreUpdate, crate::environment::refresh_sensors)
        .add_systems(Update, base_fire);
    app
}

/// Mission 6's stockade gate has no guns, only a vitalToMission section, and the rules wait for that section's damage to reach 1.
/// The importer must export it as a class (an attackable base), and shooting the section down must read as full mission damage.
#[test]
#[ignore = "needs imported assets"]
fn gunless_stockade_is_a_base_whose_mission_section_can_be_destroyed() {
    let lib = crate::testutil::lib();
    let class = &lib.classes[lib.index("Base_PirateStockade")];
    assert!(class.mounts.is_empty());
    assert!(class.sections.iter().any(|s| s.mission), "the gate's Camp_wood section is vitalToMission");
    let mut hp = Health::new(class);
    assert_eq!(base_mission_damage(class, &hp), 0.0);
    // The aim point lies on the gate's mesh, not in the air above its bounding box (the shells flew over it).
    let aim = hit_test::base_aim_point(class, &hp, None).expect("a live mission section is something to aim at");
    let gate = class.sections.iter().find(|s| s.mission).unwrap();
    assert!(hit_test::seg_mesh(aim + Vec3::Y * 0.5, aim - Vec3::Y * 0.5, gate).is_some(), "aim {aim} is on the gate");
    // Mission 2's compact gun towers keep their roof-centre aim (docs/re/gunnery.md#gun-tower-aim-point).
    let camp = &lib.classes[lib.index("Base_SmugglersCamp")];
    let camp_hp = Health::new(camp);
    let tower = camp.sections.iter().find(|s| s.mission).unwrap();
    let roof = Vec3::new((tower.min.x + tower.max.x) * 0.5, tower.max.y, (tower.min.z + tower.max.z) * 0.5);
    let near = camp.sections.iter().filter(|s| s.mission).map(|s| Vec3::new((s.min.x + s.max.x) * 0.5, s.max.y, (s.min.z + s.max.z) * 0.5)).collect::<Vec<_>>();
    let got = hit_test::base_aim_point(camp, &camp_hp, None).unwrap();
    assert!(near.iter().any(|r| r.distance(got) < 2.0), "tower aim {got} stays at a roof centre (first {roof})");
    // The dev autopilot clicks a point of the gate its guns can see, nearest the gate's middle: the roof is 40 units up and cannons aimed
    // there sent every shot over the wall in mission 6; the nearest point to the ship can lie behind the island (mission 2's towers).
    let live_point = |visible: &dyn Fn(Vec3) -> bool| crate::combat::live_tower_point(class, &hp, &Transform::default(), visible).unwrap();
    let mid = (gate.min + gate.max) * 0.5;
    let click = live_point(&|_| true);
    assert!(click.y < aim.y && click.distance(mid) < aim.distance(mid), "click {click} is nearer the gate's middle {mid} than the roof aim {aim}");
    assert!(live_point(&|p: Vec3| p.y < 5.0).y < 5.0, "only what the guns see");
    assert_eq!(live_point(&|_| false), aim, "nothing in sight: the roof, and the bot looks for a firing spot");
    for (s, h) in class.sections.iter().zip(hp.sections.iter_mut()) {
        if s.mission {
            *h = 0.0;
        }
    }
    assert_eq!(base_mission_damage(class, &hp), 1.0);
    assert!(hit_test::base_aim_point(class, &hp, None).is_none());
}

/// Gunners take 10 x gunnery seconds off TimeBetweenBursts (docs/re/gunnery.md#gunners): a gunnery-8.5 crew fires the
/// 12 s heavy cannon every 3.5 s; the cut never goes below zero and leaves in-burst spacing alone.
#[test]
#[ignore = "needs imported assets"]
fn gunners_shorten_reload() {
    let (guns, _) = load_weapons(assets_dir());
    let heavy = &guns["Gun_CannonBall_Heavy"];
    assert!((heavy.burst_cycle_cut(8.5) - 3.5).abs() < 1e-5);
    assert_eq!(heavy.burst_cycle_cut(0.0), heavy.burst_cycle());
    assert_eq!(guns["Gun_CannonBall_Med_2Deck"].burst_cycle_cut(9.5), 0.0);
    let gat = &guns["Gun_Gattling_Light"];
    assert!((gat.burst_cycle_cut(9.0) - 7.0 * 0.15).abs() < 1e-5);
}

#[test]
fn damage_scales_by_owner_and_difficulty() {
    use super::difficulty::factor;
    // factor(level, networked, attacker human, victim human)
    assert_eq!(factor(1, false, true, false), 2.0);
    assert_eq!(factor(1, false, false, true), 0.5);
    assert_eq!(factor(0, false, false, true), 0.25);
    assert_eq!(factor(0, false, true, false), 3.0, "Easy is x3 out, not the inverse of x0.25 in");
    assert_eq!(factor(2, false, true, false), 1.0);
    assert_eq!(factor(0, false, false, false), 1.0, "computer on computer");
    assert_eq!(factor(0, false, true, true), 0.25, "the victim decides first: a human's hit on a human's ship is incoming");
    for (a, v) in [(true, false), (false, true), (true, true)] {
        assert_eq!(factor(0, true, a, v), 1.0, "a networked match takes no factor");
    }
}

/// Who counts as a human player's ship goes by its owner, the side (`commands::Players`): an allied computer fleet's ships (a side of
/// their own) are not, a second human's are, and a match with two humans is networked, so it takes no factor (#692).
#[test]
fn the_difficulty_factor_keys_on_the_owner_and_skips_a_networked_match() {
    use crate::commands::{Player, PlayerId, Players};
    let player = |side, human| Player { side, human };
    let one = Players { list: [(PlayerId(0), player(Side::Player, true)), (PlayerId(1), player(Side(1), false))].into(), local: PlayerId(0), ..Default::default() };
    let f = super::difficulty::Factors::new(1, Some(&one), None);
    assert!(f.human(None, Side::Player) && !f.human(None, Side(1)), "an allied computer fleet is not human");
    assert_eq!(f.scale(None, f.human(None, Side(1))), 1.0, "an ally's fire is not scaled");
    assert_eq!(f.scale(Some(f.human(None, Side(1))), false), 1.0, "an ally's shells hit at x1");
    assert_eq!(f.scale(Some(true), false), 2.0);
    assert!(!f.networked());
    let two = Players { list: [(PlayerId(0), player(Side::Player, true)), (PlayerId(1), player(Side(1), true))].into(), local: PlayerId(0), ..Default::default() };
    let f = super::difficulty::Factors::new(0, Some(&two), None);
    assert!(f.networked() && f.human(None, Side(1)), "the second human's ships are human on any team");
    assert_eq!(f.scale(Some(true), true), 1.0, "networked: no factor");
}

#[test]
#[ignore = "needs imported assets"]
fn destroyed_sail_does_not_absorb_shots_but_destroyed_vital_sections_do() {
    let (guns, _) = load_weapons(assets_dir());
    let mut class = load_class(assets_dir(), "Ship_Navy_Torpedo", &guns);
    class.sections.retain(|s| !s.vital);
    assert_eq!(class.sections.len(), 1);
    let [a, b, c] = class.sections[0].tris[0];
    let centre = (a + b + c) / 3.0;
    let normal = (b - a).cross(c - a).normalize();
    let (start, end) = (centre - normal, centre + normal);
    let mut hp = Health::new(&class);
    assert!(ship_segment_hit(&class, &hp, start, end).is_some());
    hp.sections[0] = 0.0;
    assert!(ship_segment_hit(&class, &hp, start, end).is_none());
    class.sections[0].vital = true;
    assert!(ship_segment_hit(&class, &hp, start, end).is_some());
}

#[test]
#[ignore = "needs imported assets"]
fn destroyed_torpedo_boat_sail_redirects_aim_to_hull() {
    let lib = crate::testutil::lib();
    let class = &lib.classes[lib.index("Ship_Navy_Torpedo")];
    let k = class.sections.iter().position(|s| !s.vital).unwrap();
    let sail = &class.sections[k];
    let point = Vec3::new((sail.min.x + sail.max.x) / 2.0, sail.max.y - 0.01, (sail.min.z + sail.max.z) / 2.0);
    let mut hp = Health::new(class);
    assert_eq!(ship_aim_point(class, &hp, Some(point)), point);
    hp.sections[k] = 0.0;
    assert_eq!(ship_aim_point(class, &hp, Some(point)), class.centre);
    let hull = class.sections.iter().find(|s| s.vital && s.label == "Bow_wood").unwrap();
    let hull_point = (hull.min + hull.max) / 2.0;
    assert_eq!(ship_aim_point(class, &hp, Some(hull_point)), hull_point);
}

/// A dying hull of a class whose sections L1 (no effect, start 0) and L2 (no effect, start 0.5) each have a node with a mesh and an
/// effect hanging under it, run by `sink_clock` at 30 ticks a second; with a 1 s break-apart clip when `clip`.
/// Returns the app, the hull and per section (mesh, hanging).
fn breakup_app(clip: bool) -> (App, Entity, [(Entity, Entity); 2]) {
    let mut class = crate::fixed_tests::synthetic_class();
    class.scene = Some("S".into());
    let section = |layer: &str, start| {
        let destruct = crate::data::Destruct { fx: None, start, end: 2.0, point: Vec3::ZERO };
        crate::data::Section { layer: layer.into(), hp: 100.0, destruct: Some(destruct), ..Default::default() }
    };
    class.sections = vec![section("L1", 0.0), section("L2", 0.5)];
    let mut clips = std::collections::HashMap::new();
    if clip {
        clips.insert("S".to_string(), vec![("ANIMATION00".to_string(), crate::clips::Clip::slide("L1", 1.0, 1.0))]);
    }
    let lib = Library { classes: vec![class], guns: default(), bullets: default(), names: default(), clips };
    let mut app = asset_app();
    app.add_message::<Sfx>().init_resource::<Time>().init_resource::<FxLib>().insert_resource(lib).add_systems(Update, (crate::tick_start, sink_clock.after(crate::tick_start)));
    let health = Health { sections: vec![100.0, 100.0], core: 0.0, destroyed: true, struck: false };
    let e = app.world_mut().spawn((Transform::default(), Ship::new(0, Side::Enemy), health, Visibility::default(), Sinking::new())).id();
    let parts = ["L1", "L2"].map(|layer| {
        let node = app.world_mut().spawn((Name::new(layer), Transform::default(), Visibility::default(), ChildOf(e))).id();
        let mesh = app.world_mut().spawn((Mesh3d(default()), Transform::default(), Visibility::default(), ChildOf(node))).id();
        let hanging = app.world_mut().spawn((Transform::default(), Visibility::default(), ChildOf(node))).id();
        (mesh, hanging)
    });
    (app, e, parts)
}

fn tick(app: &mut App) {
    app.world_mut().resource_mut::<Time>().advance_by(std::time::Duration::from_secs_f64(1.0 / 30.0));
    app.update();
}

/// A class without a break-apart clip (bases, sloops, gunboats; #964): nothing happens before the 0.14 s step and the step tick
/// hides nothing; the next tick queues the object for removal (its presentation goes); it is gone at the start of the tick after.
#[test]
fn a_clipless_breakup_ends_on_the_tick_after_the_step() {
    let (mut app, e, [(mesh, _), _]) = breakup_app(false);
    for _ in 0..5 {
        tick(&mut app);
    }
    assert!(app.world().get::<Sinking>(e).expect("still breaking up").stepped, "the fifth tick (0.167 s) is the first past 0.14 s");
    assert_eq!(app.world().get::<Visibility>(mesh), Some(&Visibility::Inherited), "the step tick hides nothing");
    assert!(app.world().get::<crate::Removed>(e).is_none());
    tick(&mut app);
    assert!(app.world().get::<crate::Removed>(e).is_some(), "no clip: queued for removal on the first tick after the step");
    assert!(app.world().get_entity(mesh).is_err(), "its presentation goes with it");
    tick(&mut app);
    assert!(app.world().get_entity(e).is_err(), "gone at the start of the next tick");
}

/// With a clip, a section's mesh is hidden on the first tick after the step once its start has passed (an effect-less one at once,
/// not at its window's end), what hangs under its node still draws, and the object goes after the clip's length.
#[test]
fn a_breakup_hides_each_section_on_the_tick_after_its_start() {
    let (mut app, e, [(m1, h1), (m2, h2)]) = breakup_app(true);
    for _ in 0..6 {
        tick(&mut app);
    }
    assert_eq!(app.world().get::<Visibility>(m1), Some(&Visibility::Hidden), "start 0: hidden on the first tick after the step");
    assert_eq!(app.world().get::<Visibility>(h1), Some(&Visibility::Inherited), "what hangs under the node still draws");
    assert_eq!(app.world().get::<Visibility>(m2), Some(&Visibility::Inherited), "start 0.5 has not passed");
    // Tick 19 is 0.633 s, 0.493 s into the clip; tick 20 passes 0.5.
    for _ in 6..19 {
        tick(&mut app);
    }
    assert_eq!(app.world().get::<Visibility>(m2), Some(&Visibility::Inherited));
    tick(&mut app);
    assert_eq!(app.world().get::<Visibility>(m2), Some(&Visibility::Hidden));
    assert_eq!(app.world().get::<Visibility>(h2), Some(&Visibility::Inherited));
    assert!(app.world().get::<crate::Removed>(e).is_none());
    // The clip's 1 s ends at 1.14 s: tick 35 (1.167 s).
    for _ in 20..34 {
        tick(&mut app);
    }
    assert!(app.world().get::<crate::Removed>(e).is_none());
    tick(&mut app);
    assert!(app.world().get::<crate::Removed>(e).is_some());
}

#[test]
#[ignore = "needs imported assets"]
fn cutter_breakup_uses_the_retail_section_data() {
    let lib = crate::testutil::lib();
    let class = &lib.classes[lib.index("Ship_Navy_Cutter")];
    let d: Vec<_> = class.sections.iter().map(|s| s.destruct.clone().expect("imported destructFx")).collect();
    // bow: Final_Ship_Chunk at 2.9-3.0 s
    let bow = &d[0];
    assert_eq!((bow.fx.as_deref(), bow.start, bow.end), (Some("Final_Ship_Chunk"), 2.9, 3.0));
    assert!(d.iter().all(|c| c.end <= 3.0), "the whole breakup is over within 3 s");
}

#[test]
#[ignore = "needs imported assets"]
fn island_gun_towers_load_and_mission_damage_follows_their_vital_sections() {
    let lib = crate::testutil::lib();
    let class = &lib.classes[lib.index("Base_SmugglersCamp")];
    assert_eq!(class.mounts.len(), 2);
    for mount in &class.mounts {
        let section = &class.sections[mount.parent.expect("gun belongs to a tower")];
        assert!(mount.pos.x >= section.min.x && mount.pos.x <= section.max.x);
        assert!(mount.pos.z >= section.min.z && mount.pos.z <= section.max.z);
        assert!((mount.pos.y - section.max.y).abs() < 1.0, "gun sits on its own tower roof");
    }
    assert!(!class.skirmish);
    let mut hp = Health::new(class);
    assert_eq!(base_mission_damage(class, &hp), 0.0);
    let point = base_aim_point(class, &hp, Some(class.mounts[0].pos)).unwrap();
    let ray = Ray3d::new(point + Vec3::Y * 20.0, Dir3::NEG_Y);
    assert!(base_ray_hit(class, &hp, &Transform::default(), ray).is_some());
    // The dev autopilot's click follows the base's placement and lies on a live tower, so gunnery takes it as the aim point.
    let tf = Transform::from_xyz(500.0, 0.0, -300.0).with_rotation(Quat::from_rotation_y(1.0));
    let world = crate::combat::live_tower_point(class, &hp, &tf, |_| true).unwrap();
    let local = tf.to_matrix().inverse().transform_point3(world);
    assert_eq!(base_aim_point(class, &hp, Some(local)), Some(local));
    for (s, c) in hp.sections.iter_mut().zip(&class.sections) {
        if c.mission {
            *s = 0.0;
        }
    }
    assert_eq!(base_mission_damage(class, &hp), 1.0);
    assert!(base_aim_point(class, &hp, Some(point)).is_none());
    assert!(crate::combat::live_tower_point(class, &hp, &Transform::default(), |_| true).is_none(), "no live tower left to steer at");
    assert!(base_ray_hit(class, &hp, &Transform::default(), ray).is_none(), "destroyed towers are no longer attack targets");
}

#[test]
#[ignore = "needs imported assets"]
fn resting_muzzles_sit_at_their_authored_points() {
    // Barrel meshes and muzzles are authored in the base frame; the pivot only moves the pitch axis (Dreadnought hull guns
    // were drawn 0.9 too high and 1.2 too far forward when the pivot was added on top).
    let mut app = asset_app();
    let assets = app.world().resource::<AssetServer>().clone();
    let lib = crate::testutil::lib();
    let class = lib.index("Ship_Procyon_Dreadnought");
    let ship = app.world_mut().spawn(Transform::default()).id();
    let states = spawn_guns(&mut app.world_mut().commands(), &assets, &lib, ship, class);
    app.update();
    let mut checked = 0;
    for (m, st) in lib.classes[class].mounts.iter().zip(&states.0) {
        let g = &lib.guns[&m.gun];
        for (p, e) in g.muzzles.iter().zip(&st.muzzles) {
            let at = app.world().get::<GlobalTransform>(*e).unwrap().translation();
            assert!(at.distance(m.pos + m.rot * *p) < 1e-4, "{}: muzzle at {at}, authored {}", m.gun, m.pos + m.rot * *p);
            checked += (g.pivot != Vec3::ZERO) as usize;
        }
    }
    assert!(checked > 0, "the Dreadnought has pivoted barrels");
}

#[test]
#[ignore = "needs imported assets"]
fn hostile_island_towers_shoot_the_player_and_neutral_ones_do_not() {
    let mut app = asset_app();
    app.add_message::<Sfx>()
        .add_message::<Fired>()
        .add_message::<Hit>()
        .add_message::<Destroyed>()
        .add_message::<Detonate>()
        .add_message::<Shoot>()
        .add_message::<crate::combat::Tethered>()
        .add_message::<crate::decals::Scar>()
        .init_resource::<Time>()
        .init_resource::<FxLib>()
        .insert_resource(crate::testutil::lib())
        .insert_resource(SimRng::new(7))
        .init_resource::<crate::scenario::Difficulty>()
        .insert_resource(Look { mesh: default(), shell: default(), enemy_shell: default() })
        .init_resource::<crate::environment::Sensors>()
        .add_systems(PreUpdate, crate::environment::refresh_sensors)
        .add_systems(Update, base_fire);
    let mut mission = crate::rules::BattleScript::load_id("mission02");
    let player = mission.script.player().to_string();
    assert!(mission.script.hostile(&player, "SmugglerCampEnemy"), "the camp's enemy owner is hostile to the player");
    assert!(!mission.script.hostile(&player, "NO PLAYER"));
    // The battle's table, as a mission's spawn hands it over: towers fight for their owner's side, NO PLAYER for nobody.
    app.insert_resource(std::mem::take(&mut mission.script.alliances));
    app.insert_resource(mission);
    let assets = app.world().resource::<AssetServer>().clone();
    let lib = crate::testutil::lib();
    let class = lib.index("Base_SmugglersCamp");
    let spawn_base = |app: &mut App, owner: &str, x: f32| {
        let side = app.world().resource::<crate::alliance::Alliances>().side_or_neutral(owner);
        let id = app.world_mut().spawn((Transform::from_xyz(x, -27.0, 0.0), crate::campaign::MissionBase::new(1, side))).id();
        let states = spawn_guns(&mut app.world_mut().commands(), &assets, &lib, id, class);
        app.world_mut().entity_mut(id).insert((ArmedBase { class }, Health::new(&lib.classes[class]), states));
        app.world_mut().flush();
        id
    };
    let hostile = spawn_base(&mut app, "SmugglerCampEnemy", 0.0);
    spawn_base(&mut app, "NO PLAYER", 40.0);
    let c = lib.index("Ship_Navy_Torpedo");
    let ship = Ship { heading: 0.0, ..Ship::new(c, Side::Player) };
    let ms = crate::campaign::MissionShip { id: 1, name: "p".into(), invuln: 1.0, visible: true, ..Default::default() };
    // Its gunners: an Average generic crew (gunnery 6), close to the 0.5 accuracy the old campaign roster fallback gave it.
    let posts = crate::crew_arms::CrewArms::generic(crate::boarding::Skill::Average).posts(&lib.classes[c]);
    let player_ship = app.world_mut().spawn((Transform::from_xyz(0.0, 0.0, -120.0), ship, Health::new(&lib.classes[c]), Fires::default(), ms, PlayerShip, posts)).id();
    for _ in 0..300 {
        app.world_mut().resource_mut::<Time>().advance_by(std::time::Duration::from_secs_f32(0.05));
        app.update();
    }
    let shooters: Vec<Entity> = app.world_mut().query::<&Shell>().iter(app.world()).map(|s| s.shooter).collect();
    assert!(!shooters.is_empty() && shooters.iter().all(|s| *s == hostile), "only the hostile camp opened fire");
    let states = spawn_guns(&mut app.world_mut().commands(), &assets, &lib, player_ship, c);
    app.world_mut().entity_mut(player_ship).insert(states);
    app.world_mut().flush();
    let old_shells: Vec<Entity> = app.world_mut().query_filtered::<Entity, With<Shell>>().iter(app.world()).collect();
    for e in old_shells {
        app.world_mut().despawn(e);
    }
    app.add_systems(Update, (crate::tick_start.before(fire), fire.after(base_fire), shells.after(fire)));
    let (mut lancer_fired, mut torpedo_at_base) = (false, false);
    for mount in &lib.classes[class].mounts {
        let tower = mount.parent.unwrap();
        let aim = mount.pos;
        let world_aim = app.world().get::<Transform>(hostile).unwrap().transform_point(aim);
        app.world_mut().get_mut::<Transform>(player_ship).unwrap().translation = (world_aim + Vec3::Z * 100.0).with_y(0.0);
        order_target(app.world_mut(), Some(hostile), Some(aim), ManualFire { auto: true, ..default() });
        for _ in 0..1200 {
            app.world_mut().resource_mut::<Time>().advance_by(std::time::Duration::from_secs_f32(0.05));
            app.update();
            for shell in app.world_mut().query::<&Shell>().iter(app.world()).filter(|s| s.shooter == player_ship) {
                // #955: the torpedo launchers take the ordered base too (nothing in the original stops them) and fly to it.
                if shell.torpedo {
                    assert_eq!(shell.target, Some(hostile), "a torpedo fired at the base homes on it");
                    torpedo_at_base = true;
                } else {
                    assert_eq!(shell.bullet, "Bullet_Lancer_Light", "the front Lancer is the boat's one gun in arc");
                    lancer_fired = true;
                }
            }
            if app.world().get::<Health>(hostile).unwrap().sections[tower] == 0.0 {
                break;
            }
        }
        assert_eq!(app.world().get::<Health>(hostile).unwrap().sections[tower], 0.0, "Mission 2's torpedo boat must actually destroy {}", lib.classes[class].sections[tower].label);
    }
    assert!(lancer_fired, "the front Lancer must engage the selected towers");
    assert!(torpedo_at_base, "a torpedo launcher ordered at a base fires at it");
    assert_eq!(base_mission_damage(&lib.classes[class], app.world().get::<Health>(hostile).unwrap()), 1.0);
}

#[test]
#[ignore = "needs imported assets"]
fn skirmish_bases_shoot_ships_of_other_sides_only() {
    let mut app = base_fire_app();
    let assets = app.world().resource::<AssetServer>().clone();
    let lib = crate::testutil::lib();
    let class = lib.index("Base_SmugglersCamp");
    let spawn_base = |app: &mut App, side: Side, x: f32| {
        let id = app.world_mut().spawn((Transform::from_xyz(x, -27.0, 0.0), crate::campaign::MissionBase::new(1, side))).id();
        let states = spawn_guns(&mut app.world_mut().commands(), &assets, &lib, id, class);
        app.world_mut().entity_mut(id).insert((ArmedBase { class }, Health::new(&lib.classes[class]), states));
        app.world_mut().flush();
        id
    };
    let hostile = spawn_base(&mut app, Side::Enemy, 0.0);
    // The player's base far off: the ship is the nearest hostile of the other base (islands are candidates too, #955).
    spawn_base(&mut app, Side::Player, 2000.0);
    let c = lib.index("Ship_Navy_Torpedo");
    let ship = Ship { heading: 0.0, ..Ship::new(c, Side::Player) };
    let ship = app.world_mut().spawn((Transform::from_xyz(0.0, 0.0, -120.0), ship, Health::new(&lib.classes[c]), Fires::default(), PlayerShip)).id();
    for _ in 0..300 {
        app.world_mut().resource_mut::<Time>().advance_by(std::time::Duration::from_secs_f32(0.05));
        app.update();
    }
    let shells: Vec<(Entity, Option<Entity>)> = app.world_mut().query::<&Shell>().iter(app.world()).map(|s| (s.shooter, s.target)).collect();
    assert!(shells.contains(&(hostile, Some(ship))), "the base of the other side fires at the ship");
    // #955: islands are an island's candidates too, so the two bases (of hostile sides) shoot each other; the player's base never
    // shoots the player's ship.
    assert!(shells.iter().all(|s| s.0 == hostile || s.1 == Some(hostile)), "the player's base fires only at the hostile base: {shells:?}");
}

/// #955 Tests: a volcano fires only the guns of its first bank: volcano 1 (six mounts, one per bank) lobs one shell per reload,
/// volcano 4 (two mounts sharing bank 0) two. Each with a ship of another owner close by; one reload (28 s) apart from the first shot.
#[test]
#[ignore = "needs imported assets"]
fn a_volcano_fires_only_its_first_bank() {
    let mut app = base_fire_app();
    let assets = app.world().resource::<AssetServer>().clone();
    let lib = crate::testutil::lib();
    let spawn_volcano = |app: &mut App, name: &str, x: f32| {
        let class = lib.index(name);
        let id = app.world_mut().spawn((Transform::from_xyz(x, -27.0, 0.0), crate::campaign::MissionBase::new(1, crate::alliance::NEUTRAL))).id();
        let states = spawn_guns(&mut app.world_mut().commands(), &assets, &lib, id, class);
        app.world_mut().entity_mut(id).insert((ArmedBase { class }, Health::new(&lib.classes[class]), states));
        app.world_mut().flush();
        id
    };
    assert_eq!(lib.classes[lib.index("Island_Volcano_04")].mounts.len(), 2, "volcano 4 has both its mounts (re-import after #955)");
    let one = spawn_volcano(&mut app, "Island_Volcano_01", 0.0);
    let four = spawn_volcano(&mut app, "Island_Volcano_04", 5000.0);
    let c = lib.index("Ship_Navy_Torpedo");
    for x in [0.0, 5000.0] {
        let ship = Ship { heading: 0.0, ..Ship::new(c, Side::Player) };
        app.world_mut().spawn((Transform::from_xyz(x, 0.0, -120.0), ship, Health::new(&lib.classes[c]), Fires::default(), PlayerShip));
    }
    for _ in 0..400 {
        app.world_mut().resource_mut::<Time>().advance_by(std::time::Duration::from_secs_f32(0.05));
        app.update();
    }
    let shells: Vec<(Entity, Option<Vec3>)> = app.world_mut().query::<&Shell>().iter(app.world()).map(|s| (s.shooter, s.aim)).collect();
    assert_eq!(shells.iter().filter(|s| s.0 == one).count(), 1, "volcano 1: its first mount only");
    assert_eq!(shells.iter().filter(|s| s.0 == four).count(), 2, "volcano 4: both mounts of bank 0");
    assert!(shells.iter().all(|s| s.1.is_some()), "a lob shell bursts at its aim height, not through the sea");
}

#[test]
#[ignore = "needs imported assets"]
fn a_silent_island_never_fires() {
    let lib = crate::testutil::lib();
    let class = lib.index("Base_SmugglersCamp");
    // One hostile base in range of the ship, with the given stance; how many shells it fires in 10 s.
    let shells = |gunnery: IslandGunnery| {
        let mut app = base_fire_app();
        let assets = app.world().resource::<AssetServer>().clone();
        let id = app.world_mut().spawn((Transform::from_xyz(0.0, -27.0, 0.0), crate::campaign::MissionBase::new(1, Side::Enemy))).id();
        let states = spawn_guns(&mut app.world_mut().commands(), &assets, &lib, id, class);
        app.world_mut().entity_mut(id).insert((ArmedBase { class }, Health::new(&lib.classes[class]), states, gunnery));
        let c = lib.index("Ship_Navy_Torpedo");
        let ship = Ship { heading: 0.0, ..Ship::new(c, Side::Player) };
        app.world_mut().spawn((Transform::from_xyz(0.0, 0.0, -120.0), ship, Health::new(&lib.classes[c]), Fires::default(), PlayerShip));
        app.world_mut().flush();
        for _ in 0..200 {
            app.world_mut().resource_mut::<Time>().advance_by(std::time::Duration::from_secs_f32(0.05));
            app.update();
        }
        app.world_mut().query::<&Shell>().iter(app.world()).count()
    };
    assert!(shells(IslandGunnery { accuracy: 1.0, stance: IslandStance::Aggressive }) > 0, "control: an Aggressive base fires");
    assert_eq!(shells(IslandGunnery { accuracy: 1.0, stance: IslandStance::Unknown }), 0, "a silent base (Dummy, or a stance the table does not know) holds fire");
    assert_eq!(shells(IslandGunnery { accuracy: 1.0, stance: IslandStance::Neutral }), 0, "a Neutral base nobody targets holds fire");
}

/// #940: a volcano aims by its own rule, with no relation test: one of NO PLAYER (allied with everyone), whose stance is the
/// "no scanning" one, still fires at a ship of NO PLAYER, and its shells fight for NO PLAYER.
#[test]
#[ignore = "needs imported assets"]
fn a_volcano_fires_at_any_ship_whatever_the_owners_and_its_stance() {
    let mut app = base_fire_app();
    let assets = app.world().resource::<AssetServer>().clone();
    let lib = crate::testutil::lib();
    let class = lib.index("Island_Volcano_01");
    let id = app.world_mut().spawn((Transform::from_xyz(0.0, -27.0, 0.0), crate::campaign::MissionBase::new(1, crate::alliance::NEUTRAL))).id();
    let states = spawn_guns(&mut app.world_mut().commands(), &assets, &lib, id, class);
    app.world_mut().entity_mut(id).insert((ArmedBase { class }, Health::new(&lib.classes[class]), states, IslandGunnery { accuracy: 0.0, stance: IslandStance::Unknown }));
    let c = lib.index("Ship_Navy_Torpedo");
    let ship = Ship { heading: 0.0, ..Ship::new(c, crate::alliance::NEUTRAL) };
    app.world_mut().spawn((Transform::from_xyz(0.0, 0.0, -120.0), ship, Health::new(&lib.classes[c]), Fires::default(), PlayerShip));
    app.world_mut().flush();
    assert!(!crate::alliance::empty().hostile(crate::alliance::NEUTRAL, crate::alliance::NEUTRAL), "the relation test would say friendly");
    // Its first shot waits for a think aimed at the ship (a quarter of them) with the turret already on it (#955).
    for _ in 0..800 {
        app.world_mut().resource_mut::<Time>().advance_by(std::time::Duration::from_secs_f32(0.05));
        app.update();
    }
    let shells: Vec<Side> = app.world_mut().query::<&Shell>().iter(app.world()).map(|s| s.side).collect();
    assert!(!shells.is_empty() && shells.iter().all(|s| *s == crate::alliance::NEUTRAL), "it fired, for its owner: {shells:?}");
}

#[test]
fn better_gunners_spread_less() {
    use crate::boarding::Skill;
    assert!(Skill::Elite.gunnery_vs_average() < 1.0 && 1.0 < Skill::Green.gunnery_vs_average());
}

#[test]
#[ignore = "needs imported assets"]
fn the_command_ship_holds_fire_until_an_enemy_is_clicked() {
    let mut app = asset_app();
    app.add_message::<Sfx>()
        .add_message::<Fired>()
        .add_message::<Hit>()
        .add_message::<Destroyed>()
        .add_message::<Detonate>()
        .add_message::<Shoot>()
        .add_message::<crate::combat::Tethered>()
        .add_message::<crate::decals::Scar>()
        .init_resource::<Time>()
        .init_resource::<FxLib>()
        .insert_resource(crate::testutil::lib())
        .insert_resource(SimRng::new(7))
        .init_resource::<crate::scenario::Difficulty>()
        .insert_resource(Look { mesh: default(), shell: default(), enemy_shell: default() })
        .init_resource::<crate::environment::Sensors>()
        .add_systems(PreUpdate, crate::environment::refresh_sensors)
        .add_systems(Update, (crate::tick_start.before(fire), fire, shells.after(fire)));
    let assets = app.world().resource::<AssetServer>().clone();
    let lib = crate::testutil::lib();
    let c = lib.index("Ship_Navy_Frigate");
    let ship = |side| Ship { heading: 0.0, ..Ship::new(c, side) };
    let spawn = |app: &mut App, side, x: f32| {
        let e = app.world_mut().spawn((Transform::from_xyz(x, 0.0, 0.0), ship(side), Health::new(&lib.classes[c]), Fires::default())).id();
        let states = spawn_guns(&mut app.world_mut().commands(), &assets, &lib, e, c);
        app.world_mut().entity_mut(e).insert(states);
        app.world_mut().flush();
        e
    };
    let me = spawn(&mut app, Side::Player, 0.0);
    app.world_mut().entity_mut(me).insert(PlayerShip);
    let enemy = spawn(&mut app, Side::Enemy, 60.0);
    let run = |app: &mut App| {
        for _ in 0..200 {
            app.world_mut().resource_mut::<Time>().advance_by(std::time::Duration::from_secs_f32(0.05));
            app.update();
        }
        app.world_mut().query::<&Shell>().iter(app.world()).any(|s| s.shooter == me)
    };
    assert!(!run(&mut app), "no auto-engage: an enemy in range is not a target until clicked");
    order_target(app.world_mut(), Some(enemy), None, ManualFire { auto: true, ..default() });
    assert!(run(&mut app), "the clicked enemy is engaged");
}

/// A human's secondary fires at its captain's target, as a computer ship does (the original gives it the computer captain's pick,
/// procyon-re Q4), not at the nearest enemy: here a nearer enemy on its other beam is left alone.
#[test]
#[ignore = "needs imported assets"]
fn a_humans_secondary_fires_at_its_captains_target_not_the_nearest_enemy() {
    let mut app = asset_app();
    app.add_message::<Sfx>()
        .add_message::<Fired>()
        .add_message::<Hit>()
        .add_message::<Destroyed>()
        .add_message::<Detonate>()
        .add_message::<Shoot>()
        .add_message::<crate::combat::Tethered>()
        .add_message::<crate::decals::Scar>()
        .init_resource::<Time>()
        .init_resource::<FxLib>()
        .insert_resource(crate::testutil::lib())
        .insert_resource(SimRng::new(7))
        .init_resource::<crate::scenario::Difficulty>()
        .insert_resource(Look { mesh: default(), shell: default(), enemy_shell: default() })
        .init_resource::<crate::environment::Sensors>()
        .add_systems(PreUpdate, crate::environment::refresh_sensors)
        .add_systems(Update, (crate::tick_start.before(fire), fire, shells.after(fire)));
    let assets = app.world().resource::<AssetServer>().clone();
    let lib = crate::testutil::lib();
    let c = lib.index("Ship_Navy_Frigate");
    let ship = |side| Ship { heading: 0.0, ..Ship::new(c, side) };
    let spawn = |app: &mut App, side, x: f32| {
        let e = app.world_mut().spawn((Transform::from_xyz(x, 0.0, 0.0), ship(side), Health::new(&lib.classes[c]), Fires::default())).id();
        let states = spawn_guns(&mut app.world_mut().commands(), &assets, &lib, e, c);
        app.world_mut().entity_mut(e).insert(states);
        app.world_mut().flush();
        e
    };
    // The human's command ship far off, its secondary between a near enemy (port beam) and its captain's target (starboard).
    let command = spawn(&mut app, Side::Player, 0.0);
    app.world_mut().entity_mut(command).insert(crate::commands::Commander(crate::commands::PlayerId(0)));
    let secondary = spawn(&mut app, Side::Player, 400.0);
    let near = spawn(&mut app, Side::Enemy, 350.0);
    let target = spawn(&mut app, Side::Enemy, 470.0);
    app.world_mut().get_mut::<crate::ship::TargetSlot>(secondary).unwrap().0 = Some(crate::ship::Held { target, age: 0.0, aim: Some(Vec3::ZERO), can_override: true });
    let mut aimed = std::collections::HashSet::new();
    for _ in 0..200 {
        app.world_mut().resource_mut::<Time>().advance_by(std::time::Duration::from_secs_f32(0.05));
        app.update();
        aimed.extend(app.world_mut().query::<&Shell>().iter(app.world()).filter(|s| s.shooter == secondary).filter_map(|s| s.target));
    }
    assert!(aimed.contains(&target), "the secondary engages its captain's target: {aimed:?}");
    assert!(!aimed.contains(&near), "and leaves the nearer enemy alone");
}

#[test]
#[ignore = "needs imported assets"]
fn a_skirmish_computer_ship_with_a_map_script_fires_at_its_captains_target() {
    let bullets = computer_ship_bullets(true);
    assert!(!bullets.is_empty(), "the computer ship engages its captain's target");
    // Its port harpoons face us at 60 units: they fire their first bullet, the ordinary harpoon, with the rest of the ship's guns.
    assert!(bullets.contains("Bullet_Harpoon"), "harpoon guns fire at will: {bullets:?}");
}

#[test]
#[ignore = "needs imported assets"]
fn a_ship_a_rule_has_hidden_keeps_firing() {
    // The original tests "hidden" only on a target: a hidden shooter keeps its AI and guns (#808), scanning with its own range (#954).
    assert!(!computer_ship_bullets(false).is_empty(), "a hidden ship with a hostile in range still fires");
}

/// The bullets an enemy Frigate 60 units off fires in 10 s at the player's Frigate, its captain's target, while a visible mate of the
/// same owner sits 80 units off the other beam; `visible` is the first Frigate's script visibility.
fn computer_ship_bullets(visible: bool) -> std::collections::HashSet<String> {
    let mut app = asset_app();
    app.add_message::<Sfx>()
        .add_message::<Fired>()
        .add_message::<Hit>()
        .add_message::<Destroyed>()
        .add_message::<Detonate>()
        .add_message::<Shoot>()
        .add_message::<crate::combat::Tethered>()
        .add_message::<crate::decals::Scar>()
        .init_resource::<Time>()
        .init_resource::<FxLib>()
        .insert_resource(crate::testutil::lib())
        .insert_resource(SimRng::new(7))
        .init_resource::<crate::scenario::Difficulty>()
        .insert_resource(Look { mesh: default(), shell: default(), enemy_shell: default() })
        .init_resource::<crate::environment::Sensors>()
        .add_systems(PreUpdate, crate::environment::refresh_sensors)
        .add_systems(Update, (crate::tick_start.before(fire), fire, shells.after(fire)));
    let assets = app.world().resource::<AssetServer>().clone();
    let lib = crate::testutil::lib();
    let c = lib.index("Ship_Navy_Frigate");
    let ship = |side| Ship { heading: 0.0, ..Ship::new(c, side) };
    let spawn = |app: &mut App, side, x: f32| {
        let e = app.world_mut().spawn((Transform::from_xyz(x, 0.0, 0.0), ship(side), Health::new(&lib.classes[c]), Fires::default())).id();
        let states = spawn_guns(&mut app.world_mut().commands(), &assets, &lib, e, c);
        app.world_mut().entity_mut(e).insert(states);
        app.world_mut().flush();
        e
    };
    let me = spawn(&mut app, Side::Player, 0.0);
    app.world_mut().entity_mut(me).insert(PlayerShip);
    // A skirmish map script tags every ship with MissionShip; there is no campaign Mission, so no rules AI sets its target.
    let enemy = spawn(&mut app, Side::Enemy, 60.0);
    app.world_mut().entity_mut(enemy).insert(crate::campaign::MissionShip { visible, ..default() });
    // A visible mate of the same owner (it shares no scan range since #954: the shooter's own reaches).
    let mate = spawn(&mut app, Side::Enemy, -80.0);
    app.world_mut().entity_mut(mate).insert(crate::campaign::MissionShip { visible: true, ..default() });
    app.world_mut().get_mut::<crate::ship::TargetSlot>(enemy).unwrap().0 = Some(crate::ship::Held { target: me, age: 0.0, aim: Some(Vec3::ZERO), can_override: true });
    let mut bullets = std::collections::HashSet::new();
    for _ in 0..200 {
        app.world_mut().resource_mut::<Time>().advance_by(std::time::Duration::from_secs_f32(0.05));
        app.update();
        bullets.extend(app.world_mut().query::<&Shell>().iter(app.world()).filter(|s| s.shooter == enemy).map(|s| s.bullet.clone()));
    }
    bullets
}

#[test]
#[ignore = "needs imported assets"]
fn the_command_ship_damages_a_clicked_hostile_skirmish_base() {
    let mut app = asset_app();
    app.add_message::<Sfx>()
        .add_message::<Fired>()
        .add_message::<Hit>()
        .add_message::<Destroyed>()
        .add_message::<Detonate>()
        .add_message::<Shoot>()
        .add_message::<crate::combat::Tethered>()
        .add_message::<crate::decals::Scar>()
        .init_resource::<Time>()
        .init_resource::<FxLib>()
        .insert_resource(crate::testutil::lib())
        .insert_resource(SimRng::new(7))
        .init_resource::<crate::scenario::Difficulty>()
        .insert_resource(Look { mesh: default(), shell: default(), enemy_shell: default() })
        .init_resource::<crate::environment::Sensors>()
        .add_systems(PreUpdate, crate::environment::refresh_sensors)
        .add_systems(Update, (crate::tick_start.before(fire), fire, shells.after(fire)));
    let assets = app.world().resource::<AssetServer>().clone();
    let lib = crate::testutil::lib();
    let c = lib.index("Ship_Navy_Frigate");
    let ship = |side| Ship { heading: 0.0, ..Ship::new(c, side) };
    let spawn = |app: &mut App, side, x: f32| {
        let e = app.world_mut().spawn((Transform::from_xyz(x, 0.0, 0.0), ship(side), Health::new(&lib.classes[c]), Fires::default())).id();
        let states = spawn_guns(&mut app.world_mut().commands(), &assets, &lib, e, c);
        app.world_mut().entity_mut(e).insert(states);
        app.world_mut().flush();
        e
    };
    let me = spawn(&mut app, Side::Player, 0.0);
    app.world_mut().entity_mut(me).insert(PlayerShip);
    let class = lib.index("Base_PirateMP");
    let base = app.world_mut().spawn((Transform::from_xyz(120.0, -27.0, 0.0), crate::campaign::MissionBase::new(1, Side::Enemy))).id();
    let states = spawn_guns(&mut app.world_mut().commands(), &assets, &lib, base, class);
    app.world_mut().entity_mut(base).insert((ArmedBase { class }, Health::new(&lib.classes[class]), states));
    app.world_mut().flush();
    order_target(app.world_mut(), Some(base), None, ManualFire { auto: true, ..default() });
    for _ in 0..600 {
        app.world_mut().resource_mut::<Time>().advance_by(std::time::Duration::from_secs_f32(0.05));
        app.update();
    }
    let hp = app.world().get::<Health>(base).unwrap();
    assert!(base_mission_damage(&lib.classes[class], hp) > 0.0, "shells at the clicked base must damage it");
}

#[derive(Resource, Default)]
struct Blasts(usize);

fn count_blasts(mut sfx: MessageReader<Sfx>, mut n: ResMut<Blasts>) {
    n.0 += sfx.read().filter(|s| s.name.starts_with("Explosion_Med")).count();
}

#[test]
#[ignore = "needs imported assets"]
fn a_destroyed_base_part_blasts() {
    let mut app = asset_app();
    app.add_message::<Sfx>()
        .add_message::<Fired>()
        .add_message::<Hit>()
        .add_message::<Destroyed>()
        .add_message::<Detonate>()
        .add_message::<Shoot>()
        .add_message::<crate::combat::Tethered>()
        .add_message::<crate::decals::Scar>()
        .init_resource::<Time>()
        .init_resource::<FxLib>()
        .insert_resource(crate::testutil::lib())
        .insert_resource(SimRng::new(7))
        .init_resource::<crate::scenario::Difficulty>()
        .insert_resource(Look { mesh: default(), shell: default(), enemy_shell: default() })
        .init_resource::<crate::environment::Sensors>()
        .add_systems(PreUpdate, crate::environment::refresh_sensors)
        .init_resource::<Blasts>()
        .add_systems(Update, (crate::tick_start.before(fire), fire, shells.after(fire), damage_fx.after(shells), count_blasts.after(damage_fx)));
    let assets = app.world().resource::<AssetServer>().clone();
    let lib = crate::testutil::lib();
    let c = lib.index("Ship_Navy_Frigate");
    let ship = |side| Ship { heading: 0.0, ..Ship::new(c, side) };
    let spawn = |app: &mut App, side, x: f32| {
        let e = app.world_mut().spawn((Transform::from_xyz(x, 0.0, 0.0), ship(side), Health::new(&lib.classes[c]), Fires::default())).id();
        let states = spawn_guns(&mut app.world_mut().commands(), &assets, &lib, e, c);
        app.world_mut().entity_mut(e).insert(states);
        app.world_mut().flush();
        e
    };
    let me = spawn(&mut app, Side::Player, 0.0);
    app.world_mut().entity_mut(me).insert(PlayerShip);
    let class = lib.index("Base_PirateMP");
    let base = app.world_mut().spawn((Transform::from_xyz(120.0, -27.0, 0.0), crate::campaign::MissionBase::new(1, Side::Enemy))).id();
    let states = spawn_guns(&mut app.world_mut().commands(), &assets, &lib, base, class);
    app.world_mut().entity_mut(base).insert((ArmedBase { class }, Health::new(&lib.classes[class]), DamageFx::new(&lib.classes[class]), states));
    app.world_mut().flush();
    for (h, sec) in app.world_mut().get_mut::<Health>(base).unwrap().sections.iter_mut().zip(&lib.classes[class].sections) {
        if sec.mission {
            *h = h.min(1.0);
        }
    }
    order_target(app.world_mut(), Some(base), None, ManualFire { auto: true, ..default() });
    for _ in 0..600 {
        app.world_mut().resource_mut::<Time>().advance_by(std::time::Duration::from_secs_f32(0.05));
        app.update();
    }
    assert!(app.world().resource::<Blasts>().0 > 0, "a destroyed base part blasts");
}

#[test]
#[ignore = "needs imported assets"]
fn ship_hit_rules() {
    let lib = crate::testutil::lib();
    let class = &lib.classes[lib.index("Ship_Navy_Cutter")];
    let stern = class.sections.iter().position(|s| s.vital && s.core_pct == 45.0).unwrap();
    let sure_fire: [f32; 5] = [10.0, 10.0, 0.0, 1.0, 3.0];
    let ship = Profile { burns: true, crew: 0.125 };
    let mut rng = Rng::new(7);
    let mut hit = |hp: &mut Health, invuln: f32, kind: Profile| apply_hit(class, hp, stern, &|_| sure_fire, invuln, kind, &mut rng);
    // Invulnerable: no damage, no fire, no core loss.
    let mut hp = Health::new(class);
    let out = hit(&mut hp, 1.0, ship);
    assert!(out.fire.is_none() && !out.fallen.contains(&stern) && hp.sections[stern] == class.sections[stern].hp && hp.core == class.core_hp);
    // A live section takes damage and starts a fire; nothing burns that cannot.
    let out = hit(&mut hp, 0.0, ship);
    assert_eq!((out.fire, out.fallen.contains(&stern), hp.sections[stern]), (Some(3.0), false, class.sections[stern].hp - 10.0));
    assert!(hit(&mut hp, 0.0, Profile::UNCREWED).fire.is_none());
    // The killing hit reports the loss, and a hit on the destroyed vital section bleeds the core (10 x 45% = 4.5, rounded).
    hp.sections[stern] = 5.0;
    let out = hit(&mut hp, 0.0, ship);
    assert!(out.fallen.contains(&stern) && out.fire.is_none() && hp.sections[stern] == 0.0);
    let core = hp.core;
    let out = hit(&mut hp, 0.0, ship);
    assert!(!out.fallen.contains(&stern) && hp.core < core);
    // Partial invulnerability is a floor (mission 4's towed tender at 0.1): a hit that would cross it is dropped whole, so the
    // section stays above it, not on it.
    let mut hp = Health::new(class);
    let floor = 0.1 * class.sections[stern].hp;
    hp.sections[stern] = floor + 15.0;
    hit(&mut hp, 0.1, ship);
    assert_eq!(hp.sections[stern], floor + 5.0, "a hit above the floor lands whole");
    hit(&mut hp, 0.1, ship);
    assert_eq!(hp.sections[stern], floor + 5.0, "a hit that would cross the floor is dropped whole");
    // The core too: a dead vital section bleeds it while the bleed stays above the floor, and not past it.
    hp.sections[stern] = 0.0;
    hp.core = 0.1 * class.core_hp + 6.0;
    hit(&mut hp, 0.1, ship);
    assert_eq!(hp.core, 0.1 * class.core_hp + 1.0, "5 off the core");
    hit(&mut hp, 0.1, ship);
    assert_eq!(hp.core, 0.1 * class.core_hp + 1.0, "the next bleed would cross it: dropped");
    // The floor holds every section, the spill's included: a protected ship keeps its sails, helm and guns.
    let mut hp = Health::new(class);
    for _ in 0..200 {
        hit(&mut hp, 0.1, ship);
    }
    for (h, sec) in hp.sections.iter().zip(&class.sections) {
        assert!(*h >= 0.1 * sec.hp - 1e-3, "{} fell below the floor: {h} of {}", sec.label, sec.hp);
    }
}

/// #950 Tests: a spill rolls afresh on each neighbour's own material, 0.4 of the roll a level, rounded to whole hit points; a section
/// at 0 takes nothing, and the hit walks on from it.
#[test]
fn a_spill_rolls_afresh_on_each_neighbours_material() {
    let mut class = crate::fixed_tests::synthetic_class();
    let section = |material: &str, adjacent: Vec<usize>| crate::data::Section { hp: 100.0, material: material.into(), adjacent, ..default() };
    // 0 - 1 - 2: wood, then iron, then cloth.
    class.sections = vec![section("Wood", vec![1]), section("Iron", vec![0, 2]), section("Cloth", vec![1])];
    let mut hp = Health::new(&class);
    hp.sections[0] = 0.0;
    hp.sections[1] = 0.0;
    let table = |sec: &crate::data::Section| match material_key(&sec.material) {
        "Wood" => [10.0, 10.0, 0.0, 0.0, 0.0],
        "Iron" => [50.0, 50.0, 0.0, 0.0, 0.0],
        _ => [30.0, 30.0, 0.0, 0.0, 0.0],
    };
    apply_hit(&class, &mut hp, 0, &table, 0.0, Profile::UNCREWED, &mut Rng::default());
    // The dead iron section takes nothing; the cloth one two levels on takes 0.16 x its own 30, rounded: 5.
    assert_eq!(hp.sections, vec![0.0, 0.0, 95.0]);
}

/// #950 Tests: the critical roll is (1 - crew factor) x the bullet's chance for the material, on a section with a critical list; a
/// section that reaches 0 always yields one, and a section with no list never does.
#[test]
fn a_critical_follows_the_roll_or_the_section_reaching_0() {
    let mut class = crate::fixed_tests::synthetic_class();
    let section = |criticals: Vec<String>| crate::data::Section { hp: 100.0, material: "Wood".into(), criticals, ..default() };
    class.sections = vec![section(vec!["Rudder Linkage".into()]), section(vec![])];
    let crits = |k: usize, chance: f32, crew: f32, left: f32| {
        let mut hp = Health::new(&class);
        hp.sections[k] = left;
        let kind = Profile { burns: false, crew };
        apply_hit(&class, &mut hp, k, &|_| [10.0, 10.0, chance, 0.0, 0.0], 0.0, kind, &mut Rng::default()).criticals
    };
    assert_eq!(crits(0, 1.0, 0.0, 100.0), vec![(0, 0)], "a sure roll");
    assert!(crits(0, 0.0, 0.0, 100.0).is_empty(), "no chance, the section stands");
    assert!(crits(0, 1.0, 1.0, 100.0).is_empty(), "a crew factor of 1 cancels the chance");
    assert_eq!(crits(0, 0.0, 0.0, 10.0), vec![(0, 0)], "the section reaches 0: a critical whatever the roll");
    assert!(crits(1, 1.0, 0.0, 10.0).is_empty(), "no critical list, no critical");
    let mean = |crew: f32| {
        (0..400)
            .filter(|i| {
                !apply_hit(&class, &mut Health::new(&class), 0, &|_| [1.0, 1.0, 0.5, 0.0, 0.0], 0.0, Profile { burns: false, crew }, &mut Rng::new(*i + 1)).criticals.is_empty()
            })
            .count()
    };
    assert!(mean(0.5) < mean(0.0), "the engineers lower the chance: {} vs {}", mean(0.5), mean(0.0));
}

#[test]
fn segment_distance_clamps_to_the_ends() {
    let (a, b) = (Vec3::ZERO, Vec3::X * 10.0);
    assert_eq!(segment_distance(Vec3::new(5.0, 3.0, 0.0), a, b), 3.0);
    assert_eq!(segment_distance(Vec3::new(-4.0, 3.0, 0.0), a, b), 5.0);
    assert_eq!(segment_distance(Vec3::Y, a, a), 1.0);
}

#[test]
#[ignore = "needs imported assets"]
fn core_bleed_scales_with_destroyed_vital_sections() {
    let lib = crate::testutil::lib();
    let class = &lib.classes[lib.index("Ship_Navy_Cutter")];
    let mut hp = Health::new(class);
    assert_eq!(core_bleed(class, &hp, 40.0), 0.0);
    let stern = class.sections.iter().position(|s| s.vital && s.core_pct == 45.0).unwrap();
    hp.sections[stern] = 0.0;
    assert_eq!(core_bleed(class, &hp, 40.0), 18.0); // 40 x 45%
}

#[test]
#[ignore = "needs imported assets"]
fn bank_recharge_follows_the_slowest_live_gun() {
    let lib = crate::testutil::lib();
    let ci = lib.index("Ship_Navy_Cutter");
    let class = &lib.classes[ci];
    let bank = class.mounts[0].bank;
    let gun = |name: &str, cooldown| GunState {
        gun: name.into(),
        root: Entity::PLACEHOLDER,
        cooldown,
        burst_left: 0,
        burst_timer: 0.0,
        base: Entity::PLACEHOLDER,
        barrel: Entity::PLACEHOLDER,
        muzzles: vec![],
        yaw: 0.0,
        pitch: 0.0,
        aligned: false,
        was_aligned: false,
        lob_wait: None,
        in_range: false,
        dev: 0.0,
        beam: Default::default(),
        request: Default::default(),
        rock_ask: false,
    };
    let health = Health::new(class);
    let mut g = GunStates(class.mounts.iter().map(|m| gun(&m.gun, 0.0)).collect());
    assert_eq!(bank_recharge(&lib, &g, class, &health, bank), 1.0);
    let reload = lib.guns[&class.mounts[0].gun].reload;
    g.0[0].cooldown = reload / 4.0;
    assert!((bank_recharge(&lib, &g, class, &health, bank) - 0.75).abs() < 1e-4);
    assert_eq!(bank_recharge(&lib, &g, class, &health, 99), 0.0, "no live gun in the bank");
}
#[test]
#[ignore = "needs imported assets"]
fn every_gun_has_a_panel_icon_and_pd_is_hidden() {
    let hud: serde_json::Value = crate::data::read_json(&assets_dir().join("hud/hud.json"));
    let (g, _) = load_weapons(assets_dir());
    for name in g.keys() {
        assert!(hud.get(&g[name].icon).is_some(), "{name} -> {} missing", g[name].icon);
    }
    assert!(g["Gun_Lancer_PD_Light"].point_defense);
}
#[test]
#[ignore = "needs imported assets"]
fn port_and_starboard_sections_sit_on_their_own_side() {
    let (g, _) = load_weapons(assets_dir());
    for name in ["Ship_Pirate_Schooner", "Ship_Navy_Frigate", "Ship_Navy_Cutter"] {
        let c = load_class(assets_dir(), name, &g);
        for s in &c.sections {
            let cx = (s.min.x + s.max.x) / 2.0;
            println!("{name} {} x {:.1}..{:.1}", s.label, s.min.x, s.max.x);
            if s.label.to_lowercase().contains("port") && !s.label.to_lowercase().contains("starboard") {
                assert!(cx < 0.0, "{name} {} on the wrong side", s.label);
            }
            if s.label.to_lowercase().contains("starboard") {
                assert!(cx > 0.0, "{name} {} on the wrong side", s.label);
            }
        }
    }
}
#[test]
fn slow_projectile_intercepts_crossing_and_receding_targets() {
    let d = Vec3::new(0.0, 0.0, -100.0);
    for velocity in [Vec3::ZERO, Vec3::X * 10.0, Vec3::NEG_Z * 10.0, Vec3::Z * 22.0] {
        let t = intercept_time(d, velocity, 22.0).unwrap();
        assert!(((d + velocity * t).length() - 22.0 * t).abs() < 0.001);
    }
    assert_eq!(intercept_time(d, Vec3::NEG_Z * 30.0, 22.0), None);
    assert_eq!(intercept_time(Vec3::ZERO, Vec3::ZERO, 22.0), Some(0.0));
}
#[test]
#[ignore = "needs imported assets"]
fn point_defence_wears_a_torpedo_down_instead_of_one_shot_kills() {
    let lib = crate::testutil::lib();
    let torpedo = lib.bullets["Bullet_Torpedo"].hitpoints;
    let bolts = |gun: &str| {
        let bolt = lib.bullets[&lib.guns[gun].bullet].hitpoints;
        let mut hp = torpedo;
        (1..).find(|_| wear_down(&mut hp, bolt)).unwrap()
    };
    assert_eq!(torpedo, 16.0);
    assert_eq!(bolts("Gun_Lancer_PD_Light"), 16, "light PD bolts (1 HP) need sixteen hits");
    assert_eq!(bolts("Gun_Lancer_PD_Med"), 8, "medium PD bolts (2 HP) need eight hits");
}

#[test]
#[ignore = "needs imported assets"]
fn torpedo_guidance_launch_coast_and_moving_target_intercept() {
    let lib = crate::testutil::lib();
    let physics = lib.bullets["Bullet_Torpedo"].physics.as_ref().unwrap();
    assert!((physics.max_speed - 20.833334).abs() < 0.001);
    let (mut p, mut v, mut spin) = (Vec3::ZERO, Vec3::NEG_Z * 22.0, 0.0);
    let target_class = &lib.classes[lib.index("Ship_Pirate_Schooner")];
    let target_rotation = Quat::from_rotation_y(-std::f32::consts::FRAC_PI_2);
    let mut target = Vec3::new(15.0, target_class.homing_point.y, -80.0);
    let target_velocity = Vec3::X * 4.0;
    p = guide_torpedo(p, &mut v, &mut spin, 0.0, Some((target, target_velocity)), true, physics, 0.5);
    assert_eq!(p.x, 0.0, "no steering during launch coast");
    assert_eq!(p.y, 0.0);
    let mut closest = f32::INFINITY;
    let mut hit = false;
    for i in 0..900 {
        let dt = 1.0 / 60.0;
        target += target_velocity * dt;
        let previous = p;
        p = guide_torpedo(p, &mut v, &mut spin, 0.5 + i as f32 * dt, Some((target, target_velocity)), true, physics, dt);
        let inverse = Transform::from_translation(target - target_rotation * target_class.homing_point).with_rotation(target_rotation).to_matrix().inverse();
        hit |= target_class.sections.iter().any(|s| seg_mesh(inverse.transform_point3(previous), inverse.transform_point3(p), s).is_some());
        closest = closest.min(p.distance(target));
        assert!(p.is_finite() && v.is_finite() && spin.is_finite());
    }
    assert!(hit, "torpedo must intersect the moving target's authored hull; closest homing-point distance: {closest}");
    let old_y = p.y;
    let next = guide_torpedo(p, &mut v, &mut spin, 16.0, None, true, physics, 0.1);
    assert_eq!(next.y, old_y, "lost target must stop altitude tracking");
    // A torpedo that lost its target keeps its thrust and flies straight on (#712): it never comes to rest.
    spin = 0.0;
    let (before, heading) = (v.with_y(0.0).length(), crate::geom::heading_of(v));
    let mut q = p;
    for i in 0..100 {
        q = guide_torpedo(q, &mut v, &mut spin, 20.0 + i as f32 * 0.1, None, true, physics, 0.1);
    }
    assert!(before > 1.0 && v.with_y(0.0).length() >= before * 0.99, "a torpedo with no target keeps its speed ({before} -> {})", v.length());
    assert!(crate::angdiff(crate::geom::heading_of(v), heading).abs() < 1e-3, "and its heading");
    assert!(q.distance(p) > before * 5.0, "and flies on");
}

#[test]
#[ignore = "needs imported assets"]
fn model_hardpoints_are_loaded_in_bevy_axes() {
    let lib = crate::testutil::lib();
    let class = &lib.classes[lib.index("Ship_Navy_Torpedo")];
    // The homing point hangs under the scene root, so it keeps its own height (0.86) in the model frame (docs/re/scenery-placement.md "Ship models").
    assert!((class.homing_point.y - 0.86).abs() < 0.001);
    assert!(class.tow_points[0].z > 0.0 && class.tow_points[1].z < 0.0);
}

#[test]
fn torpedo_aim_and_launch_do_not_inherit_shooter_motion() {
    let offset = Vec3::new(15.0, 3.0, -80.0);
    let target_velocity = Vec3::X * 5.0;
    let aimed = aim_offset(offset, target_velocity, 22.0, true);
    let velocity = launch_velocity(aimed.normalize(), 22.0, true);
    assert!((velocity.length() - 22.0).abs() < 1e-5);
    assert_eq!(velocity.y, 0.0);
    let time = intercept_time(offset.with_y(0.0), target_velocity, 22.0).unwrap();
    assert!((velocity * time - (offset.with_y(0.0) + target_velocity * time)).length() < 1e-4);
    let unreachable = aim_offset(offset, Vec3::NEG_Z * 30.0, 22.0, true);
    assert_eq!(unreachable, offset.with_y(0.0), "unreachable targets do not produce runaway lead");
}

/// Retail damage control (refit-resupply.md#crew-damage-control): riggers mend the most damaged sail +3 per successful
/// roll; engineers mend the most damaged hull by floor(10 x mean engineering x material factor).
#[test]
#[ignore = "needs imported assets"]
fn crew_damage_control_follows_riggers_and_engineers() {
    let lib = crate::testutil::lib();
    let class = &lib.classes[lib.index("Ship_Navy_ManOWar")];
    let full: Vec<f32> = class.sections.iter().map(|s| s.hp).collect();
    let sails: Vec<usize> = (0..full.len()).filter(|&i| class.sections[i].material.contains("Cloth")).collect();
    let hulls: Vec<usize> = (0..full.len()).filter(|i| !sails.contains(i)).collect();
    let mut hp = full.clone();
    hp[sails[0]] -= 30.0;
    hp[sails[1]] *= 0.5; // most damaged sail
    hp[sails[2]] = 0.0; // destroyed sails stay down
    hp[hulls[1]] -= 50.0;
    hp[hulls[2]] *= 0.5; // most damaged hull
    let mut always = || 0.0;
    // Run 10: eight riggers averaging 8.25 of 10, seven successes -> +21 on one sail.
    damage_control(class, &mut hp, &[], &[0.9, 0.9, 0.8, 0.8, 0.8, 0.8, 0.8, 0.0], &mut always);
    assert_eq!(hp[sails[1]], full[sails[1]] * 0.5 + 21.0);
    assert_eq!((hp[sails[0]], hp[sails[2]]), (full[sails[0]] - 30.0, 0.0));
    // Run 9: engineers 9, 7, 7 -> c = 0.767 -> +7 on the most damaged wood section.
    damage_control(class, &mut hp, &[0.9, 0.7, 0.7], &[], &mut always);
    assert_eq!(hp[hulls[2]], full[hulls[2]] * 0.5 + 7.0);
    assert_eq!(hp[hulls[1]], full[hulls[1]] - 50.0);
    // A failed roll mends nothing; repairs stop at the maximum.
    let before = hp.clone();
    damage_control(class, &mut hp, &[0.5], &[0.5], &mut || 0.99);
    assert_eq!(hp, before);
    let mut nearly = full.clone();
    nearly[sails[3]] -= 1.0;
    damage_control(class, &mut nearly, &[], &[1.0; 8], &mut always);
    assert_eq!(nearly, full);
}

/// #792: crew damage control runs every `CREW_REPAIR_TICK` of battle time, counted from the battle's start. A clock kept across the
/// time before a battle (the lobby before #840 gated the tick, or the last battle before a restart) puts the repair rolls (battle
/// stream draws) on other ticks on each machine of a match or in a replay: a desync once a ship is damaged. Two battles alike but
/// for the passes before their start must draw alike: the clock restarts at a battle start.
#[test]
#[ignore = "needs imported assets"]
fn crew_repair_rolls_restart_at_each_battle_start() {
    let rolls = |passes_before_start: u32| {
        let mut app = App::new();
        app.insert_resource(crate::testutil::lib()).insert_resource(Time::<()>::default()).init_resource::<SimRng>().add_systems(Update, crew_repair);
        let tick = |app: &mut App| {
            app.world_mut().resource_mut::<Time>().advance_by(crate::BATTLE_TICK);
            app.update();
        };
        for _ in 0..passes_before_start {
            tick(&mut app);
        }
        crate::scenario::reset_sim(app.world_mut());
        let lib = crate::testutil::lib();
        let class = lib.index("Ship_Navy_ManOWar");
        let mut hp = Health::new(&lib.classes[class]);
        let sail = lib.classes[class].sections.iter().position(|s| s.material.contains("Cloth")).unwrap();
        hp.sections[sail] *= 0.5;
        app.world_mut().spawn((crate::scenario::SpawnIndex(0), Ship::new(class, crate::Side::Enemy), hp));
        (0..800)
            .map(|_| {
                tick(&mut app);
                app.world().resource::<SimRng>().states()[0]
            })
            .collect::<Vec<_>>()
    };
    let fresh = rolls(0);
    assert_ne!(fresh.first(), fresh.last(), "the damaged sail is never repaired: the test sees nothing");
    assert!(rolls(48) == fresh, "the repair rolls depend on the time before the battle");
}

/// Computer ships mended reinforced wood by 5 and iron by 2 per tick in the retail 1-vs-1 runs (their crew was not logged).
/// The hull step is floor(10 x c x material factor) with c the mean engineering, leadership bonus included: that is 5 and 2
/// for any c from 0.746 to 0.895, which a rating-7 engineer (the rating the computer fleets almost always hire) reaches with
/// either leadership bonus, and which neither a rating-9 engineer with bonuses (c = 1, 6 and 3) nor a rating-7 one without any
/// (4 and 2) gives.
#[test]
#[ignore = "needs imported assets"]
fn computer_engineers_reproduce_the_measured_hull_repair() {
    let lib = crate::testutil::lib();
    let class = &lib.classes[lib.index("Ship_Pirate_Barque")];
    let find = |m: &str| class.sections.iter().position(|s| s.material.to_lowercase().contains(m)).unwrap();
    let (reinforced, iron) = (find("reinforced"), find("iron"));
    let step = |c: f32, sec: usize| {
        let mut hp: Vec<f32> = class.sections.iter().map(|s| s.hp).collect();
        hp[sec] -= 60.0;
        let before = hp[sec];
        damage_control(class, &mut hp, &[c], &[], &mut || 0.0);
        hp[sec] - before
    };
    for c in [0.75, 0.8, 0.85] {
        assert_eq!((step(c, reinforced), step(c, iron)), (5.0, 2.0), "engineer value {c}");
    }
    assert_eq!((step(0.7, reinforced), step(0.7, iron)), (4.0, 2.0), "rating 7, no bonus");
    assert_eq!((step(1.0, reinforced), step(1.0, iron)), (6.0, 3.0), "rating 9 with bonuses");
}

/// A placed computer ship repairs with its level's generic crew (every slot one crewman rated 3 / 6 / 8), a skirmish computer
/// ship with the crew it was bought, an empty slot a rating-1 hand: nothing is the old flat 0.75 any more.
#[test]
#[ignore = "needs imported assets"]
fn computer_ships_use_their_own_crew_for_repair() {
    use crate::boarding::Skill;
    let lib = crate::testutil::lib();
    let c = lib.index("Ship_Pirate_Barque");
    let class = &lib.classes[c];
    use crate::crew_arms::CrewArms;
    let slots = |skill: Skill, role: usize| {
        let generic = CrewArms::generic(skill).posts(class);
        damage::crew_slots(crate::scenario::SpawnIndex(0), class, Some(&generic), role, "engineering")
    };
    let (green, elite) = (slots(Skill::Green, 4), slots(Skill::Elite, 5));
    assert!(!green.is_empty() && green.iter().all(|v| (0.3..=0.45).contains(v)), "green engineers {green:?}");
    assert!(!elite.is_empty() && elite.iter().all(|v| (0.8..=1.0).contains(v)), "elite riggers {elite:?}");
    // A record without a generic crew seats only its named crew: empty posts hold rating-1 hands.
    let empty = CrewArms::default().posts(class);
    assert!(empty.0.iter().all(Vec::is_empty));
    // The generic crewman is the hull's faction's (#719): a Pirate hull carries the Pirate crew, a Procyon hull the Procyon one.
    let crewman = |name: &str| CrewArms::generic(Skill::Elite).posts(&lib.classes[lib.index(name)]).0[1].first().cloned();
    assert_eq!(crewman("Ship_Pirate_Barque").as_deref(), Some("Crew_General_Pirate_Elite"));
    assert_eq!(crewman("Ship_Procyon_Submersible").as_deref(), Some("Crew_General_Procyon_Elite"));
    assert_eq!(crewman("Ship_Navy_Cutter").as_deref(), Some("Crew_General_Navy_Elite"));
    // A computer ship without a crew record carries rating-1 hands in every slot.
    let none = damage::crew_slots(crate::scenario::SpawnIndex(0), class, None, 4, "engineering");
    assert!(none.iter().all(|v| (*v - 0.1).abs() < 1e-6));
}

/// The gunner's skill sets the spread factor of every ship, computer or not: 1 - 0.8 x skill (docs/re/gunnery.md#gunners).
#[test]
fn spread_factor_follows_the_gunners_skill() {
    use gunnery::gunner_accuracy;
    assert!((gunner_accuracy(crate::crew_arms::DEFAULT_HAND) - 0.92).abs() < 1e-6, "a rating-1 hand");
    assert!((gunner_accuracy(0.7) - 0.44).abs() < 1e-6);
    assert!((gunner_accuracy(0.9) - 0.28).abs() < 1e-6);
    assert!((gunner_accuracy(1.3) - 0.2).abs() < 1e-6, "skill plus bonus is clamped to 1");
}

/// Retail fire-fighting (docs/re/effects.md#fire): each tick the crew puts out the sum of every member's leadership; an
/// unmanned gunner, engineer or rigger post counts the first mates again; other empty posts add nothing.
#[test]
fn fire_fighting_sums_crew_leadership() {
    let hands = |n: usize| vec![0.1; n];
    // Default Cutter (5 gunners, captain, first mate, navigator, engineer, 2 riggers, fighter, no lookout): 12 x 0.1.
    let cutter = [hands(5), hands(1), hands(1), hands(1), hands(1), hands(2), hands(1), vec![]];
    assert!((fire_fighting(&cutter) - 1.2).abs() < 1e-5);
    // Empty gunner, engineer and rigger posts count the first mate (0.9) again; empty navigator/fighter/lookout posts add nothing.
    let short = [vec![], vec![0.5], vec![0.9], vec![], vec![], vec![], vec![], vec![]];
    assert!((fire_fighting(&short) - (0.5 + 0.9 * 4.0)).abs() < 1e-5);
    assert_eq!(fire_fighting(&[vec![1.5], vec![], vec![], vec![], vec![], vec![], vec![], vec![]]), 1.0);
}

/// Retail shells (docs/re/gunnery.md#shell-gravity): gravity MuzzleSpeed^2 / (sqrt(2) * MaximumRange) per gun, launch speed
/// MuzzleSpeed in the world frame whatever the shooter's motion, lead from the target's velocity alone.
#[test]
#[ignore = "needs imported assets"]
fn shells_match_measured_retail_ballistics() {
    let (guns, _) = load_weapons(assets_dir());
    // gun, measured gravity (median of repeated retail shells)
    for (gun, measured) in [
        ("Gun_StarMortar", 1.263),
        ("Gun_CannonBall_Heavy", 3.231),
        ("Gun_CannonBall_Med", 4.184),
        ("Gun_Carronade_Med", 4.908),
        ("Gun_CannonBall_Light", 6.269),
        ("Gun_Carronade_Light", 6.355),
        ("Gun_Gattling_Light", 28.5),
    ] {
        let g = guns[gun].shell_gravity();
        assert!((g / measured - 1.0).abs() < 0.015, "{gun}: {g} vs measured {measured}");
    }
    assert_eq!(guns["Gun_Lancer_PD_Light"].shell_gravity(), 0.0, "lancers fly straight");
    // Burst cycle (start to start): gattling 3 s + 7 x 0.15 s, measured 3.98-4.17 s; medium cannon 9.0 s, measured 8.96-8.99 s.
    assert!((guns["Gun_Gattling_Light"].burst_cycle() - 4.05).abs() < 1e-4);
    assert_eq!(guns["Gun_CannonBall_Med"].burst_cycle(), 9.0);
    let v = launch_velocity(Vec3::NEG_Z, 40.0, false);
    assert_eq!(v, Vec3::NEG_Z * 40.0, "no shooter velocity added");
    let d = Vec3::new(0.0, 0.0, -100.0);
    assert_eq!(aim_offset(d, Vec3::X * 5.0, 40.0, false), d + Vec3::X * 12.5);
    // A medium cannon aimed by `aim` lands on a point 200 units off at the measured gravity.
    let g = guns["Gun_CannonBall_Med"].shell_gravity();
    let target = Vec3::new(120.0, -3.0, -160.0);
    let (mut p, mut vel, dt) = (Vec3::ZERO, aim(target, 40.0, g) * 40.0, 0.0005);
    while Vec2::new(p.x, p.z).length() < Vec2::new(target.x, target.z).length() {
        vel.y -= g * dt;
        p += vel * dt;
    }
    assert!(p.distance(target) < 0.3, "landed {p} for {target}");
}

#[test]
#[ignore = "needs imported assets"]
fn the_procyon_man_o_war_rear_heavy_lancer_covers_only_the_aft_half() {
    let (guns, _) = load_weapons(assets_dir());
    let class = load_class(assets_dir(), "Ship_Procyon_ManOWar", &guns);
    let mount = class.mounts.iter().find(|m| m.gun == "Gun_Lancer_Heavy").unwrap();
    let local = |dir: Vec3| mount.rot.inverse() * dir;
    // Bevy -Z is the bow (#706: retail fires it only into the 180 degrees behind the ship).
    assert!(crate::geom::arc_covers(local(Vec3::Z), mount.arc));
    assert!(crate::geom::arc_covers(local(Vec3::new(0.9, 0.0, 1.0)), mount.arc));
    assert!(!crate::geom::arc_covers(local(Vec3::NEG_Z), mount.arc));
    assert!(!crate::geom::arc_covers(local(Vec3::new(-0.9, 0.0, -1.0)), mount.arc));
}

#[test]
#[ignore = "needs imported assets"]
fn retail_torpedo_arc_body_and_hull_collision() {
    let (guns, bullets) = load_weapons(assets_dir());
    let torpedo = load_class(assets_dir(), "Ship_Navy_Torpedo", &guns);
    let launcher = torpedo.mounts.iter().find(|m| m.gun == "Gun_Torpedo").unwrap();
    assert!((launcher.arc / 2.0 - 22.5f32.to_radians()).abs() < 0.00001);
    assert!(10.0f32.to_radians() < launcher.arc / 2.0);
    let glb = bullets["Bullet_Torpedo"].glb.as_ref().unwrap();
    assert!(assets_dir().join(crate::data::model(glb)).is_file());
    let target = load_class(assets_dir(), "Ship_Pirate_Schooner", &guns);
    let start = target.centre + Vec3::Z * 100.0;
    assert!(target.sections.iter().any(|s| seg_mesh(start, target.centre, s).is_some()));
}

/// The lay-mines routine (docs/re/gunnery.md#mine-laying): 10 s spells, 20 s apart while moving, back to back with an enemy
/// within 50 units, never without a hostile ship.
#[test]
fn mine_laying_spells() {
    let run = |hostile: bool, speed: f32, nearest: f32, secs: f32| {
        let mut m = MineLaying::default();
        (0..(secs * 10.0) as usize).map(|_| m.step(0.1, hostile, speed, nearest)).collect::<Vec<_>>()
    };
    let at = |v: &[bool], s: f32| v[(s * 10.0) as usize - 1];
    let moving = run(true, 5.0, f32::MAX, 70.0);
    assert!(!at(&moving, 19.8) && at(&moving, 20.3) && at(&moving, 29.8) && !at(&moving, 30.5));
    assert!(!at(&moving, 49.8) && at(&moving, 50.3) && !at(&moving, 61.0));
    assert!(run(true, 0.5, f32::MAX, 70.0).iter().all(|on| !on), "a still ship with no enemy close lays nothing");
    let close = run(true, 0.0, 30.0, 25.0);
    assert!(at(&close, 0.1) && at(&close, 10.0) && at(&close, 10.3) && at(&close, 25.0));
    assert!(run(false, 5.0, 30.0, 70.0).iter().all(|on| !on));
}

/// A ship frozen by an NIS (speed 0) keeps its engine order but shows no exhaust; it shows once the ship moves.
#[test]
#[ignore = "needs imported assets"]
fn engine_exhaust_needs_motion_not_just_an_order() {
    let mut app = App::new();
    // Updates are long (virtual time caps them at 0.25 s): the speed fraction reaches the exhaust once a second.
    app.add_plugins(MinimalPlugins)
        .insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(std::time::Duration::from_millis(1100)))
        .init_resource::<FxLib>()
        .insert_resource(crate::testutil::lib())
        .add_systems(Update, engine_rate);
    let lib = crate::testutil::lib();
    let c = lib.index("Ship_Navy_Torpedo");
    let ship = Ship { heading: 0.0, order: EngineOrder::Full, ..Ship::new(c, Side::Player) };
    let s = app.world_mut().spawn((Transform::default(), ship, Health::new(&lib.classes[c]))).id();
    let fx = app.world_mut().resource_scope(|world, fxl: Mut<FxLib>| {
        spawn_engines(&mut world.commands(), &fxl, &lib, s, c, Transform::default());
        world.flush();
        world.query_filtered::<Entity, With<Engine>>().iter(world).next().expect("engine effect")
    });
    app.update();
    assert!(!app.world().get::<fx::Fx>(fx).unwrap().emitting, "stopped ship with an engine order");
    app.world_mut().get_mut::<Ship>(s).unwrap().speed = 5.0;
    (0..6).for_each(|_| app.update()); // virtual time moves at most 0.25 s per update
    assert!(app.world().get::<fx::Fx>(fx).unwrap().emitting);
}

/// Side-facing point-defence lancers face away from the keel: they hang upside down (rolled about the bow axis) and used to
/// face inward.
#[test]
#[ignore = "needs imported assets"]
fn side_point_defence_faces_outward() {
    let (guns, _) = load_weapons(assets_dir());
    for ship in ["Ship_Navy_ManOWar", "Ship_Navy_Cutter", "Ship_Navy_Heavy_Escort", "Ship_Pirate_Galleon"] {
        let class = load_class(assets_dir(), ship, &guns);
        let mut side_lancers = 0;
        for m in class.mounts.iter().filter(|m| m.gun.contains("PD") && m.pos.x.abs() > 0.2 && (m.rot * Vec3::NEG_Z).x.abs() > 0.5) {
            side_lancers += 1;
            assert!((m.rot * Vec3::NEG_Z).x * m.pos.x > 0.0, "{ship}: {} at x {} faces {:?}", m.gun, m.pos.x, m.rot * Vec3::NEG_Z);
        }
        assert!(side_lancers >= 2, "{ship}");
    }
}

/// A cannonball flying into an enemy hull goes through `shells` -> `hit_ship`: a Hit message, section damage and the shell gone. It
/// carries a line (`Tether`, as a grappling harpoon does), so the hit is also reported with the struck ship and point (`Tethered`).
#[test]
#[ignore = "needs imported assets"]
fn shell_into_a_hull_damages_it_and_reports_the_hit() {
    let mut app = App::new();
    let lib = crate::testutil::lib();
    let c = lib.index("Ship_Navy_Torpedo");
    app.add_plugins((TaskPoolPlugin::default(), AssetPlugin::default()))
        .init_resource::<Time>()
        .add_message::<crate::fx::EffectStarted>()
        .insert_resource(SimRng::new(7))
        .init_resource::<crate::scenario::Difficulty>()
        .add_message::<Sfx>()
        .add_message::<Hit>()
        .add_message::<Destroyed>()
        .add_message::<Detonate>()
        .add_message::<Shoot>()
        .add_message::<crate::combat::Tethered>()
        .add_message::<crate::decals::Scar>()
        .add_systems(Update, (crate::tick_start, shells).chain());
    let ship = Ship { heading: 0.0, ..Ship::new(c, Side::Enemy) };
    let target = app.world_mut().spawn((Transform::default(), ship, Health::new(&lib.classes[c]), Fires::default())).id();
    let shooter = app.world_mut().spawn_empty().id();
    let bullet = lib.guns["Gun_CannonBall_Heavy"].bullet.clone();
    // Aimed along the normal at the middle of a hull triangle, from 40 units out.
    let [ta, tb, tc] = lib.classes[c].sections.iter().find(|s| s.vital).unwrap().tris[0];
    let normal = (tb - ta).cross(tc - ta).normalize();
    let farther_ship = app.world().get::<Ship>(target).unwrap().clone();
    let impact = lib.bullets[&bullet].hit_fx.as_deref().expect("the heavy cannonball has an impact effect");
    app.insert_resource(FxLib::with_names(&[impact]));
    let farther = app.world_mut().spawn((Transform::from_translation(-normal * 100.0), farther_ship, Health::new(&lib.classes[c]), Fires::default())).id();
    let at = (ta + tb + tc) / 3.0 + normal * 40.0;
    let shell = Shell { vel: -normal * 200.0, lifetime: 5.0, hp: 1.0, ..test_shell(&lib, &bullet, shooter) };
    let line = app.world_mut().spawn_empty().id();
    let id = app.world_mut().spawn((shell, Transform::from_translation(at), Tether(line))).id();
    app.insert_resource(lib);
    let full: f32 = app.world().get::<Health>(target).unwrap().sections.iter().sum();
    let mut hit = false;
    let mut tethered = vec![];
    let mut impacted_material = None;
    for _ in 0..20 {
        // One segment crosses both hulls, so the nearest collision must win.
        app.world_mut().resource_mut::<Time>().advance_by(std::time::Duration::from_secs_f32(1.0));
        app.update();
        hit |= app.world().resource::<Messages<Hit>>().iter_current_update_messages().any(|h| h.victim == target);
        tethered.extend(app.world().resource::<Messages<Tethered>>().iter_current_update_messages().map(|t| (t.tether, t.victim, t.at)));
        impacted_material = impacted_material
            .or_else(|| app.world().resource::<Messages<crate::fx::EffectStarted>>().iter_current_update_messages().find_map(|fx| fx.material.filter(|_| fx.host == Some(target))));
    }
    let left: f32 = app.world().get::<Health>(target).unwrap().sections.iter().sum();
    assert!(left < full, "the hull took damage ({left} of {full})");
    assert_eq!(app.world().get::<Health>(farther).unwrap().sections.iter().sum::<f32>(), full, "the farther ship must not be hit");
    assert!(app.world().get_entity(id).is_err(), "the shell is spent");
    assert!(hit, "a Hit names the ship");
    assert_eq!(tethered.len(), 1, "one line-carrying hit");
    assert_eq!((tethered[0].0, tethered[0].1), (line, target), "it names the line and the struck ship");
    assert!(tethered[0].2.distance((ta + tb + tc) / 3.0) < 1.0, "at the point struck, not {}", tethered[0].2);
    assert!(impacted_material.is_some_and(|key| MATERIALS.contains(&key)), "the hit effect carries a material from the real collision");
}

/// #956 Tests: shells hit a 10 hit point rock through `shells` (docs/re/asteroids.md "Gunfire"). Each hit draws the ricochet roll
/// first, then one Stone roll, rounded to whole hit points (rolls 3.6 and 5.6 take 4 and 6), then the `Damage_Stone` variant; the
/// rock is destroyed on the second hit only. A shell whose gun factor makes the ricochet chance 0.5 glances off when that first
/// draw is under 0.5, and the rock keeps its hit points.
#[test]
fn shells_on_a_10_hit_point_rock_roll_the_ricochet_first_then_one_rounded_stone_roll_per_hit() {
    let bullet = |stone: f32| {
        bullet_def(&serde_json::json!({"lifetime": 5.0, "impact_vol": 1.0, "impact_max": 600.0, "impact_snd": {}, "damage": {"Stone": [stone, stone, 0.0, 0.0, 0.0]}}))
    };
    let lib = || Library {
        classes: vec![],
        guns: default(),
        bullets: [("Bullet_Four".to_string(), bullet(3.6)), ("Bullet_Six".to_string(), bullet(5.6))].into(),
        names: default(),
        clips: default(),
    };
    // A seed whose first battle draw is under 0.5, so the 0.5 ricochet below glances off.
    let seed = (1..).find(|&s| SimRng::new(s).f() < 0.5).unwrap();
    let mut app = App::new();
    app.add_plugins((TaskPoolPlugin::default(), AssetPlugin::default()))
        .init_resource::<Time>()
        .init_resource::<FxLib>()
        .insert_resource(SimRng::new(seed))
        .init_resource::<crate::scenario::Difficulty>()
        .add_message::<Sfx>()
        .add_message::<Hit>()
        .add_message::<Destroyed>()
        .add_message::<Detonate>()
        .add_message::<Shoot>()
        .add_message::<crate::combat::Tethered>()
        .add_message::<crate::decals::Scar>()
        .add_message::<crate::fx::EffectStarted>()
        .add_systems(Update, (crate::tick_start, shells).chain());
    let rock = app.world_mut().spawn((Asteroid { hp: 10.0, ..Asteroid::new_for_test() }, Transform::default())).id();
    let shooter = app.world_mut().spawn_empty().id();
    let library = lib();
    let mut want = SimRng::new(seed);
    // One shell from 10 units out, flying head-on at the rock; the frames run until it is spent or has glanced off.
    let fire = |app: &mut App, bullet: &str, ricochet: f32| {
        let shell = Shell { vel: Vec3::X * 100.0, ricochet, ..test_shell(&library, bullet, shooter) };
        let id = app.world_mut().spawn((shell, Transform::from_translation(Vec3::X * -10.0))).id();
        let mut destroyed = 0;
        for _ in 0..3 {
            app.world_mut().resource_mut::<Time>().advance_by(std::time::Duration::from_secs_f32(0.1));
            app.update();
            destroyed += app.world().resource::<Messages<Destroyed>>().iter_current_update_messages().filter(|d| d.victim == rock).count();
            if app.world().get::<Shell>(id).is_none_or(|s| s.vel.x < 0.0) {
                break;
            }
        }
        let glanced = app.world().get::<Shell>(id).is_some_and(|s| s.vel.x < 0.0);
        if glanced {
            app.world_mut().despawn(id);
        }
        (glanced, destroyed)
    };
    app.insert_resource(lib());
    let hp = |app: &App| app.world().get::<Asteroid>(rock).unwrap().hp;
    // Gun factor 150 head-on: chance (150 - 100 + 0) / 100 = 0.5; the first draw decides, nothing else is drawn.
    let u = want.f();
    assert!(u < 0.5);
    assert_eq!(fire(&mut app, "Bullet_Four", 150.0), (true, 0), "glanced off on the first draw ({u})");
    assert_eq!(hp(&app), 10.0);
    assert_eq!(app.world().resource::<SimRng>().clone_state(), want.clone_state(), "a ricochet draws once");
    // Retail guns (factor + angle <= 100): the ricochet draw, the Stone roll, the damage sound variant.
    for (bullet, left, killed) in [("Bullet_Four", 6.0, 0), ("Bullet_Six", 0.0, 1)] {
        assert_eq!(fire(&mut app, bullet, 0.0), (false, killed), "{bullet}");
        assert_eq!(hp(&app), left, "{bullet}: the roll is rounded to a whole number");
        want.f();
        want.range(0.0, 1.0);
        want.variant(5);
        assert_eq!(app.world().resource::<SimRng>().clone_state(), want.clone_state(), "{bullet}: three draws, the ricochet roll first");
    }
}

/// A mine glances off a hull of an allied owner (own side included) and keeps flying at 0.6 of its
/// speed; a hull that is not allied is struck.
#[test]
#[ignore = "needs imported assets"]
fn a_mine_glances_off_allied_hulls_and_strikes_others() {
    let lib = crate::testutil::lib();
    let c = lib.index("Ship_Navy_Torpedo");
    let [ta, tb, tc] = lib.classes[c].sections.iter().find(|s| s.vital).unwrap().tris[0];
    let normal = (tb - ta).cross(tc - ta).normalize();
    let at = (ta + tb + tc) / 3.0 + normal * 12.0;
    let bullet = "Bullet_StarMine_Med".to_string();
    let impact = lib.bullets[&bullet].hit_fx.clone();
    let mut app = App::new();
    app.add_plugins((TaskPoolPlugin::default(), AssetPlugin::default()))
        .init_resource::<Time>()
        .insert_resource(FxLib::with_names(&impact.iter().map(String::as_str).collect::<Vec<_>>()))
        .insert_resource(SimRng::new(7))
        .init_resource::<crate::scenario::Difficulty>()
        .add_message::<Sfx>()
        .add_message::<Hit>()
        .add_message::<Destroyed>()
        .add_message::<Detonate>()
        .add_message::<Shoot>()
        .add_message::<crate::combat::Tethered>()
        .add_message::<crate::decals::Scar>()
        .add_systems(Update, (crate::tick_start, shells).chain());
    let shooter = app.world_mut().spawn_empty().id();
    let mut hulls = Vec::new();
    for (i, side) in [Side::Player, Side::Enemy].into_iter().enumerate() {
        let ship = Ship { heading: 0.0, ..Ship::new(c, side) };
        let pos = Vec3::new(1000.0 * i as f32, 0.0, 0.0);
        hulls.push(app.world_mut().spawn((Transform::from_translation(pos), ship, Health::new(&lib.classes[c]), Fires::default())).id());
    }
    let mut mines = Vec::new();
    for i in 0..2 {
        let shell = Shell { vel: -normal * 200.0, lifetime: 1000.0, hp: 20.0, ..test_shell(&lib, &bullet, shooter) };
        mines.push(app.world_mut().spawn((shell, Transform::from_translation(at + Vec3::new(1000.0 * i as f32, 0.0, 0.0)))).id());
    }
    app.insert_resource(lib);
    let full: Vec<f32> = hulls.iter().map(|h| app.world().get::<Health>(*h).unwrap().sections.iter().sum()).collect();
    app.world_mut().resource_mut::<Time>().advance_by(std::time::Duration::from_secs_f32(0.2));
    app.update();
    let left: Vec<f32> = hulls.iter().map(|h| app.world().get::<Health>(*h).unwrap().sections.iter().sum()).collect();
    assert_eq!(left[0], full[0], "an own-side hull takes no damage");
    let m = app.world().get::<Shell>(mines[0]).expect("the mine is not spent by the allied hull");
    assert!(m.vel.dot(normal) > 0.0 && m.vel.length() < 200.0 * 0.7, "it rebounds at less than 0.6 of its speed ({:?})", m.vel);
    assert!(left[1] < full[1], "a hull that is not allied is struck");
    for _ in 0..2 {
        app.world_mut().resource_mut::<Time>().advance_by(std::time::Duration::from_secs_f32(0.01));
        app.update();
    }
    assert!(app.world().get_entity(mines[1]).is_err(), "and the mine is spent");
}

/// The original sweeps every shot against islands: land between the gun and the hull takes the shot instead.
#[test]
#[ignore = "needs imported assets"]
fn land_in_the_way_stops_a_shell_before_the_hull() {
    let mut app = App::new();
    let lib = crate::testutil::lib();
    let c = lib.index("Ship_Navy_Torpedo");
    app.add_plugins((TaskPoolPlugin::default(), AssetPlugin::default()))
        .init_resource::<Time>()
        .init_resource::<FxLib>()
        .insert_resource(SimRng::new(7))
        .init_resource::<crate::scenario::Difficulty>()
        .add_message::<Sfx>()
        .add_message::<Hit>()
        .add_message::<Destroyed>()
        .add_message::<Detonate>()
        .add_message::<Shoot>()
        .add_message::<crate::combat::Tethered>()
        .add_message::<crate::decals::Scar>()
        .add_systems(Update, (crate::tick_start, shells).chain());
    let ship = Ship { heading: 0.0, ..Ship::new(c, Side::Enemy) };
    let target = app.world_mut().spawn((Transform::default(), ship, Health::new(&lib.classes[c]), Fires::default())).id();
    let shooter = app.world_mut().spawn_empty().id();
    let bullet = lib.guns["Gun_CannonBall_Heavy"].bullet.clone();
    // Aimed along the normal at the middle of a hull triangle, from 40 units out.
    let [ta, tb, tc] = lib.classes[c].sections.iter().find(|s| s.vital).unwrap().tris[0];
    let normal = (tb - ta).cross(tc - ta).normalize();
    let farther_ship = app.world().get::<Ship>(target).unwrap().clone();
    let _farther = app.world_mut().spawn((Transform::from_translation(-normal * 100.0), farther_ship, Health::new(&lib.classes[c]), Fires::default())).id();
    let at = (ta + tb + tc) / 3.0 + normal * 40.0;
    let shell = Shell { vel: -normal * 200.0, lifetime: 5.0, hp: 1.0, ..test_shell(&lib, &bullet, shooter) };
    let id = app.world_mut().spawn((shell, Transform::from_translation(at))).id();
    // A wall of land across the line of fire, 20 units in front of the hull.
    let (u, v) = (normal.any_orthonormal_vector() * 500.0, normal.cross(normal.any_orthonormal_vector()) * 500.0);
    let c0 = (ta + tb + tc) / 3.0 + normal * 20.0;
    app.world_mut().spawn(crate::collision::Obstacle::from_triangles(&[[c0 - u - v, c0 + u - v, c0 + u + v], [c0 - u - v, c0 + u + v, c0 - u + v]]));
    app.insert_resource(lib);
    let full: f32 = app.world().get::<Health>(target).unwrap().sections.iter().sum();
    let mut hit = false;
    for _ in 0..20 {
        // One segment crosses both hulls, so the nearest collision must win.
        app.world_mut().resource_mut::<Time>().advance_by(std::time::Duration::from_secs_f32(1.0));
        app.update();
        hit |= app.world().resource::<Messages<Hit>>().iter_current_update_messages().any(|h| h.victim == target);
    }
    let left: f32 = app.world().get::<Health>(target).unwrap().sections.iter().sum();
    assert_eq!(left, full, "the hull behind the land is untouched");
    assert!(app.world().get_entity(id).is_err(), "the shell is spent on the land");
    assert!(!hit, "no Hit");
}

#[test]
#[ignore = "needs imported assets"]
fn a_hit_on_a_downed_base_ring_spills_to_its_neighbours() {
    let lib = crate::testutil::lib();
    let class = &lib.classes[lib.index("Base_Procyon1")];
    let ring = |n: u8| class.sections.iter().position(|s| s.label == format!("DefenceRing{n}_Metal")).unwrap();
    let mut hp = Health::new(class);
    hp.sections[ring(1)] = 0.0;
    hp.sections[ring(2)] = 1.0;
    let fallen = apply_hit(class, &mut hp, ring(1), &|_| [10.0, 10.0, 0.0, 0.0, 0.0], 0.0, Profile::UNCREWED, &mut Rng::default()).fallen;
    // Ring 1 neighbours rings 2 and 4: each takes 4; ring 2 falls and spills 0.16 x 10, rounded to 2, on to ring 3.
    assert_eq!(fallen, vec![ring(2)]);
    assert_eq!(hp.sections[ring(4)], 396.0);
    assert_eq!(hp.sections[ring(3)], 398.0);
    assert_eq!(hp.sections[class.sections.iter().position(|s| s.label == "default").unwrap()], 800.0);
}

#[test]
fn ricochet_chance_adds_gun_factor_material_and_angle() {
    // A cannonball at effective range (-60) head-on into wood never glances; at maximum range (-40) grazing iron at 80° mostly does.
    assert_eq!(ricochet_chance(-60.0, "Wood", 0.0), 0.0);
    assert!((ricochet_chance(-40.0, "Iron", 80.0) - 0.9).abs() < 1e-6);
    // Sails swallow everything; a mortar (factor 0) on stone glances half the time even head-on.
    assert_eq!(ricochet_chance(0.0, "Cloth", 90.0), 0.0);
    assert_eq!(ricochet_chance(0.0, "Stone", 0.0), 0.5);
    assert_eq!(ricochet_chance(0.0, "Iron", 90.0), 1.0);
}

#[test]
fn a_struck_face_normal_points_back_at_the_shot() {
    let tri = [Vec3::new(-1.0, -1.0, 0.0), Vec3::new(1.0, -1.0, 0.0), Vec3::new(0.0, 1.0, 0.0)];
    let s = crate::data::Section { tris: vec![tri, [tri[0], tri[2], tri[1]]], min: Vec3::splat(-1.0), max: Vec3::splat(1.0), ..default() };
    for dir in [1.0, -1.0] {
        let (t, n) = hit_test::seg_mesh_hit(Vec3::new(0.0, 0.0, 2.0 * dir), Vec3::new(0.0, 0.0, -2.0 * dir), &s).unwrap();
        assert!((t - 0.5).abs() < 1e-6);
        assert_eq!(n, Vec3::Z * dir);
    }
}

#[test]
fn a_map_mine_rests_where_the_map_put_it_and_fights_for_no_one_until_given_an_owner() {
    let mine = serde_json::json!({"lifetime": 100.0, "hitpoints": 20.0, "impact_vol": 1.0, "impact_max": 100.0, "impact_snd": {}, "damage": {}, "kind": "Mine", "mine": {"sight": 50.0, "speed": 20.0}});
    let mut app = App::new();
    app.add_plugins((TaskPoolPlugin::default(), AssetPlugin::default()))
        .init_resource::<FxLib>()
        .insert_resource(Library { classes: vec![], guns: default(), bullets: [("Bullet_StarMine_Med".to_string(), bullet_def(&mine))].into(), names: default(), clips: default() })
        .add_systems(Update, minefield::arm);
    let at = Vec3::new(10.0, 0.0, -20.0);
    let e = app.world_mut().spawn((MapMine { id: 34, bullet: "Bullet_StarMine_Med".into(), owner: String::new(), side: None }, Transform::from_translation(at))).id();
    app.update();
    let shell = app.world().get::<Shell>(e).expect("the map mine became a shell");
    assert_eq!((shell.vel, shell.aim), (Vec3::ZERO, Some(at)));
    assert_eq!(shell.side, crate::alliance::NEUTRAL, "allied with every ship (it damages none) until the script names an owner");
    assert!(matches!(shell.payload.mine, Some(MineDef { sight, .. }) if sight == 50.0));
}

/// A mine picks its target only every 5 s, the first time 5 s after it was laid.
#[test]
#[ignore = "needs imported assets"]
fn a_mine_picks_its_target_five_seconds_after_it_is_laid() {
    let mut app = App::new();
    let lib = crate::testutil::lib();
    let c = lib.index("Ship_Navy_Cutter");
    app.add_plugins((TaskPoolPlugin::default(), AssetPlugin::default()))
        .init_resource::<Time>()
        .init_resource::<FxLib>()
        .insert_resource(SimRng::new(7))
        .init_resource::<crate::scenario::Difficulty>()
        .add_message::<Sfx>()
        .add_message::<Hit>()
        .add_message::<Destroyed>()
        .add_message::<Detonate>()
        .add_message::<Shoot>()
        .add_message::<crate::combat::Tethered>()
        .add_message::<crate::decals::Scar>()
        .add_systems(Update, (crate::tick_start, minefield::enlist, shells, minefield::think).chain());
    let ship = Ship { heading: 0.0, ..Ship::new(c, Side::Enemy) };
    app.world_mut().spawn((Transform::from_translation(Vec3::new(30.0, 0.0, 0.0)), ship, Health::new(&lib.classes[c]), Fires::default()));
    let shooter = app.world_mut().spawn_empty().id();
    let bullet = "Bullet_StarMine_Med".to_string();
    let shell = Shell { vel: Vec3::ZERO, lifetime: 1000.0, hp: 20.0, ..test_shell(&lib, &bullet, shooter) };
    let id = app.world_mut().spawn((shell, Transform::default())).id();
    app.insert_resource(lib);
    let tick = |app: &mut App, n: usize| {
        for _ in 0..n {
            app.world_mut().resource_mut::<Time>().advance_by(std::time::Duration::from_secs_f32(crate::TICK_SECS));
            app.update();
        }
    };
    // Thinks every 16 ticks; the first after 5 s is the tenth (tick 160, 5.28 s).
    tick(&mut app, 159);
    assert_eq!(app.world().get::<Shell>(id).unwrap().vel, Vec3::ZERO, "a ship in sight before 5 s is not yet noticed");
    tick(&mut app, 1);
    let vel = app.world().get::<Shell>(id).unwrap().vel;
    assert!(vel.x > 0.0 && (vel.length() - 20.0).abs() < 1e-3, "after the first pick it heads for the ship at 20 u/s: {vel}");
}

#[test]
#[ignore = "needs imported assets"]
fn a_lost_section_plays_the_med_explosion_once_and_no_damage_file() {
    let lib = crate::testutil::lib();
    let class = lib.index("Ship_Navy_Cutter");
    let mut health = Health::new(&lib.classes[class]);
    health.sections[0] = 0.0;
    let mut app = App::new();
    app.add_plugins((TaskPoolPlugin::default(), AssetPlugin::default()))
        .init_resource::<FxLib>()
        .init_resource::<Assets<Mesh>>()
        .init_asset::<bevy::world_serialization::WorldAsset>()
        .add_message::<crate::audio::Sfx>()
        .insert_resource(lib)
        .add_systems(Update, damage_fx);
    let ship = crate::Ship { heading: 0.0, ..crate::Ship::new(class, Side::Player) };
    let dfx = DamageFx::new(&app.world().resource::<Library>().classes[class]);
    app.world_mut().spawn((ship, health, dfx, Transform::default()));
    app.update();
    app.update();
    let names: Vec<String> = app.world_mut().resource_mut::<Messages<crate::audio::Sfx>>().drain().map(|s| s.name).collect();
    assert_eq!(names, ["Explosion_Med01"], "one Med file for the lost section, no Damage_ file: {names:?}");
}

#[test]
#[ignore = "needs imported assets"]
fn only_the_torpedo_launcher_has_a_crew_shortened_reload() {
    let lib = crate::testutil::lib();
    let flagged: Vec<&str> = lib.guns.iter().filter(|(_, g)| g.torpedo_launcher).map(|(n, _)| n.as_str()).collect();
    assert_eq!(flagged, ["Gun_Torpedo"]);
}

#[test]
#[ignore = "needs imported assets"]
/// Mission 2 towers: the default aim point (roof) must be reachable from far more bearings than the old box centre was.
fn tower_aim_point_is_reachable_over_the_island_terrain() {
    use bevy::ecs::world::FromWorld;
    let shapes = crate::collision::Shapes::from_world(&mut World::new());
    let lib = crate::testutil::lib();
    let class = &lib.classes[lib.index("Base_SmugglersCamp")];
    let map: serde_json::Value = serde_json::from_slice(&std::fs::read(assets_dir().join("maps/mission02/map.json")).unwrap()).unwrap();
    let o = map["objects"].as_array().unwrap().iter().find(|o| o["type"] == "Base_SmugglersCamp").unwrap();
    let tf = crate::scenario::scenery_transform(o, crate::scenario::game_rotation(&o["rot"]), &crate::scenario::load_scenery());
    let ob = shapes.obstacle("Base_SmugglersCamp", &tf).unwrap();
    for (i, s) in class.sections.iter().enumerate().filter(|(_, s)| s.mission) {
        let c = (s.min + s.max) * 0.5;
        let top = Vec3::new(c.x, s.max.y, c.z);
        let cents: Vec<Vec3> = s.tris.iter().map(|[a, b, c]| (*a + *b + *c) / 3.0).collect();
        for r in [50.0f32, 100.0] {
            let (mut n, mut ok_c, mut ok_t, mut ok_any) = (0, 0, 0, 0);
            for k in 0..72 {
                let a = k as f32 * 5f32.to_radians();
                let w = tf.transform_point(c);
                let from = Vec3::new(w.x + r * ops::cos(a), 3.0, w.z + r * ops::sin(a));
                let clear = |local: Vec3| {
                    let to = tf.transform_point(local);
                    let len = from.distance(to);
                    let tower = seg_mesh_world(&tf, s, from, to).map(|t| t * len);
                    match (ob.segment_hit(from, to).map(|t| t * len), tower) {
                        (Some(g), Some(t)) => g >= t - 0.5,
                        (Some(_), None) => false,
                        _ => true,
                    }
                };
                n += 1;
                ok_c += clear(c) as i32;
                ok_t += clear(top) as i32;
                ok_any += cents.iter().step_by(7).any(|p| clear(*p)) as i32;
            }
            assert!(ok_t >= 30 && ok_t > ok_c, "tower {i} r={r}: roof {ok_t}/{n}, centre {ok_c}/{n}, any face {ok_any}/{n}");
        }
    }
}
fn seg_mesh_world(tf: &Transform, s: &Section, a: Vec3, b: Vec3) -> Option<f32> {
    let inv = tf.to_matrix().inverse();
    hit_test::seg_mesh(inv.transform_point3(a), inv.transform_point3(b), s)
}

#[test]
fn lob_cursor_sprites_follow_weapon_and_solution() {
    let blast = crate::data::default_lob_art(&Payload { blast: Some(BlastDef { radius: 1.0, duration: 1.0 }), ..default() }).unwrap();
    assert_eq!(blast.0, ["Cursor_PrimaryShip_SetLobTarget_StarMortar", "Cursor_PrimaryShip_SetLobTarget_StarMortar_HAS_NO_FIRING_SOLUTION"]);
    assert_eq!(blast.1, ["LOBTARGET_STARMORTAR.glb", "LOBTARGET_STARMORTAR_HAS_NO_FIRING_SOLUTION.glb"]);
    let grav = crate::data::default_lob_art(&Payload { grav: Some(GravDef { radius: 1.0, duration: 1.0, magnitude: 1.0 }), ..default() }).unwrap();
    assert_eq!(grav.0[1], "Cursor_PrimaryShip_SetLobTarget_GravCharge_HAS_NO_FIRING_SOLUTION");
    assert_eq!(crate::data::default_lob_art(&Payload { nova: true, ..default() }).unwrap().1[0], "LOBTARGET_NOVAMORTAR.glb");
    assert!(
        crate::data::default_lob_art(&Payload::default()).is_none()
            && crate::data::default_lob_art(&Payload { mine: Some(MineDef { sight: 1.0, speed: 1.0 }), ..default() }).is_none()
    );
    // The aim reads its gun's art: with or without a firing solution, none for a gun without.
    let mut gun = beam_gun(false);
    gun.lob_cursor = Some(["Yes".into(), "No".into()]);
    gun.lob_marker = Some(["yes.glb".into(), "no.glb".into()]);
    let lib = Library { classes: vec![], guns: [("G".into(), gun), ("Plain".into(), beam_gun(false))].into(), bullets: default(), names: default(), clips: default() };
    let a = LobAimed { gun: "G".into(), solution: true, point: Vec3::ZERO };
    assert_eq!((a.cursor(&lib), a.marker(&lib)), (Some("Yes"), Some("yes.glb")));
    let b = LobAimed { solution: false, ..a };
    assert_eq!((b.cursor(&lib), b.marker(&lib)), (Some("No"), Some("no.glb")));
    assert_eq!(LobAimed { gun: "Plain".into(), ..b }.cursor(&lib), None);
}

/// A Cutter with one burning fire of `intensity` on a section that has neighbours, the section at `left` hit points under a script
/// floor of `floor` hit points; returns the app, the ship, the section and the intensity the crew puts out per tick.
fn fire_under_floor(intensity: f32, floor: f32, left: f32) -> (App, Entity, usize, f32) {
    let lib = crate::testutil::lib();
    let c = lib.index("Ship_Navy_Cutter");
    let class = &lib.classes[c];
    let k = (0..class.sections.len()).find(|&k| !class.sections[k].adjacent.is_empty()).unwrap();
    let crew = super::damage::fire_fighting(&std::array::from_fn(|r| super::damage::crew_slots(crate::scenario::SpawnIndex(0), class, None, r, "leadership")));
    let mut hp = Health::new(class);
    hp.sections[k] = left;
    let ms = crate::campaign::MissionShip { invuln: floor / class.sections[k].hp, ..Default::default() };
    let mut app = App::new();
    app.init_resource::<Time>().init_resource::<crate::scenario::Difficulty>().add_systems(Update, super::damage::fires);
    let fire = super::damage::Fire { sec: k, intensity, state: super::damage::FireState::Burning, fx: None };
    let ship = Ship { heading: 0.0, ..Ship::new(c, Side(1)) };
    let e = app.world_mut().spawn((Transform::default(), ship, hp, super::damage::Fires { list: vec![fire], tick: 0.0 }, ms)).id();
    app.insert_resource(lib);
    (app, e, k, crew)
}

fn fire_tick(app: &mut App) {
    app.world_mut().resource_mut::<Time>().advance_by(std::time::Duration::from_secs_f32(super::damage::FIRE_TICK));
    app.update();
}

fn the_fire(app: &App, e: Entity) -> super::damage::Fire {
    let list = &app.world().get::<super::damage::Fires>(e).unwrap().list;
    assert_eq!(list.len(), 1);
    super::damage::Fire { fx: None, ..list[0] }
}

#[test]
#[ignore = "needs imported assets"]
fn a_fire_whose_burn_the_floor_drops_burns_on_and_doubles() {
    // #982: the floor drops the burn whole, and a fire goes out only when its section is at 0, so it burns on and doubles.
    let (mut app, e, k, crew) = fire_under_floor(50.0, 10.0, 11.0);
    fire_tick(&mut app);
    let f = the_fire(&app, e);
    assert_eq!(f.state, super::damage::FireState::Burning, "the fire burns on");
    assert!((f.intensity - (50.0 - crew) * super::damage::FIRE_GROWTH).abs() < 1e-3, "and doubles: {}", f.intensity);
    assert_eq!(app.world().get::<Health>(e).unwrap().sections[k], 11.0, "the section took nothing");
}

#[test]
#[ignore = "needs imported assets"]
fn a_fire_built_up_under_a_floor_lands_whole_once_it_lifts() {
    // #982: with the floor set back to 0, the next burn takes the whole built-up intensity, and the section reaching 0 spills 0.4 of it.
    let (mut app, e, k, crew) = fire_under_floor(50.0, 10.0, 11.0);
    fire_tick(&mut app);
    let built = the_fire(&app, e).intensity;
    app.world_mut().get_mut::<crate::campaign::MissionShip>(e).unwrap().invuln = 0.0;
    let before = app.world().get::<Health>(e).unwrap().sections.clone();
    fire_tick(&mut app);
    let burn = super::damage::fire_damage(built - crew, 1.0);
    assert!(burn >= 11.0, "the burst outweighs the section: {burn}");
    let lib = app.world().resource::<Library>();
    let adjacent = lib.classes[lib.index("Ship_Navy_Cutter")].sections[k].adjacent.clone();
    let after = &app.world().get::<Health>(e).unwrap().sections;
    assert_eq!(after[k], 0.0, "the burst burns the section out");
    // The spill walks depth-first, so only the first neighbour is sure to take its 0.4 share from the burnt section itself.
    let n = adjacent[0];
    assert_eq!(after[n], (before[n] - (0.4 * burn).round()).max(0.0), "section {n} takes the spill");
    assert_ne!(the_fire(&app, e).state, super::damage::FireState::Burning, "and the fire goes out with its section");
}

#[test]
#[ignore = "needs imported assets"]
fn a_fire_doubling_under_a_floor_stays_finite_and_lands_as_a_number() {
    // Not retail: the doubling stops at the largest finite value, so the burn once the floor lifts zeroes the section without a NaN.
    let (mut app, e, k, _) = fire_under_floor(f32::MAX, 10.0, 11.0);
    fire_tick(&mut app);
    assert_eq!(the_fire(&app, e).intensity, f32::MAX);
    app.world_mut().get_mut::<crate::campaign::MissionShip>(e).unwrap().invuln = 0.0;
    fire_tick(&mut app);
    let hp = app.world().get::<Health>(e).unwrap();
    assert_eq!(hp.sections[k], 0.0);
    assert!(hp.sections.iter().chain([&hp.core]).all(|v| v.is_finite()), "{:?} {}", hp.sections, hp.core);
}

#[test]
#[ignore = "needs imported assets"]
fn the_crew_fights_a_fire_under_a_floor() {
    // #982: fire-fighting comes first and is untouched by the floor: it shrinks the fire, and one it brings to exactly 0 goes out.
    let (mut app, e, k, crew) = fire_under_floor(4.0, 10.0, 11.0);
    let target = crew + 4.0;
    app.world_mut().get_mut::<super::damage::Fires>(e).unwrap().list[0].intensity = target;
    fire_tick(&mut app);
    let f = the_fire(&app, e);
    assert_eq!(f.state, super::damage::FireState::Burning);
    assert!((f.intensity - (target - crew) * super::damage::FIRE_GROWTH).abs() < 1e-3, "the crew took its share first: {}", f.intensity);
    assert_eq!(app.world().get::<Health>(e).unwrap().sections[k], 11.0);
    let (mut app, e, k, crew) = fire_under_floor(0.0, 10.0, 11.0);
    app.world_mut().get_mut::<super::damage::Fires>(e).unwrap().list[0].intensity = crew;
    fire_tick(&mut app);
    assert_eq!(the_fire(&app, e).state, super::damage::FireState::Out, "a fire fought to exactly 0 goes out");
    assert_eq!(app.world().get::<Health>(e).unwrap().sections[k], 11.0);
}

#[derive(Resource)]
struct Spawn(Option<Shell>);

/// Creates the staged shell inside the tick, after the tick's start, as a gun would.
fn spawn_once(mut commands: Commands, mut staged: ResMut<Spawn>) {
    if let Some(shell) = staged.0.take() {
        commands.spawn((shell, Transform::from_translation(Vec3::Y * 500.0), crate::Joining));
    }
}

/// A shell created in a tick joins at the start of the next one: it does not move in its creation tick, and flies one step in the next.
#[test]
#[ignore = "needs imported assets"]
fn a_new_shell_first_moves_in_the_tick_after_it_was_created() {
    let mut app = App::new();
    let lib = crate::testutil::lib();
    app.add_plugins((TaskPoolPlugin::default(), AssetPlugin::default()))
        .init_resource::<Time>()
        .init_resource::<FxLib>()
        .insert_resource(SimRng::new(7))
        .init_resource::<crate::scenario::Difficulty>()
        .add_message::<Sfx>()
        .add_message::<Hit>()
        .add_message::<Destroyed>()
        .add_message::<Detonate>()
        .add_message::<Shoot>()
        .add_message::<crate::combat::Tethered>()
        .add_message::<crate::decals::Scar>()
        .insert_resource(Spawn(None))
        .add_systems(Update, (crate::tick_start, spawn_once, shells).chain());
    let bullet = lib.guns["Gun_CannonBall_Heavy"].bullet.clone();
    let shell = Shell { vel: Vec3::new(0.0, 0.0, -100.0), lifetime: 5.0, hp: 1.0, ..test_shell(&lib, &bullet, Entity::PLACEHOLDER) };
    app.insert_resource(lib);
    app.world_mut().resource_mut::<Spawn>().0 = Some(shell);
    let tick = |app: &mut App| {
        app.world_mut().resource_mut::<Time>().advance_by(std::time::Duration::from_secs_f32(0.033));
        app.update();
        app.world_mut().query_filtered::<&Transform, With<Shell>>().single(app.world()).unwrap().translation
    };
    assert_eq!(tick(&mut app), Vec3::Y * 500.0, "tick of creation: the shell has not moved");
    let z = tick(&mut app).z;
    assert!((z + 3.3).abs() < 1e-3, "next tick: one step of 0.033 s at 100 units/s, got {z}");
}

/// Not retail: each separation of a bullet's `cluster` goes off once, with its sound once (not once per child); one that keeps
/// the parent leaves it flying, and the parent is gone after one that does not.
#[test]
fn cluster_separations_go_off_once_each_and_keep_the_parent_only_when_asked() {
    let bullet =
        |cluster: serde_json::Value| bullet_def(&serde_json::json!({"lifetime": 5.0, "impact_vol": 1.0, "impact_max": 600.0, "impact_snd": {}, "damage": {}, "cluster": cluster}));
    let bullets = std::collections::HashMap::from([
        ("Child".to_string(), bullet(serde_json::json!([]))),
        (
            "Parent".to_string(),
            bullet(serde_json::json!([
                {"bullet": "Child", "count": 3, "shape": "fan", "angle": 0.2, "at": {"time": 0.05}, "keep_parent": true, "sound": "Split", "effect": ""},
                {"bullet": "Child", "count": 2, "angle": 0.3, "at": {"time": 0.2}, "sound": "Last", "offset": 2.0}
            ])),
        ),
    ]);
    let lib = Library { classes: vec![], guns: Default::default(), bullets, names: Default::default(), clips: Default::default() };
    let mut app = App::new();
    app.add_plugins((TaskPoolPlugin::default(), AssetPlugin::default()))
        .init_resource::<Time>()
        .init_resource::<FxLib>()
        .insert_resource(SimRng::new(7))
        .init_resource::<crate::scenario::Difficulty>()
        .add_message::<Sfx>()
        .add_message::<Hit>()
        .add_message::<Destroyed>()
        .add_message::<Detonate>()
        .add_message::<Shoot>()
        .add_message::<crate::combat::Tethered>()
        .add_message::<crate::decals::Scar>()
        .insert_resource(Spawn(None))
        .add_systems(Update, (crate::tick_start, spawn_once, shells).chain());
    let shell = Shell { vel: Vec3::NEG_Z * 100.0, ..test_shell(&lib, "Parent", Entity::PLACEHOLDER) };
    app.insert_resource(lib);
    app.world_mut().resource_mut::<Spawn>().0 = Some(shell);
    let mut ticks = vec![];
    for _ in 0..12 {
        app.world_mut().resource_mut::<Time>().advance_by(std::time::Duration::from_secs_f32(0.033));
        app.update();
        let shoots: Vec<_> = app.world_mut().resource_mut::<Messages<Shoot>>().drain().map(|m| (m.from, m.vel)).collect();
        let sounds: Vec<_> = app.world_mut().resource_mut::<Messages<Sfx>>().drain().map(|m| m.name).collect();
        let parent = app.world_mut().query::<&Shell>().iter(app.world()).count();
        ticks.push((shoots, sounds, parent));
    }
    let split: Vec<_> = ticks.iter().enumerate().filter(|t| !t.1.0.is_empty()).map(|(i, t)| (i, t.0.len(), t.1.clone(), t.2)).collect();
    // Created on tick 0, flying from tick 1: 0.066 s old at tick 3, 0.231 s at tick 8.
    assert_eq!(split, [(3, 3, vec!["Split".to_string()], 1), (8, 2, vec!["Last".to_string()], 1)], "{ticks:?}");
    assert_eq!((ticks[7].2, ticks[9].2), (1, 0), "kept after the first, removed after the second");
    let (first, last) = (&ticks[3].0, &ticks[8].0);
    assert!(first.iter().all(|(from, v)| from == &first[0].0 && v.y.abs() < 1e-4), "a level fan from the parent: {first:?}");
    // Offset 2: each child starts 2 units out from the parent along its own direction.
    let parent_at = |(from, v): &(Vec3, Vec3)| *from - v.normalize() * 2.0;
    assert!(last[0].0.distance(last[1].0) > 0.5 && parent_at(&last[0]).distance(parent_at(&last[1])) < 1e-4, "{last:?}");
}

/// Not retail: the player's detonation order (`commands::Kind::Detonate`) sets off, in the next step, the fused shells of the
/// command ship's clicked bank: a `manual` separation goes off once (not again on a second click, nor at its own time), a `detonate`
/// bullet bursts where it is; another bank's shell flies on, and an order for a ship the player does not command sets nothing off.
#[test]
fn a_detonation_order_sets_off_the_clicked_banks_shells_once() {
    use crate::commands::{Kind, PlayerId};
    let bullet = |extra: serde_json::Value| {
        let mut b = serde_json::json!({"lifetime": 5.0, "impact_vol": 1.0, "impact_max": 600.0, "impact_snd": {}, "damage": {}});
        b.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        bullet_def(&b)
    };
    let manual = serde_json::json!({"cluster": [{"bullet": "Child", "count": 3, "at": {"time": 0.1}, "manual": true, "sound": "Split", "effect": ""}]});
    let bullets = std::collections::HashMap::from([
        ("Child".to_string(), bullet(serde_json::json!({}))),
        ("Split".to_string(), bullet(manual)),
        ("Boom".to_string(), bullet(serde_json::json!({"detonate": true}))),
    ]);
    let lib = Library { classes: vec![], guns: Default::default(), bullets, names: Default::default(), clips: Default::default() };
    let mut app = App::new();
    app.add_plugins((TaskPoolPlugin::default(), AssetPlugin::default()))
        .init_resource::<Time>()
        .init_resource::<FxLib>()
        .insert_resource(SimRng::new(7))
        .init_resource::<crate::scenario::Difficulty>()
        .add_message::<Sfx>()
        .add_message::<Hit>()
        .add_message::<Destroyed>()
        .add_message::<Detonate>()
        .add_message::<Shoot>()
        .add_message::<crate::combat::Tethered>()
        .add_message::<crate::decals::Scar>()
        .add_systems(Update, (crate::tick_start, shells).chain());
    let (me, captain, _) = crate::commands::tests::fleet(&mut app);
    let shell = |bullet: &str, shooter: Entity| Shell { vel: Vec3::NEG_Z * 10.0, ..test_shell(&lib, bullet, shooter) };
    let at = Transform::from_translation(Vec3::Y * 500.0);
    let split = app.world_mut().spawn((shell("Split", me), Fuse::new(2), at)).id();
    let boom = app.world_mut().spawn((shell("Boom", me), Fuse::new(2), at)).id();
    let other = app.world_mut().spawn((shell("Split", me), Fuse::new(3), at)).id();
    let theirs = app.world_mut().spawn((shell("Boom", captain), Fuse::new(2), at)).id();
    app.insert_resource(lib);
    let step = |app: &mut App, order: Option<Kind>| {
        if let Some(kind) = order {
            crate::commands::apply(app.world_mut(), PlayerId(0), &kind);
        }
        app.world_mut().resource_mut::<Time>().advance_by(std::time::Duration::from_secs_f32(0.033));
        app.update();
        let shoots = app.world_mut().resource_mut::<Messages<Shoot>>().drain().count();
        let bursts: Vec<Vec3> = app.world_mut().resource_mut::<Messages<Detonate>>().drain().map(|d| d.at).collect();
        let sounds: Vec<String> = app.world_mut().resource_mut::<Messages<Sfx>>().drain().map(|m| m.name).collect();
        (shoots, bursts, sounds)
    };
    assert_eq!(step(&mut app, None), (0, vec![], vec![]), "no order: nothing goes off");
    assert_eq!(step(&mut app, Some(Kind::Detonate { ship: captain, bank: 2 })), (0, vec![], vec![]), "a captain's shells are not the player's to set off");
    let alive = |app: &App, e: Entity| app.world().get_entity(e).is_ok_and(|e| !e.contains::<crate::battle::Removed>());
    let (shoots, bursts, sounds) = step(&mut app, Some(Kind::Detonate { ship: me, bank: 2 }));
    assert_eq!((shoots, sounds), (3, vec!["Split".to_string()]), "the manual separation goes off once, on the order's step");
    assert_eq!(bursts.len(), 1, "the detonate shell bursts");
    assert!(bursts[0].y == 500.0 && bursts[0].z < 0.0, "where it is: {bursts:?}");
    assert!(!alive(&app, split) && !alive(&app, boom), "both are gone");
    assert!(alive(&app, other) && alive(&app, theirs), "another bank's shell and another ship's fly on");
    assert_eq!(step(&mut app, Some(Kind::Detonate { ship: me, bank: 2 })), (0, vec![], vec![]), "nothing left of the bank to set off");
    let (shoots, ..) = step(&mut app, None);
    assert_eq!(shoots, 3, "the other bank's shell splits at its own time (0.1 s)");
}

#[test]
#[ignore = "needs imported assets"]
fn an_expiring_torpedo_plays_its_impact_and_a_shell_does_not() {
    for (gun, torpedo) in [("Gun_Torpedo", true), ("Gun_CannonBall_Heavy", false)] {
        let mut app = App::new();
        let lib = crate::testutil::lib();
        app.add_plugins((TaskPoolPlugin::default(), AssetPlugin::default()))
            .init_resource::<Time>()
            .init_resource::<FxLib>()
            .insert_resource(SimRng::new(7))
            .init_resource::<crate::scenario::Difficulty>()
            .add_message::<Sfx>()
            .add_message::<Hit>()
            .add_message::<Destroyed>()
            .add_message::<Detonate>()
            .add_message::<Shoot>()
            .add_message::<crate::combat::Tethered>()
            .add_message::<crate::decals::Scar>()
            .insert_resource(Spawn(None))
            .add_systems(Update, (crate::tick_start, spawn_once, shells).chain());
        let bullet = lib.guns[gun].bullet.clone();
        let shell = Shell { lifetime: 0.05, hp: 1.0, ..test_shell(&lib, &bullet, Entity::PLACEHOLDER) };
        app.insert_resource(lib);
        app.world_mut().resource_mut::<Spawn>().0 = Some(shell);
        let mut sounds = vec![];
        for _ in 0..5 {
            app.world_mut().resource_mut::<Time>().advance_by(std::time::Duration::from_secs_f32(0.033));
            app.update();
            sounds.extend(app.world_mut().resource_mut::<Messages<Sfx>>().drain().map(|s| s.name));
        }
        assert_eq!(sounds.iter().any(|n| n.contains("Torpedo_Impact")), torpedo, "{gun}: {sounds:?}");
    }
}

/// A torpedo whose target is despawned mid-flight (a ship destroyed and removed) does not hang (#712): it keeps flying at its speed
/// and goes off with its impact when its lifetime ends.
#[test]
#[ignore = "needs imported assets"]
fn a_torpedo_whose_target_is_despawned_flies_on_and_goes_off_at_its_lifetime() {
    let mut app = App::new();
    let lib = crate::testutil::lib();
    app.add_plugins((TaskPoolPlugin::default(), AssetPlugin::default()))
        .init_resource::<Time>()
        .init_resource::<FxLib>()
        .insert_resource(SimRng::new(7))
        .init_resource::<crate::scenario::Difficulty>()
        .add_message::<Sfx>()
        .add_message::<Hit>()
        .add_message::<Destroyed>()
        .add_message::<Detonate>()
        .add_message::<Shoot>()
        .add_message::<crate::combat::Tethered>()
        .add_message::<crate::decals::Scar>()
        .insert_resource(Spawn(None))
        .add_systems(Update, (crate::tick_start, spawn_once, shells).chain());
    let gone = app.world_mut().spawn_empty().id();
    let bullet = lib.guns["Gun_Torpedo"].bullet.clone();
    let speed = lib.bullets[&bullet].physics.as_ref().expect("a torpedo has WOT physics").max_speed;
    let shell = Shell { vel: Vec3::NEG_Z * speed, age: 1.0, lifetime: 2.0, hp: 1.0, target: Some(gone), ..test_shell(&lib, &bullet, Entity::PLACEHOLDER) };
    app.insert_resource(lib);
    app.world_mut().resource_mut::<Spawn>().0 = Some(shell);
    let step = |app: &mut App| {
        app.world_mut().resource_mut::<Time>().advance_by(std::time::Duration::from_secs_f32(0.033));
        app.update();
        app.world_mut().resource_mut::<Messages<Sfx>>().drain().map(|s| s.name).collect::<Vec<_>>()
    };
    step(&mut app);
    app.world_mut().despawn(gone);
    let torpedo = |app: &mut App| app.world_mut().query::<(&Shell, &Transform)>().iter(app.world()).map(|(s, t)| (s.vel, t.translation, s.target)).next();
    let (mut sounds, mut last) = (vec![], torpedo(&mut app).expect("in flight").1);
    for i in 0..15 {
        sounds.extend(step(&mut app));
        let (vel, at, target) = torpedo(&mut app).expect("still in flight before its lifetime ends");
        assert_eq!(target, None, "the lost target is dropped");
        assert!(vel.length() > speed * 0.95, "tick {i}: it keeps its speed ({})", vel.length());
        assert!(at.distance(last) > speed * 0.033 * 0.9, "tick {i}: it moves on");
        last = at;
    }
    for _ in 0..30 {
        sounds.extend(step(&mut app));
    }
    assert!(sounds.iter().any(|n| n.contains("Torpedo_Impact")), "it goes off at its lifetime's end: {sounds:?}");
}

/// The rejection list holds a shell's firer for its first second: the list is emptied on the first tick whose age is 1.0 s or more,
/// which with 0.033 s ticks is the 31st (1.023 s), and again every 31 ticks after that.
#[test]
fn a_shell_cannot_touch_its_firer_until_its_31st_tick() {
    let mut age = 0.0_f32;
    let mut first = None;
    for tick in 1..=40 {
        age += 0.033;
        if !shells::firer_exempt(age) {
            first = Some(tick);
            break;
        }
    }
    assert_eq!(first, Some(31));
    assert!(shells::firer_exempt(30.0 * 0.033));
    assert!(!shells::firer_exempt(31.0 * 0.033));
}

#[test]
fn a_shell_roll_is_a_whole_number_inside_its_range() {
    let mut rng = Rng::new(3);
    let rolls: Vec<f32> = (0..200).map(|_| damage_roll(14.5, 20.4, &mut rng)).collect();
    assert!(rolls.iter().all(|r| r.fract() == 0.0 && (14.0..=20.0).contains(r)));
    assert!(rolls.iter().any(|r| *r != rolls[0]), "still random");
}

#[test]
fn a_torpedo_steps_its_height_by_a_fixed_amount_per_tick() {
    assert_eq!(torpedo_height_step(0.0, 1.0), 0.025);
    assert_eq!(torpedo_height_step(0.0, -1.0), -0.025);
    assert_eq!(torpedo_height_step(1.0, 1.04), 1.0, "within 0.05 of the target: no step");
    assert_eq!(torpedo_height_step(3.0, 10.0), 3.0, "bounded to +/-3");
    assert_eq!(torpedo_height_step(-3.0, -10.0), -3.0);
    let mut y = 0.0;
    for _ in 0..40 {
        y = torpedo_height_step(y, 5.0);
    }
    assert!((y - 1.0).abs() < 1e-4, "40 ticks climb one unit: {y}");
}

/// A hull that has been dying for `secs` seconds.
fn dying_for(secs: f32) -> Sinking {
    let mut s = Sinking::new();
    s.elapsed = secs;
    s.stepped = secs >= CLIP_DELAY;
    s
}

#[test]
fn dying_drive_is_capped_at_a_tenth_from_the_clip_start() {
    let h = Health { sections: vec![5.0, 0.0, 7.0], core: 0.0, destroyed: true, struck: false };
    assert!(dying_for(CLIP_DELAY - 0.01).drive_health(&h).is_none(), "the sections die 0.14 s after the kill, not at once");
    let wreck = dying_for(CLIP_DELAY).drive_health(&h).unwrap();
    assert_eq!(wreck.sections, vec![0.0; 3]);
    assert_eq!(h.sections, vec![5.0, 0.0, 7.0], "the stored health is not touched");
}

#[test]
#[ignore = "needs imported assets"]
fn wrecked_hull_keeps_a_tenth_of_speed_and_turning() {
    let lib = crate::testutil::lib();
    let class = &lib.classes[lib.index("Ship_Navy_Cutter")];
    let h = Health { sections: vec![1.0; class.sections.len()], core: 0.0, destroyed: true, struck: false };
    let wreck = dying_for(CLIP_DELAY).drive_health(&h).unwrap();
    assert!((speed_factor(class, &wreck) - 0.1).abs() < 1e-6, "speed {}", speed_factor(class, &wreck));
    assert!((turn_factor(class, &wreck) - 0.1).abs() < 1e-6, "turn {}", turn_factor(class, &wreck));
}

/// The death wipe takes down exactly the sections not yet lost (retail Man-O-War, one staged kill: at the wipe sections 4, 6, 7 and 8
/// still had 197, 173, 176 and 145 hit points, the rest were at 0 and had already dropped their pieces).
#[test]
fn death_wipe_takes_the_sections_that_are_still_standing() {
    let hp = [0.0, 0.0, 0.0, 0.0, 197.0, 0.0, 173.0, 176.0, 145.0];
    let fx = DamageFx(hp.iter().map(|h| (if *h > 0.0 { 1 } else { 4 }, None)).collect());
    assert_eq!(fx.standing(), vec![4, 6, 7, 8]);
    assert!(DamageFx(vec![(4, None); 3]).standing().is_empty(), "nothing left to wipe: no second piece for a section already lost");
}

/// Every muzzle of a mount launches a shell on each shot (docs/re/gunnery.md#muzzles): on a Procyon cruiser, whose dual mounts
/// have two muzzles, the shells launched in a tick equal the muzzle counts of the guns that shot in that tick.
#[test]
#[ignore = "needs imported assets"]
fn a_dual_mount_launches_a_shell_from_every_muzzle_on_each_shot() {
    let mut app = asset_app();
    app.add_message::<Sfx>()
        .add_message::<Fired>()
        .add_message::<Hit>()
        .add_message::<Destroyed>()
        .add_message::<Detonate>()
        .add_message::<Shoot>()
        .add_message::<crate::combat::Tethered>()
        .add_message::<crate::decals::Scar>()
        .init_resource::<Time>()
        .init_resource::<FxLib>()
        .insert_resource(crate::testutil::lib())
        .insert_resource(SimRng::new(7))
        .init_resource::<crate::scenario::Difficulty>()
        .insert_resource(Look { mesh: default(), shell: default(), enemy_shell: default() })
        .init_resource::<crate::environment::Sensors>()
        .add_systems(PreUpdate, crate::environment::refresh_sensors)
        .add_systems(Update, (crate::tick_start.before(fire), fire, shells.after(fire)));
    let assets = app.world().resource::<AssetServer>().clone();
    let lib = crate::testutil::lib();
    let c = lib.index("Ship_Procyon_Cruiser");
    let spawn = |app: &mut App, side, x: f32| {
        let ship = Ship { heading: 0.0, ..Ship::new(c, side) };
        let e = app.world_mut().spawn((Transform::from_xyz(x, 0.0, 0.0), ship, Health::new(&lib.classes[c]), Fires::default())).id();
        let states = spawn_guns(&mut app.world_mut().commands(), &assets, &lib, e, c);
        app.world_mut().entity_mut(e).insert(states);
        app.world_mut().flush();
        e
    };
    let me = spawn(&mut app, Side::Player, 0.0);
    app.world_mut().entity_mut(me).insert(PlayerShip);
    let enemy = spawn(&mut app, Side::Enemy, 60.0);
    order_target(app.world_mut(), Some(enemy), None, ManualFire { auto: true, ..default() });
    let (mut dual_shots, mut single_shots) = (0, 0);
    let mut seen = std::collections::HashSet::new();
    for _ in 0..400 {
        let before: Vec<(f32, u32)> = app.world().get::<GunStates>(me).unwrap().0.iter().map(|s| (s.cooldown, s.burst_left)).collect();
        app.world_mut().resource_mut::<Time>().advance_by(std::time::Duration::from_secs_f32(0.05));
        app.update();
        let expected: usize = app
            .world()
            .get::<GunStates>(me)
            .unwrap()
            .0
            .iter()
            .zip(&before)
            .filter(|(s, (cooldown, left))| s.cooldown > *cooldown || s.burst_left < *left)
            .map(|(s, _)| {
                let n = lib.guns[&s.gun].muzzles.len();
                if n > 1 {
                    dual_shots += 1
                } else {
                    single_shots += 1
                }
                n
            })
            .sum();
        let launched = app.world_mut().query::<(Entity, &Shell)>().iter(app.world()).filter(|(e, s)| s.shooter == me && seen.insert(*e)).count();
        assert_eq!(launched, expected, "shells launched in a tick = muzzles of the guns that shot");
    }
    assert!(dual_shots > 0, "a dual mount shot ({single_shots} single-muzzle shots)");
}

/// A sunk ship is queued for removal when its break-up ends: it is still there for the rest of that tick and gone after the start of the next.
#[test]
#[ignore = "needs imported assets"]
fn a_sunk_ship_is_removed_at_the_start_of_the_tick_after_its_breakup() {
    let mut app = asset_app();
    app.add_message::<Sfx>()
        .init_resource::<Time>()
        .init_resource::<FxLib>()
        .insert_resource(crate::testutil::lib())
        .add_systems(Update, (crate::tick_start, sink_clock.after(crate::tick_start)));
    let lib = crate::testutil::lib();
    let c = lib.index("Ship_Navy_Cutter");
    let mut health = Health::new(&lib.classes[c]);
    health.destroyed = true;
    health.core = 0.0;
    let e = app.world_mut().spawn((Transform::default(), Ship::new(c, Side::Enemy), health, Visibility::default(), dying_for(60.0))).id();
    app.update();
    assert!(app.world().get_entity(e).is_ok(), "queued: it runs the rest of this tick");
    assert!(app.world().get::<crate::Removed>(e).is_some());
    app.update();
    assert!(app.world().get_entity(e).is_err(), "gone at the start of the next tick");
}

/// The player's Comet (Navy Torpedo) and a Pirate Sloop 60 units off its bow, with the gunnery systems; and the Comet's lancer bank.
fn comet_and_sloop() -> (App, Entity, Entity, usize) {
    let mut app = asset_app();
    app.add_message::<Sfx>()
        .add_message::<Fired>()
        .add_message::<Hit>()
        .add_message::<Destroyed>()
        .add_message::<Detonate>()
        .add_message::<Shoot>()
        .add_message::<crate::combat::Tethered>()
        .add_message::<crate::decals::Scar>()
        .init_resource::<Time>()
        .init_resource::<FxLib>()
        .insert_resource(crate::testutil::lib())
        .insert_resource(SimRng::new(7))
        .init_resource::<crate::scenario::Difficulty>()
        .insert_resource(Look { mesh: default(), shell: default(), enemy_shell: default() })
        .init_resource::<crate::environment::Sensors>()
        .add_systems(PreUpdate, crate::environment::refresh_sensors)
        .add_systems(Update, (crate::tick_start.before(fire), fire, shells.after(fire)));
    let assets = app.world().resource::<AssetServer>().clone();
    let lib = crate::testutil::lib();
    let spawn = |app: &mut App, class: &str, side, at: Vec3| {
        let c = lib.index(class);
        let ship = Ship { heading: 0.0, ..Ship::new(c, side) };
        let e = app.world_mut().spawn((Transform::from_translation(at), ship, Health::new(&lib.classes[c]), Fires::default())).id();
        let states = spawn_guns(&mut app.world_mut().commands(), &assets, &lib, e, c);
        app.world_mut().entity_mut(e).insert(states);
        app.world_mut().flush();
        e
    };
    let me = spawn(&mut app, "Ship_Navy_Torpedo", Side::Player, Vec3::ZERO);
    app.world_mut().entity_mut(me).insert(PlayerShip);
    let enemy = spawn(&mut app, "Ship_Pirate_Sloop", Side::Enemy, Vec3::new(10.0, 0.0, -60.0));
    let lancer = lib.classes[lib.index("Ship_Navy_Torpedo")].mounts.iter().find(|m| m.gun.contains("Lancer")).expect("the Comet's lancer").bank;
    (app, me, enemy, lancer)
}

/// Lancer bolts the player's Comet launches in its first burst, with the enemy clicked or with panic fire alone.
fn comet_lancer_burst(panic: bool) -> usize {
    let (mut app, me, enemy, _) = comet_and_sloop();
    order_target(app.world_mut(), (!panic).then_some(enemy), None, ManualFire { panic, auto: true, ..default() });
    let (mut bolts, mut first) = (std::collections::HashSet::new(), None);
    // The first burst (0.75 s from first to last bolt), not the next (3.5 s reload).
    for i in 0..200 {
        app.world_mut().resource_mut::<Time>().advance_by(std::time::Duration::from_secs_f32(0.02));
        app.update();
        bolts.extend(app.world_mut().query::<(Entity, &Shell)>().iter(app.world()).filter(|(_, s)| s.shooter == me && s.bullet.contains("Lancer")).map(|(e, _)| e));
        first = first.or((!bolts.is_empty()).then_some(i));
        if first.is_some_and(|f| i > f + 100) {
            break;
        }
    }
    bolts.len()
}

/// A burst is BulletsPerBurst shots whoever chose the target: the Comet's light Lancer (4 bolts, 0.25 s apart) fires all four at a
/// clicked enemy and in panic fire, where the first shot ends the gun's fire request but not its target (docs/re/gunnery.md).
#[test]
#[ignore = "needs imported assets"]
fn a_lancer_burst_is_whole_when_clicked_and_in_panic_fire() {
    assert_eq!(comet_lancer_burst(false), 4, "clicked enemy");
    assert_eq!(comet_lancer_burst(true), 4, "panic fire");
}

/// Lancer bolts the player's Comet launches in 6 s at a clicked Sloop, under the manual fire orders `fire` gives for its lancer bank.
fn comet_bolts_in_six_seconds(fire: impl Fn(usize) -> ManualFire) -> usize {
    let (mut app, me, enemy, lancer) = comet_and_sloop();
    order_target(app.world_mut(), Some(enemy), None, fire(lancer));
    lancer_bolts_in_six_seconds(&mut app, me)
}

/// Lancer bolts the ship `me` launches in 6 s.
fn lancer_bolts_in_six_seconds(app: &mut App, me: Entity) -> usize {
    let mut bolts = std::collections::HashSet::new();
    for _ in 0..300 {
        app.world_mut().resource_mut::<Time>().advance_by(std::time::Duration::from_secs_f32(0.02));
        app.update();
        bolts.extend(app.world_mut().query::<(Entity, &Shell)>().iter(app.world()).filter(|(_, s)| s.shooter == me && s.bullet.contains("Lancer")).map(|(e, _)| e));
    }
    bolts.len()
}

/// A click on a bank's icon fires that bank once (the manual: "a bank icon fires only that bank"), and so does a click on the
/// enemy, as in the original; only with auto fire on (not retail, #703) do the guns fire at the clicked enemy on every reload.
#[test]
#[ignore = "needs imported assets"]
fn a_bank_click_fires_that_bank_once_and_only_auto_fire_keeps_firing() {
    let on = comet_bolts_in_six_seconds(|_| ManualFire { auto: true, ..default() });
    assert!(on > 4, "auto fire on: a burst every reload ({on} bolts)");
    assert_eq!(comet_bolts_in_six_seconds(|_| ManualFire::default()), 0, "the default: nothing without a click");
    assert_eq!(comet_bolts_in_six_seconds(|bank| ManualFire { bank: Some(bank), ..default() }), 4, "one click: one whole burst");
    assert_eq!(comet_bolts_in_six_seconds(|bank| ManualFire { bank: Some(bank + 100), ..default() }), 0, "another bank's click");
    assert_eq!(comet_bolts_in_six_seconds(|_| ManualFire { volley: true, ..default() }), 4, "a click on the enemy: every ready bank, once");
}

/// The Dummy stance silences a computer captain's ship, not a human's command ship: mission 9's derelict StarHammer is a Dummy when the
/// player takes it over, and must fire its mortar.
#[test]
#[ignore = "needs imported assets"]
fn a_command_ship_taken_over_as_a_dummy_fires() {
    let (mut app, me, enemy, _) = comet_and_sloop();
    app.world_mut().entity_mut(me).insert(crate::campaign::MissionShip { visible: true, stance: crate::rules::Stance::Dummy, ..default() });
    order_target(app.world_mut(), Some(enemy), None, ManualFire { volley: true, ..default() });
    assert_eq!(lancer_bolts_in_six_seconds(&mut app, me), 4, "the human's volley");
}

#[test]
fn state_enums_keep_the_frame_and_art_indices() {
    assert_eq!([BankState::Ready, BankState::Recharging, BankState::Destroyed, BankState::OutOfRange].map(BankState::index), [0, 1, 2, 3]);
}

/// A synthetic gun with the fields `gun_def` needs; a beam gun when `beam`.
fn beam_gun(beam: bool) -> crate::data::GunDef {
    let mut data = serde_json::json!({
        "BulletsPerBurst": 1, "BulletAffectedByGravity": false, "BulletTypeName_Primary": "Bullet_X",
        "EffectiveRange_Range": 100.0, "LongRange_Range": 200.0, "MaximumRange_Range": 300.0,
        "EffectiveRange_AccuracyDeviation": 0.2, "LongRange_AccuracyDeviation": 0.4, "MaximumRange_AccuracyDeviation": 0.8,
        "MuzzleSpeed": 100.0, "TimeBetweenBursts": 5.0, "DuringBurstReloadTime": 0.1, "HorizontalRotationSpeed": 1.0,
        "VerticalRotationSpeed": 1.0, "VerticalMinAngle": 0.0, "VerticalMaxAngle": 1.0,
        "visual": { "muzzles": [], "pivot": [0.0, 0.0, 0.0] },
    });
    if beam {
        data["beam"] = serde_json::json!({"charge": 2.0, "duration": 30.0, "tick": 0.25, "ramp": 0.6, "max_power": 2.0});
    }
    crate::data::gun_def(&data)
}

/// A beam obeys the cloak hold and (not retail) the line-of-fire hold of the shell guns (`beam_held`, `beam_step`). Asset-free.
#[test]
fn a_beam_holds_while_its_ship_is_cloaked_or_a_friend_is_on_the_line_and_fires_on_a_clear_line() {
    let gun = beam_gun(true);
    let def = gun.beam.clone().unwrap();
    assert!(!gun.cloak_fire, "a beam gun cannot fire cloaked, as the other guns that are not exempt");
    let line = (Vec3::ZERO, Vec3::new(0.0, 0.0, -200.0));
    let friend = |x: f32| [(Vec3::new(x, 0.0, -100.0), 10.0)];
    let step = |phase: &mut beam::Phase, cloaked: bool, friends: &[(Vec3, f32)]| {
        let blocked = crate::line_of_fire::friend_in_line(line.0, line.1, friends.iter().copied());
        gunnery::beam_step(phase, &def, 0.1, true, gunnery::beam_held(cloaked && !gun.cloak_fire, blocked, &gun), 300.0)
    };
    let mut clear = beam::Phase::Idle;
    assert!(matches!(step(&mut clear, false, &friend(80.0)), beam::Step::Charge), "a friend well off the line: the beam charges");
    let mut phase = beam::Phase::Idle;
    assert!(matches!(step(&mut phase, true, &[]), beam::Step::None) && phase == beam::Phase::Idle, "cloaked: it does not start");
    assert!(matches!(step(&mut phase, false, &friend(0.0)), beam::Step::None) && phase == beam::Phase::Idle, "a friend on the line: it does not start");
    // Held while charging (or firing): the beam is dropped, not carried on through the friend or the cloak.
    for held in [(true, 80.0), (false, 0.0)] {
        let mut charging = beam::Phase::Charging { t: 0.5 };
        step(&mut charging, held.0, &friend(held.1));
        assert_eq!(charging, beam::Phase::Idle, "{held:?}");
    }
    // A gun that may fire cloaked is not held by the cloak (the line still holds it).
    let mut cloak_gun = beam_gun(true);
    cloak_gun.cloak_fire = true;
    assert!(!gunnery::beam_held(!cloak_gun.cloak_fire, false, &cloak_gun) && gunnery::beam_held(!cloak_gun.cloak_fire, true, &cloak_gun));
}

/// Not retail: a beam that is charging or firing when its ship is abandoned (`OP Abandon Ship`) stops, as on a sunk ship; `fire` no
/// longer runs the cycle of an abandoned ship, so nothing else would end it. Asset-free.
#[test]
fn the_beams_of_an_abandoned_ship_stop() {
    let gun = beam_gun(true);
    assert!(gun.beam.is_some());
    let mut class = crate::fixed_tests::synthetic_class();
    class.mounts = (0..2).map(|_| crate::data::Mount { pos: Vec3::ZERO, rot: Quat::IDENTITY, arc: std::f32::consts::TAU, gun: "Gun_Beam".into(), bank: 0, parent: None }).collect();
    let mut app = App::new();
    app.insert_resource(Time::<()>::default())
        .insert_resource(Library { classes: vec![class], guns: [("Gun_Beam".to_string(), gun)].into(), bullets: default(), names: default(), clips: default() })
        .init_resource::<FxLib>()
        .insert_resource(SimRng::new(3))
        .init_resource::<crate::scenario::Difficulty>()
        .add_message::<Sfx>()
        .add_message::<Hit>()
        .add_message::<crate::decals::Scar>()
        .add_systems(Update, beam::burn);
    let state = |phase| GunState {
        gun: "Gun_Beam".into(),
        root: Entity::PLACEHOLDER,
        cooldown: 0.0,
        burst_left: 0,
        burst_timer: 0.0,
        base: Entity::PLACEHOLDER,
        barrel: Entity::PLACEHOLDER,
        muzzles: vec![],
        yaw: 0.0,
        pitch: 0.0,
        aligned: false,
        was_aligned: false,
        lob_wait: None,
        in_range: false,
        dev: 0.0,
        beam: phase,
        request: Default::default(),
        rock_ask: false,
    };
    let firing = beam::Phase::Firing { t: 1.0, victim: None, on: 0.0, tick: 0.0, length: 300.0 };
    let ship = |app: &mut App, x: f32| {
        let guns = GunStates(vec![state(firing), state(beam::Phase::Charging { t: 0.5 })]);
        app.world_mut()
            .spawn((
                Ship::new(0, Side::Player),
                Health { sections: vec![], core: 100.0, destroyed: false, struck: false },
                Fires::default(),
                Transform::from_xyz(x, 0.0, 0.0),
                guns,
            ))
            .id()
    };
    let (crewed, wreck) = (ship(&mut app, 0.0), ship(&mut app, 5000.0));
    app.world_mut().entity_mut(wreck).insert(crate::lifeboats::Abandoned);
    app.world_mut().resource_mut::<Time>().advance_by(std::time::Duration::from_secs_f32(0.1));
    app.update();
    let phases = |e: Entity| app.world().get::<GunStates>(e).unwrap().0.iter().map(|g| g.beam).collect::<Vec<_>>();
    assert_eq!(phases(wreck), [beam::Phase::Idle, beam::Phase::Idle], "a firing beam and a charging one both stop");
    assert!(matches!(phases(crewed)[..], [beam::Phase::Firing { .. }, beam::Phase::Charging { .. }]), "a crewed ship's beams run on");
}

/// docs/re/campaign.md: a kind's damage is 1 - current over maximum hit points summed over that kind's sections, the core left out.
#[test]
fn vital_damage_sums_hit_points_per_section_kind() {
    let sec = |hp: f32, mission: bool| crate::data::Section { hp, vital: true, mission, ..default() };
    let d = vital_damage(&[sec(100.0, true), sec(300.0, false)], &[0.0, 150.0]);
    assert_eq!(d[0], Some(1.0 - 150.0 / 400.0));
    assert_eq!(d[3], Some(1.0));
    assert_eq!((d[1], d[2]), (None, None));
}

/// #950: the destroyed check holds off a ship under a script floor, but not one the black hole swallowed (no hit), and a lifeboat (no
/// vital section) still sinks rather than being only marked dead; a hull a rule destroyed credits nobody. Once the floor goes, the held
/// ship dies at its next hit, not before. Asset-free.
#[test]
fn the_destroyed_check_spares_the_floor_but_not_the_hole_or_a_boat() {
    let mut app = App::new();
    let mut class = crate::fixed_tests::synthetic_class();
    class.sections = vec![crate::data::Section { hp: 10.0, vital: true, ..default() }];
    let boat_class = crate::fixed_tests::synthetic_class();
    app.insert_resource(Library { classes: vec![class, boat_class], guns: default(), bullets: default(), names: default(), clips: default() })
        .init_resource::<LastDamager>()
        .add_message::<Hit>()
        .add_message::<Destroyed>()
        .add_message::<crate::lifeboats::ShipLost>()
        .add_systems(Update, (note_damagers, deaths).chain());
    let floored = |invuln| crate::campaign::MissionShip { invuln, ..default() };
    let ship = |app: &mut App, class: usize, invuln: f32| {
        app.world_mut().spawn((Ship::new(class, Side(1)), Health { sections: vec![0.0], core: 0.0, destroyed: false, struck: false }, floored(invuln))).id()
    };
    let (held, swallowed, boat, ruled) = (ship(&mut app, 0, 0.1), ship(&mut app, 0, 0.1), ship(&mut app, 1, 0.0), ship(&mut app, 0, 0.0));
    app.world_mut().entity_mut(swallowed).insert(crate::blackhole::Swallowed);
    app.world_mut().entity_mut(boat).insert(crate::lifeboats::Lifeboat);
    app.world_mut().entity_mut(ruled).insert(RuleDestroyed);
    let shooter = app.world_mut().spawn_empty().id();
    app.world_mut().write_message(Hit { shooter, victim: ruled, side: Some(Side::Player), gun: true });
    app.update();
    let sinking = |e| app.world().get::<Sinking>(e).is_some();
    assert!(!sinking(held) && !app.world().get::<Health>(held).unwrap().destroyed, "under a floor: afloat at 0");
    assert!(sinking(swallowed) && sinking(boat) && sinking(ruled), "the hole's, the boat and the rule's go down");
    assert!(app.world_mut().resource_mut::<Messages<Destroyed>>().drain().next().is_none(), "a shell between the rule and the check credits nobody");
    // The floor goes: the held ship waits for its next hit, as the original checks only after a hit.
    app.world_mut().get_mut::<crate::campaign::MissionShip>(held).unwrap().invuln = 0.0;
    app.update();
    app.update();
    assert!(!app.world().get::<Health>(held).unwrap().destroyed, "no hit yet: still afloat at 0");
    let class = app.world().resource::<Library>().classes[0].clone();
    let mut hp = app.world_mut().get_mut::<Health>(held).unwrap();
    apply_hit(&class, &mut hp, 0, &|_| [1.0, 1.0, 0.0, 0.0, 0.0], 0.0, Profile::UNCREWED, &mut Rng::default());
    app.update();
    let sinking = |e| app.world().get::<Sinking>(e).is_some();
    assert!(sinking(held), "its next hit sinks it");
}

/// A ship that starts sinking sends one `Destroyed`, credited to the ship that last damaged it; the black hole's victims, hulls nobody
/// damaged and a second pass credit nothing. Asset-free.
#[test]
fn a_sinking_ship_sends_one_destroyed_credited_to_its_last_damager() {
    let mut app = App::new();
    let mut class = crate::fixed_tests::synthetic_class();
    class.sections = vec![crate::data::Section { hp: 10.0, vital: true, ..default() }];
    app.insert_resource(Library { classes: vec![class], guns: default(), bullets: default(), names: default(), clips: default() })
        .init_resource::<LastDamager>()
        .add_message::<Hit>()
        .add_message::<Destroyed>()
        .add_message::<crate::lifeboats::ShipLost>()
        .add_systems(Update, (note_damagers, deaths).chain());
    let ship = |app: &mut App, core: f32| app.world_mut().spawn((Ship::new(0, Side::Player), Health { sections: vec![10.0], core, destroyed: false, struck: false })).id();
    let (first, last, victim, unhit, swallowed) = (ship(&mut app, 100.0), ship(&mut app, 100.0), ship(&mut app, 0.0), ship(&mut app, 0.0), ship(&mut app, 0.0));
    app.world_mut().entity_mut(swallowed).insert(crate::blackhole::Swallowed);
    for (shooter, victim) in [(first, victim), (last, victim), (first, swallowed)] {
        app.world_mut().write_message(Hit { shooter, victim, side: None, gun: true });
    }
    app.update();
    let sent: Vec<_> = app.world_mut().resource_mut::<Messages<Destroyed>>().drain().map(|d| (d.by, d.victim)).collect();
    assert_eq!(sent, vec![(last, victim)], "only the shot hull, credited to the last shooter; not the unhit one ({unhit:?}) or the swallowed one");
    assert!(app.world().get::<Sinking>(victim).is_some() && app.world().get::<Sinking>(unhit).is_some(), "all three start sinking");
    app.update();
    assert!(app.world_mut().resource_mut::<Messages<Destroyed>>().drain().next().is_none(), "once, not every frame");
}

/// A shell of `bullet` fired by `shooter` for the player's side: at rest, no target, no ricochet; a test sets what it needs.
pub(crate) fn test_shell(lib: &Library, bullet: &str, shooter: Entity) -> Shell {
    Shell {
        vel: Vec3::ZERO,
        age: 0.0,
        lifetime: 5.0,
        gravity: 0.0,
        bullet: bullet.into(),
        torpedo: lib.bullets.get(bullet).is_some_and(|b| b.torpedo),
        side: Side::Player,
        shooter,
        target: None,
        angular_velocity: 0.0,
        payload: lib.bullets[bullet].payload,
        aim: None,
        pd: false,
        hp: 1.0,
        harmless: false,
        ricochet: -1000.0,
        mine_scan: Default::default(),
        split: 0,
    }
}

/// A computer ship may shoot an animal (a dragon) hostile to its own side even when the human is allied with it, and not one allied
/// with its side; a rock is anyone's.
#[test]
fn a_computer_ship_shoots_animals_hostile_to_its_own_side_not_the_humans() {
    use super::gunnery::{AimTarget, object_target};
    let (reds, dragons) = (Side(1), Side(2));
    let mut table = crate::alliance::Alliances::default();
    table.set(Side::Player, dragons, true);
    let at = |i| AimTarget { entity: Entity::from_raw_u32(i).unwrap(), position: Vec3::ZERO, velocity: Vec3::ZERO };
    let space = [(at(1), Some(dragons)), (at(2), None)];
    let hit = |t: u32, shooter: Side, table: &crate::alliance::Alliances| object_target(&space, table, at(t).entity, shooter.into(), false).is_some();
    assert!(hit(1, reds, &table), "hostile to the computer's side: its target, though the human's ally");
    assert!(!hit(1, Side::Player, &table), "not the human's foe");
    table.set(reds, dragons, true);
    assert!(!hit(1, reds, &table), "allied with its side: never");
    assert!(hit(2, reds, &table) && hit(2, Side::Player, &table), "a rock is anyone's");
}

/// The command ship's attack click (`spot` in the target's frame) and manual fire, as its player's orders leave them.
fn order_target(w: &mut World, target: Option<Entity>, spot: Option<Vec3>, fire: ManualFire) {
    let e = w.query_filtered::<Entity, With<crate::PlayerShip>>().single(w).expect("a command ship");
    w.entity_mut(e).insert((crate::ship::TargetSlot::order(target, spot), fire));
}

/// #750: a network match gets a new seed each time unless the run was given one (tests and recordings stay repeatable).
#[test]
fn a_network_match_seed_is_new_each_time_unless_the_run_has_one() {
    use crate::combat::SimRng;
    match SimRng::given_seed() {
        Some(seed) => assert_eq!(SimRng::new_match_seed(), seed),
        None => {
            let seeds: std::collections::BTreeSet<u64> = (0..8).map(|_| SimRng::new_match_seed()).collect();
            assert!(seeds.len() > 1, "{seeds:?}");
        }
    }
}

/// #959 Tests: a hit that takes 17 core hit points counts 17 for the statistics (`HitOutcome::core`, sent as `stats::Tally::Core`), and
/// the gun on the section it brought down is a gun kill; a hit on a section only counts nothing.
#[test]
fn a_hit_counts_the_core_points_it_takes_and_the_guns_it_brings_down() {
    let mut class = crate::fixed_tests::synthetic_class();
    let section = |hp, vital, core_pct| crate::data::Section { hp, vital, core_pct, material: "Wood".into(), ..default() };
    class.sections = vec![section(10.0, true, 100.0), section(50.0, false, 0.0)];
    let mount = |parent| crate::data::Mount { pos: Vec3::ZERO, rot: Quat::IDENTITY, arc: 1.0, gun: String::new(), bank: 0, parent };
    class.mounts = vec![mount(Some(0)), mount(Some(1)), mount(None)];
    let mut hp = Health::new(&class);
    let mut rng = Rng::default();
    let side = super::shells::apply_hit(&class, &mut hp, 1, &|_| [5.0, 5.0, 0.0, 0.0, 0.0], 0.0, Profile::UNCREWED, &mut rng);
    assert_eq!((side.core, side.guns, hp.sections[1]), (0.0, 0, 45.0), "a section-only hit");
    let vital = super::shells::apply_hit(&class, &mut hp, 0, &|_| [17.0, 17.0, 0.0, 0.0, 0.0], 0.0, Profile::UNCREWED, &mut rng);
    assert_eq!((hp.core, vital.core, vital.guns), (83.0, 17.0, 1), "17 core points (17 x 100 %), one gun lost with its section");
    let again = super::shells::apply_hit(&class, &mut hp, 0, &|_| [17.0, 17.0, 0.0, 0.0, 0.0], 0.0, Profile::UNCREWED, &mut rng);
    assert_eq!((again.core, again.guns), (17.0, 0), "a dead vital section bleeds again; its gun is not lost twice");
    assert_eq!(super::shells::core_lost(10.0, -4.0), 10.0, "below 0 counts as 0");
}

/// Fired messages a test world saw, with their targets.
#[derive(Resource, Default)]
struct FiredAt(Vec<(Entity, Option<Entity>)>);
fn note_fired(mut fired: MessageReader<Fired>, mut seen: ResMut<FiredAt>) {
    seen.0.extend(fired.read().map(|f| (f.shooter, f.target)));
}

/// An asset-free world for `fire`: a computer ship of `Side::Enemy` with one `gun` (all-round arc), holding as its captain's target a
/// `Side::Player` ship 50 units ahead; `shooter` and `target` cloaks as given. Returns the app, the shooter and the target.
fn cloak_fire_world(gun: crate::data::GunDef, shooter: Option<crate::cloak::Cloak>, target: Option<crate::cloak::Cloak>) -> (App, Entity, Entity) {
    fire_world(gun, serde_json::json!({}), shooter, target)
}

/// `cloak_fire_world` with `Bullet_X` given the keys of `extra`.
fn fire_world(gun: crate::data::GunDef, extra: serde_json::Value, shooter: Option<crate::cloak::Cloak>, target: Option<crate::cloak::Cloak>) -> (App, Entity, Entity) {
    let mut bullet = serde_json::json!({"lifetime": 1.0, "hitpoints": 1.0, "impact_vol": 1.0, "impact_max": 100.0, "impact_snd": {}, "damage": {}});
    bullet.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
    let mut class = crate::fixed_tests::synthetic_class();
    class.mounts = vec![crate::data::Mount { pos: Vec3::ZERO, rot: Quat::IDENTITY, arc: std::f32::consts::TAU, gun: "Gun_X".into(), bank: 0, parent: None }];
    let make = || Library {
        classes: vec![class.clone()],
        guns: [("Gun_X".to_string(), gun.clone())].into(),
        bullets: [("Bullet_X".to_string(), bullet_def(&bullet))].into(),
        names: default(),
        clips: default(),
    };
    let lib = make();
    let mut app = asset_app();
    app.add_message::<Sfx>()
        .add_message::<Fired>()
        .init_resource::<Time>()
        .init_resource::<FxLib>()
        .init_resource::<FiredAt>()
        .insert_resource(make())
        .insert_resource(SimRng::new(7))
        .insert_resource(Look { mesh: default(), shell: default(), enemy_shell: default() })
        .init_resource::<crate::environment::Sensors>()
        .add_systems(PreUpdate, crate::environment::refresh_sensors)
        .add_systems(Update, (fire, note_fired.after(fire)));
    let assets = app.world().resource::<AssetServer>().clone();
    let spawn = |app: &mut App, side, z: f32, cloak: Option<crate::cloak::Cloak>| {
        let e = app.world_mut().spawn((Transform::from_xyz(0.0, 0.0, z), Ship { heading: 0.0, ..Ship::new(0, side) }, Health::new(&lib.classes[0]), Fires::default())).id();
        let states = spawn_guns(&mut app.world_mut().commands(), &assets, &lib, e, 0);
        app.world_mut().entity_mut(e).insert(states);
        if let Some(c) = cloak {
            app.world_mut().entity_mut(e).insert(c);
        }
        app.world_mut().flush();
        e
    };
    let me = spawn(&mut app, Side::Enemy, 0.0, shooter);
    let foe = spawn(&mut app, Side::Player, -50.0, target);
    app.world_mut().get_mut::<crate::ship::TargetSlot>(me).unwrap().0 = Some(crate::ship::Held { target: foe, age: 0.0, aim: Some(Vec3::ZERO), can_override: true });
    (app, me, foe)
}

fn run_for(app: &mut App, secs: f32) {
    for _ in 0..(secs / 0.05).round() as usize {
        app.world_mut().resource_mut::<Time>().advance_by(std::time::Duration::from_secs_f32(0.05));
        app.update();
    }
}

/// A captain without a target fires at the first human command ship in reach: the same one on every machine of a match, whichever of
/// them is the local player's (`PlayerShip`, a mark that differs between the machines and with it the order queries give ships in).
#[test]
fn a_captain_without_a_target_fires_at_the_same_command_ship_on_every_machine() {
    use crate::commands::{Commander, Player, PlayerId, Players};
    let first_shot = |local: u8| {
        let (mut app, me, first) = cloak_fire_world(beam_gun(false), None, None);
        let human = |side| Player { side, human: true };
        let list = [(PlayerId(0), human(Side::Player)), (PlayerId(1), human(Side(2)))].into();
        app.insert_resource(Players { list, local: PlayerId(local), ..default() });
        let class = crate::fixed_tests::synthetic_class();
        let second = app.world_mut().spawn((Transform::from_xyz(20.0, 0.0, -50.0), Ship { heading: 0.0, ..Ship::new(0, Side(2)) }, Health::new(&class), Fires::default())).id();
        // Armed as the first is: two players' ships of one class differ in their marks only.
        let assets = app.world().resource::<AssetServer>().clone();
        app.world_mut().resource_scope(|w, lib: Mut<Library>| {
            let states = spawn_guns(&mut w.commands(), &assets, &lib, second, 0);
            w.entity_mut(second).insert(states);
        });
        app.world_mut().flush();
        for (i, e) in [first, second, me].into_iter().enumerate() {
            app.world_mut().entity_mut(e).insert(crate::scenario::SpawnIndex(i as u32));
        }
        for (i, e) in [first, second].into_iter().enumerate() {
            app.world_mut().entity_mut(e).insert(Commander(PlayerId(i as u8)));
        }
        app.world_mut().flush();
        assert!(app.world().get::<crate::PlayerShip>([first, second][usize::from(local)]).is_some());
        app.world_mut().get_mut::<crate::ship::TargetSlot>(me).unwrap().0 = None;
        run_for(&mut app, 0.5);
        let shot = app.world().resource::<FiredAt>().0.iter().find(|f| f.0 == me).and_then(|f| f.1);
        shot.map(|t| t == first)
    };
    assert_eq!([first_shot(0), first_shot(1)], [Some(true); 2]);
}

/// #953: a fully cloaked ship is a gun target only for a side in its list: a known viewer's gun picks it, an unknown viewer's does
/// not. (A mine never homes on one whatever is known: that rule is the mines'.) Asset-free.
#[test]
fn a_known_viewers_gun_picks_a_fully_cloaked_ship_and_an_unknown_viewers_does_not() {
    let fired_at = |knows: Vec<Side>| {
        let mut target = crate::cloak::Cloak::new(true);
        target.knows = knows;
        let (mut app, me, foe) = cloak_fire_world(beam_gun(true), None, Some(target));
        run_for(&mut app, 0.5);
        app.world().resource::<FiredAt>().0.contains(&(me, Some(foe)))
    };
    assert!(fired_at(vec![Side::Enemy]), "the shooter's side is in the list: its gun picks the cloaked ship");
    assert!(!fired_at(vec![]), "unknown: it does not");
    assert!(!fired_at(vec![Side(5)]), "known to another side only: it does not");
}

/// #953: firing the light Gattling while fully cloaked adds nobody to the list; a torpedo launcher's shot adds the shooter's own side
/// (a mutual ally) at once. The Player ship in reach has no crew posts, so its draw never succeeds. Asset-free.
#[test]
fn a_torpedo_launcher_shot_while_fully_cloaked_fills_the_list_and_the_light_gattling_does_not() {
    let knows_after = |launcher: bool| {
        let mut gun = beam_gun(false);
        gun.bullet = "Bullet_X".into();
        gun.cloak_fire = true;
        gun.torpedo_launcher = launcher;
        let (mut app, me, _) = cloak_fire_world(gun, Some(crate::cloak::Cloak::new(true)), None);
        run_for(&mut app, 0.5);
        assert!(app.world().resource::<FiredAt>().0.iter().any(|f| f.0 == me), "the gun fired cloaked");
        app.world().get::<crate::cloak::Cloak>(me).unwrap().knows.clone()
    };
    assert_eq!(knows_after(false), Vec::<Side>::new(), "the light Gattling");
    assert_eq!(knows_after(true), vec![Side::Enemy], "a torpedo launcher: its own side at once");
}

/// #953: a gun that cannot fire while cloaked is held from the first moment of cloaking: it neither fires nor turns its turret toward
/// the target (here a target off the beam, so a free turret would turn). Asset-free.
#[test]
fn a_held_gun_neither_fires_nor_tracks_while_cloaked() {
    let mut gun = beam_gun(false);
    gun.bullet = "Bullet_X".into();
    for cloaked in [false, true] {
        let (mut app, me, foe) = cloak_fire_world(gun.clone(), None, None);
        app.world_mut().get_mut::<Transform>(foe).unwrap().translation = Vec3::new(50.0, 0.0, 0.0);
        if cloaked {
            let mut cloak = crate::cloak::Cloak::new(false);
            cloak.state = crate::cloak::State::Cloaking;
            app.world_mut().entity_mut(me).insert(cloak);
        }
        run_for(&mut app, 2.0);
        let yaw = app.world().get::<GunStates>(me).unwrap().0[0].yaw;
        let shots = app.world().resource::<FiredAt>().0.iter().filter(|f| f.0 == me).count();
        if cloaked {
            assert_eq!((yaw, shots), (0.0, 0), "held: the turret angle is unchanged over 2 s and nothing fires");
        } else {
            assert!(yaw.abs() > 1.0 && shots > 0, "free: the turret turns ({yaw}) and fires ({shots})");
        }
    }
}

/// Not retail (#257 step 5): a computer captain never fires a gun whose bullet repairs; the same gun without `repair` fires.
/// Asset-free.
#[test]
fn a_computer_captain_never_fires_a_repair_gun() {
    let shots = |extra: serde_json::Value| {
        let mut gun = beam_gun(false);
        gun.bullet = "Bullet_X".into();
        let (mut app, me, _) = fire_world(gun, extra, None, None);
        run_for(&mut app, 2.0);
        app.world().resource::<FiredAt>().0.iter().filter(|f| f.0 == me).count()
    };
    assert!(shots(serde_json::json!({})) > 0, "a plain gun fires");
    assert_eq!(shots(serde_json::json!({"repair": {"Wood": [5, 10]}})), 0, "a repair gun never does");
}

/// Not retail (#257 step 5): a repair hit adds one rounded roll of the section's material to a living section, never above its maximum;
/// a section at 0, a destroyed ship or a material the table leaves out mends nothing. Asset-free.
#[test]
fn a_repair_hit_mends_a_living_section_up_to_its_maximum() {
    let mut class = crate::fixed_tests::synthetic_class();
    let section = |hp, material: &str| crate::data::Section { hp, material: material.into(), ..default() };
    class.sections = vec![section(100.0, "Hull Wood"), section(100.0, "Hull Wood"), section(50.0, "Iron")];
    let repair: std::collections::HashMap<String, [f32; 2]> = [("Wood".to_string(), [10.0, 10.0])].into();
    let mut hp = Health::new(&class);
    hp.sections = vec![60.0, 0.0, 20.0];
    let mut rng = Rng::default();
    let mend = |hp: &mut Health, k, rng: &mut Rng| super::shells::repair_section(&class, hp, k, &repair, rng);
    assert_eq!((mend(&mut hp, 0, &mut rng), hp.sections[0]), (10.0, 70.0), "one roll of the Wood values");
    hp.sections[0] = 95.0;
    assert_eq!((mend(&mut hp, 0, &mut rng), hp.sections[0]), (5.0, 100.0), "capped at the section's maximum");
    assert_eq!((mend(&mut hp, 1, &mut rng), hp.sections[1]), (0.0, 0.0), "a destroyed section stays down");
    assert_eq!((mend(&mut hp, 2, &mut rng), hp.sections[2]), (0.0, 20.0), "Iron: not in the table");
    hp.sections[0] = 50.0;
    hp.destroyed = true;
    assert_eq!((mend(&mut hp, 0, &mut rng), hp.sections[0]), (0.0, 50.0), "a destroyed ship mends nothing");
    assert_eq!(hp.core, class.core_hp, "the core is never mended nor hurt");
}

/// Not retail (#257 step 5): a repair shell striking an own-side hull heals the struck section and does no damage; one striking a
/// hostile hull does nothing to it. Either is spent, and neither is a Hit.
#[test]
#[ignore = "needs imported assets"]
fn a_repair_shell_heals_a_friendly_hull_and_leaves_a_hostile_one_alone() {
    let mut lib = crate::testutil::lib();
    let c = lib.index("Ship_Navy_Torpedo");
    let (k, sec) = lib.classes[c].sections.iter().enumerate().find(|(_, s)| s.vital).map(|(k, s)| (k, s.clone())).unwrap();
    let [ta, tb, tc] = sec.tris[0];
    let normal = (tb - ta).cross(tc - ta).normalize();
    let at = (ta + tb + tc) / 3.0 + normal * 12.0;
    let mut mend = lib.bullets["Bullet_CannonBall_Heavy"].clone();
    mend.repair = Some(crate::combat::MATERIALS.iter().map(|m| (m.to_string(), [7.0, 7.0])).collect());
    lib.bullets.insert("Bullet_Mend".into(), mend);
    let mut app = App::new();
    app.add_plugins((TaskPoolPlugin::default(), AssetPlugin::default()))
        .init_resource::<Time>()
        .init_resource::<FxLib>()
        .insert_resource(SimRng::new(7))
        .init_resource::<crate::scenario::Difficulty>()
        .add_message::<Sfx>()
        .add_message::<Hit>()
        .add_message::<Destroyed>()
        .add_message::<Detonate>()
        .add_message::<Shoot>()
        .add_message::<crate::combat::Tethered>()
        .add_message::<crate::decals::Scar>()
        .add_systems(Update, (crate::tick_start, shells).chain());
    let shooter = app.world_mut().spawn_empty().id();
    let mut hulls = Vec::new();
    let mut shots = Vec::new();
    for (i, side) in [Side::Player, Side::Enemy].into_iter().enumerate() {
        let ship = Ship { heading: 0.0, ..Ship::new(c, side) };
        let pos = Vec3::new(1000.0 * i as f32, 0.0, 0.0);
        let mut hp = Health::new(&lib.classes[c]);
        hp.sections[k] = sec.hp - 20.0;
        hulls.push(app.world_mut().spawn((Transform::from_translation(pos), ship, hp, Fires::default())).id());
        let shell = Shell { vel: -normal * 200.0, lifetime: 1000.0, hp: 1.0, ..test_shell(&lib, "Bullet_Mend", shooter) };
        shots.push(app.world_mut().spawn((shell, Transform::from_translation(at + pos))).id());
    }
    app.insert_resource(lib);
    let before: Vec<Vec<f32>> = hulls.iter().map(|h| app.world().get::<Health>(*h).unwrap().sections.clone()).collect();
    let mut hit = false;
    for _ in 0..3 {
        app.world_mut().resource_mut::<Time>().advance_by(std::time::Duration::from_secs_f32(0.1));
        app.update();
        hit |= app.world().resource::<Messages<Hit>>().iter_current_update_messages().next().is_some();
    }
    let after: Vec<Vec<f32>> = hulls.iter().map(|h| app.world().get::<Health>(*h).unwrap().sections.clone()).collect();
    let mut healed = before[0].clone();
    healed[k] += 7.0;
    assert_eq!(after[0], healed, "the own-side hull's struck section gains one roll, nothing else changes");
    assert_eq!(after[1], before[1], "the hostile hull is untouched");
    assert!(shots.iter().all(|s| app.world().get_entity(*s).is_err()), "both shells are spent");
    assert!(!hit, "a repair is not a Hit");
}
