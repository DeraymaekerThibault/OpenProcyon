use crate::{Config, EngineOrder, Health, Library, Orbit, PlayerShip, Ship, Side, campaign, combat, game_to_bevy, menu, options_menu, rules, ship};
use bevy::math::ops;
use bevy::prelude::*;
use bevy::window::PrimaryWindow;

/// ECS/UI self-check through shared keys and widget markers, usable with either presentation.
/// Each frame's step runs once: the count stops while a battle loads (and is advanced after this system), so without the check a
/// step that re-enters the battle (`fleet` at 230) would restart it on every frame until the run is killed (#568).
pub fn fleet_smoke(world: &mut World, mut previous: Local<Option<Entity>>, mut done: Local<Option<u32>>, mut opening: Local<Option<(f32, Vec3, f32)>>) {
    let cfg = world.resource::<Config>();
    let frame = cfg.frame;
    if done.replace(frame) == Some(frame) {
        return;
    }
    use crate::smoke::Script as S;
    match cfg.script {
        Some(S::CurrentM3) => current_m3(world, frame),
        Some(S::OpeningM4) => opening_m4(world, &mut opening),
        Some(S::HuntM3) => hunt_m3(world, frame),
        Some(S::StormM3 | S::StormM3Damage) => storm_m3(world, frame),
        Some(S::FleetPrimary) => fleet_primary(world, frame),
        Some(S::Fleet) => fleet(world, frame, &mut previous),
        Some(S::FleetProfileArms) => profile_arms(world, frame),
        Some(S::FleetShips) => ships_double_click(world, frame),
        Some(S::FleetCrew) => crew_clicks(world, frame),
        Some(S::FleetArms) => arms_clicks(world, frame),
        _ => {}
    }
}

/// #979: mission 4's opening sends the player's sloop along "player start path", whose first point lies 7.8 units behind it on the
/// northbound first leg. The sloop takes that point at once (it is past the line through it) and sails north: its heading never strays
/// more than 30 degrees from north in the first 25 s of game time (it turned a full circle when a point had to be touched), and it has
/// sailed at least 50 units north by then (about 90 in a run). `state`: the game time the battle started at, the sloop's start
/// position and the largest turn off north so far.
fn opening_m4(world: &mut World, state: &mut Option<(f32, Vec3, f32)>) {
    let Some(e) = world.get_resource::<ship::Fleets>().and_then(ship::Fleets::primary) else { return };
    let (Some(heading), Some(pos)) = (world.get::<Ship>(e).map(|s| s.heading), world.get::<Transform>(e).map(|t| t.translation)) else { return };
    let now = world.resource::<Time<Virtual>>().elapsed_secs();
    let (start, from, worst) = state.get_or_insert((now, pos, 0.0));
    *worst = worst.max(ship::angdiff(heading, 0.0).abs().to_degrees());
    assert!(*worst <= 30.0, "mission 4 opening: the sloop turned {worst:.0} degrees off north at {:.1} s", now - *start);
    if now - *start >= 25.0 {
        let north = from.z - pos.z;
        assert!(north >= 50.0, "mission 4 opening: the sloop sailed only {north:.0} units north in 25 s");
        info!("opening-m4: PASS (at most {worst:.1} degrees off north, {north:.0} units north in {:.1} s)", now - *start);
        crate::exit::request(world, 0);
    }
}

fn current_m3(world: &mut World, frame: u32) {
    if frame == 10 {
        let mut m = world.resource_mut::<crate::rules::BattleScript>();
        let path = m.data["paths"]["Etherium Current"].as_array().unwrap();
        let pos = game_to_bevy(&path[path.len() / 2]);
        let mut data = m.data.clone();
        data["rules"] = serde_json::json!([]);
        m.script = rules::Script::new(&data, serde_json::json!({}));
        let e = world.resource::<ship::Fleets>().primary().unwrap();
        world.get_mut::<Transform>(e).unwrap().translation = pos;
        world.resource_mut::<Orbit>().dist = 450.0;
    }
    if frame == 30 {
        let currents = world.query_filtered::<Entity, With<crate::environment::Current>>().iter(world).collect::<Vec<_>>();
        assert_eq!(currents.len(), 1);
        let path = world.resource::<crate::rules::BattleScript>().data["paths"]["Etherium Current"].as_array().unwrap();
        let (a, b) = (game_to_bevy(&path[0]), game_to_bevy(&path[1]));
        let force = world.get::<crate::environment::Current>(currents[0]).unwrap().force(a.midpoint(b));
        assert!(force.dot(b - a) > 0.0, "Mission 3 current flows from the first path point toward the last");
        let children = world.get::<Children>(currents[0]).unwrap();
        assert_eq!(children.len(), 2);
        let restyled = world.get_resource::<crate::render::Look>().is_some_and(|l| l.currents.is_some());
        for child in children.iter() {
            // a render profile with the `currents` block swaps the retail material and keeps the scroll itself (its unit tests
            // check that); only then may the retail material be gone
            let Some(h) = world.get::<MeshMaterial3d<crate::fx::EffectMaterial>>(child) else {
                assert!(restyled, "a current strip lost its retail material without the `currents` render block");
                continue;
            };
            let material = world.resource::<Assets<crate::fx::EffectMaterial>>().get(&h.0).unwrap();
            assert!(material.base.uv_transform.translation.y < 0.0);
        }
        info!("mission 3 current ribbon layers and flowing UVs ECS smoke passed");
    }
}

