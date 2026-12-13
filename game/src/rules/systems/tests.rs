use super::*;
use crate::EngineOrder;
use crate::PlayerShip;
use crate::Side;

#[test]
fn rule_keys_latch_until_a_tick_and_opening_skip_is_not_queued_twice() {
    let data = serde_json::json!({"rules": []});
    let mission = BattleScript { map: "synthetic".into(), script: Script::new(&data, serde_json::json!({})), data, opening: None };
    let mut app = App::new();
    let binds = crate::bindings::Bindings::default();
    let skip = binds.key(crate::bindings::Act::SkipSpeech);
    app.insert_resource(mission).insert_resource(binds).init_resource::<ButtonInput<KeyCode>>().init_resource::<RuleInput>().add_systems(Update, capture_input);
    app.world_mut().resource_mut::<ButtonInput<KeyCode>>().press(skip);
    app.update();
    app.world_mut().resource_mut::<ButtonInput<KeyCode>>().clear();
    app.update();
    let pending = std::mem::take(&mut *app.world_mut().resource_mut::<RuleInput>());
    assert!(pending.skip_speech, "commands survive frames without a simulation tick");
    app.update();
    let pending = app.world().resource::<RuleInput>();
    assert!(!pending.skip_speech, "consumed commands are not repeated");
    app.world_mut().resource_mut::<BattleScript>().opening = Some(default());
    app.world_mut().resource_mut::<ButtonInput<KeyCode>>().reset(skip);
    app.world_mut().resource_mut::<ButtonInput<KeyCode>>().press(skip);
    app.update();
    assert!(!app.world().resource::<RuleInput>().skip_speech, "the opening briefing owns this skip");
}

/// The rules `update` system on its own, with the resources and messages it reads; `mission` is the script under test, played as
/// a campaign run on a campaign map.
fn rules_app(mission: BattleScript) -> App {
    let map = mission.map.clone();
    let mut app = script_app(&map);
    app.insert_resource(crate::campaign::CampaignRun { mission: map, ship: None }).insert_resource(crate::scenario::Battle { campaign: true });
    app.insert_resource(mission);
    app
}

/// The side a test thing of player `owner` fights for: the battle's table if the app has one, else its script's (the one the rules
/// read when no table is lent); an owner that is no player gets a side of its own (`Alliances::side_or_neutral`).
fn side_for(app: &App, owner: &str) -> Side {
    let w = app.world();
    if let Some(t) = w.get_resource::<crate::alliance::Alliances>() {
        t.side_or_neutral(owner)
    } else if let Some(m) = w.get_resource::<BattleScript>() {
        m.script.alliances.side_or_neutral(owner)
    } else {
        Side::Player
    }
}

/// The player name the rules see for a test thing: its side's in the same table as `side_for`.
fn owner_of(app: &App, e: Entity) -> String {
    let w = app.world();
    let side = w.get::<MissionBase>(e).map(|b| b.side).or_else(|| w.get::<Ship>(e).map(|s| s.side)).expect("a ship or a base");
    if let Some(t) = w.get_resource::<crate::alliance::Alliances>() { t.owner(side).to_string() } else { w.resource::<BattleScript>().script.alliances.owner(side).to_string() }
}

/// `rules_app` without a script (a test inserts the mission or the skirmish map's script).
fn script_app(map: &str) -> App {
    let mut app = App::new();
    app.add_plugins((TaskPoolPlugin::default(), AssetPlugin::default()))
        .init_asset::<Image>()
        .init_asset::<bevy::audio::AudioSource>()
        .init_resource::<Time>()
        .init_resource::<ButtonInput<KeyCode>>()
        .init_resource::<RuleInput>()
        .init_resource::<RuleWorld>()
        .init_resource::<crate::combat::ArmedBank>()
        .init_resource::<crate::bindings::Bindings>()
        .init_resource::<crate::campaign::CampaignPoints>()
        .init_resource::<crate::nebula::StormShift>()
        .init_resource::<crate::environment::Sensors>()
        .init_resource::<crate::ship::Fleets>()
        .add_systems(PreUpdate, crate::environment::refresh_sensors)
        .add_message::<Hit>()
        .add_message::<Fired>()
        .add_message::<Destroyed>()
        .add_message::<DockMsg>()
        .add_message::<crate::boarding::BoardMsg>()
        .add_message::<crate::boarding::Captured>()
        .add_message::<crate::combat::AsteroidSetup>()
        .add_message::<crate::nebula::MeteorRoute>()
        .add_message::<crate::combat::Detonate>()
        .insert_resource(Orbit { yaw: 0.0, pitch: 0.4, dist: 90.0, focus: None })
        .insert_resource(Config { player: "Ship_Navy_Torpedo".into(), map: Some(map.into()), speed: 1.0, ..default() })
        .add_systems(Update, update);
    app
}

/// A skirmish map's script in the one rule update, with a script-named ship of player "Reds" (half its hull gone) and a base of
/// "Blues": the units a mission script would see. Asset-free.
fn skirmish_rules_app(data: serde_json::Value) -> (App, Entity, Entity) {
    let mut app = script_app("synthetic_map");
    app.insert_resource(skirmish_script(data));
    let class = crate::fixed_tests::synthetic_class();
    let health = || {
        let mut h = Health::new(&class);
        h.core = class.core_hp / 2.0;
        h
    };
    let (reds, blues) = (side_for(&app, "Reds"), side_for(&app, "Blues"));
    let ship = app
        .world_mut()
        .spawn((Ship::new(0, reds), health(), Transform::default(), Visibility::Inherited, MissionShip { id: 1, name: "Red One".into(), visible: true, ..default() }))
        .id();
    let base = app.world_mut().spawn((MissionBase::new(2, blues), Transform::from_xyz(100.0, 0.0, 0.0), crate::combat::ArmedBase { class: 0 }, health())).id();
    app.insert_resource(Library { classes: vec![class], guns: default(), bullets: default(), names: default(), clips: default() });
    (app, ship, base)
}

#[test]
fn a_skirmish_script_sees_damage_vital_sections_and_bases_as_a_mission_does() {
    let (mut app, ship, base) = skirmish_rules_app(serde_json::json!({"rules": []}));
    app.update();
    let units = &app.world().resource::<RuleWorld>().0;
    let red = units.iter().find(|u| u.e == ship).expect("the ship is a unit");
    assert!((red.damage - 0.5).abs() < 1e-4 && red.vital.is_some(), "damage {} and vital sections", red.damage);
    assert!(units.iter().any(|u| u.e == base), "the base is a unit");
}

#[test]
fn hit_and_fire_events_reach_a_skirmish_script() {
    let (mut app, ship, base) = skirmish_rules_app(serde_json::json!({"rules": []}));
    app.world_mut().write_message(Hit { shooter: ship, victim: base, side: None, gun: true });
    app.world_mut().write_message(Fired { shooter: ship, target: Some(base), bullet: "Bullet_CannonBall_Light".into(), torpedo: false, mine: false });
    app.update();
    let sc = &app.world().resource::<BattleScript>().script;
    assert_eq!(sc.hits_by.get(&("Reds".to_string(), base)), Some(&1), "the hit is the shooter's player's");
    assert_eq!(sc.fired_at.get(&ship).map(|f| f.1), Some(base));
}

/// The rules run on game time and not under the in-game menu: a skirmish script's clock (and so its timers) stops while Esc is open.
#[test]
fn a_skirmish_scripts_clock_stops_under_the_esc_menu() {
    let (mut app, ..) = skirmish_rules_app(serde_json::json!({"rules": []}));
    app.world_mut().get_resource_mut::<Schedules>().unwrap().remove(Update);
    app.insert_resource(State::new(crate::menu::Screen::Battle));
    super::rules_on(&mut app);
    let clock = |app: &mut App| {
        app.world_mut().resource_mut::<Time>().advance_by(std::time::Duration::from_millis(500));
        app.update();
        app.world().resource::<BattleScript>().script.time
    };
    let running = clock(&mut app);
    assert!(running > 0.0);
    app.insert_resource(State::new(crate::menu::Overlay::Open(crate::menu::Page::Menu)));
    assert_eq!(clock(&mut app), running, "stopped under Esc");
    app.insert_resource(State::new(crate::menu::Overlay::Closed));
    assert!(clock(&mut app) > running, "runs again once it closes");
}

/// #939 step 7: 'Set Group Throttle Percent' sets the current throttle (0..1) of every ship of the group, the human's included, on every
/// map. It is no cap (that is 'Set Max Throttle Percent'): the ships keep their course and sail on at that share until something else
/// sets the throttle. Mission 9's "Dark Matter Ignited" hands the Longboat back to the human and sets the group's throttle to 0 in the
/// same rule: the Longboat stops but can sail again on the human's next order. Mission 4 stops 'Player0 Group' for each cutscene:
/// the escort is stopped the same way, and an allied computer ship named in the rule too.
#[test]
fn a_group_throttle_sets_the_current_throttle_of_every_ship_on_every_map() {
    for campaign in [true, false] {
        let mut app = order_app(serde_json::json!({
            "players": ["Player0 Group", "navy"],
            "rules": [
                once("stop", init(), serde_json::json!([
                    {"Type": "Set Group/Unit AI Captain", "Group/Unit Name": "Player0 Group,Ship 3", "AI Stance": "Captain_Human"},
                    {"Type": "Set Group Throttle Percent", "Group Name": "Player0 Group", "Throttle Percent": 0.0},
                    {"Type": "Set Group Throttle Percent", "Group Name": "navy", "Throttle Percent": 0.0},
                ])),
                once("go", when("go"), serde_json::json!([{"Type": "Set Group Throttle Percent", "Group Name": "Player0 Group", "Throttle Percent": 0.6}])),
            ],
        }));
        if !campaign {
            app.world_mut().remove_resource::<crate::campaign::CampaignRun>();
            app.insert_resource(crate::scenario::Battle { campaign: false });
        }
        // The scripted captains run too: a computer ship without a target keeps the rules' throttle from tick to tick.
        app.add_systems(Update, (mission_ai, crate::helm::steer).chain().after(update));
        let own = order_ship(&mut app, 1, "Player0 Group", Vec3::ZERO);
        app.world_mut().entity_mut(own).insert(PlayerShip);
        let escort = order_ship(&mut app, 2, "Player0 Group", Vec3::new(30.0, 0.0, 0.0));
        let boat = order_ship(&mut app, 3, "Player0 Group", Vec3::new(60.0, 0.0, 0.0));
        let ally = order_ship(&mut app, 4, "navy", Vec3::new(90.0, 0.0, 0.0));
        app.update();
        let w = app.world();
        assert!(w.get::<MissionShip>(boat).unwrap().human, "campaign {campaign}: Captain_Human applied");
        for e in [own, escort, boat, ally] {
            let ship = w.get::<Ship>(e).unwrap();
            assert_eq!((ship.throttle, ship.order, ship.cap), (Some(0.0), EngineOrder::Full, 1.0), "campaign {campaign}: stopped, not capped");
            assert_eq!(ship.ordered(), 0.0, "campaign {campaign}");
            assert_eq!(ship.waypoints.len(), 1, "campaign {campaign}: the course stays");
        }
        app.update();
        let ship = app.world().get::<Ship>(ally).unwrap();
        assert_eq!((ship.throttle, ship.ordered()), (Some(0.0), 0.0), "campaign {campaign}: the computer ship stays stopped");
        app.world_mut().resource_mut::<BattleScript>().script.flags.insert("go".into(), true);
        app.update();
        let ship = app.world().get::<Ship>(own).unwrap();
        assert_eq!((ship.throttle, ship.order), (Some(0.6), EngineOrder::Full), "campaign {campaign}: the human's ship sails on at 0.6");
    }
}

