use super::*;
use crate::EngineOrder;
use crate::Side;
use std::time::Duration;

#[test]
#[ignore = "needs imported assets"]
fn skirmish_dock_lights_show_on_friendly_bases_only() {
    let mut app = App::new();
    app.init_resource::<FxLib>().add_systems(Update, markers);
    let point = DockPoint { pos: Vec3::Z * 3.0, fwd: Vec3::NEG_Z };
    let mut base = |side| app.world_mut().spawn((Transform::default(), Dockable::new(vec![point], true), MissionBase::new(1, side))).id();
    let (own, enemy) = (base(Side::Player), base(Side::Enemy));
    app.update();
    assert!(!app.world().get::<Dockable>(own).unwrap().markers.is_empty(), "our base shows its dock lights");
    assert!(app.world().get::<Dockable>(enemy).unwrap().markers.is_empty(), "the enemy base shows none");
}

#[test]
#[ignore = "needs imported assets"]
fn mission_two_base_docking_from_the_far_side_reaches_the_dock_round_the_island() {
    let (mut app, lib) = app();
    app.init_resource::<crate::collision::Shapes>().add_systems(Update, crate::collision::sail.after(docked_hold).before(dock_glide));
    let map: Value = serde_json::from_slice(&std::fs::read(assets_dir().join("maps/mission02/map.json")).unwrap()).unwrap();
    let docks = load_docks();
    let mut dockee = None;
    let mut start = Vec3::ZERO;
    for object in map["objects"].as_array().unwrap() {
        let tf = crate::scenario::scenery_transform(object, crate::scenario::game_rotation(&object["rot"]), &crate::scenario::load_scenery());
        let kind = object["type"].as_str().unwrap();
        let body = app.world().resource::<crate::collision::Shapes>().obstacle(kind, &tf);
        let e = app.world_mut().spawn(tf).id();
        if let Some(body) = body {
            app.world_mut().entity_mut(e).insert(body);
        }
        if kind == "Base_AbandonedCamp" {
            let dk = dockable_for(&docks, kind).unwrap();
            let p = dk.world(&tf, 0).0;
            start = (tf.translation - (p - tf.translation).with_y(0.0).normalize() * 280.0).with_y(0.0);
            app.world_mut().entity_mut(e).insert(dk);
            dockee = Some(e);
        }
    }
    let dockee = dockee.unwrap();
    let (s, h) = ship(&lib, "Ship_Navy_Torpedo", Side::Player);
    let me = app.world_mut().spawn((Transform::from_translation(start), s, h, PlayerShip, crate::collision::Drift::default())).id();
    app.world_mut().resource_mut::<Messages<DockMsg>>().write(DockMsg::Dock { docker: me, dockee });
    tick(&mut app, 0.1);
    tick(&mut app, 0.1);
    // The original plans no route: one approach point on the dock axis, and the collision avoider bends the course round the island.
    let d = app.world().get::<Docker>(me).unwrap();
    assert!(!d.ignores_collision(dockee), "the island stays solid on the approach");
    for _ in 0..6000 {
        tick(&mut app, 0.1);
        if app.world().get::<Docker>(me).unwrap().is_docked() {
            return;
        }
    }
    panic!("far-side approach did not reach the dock: {:?}", app.world().get::<Transform>(me).unwrap().translation);
}

/// A computer ship docking at a dockable island of a map: every scenery object placed as the scenario does; returns whether it docked
/// within `secs` from `start` (Bevy frame).
fn docks_at_island(map: &str, island: &str, class: &str, start: Vec3, secs: u32) -> bool {
    let (mut app, lib) = app();
    app.init_resource::<crate::collision::Shapes>().add_systems(Update, crate::collision::sail.after(docked_hold).before(dock_glide));
    let map: Value = serde_json::from_slice(&std::fs::read(assets_dir().join(format!("maps/{map}/map.json"))).unwrap()).unwrap();
    let docks = load_docks();
    let mut dockee = None;
    for object in map["objects"].as_array().unwrap() {
        let tf = crate::scenario::scenery_transform(object, crate::scenario::game_rotation(&object["rot"]), &crate::scenario::load_scenery());
        let kind = object["type"].as_str().unwrap();
        let body = app.world().resource::<crate::collision::Shapes>().obstacle(kind, &tf);
        let e = app.world_mut().spawn(tf).id();
        if let Some(body) = body {
            app.world_mut().entity_mut(e).insert(body);
        }
        if kind == island {
            app.world_mut().entity_mut(e).insert(dockable_for(&docks, kind).unwrap());
            dockee = Some(e);
        }
    }
    let (s, h) = ship(&lib, class, Side::Enemy);
    let me = app.world_mut().spawn((Transform::from_translation(start), s, h, crate::collision::Drift::default())).id();
    app.world_mut().resource_mut::<Messages<DockMsg>>().write(DockMsg::Dock { docker: me, dockee: dockee.unwrap() });
    (0..secs * 10).any(|_| {
        tick(&mut app, 0.1);
        app.world().get::<Docker>(me).is_some_and(Docker::is_docked)
    })
}

#[test]
#[ignore = "needs imported assets"]
fn a_computer_ship_docks_at_border_disputes_centre_island_from_the_south_east() {
    // From here the remake's approach point fell on the island's land and the ship parked for good. The original puts it
    // on the dock axis on the ship's side, unchecked, and lets the collision avoider take the ship there.
    assert!(docks_at_island("border_dispute", "Island_Large01", "Ship_Procyon_Sloop", Vec3::new(141.0, 0.0, -173.0), 300));
}