fn hunt_m3(world: &mut World, frame: u32) {
    if frame < 10 {
        return;
    }
    let primary = world.resource::<ship::Fleets>().primary().unwrap();
    let exile = world.query::<(Entity, &campaign::MissionShip)>().iter(world).find(|(_, m)| m.id == 32).unwrap().0;
    if frame == 10 {
        let mut m = world.resource_mut::<crate::rules::BattleScript>();
        let mut data = m.data.clone();
        data["rules"].as_array_mut().unwrap().retain(|r| {
            matches!(
                r["name"].as_str(),
                Some("END NIS 2" | "Pirate Sloop Spotted" | "Stop Looking At Sloop" | "Sloop triggers hunt" | "Pirates On Intercept Course" | "Player Needs Punishment")
            )
        });
        // This isolated smoke skips NIS 4, which normally sets the normal-route flag.
        data["rules"].as_array_mut().unwrap().iter_mut().find(|r| r["name"] == "END NIS 2").unwrap()["actions"]
            .as_array_mut()
            .unwrap()
            .push(serde_json::json!({"Type":"Set Flag Action", "Flag Name":"Player Obeying Mission Flow", "Boolean Value":"TRUE"}));
        m.script = rules::Script::new(&data, serde_json::json!({}));
        m.opening = None;
        world.get_mut::<Transform>(primary).unwrap().translation = Vec3::new(500.0, 0.0, -500.0);
        let mut ship = world.get_mut::<Ship>(primary).unwrap();
        ship.order = EngineOrder::Stop;
        ship.waypoints.clear();
        ship.speed = 0.0;
    }
    if frame == 30 {
        world.resource_mut::<crate::rules::BattleScript>().script.played.insert("NIS 2 D".into());
    }
    if frame == 50 {
        assert!(world.get::<campaign::MissionShip>(exile).unwrap().visible);
        assert!(world.resource::<crate::rules::BattleScript>().script.holds_fire("Pirate Silver"), "reveal must not launch the hunt");
        assert!(world.get::<campaign::MissionShip>(exile).unwrap().ordered.is_none());
    }
    if frame == 60 {
        let start = game_to_bevy(&world.resource::<crate::rules::BattleScript>().data["paths"]["Sloop Patrolling"][0]);
        world.get_mut::<Transform>(exile).unwrap().translation = start;
    }
    if frame == 70 {
        assert!(world.resource::<crate::rules::BattleScript>().script.holds_fire("Pirate Silver"), "patrolling must not launch the hunt");
        let pos = world.get::<Transform>(exile).unwrap().translation;
        world.get_mut::<Transform>(primary).unwrap().translation = pos - Vec3::X * 100.0;
        let mut ship = world.get_mut::<Ship>(primary).unwrap();
        ship.order = EngineOrder::Full;
        ship.speed = 10.0;
    }
    if frame == 80 {
        assert!(world.resource::<crate::rules::BattleScript>().script.nis, "spotting starts NIS");
        assert_eq!(world.get::<Ship>(primary).unwrap().speed, 0.0, "helm motion stops during NIS");
        let pirate = world.get::<crate::helm::Helmsman>(exile).unwrap();
        assert!(world.get::<crate::helm::Order>(exile).unwrap().looping().is_none() && pirate.stop_at_end, "Exile retreats instead of patrolling/attacking");
        assert!(world.get::<crate::ship::TargetSlot>(exile).and_then(crate::ship::TargetSlot::target).is_none(), "Exile must not engage");
    }
    if frame == 90 {
        world.resource_mut::<crate::rules::BattleScript>().script.played.insert("1st officer says NO".into());
    }
    if frame == 100 {
        // Isolate return-volume wiring without simulating the entire retreat through scenery.
        world.get_mut::<Transform>(exile).unwrap().translation = Vec3::new(1490.0, 0.0, -1480.0);
    }
    if frame == 110 {
        assert!(
            !world.resource::<crate::rules::BattleScript>().script.holds_fire("Pirate Silver"),
            "returning Exile launches the hunt: position={:?} route={:?}",
            world.get::<Transform>(exile).unwrap().translation,
            world.get::<Ship>(exile).unwrap().waypoints
        );
        assert!(world.query::<&campaign::MissionShip>().iter(world).filter(|m| [247, 362, 42, 44].contains(&m.id)).all(|m| m.visible));
        for (order, ship, mission_ship) in world.query::<(&crate::helm::Order, &Ship, &campaign::MissionShip)>().iter(world).filter(|(_, _, m)| [41, 89].contains(&m.id)) {
            assert_eq!(mission_ship.stance, rules::Stance::Dummy, "intercept ships wait for the chase trigger");
            assert!(ship.waypoints.is_empty() && order.groups().is_empty());
        }
    }
    if frame == 120 {
        let c = rules::Region::from_json(&world.resource::<crate::rules::BattleScript>().data["volumes"]["Player Triggers Chase Group"]).centroid().unwrap();
        let center = Vec3::new(c.x, 0.0, -c.y);
        world.get_mut::<Transform>(primary).unwrap().translation = center;
    }
    if frame == 130 {
        for (m, order) in world.query::<(&campaign::MissionShip, &crate::helm::Order)>().iter(world).filter(|(m, _)| [41, 89].contains(&m.id)) {
            assert_eq!(m.stance, rules::Stance::Aggressive);
            assert!(!order.groups().is_empty(), "the chase trigger launches the intercept ships");
        }
        let punishers: Vec<_> = world.query::<(&Ship, &campaign::MissionShip, &crate::helm::Order)>().iter(world).filter(|(_, m, _)| [422, 423, 424].contains(&m.id)).collect();
        assert_eq!(punishers.len(), 3);
        for (ship, m, order) in punishers {
            assert!(!m.visible, "normal mission flow keeps Punishers hidden");
            assert_eq!(m.stance, rules::Stance::Dummy);
            assert!(ship.waypoints.is_empty() && order.groups().is_empty());
        }
        info!("mission 3 reveal, patrol, spotting NIS halt, retreat, fleet hunt, delayed intercept and inactive Punishers ECS smoke passed");
    }
}