#[test]
#[ignore = "needs imported assets"]
fn mission_two_attack_volume_changes_base_owner_and_gunfire_advances_the_story() {
    let mut mission = crate::rules::BattleScript::load_id("mission02");
    let mut data = mission.data.clone();
    data["rules"].as_array_mut().unwrap().retain(|r| matches!(r["name"].as_str(), Some("SmugglerCampFound2" | "SmugglersCampFound2c")));
    mission.script = Script::new(&data, serde_json::json!({}));
    let player_owner = mission.script.player().to_string();
    let lib = Library::load(crate::assets_dir());
    let class = lib.index("Ship_Navy_Torpedo");
    let mut app = rules_app(mission);
    let ship = Ship { heading: 0.0, ..Ship::new(class, Side::Player) };
    let player = app
        .world_mut()
        .spawn((
            ship,
            Health::new(&lib.classes[class]),
            Transform::from_xyz(-9000.0, 0.0, 9000.0),
            Visibility::Inherited,
            PlayerShip,
            MissionShip { id: 249, name: "RLS Comet".into(), visible: true, ..default() },
        ))
        .id();
    let base = app.world_mut().spawn((MissionBase::new(24, crate::alliance::NEUTRAL), Transform::default())).id();
    app.insert_resource(lib);
    // 'Enter Volume' latches outside on its first evaluation, then the ship sails in.
    app.update();
    *app.world_mut().get_mut::<Transform>(player).unwrap() = Transform::from_xyz(-970.0, 0.0, 450.0);
    app.update();
    let owner = owner_of(&app, base);
    assert_eq!(owner, "SmugglerCampEnemy");
    assert!(app.world().resource::<BattleScript>().script.hostile(&owner, &player_owner));
    app.world_mut().resource_mut::<Messages<Fired>>().write(Fired { shooter: base, target: Some(player), bullet: "Bullet_CannonBall_Light".into(), torpedo: false, mine: false });
    app.update();
    let script = &app.world().resource::<BattleScript>().script;
    assert!(script.timers.contains_key("OnyxFirePause"), "the first tower shot unlocks the next dialogue");
    assert!(script.timers.contains_key("SmugglerCampSwitchTwo"));
}

#[test]
#[ignore = "needs imported assets"]
fn mission_ships_halt_when_their_script_route_runs_out() {
    let lib = Library::load(crate::assets_dir());
    let mut app = App::new();
    let mission = crate::rules::BattleScript::load_id("mission01");
    app.insert_resource(mission.script.alliances.clone())
        .insert_resource(mission)
        .init_resource::<Time>()
        .init_resource::<crate::environment::Sensors>()
        .add_systems(PreUpdate, crate::environment::refresh_sensors)
        .add_systems(Update, (mission_ai, crate::helm::steer).chain());
    let ship = Ship { heading: 0.0, speed: 5.0, order: EngineOrder::Full, ..Ship::new(0, Side::Player) };
    let n = lib.classes[0].sections.len();
    let health = || Health { sections: vec![1.0; n], core: 1.0, destroyed: false, struck: false };
    app.insert_resource(lib);
    let ms = || MissionShip { id: -1, name: "Test".into(), hold_fire: true, visible: true, stance: Stance::Dummy, ..Default::default() };
    let hm = |stop| crate::helm::Helmsman { stop_at_end: stop, ..default() };
    let path = |looping: Option<Vec<Vec3>>| crate::helm::Order::Path { looping };
    let done = app.world_mut().spawn((ship.clone(), health(), Transform::default(), ms(), hm(true), path(None))).id();
    let en_route = app.world_mut().spawn((Ship { waypoints: vec![Vec3::new(0.0, 0.0, -500.0)], ..ship.clone() }, health(), Transform::default(), ms(), hm(true), path(None))).id();
    let turning = app.world_mut().spawn((Ship { waypoints: vec![Vec3::new(0.0, 0.0, 500.0)], ..ship.clone() }, health(), Transform::default(), ms(), hm(true), path(None))).id();
    let looping = app.world_mut().spawn((ship.clone(), health(), Transform::default(), ms(), hm(true), path(Some(vec![Vec3::new(0.0, 0.0, -500.0)])))).id();
    let near = app.world_mut().spawn((Ship { waypoints: vec![Vec3::new(0.0, 0.0, -1.0)], ..ship.clone() }, health(), Transform::default(), ms(), hm(true), path(None))).id();
    let attack = || crate::helm::Order::Attack { groups: vec!["Target".into()], ram: false };
    let target = side_for(&app, "Target");
    let foe = app
        .world_mut()
        .spawn((
            Ship { side: target, ..ship.clone() },
            health(),
            Transform::from_xyz(1000.0, 0.0, 0.0),
            MissionShip { name: "Foe".into(), visible: true, stance: Stance::Dummy, ..default() },
        ))
        .id();
    let route = vec![Vec3::NEG_Z * 500.0];
    let persistent = app
        .world_mut()
        .spawn((
            Ship { waypoints: route.clone(), ..ship.clone() },
            health(),
            Transform::from_xyz(300.0, 0.0, 0.0),
            MissionShip { stance: Stance::Persistent, ..ms() },
            hm(true),
            attack(),
        ))
        .id();
    // A held formation follower with the same order (#288): the order names its target too, and its course is the formation's.
    let follower = app
        .world_mut()
        .spawn((
            Ship { order: EngineOrder::Full, ..ship.clone() },
            health(),
            Transform::from_xyz(300.0, 0.0, 0.0),
            MissionShip { stance: Stance::Persistent, throttle: Some(0.3), ..ms() },
            hm(true),
            attack(),
            crate::ship::FleetPilot { hold: true, ..default() },
        ))
        .id();
    app.update();
    assert_eq!(app.world().get::<MissionShip>(persistent).unwrap().ordered, Some(foe), "the attack order names the target for the captain");
    assert_eq!(app.world().get::<MissionShip>(follower).unwrap().ordered, Some(foe), "in formation too");
    let f = app.world().get::<Ship>(follower).unwrap();
    assert_eq!((f.waypoints.is_empty(), f.order, f.throttle), (true, EngineOrder::Full, None), "no loop, path end or script throttle");
    assert_eq!(app.world().get::<Ship>(persistent).unwrap().waypoints, route, "persistent attack order must not cancel the scripted swoop");
    let order = |e| app.world().get::<Ship>(e).unwrap().order;
    assert_eq!(order(done), EngineOrder::Stop, "finished route stops");
    assert!(!app.world().get::<crate::helm::Helmsman>(done).unwrap().stop_at_end);
    assert_eq!(app.world().get::<crate::helm::Order>(done), Some(&crate::helm::Order::None), "the path's end ends its order (#288)");
    assert_eq!(app.world().get::<crate::helm::Order>(en_route), Some(&path(None)), "not yet at its end");
    assert_eq!(order(en_route), EngineOrder::Full, "still on its path");
    assert_eq!(app.world().get::<Ship>(en_route).unwrap().throttle, Some(1.0), "aligned with its point: full throttle");
    let held = app.world().get::<Ship>(turning).unwrap().throttle.unwrap();
    assert!(held > 0.0 && held < 1.0, "turned off its point: the speed fraction is held, not full ({held})");
    assert_eq!(order(near), EngineOrder::Stop, "last point within 2 x radius counts as reached");
    assert!(app.world().get::<Ship>(near).unwrap().waypoints.is_empty());
    assert_eq!(order(looping), EngineOrder::Full, "loops restart instead");

    use bevy::ecs::system::RunSystemOnce;
    app.world_mut().entity_mut(persistent).insert(Visibility::Inherited);
    let path = vec![Vec3::ZERO, Vec3::X * 290.0, Vec3::X * 500.0];
    let expected = path.clone();
    app.world_mut()
        .run_system_once(move |mut ships: Query<RuleShip>, mut animals: apply::Animals, mut dragons: apply::Dragons| {
            follow_path(&mut ships, &mut animals, &mut dragons, None, true, &[persistent], &path, true, crate::combat::PathMode::Loop);
        })
        .unwrap();
    let ship = app.world().get::<Ship>(persistent).unwrap();
    let helmsman = app.world().get::<crate::helm::Helmsman>(persistent).unwrap();
    assert_eq!(ship.waypoints, expected[1..]);
    assert_eq!(app.world().get::<crate::helm::Order>(persistent).unwrap(), &crate::helm::Order::Path { looping: Some(expected) }, "the path order ends the attack order");
    assert!(!helmsman.stop_at_end);
}

/// The mission AI on its own, with one synthetic class and a script that has no rules: what `OP Follow Group` and an abandoned hull make
/// the captains do.
fn ai_world() -> App {
    // The convoy and its escort are allied players of the battle.
    let data = serde_json::json!({"players": ["Convoy", "Escort", "Navy"], "alliances": [["Convoy", "Escort"], ["Escort", "Convoy"]], "rules": []});
    let mission = BattleScript { map: "synthetic".into(), script: Script::new(&data, serde_json::json!({})), data, opening: None };
    let mut app = App::new();
    app.insert_resource(mission.script.alliances.clone())
        .insert_resource(mission)
        .insert_resource(Library { classes: vec![crate::fixed_tests::synthetic_class()], guns: default(), bullets: default(), names: default(), clips: default() })
        .init_resource::<Time>()
        .init_resource::<crate::environment::Sensors>()
        .add_systems(PreUpdate, crate::environment::refresh_sensors)
        .add_systems(Update, (mission_ai, crate::helm::steer).chain());
    app
}

fn ai_ship(app: &mut App, name: &str, owner: &str, at: Vec3, follow: Option<FollowOrder>, speed: f32) -> Entity {
    let ship = Ship { heading: 0.0, speed, order: EngineOrder::Full, ..Ship::new(0, side_for(app, owner)) };
    let ms = MissionShip { name: name.into(), visible: true, ..default() };
    let order = follow.map_or(crate::helm::Order::None, crate::helm::Order::Follow);
    app.world_mut().spawn((ship, Health { sections: vec![], core: 100.0, destroyed: false, struck: false }, Transform::from_translation(at), ms, order)).id()
}