#[test]
#[ignore = "needs imported assets"]
fn coventry_docks_and_repairs_at_norville_on_the_flight_plane() {
    let (mut app, lib) = app();
    app.init_resource::<crate::collision::Shapes>().add_systems(Update, crate::collision::sail.after(docked_hold).before(dock_glide));
    let map: Value = serde_json::from_slice(&std::fs::read(assets_dir().join("maps/mission02/map.json")).unwrap()).unwrap();
    let mission: Value = serde_json::from_slice(&std::fs::read(assets_dir().join("maps/mission02/mission.json")).unwrap()).unwrap();
    let kind = "Base_Safetytown";
    let object = map["objects"].as_array().unwrap().iter().find(|o| o["type"] == kind).unwrap();
    let docks = load_docks();
    let tf = crate::scenario::scenery_transform(object, crate::scenario::game_rotation(&object["rot"]), &crate::scenario::load_scenery());
    let dk = dockable_for(&docks, kind).unwrap();
    let (point, axis) = dk.world(&tf, 0);
    assert!(point.y.abs() < 0.01);
    let body = app.world().resource::<crate::collision::Shapes>().obstacle(kind, &tf).unwrap();
    let dockee = app.world_mut().spawn((tf, dk, body)).id();
    let class = mission["ships"].as_array().unwrap().iter().find(|s| s["name"] == "SS Coventry").unwrap()["type"].as_str().unwrap();
    let (s, mut h) = ship(&lib, class, Side::Player);
    let full = h.core;
    h.core *= 0.25;
    let start = point + axis * lib.classes[s.class].length * 2.0;
    let me = app.world_mut().spawn((Transform::from_translation(start), s, h, crate::collision::Drift::default())).id();
    app.world_mut().resource_mut::<Messages<DockMsg>>().write(DockMsg::Dock { docker: me, dockee });
    for _ in 0..6000 {
        tick(&mut app, 0.1);
        if app.world().get::<Docker>(me).is_some_and(Docker::is_docked) {
            assert!(app.world().get::<Transform>(me).unwrap().translation.y.abs() < 0.01);
            tick(&mut app, 6.0);
            assert_eq!(app.world().get::<Health>(me).unwrap().core, full);
            return;
        }
    }
    panic!("Coventry could not reach Norville: {:?}", app.world().get::<Transform>(me).unwrap().translation);
}

#[test]
#[ignore = "needs imported assets"]
fn towing_detaches_only_its_formation_follower() {
    let (mut w, ids) = crate::ship::movement_tests::fleet_world();
    crate::ship::set_formation(&mut w, Side::Player, Some(crate::ship::Formation::Column), true);
    w.entity_mut(ids[1]).insert(Tower { towee: ids[4] });
    crate::helm::steer_now(&mut w);
    assert!(!w.get::<crate::ship::FleetPilot>(ids[1]).unwrap().hold);
    assert!(w.get::<crate::ship::FleetPilot>(ids[2]).unwrap().hold);
}

/// A computer ship docks for repair once two sections are down to half or less (a destroyed one does not count), at the
/// nearest friendly dock; the human's ships and healthy ships do not.
#[test]
#[ignore = "needs imported assets"]
fn computer_ship_with_two_half_sections_sails_for_the_nearest_dock() {
    let (mut app, lib) = app();
    app.add_systems(Update, ai_repair_dock.before(handle_messages));
    let docks = load_docks();
    let base = |app: &mut App, x: f32| app.world_mut().spawn((Transform::from_xyz(x, 0.0, 0.0), dockable_for(&docks, "Base_Safetytown").unwrap())).id();
    base(&mut app, 900.0);
    let near = base(&mut app, -300.0);
    let hurt = |app: &mut App, side: Side, halves: &[usize], dead: &[usize]| {
        let (s, mut h) = ship(&lib, "Ship_Pirate_Barque", side);
        for &i in halves {
            h.sections[i] *= 0.5;
        }
        for &i in dead {
            h.sections[i] = 0.0;
        }
        app.world_mut().spawn((Transform::default(), s, h, crate::collision::Drift::default())).id()
    };
    let two = hurt(&mut app, Side::Enemy, &[0, 1], &[]);
    let one = hurt(&mut app, Side::Enemy, &[0], &[1]);
    let ours = hurt(&mut app, Side::Player, &[0, 1], &[]);
    tick(&mut app, 0.1);
    tick(&mut app, 0.1);
    assert_eq!(app.world().get::<Docker>(two).map(|d| d.dockee), Some(near));
    assert!(app.world().get::<Docker>(one).is_none() && app.world().get::<Docker>(ours).is_none());
    assert!(!needs_repair(&lib, &ship(&lib, "Ship_Pirate_Barque", Side::Enemy).0, &ship(&lib, "Ship_Pirate_Barque", Side::Enemy).1));
}

/// #719: the repair decision is per owner player, not per side. With a second human on the enemy team and a computer ally on the human's
/// team, the second human's hurt ship stays and the allied computer's sails for a dock.
#[test]
#[ignore = "needs imported assets"]
fn repair_docking_is_for_computer_players_whatever_their_team() {
    use crate::commands::{Player, PlayerId, Players};
    let (mut app, lib) = app();
    app.add_systems(Update, ai_repair_dock.before(handle_messages));
    let docks = load_docks();
    let dock = app.world_mut().spawn((Transform::from_xyz(-300.0, 0.0, 0.0), dockable_for(&docks, "Base_Safetytown").unwrap())).id();
    let player = |side, human| Player { side, human };
    let list = [(PlayerId(0), player(Side::Player, true)), (PlayerId(1), player(Side::Enemy, true)), (PlayerId(2), player(Side(2), false))];
    app.insert_resource(Players { list: list.into(), local: PlayerId(0), ..Default::default() });
    let mut table = crate::alliance::Alliances::default();
    table.set(Side::Player, Side(2), true); // the computer ally, on the human's team
    app.insert_resource(table);
    let hurt = |app: &mut App, side: Side| {
        let (s, mut h) = ship(&lib, "Ship_Pirate_Barque", side);
        h.sections[0] *= 0.5;
        h.sections[1] *= 0.5;
        app.world_mut().spawn((Transform::default(), s, h, crate::collision::Drift::default(), crate::ship::FleetMember(1))).id()
    };
    let (rival, ally) = (hurt(&mut app, Side::Enemy), hurt(&mut app, Side(2)));
    tick(&mut app, 0.1);
    tick(&mut app, 0.1);
    assert!(app.world().get::<Docker>(rival).is_none(), "a human player's ship never docks on its own, on any team");
    assert_eq!(app.world().get::<Docker>(ally).map(|d| d.dockee), Some(dock), "a computer player's does, on the human's team too");
}