fn storm_m3(world: &mut World, frame: u32) {
    if frame == 10 {
        let mut m = world.resource_mut::<crate::rules::BattleScript>();
        let mut data = m.data.clone();
        data["rules"].as_array_mut().unwrap().retain(|r| matches!(r["name"].as_str(), Some("Solar Storm Path" | "Start NIS 2 " | "NIS 2b")));
        m.script = rules::Script::new(&data, serde_json::json!({}));
        m.opening = None;
        let e = world.resource::<ship::Fleets>().primary().unwrap();
        world.get_mut::<Transform>(e).unwrap().translation = Vec3::new(600.0, 0.0, 1050.0);
        let mut sh = world.get_mut::<Ship>(e).unwrap();
        sh.order = EngineOrder::Stop;
        sh.speed = 0.0;
        sh.waypoints.clear();
    }
    if frame >= 10 && world.resource::<Config>().script == Some(crate::smoke::Script::StormM3) {
        let e = world.resource::<ship::Fleets>().primary().unwrap();
        world.get_mut::<campaign::MissionShip>(e).unwrap().invuln = 1.0;
    }
    if frame == 30 {
        assert!(world.resource::<crate::rules::BattleScript>().script.nebula_trap, "crossing the trigger must start the storm route");
    }
    if frame == 1000 {
        let e = world.resource::<ship::Fleets>().primary().unwrap();
        let pos = world.get::<Transform>(e).unwrap().translation;
        let sc = &world.resource::<crate::rules::BattleScript>().script;
        assert!(sc.nis, "the moving storm must trigger NIS 2");
        assert!(!sc.nebula_trap, "the ride must release the ship at its end volume");
        assert!(pos.z < -650.0, "the storm must carry the ship north: {pos:?}");
        let hp = world.get::<Health>(e).unwrap();
        assert!(!hp.destroyed && hp.core > 0.0, "the sloop must survive the storm ride");
        info!("mission 3 moving-storm entry, carry and release ECS smoke passed: {pos:?}; core={} sections={:?}", hp.core, hp.sections);
    }
}

fn fleet_primary(world: &mut World, frame: u32) {
    let name = match world.resource::<Config>().map.as_deref() {
        Some("mission03") => "PlayerShips,RLS Endurance",
        Some("mission05") => "Jim,RLS Superior",
        _ => "Players Ships,RLS St Roch",
    };
    if frame == 10 {
        let mut m = world.resource_mut::<crate::rules::BattleScript>();
        let mut data = m.data.clone();
        if name == "PlayerShips,RLS Endurance" {
            data["rules"].as_array_mut().unwrap().retain(|r| r["name"] == "Setup New Sloop & Essential Ship");
        } else {
            data["rules"] = serde_json::json!([{"name":"Synthetic primary dispatch", "conditions":[{"Type":"World Initialize"}], "actions":[{"Type":"Set Fleet Primary Ship", "Group/Unit Name":name}], "Run Once":true, "Is Active":true}]);
        }
        m.script = rules::Script::new(&data, serde_json::json!({}));
        m.opening = None;
    }
    if frame == 30 {
        let selected = world.resource::<ship::Fleets>().selected.unwrap();
        assert!(world.get::<PlayerShip>(selected).is_some());
        assert_eq!(world.get::<campaign::MissionShip>(selected).unwrap().name, name.split_once(',').unwrap().1);
        assert_eq!(world.query_filtered::<Entity, With<PlayerShip>>().iter(world).count(), 1);
        assert!(!world.query::<&campaign::MissionShip>().iter(world).any(|m| m.id == -1));
        info!("mission primary ECS dispatch passed: {name}");
    }
}