#[test]
fn a_follower_steers_for_its_station_in_the_leaders_frame_and_keeps_its_leader() {
    for (station, slot) in [
        (Station::Astern, Vec3::new(0.0, 0.0, 40.0)),
        (Station::Ahead, Vec3::new(0.0, 0.0, -40.0)),
        (Station::AbeamStarboard, Vec3::new(40.0, 0.0, 0.0)),
        (Station::AbeamPort, Vec3::new(-40.0, 0.0, 0.0)),
    ] {
        let mut app = ai_world();
        // The leader at the origin heading "north" (-Z at heading 0); the escort far off, clear of the line to every station.
        let leader = ai_ship(&mut app, "Leader", "Convoy", Vec3::ZERO, None, 5.0);
        let other = ai_ship(&mut app, "Other", "Convoy", Vec3::new(500.0, 0.0, 0.0), None, 5.0);
        let order = FollowOrder { group: "Convoy".into(), station, distance: 40.0, leader: None };
        let escort = ai_ship(&mut app, "Escort", "Escort", Vec3::new(30.0, 0.0, 400.0), Some(order), 0.0);
        app.update();
        let (ship, ms) = (app.world().get::<Ship>(escort).unwrap(), app.world().get::<crate::helm::Helmsman>(escort).unwrap());
        let follow = app.world().get::<crate::helm::Order>(escort).unwrap().follow();
        assert_eq!(follow.and_then(|f| f.leader), Some(leader), "the nearest ship of the group, not {other:?}");
        assert!(ship.waypoints.first().is_some_and(|w| w.distance(slot) < 1e-3), "{station:?}: {:?}", ship.waypoints);
        assert_eq!(ship.order, EngineOrder::Full, "far from the station: full speed");
        assert!(!ms.stop_at_end);
        // Leader gone: the escort stands still and keeps its order.
        app.world_mut().get_mut::<Health>(leader).unwrap().destroyed = true;
        app.world_mut().get_mut::<Health>(other).unwrap().destroyed = true;
        app.update();
        let ship = app.world().get::<Ship>(escort).unwrap();
        assert_eq!((ship.order, ship.waypoints.len()), (EngineOrder::Stop, 0));
        assert!(app.world().get::<crate::helm::Order>(escort).unwrap().follow().is_some());
    }
}

#[test]
fn a_follower_in_its_station_matches_the_leaders_speed() {
    let mut app = ai_world();
    ai_ship(&mut app, "Leader", "Convoy", Vec3::ZERO, None, 3.0);
    let order = FollowOrder { group: "Convoy".into(), station: Station::Astern, distance: 40.0, leader: None };
    let escort = ai_ship(&mut app, "Escort", "Escort", Vec3::new(0.0, 0.0, 40.5), Some(order), 3.0);
    app.update();
    let ship = app.world().get::<Ship>(escort).unwrap();
    assert!(ship.waypoints.is_empty(), "within 3 units of the slot there is nothing to steer for");
    let top = crate::ship::max_speed(ship, &app.world().resource::<Library>().classes[0], app.world().get::<Health>(escort).unwrap());
    assert!((ship.throttle.unwrap() * top - 3.0).abs() < 1e-3, "the leader's speed as a share of its own top speed: {:?}", ship.throttle);
}

#[test]
fn an_abandoned_hull_takes_no_orders_and_is_held_at_zero_speed_whatever_a_rule_sets() {
    let mut app = ai_world();
    let hull = ai_ship(&mut app, "Hulk", "Navy", Vec3::ZERO, None, 4.0);
    app.world_mut().get_mut::<Ship>(hull).unwrap().waypoints = vec![Vec3::new(0.0, 0.0, -500.0)];
    app.world_mut().entity_mut(hull).insert(crate::lifeboats::Abandoned);
    app.update();
    let (ship, ms) = (app.world().get::<Ship>(hull).unwrap(), app.world().get::<MissionShip>(hull).unwrap());
    assert_eq!((ship.cap, ship.order, ship.waypoints.len()), (0.0, EngineOrder::Stop, 0));
    assert!(ms.hold_fire && ms.ordered.is_none());
    app.world_mut().get_mut::<Ship>(hull).unwrap().cap = 1.0; // a later `Set Group Throttle Percent`
    app.update();
    assert_eq!(app.world().get::<Ship>(hull).unwrap().cap, 0.0, "held again");
}

/// The rules `update` system with the queries a custom mission adds (placed mines are rule units, a ship's cloak and abandoned state):
/// it starts without a query conflict and a mine is addressed by its world-object id like any unit. Asset-free.
#[test]
fn a_custom_missions_mines_are_units_the_rules_can_count_and_hand_over() {
    let data = serde_json::json!({
        "players": ["Player0 Group", "Pirates"],
        "groups": {"Field": [5, 6]},
        "rules": [
            {"name": "count", "Run Once": true, "conditions": [{"Type": "Group has X members", "Group Name": "Field", "Equivalence": "Equal To", "number": 2}],
             "actions": [{"Type": "Set Flag Action", "Flag Name": "two mines", "Boolean Value": "TRUE"}, {"Type": "Set Group/Unit Owner", "Group/Unit Name": "Field", "New Owner": "Pirates"}]},
        ],
    });
    let mission = BattleScript { map: "synthetic".into(), script: Script::new(&data, serde_json::json!({})), data, opening: None };
    let mut app = rules_app(mission);
    let class = crate::fixed_tests::synthetic_class();
    app.insert_resource(Library { classes: vec![class], guns: default(), bullets: default(), names: default(), clips: default() });
    app.world_mut().spawn((
        Ship::new(0, Side::Player),
        Health { sections: vec![], core: 100.0, destroyed: false, struck: false },
        Transform::default(),
        Visibility::Inherited,
        PlayerShip,
        MissionShip { id: 1, name: "RLS Hawk".into(), visible: true, ..default() },
    ));
    let mines: Vec<Entity> = [5, 6]
        .map(|id| app.world_mut().spawn((crate::combat::MapMine { id, bullet: "Bullet_StarMine_Med".into(), owner: String::new(), side: None }, Transform::default())).id())
        .into();
    app.update();
    app.update();
    assert!(app.world().resource::<BattleScript>().script.flag("two mines"), "both mines are in the group the rules see");
    for e in mines {
        let mine = app.world().get::<crate::combat::MapMine>(e).unwrap();
        assert_eq!(mine.owner, "Pirates", "Set Group/Unit Owner hands a mission's mine to a player");
        assert_eq!(mine.side, Some(Side::Enemy), "and it fights for the side that player has in the mission: hostile to the human's");
    }
}

// ---- The appliers of the engine-added orders, through the real rules `update` system (asset-free: one synthetic class).

fn order_app(data: serde_json::Value) -> App {
    let mission = BattleScript { map: "one".into(), script: Script::new(&data, serde_json::json!({})), data, opening: None };
    let mut app = rules_app(mission);
    app.insert_resource(Library { classes: vec![crate::fixed_tests::synthetic_class()], guns: default(), bullets: default(), names: default(), clips: default() });
    app.init_resource::<crate::campaign::CampaignValues>();
    app
}
fn order_ship(app: &mut App, id: i64, owner: &str, at: Vec3) -> Entity {
    let side = side_for(app, owner);
    let ship = Ship { heading: 0.0, speed: 4.0, ang_vel: 0.3, order: EngineOrder::Full, waypoints: vec![Vec3::NEG_Z * 900.0], ..Ship::new(0, side) };
    let ms = MissionShip { id, name: format!("Ship {id}"), visible: true, ..default() };
    let health = Health { sections: vec![], core: 100.0, destroyed: false, struck: false };
    app.world_mut().spawn((ship, health, Transform::from_translation(at), Visibility::Inherited, ms, crate::collision::Drift(Vec3::X * 3.0))).id()
}
fn once(name: &str, conds: serde_json::Value, acts: serde_json::Value) -> serde_json::Value {
    serde_json::json!({"name": name, "Run Once": true, "conditions": conds, "actions": acts})
}
fn init() -> serde_json::Value {
    serde_json::json!([{"Type": "World Initialize"}])
}
fn when(flag: &str) -> serde_json::Value {
    serde_json::json!([{"Type": "Flag Condition", "Flag Name": flag, "Boolean Value": "TRUE"}])
}

#[test]
fn op_teleport_places_a_mixed_group_in_its_layout_turned_to_the_heading_and_at_rest() {
    let mut app = order_app(serde_json::json!({
        "players": ["Player0 Group"],
        "groups": {"Fleet": [1, 2, 3]},
        "environment": {"point_sets": {"harbour": [{"pos": [0.0, 0.0, 0.0]}, {"pos": [100.0, 200.0, 0.0]}]}},
        "rules": [once("move", init(), serde_json::json!([{"Type": "OP Teleport", "Group/Unit Name": "Fleet", "Point Set Name": "harbour", "Point Index": 1, "Heading": 90}]))],
    }));
    let (a, b) = (order_ship(&mut app, 1, "Navy", Vec3::ZERO), order_ship(&mut app, 2, "Navy", Vec3::new(20.0, 0.0, 0.0)));
    let wreck = app.world_mut().spawn((MissionBase::new(3, crate::alliance::NEUTRAL), Transform::from_xyz(10.0, 0.0, -30.0))).id();
    app.update();
    // The centre (10, 0, -10) goes to game (100, 200) = Bevy (100, 0, -200); bearing 90 is heading -pi/2, and the first ship had 0.
    let (dest, turn) = (Vec3::new(100.0, 0.0, -200.0), Quat::from_rotation_y(-std::f32::consts::FRAC_PI_2));
    for (e, was) in [(a, Vec3::ZERO), (b, Vec3::new(20.0, 0.0, 0.0))] {
        let (ship, tf) = (app.world().get::<Ship>(e).unwrap(), app.world().get::<Transform>(e).unwrap());
        assert!(tf.translation.distance(dest + turn * (was - Vec3::new(10.0, 0.0, -10.0))) < 1e-3, "{:?}", tf.translation);
        assert_eq!((ship.heading, ship.speed, ship.ang_vel, ship.waypoints.len()), (-std::f32::consts::FRAC_PI_2, 0.0, 0.0, 0), "turned to the heading, at rest, course dropped");
        assert!(tf.rotation.dot(turn).abs() > 0.99999, "the hull is drawn on the new heading at once");
        assert_eq!(app.world().get::<crate::collision::Drift>(e).unwrap().0, Vec3::ZERO, "no push left over");
        assert_eq!(ship.order, EngineOrder::Full, "the engine order is not touched");
    }
    let tf = app.world().get::<Transform>(wreck).unwrap();
    assert!(tf.translation.distance(dest + turn * Vec3::new(0.0, 0.0, -20.0)) < 1e-3, "scenery of the group keeps its place in the layout: {:?}", tf.translation);
    assert!(tf.rotation.dot(Quat::IDENTITY).abs() > 0.99999, "and is not turned");
}