/// In a campaign a Persistent captain keeps to its script (mission 10's damaged convoy left its route for repairs), and a dock out of
/// sight is not considered.
#[test]
#[ignore = "needs imported assets"]
fn campaign_repair_skips_persistent_captains_and_docks_out_of_sight() {
    use crate::rules::Stance;
    let (mut app, lib) = app();
    // "merchants" is a player of the battle, on the ships' side: an owner outside the table would be a side of its own, hostile to them.
    let mut table = crate::alliance::Alliances::default();
    table.add_player("merchants", Side::Enemy);
    app.insert_resource(table).insert_resource(crate::rules::BattleScript::load_id("mission10")).insert_resource(crate::scenario::Battle { campaign: true });
    app.add_systems(Update, ai_repair_dock.before(handle_messages));
    let docks = load_docks();
    let dock = app.world_mut().spawn((Transform::default(), dockable_for(&docks, "Base_Safetytown").unwrap(), MissionBase::new(1, Side::Enemy))).id();
    let sight = lib.classes[lib.index("Ship_Pirate_Barque")].sight;
    let hurt = |app: &mut App, x: f32, stance: Stance| {
        let (s, mut h) = ship(&lib, "Ship_Pirate_Barque", Side::Enemy);
        h.sections[0] *= 0.5;
        h.sections[1] *= 0.5;
        let ms = crate::campaign::MissionShip { stance, visible: true, ..default() };
        app.world_mut().spawn((Transform::from_xyz(x, 0.0, 0.0), s, h, ms, crate::collision::Drift::default())).id()
    };
    let near = hurt(&mut app, 0.5 * sight, Stance::Aggressive);
    let persistent = hurt(&mut app, 0.5 * sight, Stance::Persistent);
    let far = hurt(&mut app, 1.5 * sight, Stance::Aggressive);
    tick(&mut app, 0.1);
    tick(&mut app, 0.1);
    assert_eq!(app.world().get::<Docker>(near).map(|d| d.dockee), Some(dock));
    assert!(app.world().get::<Docker>(persistent).is_none(), "Persistent captains keep their scripted route");
    assert!(app.world().get::<Docker>(far).is_none(), "campaign docks out of sight are not chosen");
}

/// The map's campaign flag (`scenario::Battle`), not a loaded mission, makes docking at a tender the full refit (#939); a base
/// always gives it.
#[test]
#[ignore = "needs imported assets"]
fn a_tender_refits_fully_only_on_a_campaign_map() {
    for campaign in [false, true] {
        let (mut app, lib) = app();
        app.insert_resource(crate::scenario::Battle { campaign });
        let tender = ship(&lib, "Ship_Navy_Tender", Side::Player);
        let dockee = app.world_mut().spawn((Transform::default(), Dockable::new(vec![point(10.0)], true), tender.0, tender.1)).id();
        let (s, h) = ship(&lib, "Ship_Navy_Cutter", Side::Player);
        let me = app.world_mut().spawn((Transform::from_xyz(10.0, 0.0, 1.0), s, h)).id();
        app.world_mut().resource_mut::<Messages<DockMsg>>().write(DockMsg::Dock { docker: me, dockee });
        for _ in 0..3 {
            tick(&mut app, 0.1);
        }
        let d = app.world().get::<Docker>(me).unwrap();
        assert!(d.is_docked(), "campaign {campaign}");
        assert_eq!(d.full, campaign, "a tender refits fully only on a campaign map");
    }
}

fn app() -> (App, Library) {
    let lib = crate::testutil::lib();
    let mut app = App::new();
    app.add_message::<DockMsg>()
        .init_resource::<Tows>()
        .add_message::<Sfx>()
        .insert_resource(Time::<()>::default())
        .init_resource::<ButtonInput<KeyCode>>()
        .insert_resource(crate::testutil::lib())
        .add_systems(Update, (handle_messages, docked_hold, dock_glide, routine, docked_repair).chain());
    (app, lib)
}
fn tick(app: &mut App, secs: f32) {
    app.world_mut().resource_mut::<Time>().advance_by(Duration::from_secs_f32(secs));
    app.update();
}
fn ship(lib: &Library, name: &str, side: Side) -> (Ship, Health) {
    let class = lib.index(name);
    let c = &lib.classes[class];
    (Ship { heading: 0.0, speed: 3.0, order: EngineOrder::Full, ..Ship::new(class, side) }, Health::new(c))
}
fn point(x: f32) -> DockPoint {
    DockPoint { pos: Vec3::new(x, 0.0, 0.0), fwd: Vec3::NEG_Z }
}