#[allow(deprecated)] // Interaction, see pointer.rs
fn fleet_input(world: &mut World, frame: u32) {
    world.resource_mut::<ButtonInput<KeyCode>>().reset_all();
    use crate::panels::FleetButton as B;
    let button = match frame {
        70 | 71 | 195 | 196 | 252 | 253 => Some(B::Commands),
        80 | 81 => Some(B::Formation(ship::Formation::LineAbreast)),
        90 | 91 => Some(B::Formation(ship::Formation::EchelonLeft)),
        100 | 101 => Some(B::Formation(ship::Formation::EchelonRight)),
        110 | 111 => Some(B::Formation(ship::Formation::Column)),
        120 | 121 => Some(B::Formation(ship::Formation::Diamond)),
        130 | 131 | 140 | 141 | 150 | 151 | 200 | 201 | 254 | 255 => Some(B::Formation(ship::Formation::Convoy)),
        160 | 161 => Some(B::Attack),
        164 | 165 | 168 | 169 => Some(B::CeaseFire),
        _ => None,
    };
    if let Some(action) = button {
        let mut found = false;
        for (b, mut i) in world.query::<(&B, &mut Interaction)>().iter_mut(world) {
            if *b == action {
                *i = Interaction::Hovered;
                found = true;
            } else {
                *i = Interaction::None;
            }
        }
        assert!(found, "both presentations must expose fleet widget {action:?}");
        let mut mouse = world.resource_mut::<ButtonInput<MouseButton>>();
        if (frame.is_multiple_of(2) && frame != 196) || frame == 195 {
            mouse.press(MouseButton::Left);
        } else {
            mouse.release(MouseButton::Left);
        }
    }
    if matches!(frame, 202 | 203 | 206 | 207) {
        world.query_filtered::<&mut Window, With<PrimaryWindow>>().single_mut(world).unwrap().set_cursor_position(Some(Vec2::splat(100.0)));
        for (b, mut i) in world.query::<(&B, &mut Interaction)>().iter_mut(world) {
            *i = if *b == B::Slot(0) { Interaction::Hovered } else { Interaction::None };
        }
        if frame.is_multiple_of(2) {
            world.resource_mut::<ButtonInput<MouseButton>>().press(MouseButton::Right);
        } else {
            world.resource_mut::<ButtonInput<MouseButton>>().release(MouseButton::Right);
        }
    }
    let key = match frame {
        30 | 190 | 250 => Some(KeyCode::KeyS),
        40 | 135 => Some(KeyCode::Digit2), // the first secondary ship (1 selects the primary, #504)
        60 => Some(KeyCode::KeyP),
        180 => Some(KeyCode::KeyR),
        220 => Some(KeyCode::F10),
        _ => None,
    };
    if let Some(key) = key {
        world.resource_mut::<ButtonInput<KeyCode>>().press(key);
    }
}

/// A point on the water for the plane click of step 52 whose click ray hits no ship. The click goes to an own ship under the cursor
/// (selection) or an allied one (dock) before it becomes a move order, and the followers are still forming up at that frame, at
/// positions that depend on how many fixed ticks the run got so far (real time). A fixed offset from the actor therefore sometimes
/// lay behind an ally: that click selected or docked instead, and step 55 saw no destination (#138).
fn clear_plane_point(world: &mut World, actor: Entity) -> Vec3 {
    let at = world.get::<Transform>(actor).unwrap().translation;
    let (camera, camera_tf) = {
        let mut q = world.query::<(&Camera, &GlobalTransform)>();
        let (c, t) = q.single(world).unwrap();
        (c.clone(), *t)
    };
    let ships: Vec<(usize, Transform)> = world.query::<(&Ship, &GlobalTransform)>().iter(world).map(|(s, t)| (s.class, t.compute_transform())).collect();
    let lib = world.resource::<Library>();
    let free = |point: Vec3| {
        let Ok(cursor) = camera.world_to_viewport(&camera_tf, point) else { return false };
        let Ok(ray) = camera.viewport_to_world(&camera_tf, cursor) else { return false };
        let size = camera.logical_viewport_size().unwrap_or(Vec2::ZERO);
        if cursor.x < 20.0 || cursor.y < 20.0 || cursor.x > size.x - 20.0 || cursor.y > size.y - 20.0 {
            return false;
        }
        ships.iter().all(|(class, tf)| combat::ray_hit(&lib.classes[*class], tf, ray).is_none())
    };
    // The old fixed offset first, then rings of points round the actor, each checked against every ship's hull.
    let first = at + Vec3::new(-120.0, 0.0, -150.0);
    std::iter::once(first)
        .chain((0..24).flat_map(|i| (1..=3).map(move |r| (i, r))).map(|(i, r)| {
            let angle = i as f32 * std::f32::consts::TAU / 24.0;
            at + Vec3::new(ops::cos(angle), 0.0, ops::sin(angle)) * (60.0 * r as f32 + 120.0)
        }))
        .find(|p| free(*p))
        .expect("a plane point whose click ray misses every ship")
}