/// 'Set Group/Unit AI Captain' with Captain_Human hands each ship of the group to the human in turn: every one is human-captained and
/// joins the human's fleet, and one commands it (the last in turn). A ship a rule placed (id -1) is not lost on the way, though a
/// promotion retires such a command ship (#960).
#[test]
fn a_human_captain_hands_each_ship_of_the_group_to_the_human() {
    let mut app = order_app(serde_json::json!({
        "players": ["Player0 Group", "Navy"],
        "rules": [once("hand over", init(), serde_json::json!([{"Type": "Set Group/Unit AI Captain", "Group/Unit Name": "Navy", "AI Stance": "Captain_Human"}]))],
    }));
    let human = side_for(&app, "Player0 Group");
    app.world_mut().resource_mut::<crate::ship::Fleets>().local = human;
    let ships = [-1, 2].map(|id| {
        let e = order_ship(&mut app, id, "Navy", Vec3::ZERO);
        app.world_mut().entity_mut(e).insert(crate::ship::FleetMember(id.unsigned_abs() as usize));
        e
    });
    app.update();
    for e in ships {
        assert!(app.world().get::<MissionShip>(e).is_some_and(|m| m.human), "kept and human-captained");
        assert_eq!(app.world().get::<Ship>(e).unwrap().side, human, "in the human's fleet");
    }
    let commanders = ships.iter().filter(|e| app.world().get::<crate::commands::Commander>(**e).is_some()).count();
    assert_eq!(commanders, 1, "one ship commands the fleet");
}

fn spawned_entity(app: &mut App) -> Entity {
    let mut q = app.world_mut().query::<(Entity, &MissionShip)>();
    q.iter(app.world()).find(|(_, m)| m.id == -1).map(|(e, _)| e).expect("spawned")
}

#[test]
fn op_spawn_ship_places_a_ship_of_the_class_in_its_owners_fleet_and_skips_an_unknown_class() {
    let mut app = order_app(serde_json::json!({
        "players": ["Player0 Group", "Pirates"],
        "environment": {"point_sets": {"harbour": [{"pos": [0.0, 0.0, 0.0]}, {"pos": [100.0, 200.0, 0.0]}]}},
        "rules": [once("reinforce", init(), serde_json::json!([
            {"Type": "OP Spawn Ship", "Ship Type": "Ship_Synthetic", "Player/Owner": "Pirates", "Point Set Name": "harbour", "Point Index": 1, "Heading": 90, "Unit Name": "Reinforcement"},
            {"Type": "OP Spawn Ship", "Ship Type": "Ship_Nonexistent", "Player/Owner": "Pirates", "Point Set Name": "harbour"},
        ]))],
    }));
    app.world_mut().resource_mut::<Library>().classes[0].name = "Ship_Synthetic".into();
    app.init_resource::<crate::fx::FxLib>();
    let raider = order_ship(&mut app, 1, "Pirates", Vec3::ZERO);
    assert_eq!(app.world().get::<Ship>(raider).unwrap().side, Side::Enemy);
    app.update();
    let mut q = app.world_mut().query::<(&MissionShip, &Ship, &Transform, &crate::ship::FleetMember)>();
    let spawned: Vec<_> = q.iter(app.world()).filter(|(m, ..)| m.id == -1).collect();
    assert_eq!(spawned.len(), 1, "the unknown class places nothing");
    let (ms, ship, tf, member) = spawned[0];
    assert_eq!((ms.name.as_str(), member.0), ("Reinforcement", 1), "in the owner's fleet after its ship");
    assert_eq!(ship.side, Side::Enemy, "it is its owner's: Pirates' side");
    assert!(tf.translation.distance(Vec3::new(100.0, 0.0, -200.0)) < 1e-3, "{:?}", tf.translation);
    assert_eq!(ship.heading, -std::f32::consts::FRAC_PI_2, "bearing 90 as OP Teleport reads it");
    let e = spawned_entity(&mut app);
    let record = app.world().get::<crate::crew_arms::CrewArms>(e).unwrap();
    assert_eq!(record.generic, Some(crate::boarding::Skill::Average), "a computer player's ship: the Average generic crew");
}

#[test]
fn op_spawn_ship_for_the_humans_fleet_has_the_humans_crew() {
    let mut app = order_app(serde_json::json!({
        "players": ["Player0 Group"],
        "environment": {"point_sets": {"harbour": [{"pos": [0.0, 0.0, 0.0]}]}},
        "rules": [once("reinforce", init(), serde_json::json!([{"Type": "OP Spawn Ship", "Ship Type": "Ship_Synthetic", "Player/Owner": "player0", "Point Set Name": "harbour"}]))],
    }));
    app.world_mut().resource_mut::<Library>().classes[0].name = "Ship_Synthetic".into();
    app.init_resource::<crate::fx::FxLib>();
    // A skirmish: the human's fleet is `player0`, not the script's "Player0 Group".
    let player0 = side_for(&app, "player0");
    app.world_mut().resource_mut::<crate::ship::Fleets>().local = player0;
    order_ship(&mut app, 1, "player0", Vec3::ZERO);
    app.update();
    let mut q = app.world_mut().query::<(&MissionShip, &crate::crew_arms::CrewArms)>();
    let (ms, record) = q.iter(app.world()).find(|(m, ..)| m.id == -1).expect("spawned");
    assert_eq!(ms.name, "Spawned 1");
    assert_eq!(*record, crate::crew_arms::CrewArms::default(), "the human's empty record: empty posts, stock guns");
}

#[test]
fn hiding_a_ship_makes_it_pass_through_everything_and_showing_it_undoes_set_collidable() {
    let mut app = order_app(serde_json::json!({
        "players": ["Player0 Group"],
        "rules": [
            once("hide", init(), serde_json::json!([
                {"Type": "SetCollidable", "Group/Unit Name": "Navy", "Boolean": "FALSE"},
                {"Type": "Set Group/Unit Visibility", "Group/Unit Name": "Navy", "Boolean": "FALSE"},
            ])),
            once("show", when("show"), serde_json::json!([{"Type": "Set Group/Unit Visibility", "Group/Unit Name": "Navy", "Boolean": "TRUE"}])),
        ],
    }));
    let hull = order_ship(&mut app, 1, "Navy", Vec3::ZERO);
    app.update();
    assert!(app.world().get::<crate::collision::Ghost>(hull).is_some(), "hidden: collides with nothing");
    app.world_mut().resource_mut::<BattleScript>().script.flags.insert("show".into(), true);
    app.update();
    app.update();
    assert!(app.world().get::<MissionShip>(hull).unwrap().visible);
    assert!(app.world().get::<crate::collision::Ghost>(hull).is_none(), "shown: collides again, the earlier SetCollidable FALSE included");
}

#[test]
fn op_abandon_ship_disables_the_hull_once_and_leaves_it_alive() {
    let mut app = order_app(serde_json::json!({
        "players": ["Player0 Group"],
        "rules": [
            once("leave", init(), serde_json::json!([{"Type": "OP Abandon Ship", "Group Name": "Navy"}])),
            once("lost", serde_json::json!([{"Type": "Group Destroyed", "Group Name": "Navy"}]), serde_json::json!([{"Type": "Set Flag Action", "Flag Name": "lost", "Boolean Value": "TRUE"}])),
        ],
    }));
    let hull = order_ship(&mut app, 1, "Navy", Vec3::ZERO);
    app.update();
    app.update();
    let (ship, ms) = (app.world().get::<Ship>(hull).unwrap(), app.world().get::<MissionShip>(hull).unwrap());
    assert!(app.world().get::<crate::lifeboats::Abandoned>(hull).is_some());
    assert_eq!((ship.cap, ship.order, ship.waypoints.len()), (0.0, EngineOrder::Stop, 0));
    assert!(ms.hold_fire && !app.world().get::<Health>(hull).unwrap().destroyed);
    assert!(!app.world().resource::<BattleScript>().script.flag("lost"), "an abandoned hull is not a destroyed group");
}

#[test]
fn a_follow_order_is_ended_by_clear_all_ai_commands_and_by_hold() {
    for (flag, action) in [
        ("clear", serde_json::json!({"Type": "Clear all AI commands", "Group/Unit Name": "Escort"})),
        ("hold", serde_json::json!({"Type": "Set Group/Unit Hold Position", "Group/Unit Name": "Escort", "Boolean": "TRUE"})),
    ] {
        let mut app = order_app(serde_json::json!({
            "players": ["Player0 Group"],
            "rules": [
                once("follow", init(), serde_json::json!([{"Type": "OP Follow Group", "Group Name": "Escort", "Target Group": "Convoy", "Station": "Abeam Port", "Distance": 60}])),
                once("end", when("end"), serde_json::json!([action])),
            ],
        }));
        order_ship(&mut app, 1, "Convoy", Vec3::ZERO);
        let escort = order_ship(&mut app, 2, "Escort", Vec3::new(200.0, 0.0, 0.0));
        app.update();
        let order = app.world().get::<crate::helm::Order>(escort).unwrap().follow().cloned().expect("the order is stored on the ship");
        assert_eq!((order.group.as_str(), order.station, order.distance), ("Convoy", Station::AbeamPort, 60.0));
        app.world_mut().resource_mut::<BattleScript>().script.flags.insert("end".into(), true);
        app.update();
        assert!(app.world().get::<crate::helm::Order>(escort).unwrap().follow().is_none(), "{flag} ends the follow order");
    }
}

/// 'Set Group/Unit Hold Position' is the right-click Hold on every map: on, the ship stops (course and order end) and carries the one
/// hold (`ship::HoldPosition`); off, the hold goes. 'Set Dock Time' sets the ship's own dock time (`docking::DockTime`).
#[test]
fn the_rules_hold_is_the_menus_hold_and_the_dock_time_is_the_ships_on_every_map() {
    for campaign in [true, false] {
        let mut app = order_app(serde_json::json!({
            "players": ["Player0 Group"],
            "rules": [
                once("hold", init(), serde_json::json!([
                    {"Type": "Set Group/Unit Hold Position", "Group/Unit Name": "Escort", "Boolean": "TRUE"},
                    {"Type": "Set Dock Time", "Docking GroupUnit": "Escort", "Dock Time": 300.0},
                ])),
                once("release", when("release"), serde_json::json!([{"Type": "Set Group/Unit Hold Position", "Group/Unit Name": "Escort", "Boolean": "FALSE"}])),
            ],
        }));
        if !campaign {
            app.world_mut().remove_resource::<crate::campaign::CampaignRun>();
            app.insert_resource(crate::scenario::Battle { campaign: false });
        }
        let escort = order_ship(&mut app, 2, "Escort", Vec3::ZERO);
        app.update();
        let w = app.world();
        let ship = w.get::<Ship>(escort).unwrap();
        assert!(w.get::<crate::ship::HoldPosition>(escort).is_some(), "campaign {campaign}: the rule sets the ship's hold");
        assert_eq!((ship.waypoints.is_empty(), ship.order), (true, EngineOrder::Stop), "campaign {campaign}: the hold stops the ship");
        assert_eq!(w.get::<crate::docking::DockTime>(escort), Some(&crate::docking::DockTime(300.0)), "campaign {campaign}");
        app.world_mut().resource_mut::<BattleScript>().script.flags.insert("release".into(), true);
        app.update();
        assert!(app.world().get::<crate::ship::HoldPosition>(escort).is_none(), "campaign {campaign}: off clears the hold");
    }
}