#[test]
#[ignore = "needs imported assets"]
fn player_docks_repairs_and_leaves_its_slot_free() {
    let (mut app, lib) = app();
    app.add_plugins((TaskPoolPlugin::default(), AssetPlugin::default()))
        .init_resource::<Assets<Mesh>>()
        .init_resource::<Assets<StandardMaterial>>()
        .init_resource::<crate::course::LastMoveMark>()
        .add_systems(Update, crate::course::update.after(routine));
    let line = app.world_mut().resource_mut::<Assets<Mesh>>().add(Mesh::new(bevy::mesh::PrimitiveTopology::TriangleList, bevy::asset::RenderAssetUsages::default()));
    let marks = app.world_mut().resource_mut::<Assets<Mesh>>().add(Mesh::new(bevy::mesh::PrimitiveTopology::TriangleList, bevy::asset::RenderAssetUsages::default()));
    for mesh in [&line, &marks] {
        app.world_mut().resource_mut::<Assets<Mesh>>().get_mut(mesh).unwrap().insert_attribute(Mesh::ATTRIBUTE_POSITION, vec![[0.0, 0.0, 0.0]; 3]);
    }
    app.world_mut().spawn((crate::course::Course, Mesh3d(line.clone())));
    app.world_mut().spawn((crate::course::Marks::test(), Mesh3d(marks.clone())));
    let (s, full) = ship(&lib, "Ship_Navy_Cutter", Side::Player);
    let mut hurt = Health { sections: full.sections.iter().map(|h| h * 0.2).collect(), core: full.core * 0.2, destroyed: false, struck: false };
    hurt.sections[0] = 0.0;
    let dockee = app.world_mut().spawn((Transform::from_xyz(100.0, 0.0, 0.0), Dockable::new(vec![point(-20.0)], true))).id();
    let me = app.world_mut().spawn((Transform::from_xyz(60.0, 0.0, 90.0), s, hurt, PlayerShip)).id();
    app.world_mut().resource_mut::<Messages<DockMsg>>().write(DockMsg::Dock { docker: me, dockee });
    tick(&mut app, 0.1);
    tick(&mut app, 0.1);
    let d = app.world().get::<Docker>(me).unwrap();
    assert_eq!((d.phase, d.point), (Phase::Approach, Some(0)), "order accepted, point reserved");
    assert!(d.shows_status(), "approach shows the bottom-bar docking animation");
    // A base dockee: the approach leg ends one docker length out along the point's axis, on the docker's side (+z here).
    let wp = app.world().get::<Ship>(me).unwrap().waypoints.clone();
    assert_eq!(wp.len(), 1, "one approach point, no route");
    for mesh in [&line, &marks] {
        // hidden: no vertices, or the zero-area placeholder (`fx::placeholder_mesh`), which draws nothing
        let pos = app.world().resource::<Assets<Mesh>>().get(mesh).unwrap().attribute(Mesh::ATTRIBUTE_POSITION).and_then(|p| p.as_float3()).map(<[_]>::to_vec).unwrap_or_default();
        assert!(pos.windows(2).all(|w| w[0] == w[1]), "automatic docking paths are hidden: {pos:?}");
    }
    assert!((wp[0] - Vec3::new(80.0, 0.0, lib.classes[lib.index("Ship_Navy_Cutter")].length)).length() < 0.01, "{wp:?}");
    // the movement system is not part of this test: put the ship on the dock point
    app.world_mut().get_mut::<Transform>(me).unwrap().translation = Vec3::new(80.0, 0.0, 2.0);
    tick(&mut app, 0.1);
    let docker = app.world().get::<Docker>(me).unwrap();
    assert!(docker.is_docked());
    assert!(docker.shows_status(), "animation remains during repair");
    assert!(docker.ignores_collision(dockee));
    assert!(!docker.ignores_collision(me));
    tick(&mut app, 2.0);
    let mid = app.world().get::<Health>(me).unwrap().core;
    assert_eq!(mid, full.core * 0.2, "no heal before Repair Time: it lands in one step");
    tick(&mut app, 2.5); // past the 4 s Repair Time (Repair_Small)
    assert_eq!(app.world().get::<Health>(me).unwrap().sections, full.sections, "base dock: full refit revives the destroyed section");
    assert!(app.world().get::<Docker>(me).unwrap().is_docked(), "still docked until the 7 s Repair Effect Time");
    tick(&mut app, 3.0);
    assert_eq!(app.world().get::<Docker>(me).unwrap().phase, Phase::Clear, "released, collision stays off while inside the hull");
    app.world_mut().get_mut::<Transform>(me).unwrap().translation = Vec3::new(80.0, 0.0, 200.0);
    tick(&mut app, 0.1);
    assert!(app.world().get::<Docker>(me).is_none(), "human ship is free once clear");
    let h = app.world().get::<Health>(me).unwrap();
    assert_eq!(h.core, full.core);
    assert_eq!(h.sections, full.sections);
    assert!(app.world().get::<Dockable>(dockee).unwrap().nearest_free(&Transform::default(), Vec3::ZERO).is_some(), "slot freed");
    let position = app.world().get::<Transform>(me).unwrap().translation;
    {
        let mut ship = app.world_mut().get_mut::<Ship>(me).unwrap();
        ship.order = EngineOrder::Full;
        ship.waypoints = vec![position + Vec3::NEG_Z * 100.0];
    }
    tick(&mut app, 0.1);
    // The line only: the green star is the player's last click (#708), and setting waypoints here is no click.
    assert!(app.world().resource::<Assets<Mesh>>().get(&line).unwrap().count_vertices() > 0, "ordinary routes return after docking");
}

#[test]
#[ignore = "needs imported assets"]
fn closer_ship_takes_over_a_point_and_ai_ship_returns_home() {
    let (mut app, lib) = app();
    let tender = ship(&lib, "Ship_Navy_Tender", Side::Player);
    let dockee = app.world_mut().spawn((Transform::default(), Dockable::new(vec![point(10.0)], true), tender.0, tender.1)).id();
    let (a, ha) = ship(&lib, "Ship_Navy_Cutter", Side::Player);
    let (b, hb) = ship(&lib, "Ship_Navy_Cutter", Side::Player);
    let far = app.world_mut().spawn((Transform::from_xyz(10.0, 0.0, 300.0), a, ha)).id();
    let near = app.world_mut().spawn((Transform::from_xyz(10.0, 0.0, 120.0), b, hb)).id();
    app.world_mut().resource_mut::<Messages<DockMsg>>().write(DockMsg::Dock { docker: far, dockee });
    tick(&mut app, 0.1);
    tick(&mut app, 0.1);
    assert_eq!(app.world().get::<Docker>(far).unwrap().point, Some(0));
    app.world_mut().resource_mut::<Messages<DockMsg>>().write(DockMsg::Dock { docker: near, dockee });
    tick(&mut app, 0.1);
    tick(&mut app, 0.1);
    tick(&mut app, 0.1);
    assert_eq!(app.world().get::<Docker>(near).unwrap().point, Some(0), "the nearer ship takes the point over");
    assert_eq!(app.world().get::<Docker>(far).unwrap().phase, Phase::Wait, "the other one waits");
    // Dock `near`, then let its time run out: an AI ship glides away, turns in place and sails one 100-unit leg toward where it came from.
    app.world_mut().get_mut::<Transform>(near).unwrap().translation = Vec3::new(10.0, 0.0, 1.0);
    tick(&mut app, 0.1);
    assert_eq!(app.world().get::<Docker>(near).unwrap().phase, Phase::Docked);
    tick(&mut app, 10.5);
    assert_eq!(app.world().get::<Docker>(near).unwrap().phase, Phase::Away);
    tick(&mut app, 10.5);
    assert_eq!(app.world().get::<Docker>(near).unwrap().phase, Phase::Turn);
    assert_eq!(app.world().get::<Docker>(far).unwrap().phase, Phase::Approach, "the freed point goes to the waiting ship");
    tick(&mut app, 10.5);
    tick(&mut app, 0.1);
    assert_eq!(app.world().get::<Docker>(near).unwrap().phase, Phase::Return);
    let here = app.world().get::<Transform>(near).unwrap().translation;
    let leg = app.world().get::<Ship>(near).unwrap().waypoints.clone();
    assert_eq!(leg.len(), 1);
    assert!(((leg[0] - here).length() - 100.0).abs() < 0.01, "{leg:?} from {here}");
    assert!((leg[0] - here).normalize().dot((Vec3::new(10.0, 0.0, 120.0) - here).normalize()) > 0.99, "toward the start");
}