/// The command ship's attack click (its ordered target).
fn manual_target(world: &mut World) -> Option<Entity> {
    world.query_filtered::<&ship::TargetSlot, With<PlayerShip>>().single(world).ok().and_then(ship::TargetSlot::ordered).map(|o| o.0)
}

fn fleet(world: &mut World, frame: u32, previous: &mut Option<Entity>) {
    fleet_input(world, frame);
    match frame {
        28 => {
            assert_eq!(world.resource::<ship::Fleets>().roster().len(), 4, "fleet smoke requires three --allies (for example Ship_Navy_Cutter,Ship_Navy_Cutter,Ship_Navy_Cutter)");
            let local = world.resource::<ship::Fleets>().local;
            let table = world.resource::<crate::alliance::Alliances>().clone();
            let ally =
                world.query_filtered::<(Entity, &Ship), With<ship::FleetMember>>().iter(world).find(|(_, s)| s.side != local && table.allied(s.side, local)).map(|s| s.0).unwrap();
            assert!(!ship::promote(world, crate::commands::PlayerId(0), ally, false));
        }
        204 => assert!(world.resource::<options_menu::OptionsMenu>().is_open(), "bar right click must open the shared object menu"),
        208 => assert!(!world.resource::<options_menu::OptionsMenu>().is_open(), "repeat bar right click must toggle the same object menu closed"),
        205 | 245 => {
            let mut q = world.query_filtered::<&mut Window, With<bevy::window::PrimaryWindow>>();
            let mut window = q.single_mut(world).unwrap();
            if frame == 205 {
                window.resolution.set(1024.0, 600.0);
            } else {
                window.resolution.set(1280.0, 720.0);
            }
        }
        42 => {
            let f = world.resource::<ship::Fleets>();
            assert!(f.selected != f.primary());
            *previous = f.primary();
            assert!(world.get::<PlayerShip>(previous.unwrap()).is_some());
            // A skirmish starts with hold off (docs/re/fleet-controls.md): turn it on, so frame 55 can check that a plane click
            // detaches only the clicked captain and leaves the other followers in formation.
            assert!(f.roster().iter().skip(1).all(|e| !world.get::<ship::FleetPilot>(*e).unwrap().hold), "no ship holds formation at the start");
            let local = f.local;
            ship::set_formation(world, local, None, true);
        }
        43 => {
            let actor = world.resource::<ship::Fleets>().selected.unwrap();
            let at = world.get::<Transform>(actor).unwrap().translation;
            let enemy = world.query::<(Entity, &Ship)>().iter(world).find(|(_, s)| s.side == Side::Enemy).map(|s| s.0).unwrap();
            world.get_mut::<Transform>(enemy).unwrap().translation = at + Vec3::new(60.0, 25.0, -90.0);
            // Sight is re-tested once a second (#501) and picking follows it: show the moved enemy on the next frame.
            world.resource_mut::<crate::environment::Sensors>().retest_now = true;
        }
        44 | 52 => {
            let actor = world.resource::<ship::Fleets>().selected.unwrap();
            let point = if frame == 44 {
                world
                    .query::<(&Transform, &Ship)>()
                    .iter(world)
                    .find(|(_, s)| s.side == Side::Enemy)
                    .map(|(t, s)| t.transform_point(world.resource::<Library>().classes[s.class].centre))
                    .unwrap()
            } else {
                clear_plane_point(world, actor)
            };
            let cursor = {
                let mut q = world.query::<(&Camera, &GlobalTransform)>();
                let (c, t) = q.single(world).unwrap();
                c.world_to_viewport(t, point).unwrap()
            };
            world.query_filtered::<&mut Window, With<bevy::window::PrimaryWindow>>().single_mut(world).unwrap().set_cursor_position(Some(cursor));
        }
        45 | 53 => {
            world.resource_mut::<ButtonInput<MouseButton>>().press(MouseButton::Left);
        }
        46 | 54 => {
            world.resource_mut::<ButtonInput<MouseButton>>().release(MouseButton::Left);
        }
        47 => {
            let actor = world.resource::<ship::Fleets>().selected.unwrap();
            let target = world.get::<ship::TargetSlot>(actor).and_then(ship::TargetSlot::ordered).map(|o| o.0).expect("secondary world attack must reach its captain");
            assert_eq!(world.get::<Ship>(target).unwrap().side, Side::Enemy);
            assert!(manual_target(world).is_none(), "secondary attack must not overwrite the primary target");
        }
        50 => {
            let enemy = world.query::<(Entity, &Ship)>().iter(world).find(|(_, s)| s.side == Side::Enemy).map(|s| s.0);
            world.resource_mut::<Orbit>().focus = enemy;
        }
        55 => {
            assert!(manual_target(world).is_none());
            let f = world.resource::<ship::Fleets>();
            let actor = f.selected.unwrap();
            let p = world.get::<ship::FleetPilot>(actor).unwrap();
            assert!(world.get::<crate::helm::Order>(actor).unwrap().destination().is_some() && !p.hold, "secondary plane click must detach only its captain");
            assert!(f.roster().iter().skip(1).filter(|e| **e != actor).all(|e| world.get::<ship::FleetPilot>(*e).unwrap().hold));
            assert!(world.get::<PlayerShip>(actor).is_none());
        }
        62 => {
            let f = world.resource::<ship::Fleets>();
            assert!(f.primary() != *previous);
            assert_eq!(f.primary(), f.selected);
            assert!(!world.resource::<Time<Virtual>>().is_paused());
        }
        72 => assert!(world.resource::<ship::Fleets>().commands_open),
        137 => {
            let actor = world.resource::<ship::Fleets>().selected.unwrap();
            ship::FleetPilot::move_to(world, actor, Vec3::X * 100.0);
        }
        139 => assert!(world.resource::<crate::panels::FleetHud>().active.is_none()),
        143 => assert_eq!(world.resource::<crate::panels::FleetHud>().active, Some(ship::Formation::Convoy)),
        158 => {
            let e = world.query::<(Entity, &Ship)>().iter(world).find(|(_, s)| s.side == Side::Enemy).map(|s| s.0);
            let mut q = world.query_filtered::<&mut ship::TargetSlot, With<PlayerShip>>();
            *q.single_mut(world).unwrap() = ship::TargetSlot::order(e, None);
        }
        166 => assert!(world.resource::<crate::panels::FleetHud>().cease_fire),
        170 => assert!(!world.resource::<crate::panels::FleetHud>().cease_fire),
        179 => *previous = world.resource::<ship::Fleets>().primary(),
        185 => {
            let f = world.resource::<ship::Fleets>();
            assert!(f.primary() != *previous);
            assert_eq!(f.selected, f.primary());
            assert!(!f.bar_open);
            assert!(!f.commands_open);
        }
        225 => {
            assert!(world.resource::<ship::Fleets>().groups.is_empty());
            assert!(world.resource::<Orbit>().focus.is_none());
        }
        230 => world.resource_mut::<NextState<menu::Screen>>().set(menu::Screen::Battle),
        240 => {
            let f = world.resource::<ship::Fleets>();
            assert_eq!(f.selected, f.primary());
            assert_eq!(f.roster().len(), 4);
        }
        260 => info!("fleet ECS/UI smoke passed: selection, promotion, six buttons, detach/rejoin, cease/resume, restart and re-entry"),
        _ => {}
    }
}