/// 'Group/Unit Is Docked' reads the docker's dock routine through the rule unit list: docked with the target, it holds; docked
/// elsewhere, it does not.
#[test]
fn is_docked_reads_the_dock_routine_of_the_ship() {
    for (at_pier, fires) in [(true, true), (false, false)] {
        let mut app = order_app(serde_json::json!({
            "players": ["Player0 Group"],
            "rules": [once("docked", serde_json::json!([{"Type": "Group/Unit Is Docked", "Dockers Group/Unit Name": "Schooner", "Targets Group/Unit Name": "Pier"}]),
                serde_json::json!([{"Type": "Set Flag Action", "Flag Name": "docked", "Boolean Value": "TRUE"}]))],
        }));
        let me = order_ship(&mut app, 1, "Schooner", Vec3::ZERO);
        let pier = order_ship(&mut app, 2, "Pier", Vec3::X * 30.0);
        let other = order_ship(&mut app, 3, "Other", Vec3::X * -30.0);
        app.world_mut().entity_mut(me).insert(crate::docking::Docker::docked_at(if at_pier { pier } else { other }));
        app.update();
        assert_eq!(app.world().resource::<BattleScript>().script.flag("docked"), fires, "docked at the pier: {at_pier}");
    }
}

#[test]
fn followers_with_the_same_station_line_up_instead_of_sharing_one_slot() {
    let mut app = ai_world();
    ai_ship(&mut app, "Leader", "Convoy", Vec3::ZERO, None, 0.0);
    let order = || Some(FollowOrder { group: "Convoy".into(), station: Station::Astern, distance: 40.0, leader: None });
    let first = ai_ship(&mut app, "One", "Escort", Vec3::new(30.0, 0.0, 400.0), order(), 0.0);
    let second = ai_ship(&mut app, "Two", "Escort", Vec3::new(-30.0, 0.0, 400.0), order(), 0.0);
    let abeam = ai_ship(
        &mut app,
        "Three",
        "Escort",
        Vec3::new(400.0, 0.0, 0.0),
        Some(FollowOrder { group: "Convoy".into(), station: Station::AbeamStarboard, distance: 40.0, leader: None }),
        0.0,
    );
    app.update();
    let aim = |e: Entity| app.world().get::<Ship>(e).unwrap().waypoints[0];
    // The synthetic class has radius 1: each further ship stands a hull (2) and 10 units further out.
    let (mut near, mut far) = (aim(first), aim(second));
    if near.z > far.z {
        std::mem::swap(&mut near, &mut far);
    }
    assert!(near.distance(Vec3::new(0.0, 0.0, 40.0)) < 1e-3 && far.distance(Vec3::new(0.0, 0.0, 52.0)) < 1e-3, "{near:?} {far:?}");
    assert!(aim(abeam).distance(Vec3::new(40.0, 0.0, 0.0)) < 1e-3, "another station is its own line");
}

#[test]
fn a_won_mission_hands_its_campaign_counters_on_through_the_rules_system_and_a_lost_one_does_not() {
    let mission = |end: serde_json::Value| serde_json::json!({"players": ["Player0 Group"], "rules": [once("end", init(), serde_json::json!([{"Type": "OP Set Campaign Counter", "Counter Name": "rescued", "Value": 3}, end]))]});
    let m = |id: &str| crate::campaign::CustomMission { id: id.into(), name: id.into(), description: String::new(), campaign: "Saga".into() };
    let list = [m("one"), m("two")];
    let mut app = order_app(mission(serde_json::json!({"Type": "Goto Next Level", "World": "two"})));
    app.update();
    assert_eq!(app.world().resource::<crate::campaign::CampaignValues>().incoming_in(&list, "two").get("rescued"), Some(&3.0), "mission 'one' was won");
    let mut app = order_app(mission(serde_json::json!({"Type": "End Game"})));
    app.update();
    assert!(app.world().resource::<BattleScript>().script.won() == Some(false));
    assert!(app.world().resource::<crate::campaign::CampaignValues>().incoming_in(&list, "two").is_empty(), "a lost mission hands on nothing");
}

#[test]
fn placed_mines_do_not_answer_to_their_owners_name_only_to_their_group_on_every_map() {
    let data = serde_json::json!({
        "players": ["Player0 Group", "Pirates"],
        "groups": {"Field": [5, 6]},
        "rules": [
            once("give", init(), serde_json::json!([{"Type": "Set Group/Unit Owner", "Group/Unit Name": "Field", "New Owner": "Pirates"}])),
            once("gone", serde_json::json!([{"Type": "Group Destroyed", "Group Name": "Pirates"}]), serde_json::json!([{"Type": "Set Flag Action", "Flag Name": "pirates destroyed", "Boolean Value": "TRUE"}])),
            once("one ship", serde_json::json!([{"Type": "Group has X members", "Group Name": "Pirates", "Equivalence": "Equal To", "number": 1}]), serde_json::json!([{"Type": "Set Flag Action", "Flag Name": "one pirate", "Boolean Value": "TRUE"}])),
            once("field", serde_json::json!([{"Type": "Group has X members", "Group Name": "Field", "Equivalence": "Equal To", "number": 2}]), serde_json::json!([{"Type": "Set Flag Action", "Flag Name": "two mines", "Boolean Value": "TRUE"}])),
            once("sweep", when("sweep"), serde_json::json!([{"Type": "Set Group/Unit Owner", "Group/Unit Name": "Pirates", "New Owner": "Player0 Group"}])),
        ],
    });
    let flag = |app: &App, f: &str| app.world().resource::<BattleScript>().script.flag(f);
    for campaign in [true, false] {
        let mut app = order_app(data.clone());
        if !campaign {
            app.world_mut().remove_resource::<crate::campaign::CampaignRun>();
            app.insert_resource(crate::scenario::Battle { campaign: false });
        }
        let pirate = order_ship(&mut app, 1, "Pirates", Vec3::ZERO);
        let mines: Vec<Entity> = [5, 6]
            .map(|id| app.world_mut().spawn((crate::combat::MapMine { id, bullet: "Bullet_StarMine_Med".into(), owner: String::new(), side: None }, Transform::default())).id())
            .into();
        app.update();
        app.update();
        assert!(
            flag(&app, "one pirate") && flag(&app, "two mines") && !flag(&app, "pirates destroyed"),
            "campaign {campaign}: the owner's name counts ships only; the group still names the mines"
        );
        // An owner-wide order does not reach the mines.
        app.world_mut().resource_mut::<BattleScript>().script.flags.insert("sweep".into(), true);
        app.update();
        assert_eq!(owner_of(&app, pirate), "Player0 Group");
        assert!(mines.iter().all(|e| app.world().get::<crate::combat::MapMine>(*e).unwrap().owner == "Pirates"), "the mines keep their owner");
    }
    // With every ship of the faction dead and its mines resting, the faction is destroyed.
    let mut app = order_app(serde_json::json!({
        "players": ["Player0 Group", "Pirates"],
        "groups": {"Field": [5]},
        "rules": [
            once("give", init(), serde_json::json!([{"Type": "Set Group/Unit Owner", "Group/Unit Name": "Field", "New Owner": "Pirates"}])),
            once("gone", serde_json::json!([{"Type": "Group Destroyed", "Group Name": "Pirates"}]), serde_json::json!([{"Type": "Set Flag Action", "Flag Name": "pirates destroyed", "Boolean Value": "TRUE"}])),
        ],
    }));
    let pirate = order_ship(&mut app, 1, "Pirates", Vec3::ZERO);
    app.world_mut().spawn((crate::combat::MapMine { id: 5, bullet: "Bullet_StarMine_Med".into(), owner: String::new(), side: None }, Transform::default()));
    app.update();
    app.world_mut().get_mut::<Health>(pirate).unwrap().destroyed = true;
    app.update();
    assert!(!flag(&app, "pirates destroyed"), "a sinking ship is still in its groups");
    // The world removes it after its break-up: it leaves every group.
    app.world_mut().despawn(pirate);
    app.update();
    assert!(flag(&app, "pirates destroyed"));
}

#[test]
fn a_teleported_group_keeps_its_layout_round_the_point_and_a_single_ship_lands_on_it() {
    let point = Vec3::new(800.0, 5.0, -800.0);
    let at = teleport::layout(&[Vec3::new(0.0, 0.0, 0.0), Vec3::new(0.0, 0.0, 40.0)], point);
    assert_eq!(at, [point + Vec3::new(0.0, 0.0, -20.0), point + Vec3::new(0.0, 0.0, 20.0)]);
    assert_eq!(teleport::layout(&[Vec3::new(3.0, 9.0, 4.0)], point), [point], "one ship: on the point, at the point's height");
    assert!(teleport::layout(&[], point).is_empty());
}

#[test]
fn a_teleported_ship_is_at_rest_and_only_the_humans_forgets_its_orders() {
    let moving = || Ship {
        speed: 9.0,
        ang_vel: 0.3,
        order: crate::EngineOrder::Emergency,
        throttle: Some(0.8),
        waypoints: vec![Vec3::X],
        goal: Some(1.0),
        helm: crate::ship::Helm { steer: 0.7, boost: 2.0, age: 0.0 },
        ..Ship::new(0, Side::Player)
    };
    let mut tug = moving();
    teleport::stop(&mut tug, false);
    assert_eq!((tug.speed, tug.ang_vel, tug.helm.steer), (0.0, 0.0, 0.0));
    assert_eq!((tug.order, tug.throttle), (crate::EngineOrder::Emergency, Some(0.8)), "a computer ship keeps its order: told to follow a path it still goes");
    let mut own = moving();
    teleport::stop(&mut own, true);
    assert_eq!((own.speed, own.ang_vel, own.order, own.throttle, own.goal), (0.0, 0.0, crate::EngineOrder::Stop, None, None), "the player's ship stops for good");
    assert!(own.waypoints.is_empty());
}

#[test]
#[ignore = "needs imported assets"]
fn teleporting_ships_to_one_point_keeps_them_apart_and_at_rest() {
    let lib = Library::load(crate::assets_dir());
    let class = lib.index("Ship_Navy_Torpedo");
    let mut mission = crate::rules::BattleScript::load_id("mission02");
    let data = serde_json::json!({
        "environment": {"point_sets": {"Spot": [{"pos": [100.0, 100.0, 0.0]}]}},
        "rules": [{"name": "Cut", "conditions": [{"Type": "World Initialize"}], "actions": [
            {"Type": "Teleport Group/Unit", "Group/Unit Name": "Player0 Group,Own", "Point Set Name": "Spot"},
            {"Type": "Teleport Group/Unit", "Group/Unit Name": "Player0 Group,Other", "Point Set Name": "Spot"}]}]});
    mission.script = Script::new(&data, serde_json::json!({}));
    let mut app = rules_app(mission);
    let moving = Ship { heading: 0.0, speed: 9.0, ang_vel: 0.2, order: crate::EngineOrder::Emergency, ..Ship::new(class, Side::Player) };
    let ms = |name: &str| MissionShip { name: name.into(), visible: true, ..default() };
    let own = app.world_mut().spawn((moving.clone(), Health::new(&lib.classes[class]), Transform::from_xyz(-500.0, 0.0, 0.0), Visibility::Inherited, PlayerShip, ms("Own"))).id();
    let other = app.world_mut().spawn((moving, Health::new(&lib.classes[class]), Transform::from_xyz(500.0, 0.0, 0.0), Visibility::Inherited, ms("Other"))).id();
    let bounds = lib.classes[class].collision_bounds;
    app.insert_resource(lib);
    app.update();
    let world = app.world();
    let (a, b) = (world.get::<Transform>(own).unwrap(), world.get::<Transform>(other).unwrap());
    assert!(crate::collision::tree::overlap(&crate::collision::spot::hull(bounds, a), &crate::collision::spot::hull(bounds, b)).is_none(), "{a:?} {b:?}");
    assert!(a.translation.distance(b.translation) < 40.0, "side by side, not far apart");
    let (sa, sb) = (world.get::<Ship>(own).unwrap(), world.get::<Ship>(other).unwrap());
    assert_eq!((sa.speed, sa.ang_vel, sa.order), (0.0, 0.0, crate::EngineOrder::Stop), "the player's ship is at all stop");
    assert_eq!((sb.speed, sb.ang_vel, sb.order), (0.0, 0.0, crate::EngineOrder::Emergency), "a computer ship keeps its order");
}