#[test]
#[ignore = "needs imported assets"]
fn disabled_dockee_refuses_and_exported_points_load() {
    let (mut app, lib) = app();
    let (s, h) = ship(&lib, "Ship_Navy_Cutter", Side::Player);
    let dockee = app.world_mut().spawn((Transform::default(), Dockable::new(vec![point(0.0)], false))).id();
    let me = app.world_mut().spawn((Transform::from_xyz(0.0, 0.0, 30.0), s, h, PlayerShip)).id();
    app.world_mut().resource_mut::<Messages<DockMsg>>().write(DockMsg::Dock { docker: me, dockee });
    tick(&mut app, 0.1);
    assert!(app.world().get::<Docker>(me).is_none());
    let docks = load_docks();
    let tender = dockable_for(&docks, "Ship_Navy_Tender").expect("tender dock points exported");
    assert_eq!(tender.points.len(), 2);
    assert!(tender.points[0].pos.x < 0.0 && tender.points[1].pos.x > 0.0, "port and starboard");
    assert!(tender.enabled && tender.repairs, "tenders can be docked with");
    assert!(!dockable_for(&docks, "Ship_Navy_Frigate").unwrap().enabled, "other ships only after 'Set Group/Unit Dockable'");
    assert!(dockable_for(&docks, "Base_Grant").unwrap().enabled, "bases always");
    assert_eq!(repair_secs(lib.classes[lib.index("Ship_Navy_Tender")].repair_fx.as_deref()), (10.0, 15.0));
}

#[test]
fn tow_registers_inside_fifty_units_of_surface_distance() {
    // Centres 120 apart with 30 + 30 of hull: 60 units of surface gap, out of range; 90 apart: 30, in range.
    assert!(!tow_in_range(Vec3::ZERO, Vec3::new(120.0, 0.0, 0.0), 30.0, 30.0));
    assert!(tow_in_range(Vec3::ZERO, Vec3::new(90.0, 0.0, 0.0), 30.0, 30.0));
    assert!(tow_in_range(Vec3::new(0.0, 500.0, 0.0), Vec3::new(90.0, -500.0, 0.0), 30.0, 30.0), "height is ignored");
}

#[test]
fn approach_point_is_on_the_dockers_side_of_the_axis() {
    let p = Vec3::new(10.0, 0.0, 0.0);
    assert_eq!(approach_point(p, Vec3::NEG_Z, Vec3::new(50.0, 0.0, -80.0), 30.0), Vec3::new(10.0, 0.0, -30.0));
    assert_eq!(approach_point(p, Vec3::NEG_Z, Vec3::new(50.0, 0.0, 80.0), 30.0), Vec3::new(10.0, 0.0, 30.0));
}

#[test]
fn cranes_run_while_a_ship_is_docked_and_stop_on_their_end_pose() {
    let mut app = App::new();
    let clips = std::collections::HashMap::from([("BaseX".to_string(), vec![("CRANES01".to_string(), crate::clips::Clip::slide("Crane", 10.0, 5.0))])]);
    app.insert_resource(Library { classes: vec![], guns: default(), bullets: default(), names: default(), clips }).init_resource::<Time>().add_systems(Update, play_cranes);
    let dock = |phase| Docker {
        dockee: Entity::PLACEHOLDER,
        point: Some(0),
        phase,
        final_leg: false,
        timer: 0.0,
        duration: 0.0,
        repair_secs: 0.0,
        chosen: false,
        healed: false,
        full: false,
        start: Vec3::ZERO,
        offset: Vec3::ZERO,
    };
    let ship = app.world_mut().spawn(dock(Phase::Docked)).id();
    let mut dockable = Dockable::new(vec![point(0.0), point(1.0)], true);
    dockable.numbers = vec![1, 2];
    dockable.taken[1] = Some(ship);
    let crane = app.world_mut().spawn((Name::new("Crane"), Transform::default())).id();
    let base = app.world_mut().spawn((crate::clips::SceneLoop("BaseX".into()), dockable)).add_child(crane).id();
    let x = |app: &App| app.world().get::<Transform>(crane).unwrap().translation.x;
    let step = |app: &mut App, secs: f32| {
        app.world_mut().resource_mut::<Time>().advance_by(Duration::from_secs_f32(secs));
        app.update();
    };
    for _ in 0..3 {
        step(&mut app, 1.0);
    }
    assert_eq!(x(&app), 0.0, "point 2 is docked, so crane set 1 stays at rest");
    app.world_mut().get_mut::<Dockable>(base).unwrap().taken = vec![Some(ship), None];
    for _ in 0..8 {
        step(&mut app, 1.0);
    }
    assert!(x(&app) > 0.0 && x(&app) < 5.0, "running: {}", x(&app));
    app.world_mut().get_mut::<Dockable>(base).unwrap().taken = vec![None, None];
    step(&mut app, 1.0);
    step(&mut app, 1.0);
    assert!((x(&app) - 5.0).abs() < 1e-4, "stopped on the end pose: {}", x(&app));
}