/// `--menu fleet --script fleet-profile-arms` (scratch `XDG_DATA_HOME`): an auto-assigned Navy fleet on the Arms tab with a swapped gun
/// is saved as an arms profile, the gun is put back, and Load Arms is clicked through its buttons: refused while every point is spent
/// (shot at frame 55 shows the reason), then the swapped gun comes back once there is room.
#[allow(deprecated)] // Interaction, see pointer.rs
fn profile_arms(world: &mut World, frame: u32) {
    use crate::menu::{Action as A, Skirmish};
    let press = |world: &mut World, what: &str, want: &dyn Fn(&A) -> bool| {
        let mut found = false;
        for (a, mut i) in world.query::<(&A, &mut Interaction)>().iter_mut(world) {
            if want(a) {
                *i = Interaction::Pressed;
                found = true;
            }
        }
        assert!(found, "no {what} button");
        world.resource_mut::<ButtonInput<MouseButton>>().press(MouseButton::Left);
    };
    let human = |sk: &Skirmish| sk.slots.iter().position(|s| s.kind == crate::menu::Kind::Human).unwrap();
    match frame {
        20 => world.resource_scope(|world, lib: Mut<Library>| {
            let mut sk = world.resource_mut::<Skirmish>();
            let h = human(&sk);
            sk.slots[h].race = crate::scenario::Race::Navy;
            sk.fleet_size = 5;
            crate::menu::auto_assign(&mut sk, &lib);
            // Every point spent (the hook has no map, so set the budget to what the fleet costs).
            sk.victory_limit = sk.slots[h].spent(&lib) as u32;
            let class = &lib.classes[lib.index(&sk.slots[h].fleet[0])];
            let (bank, first) = crate::crew_arms::selectable_banks(&lib, class)[0];
            let cost = |g: &str| crate::crew_arms::bank_cost(&lib, class, bank, g).unwrap_or(0);
            let stock = cost(&class.mounts[first].gun);
            let gun = lib.guns.keys().find(|g| crate::crew_arms::bank_compatible(&lib, class, bank, g) && cost(g) > stock).expect("a dearer gun").clone();
            let n = sk.slots[h].fleet.len();
            sk.slots[h].weapons.resize_with(n, Default::default);
            sk.slots[h].weapons[0] = [(bank, gun)].into();
            (sk.fleet_pick, sk.arms_open, sk.arms_tab) = (0, true, true);
            sk.open_profile(crate::profiles::Kind::Arms, true, &lib);
            sk.profile.as_mut().unwrap().name = "smoke arms".into();
            sk.do_profile(&lib);
            assert!(sk.profile.is_none(), "save closes the dialog");
            sk.slots[h].weapons[0].clear();
        }),
        30 => press(world, "Load Arms", &|a| matches!(a, A::OpenProfile(crate::profiles::Kind::Arms, false))),
        40 => {
            let sk = world.resource::<Skirmish>();
            let d = sk.profile.as_ref().expect("Load Arms opens the dialog");
            let n = d.files.iter().position(|p| p.name == "smoke arms").expect("the saved arms are listed");
            press(world, "profile row", &|a| matches!(a, A::PickProfile(k) if *k == n));
        }
        // Auto assign spent every point, so the upgrade is refused with a reason; with room it loads.
        50 | 70 => press(world, "Load", &|a| matches!(a, A::DoProfile)),
        60 => {
            let mut sk = world.resource_mut::<Skirmish>();
            assert_eq!(sk.profile.as_ref().and_then(|d| d.error), Some("Not enough victory points."));
            sk.victory_limit += 500;
        }
        80 => {
            let sk = world.resource::<Skirmish>();
            assert!(sk.profile.is_none(), "load closes the dialog: {:?}", sk.profile.as_ref().and_then(|d| d.error));
            assert_eq!(sk.slots[human(sk)].weapons[0].len(), 1, "the saved gun is back");
            info!("fleet-profile-arms smoke passed");
        }
        31 | 41 | 51 | 71 => world.resource_mut::<ButtonInput<MouseButton>>().release(MouseButton::Left),
        _ => {}
    }
}