// ---- The developer console in a battle that is not a campaign mission (asset-free: one synthetic class).

use crate::rules::console::{Cheats, Console, DevView};

/// A singleplayer battle as the lobby makes it: two players, "player0" (the human) and "player1", no campaign run, no script unless the
/// test adds one.
fn console_battle() -> App {
    let mut app = App::new();
    app.init_resource::<Time>()
        .init_resource::<crate::combat::ArmedBank>()
        .init_resource::<RuleWorld>()
        .init_resource::<crate::campaign::CampaignPoints>()
        .init_resource::<crate::nebula::StormShift>()
        .init_resource::<crate::environment::Sensors>()
        .init_resource::<crate::ship::Fleets>()
        .init_resource::<Cheats>()
        .init_resource::<DevView>()
        .init_resource::<dev_console::BareScript>()
        .init_resource::<crate::scenario::RestartRequest>()
        .insert_resource(lobby_table())
        .add_message::<DockMsg>()
        .add_message::<crate::boarding::BoardMsg>()
        .add_message::<crate::boarding::Captured>()
        .add_message::<crate::combat::AsteroidSetup>()
        .add_message::<crate::nebula::MeteorRoute>()
        .add_message::<crate::combat::Detonate>()
        .insert_resource(Console::new(true))
        .insert_resource(Orbit { yaw: 0.0, pitch: 0.4, dist: 90.0, focus: None })
        .insert_resource(Library { classes: vec![crate::fixed_tests::synthetic_class()], guns: default(), bullets: default(), names: default(), clips: default() })
        .add_systems(Update, dev_console::run);
    app
}
fn lobby_table() -> crate::alliance::Alliances {
    let mut t = crate::alliance::Alliances::default();
    t.add_player("player0", Side::Player);
    t.add_player("player1", Side(1));
    t
}
/// A ship with the components of a lobby battle's: on a map without a script its unit name is its banner's.
/// `side`: the lobby player's (each has its own).
fn lobby_ship(app: &mut App, side: Side, at: Vec3, primary: bool) -> Entity {
    let ship = Ship { heading: 0.0, ..Ship::new(0, side) };
    let mut e = app.world_mut().spawn((
        ship,
        Health { sections: vec![], core: 100.0, destroyed: false, struck: false },
        Transform::from_translation(at),
        Visibility::Inherited,
        crate::ship::FleetMember(0),
        crate::ShipName("RLS Legacy".into()),
        MissionShip::placed(-1, "RLS Legacy".into()),
    ));
    if primary {
        e.insert(PlayerShip);
    }
    e.id()
}
fn say(app: &mut App, lines: &[&str]) -> String {
    for l in lines {
        app.world_mut().resource_mut::<Console>().submit(l);
    }
    app.update();
    app.world().resource::<Console>().log.join("\n")
}
fn skirmish_script(data: serde_json::Value) -> BattleScript {
    BattleScript::new("synthetic_map", serde_json::json!({"paths": data["paths"].clone()}), Script::new(&data, serde_json::json!({})))
}

#[test]
fn ship_commands_run_in_a_battle_with_no_mission_and_no_script() {
    let mut app = console_battle();
    let hero = lobby_ship(&mut app, Side::Player, Vec3::ZERO, true);
    let raider = lobby_ship(&mut app, Side(1), Vec3::new(50.0, 0.0, 0.0), false);
    assert!(app.world().get_resource::<BattleScript>().is_none());
    // Queries run, mark nothing, and give the ships the state the commands read.
    let log = say(&mut app, &["where", "ships"]);
    assert!(log.contains("RLS Legacy at x 0.0, y"), "{log}");
    assert!(log.contains("2 unit(s)"), "{log}");
    assert!(!log.contains("needs"), "{log}");
    assert!(!app.world().resource::<Cheats>().used, "queries are not cheats");
    // tp: x east, y north; the Bevy position is (x, 0, -y).
    let log = say(&mut app, &["tp 100 -40"]);
    assert!(log.contains("teleported to 100, -40"), "{log}");
    app.update();
    let at = app.world().get::<Transform>(hero).unwrap().translation;
    assert!(at.distance(Vec3::new(100.0, 0.0, 40.0)) < 1.0, "{at:?}");
    assert!(app.world().resource::<Cheats>().used, "a command that changes the game marks the session, here as in a mission");
    // god, damage, kill on the target.
    let log = say(&mut app, &["god on"]);
    assert!(log.contains("ran Set Group/Unit Vulnerability"), "{log}");
    app.update();
    assert!(app.world().resource::<Cheats>().god);
    assert_eq!(app.world().get::<MissionShip>(hero).unwrap().invuln, 1.0);
    crate::testutil::set_command_target(app.world_mut(), Some(raider));
    say(&mut app, &["kill"]);
    app.update();
    // Destroy sets the core to 0; the destroyed check (`combat::deaths`, not in this world) then sinks it.
    assert_eq!(app.world().get::<Health>(raider).unwrap().core, 0.0, "kill reaches the target");
    assert_eq!(app.world().get::<Health>(hero).unwrap().core, 100.0);
    // View commands and restart.
    let log = say(&mut app, &["hud off", "restart"]);
    assert!(app.world().resource::<DevView>().hud_hidden, "{log}");
    assert!(app.world().resource::<crate::scenario::RestartRequest>().0);
}

#[test]
fn rule_and_mission_commands_say_what_they_need_with_no_script() {
    let mut app = console_battle();
    lobby_ship(&mut app, Side::Player, Vec3::ZERO, true);
    let log = say(&mut app, &["flags", "rules", "set key", "tp Harbour", "nis end", "cam follow x"]);
    // A cutscene or a camera follow is a rule action like any other: it needs a script, on any kind of map.
    for word in ["flags", "rules", "set", "tp", "nis", "cam"] {
        assert!(log.contains(&format!("{word}: needs rules (this battle runs no rules script")), "{word}: {log}");
    }
    assert!(!app.world().resource::<Cheats>().used, "a refused command changes nothing");
}

#[test]
fn a_skirmish_script_serves_the_rule_commands_of_the_console() {
    let mut app = console_battle();
    let gate = once("Open the gate", serde_json::json!([]), serde_json::json!([{"Type": "Set Flag Action", "Flag Name": "gate", "Boolean Value": "TRUE"}]));
    app.insert_resource(skirmish_script(serde_json::json!({"rules": [gate], "environment": {"point_sets": {"Harbour": [{"pos": [10.0, 20.0, 0.0]}]}}})));
    let hero = lobby_ship(&mut app, Side::Player, Vec3::ZERO, true);
    let log = say(&mut app, &["rules", "fire gate", "flags", "tp Harbour", "win"]);
    assert!(log.contains("never fired") && log.contains("Open the gate"), "{log}");
    assert!(log.contains("fired 'Open the gate'"), "{log}");
    assert!(app.world().resource::<BattleScript>().script.flag("gate"), "the skirmish map's own script ran the rule");
    app.update();
    let at = app.world().get::<Transform>(hero).unwrap().translation;
    assert!(at.distance(Vec3::new(10.0, 0.0, -20.0)) < 1.0, "tp to a point set of the map's script: {at:?}");
    // `win` is a battle-level command now: it ends the skirmish rather than being refused.
    assert!(!say(&mut app, &["win"]).contains("win: needs"));
}

#[test]
fn win_and_lose_end_a_battle_with_no_script_through_the_outcome_path() {
    use crate::scenario::{EndLine, EndMessage, Outcome};
    for (word, outcome, end) in [("win", Outcome::Victory, "IDGS_TPINGAMEMESSAGE_GAME_WON"), ("lose", Outcome::Defeat, "IDGS_TPINGAMEMESSAGE_GAME_LOST")] {
        let mut app = console_battle();
        app.insert_resource(Outcome::Playing).init_resource::<EndMessage>().init_resource::<EndLine>().insert_resource(Config { frame: 7, speed: 1.0, ..default() });
        lobby_ship(&mut app, Side::Player, Vec3::ZERO, true);
        let log = say(&mut app, &[word]);
        assert!(!log.contains("needs"), "{log}");
        app.update();
        assert_eq!(*app.world().resource::<Outcome>(), outcome, "{word}");
        assert_eq!(app.world().resource::<EndLine>().0.as_deref(), Some(end));
        assert_eq!(app.world().resource::<Config>().ended, Some(7), "the Game Summary countdown starts");
        assert!(app.world().resource::<Cheats>().used, "{word} is a cheat");
        // A decided battle stays decided.
        say(&mut app, &[if word == "win" { "lose" } else { "win" }]);
        app.update();
        assert_eq!(*app.world().resource::<Outcome>(), outcome);
    }
}

#[test]
fn the_console_dispatch_is_the_same_in_a_campaign_mission() {
    let data = serde_json::json!({"rules": [], "player_start": {"name": "Hero"}});
    let mission = BattleScript { map: "synthetic".into(), script: Script::new(&data, serde_json::json!({})), data, opening: None };
    let mut app = console_battle();
    app.insert_resource(mission)
        .insert_resource(crate::scenario::Battle { campaign: true })
        .insert_resource(crate::campaign::CampaignRun { mission: "synthetic".into(), ship: None });
    let hero = app.world_mut().spawn((
        Ship::new(0, Side::Player),
        Health { sections: vec![], core: 100.0, destroyed: false, struck: false },
        Transform::default(),
        Visibility::Inherited,
        PlayerShip,
        MissionShip { id: 1, name: "RLS Hawk".into(), visible: true, ..default() },
    ));
    let hero = hero.id();
    let log = say(&mut app, &["tp 30 10", "flags", "cam follow Hero"]);
    assert!(!log.contains("needs"), "a mission serves every need: {log}");
    app.update();
    assert!(app.world().get::<Transform>(hero).unwrap().translation.distance(Vec3::new(30.0, 0.0, -10.0)) < 1.0);
}