/// docs/re/tick.md step 7.1: the link keeper holds a docked ship to its dock before the movement step, so what movement sees already
/// follows a dockee that moved this tick (the dock decision only arms it).
#[test]
fn docked_hold_is_applied_before_movement_in_the_same_tick() {
    #[derive(Resource, Default)]
    struct Seen(Option<Vec3>);
    let mut app = App::new();
    app.add_plugins(MinimalPlugins).add_plugins(crate::battle_schedule).insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(Duration::ZERO));
    app.init_resource::<Seen>();
    let dockee = app.world_mut().spawn(Transform::default()).id();
    let docker = Docker {
        dockee,
        point: Some(0),
        phase: Phase::Docked,
        final_leg: false,
        timer: 0.0,
        duration: 10.0,
        repair_secs: 0.0,
        chosen: false,
        healed: false,
        full: false,
        start: Vec3::ZERO,
        offset: Vec3::new(0.0, 0.0, 5.0),
    };
    let ship = app.world_mut().spawn((docker, crate::helm::Order::None, Transform::from_xyz(0.0, 0.0, 5.0))).id();
    app.add_systems(
        FixedUpdate,
        (
            (move |mut q: Query<&mut Transform, Without<Docker>>| q.iter_mut().for_each(|mut t| t.translation.x += 3.0)).in_set(crate::BattleSet::Commands),
            docked_hold.in_set(crate::BattleSet::Forces),
            (move |q: Query<&Transform, With<Docker>>, mut seen: ResMut<Seen>| seen.0 = q.get(ship).ok().map(|t| t.translation)).in_set(crate::BattleSet::Simulate),
        ),
    );
    app.update();
    app.insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(Duration::from_millis(34)));
    app.update();
    assert_eq!(app.world().resource::<Seen>().0, Some(Vec3::new(3.0, 0.0, 5.0)));
}

#[test]
fn the_longer_dock_time_is_kept_for_later_dockings() {
    // First docking at a repairing dock: the 15 s repair effect beats the 5 s default and is kept.
    let first = dock_duration(None, 15.0);
    assert_eq!(first, 15.0);
    // A later docking with nothing to repair (effect 0) still lasts the kept 15 s.
    assert_eq!(dock_duration(Some(first), 0.0), 15.0);
    // A rule's dock time (it replaced the kept one in `DockTime`) holds, and the repair time still raises it.
    assert_eq!(dock_duration(Some(8.0), 0.0), 8.0);
    assert_eq!(dock_duration(Some(8.0), 25.0), 25.0);
    assert_eq!(dock_duration(None, 0.0), MIN_DOCK_SECS);
}

#[test]
fn computer_ships_pick_the_dock_with_the_smallest_surface_gap() {
    let mut world = World::new();
    let (big, small) = (world.spawn_empty().id(), world.spawn_empty().id());
    let own = (Vec3::ZERO, 10.0);
    // Centres 100 and 80 apart: by centre the small dock is nearer, but the big one's 70 radius leaves a gap of 20 against 60.
    let docks = [(big, (Vec3::new(100.0, 0.0, 0.0), 70.0)), (small, (Vec3::new(0.0, 0.0, 80.0), 10.0))];
    assert_eq!(nearest_dock(own, docks), Some(big));
    assert_eq!(nearest_dock(own, []), None);
}

#[test]
fn only_a_ships_own_pick_is_replaced_before_it_docks() {
    let mut world = World::new();
    let dockee = world.spawn_empty().id();
    let docker = |chosen, phase| Docker {
        dockee,
        point: None,
        phase,
        final_leg: false,
        timer: 0.0,
        duration: 0.0,
        repair_secs: 0.0,
        chosen,
        healed: false,
        full: false,
        start: Vec3::ZERO,
        offset: Vec3::ZERO,
    };
    assert!(docker(true, Phase::Wait).retargets() && docker(true, Phase::Approach).retargets());
    assert!(!docker(true, Phase::Docked).retargets() && !docker(true, Phase::Away).retargets());
    assert!(!docker(false, Phase::Approach).retargets(), "an ordered dock is not replaced");
}

/// The rules' 'Is Docked' is true for a docked ship whatever it docked with: the original reads the dock routine, not a relation list.
#[test]
#[ignore = "needs imported assets"]
fn a_base_dockee_counts_as_docked_for_the_rules_like_a_ship() {
    for base in [false, true] {
        let (mut app, lib) = app();
        let mut dockee = app.world_mut().spawn((Transform::from_xyz(100.0, 0.0, 0.0), Dockable::new(vec![point(-20.0)], true)));
        if !base {
            let (s, h) = ship(&lib, "Ship_Navy_Cutter", Side::Player);
            dockee.insert((s, h));
        }
        let dockee = dockee.id();
        let (s, h) = ship(&lib, "Ship_Navy_Cutter", Side::Player);
        let me = app.world_mut().spawn((Transform::from_xyz(60.0, 0.0, 90.0), s, h)).id();
        app.world_mut().resource_mut::<Messages<DockMsg>>().write(DockMsg::Dock { docker: me, dockee });
        tick(&mut app, 0.1);
        tick(&mut app, 0.1);
        app.world_mut().get_mut::<Transform>(me).unwrap().translation = Vec3::new(80.0, 0.0, 2.0);
        tick(&mut app, 0.1);
        assert_eq!(app.world().get::<Docker>(me).unwrap().docked_with(), Some(dockee), "base: {base}");
        // The docked time is kept on the ship for its later dockings.
        assert!(app.world().get::<DockTime>(me).is_some_and(|t| t.0 >= MIN_DOCK_SECS), "base: {base}");
    }
}