/// `--menu fleet --script fleet-ships`: on the Ships screen the cheapest Navy hull is double-clicked (two presses of its row a few
/// frames apart) and lands in the fleet; a dearer hull is double-clicked with too few points left and is refused with a reason.
#[allow(deprecated)] // Interaction, see pointer.rs
fn ships_double_click(world: &mut World, frame: u32) {
    use crate::menu::{Action as A, Skirmish};
    let press = |world: &mut World, row: usize| {
        let mut found = false;
        for (a, mut i) in world.query::<(&A, &mut Interaction)>().iter_mut(world) {
            if matches!(a, A::PickShip(r) if *r == row) {
                *i = Interaction::Pressed;
                found = true;
            }
        }
        assert!(found, "no ship row {row}");
    };
    match frame {
        20 => {
            let mut sk = world.resource_mut::<Skirmish>();
            let h = sk.slots.iter().position(|s| s.kind == crate::menu::Kind::Human).unwrap();
            sk.slots[h].race = crate::scenario::Race::Navy;
            while !sk.slots[h].fleet.is_empty() {
                sk.slots[h].remove_ship(0);
            }
            sk.fleet_size = 5;
            sk.victory_limit = 150;
        }
        // The cheapest hull sits on the last row; the list shows eight rows, so scroll it into view.
        22 => {
            let lib = world.resource::<Library>();
            let n = crate::menu::offered(lib, crate::scenario::Race::Navy).len();
            world.resource_mut::<Skirmish>().scroll = n.saturating_sub(8);
        }
        26 | 30 => {
            let n = crate::menu::offered(world.resource::<Library>(), crate::scenario::Race::Navy).len();
            press(world, n - 1);
        }
        32 => {
            let sk = world.resource::<Skirmish>();
            assert_eq!(sk.human().unwrap().fleet.len(), 1, "a double-click adds the hull");
            assert_eq!(sk.error, None);
        }
        34 => world.resource_mut::<Skirmish>().scroll = 0,
        36 | 40 => press(world, 0),
        44 => {
            let sk = world.resource::<Skirmish>();
            assert_eq!(sk.human().unwrap().fleet.len(), 1, "the StarHammer costs more than the points left");
            assert_eq!(sk.error, Some("Not enough victory points."));
            info!("fleet-ships smoke passed");
        }
        _ => {}
    }
}