/// 'Player Killed A Object' of kind Ship holds when a ship of another player sinks under the player's guns (`combat::deaths` sends
/// `Destroyed`); a hull of the player's own does not count. Asset-free.
#[test]
fn a_sunk_ship_is_a_kill_for_the_player_who_sank_it() {
    let rule = |flag: &str, kind: &str| {
        once(
            flag,
            serde_json::json!([{"Type": "Player Killed A Object", "Player Name": "Navy", "World Object Type": kind}]),
            serde_json::json!([{"Type": "Set Flag Action", "Flag Name": flag, "Boolean Value": "TRUE"}]),
        )
    };
    let mut app = order_app(serde_json::json!({"players": ["Player0 Group"], "rules": [rule("ship kill", "Ship"), rule("rock kill", "Asteroid")]}));
    let (gun, own, raider) = (order_ship(&mut app, 1, "Navy", Vec3::ZERO), order_ship(&mut app, 2, "Navy", Vec3::X * 20.0), order_ship(&mut app, 3, "Raiders", Vec3::X * 40.0));
    app.update();
    app.world_mut().write_message(Destroyed { by: gun, victim: own, side: None });
    app.update();
    app.update();
    assert!(!app.world().resource::<BattleScript>().script.flag("ship kill"), "sinking the player's own hull is no kill");
    app.world_mut().write_message(Destroyed { by: gun, victim: raider, side: None });
    app.update();
    app.update();
    let script = &app.world().resource::<BattleScript>().script;
    assert!(script.flag("ship kill"), "a raider sunk by the player's ship is a ship kill");
    assert!(!script.flag("rock kill"), "and not a rock kill");
}

#[test]
fn a_script_nis_that_never_aims_the_camera_leaves_the_chase_camera_running() {
    // Mission 4's opening: `NIS Start` and no camera action for 39 s.
    let data = serde_json::json!({"rules": []});
    let mut mission = BattleScript { map: "synthetic".into(), script: Script::new(&data, serde_json::json!({})), data, opening: None };
    assert!(!crate::rules::nis_camera_idle(Some(&mission)), "no NIS, no idle NIS camera");
    mission.script.nis = true;
    assert!(crate::rules::nis_camera_idle(Some(&mission)));
    mission.script.cam.focus_unit = Some("Player0 Group".into());
    assert!(!crate::rules::nis_camera_idle(Some(&mission)), "a focus makes the NIS camera the script's");
}

/// 'Set Group/Unit Owner' on a base in a named group changes its one owner at once, in a skirmish as in a mission: its side, so its
/// guns take the new owner's foes from the next update and the rules name it by the new owner. Asset-free.
#[test]
fn set_owner_moves_a_bases_side_in_skirmish_and_mission() {
    let data = serde_json::json!({
        "players": ["Reds", "Blues"], "groups": {"Camp": [2]},
        "rules": [{"name": "hand over", "conditions": [], "actions": [{"Type": "Set Group/Unit Owner", "Group/Unit Name": "Camp", "New Owner": "Reds"}]}],
    });
    let check = |mut app: App, base: Entity| {
        let mut table = crate::alliance::Alliances::default();
        table.add_player("Reds", Side(1));
        table.add_player("Blues", Side(2));
        app.insert_resource(table);
        assert_eq!(app.world().get::<MissionBase>(base).unwrap().side, Side(2), "Blues' to start with");
        app.update();
        let b = app.world().get::<MissionBase>(base).unwrap();
        assert_eq!((b.side, b.start), (Side(1), Side(1)), "the new owner's side; a hand-over is no capture");
        let table = app.world().resource::<crate::alliance::Alliances>();
        assert_eq!(table.owner(b.side), "Reds", "the rules name it by its new owner");
        assert!(table.hostile(b.side, Side(2)) && !table.hostile(b.side, Side(1)), "it now fights the new owner's foes");
    };
    let (app, _, base) = skirmish_rules_app(data.clone());
    check(app, base);
    let mission = BattleScript { map: "synthetic".into(), script: Script::new(&data, serde_json::json!({})), data, opening: None };
    let mut app = rules_app(mission);
    app.insert_resource(Library { classes: vec![crate::fixed_tests::synthetic_class()], guns: default(), bullets: default(), names: default(), clips: default() });
    let base = app.world_mut().spawn((MissionBase::new(2, Side(2)), Transform::default())).id();
    check(app, base);
}

/// #939 (read from the original): on a campaign map a ship taken by boarding leaves every named group but the human's starting group
/// "Player0 Group"; on any other map it keeps its groups. A base taken keeps its groups on every map.
#[test]
fn a_ship_captured_on_a_campaign_map_leaves_its_groups_but_the_players_starting_group() {
    let data = serde_json::json!({
        "players": ["Player0 Group", "Pirates"],
        "groups": {"Player0 Group": [1], "Escort": [1], "Raiders": [2], "Fort": [3]},
        "rules": [],
    });
    let groups = |app: &App, id: i64| -> Vec<String> {
        let mut g: Vec<String> = app.world().resource::<BattleScript>().script.groups.get(&id).into_iter().flatten().map(ToString::to_string).collect();
        g.sort();
        g
    };
    for campaign in [true, false] {
        let mut app = order_app(data.clone());
        app.insert_resource(crate::scenario::Battle { campaign });
        let (mine, theirs) = (order_ship(&mut app, 1, "Player0 Group", Vec3::ZERO), order_ship(&mut app, 2, "Pirates", Vec3::new(50.0, 0.0, 0.0)));
        let blues = side_for(&app, "Pirates");
        let fort = app.world_mut().spawn((MissionBase::new(3, blues), Transform::from_xyz(100.0, 0.0, 0.0), crate::combat::ArmedBase { class: 0 })).id();
        app.update();
        // The pirates take the human's escort, the human takes a raider and the fort.
        for (unit, by, victim, boarder) in [(mine, "Pirates", "Player0 Group", theirs), (theirs, "Player0 Group", "Pirates", mine), (fort, "Player0 Group", "Pirates", mine)] {
            app.world_mut().write_message(crate::boarding::Captured { by: by.into(), victim: victim.into(), unit, boarder });
        }
        app.update();
        if campaign {
            assert_eq!(groups(&app, 1), ["Player0 Group"], "the escort stays in the human's starting group only");
            assert!(groups(&app, 2).is_empty(), "the raider leaves 'Raiders'");
        } else {
            assert_eq!(groups(&app, 1), ["Escort", "Player0 Group"], "not a campaign map: the escort keeps its groups");
            assert_eq!(groups(&app, 2), ["Raiders"]);
        }
        assert_eq!(groups(&app, 3), ["Fort"], "campaign {campaign}: a base keeps its groups");
    }
}

/// The captures of ships that left a group on a campaign map still count for it, frames apart: two of the human's escorts taken one
/// after the other are two captures from 'Escort'.
#[test]
fn captures_from_a_group_count_after_the_captured_ships_left_it() {
    let mut app = order_app(serde_json::json!({
        "players": ["Player0 Group", "Pirates"],
        "groups": {"Escort": [1, 2]},
        "rules": [once("two taken", serde_json::json!([{"Type": "Team has captured a ship from Group/Unit", "Team Name": "PIRATES", "Group/Unit": "Escort", "Number Of Captures": 1}]),
            serde_json::json!([{"Type": "Set Flag Action", "Flag Name": "two taken", "Boolean Value": "TRUE"}]))],
    }));
    app.world_mut().resource_mut::<BattleScript>().script.set_teams(vec![("PIRATES".into(), vec!["Pirates".into()])]);
    let escorts = [order_ship(&mut app, 1, "Player0 Group", Vec3::ZERO), order_ship(&mut app, 2, "Player0 Group", Vec3::new(30.0, 0.0, 0.0))];
    let raider = order_ship(&mut app, 3, "Pirates", Vec3::new(60.0, 0.0, 0.0));
    app.update();
    for unit in escorts {
        app.world_mut().write_message(crate::boarding::Captured { by: "Pirates".into(), victim: "Player0 Group".into(), unit, boarder: raider });
        app.update();
        app.update();
    }
    let script = &app.world().resource::<BattleScript>().script;
    assert!(script.groups.get(&1).is_none_or(Vec::is_empty) && script.groups.get(&2).is_none_or(Vec::is_empty), "both left 'Escort'");
    assert!(script.flag("two taken"), "and both captures count for it");
}

/// #950 Tests: the rules' 'Damage Group/Unit by X percent' and 'Destroy Group/Unit' act on an island too. Damage takes its section
/// through the hit routine (a computer's base, no attacker: no factor); Destroy sets its core to 0 and the destroyed check marks a base
/// with no vital section dead: no longer alive for the rules, still drawn. Asset-free.
#[test]
fn damage_and_destroy_rules_act_on_a_base() {
    let data = serde_json::json!({
        "players": ["Reds", "Blues"], "groups": {"Camp": [2]},
        "rules": [{"name": "raze", "conditions": [], "actions": [
            {"Type": "Damage Group/Unit by X percent", "Group Name": "Camp", "Percent": 0.5},
            {"Type": "Destroy Group/Unit", "Group Name": "Camp"}]}],
    });
    let (mut app, _, base) = skirmish_rules_app(data);
    let mut class = crate::fixed_tests::synthetic_class();
    class.sections = vec![crate::data::Section { hp: 100.0, material: "Wood".into(), ..default() }];
    app.insert_resource(Library { classes: vec![class.clone()], guns: default(), bullets: default(), names: default(), clips: default() });
    app.world_mut().entity_mut(base).insert((Health::new(&class), Visibility::Inherited));
    // The human plays neither Reds nor Blues.
    let human = crate::commands::Player { side: Side(9), human: true };
    app.insert_resource(crate::commands::Players { list: [(crate::commands::PlayerId(0), human)].into(), ..Default::default() });
    app.init_resource::<crate::combat::LastDamager>().add_message::<crate::lifeboats::ShipLost>().add_systems(Update, crate::combat::deaths.after(update));
    app.update();
    let h = app.world().get::<Health>(base).unwrap();
    assert_eq!(h.sections[0], 50.0, "half its section through the hit routine");
    assert!(h.core == 0.0 && h.destroyed, "its core to 0, then marked dead");
    assert_eq!(app.world().get::<Visibility>(base), Some(&Visibility::Inherited), "still drawn");
    app.update();
    let units = &app.world().resource::<RuleWorld>().0;
    assert!(!units.iter().find(|u| u.e == base).expect("still a unit").alive, "no longer alive for the rules");
}