/// docs/re/docking-and-orders.md: losing the section under any dock point closes every dock of the base for good; other sections do not.
#[test]
fn a_base_loses_its_docks_with_the_section_under_a_dock_point() {
    let section = |layer: &str| crate::data::Section { layer: layer.into(), ..default() };
    let sections = [section("Pier_Layer1"), section("Tower_Layer2")];
    let layers = [Some("pier_layer1".to_string()), None];
    assert!(!section_under_dock_lost(&layers, &sections, &[10.0, 10.0]));
    assert!(!section_under_dock_lost(&layers, &sections, &[10.0, 0.0]), "a tower without docks");
    assert!(section_under_dock_lost(&layers, &sections, &[0.0, 10.0]), "the pier under the dock point");
    let mut dk = Dockable::new(vec![DockPoint { pos: Vec3::ZERO, fwd: Vec3::NEG_Z }], true);
    dk.lost = true;
    dk.enabled = true; // 'Set Group/Unit Dockable' TRUE does not reopen lost docks
    assert!(!dk.open());
}

/// Retail (#698, Border Dispute): a Frigate waiting for a taken point cuts its throttle 80 from the node at 8.1 u/s, coasts on with throttle
/// 0 (8.1 -> 6.8 after 1 s -> 4.5 after 3 s -> 2.3 after 6 s -> 1.2 after 9 s), stops dead just under 1 u/s and rests 46.3 from the node.
/// The coast is the hull's own drag (thrust / mass / top speed) and the stop below 1 u/s; nothing holds it short.
#[test]
#[ignore = "needs imported assets"]
fn a_waiting_frigate_cuts_at_eighty_and_coasts_to_rest_as_in_retail() {
    fn sail(time: Res<Time>, lib: Res<Library>, mut ships: Query<(&mut Ship, &mut Transform, &Health)>) {
        for (mut ship, mut tf, health) in &mut ships {
            let class = &lib.classes[ship.class];
            crate::ship::step(&mut ship, &mut tf, class, health, time.delta_secs());
        }
    }
    let (mut app, lib) = app();
    app.add_systems(Update, sail.after(routine));
    // The point is held for the whole run by a ship nearer to it than the waiter (retail: a FastFrigate docked there).
    let holder = app.world_mut().spawn(Transform::from_xyz(0.0, 0.0, -5.0)).id();
    let mut dock = Dockable::new(vec![point(0.0)], true);
    dock.taken[0] = Some(holder);
    let dockee = app.world_mut().spawn((Transform::default(), dock)).id();
    let (w, hw) = ship(&lib, "Ship_Navy_Frigate", Side::Player);
    let waiter = app.world_mut().spawn((Transform::from_xyz(0.0, 0.0, 79.9), Ship { speed: 8.1, ..w }, hw)).id();
    app.world_mut().resource_mut::<Messages<DockMsg>>().write(DockMsg::Dock { docker: waiter, dockee });
    let mut speeds = vec![];
    for i in 0..(30.0 / crate::TICK_SECS) as usize {
        tick(&mut app, crate::TICK_SECS);
        if i % (1.0 / crate::TICK_SECS).round() as usize == 0 {
            speeds.push(app.world().get::<Ship>(waiter).unwrap().speed);
        }
    }
    let d = app.world().get::<Docker>(waiter).unwrap();
    assert_eq!((d.phase, d.point), (Phase::Wait, None), "still waiting for the taken point");
    let rest = app.world().get::<Transform>(waiter).unwrap().translation.distance(Vec3::ZERO);
    let speed = |s: usize| speeds[s];
    assert!((speed(1) - 6.8).abs() < 0.3 && (speed(3) - 4.5).abs() < 0.3 && (speed(6) - 2.3).abs() < 0.3 && (speed(9) - 1.2).abs() < 0.3, "{speeds:?}");
    assert_eq!(speed(12), 0.0, "stopped dead below 1 u/s: {speeds:?}");
    assert!((rest - 46.3).abs() < 2.0, "rests {rest:.1} from the node (retail 46.3)");
}

/// #774: a tow is made in any battle (no `BattleScript` here, as in a skirmish without a script), and ends when either ship sinks.
#[test]
#[ignore = "needs imported assets"]
fn a_tow_links_without_a_mission_and_ends_when_a_ship_sinks() {
    let lib = crate::testutil::lib();
    let class = lib.index("Ship_Navy_Cutter");
    let health = || Health::new(&lib.classes[class]);
    let mut app = App::new();
    let tower = app.world_mut().spawn((Ship::new(class, Side::Player), Transform::default(), health())).id();
    let towee = app.world_mut().spawn((Ship::new(class, Side::Player), Transform::from_xyz(500.0, 0.0, 0.0), health())).id();
    app.add_message::<DockMsg>().init_resource::<Tows>().insert_resource(lib).add_systems(Update, (handle_messages, tow_routine).chain());
    app.world_mut().write_message(DockMsg::TowStart { tower, towee });
    app.update();
    assert!(app.world().get::<Tower>(tower).is_some(), "the tower sails for its towee");
    assert!(app.world().resource::<Tows>().0.is_empty(), "out of range: no link yet");
    app.world_mut().get_mut::<Transform>(towee).unwrap().translation.x = 20.0;
    app.update();
    assert_eq!(app.world().resource::<Tows>().0, [(tower, towee)]);
    assert!(app.world().get::<Tower>(tower).is_none(), "linked: the tower is free again");
    app.world_mut().get_mut::<Health>(towee).unwrap().destroyed = true;
    app.update();
    assert!(app.world().resource::<Tows>().0.is_empty(), "a sunk towee drops the tow");
}