/// `--menu fleet --script fleet-crew`: on the Crew tab of an auto-assigned fleet a post is clicked, then a roster row is clicked
/// (press and release, no drag) and the member is seated on that post; a right-click on their face returns them to the roster.
#[allow(deprecated)] // Interaction, see pointer.rs
fn crew_clicks(world: &mut World, frame: u32) {
    use crate::crew_arms::Action as A;
    use crate::menu::Skirmish;
    let touch = |world: &mut World, want: &dyn Fn(&A) -> bool, to: Interaction| -> Option<A> {
        let mut hit = None;
        for (a, mut i) in world.query::<(&A, &mut Interaction)>().iter_mut(world) {
            if want(a) {
                *i = to;
                hit = Some(a.clone());
            }
        }
        hit
    };
    let seated = |world: &World| {
        let sk = world.resource::<Skirmish>();
        sk.slots.iter().find(|s| s.kind == crate::menu::Kind::Human).and_then(|h| h.crew.get(sk.fleet_pick).map(|c| c[0].clone())).unwrap_or_default()
    };
    match frame {
        20 => {
            let mut sk = world.resource_mut::<Skirmish>();
            let h = sk.slots.iter().position(|s| s.kind == crate::menu::Kind::Human).unwrap();
            sk.victory_limit += 500;
            let ship = sk.fleet_pick;
            sk.slots[h].crew_mut(ship)[0].clear();
        }
        30 => {
            assert!(touch(world, &|a| matches!(a, A::SelectPost(0)), Interaction::Pressed).is_some(), "no Gunners post to click");
            world.resource_mut::<ButtonInput<MouseButton>>().press(MouseButton::Left);
        }
        31 => world.resource_mut::<ButtonInput<MouseButton>>().release(MouseButton::Left),
        34 => {
            assert!(touch(world, &|a| matches!(a, A::PickCrew(_)), Interaction::None).is_some(), "no roster rows");
            let row = world.query::<&A>().iter(world).find(|a| matches!(a, A::PickCrew(_))).cloned().unwrap();
            let id = if let A::PickCrew(id) = &row { id.clone() } else { unreachable!() };
            world.insert_resource(ClickedRow(id));
            touch(world, &|a| a == &row, Interaction::Pressed);
            world.resource_mut::<ButtonInput<MouseButton>>().press(MouseButton::Left);
        }
        36 => {
            let id = world.resource::<ClickedRow>().0.clone();
            touch(world, &|a| matches!(a, A::PickCrew(x) if *x == id), Interaction::Hovered);
            world.resource_mut::<ButtonInput<MouseButton>>().release(MouseButton::Left);
        }
        40 => {
            let id = world.resource::<ClickedRow>().0.clone();
            assert_eq!(seated(world), [id], "clicking a roster row with a post selected seats the member");
        }
        44 => {
            assert!(touch(world, &|a| matches!(a, A::PostFace(0, 0)), Interaction::Hovered).is_some(), "no face on the post");
            world.resource_mut::<ButtonInput<MouseButton>>().press(MouseButton::Right);
        }
        46 => {
            assert!(seated(world).is_empty(), "a right-click returns the member to the roster");
            info!("fleet-crew smoke passed");
        }
        _ => {}
    }
}

#[derive(Resource)]
struct ClickedRow(String);

/// `--menu fleet --script fleet-arms`: on the Arms tab a weapon row that fits the selected bank is double-clicked and the bank carries
/// that gun afterwards.
#[allow(deprecated)] // Interaction, see pointer.rs
fn arms_clicks(world: &mut World, frame: u32) {
    use crate::crew_arms::Action as A;
    use crate::menu::Skirmish;
    let press_row = |world: &mut World, gun: &str, to: Interaction| {
        for (a, mut i) in world.query::<(&A, &mut Interaction)>().iter_mut(world) {
            if matches!(a, A::PickWeapon(g) if g == gun) {
                *i = to;
            }
        }
    };
    match frame {
        20 => world.resource_mut::<Skirmish>().victory_limit += 500,
        30 | 34 => {
            let model = world.resource::<crate::crew_arms::ScreenModel>();
            let fit = model.fit.as_ref().expect("the Arms tab is open");
            let bank = fit.banks[fit.post].0;
            let equipped = fit.banks[fit.post].1.clone();
            // The first row that is not what the bank carries.
            let gun = fit.list.iter().find_map(|(_, a)| if let A::PickWeapon(g) = a { Some(g.clone()).filter(|g| *g != equipped) } else { None }).expect("another weapon fits");
            world.insert_resource(DoubleClicked(bank, gun.clone()));
            press_row(world, &gun, Interaction::Pressed);
            world.resource_mut::<ButtonInput<MouseButton>>().press(MouseButton::Left);
        }
        31 | 35 => world.resource_mut::<ButtonInput<MouseButton>>().release(MouseButton::Left),
        40 => {
            let DoubleClicked(bank, gun) = world.remove_resource::<DoubleClicked>().unwrap();
            let sk = world.resource::<Skirmish>();
            let h = sk.slots.iter().find(|s| s.kind == crate::menu::Kind::Human).unwrap();
            assert_eq!(h.weapons[sk.fleet_pick].get(&bank), Some(&gun), "a double-click fits the weapon to the selected bank");
            info!("fleet-arms smoke passed");
        }
        _ => {}
    }
}

#[derive(Resource)]
struct DoubleClicked(usize, String);