/// #950 Tests: 'Destroy Group/Unit' on a ship sets its core to 0 and leaves the rest to the destroyed check: a hull with a vital section
/// starts the ships' destruction sequence (breakup, the loss that launches lifeboats) and nobody is credited, not even its last
/// shooter; a ship under a script floor stays afloat at 0; a hull with no vital section is only marked dead. Asset-free.
#[test]
fn destroy_on_a_ship_goes_through_the_destroyed_check() {
    let destroy = |data: serde_json::Value, vital: bool, invuln: f32| {
        let (mut app, ship, _) = skirmish_rules_app(data);
        let mut class = crate::fixed_tests::synthetic_class();
        class.sections = vec![crate::data::Section { hp: 100.0, vital, material: "Wood".into(), ..default() }];
        class.core_hp = 100.0;
        app.insert_resource(Library { classes: vec![class.clone()], guns: default(), bullets: default(), names: default(), clips: default() });
        app.world_mut().entity_mut(ship).insert(Health::new(&class));
        app.world_mut().get_mut::<MissionShip>(ship).unwrap().invuln = invuln;
        let shooter = app.world_mut().spawn_empty().id();
        app.init_resource::<crate::combat::LastDamager>()
            .add_message::<crate::lifeboats::ShipLost>()
            .add_message::<crate::combat::Destroyed>()
            .add_systems(Update, crate::combat::deaths.after(update));
        app.world_mut().resource_mut::<crate::combat::LastDamager>().0.insert(ship, (shooter, Some(Side::Player)));
        app.update();
        let lost = app.world_mut().resource_mut::<Messages<crate::lifeboats::ShipLost>>().drain().count();
        let credited = app.world_mut().resource_mut::<Messages<crate::combat::Destroyed>>().drain().count();
        let w = app.world();
        let hp = w.get::<Health>(ship).unwrap();
        (hp.core, hp.destroyed, w.get::<crate::combat::Sinking>(ship).is_some(), lost, credited, w.get::<Visibility>(ship) == Some(&Visibility::Inherited))
    };
    let data = serde_json::json!({
        "players": ["Reds", "Blues"], "groups": {"Fleet": [1]},
        "rules": [{"name": "sink", "conditions": [], "actions": [{"Type": "Destroy Group/Unit", "Group Name": "Fleet"}]}],
    });
    assert_eq!(destroy(data.clone(), true, 0.0), (0.0, true, true, 1, 0, true), "the destruction sequence, the loss reported, no kill credited");
    assert_eq!(destroy(data.clone(), true, 0.1), (0.0, false, false, 0, 0, true), "under a floor: left at 0, afloat");
    assert_eq!(destroy(data, false, 0.0), (0.0, true, false, 0, 0, true), "no vital section: only marked dead, still drawn");
}

/// #950 Tests: 'Damage Group/Unit by X percent' takes a dragon's section through the hit routine; 'Destroy Group/Unit' does nothing to
/// it (a dragon is never destroyed: it stays shown and alive for the rules). Asset-free.
#[test]
fn damage_acts_on_a_dragon_and_destroy_does_nothing() {
    let data = serde_json::json!({
        "players": ["Reds", "Blues"],
        "rules": [{"name": "raze", "conditions": [], "actions": [
            {"Type": "Damage Group/Unit by X percent", "Group Name": "Wyrms", "Percent": 0.5},
            {"Type": "Destroy Group/Unit", "Group Name": "Wyrms"}]}],
    });
    let (mut app, _, _) = skirmish_rules_app(data);
    let d = crate::dragons::Dragon::test();
    let hp = Health::new(d.class(app.world().resource::<Library>()));
    let animal = crate::environment::SpaceAnimal::new("Wyrms", 9.0, 0, true);
    let dragon = app.world_mut().spawn((animal, d, hp, Transform::from_xyz(-100.0, 0.0, 0.0), Visibility::Inherited)).id();
    app.init_resource::<crate::combat::LastDamager>().add_message::<crate::lifeboats::ShipLost>().add_systems(Update, crate::combat::deaths.after(update));
    app.update();
    let h = app.world().get::<Health>(dragon).unwrap();
    assert_eq!((h.sections[0], h.core, h.destroyed), (250.0, 0.0, false), "half its section; Destroy does nothing");
    assert_eq!(app.world().get::<Visibility>(dragon), Some(&Visibility::Inherited), "still drawn");
    app.update();
    let units = &app.world().resource::<RuleWorld>().0;
    assert!(units.iter().find(|u| u.e == dragon).expect("still a unit").alive, "still alive for the rules");
}

/// `Set Group/Unit Border Zone` gives a ship its polygon on any map: a path given afterwards is clamped to it point by point, and
/// `Clear Group/Unit Border Zone` returns it to the world box, where an unknown volume also leaves it.
#[test]
fn a_border_zone_rule_clamps_the_path_given_after_it_and_clearing_it_returns_to_the_world_box() {
    let mut app = order_app(serde_json::json!({
        "players": ["Player0 Group"],
        "groups": {"Fleet": [1]},
        "volumes": {"Zone": [[0, 0], [100, 0], [100, 100], [0, 100]]},
        "paths": {"Out": [[50, 50, 0], [300, 50, 0]]},
        "rules": [
            once("zone", init(), serde_json::json!([{"Type": "Set Group/Unit Border Zone", "Group/Unit Name": "Fleet", "Polygon Name": "Zone"},
                {"Type": "Group to follow path", "Group Name": "Fleet", "Path Name": "Out", "Find Closest Point": "FALSE", "Follow Mode": "to end"}])),
            once("clear", when("Clear"), serde_json::json!([{"Type": "Clear Group/Unit Border Zone", "Group/Unit Name": "Fleet"}])),
        ],
    }));
    let ship = order_ship(&mut app, 1, "Navy", Vec3::new(20.0, 0.0, -50.0));
    app.update();
    let s = app.world().get::<Ship>(ship).unwrap();
    assert!(s.zone.polygon.is_some());
    assert_eq!(s.waypoints[0], Vec3::new(50.0, 0.0, -50.0), "inside: kept");
    assert!((s.waypoints[1] - Vec3::new(100.0, 0.0, -50.0)).length() < 1e-3, "outside: where the line leaves the zone: {}", s.waypoints[1]);
    app.world_mut().resource_mut::<BattleScript>().script.flags.insert("Clear".into(), true);
    app.update();
    assert_eq!(app.world().get::<Ship>(ship).unwrap().zone.polygon, None, "back to the world box");
}

/// #951: a dragon moves on the ship follower. `Set Group/Unit Border Zone` and `Follow Path` reach it as they reach a ship: its scripted
/// path is clamped to the zone when it is given. Its flee to the zone's return point is not clamped: past its threshold it flies out
/// of the zone to that point.
#[test]
fn a_dragons_path_is_clamped_to_its_zone_but_its_flee_to_the_return_point_is_not() {
    let mut app = order_app(serde_json::json!({
        "players": ["Reds"],
        "volumes": {"Zone": [[0, 0], [100, 0], [100, 100], [0, 100]]},
        "paths": {"Out": [[50, 50, 0], [300, 50, 0]]},
        "environment": {"point_sets": {"Bugout": [{"pos": [50, 200, 0]}]}},
        "rules": [once("zone", init(), serde_json::json!([
            {"Type": "Set Group/Unit Border Zone", "Group/Unit Name": "Wyrms", "Polygon Name": "Zone"},
            {"Type": "Set Group/Unit Border Zone Return Point", "Group/Unit Name": "Wyrms", "Pointset Name": "Bugout"},
            {"Type": "Group to follow path", "Group Name": "Wyrms", "Path Name": "Out", "Find Closest Point": "FALSE", "Follow Mode": "to end"}]))],
    }));
    let d = crate::dragons::Dragon::test();
    let hp = Health::new(d.class(app.world().resource::<Library>()));
    let animal = crate::environment::SpaceAnimal::new("Wyrms", 9.0, 0, true);
    // It flies 30 above the path's points.
    let dragon = app.world_mut().spawn((animal, d, hp, Transform::from_xyz(20.0, 30.0, -50.0), Visibility::Inherited)).id();
    app.update();
    let d = app.world().get::<crate::dragons::Dragon>(dragon).unwrap();
    assert_eq!(d.waypoints[0], Vec3::new(50.0, 0.0, -50.0), "inside: kept");
    assert!((d.waypoints[1] - Vec3::new(100.0, 0.0, -50.0)).length() < 1e-3, "outside: where the line leaves the zone: {}", d.waypoints[1]);
    assert_eq!(d.zone.return_point, Some(Vec3::new(50.0, 0.0, -200.0)));
    app.add_message::<crate::audio::Sfx>().add_message::<crate::combat::Shoot>().init_resource::<crate::combat::SimRng>();
    app.add_systems(Update, (crate::dragons::think, crate::dragons::fly).chain().after(update));
    let tick = |app: &mut App, n: usize| {
        for _ in 0..n {
            app.world_mut().resource_mut::<Time>().advance_by(std::time::Duration::from_millis(33));
            app.update();
        }
    };
    // It flies level: the first point (30 across, 30 below) is reached by its distance across and dropped.
    tick(&mut app, 150);
    // (The path's end, 50 further on, is within 2 x the dragon's collision-sphere radius of it: taken too, #979.)
    let left = app.world().get::<crate::dragons::Dragon>(dragon).unwrap().waypoints.clone();
    assert!(!left.contains(&Vec3::new(50.0, 0.0, -50.0)), "the first point reached: {left:?}");
    // Past its threshold (all its strength lost) it flies for the return point, out of the zone.
    app.world_mut().get_mut::<Health>(dragon).unwrap().sections[0] = 0.0;
    tick(&mut app, 600);
    let at = app.world().get::<Transform>(dragon).unwrap().translation;
    assert!(at.z < -150.0 && at.with_y(0.0).distance(Vec3::new(50.0, 0.0, -200.0)) < 15.0, "at the return point, well outside the zone: {at}");
}

/// #951: `Follow Path` on a group whose first member leads a fleet that keeps formation sets the path on the leader only; the
/// follower keeps its station (its own course is untouched). Without the formation each member takes the path.
#[test]
fn follow_path_on_a_fleet_in_formation_goes_to_its_leader_alone() {
    let data = |group: &str| {
        serde_json::json!({
            "players": ["Reds"],
            "groups": {"Fleet": [1, 2]},
            "paths": {"Out": [[0, 100, 0], [0, 200, 0]]},
            "rules": [once("go", init(), serde_json::json!([{"Type": "Group to follow path", "Group Name": group, "Path Name": "Out", "Find Closest Point": "FALSE", "Follow Mode": "to end"}]))],
        })
    };
    for formation in [true, false] {
        let mut app = order_app(data("Fleet"));
        let leader = order_ship(&mut app, 1, "Reds", Vec3::ZERO);
        let follower = order_ship(&mut app, 2, "Reds", Vec3::X * 30.0);
        let side = app.world().get::<Ship>(leader).unwrap().side;
        app.world_mut().entity_mut(follower).insert(crate::ship::FleetPilot { hold: formation, ..default() });
        app.world_mut()
            .resource_mut::<crate::ship::Fleets>()
            .groups
            .insert(side, crate::ship::Fleet { members: vec![leader, follower], formation: crate::ship::Formation::Diamond, ..default() });
        app.update();
        let path = vec![Vec3::new(0.0, 0.0, -100.0), Vec3::new(0.0, 0.0, -200.0)];
        assert_eq!(app.world().get::<Ship>(leader).unwrap().waypoints, path, "the leader takes the path");
        let theirs = &app.world().get::<Ship>(follower).unwrap().waypoints;
        if formation {
            assert_eq!(theirs, &vec![Vec3::NEG_Z * 900.0], "a follower in formation keeps its station");
        } else {
            assert_eq!(theirs, &path, "no formation: each member takes the path");
        }
    }
}