/// #959 Tests: a docker assigned twice (a re-pick of the nearer point) to dock points tallies two dock reservations for the statistics,
/// though it has not docked.
#[test]
fn a_docker_assigned_twice_by_a_re_pick_tallies_two_docks() {
    #[derive(Resource, Default)]
    struct Docks(Vec<Entity>);
    fn count(mut tallies: MessageReader<crate::stats::Tally>, mut docks: ResMut<Docks>) {
        docks.0.extend(tallies.read().filter_map(|t| if let crate::stats::Tally::Dock(e) = t { Some(*e) } else { None }));
    }
    let class = crate::fixed_tests::synthetic_class();
    let mut app = App::new();
    app.init_resource::<Tows>()
        .init_resource::<Docks>()
        .add_message::<Sfx>()
        .add_message::<crate::stats::Tally>()
        .insert_resource(Time::<()>::default())
        .insert_resource(Library { classes: vec![class.clone()], guns: default(), bullets: default(), names: default(), clips: default() })
        .add_systems(Update, (routine, count).chain());
    let dockee = app.world_mut().spawn((Transform::default(), Dockable::new(vec![point(-50.0), point(50.0)], true))).id();
    let me = app.world_mut().spawn((Transform::from_xyz(-300.0, 0.0, 0.0), Ship::new(0, Side::Player), Health::new(&class), Docker::repair(dockee))).id();
    tick(&mut app, 0.1);
    assert_eq!(app.world().get::<Docker>(me).unwrap().point, Some(0));
    app.world_mut().get_mut::<Transform>(me).unwrap().translation = Vec3::new(300.0, 0.0, 0.0);
    tick(&mut app, 0.1);
    assert_eq!(app.world().get::<Docker>(me).unwrap().point, Some(1), "the nearer point is re-picked");
    assert!(!app.world().get::<Docker>(me).unwrap().is_docked());
    assert_eq!(app.world().resource::<Docks>().0, [me, me]);
}

/// #288: dock and tow are orders like the others. Starting the routine pushes the order; a new order ends the routine, with its side
/// effects: a ship on its way frees its point at once; a docked one releases it and sails clear of the dockee on its new order.
#[test]
#[ignore = "needs imported assets"]
fn a_new_order_ends_the_dock_and_the_tow() {
    use crate::helm::Order;
    let (mut app, lib) = app();
    app.add_systems(Update, tow_routine.after(routine));
    let dockee = app.world_mut().spawn((Transform::from_xyz(100.0, 0.0, 0.0), Dockable::new(vec![point(-20.0)], true))).id();
    let (s, h) = ship(&lib, "Ship_Navy_Cutter", Side::Player);
    let me = app.world_mut().spawn((Transform::from_xyz(60.0, 0.0, 90.0), s, h)).id();
    let free = |app: &App| app.world().get::<Dockable>(dockee).unwrap().nearest_free(&Transform::default(), Vec3::ZERO).is_some();
    let order = |app: &App| app.world().get::<Order>(me).unwrap().clone();
    // On its way: the new order frees the point and ends the routine.
    app.world_mut().resource_mut::<Messages<DockMsg>>().write(DockMsg::Dock { docker: me, dockee });
    tick(&mut app, 0.1);
    assert_eq!(order(&app), Order::Dock(dockee), "the dock is the ship's order");
    assert!(!free(&app), "point reserved");
    app.world_mut().get_mut::<Order>(me).unwrap().push(Order::Move(Vec3::ZERO));
    tick(&mut app, 0.1);
    assert!(app.world().get::<Docker>(me).is_none() && free(&app), "the move ended the dock and freed the point");
    assert_eq!(order(&app), Order::Move(Vec3::ZERO), "the routine's end leaves the new order");
    // Docked: released, and clear of the dockee on the new order.
    app.world_mut().resource_mut::<Messages<DockMsg>>().write(DockMsg::Dock { docker: me, dockee });
    tick(&mut app, 0.1);
    app.world_mut().get_mut::<Transform>(me).unwrap().translation = Vec3::new(80.0, 0.0, 2.0);
    tick(&mut app, 0.1);
    tick(&mut app, 0.1);
    assert!(app.world().get::<Docker>(me).unwrap().is_docked());
    app.world_mut().get_mut::<Order>(me).unwrap().push(Order::None);
    tick(&mut app, 0.1);
    let d = app.world().get::<Docker>(me).unwrap();
    assert_eq!(d.phase, Phase::Clear, "collision with the dockee stays off until the ship is clear");
    assert!(free(&app), "released");
    app.world_mut().get_mut::<Transform>(me).unwrap().translation = Vec3::new(80.0, 0.0, 200.0);
    tick(&mut app, 0.1);
    assert!(app.world().get::<Docker>(me).is_none(), "clear: the routine is over");
    // Broken off and still sailing clear, it can be ordered back to the same dock at once.
    app.world_mut().resource_mut::<Messages<DockMsg>>().write(DockMsg::Dock { docker: me, dockee });
    tick(&mut app, 0.1);
    app.world_mut().get_mut::<Transform>(me).unwrap().translation = Vec3::new(80.0, 0.0, 2.0);
    tick(&mut app, 0.1);
    tick(&mut app, 0.1);
    app.world_mut().get_mut::<Order>(me).unwrap().push(Order::None);
    tick(&mut app, 0.1);
    assert_eq!(app.world().get::<Docker>(me).unwrap().phase, Phase::Clear);
    app.world_mut().resource_mut::<Messages<DockMsg>>().write(DockMsg::Dock { docker: me, dockee });
    tick(&mut app, 0.1);
    assert_eq!(order(&app), Order::Dock(dockee), "a new dock order on the same dockee is taken");
    // A computer's own repair dock fills only an empty order: one given since it chose stands.
    app.world_mut().get_mut::<Order>(me).unwrap().push(Order::Course);
    app.world_mut().resource_mut::<Messages<DockMsg>>().write(DockMsg::Repair { docker: me, dockee });
    tick(&mut app, 0.1);
    assert_eq!(order(&app), Order::Course, "the repair dock does not override the order");
    app.world_mut().entity_mut(me).remove::<Docker>();
    // Tow: the approach is the order, and a new one ends it with no link.
    let (t, th) = ship(&lib, "Ship_Navy_Cutter", Side::Player);
    let towee = app.world_mut().spawn((Transform::from_xyz(60.0, 0.0, 600.0), t, th)).id();
    app.world_mut().resource_mut::<Messages<DockMsg>>().write(DockMsg::TowStart { tower: me, towee });
    tick(&mut app, 0.1);
    assert_eq!(order(&app), Order::Tow(towee));
    app.world_mut().get_mut::<Order>(me).unwrap().push(Order::Course);
    tick(&mut app, 0.1);
    assert!(app.world().get::<Tower>(me).is_none() && app.world().resource::<Tows>().0.is_empty(), "tow approach ended, no link");
    assert_eq!(order(&app), Order::Course);
}
